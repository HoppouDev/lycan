//! Knows which object of the map someone looks at more closely, marks it in the view, and changes it.

pub(crate) mod handles;
pub(crate) mod remote;

use bevy::prelude::*;
use lycan_render::Objects;
use lycan_render::colors::color;
use lycan_window::Field;

use crate::camera::Stir;
use crate::people::CORAL;
use crate::settings::Settings;

/// Is how far from the middle of the map objects can go, in inches.
const FARTHEST: f32 = 1e5;
/// Are the sizes that objects can have.
const SIZES: std::ops::RangeInclusive<f32> = 0.01..=1000.0;

/// Has what is picked while the list shows objects.
#[derive(Debug, Default, Resource)]
pub(crate) struct Inspector {
    /// Says whether the list shows objects, and clicks pick them instead of people.
    pub(crate) is_open: bool,
    picked: Option<usize>,
}

impl Inspector {
    /// Returns the object that is picked, unless the list shows people.
    pub(crate) fn picked(&self) -> Option<usize> {
        self.picked.filter(|_| self.is_open)
    }

    pub(crate) fn pick(&mut self, object: Option<usize>) {
        self.picked = object;
    }
}

/// Asks for another number of an object.
#[derive(Clone, Copy, Debug, Message)]
pub(crate) struct Edit {
    pub(crate) object: usize,
    pub(crate) field: Field,
    pub(crate) number: f32,
}

impl Edit {
    /// Reads what someone typed into a field, and goes some steps on from there.
    pub(crate) fn read(object: i32, field: Field, text: &str, steps: i32) -> Option<Edit> {
        let step = match field {
            Field::Size => 0.1,
            _ => 1.0,
        };
        // Other languages write numbers with a comma.
        let number: f32 = text.trim().replace(',', ".").parse().ok()?;
        let number = number + steps as f32 * step;
        let is_fine = match field {
            Field::Size => SIZES.contains(&number),
            _ => number.abs() <= FARTHEST,
        };
        is_fine.then_some(Edit {
            object: usize::try_from(object).ok()?,
            field,
            number,
        })
    }

    /// Changes a place on the map.
    fn change(&self, place: &mut Transform) {
        let number = self.number;
        let mut angles = angles(place.rotation);
        match self.field {
            Field::X => place.translation.x = number,
            Field::Y => place.translation.y = number,
            Field::Z => place.translation.z = number,
            Field::Pitch => angles.x = number,
            Field::Yaw => angles.y = number,
            Field::Roll => angles.z = number,
            Field::Size => place.scale *= number / size(place),
        }
        if matches!(self.field, Field::Pitch | Field::Yaw | Field::Roll) {
            let [pitch, yaw, roll] = angles.to_array().map(f32::to_radians);
            place.rotation = Quat::from_euler(EulerRot::ZYX, yaw, pitch, roll);
        }
    }
}

/// Returns the pitch, the yaw and the roll in degrees, as the s&box editor shows them.
pub(crate) fn angles(turn: Quat) -> Vec3 {
    let (yaw, pitch, roll) = turn.to_euler(EulerRot::ZYX);
    vec3(pitch, yaw, roll).map(f32::to_degrees)
}

/// Returns how large something is, which is the largest one if that differs between its axes.
pub(crate) fn size(place: &Transform) -> f32 {
    place.scale.abs().max_element().max(1e-6)
}

/// Changes the numbers of objects.
pub(crate) fn edit(mut edits: MessageReader<Edit>, mut objects: ResMut<Objects>) {
    for edit in edits.read() {
        if let Some(mut place) = objects.place(edit.object) {
            edit.change(&mut place);
            objects.put(edit.object, &place);
        }
    }
}

/// Forgets the picked object with its map.
pub(crate) fn forget(objects: Res<Objects>, mut inspector: ResMut<Inspector>) {
    if objects.is_changed()
        && inspector
            .picked
            .is_some_and(|picked| objects.get(picked).is_none())
    {
        inspector.picked = None;
    }
}

/// Draws a box around the picked object.
pub(crate) fn mark(
    inspector: Res<Inspector>,
    objects: Res<Objects>,
    settings: Res<Settings>,
    mut last: Local<Option<Transform>>,
    mut stir: ResMut<Stir>,
    mut gizmos: Gizmos,
) {
    let picked = inspector.picked().filter(|_| settings.has_map);
    let space = picked.and_then(|picked| objects.space(picked));
    // Without this, a view that rests would keep the old box.
    if std::mem::replace(&mut *last, space) != space {
        stir.0 = true;
    }
    if let Some(space) = space {
        gizmos.cube(space, color(CORAL));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_mean_the_same_as_in_the_editor() {
        let turned = |field, number| {
            let mut place = Transform::default();
            let edit = Edit {
                object: 0,
                field,
                number,
            };
            edit.change(&mut place);
            place.rotation
        };
        // North is to the left of east, and a positive pitch looks down.
        assert!((turned(Field::Yaw, 90.0) * Vec3::X).distance(Vec3::Y) < 1e-6);
        assert!((turned(Field::Pitch, 90.0) * Vec3::X).distance(Vec3::NEG_Z) < 1e-6);
        assert!((turned(Field::Roll, 90.0) * Vec3::Y).distance(Vec3::Z) < 1e-6);
        let turn = Quat::from_euler(EulerRot::ZYX, 0.7, -0.3, 1.1);
        let expected = vec3(-0.3, 0.7, 1.1).map(f32::to_degrees);
        assert!(angles(turn).distance(expected) < 1e-3);
    }

    #[test]
    fn only_numbers_that_make_sense_are_read() {
        let read = |field, text: &str, steps| Edit::read(3, field, text, steps).map(|e| e.number);
        assert_eq!(read(Field::X, " -12,5", 0), Some(-12.5));
        assert_eq!(read(Field::Yaw, "90", -2), Some(88.0));
        assert_eq!(read(Field::Size, "1.5", 1), Some(1.6));
        for (field, text, steps) in [
            (Field::X, "", 0),
            (Field::X, "far", 1),
            (Field::X, "inf", 0),
            (Field::X, "NaN", 0),
            (Field::Size, "0", 0),
            (Field::Size, "0.1", -1),
        ] {
            assert_eq!(read(field, text, steps), None, "{text}");
        }
    }

    #[test]
    fn a_new_size_keeps_the_form() {
        let mut place = Transform::from_scale(vec3(1.0, 4.0, 2.0));
        let edit = Edit::read(0, Field::Size, "2", 0).unwrap();
        edit.change(&mut place);
        assert_eq!(place.scale, vec3(0.5, 2.0, 1.0));
    }
}
