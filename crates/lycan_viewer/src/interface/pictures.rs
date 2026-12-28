//! Offers sizes for pictures, and shows where they are.

use bevy::math::UVec2;
use lycan_window::{MainWindow, Show};
use slint::{ComponentHandle, SharedString};

use super::actions::PICTURES;
use super::desk::Desk;
use super::parts::model;
use crate::picture::show_folder;
use crate::settings::PictureSize;
use crate::status::Status;

impl Desk {
    /// Lets the user choose the size of a picture.
    pub(super) fn open_pictures(&self, window: &MainWindow) {
        let size = window.window().size();
        let sizes = PICTURES.map(|picture| {
            let pixels = picture.pixels(UVec2::new(size.width, size.height));
            let name = match picture {
                PictureSize::View => "Like the view",
                PictureSize::Uhd => "4K",
                PictureSize::Uhd2 => "8K",
            };
            SharedString::from(format!("{name}, {} \u{d7} {}", pixels.x, pixels.y))
        });
        window.global::<Show>().set_picture_sizes(model(sizes));
        window.invoke_open_pictures();
    }

    /// Shows the folder with the pictures in the file manager.
    pub(super) fn show_pictures(&self) {
        if let Err(e) = show_folder() {
            self.say(Status::Problem(format!(
                "Can't open the folder with the pictures: {e}"
            )));
        }
    }
}
