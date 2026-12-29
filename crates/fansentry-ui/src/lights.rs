//! The laptop drawn in the page of the keyboard light: the keys of each zone, seen in perspective.
//!
//! It is a drawing, not the exact layout of any laptop.

use crate::ui::{MainWindow, ZoneArt};
use fansentry_lights::ZONES;
use slint::{ModelRc, SharedString, VecModel};
use std::fmt::Write;

/// Half the width of the base at the hinge and at the front, and how far apart they are, as in
/// `lights.slint`.
const FAR: f32 = 178.0;
const NEAR: f32 = 208.0;
const DEPTH: f32 = 150.0;
/// Where the keyboard is on the base: 0 to 1, from left to right and from the hinge to the front.
const LEFT: f32 = 0.05;
const RIGHT: f32 = 0.95;
const TOP: f32 = 0.1;
const BOTTOM: f32 = 0.67;
/// Widths of the keys in each row. The last four are the numbers, after a gap.
const ROWS: [&[f32]; 6] = [
    &[1.0; 19],
    &[
        1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.0, 1.0, 1.0, 1.0, 1.0,
    ],
    &[
        1.5, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.5, 1.0, 1.0, 1.0, 1.0,
    ],
    &[
        1.75, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.25, 1.0, 1.0, 1.0, 1.0,
    ],
    &[
        2.25, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.75, 1.0, 1.0, 1.0, 1.0,
    ],
    &[
        1.25, 1.0, 1.0, 1.25, 5.5, 1.0, 1.0, 1.0, 1.0, 1.0, 2.0, 1.0, 1.0,
    ],
];
const LETTERS: f32 = 15.0;
const GAP: f32 = 0.3;
const UNITS: f32 = LETTERS + GAP + 4.0;
/// Where each zone ends: the letters in three equal parts, and then the numbers.
const ENDS: [f32; ZONES] = [5.0, 10.0, LETTERS + GAP / 2.0, UNITS];

/// A point of the base on the drawing. What is farther away gets smaller.
fn project(u: f32, v: f32) -> (f32, f32) {
    let half = 1.0 / (1.0 / FAR - v * (1.0 / FAR - 1.0 / NEAR));
    let y = (half - FAR) / (NEAR - FAR) * DEPTH;
    (NEAR + (u * 2.0 - 1.0) * half, y)
}

/// The way back, for the mouse.
fn unproject(x: f32, y: f32) -> (f32, f32) {
    let half = FAR + y / DEPTH * (NEAR - FAR);
    let v = (1.0 / FAR - 1.0 / half) / (1.0 / FAR - 1.0 / NEAR);
    (((x - NEAR) / half + 1.0) / 2.0, v)
}

/// A rectangle of the base with round corners, as commands of a path.
fn shape(path: &mut String, (u0, v0): (f32, f32), (u1, v1): (f32, f32), round: f32) {
    let corners = [(u0, v0), (u1, v0), (u1, v1), (u0, v1)].map(|(u, v)| project(u, v));
    let toward = |a: (f32, f32), b: (f32, f32)| {
        let long = (b.0 - a.0).hypot(b.1 - a.1);
        let t = (round / long).min(0.5);
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    };
    for i in 0..4 {
        let (at, before, after) = (corners[i], corners[(i + 3) % 4], corners[(i + 1) % 4]);
        let (from, to) = (toward(at, before), toward(at, after));
        let command = if i == 0 { 'M' } else { 'L' };
        let _ = write!(
            path,
            "{command}{:.2} {:.2}Q{:.2} {:.2} {:.2} {:.2}",
            from.0, from.1, at.0, at.1, to.0, to.1
        );
    }
    path.push('Z');
}

type Point = (f32, f32);

/// Each key as its zone and its corners.
fn keys() -> Vec<(usize, Point, Point)> {
    let (wide, high) = ((RIGHT - LEFT) / UNITS, (BOTTOM - TOP) / 5.6);
    let mut keys = Vec::new();
    for (row, widths) in ROWS.iter().enumerate() {
        // The first row is lower than the others.
        let (y, tall) = if row == 0 {
            (0.0, 0.6)
        } else {
            (row as f32 - 0.4, 1.0)
        };
        let mut x = 0.0;
        for width in *widths {
            if x == LETTERS {
                x += GAP;
            }
            let zone = zone_of(x + width / 2.0);
            keys.push((
                zone,
                (LEFT + (x + 0.08) * wide, TOP + (y + 0.07) * high),
                (
                    LEFT + (x + width - 0.08) * wide,
                    TOP + (y + tall - 0.07) * high,
                ),
            ));
            x += width;
        }
    }
    keys
}

