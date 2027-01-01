//! Tells the ground where feet left prints, which `prints.wesl` presses into it.

use std::time::Duration;

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;

use super::sprites::effects::{Effect, EffectKind, Effects};

/// Has all prints, for the material of the ground.
///
/// Its size never changes, because Bevy would prepare the material again.
pub(super) const PRINTS: Handle<ShaderBuffer> =
    uuid_handle!("5b8f7a52-93f4-4c0e-9d11-7c2a4e6b8d03");
/// Is how many there can be, with a bit for each in every cell.
const MOST: usize = 128;
/// Is how many cells there are on each side of the area with prints.
const CELLS: usize = 64;
/// Is the place of the first cell, after the area and three entries for each print.
const FIRST_CELL: usize = 1 + 3 * MOST;
/// Is farther from the middle than any corner of a print, in inches.
const REACH: f32 = 16.0;

/// Creates the prints without any in them.
pub(super) fn prepare(mut buffers: ResMut<Assets<ShaderBuffer>>) -> Result {
    buffers.insert(&PRINTS, buffer(&[]))?;
    Ok(())
}

/// Hands over the prints of this moment.
pub(super) fn draw(
    effects: Res<Effects>,
    mut had_any: Local<bool>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) -> Result {
    if !effects.is_changed() {
        return Ok(());
    }
    let prints = effects.all.iter();
    let prints = prints.filter_map(|effect| Print::of(effect, effects.now));
    let mut prints: Vec<_> = prints.collect();
    if prints.is_empty() && !*had_any {
        return Ok(());
    }
    *had_any = !prints.is_empty();
    // The newest ones lie on top.
    prints.sort_by(|one, other| other.age.total_cmp(&one.age));
    let first = prints.len().saturating_sub(MOST);
    buffers.insert(&PRINTS, buffer(&prints[first..]))?;
    Ok(())
}

/// Is a hollow in the ground, with y up like in the view but in inches.
#[derive(Clone, Copy, Debug)]
struct Print {
    place: Vec3,
    /// Points to the right of the foot.
    side: Vec3,
    ahead: Vec3,
    has_shoes: bool,
    age: f32,
}

impl Print {
    /// Returns the print that an effect is, if there is anything left of it.
    fn of(effect: &Effect, now: Duration) -> Option<Print> {
        let EffectKind::Print {
            ahead,
            normal,
            has_shoes,
        } = effect.kind
        else {
            return None;
        };
        let ahead = ahead.reject_from_normalized(normal).normalize_or_zero();
        let turned = |on_map: Vec3| vec3(on_map.x, on_map.z, -on_map.y);
        let print = Print {
            place: turned(effect.place.translation.into()),
            side: turned(ahead.cross(normal)),
            ahead: turned(ahead),
            has_shoes,
            age: now.saturating_sub(effect.begin).as_secs_f32(),
        };
        (print.left() > 0.0).then_some(print)
    }

    /// Returns how much of it is not filled up yet (`FootstepFxManager.cs`).
    fn left(&self) -> f32 {
        /// Is for how many seconds it stays as it is, and how many it takes to fill up.
        const STAYS: f32 = 2.0;
        const FILLS: f32 = 10.0;
        1.0 - ((self.age - STAYS) / FILLS).clamp(0.0, 1.0)
    }

    /// Returns the cells that it may touch, as the first and the last one on both sides.
    fn cells(&self, corner: Vec2, each: f32) -> [UVec2; 2] {
        let last = Vec2::splat((CELLS - 1) as f32);
        [-REACH, REACH].map(|reach| {
            let at = (self.place.xz() + reach - corner) * each;
            at.clamp(Vec2::ZERO, last).as_uvec2()
        })
    }
}

