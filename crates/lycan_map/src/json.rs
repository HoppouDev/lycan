//! Reads and writes the values that the game has in its JSON.

use glam::{Affine3A, Quat, Vec3};
use serde_json::Value;

use crate::error::Error;

/// Returns the values of a list, or none for anything else.
pub(crate) fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// Returns the name of a file, which older files have without its id.
pub(crate) fn path(value: &Value) -> Option<&str> {
    value["Path"].as_str().or(value.as_str())
}

/// Returns the name of a texture, which is either a file or made from a picture.
pub(crate) fn texture(value: &Value) -> Option<&str> {
    value["compiled"].as_str().or_else(|| path(value))
}

/// Returns the texture of a component that shows a picture on particles.
pub(crate) fn sprite(component: &Value) -> Option<&str> {
    let animations = &component["Sprite"]["data"]["Animations"];
    texture(&animations[0]["Frames"][0]["Texture"])
}

/// Returns whether a component lets its model throw a shadow.
pub(crate) fn casts_shadow(shown: &Value) -> bool {
    shown["RenderType"] != "Off"
}

/// Reads a number that has to be there.
pub(crate) fn number(values: &Value, name: &'static str) -> Result<f32, Error> {
    let number = values[name].as_f64().map(|number| number as f32);
    number
        .filter(|number| number.is_finite())
        .ok_or(Error::Missing(name))
}

/// Reads numbers with commas in between.
pub(crate) fn numbers<const N: usize>(value: &Value) -> Option<[f32; N]> {
    let numbers = value.as_str()?.split(',');
    let numbers: Option<Vec<f32>> = numbers.map(|number| number.trim().parse().ok()).collect();
    numbers?.try_into().ok()
}

/// Reads an id into the order in which .NET keeps its bytes.
pub(crate) fn id(text: &str) -> Option<[u8; 16]> {
    let id = u128::from_str_radix(&text.replace('-', ""), 16).ok()?;
    Some(swapped(id.to_be_bytes()))
}

/// Writes an id in the way in which [`id`] reads it.
pub(crate) fn id_text(id: [u8; 16]) -> String {
    let text = format!("{:032x}", u128::from_be_bytes(swapped(id)));
    let parts = [0..8, 8..12, 12..16, 16..20, 20..32];
    parts.map(|part| &text[part]).join("-")
}

/// Turns around the first three parts of an id, which are numbers, while the others are bytes.
fn swapped(mut id: [u8; 16]) -> [u8; 16] {
    id[..4].reverse();
    id[4..6].reverse();
    id[6..8].reverse();
    id
}

/// Returns a rotation, which is none for numbers that can't be one.
pub(crate) fn turn(numbers: [f32; 4]) -> Quat {
    let turn = Quat::from_array(numbers).normalize();
    if turn.is_finite() {
        turn
    } else {
        Quat::IDENTITY
    }
}

/// Returns where an object is, compared with the one that it is in.
pub(crate) fn transform(object: &Value) -> Affine3A {
    let scale = numbers(&object["Scale"]).map_or(Vec3::ONE, Vec3::from_array);
    let turn = numbers(&object["Rotation"]).map_or(Quat::IDENTITY, turn);
    let place = numbers(&object["Position"]).map_or(Vec3::ZERO, Vec3::from_array);
    Affine3A::from_scale_rotation_translation(scale, turn, place)
}

/// Writes where an object is, in the way in which [`transform`] reads it.
pub(crate) fn set_transform(object: &mut Value, place: &Affine3A) {
    fn text<const N: usize>(numbers: [f32; N]) -> Value {
        numbers.map(|number| number.to_string()).join(",").into()
    }
    let (scale, turn, place) = place.to_scale_rotation_translation();
    object["Scale"] = text(scale.to_array());
    object["Rotation"] = text(turn.to_array());
    object["Position"] = text(place.to_array());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_ids_that_it_writes() {
        let text = "1a7457dc-bd79-4234-96df-25f8884e8393";
        let bytes = id(text).unwrap();
        assert_eq!(bytes[..8], [0xdc, 0x57, 0x74, 0x1a, 0x79, 0xbd, 0x34, 0x42]);
        assert_eq!(id_text(bytes), text);
        assert_eq!(id_text([0; 16]), "00000000-0000-0000-0000-000000000000");
    }
}