/// How far each layer of light goes past the keys. Together they fade out.
const SPREAD: [f32; 7] = [0.006, 0.011, 0.016, 0.022, 0.028, 0.035, 0.042];

/// The zone at a place of the keyboard, in widths of a key.
fn zone_of(x: f32) -> usize {
    let zone = ENDS.iter().position(|end| x < *end);
    zone.unwrap_or(ZONES - 1)
}

fn art() -> [ZoneArt; ZONES] {
    let mut keys_of: [String; ZONES] = Default::default();
    let mut marks: [String; ZONES] = Default::default();
    let mut plates: [String; ZONES] = Default::default();
    let unit = (RIGHT - LEFT) / UNITS;
    for (zone, from, to) in keys() {
        shape(&mut keys_of[zone], from, to, 2.0);
        // The light under a key ends with it, so that no key is cut between two zones.
        let (x, y) = (0.09 * unit, 0.014);
        let around = ((from.0 - x, from.1 - y), (to.0 + x, to.1 + y));
        shape(&mut plates[zone], around.0, around.1, 0.1);
        // The letter, as a small mark. The space bar has none, and the first row is too low for it.
        let (wide, high) = (to.0 - from.0, to.1 - from.1);
        if wide < 4.0 * unit && high > 0.07 {
            let middle = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
            let (w, h) = (0.1 * unit, 0.11 * high);
            let (a, b) = ((middle.0 - w, middle.1 - h), (middle.0 + w, middle.1 + h));
            shape(&mut marks[zone], a, b, 0.8);
        }
    }
    std::array::from_fn(|zone| {
        let place = |x: f32| LEFT + x * unit;
        let left = place(if zone == 0 { 0.0 } else { ENDS[zone - 1] });
        let right = place(ENDS[zone]);
        // Past the keys only on the outside: between two zones the layers would add up.
        let layer = |past: f32| {
            let mut path = String::new();
            let from = if zone == 0 { left - past } else { left };
            let to = if zone == ZONES - 1 {
                right + past
            } else {
                right
            };
            shape(
                &mut path,
                (from, TOP - past * 1.6),
                (to, BOTTOM + past * 1.6),
                2.0 + past * 120.0,
            );
            SharedString::from(path)
        };
        ZoneArt {
            keys: (&keys_of[zone]).into(),
            marks: (&marks[zone]).into(),
            plate: (&plates[zone]).into(),
            glow: ModelRc::new(VecModel::from(SPREAD.map(layer).to_vec())),
        }
    })
}

/// The zone at a point of the drawing.
fn zone_at(x: f32, y: f32) -> Option<usize> {
    let (u, v) = unproject(x, y);
    let inside = (LEFT..RIGHT).contains(&u) && (TOP - 0.02..BOTTOM + 0.02).contains(&v);
    inside.then(|| zone_of((u - LEFT) / (RIGHT - LEFT) * UNITS))
}

pub fn draw(window: &MainWindow) {
    window.set_zone_art(ModelRc::new(VecModel::from(art().to_vec())));
    let mut touchpad = String::new();
    shape(&mut touchpad, (0.335, 0.735), (0.585, 0.965), 4.0);
    window.set_touchpad(touchpad.into());
    window.on_zone_at(|x, y| zone_at(x, y).map_or(-1, |zone| zone as i32));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_is_as_wide_as_the_keyboard() {
        for row in ROWS {
            assert_eq!(row.iter().sum::<f32>(), LETTERS + 4.0);
            // The numbers start after the letters, and no key crosses the gap.
            let mut x = 0.0;
            assert!(row.iter().any(|w| {
                x += w;
                x == LETTERS
            }));
        }
    }

    #[test]
    fn a_click_in_the_middle_of_a_narrow_key_picks_its_zone() {
        for (zone, from, to) in keys() {
            let (x, y) = project((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
            assert_eq!(zone_at(x, y), Some(zone));
        }
        // The hinge, the touchpad and the edges are not keys.
        for (x, y) in [(208.0, 0.0), (190.0, 130.0), (2.0, 60.0), (414.0, 60.0)] {
            assert_eq!(zone_at(x, y), None);
        }
    }
}