/// Packs prints, of which there may be up to `MOST`.
fn pack(prints: &[Print]) -> Vec<[u32; 4]> {
    let mut packed = vec![[0; 4]; FIRST_CELL + CELLS * CELLS];
    let places = prints.iter().map(|print| print.place.xz());
    let low = places.clone().reduce(Vec2::min).unwrap_or_default() - REACH;
    let high = places.reduce(Vec2::max).unwrap_or_default() + REACH;
    if prints.is_empty() {
        return packed;
    }
    let each = CELLS as f32 / (high - low).max_element();
    let bits = |entry: Vec4| entry.to_array().map(f32::to_bits);
    packed[0] = bits(low.extend(each).extend(0.0));
    for (number, print) in prints.iter().enumerate() {
        let kind = f32::from(u8::from(print.has_shoes));
        let first = 1 + 3 * number;
        packed[first] = bits(print.place.extend(print.left()));
        packed[first + 1] = bits(print.side.extend(kind));
        packed[first + 2] = bits(print.ahead.extend(0.0));
        let [from, to] = print.cells(low, each);
        for y in from.y..=to.y {
            for x in from.x..=to.x {
                let cell = FIRST_CELL + x as usize + y as usize * CELLS;
                packed[cell][number / 32] |= 1 << (number % 32);
            }
        }
    }
    packed
}

fn buffer(prints: &[Print]) -> ShaderBuffer {
    ShaderBuffer::new(pack(prints), RenderAssetUsages::RENDER_WORLD)
}

#[cfg(test)]
mod tests {
    use bevy::math::Affine3A;

    use super::*;

    fn print(place: Vec3, age: u64) -> Option<Print> {
        let effect = Effect {
            kind: EffectKind::Print {
                ahead: Vec3::X,
                normal: vec3(-1.0, 0.0, 1.0).normalize(),
                has_shoes: true,
            },
            place: Affine3A::from_translation(place),
            begin: Duration::from_secs(1000),
            seed: 0,
        };
        Print::of(&effect, Duration::from_secs(1000 + age))
    }

    #[test]
    fn a_print_points_ahead_on_its_slope_and_fills_up() {
        let print = |age| print(vec3(1.0, 2.0, 3.0), age);
        let new = print(1).unwrap();
        assert_eq!((new.place, new.left()), (vec3(1.0, 3.0, -2.0), 1.0));
        let ahead = vec3(1.0, 1.0, 0.0).normalize();
        assert!(new.ahead.abs_diff_eq(ahead, 1e-6), "{}", new.ahead);
        assert!(new.side.abs_diff_eq(Vec3::Z, 1e-6), "{}", new.side);
        let up = new.side.cross(new.ahead);
        assert!(up.y > 0.7, "it is upside down with {up}");
        assert!((print(7).unwrap().left() - 0.5).abs() < 1e-6);
        assert!(print(12).is_none());
    }

    #[test]
    fn every_corner_of_a_print_finds_it() {
        let places = (0..128).map(|i| vec3((i * 37 % 101) as f32 * 9.0, i as f32 * 3.0, 0.0));
        let prints: Vec<_> = places.filter_map(|place| print(place, 1)).collect();
        let packed = pack(&prints);
        assert_eq!(packed.len(), pack(&[]).len());
        let [x, y, each, _] = packed[0].map(f32::from_bits);
        for (number, print) in prints.iter().enumerate() {
            for corner in [vec2(-9.0, -9.0), vec2(9.0, -9.0), vec2(9.0, 9.0)] {
                let at = (print.place.xz() + corner - vec2(x, y)) * each;
                assert!(at.min_element() >= 0.0 && at.max_element() < CELLS as f32);
                let cell = packed[FIRST_CELL + at.x as usize + at.y as usize * CELLS];
                assert!(cell[number / 32] & (1 << (number % 32)) != 0, "{number}");
            }
        }
        let far = packed[FIRST_CELL..].iter().filter(|cell| **cell == [0; 4]);
        assert!(far.count() > CELLS * CELLS / 4, "most cells need no prints");
    }
}
