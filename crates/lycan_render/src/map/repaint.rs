//! Replaces the pictures of the map and of characters by sharper or simpler ones.

use bevy::prelude::*;

use super::characters::Cast;
use super::land::{Land, Stock};
use super::ready::image;
use super::sprites::effects::Specks;

/// Has textures in the form that Bevy needs, in the order of those that they replace.
#[derive(Debug)]
pub struct Repaint(pub(super) Vec<Image>);

impl Repaint {
    /// Prepares the textures of a map or a wardrobe, which has to be read from the same files.
    #[must_use]
    pub fn new(textures: Vec<lycan_map::Texture>) -> Self {
        Repaint(textures.into_iter().map(image).collect())
    }

    /// Replaces the pictures that Bevy has.
    fn replace(self, old: &[Handle<Image>], images: &mut Assets<Image>) {
        if self.0.len() != old.len() {
            warn!("The files of the game changed, so the textures stay as they are");
            return;
        }
        for (old, new) in old.iter().zip(self.0) {
            // What surrounds everything always has the same size, and more than materials use it.
            if new.texture_view_descriptor.is_none() {
                // This only fails for a picture that is gone.
                let _ = images.insert(old, new);
            }
        }
    }
}

/// Puts new pictures in the place of the old ones, and lets all materials use them.
pub(super) fn repaint(
    mut land: ResMut<Land>,
    mut cast: ResMut<Cast>,
    mut stock: Stock,
    mut specks: ResMut<Assets<Specks>>,
    mut is_new: Local<bool>,
) {
    // Bevy may prepare materials before pictures that came in the same frame.
    if std::mem::take(&mut *is_new) {
        stock.renew();
        specks.iter_mut().for_each(|_| ());
        land.bypass_change_detection().refresh();
    }
    let map = land.bypass_change_detection().repainted();
    let clothes = cast.bypass_change_detection().repainted();
    for (new, old) in [map, clothes].into_iter().flatten() {
        new.replace(old, &mut stock.images);
        *is_new = true;
    }
}
