//! Turns the rotations of things into changes and back.

use glam::{Quat, Vec4};

use crate::change::{Change, Channel};

/// Is what 1 is in a file, where each number has 16 bits.
const ONE: f32 = 32767.0;

/// Returns the last two numbers of [`Channel::ThingTurn`] for a rotation of the game.
pub fn write(turn: Quat) -> [u32; 2] {
    // Both signs are the same rotation, and only one of them gets written.
    let turn = if turn.w < 0.0 { -turn } else { turn };
    let [x, y, z, w] = turn
        .to_array()
        .map(|part| u32::from(((part * ONE).round() as i16).cast_unsigned()));
    [x | y << 16, z | w << 16]
}

/// Returns the line of the name of a thing and its rotation with y up, unless the change is about something else.
pub fn read(change: &Change) -> Option<(usize, Quat)> {
    let [name, first, second] = change.value();
    let turn = unpack([first, second])?;
    (change.channel() == Some(Channel::ThingTurn)).then(|| (name as usize, upright(turn)))
}

/// Returns the rotation of the game that two numbers of [`write`] have, unless they are broken.
pub(crate) fn unpack([first, second]: [u32; 2]) -> Option<Quat> {
    let part = |number: u32| f32::from((number as u16).cast_signed()) / ONE;
    let [x, y, z, w] = [first, first >> 16, second, second >> 16].map(part);
    Some(Quat::from_vec4(Vec4::new(x, y, z, w).try_normalize()?))
}

/// Returns a rotation of the game as it is with y up, which fits to [`place`](crate::place()).
pub fn upright(turn: Quat) -> Quat {
    Quat::from_xyzw(turn.x, turn.z, -turn.y, turn.w)
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;
    use crate::place;

    #[test]
    fn a_turn_comes_back_as_it_was() {
        for turn in [
            Quat::IDENTITY,
            Quat::from_rotation_z(3.0),
            Quat::from_xyzw(-0.5, 0.5, 0.5, -0.5),
            Quat::from_xyzw(0.168_726_44, 0.823_631_4, 0.182_586_76, 0.509_730_16),
        ] {
            let [first, second] = write(turn);
            let change = Change::new(None, Channel::ThingTurn, [7, first, second]);
            let (name, found) = read(&change).unwrap();
            assert_eq!(name, 7);
            for way in [Vec3::X, Vec3::Y, Vec3::Z] {
                let off = (found * place(way)).angle_between(place(turn * way));
                assert!(off.to_degrees() < 0.05, "{turn} is off by {off}");
            }
        }
        // Zeros are no rotation.
        let broken = Change::new(None, Channel::ThingTurn, [0; 3]);
        assert_eq!(read(&broken), None);
    }
}
