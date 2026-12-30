//! Knows which object of the map someone looks at more closely, and marks it in the view.

use bevy::prelude::*;
use lycan_render::Objects;
use lycan_render::colors::color;

use crate::camera::Stir;
use crate::people::CORAL;
use crate::settings::Settings;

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
