//! Checks that everything is easy to read, whatever is behind the glass.
//!
//! The limits are those of the [Web Content Accessibility Guidelines][WCAG].
//!
//! [WCAG]: https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html

use std::rc::Rc;

use lycan_window::{MainWindow, Theme};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{Color, ComponentHandle, PlatformError};

/// Is the least contrast of text.
const TEXT: f32 = 4.5;
/// Is the least contrast of shapes that mean something.
const SHAPE: f32 = 3.0;

/// Opens windows that nobody sees.
struct Desk;

impl Platform for Desk {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

/// Returns a color that lies over another one.
fn over(front: Color, back: Color) -> Color {
    let share = f32::from(front.alpha()) / 255.0;
    let mix = |front: u8, back: u8| {
        (f32::from(front) * share + f32::from(back) * (1.0 - share)).round() as u8
    };
    Color::from_rgb_u8(
        mix(front.red(), back.red()),
        mix(front.green(), back.green()),
        mix(front.blue(), back.blue()),
    )
}

fn contrast(a: Color, b: Color) -> f32 {
    let brightness = |color: Color| {
        let [red, green, blue] = [color.red(), color.green(), color.blue()].map(|value| {
            let value = f32::from(value) / 255.0;
            match value <= 0.04045 {
                true => value / 12.92,
                false => ((value + 0.055) / 1.055).powf(2.4),
            }
        });
        0.2126 * red + 0.7152 * green + 0.0722 * blue + 0.05
    };
    let (a, b) = (brightness(a), brightness(b));
    a.max(b) / a.min(b)
}

#[test]
fn everything_stands_out_from_what_is_behind_it() {
    slint::platform::set_platform(Box::new(Desk)).unwrap();
    let window = MainWindow::new().unwrap();
    let theme = window.global::<Theme>();
    let scheme = theme.get_scheme();
    // The brightest voxels are the last color of Viridis.
    let voxels = Color::from_rgb_u8(253, 231, 37);
    let backs = [
        theme.get_night(),
        // Menus and dialogs lie over the text of other cards.
        over(theme.get_glass(), theme.get_text()),
        over(theme.get_glass(), voxels),
        over(theme.get_label(), voxels),
    ];
    for back in backs {
        for text in [
            theme.get_text(),
            theme.get_quiet(),
            theme.get_accent(),
            theme.get_you(),
            scheme.error,
        ] {
            let contrast = contrast(text, back);
            assert!(contrast >= TEXT, "{text} on {back} has {contrast}");
        }
        let contrast = contrast(scheme.outline, back);
        assert!(contrast >= SHAPE, "the outline on {back} has {contrast}");
    }
    let night = theme.get_night();
    for shape in [theme.get_accent(), theme.get_graph()] {
        // The line of the picked person has an edge of this color on the graph.
        let contrast = contrast(shape, night);
        assert!(contrast >= SHAPE, "{shape} on {night} has {contrast}");
    }
    for (text, back) in [
        (theme.get_on_picked(), theme.get_picked()),
        (scheme.onPrimary, scheme.primary),
        (scheme.inverseOnSurface, scheme.inverseSurface),
    ] {
        let contrast = contrast(text, back);
        assert!(contrast >= TEXT, "{text} on {back} has {contrast}");
    }
}
