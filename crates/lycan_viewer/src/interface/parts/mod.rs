//! Has the parts of the window, which show the world and change with it.

pub(crate) mod marks;
pub(crate) mod objects;
pub(crate) mod people;
pub(crate) mod player;
pub(crate) mod voxels;

mod message;
mod person;

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use lycan_window::{MainWindow, Show};
use slint::{ComponentHandle, Model, ModelRc, VecModel, Weak};

use crate::interface::keys;

/// Is the window, which only the main thread can use.
///
/// It is weak because the window owns the world.
pub(crate) struct Front(Weak<MainWindow>);

impl Front {
    /// Returns the window while it exists.
    pub(crate) fn window(&self) -> Option<MainWindow> {
        self.0.upgrade()
    }
}

/// Lets the window show a world.
pub(crate) fn add(app: &mut App, window: &MainWindow) {
    let show = window.global::<Show>();
    show.set_rows(model([]));
    show.set_objects(model([]));
    show.set_marks(model([]));
    show.set_mark_spots(model([]));
    show.set_events(model([]));
    show.set_ticks(model([]));
    show.set_visits(model([]));
    show.set_keys(keys::help());
    player::prepare(&show);
    voxels::prepare(&show);
    app.insert_non_send(Front(window.as_weak()))
        .init_resource::<people::List>()
        .init_resource::<objects::Catalog>()
        .init_resource::<marks::Marks>()
        .init_resource::<player::Hovered>()
        .add_message::<people::Search>()
        .add_systems(Update, marks::click.before(crate::figures::move_figures))
        .add_systems(
            Last,
            (
                message::show_title,
                message::show_status,
                people::search,
                people::arrange,
                people::show,
                people::show_events,
                person::show,
                (
                    objects::search,
                    objects::arrange,
                    objects::show,
                    objects::show_picked,
                )
                    .chain(),
                player::show_time,
                player::draw,
                player::show_range,
                player::show_visits,
                voxels::show_settings,
                voxels::show_legend,
                voxels::show_scale,
                marks::place,
            )
                .chain()
                .after(crate::camera::measure),
        );
}

/// Returns a list that Slint can show.
pub(crate) fn model<T: Clone + 'static>(rows: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from_iter(rows))
}

/// Changes only the rows of a list that differ, because each change draws the window again.
///
/// New rows exist from the next frame on, which this asks for.
fn fill<T: Clone + PartialEq + 'static>(
    model: &ModelRc<T>,
    rows: Vec<T>,
    redraw: &mut MessageWriter<RequestRedraw>,
) {
    let Some(model) = model.as_any().downcast_ref::<VecModel<T>>() else {
        return;
    };
    if model.row_count() != rows.len() {
        redraw.write(RequestRedraw);
    }
    for index in (rows.len()..model.row_count()).rev() {
        model.remove(index);
    }
    for (index, row) in rows.into_iter().enumerate() {
        match model.row_data(index) {
            Some(old) if old == row => {}
            Some(_) => model.set_row_data(index, row),
            None => model.push(row),
        }
    }
}
