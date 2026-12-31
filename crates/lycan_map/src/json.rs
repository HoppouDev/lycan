//! Reads the values that the game writes into its JSON.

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
    let mut bytes = id.to_be_bytes();
    // The first three parts are numbers, and the others are bytes.
    bytes[..4].reverse();
    bytes[4..6].reverse();
    bytes[6..8].reverse();
    Some(bytes)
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
