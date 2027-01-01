//! Checks that everything is easy to read, whatever is behind the glass.
//!
//! The limits are those of the [Web Content Accessibility Guidelines][WCAG].
//!
//! [WCAG]: https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html

mod desk;

use lycan_window::{MainWindow, Mark, Show, Spot, Symbol, Theme};
use slint::{
    Color, ComponentHandle, Image, Model, ModelRc, PhysicalSize, Rgb8Pixel, SharedPixelBuffer,
    VecModel,
};

use self::desk::Desk;

/// Is the least contrast of text.
const TEXT: f32 = 4.5;
/// Is the least contrast of shapes that mean something.
const SHAPE: f32 = 3.0;
/// Is the size of the window for names.
const SIZE: [u32; 2] = [800, 600];
/// Is the room beside a name.
const EDGE: f32 = 8.0;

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
    Desk::open();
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

/// Draws the name of someone on a color, and returns all pixels with the width that it should have.
fn draw_name(name: &str, ground: [u8; 3]) -> (Vec<Rgb8Pixel>, f32) {
    let desk = Desk::open();
    let window = MainWindow::new().expect("the desk should have a window");
    desk.window.set_size(PhysicalSize::new(SIZE[0], SIZE[1]));
    window.set_has_cards(false);
    window.set_measured(name.into());
    let wide = window.get_measured_width();
    let ground = SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(&ground, 1, 1);
    window.set_view(Image::from_rgb8(ground));
    let show = window.global::<Show>();
    show.set_has_recording(true);
    let mark = Mark {
        width: wide + 2.0 * EDGE,
        height: 24.0,
        symbol: Symbol::None,
        text: name.into(),
        is_visible: true,
        ..Mark::default()
    };
    show.set_marks(ModelRc::new(VecModel::from(vec![mark])));
    let spot = Spot {
        x: 300.0,
        y: 300.0,
        z: 0.0,
    };
    show.set_mark_spots(ModelRc::new(VecModel::from(vec![spot])));
    window.show().expect("the desk should show its window");
    let mut pixels = vec![Rgb8Pixel::default(); (SIZE[0] * SIZE[1]) as usize];
    let is_drawn = desk.window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, SIZE[0] as usize);
    });
    assert!(is_drawn);
    (pixels, wide)
}

/// Returns a test that draws in a thread of its own, because each has only one desk.
fn name_on(name: &'static str, ground: [u8; 3]) -> (Vec<Rgb8Pixel>, f32) {
    let drawing = std::thread::spawn(move || draw_name(name, ground));
    drawing.join().expect("the name should be drawn")
}

#[test]
fn names_are_readable_on_everything() {
    let name = "Hilltop_Mouse 27";
    let wide = SIZE[0] as usize;
    // On black, only the letters are bright.
    let (letters, _) = name_on(name, [0; 3]);
    let is_letter = |at: usize| letters[at].g > 230;
    let is_apart = |at: usize| letters[at].g < 25;
    for ground in [
        [255, 255, 255],
        [226, 205, 160],
        [150, 195, 235],
        [120, 215, 220],
    ] {
        let (pixels, _) = name_on(name, ground);
        let color = |at: usize| Color::from_rgb_u8(pixels[at].r, pixels[at].g, pixels[at].b);
        let mut contrasts = Vec::new();
        for at in (2 * wide..pixels.len() - 2 * wide).filter(|at| is_letter(*at)) {
            let sides = [
                [at - 1, at - 2],
                [at + 1, at + 2],
                [at - wide, at - 2 * wide],
                [at + wide, at + 2 * wide],
            ];
            for [near, far] in sides.into_iter().filter(|[_, far]| is_apart(*far)) {
                // Most letters end with a pixel that is only partly covered.
                let edge = contrast(color(at), color(near)).max(contrast(color(at), color(far)));
                contrasts.push(edge);
            }
        }
        contrasts.sort_by(f32::total_cmp);
        let [worst, middle] = [contrasts.len() / 10, contrasts.len() / 2].map(|at| contrasts[at]);
        println!(
            "{ground:?}: {} edges, half above {middle}, 90 % above {worst}",
            contrasts.len()
        );
        assert!(
            middle > 7.0 && worst > TEXT,
            "{middle} and {worst} on {ground:?}"
        );
    }
}

#[test]
fn a_name_is_as_wide_as_it_was_measured() {
    let (pixels, wide) = name_on("WWWWWiiiii", [0; 3]);
    let bright = pixels.iter().enumerate().filter(|(_, pixel)| pixel.g > 60);
    let columns = bright.map(|(at, _)| at % SIZE[0] as usize);
    let (first, last) = columns.fold((usize::MAX, 0), |(first, last), column| {
        (first.min(column), last.max(column))
    });
    let drawn = (last + 1 - first) as f32;
    assert!((drawn - wide).abs() < 3.0, "{drawn} instead of {wide}");
    assert!((first as f32 - 300.0 - EDGE).abs() < 3.0);
}

#[test]
fn nearer_names_cover_others_whatever_their_row() {
    let draw = |heights: [f32; 2]| {
        let drawing = std::thread::spawn(move || {
            let desk = Desk::open();
            let window = MainWindow::new().expect("the desk should have a window");
            desk.window.set_size(PhysicalSize::new(SIZE[0], SIZE[1]));
            window.set_has_cards(false);
            let show = window.global::<Show>();
            show.set_has_recording(true);
            let marks = ["MMMM", "iiii"].map(|text| Mark {
                width: 80.0,
                height: 24.0,
                text: text.into(),
                is_visible: true,
                ..Mark::default()
            });
            show.set_marks(ModelRc::new(VecModel::from(marks.to_vec())));
            let spots = ModelRc::new(VecModel::from(vec![Spot::default(); 2]));
            show.set_mark_spots(ModelRc::clone(&spots));
            window.show().expect("the desk should show its window");
            let mut pixels = vec![Rgb8Pixel::default(); (SIZE[0] * SIZE[1]) as usize];
            let mut draw = || {
                desk.window.draw_if_needed(|renderer| {
                    renderer.render(&mut pixels, SIZE[0] as usize);
                });
            };
            draw();
            // People change their order while their names are there already.
            for (row, z) in heights.into_iter().enumerate() {
                let [x, y] = [300.0; 2];
                spots.set_row_data(row, Spot { x, y, z });
            }
            draw();
            pixels
        });
        drawing.join().expect("the names should be drawn")
    };
    assert!(draw([0.0, 1.0]) != draw([1.0, 0.0]));
}
