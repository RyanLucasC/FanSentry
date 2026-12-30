//! The drawn laptop of the page of the keyboard light, handed to the window.

use crate::laptop::{self, Picture};
use crate::ui::{MainWindow, ZoneArt};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::cell::Cell;

const _: () = assert!(laptop::ZONES == fansentry_lights::ZONES);

fn image(picture: &Picture) -> Image {
    let bytes = picture.pixels.as_flattened();
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        bytes,
        picture.width,
        picture.height,
    ))
}

/// Paints it in the size of the screen, unless it already has it.
pub fn draw(window: &MainWindow, drawn: &Cell<f32>) {
    let scale = window.window().scale_factor();
    if drawn.replace(scale) == scale {
        return;
    }
    window.set_laptop(image(&laptop::picture(scale)));
    let zones = laptop::zones(scale).map(|zone| ZoneArt {
        x: zone.at.0 as i32,
        y: zone.at.1 as i32,
        light: image(&zone.light),
        letters: image(&zone.letters),
    });
    window.set_zone_art(ModelRc::new(VecModel::from(zones.to_vec())));
}

pub fn connect(window: &MainWindow) {
    window.on_zone_at(|x, y| laptop::zone_at(x, y).map_or(-1, |zone| zone as i32));
}
