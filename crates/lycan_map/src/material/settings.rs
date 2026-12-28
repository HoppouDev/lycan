//! Reads the settings of a material, whose names are those of the shaders of the game.

use glam::{Vec3, Vec4, Vec4Swizzles};
use heatel::kv3::Value;

use crate::error::Error;
use crate::folders::Folders;
use crate::kv3;
use crate::resource::Resource;
use crate::texture;

/// Has the settings of a material, which are lists of names and values.
pub(super) struct Settings(Value);

impl Settings {
    pub(super) fn open(folders: &Folders, name: &str) -> Result<Self, Error> {
        let path = folders.path(name).ok_or(Error::Missing("material"))?;
        Ok(Settings(kv3::read(Resource::open(&path)?.block("DATA")?)?))
    }

    /// Returns the name of the shader without its folder and its ending.
    pub(super) fn shader(&self) -> &str {
        let path = self.0.get("m_shaderName").and_then(Value::as_str);
        let path = path.unwrap_or_default();
        let name = path.rsplit('/').next().unwrap_or_default();
        name.split('.').next().unwrap_or_default()
    }

    fn find(&self, list: &str, value: &str, name: &str) -> Option<&Value> {
        let mut settings = self.0.get(list)?.as_array()?.iter();
        let is_it = |setting: &&Value| setting.get("m_name").and_then(Value::as_str) == Some(name);
        settings.find(is_it)?.get(value)
    }

    fn number(&self, list: &str, value: &str, name: &str) -> Option<f32> {
        self.find(list, value, name)?
            .as_f64()
            .map(|number| number as f32)
    }

    pub(super) fn is_on(&self, name: &str) -> bool {
        self.number("m_intParams", "m_nValue", name)
            .is_some_and(|on| on > 0.0)
    }

    pub(super) fn float(&self, name: &str) -> Option<f32> {
        self.number("m_floatParams", "m_flValue", name)
    }

    pub(super) fn texture(&self, name: &str) -> Option<String> {
        self.find("m_textureParams", "m_pValue", name)?
            .as_str()
            .map(str::to_owned)
    }

    pub(super) fn vector(&self, name: &str) -> Option<Vec4> {
        let parts = self.find("m_vectorParams", "m_value", name)?.as_array()?;
        let part = |i: usize| parts.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        Some(Vec4::new(part(0), part(1), part(2), part(3)))
    }

    pub(super) fn float_or(&self, name: &str, default: f32) -> f32 {
        self.float(name).unwrap_or(default)
    }

    /// Returns a color as it is in the file, which most shaders of the game take for linear.
    pub(super) fn color(&self, name: &str) -> Option<Vec3> {
        self.vector(name).map(|color| color.xyz())
    }

    /// Returns the average color of one of its textures.
    pub(super) fn average(&self, folders: &Folders, texture: &str) -> Option<Vec3> {
        let path = folders.path(&self.texture(texture)?)?;
        let color = texture::average(&Resource::open(&path).ok()?).ok()?;
        Some(Vec3::from_array(color))
    }
}
