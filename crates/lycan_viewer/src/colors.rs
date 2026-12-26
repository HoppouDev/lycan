//! Has the colors of the view, above all the Viridis scale for time.

use colorous::VIRIDIS;

/// Is a color as red, green and blue.
pub(crate) type Rgb = [u8; 3];

/// Is behind the 3D view, and dark enough for every color of [`heat_at_night`].
pub(crate) const NIGHT: Rgb = [17, 17, 27];
/// Is where the least time starts on the Viridis scale, because everything before is too dark to
/// stand out on [`NIGHT`].
const LEAST_AT_NIGHT: f32 = 1.0 / 3.0;

/// Returns the color for a time from 0 for the least to 1 for the most.
pub(crate) fn heat_at_night(share: f32) -> Rgb {
    let share = LEAST_AT_NIGHT + share.clamp(0.0, 1.0) * (1.0 - LEAST_AT_NIGHT);
    let color = VIRIDIS.eval_continuous(share.into());
    [color.r, color.g, color.b]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_time_stands_out_at_night() {
        // The Web Content Accessibility Guidelines define this for shapes, with a least of 3.
        let brightness = |color: Rgb| {
            let [red, green, blue] = color.map(|value| (f32::from(value) / 255.0).powf(2.2));
            0.2126 * red + 0.7152 * green + 0.0722 * blue + 0.05
        };
        let contrast = brightness(heat_at_night(0.0)) / brightness(NIGHT);
        assert!(contrast >= 3.0, "{contrast}");
    }
}
