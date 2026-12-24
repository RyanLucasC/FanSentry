//! The picture of the color wheel, drawn in the size it has on the screen.

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

pub fn picture(side: u32) -> Image {
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
    let half = side as f32 / 2.0;
    for (i, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let x = (i as u32 % side) as f32 + 0.5 - half;
        let y = (i as u32 / side) as f32 + 0.5 - half;
        let distance = x.hypot(y);
        let [r, g, b] = pure(y.atan2(x).to_degrees().rem_euclid(360.0))
            .map(|c| 255.0 * (1.0 - (1.0 - c) * (distance / half).min(1.0)));
        // One pixel of soft edge.
        let a = (half - distance).clamp(0.0, 1.0) * 255.0;
        *pixel = Rgba8Pixel::new(r as u8, g as u8, b as u8, a as u8);
    }
    Image::from_rgba8(buffer)
}

/// The purest color of a hue, in degrees, with each channel from 0 to 1.
pub fn pure(hue: f32) -> [f32; 3] {
    [0.0, 240.0, 120.0].map(|shift| {
        let from = ((hue + shift).rem_euclid(360.0) - 180.0).abs();
        (from / 60.0 - 1.0).clamp(0.0, 1.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hues_match_the_usual_circle() {
        assert_eq!(pure(0.0), [1.0, 0.0, 0.0]);
        assert_eq!(pure(60.0), [1.0, 1.0, 0.0]);
        assert_eq!(pure(120.0), [0.0, 1.0, 0.0]);
        assert_eq!(pure(240.0), [0.0, 0.0, 1.0]);
    }
}
