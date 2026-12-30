//! The laptop of the page of the keyboard light, painted pixel by pixel in the size it has on the
//! screen: the body, and for each zone the light that leaves the keys and the lit letters.
//!
//! It is a drawing, not the exact layout of any laptop.

/// Parts of the keyboard with their own color.
pub const ZONES: usize = 4;
/// Size of the drawing, as in `lights.slint`.
pub const SIZE: Point = (452.0, 297.0);
const MIDDLE: f32 = SIZE.0 / 2.0;
/// Where the base starts and ends, and half its width at both places.
const HINGE: f32 = 148.0;
const FRONT: f32 = 278.0;
const FAR: f32 = 182.0;
const NEAR: f32 = 210.0;
/// Height of the front of the base.
const LIP: f32 = 6.0;
/// The lid: left and top, right and bottom.
const LID: (Point, Point) = ((MIDDLE - 180.0, 10.0), (MIDDLE + 180.0, 144.0));
/// Where the keyboard is on the base: 0 to 1, from left to right and from the hinge to the front.
const LEFT: f32 = 0.045;
const RIGHT: f32 = 0.955;
const TOP: f32 = 0.1;
const BOTTOM: f32 = 0.68;
const TOUCHPAD: (Point, Point) = ((0.33, 0.745), (0.59, 0.965));

/// Widths of the keys in each row, and what is written on them: a letter, a word or nothing. The last
/// four widths are the numbers, after a gap.
const ROWS: [(&[f32], &str); 6] = [
    (&[1.0; 19], "___________________"),
    (
        &[
            1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.0, 1.0, 1.0, 1.0,
            1.0,
        ],
        "'1234567890-=__/x-",
    ),
    (
        &[
            1.5, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.5, 1.0, 1.0, 1.0,
            1.0,
        ],
        "_QWERTYUIOP'[]789+",
    ),
    (
        &[
            1.75, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.25, 1.0, 1.0, 1.0, 1.0,
        ],
        "_ASDFGHJKL.'_456+",
    ),
    (
        &[
            2.25, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.75, 1.0, 1.0, 1.0, 1.0,
        ],
        "_ZXCVBNM,./_123_",
    ),
    (
        &[
            1.25, 1.0, 1.0, 1.25, 5.5, 1.0, 1.0, 1.0, 1.0, 1.0, 2.0, 1.0, 1.0,
        ],
        "____ __<^>0._",
    ),
];
const LETTERS: f32 = 15.0;
const GAP: f32 = 0.35;
const UNITS: f32 = LETTERS + GAP + 4.0;
/// Rows of keys: the first one is lower than the others.
const LINES: f32 = 5.6;
/// Where each zone ends: the letters in three equal parts, and then the numbers.
const ENDS: [f32; ZONES] = [5.0, 10.0, LETTERS + GAP / 2.0, UNITS];

pub type Point = (f32, f32);
type Color = [f32; 3];
/// How far a color goes into the next zone, at most, in widths of a key.
const MELT: f32 = 3.4;

/// A picture with one color and opacity for each pixel.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[u8; 4]>,
}

/// The light of a zone and its letters, in white, and where they start in the picture.
pub struct Zone {
    pub at: (u32, u32),
    pub light: Picture,
    pub letters: Picture,
}

struct Key {
    zone: usize,
    from: Point,
    to: Point,
    name: char,
}

/// A point of the base on the drawing. What is farther away gets smaller.
fn project((u, v): Point) -> Point {
    let half = 1.0 / (1.0 / FAR - v * (1.0 / FAR - 1.0 / NEAR));
    let y = HINGE + (half - FAR) / (NEAR - FAR) * (FRONT - HINGE);
    (MIDDLE + (u * 2.0 - 1.0) * half, y)
}

/// The way back.
fn unproject((x, y): Point) -> Point {
    let half = FAR + (y - HINGE) / (FRONT - HINGE) * (NEAR - FAR);
    let v = (1.0 / FAR - 1.0 / half) / (1.0 / FAR - 1.0 / NEAR);
    (((x - MIDDLE) / half + 1.0) / 2.0, v)
}

/// Widths and heights of a key around a point of the base: how many pixels each one takes there.
fn grain((u, v): Point) -> Point {
    let (a, b) = (project((u, v - 0.01)), project((u, v + 0.01)));
    let half = (project((1.0, v)).0 - MIDDLE).abs();
    (
        half * 2.0 * (RIGHT - LEFT) / UNITS,
        (b.1 - a.1) / 0.02 * (BOTTOM - TOP) / LINES,
    )
}

/// The same place in widths and heights of a key, from the corner of the keyboard.
fn on_keyboard((u, v): Point) -> Point {
    (
        (u - LEFT) / (RIGHT - LEFT) * UNITS,
        (v - TOP) / (BOTTOM - TOP) * LINES,
    )
}

/// The zone at a place of the keyboard, in widths of a key.
fn zone_of(x: f32) -> usize {
    let zone = ENDS.iter().position(|end| x < *end);
    zone.unwrap_or(ZONES - 1)
}

/// The zone at a point of the drawing.
pub fn zone_at(x: f32, y: f32) -> Option<usize> {
    let (x, y) = on_keyboard(unproject((x, y)));
    let inside = (-0.1..UNITS + 0.1).contains(&x) && (-0.1..LINES + 0.1).contains(&y);
    inside.then(|| zone_of(x))
}

/// Every key, by row, in widths and heights of a key.
fn keys() -> [Vec<Key>; 6] {
    std::array::from_fn(|row| {
        let (widths, names) = ROWS[row];
        let (top, tall) = if row == 0 {
            (0.0, 0.6)
        } else {
            (row as f32 - 0.4, 1.0)
        };
        let mut x = 0.0;
        let key = |(width, name): (&f32, char)| {
            if x == LETTERS {
                x += GAP;
            }
            let from = x;
            x += width;
            Key {
                zone: zone_of(from + width / 2.0),
                from: (from, top),
                to: (x, top + tall),
                name,
            }
        };
        widths.iter().zip(names.chars()).map(key).collect()
    })
}

/// The lines of a letter, as pairs of digits: 0 to 4 across and 0 to 6 down.
fn strokes(name: char) -> &'static str {
    match name {
        'A' => "062046/1434",
        'B' => "00063645443303/3342413000",
        'C' => "4130100105163645",
        'D' => "00062645412000",
        'E' => "40000646/0333",
        'F' => "400006/0333",
        'G' => "41301001051636454323",
        'H' => "0006/4046/0343",
        'I' => "2026",
        'J' => "4045361605",
        'K' => "0006/400346",
        'L' => "000646",
        'M' => "0600234046",
        'N' => "06004640",
        'O' | '0' => "103041453616050110",
        'P' => "06003041423303",
        'Q' => "103041453616050110/2446",
        'R' => "06003041423303/2346",
        'S' => "413010010213334445361605",
        'T' => "0040/2026",
        'U' => "000516364540",
        'V' => "002640",
        'W' => "0016233640",
        'X' => "0046/4006",
        'Y' => "002340/2326",
        'Z' => "00400646",
        '1' => "112026",
        '2' => "01103041420646",
        '3' => "0110304142334445361605/1333",
        '4' => "36300444",
        '5' => "400003334445361605",
        '6' => "413010010516364544331304",
        '7' => "004016",
        '8' => "103041423313020110/1304051636454433",
        '9' => "051636454130100102133343",
        '-' => "1333",
        '+' => "1333/2224",
        '=' => "1232/1434",
        '/' => "3115",
        'x' => "1234/3214",
        '\'' => "2022",
        ',' => "2516",
        '.' => "2526",
        '[' => "31212535",
        ']' => "11212515",
        '<' => "311335",
        '>' => "113315",
        '^' => "142234",
        _ => "",
    }
}

fn hypot(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// How far a point is from a line between two others.
fn from_line(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx * dx + dy * dy;
    let t = if long == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / long).clamp(0.0, 1.0)
    };
    hypot(p, (a.0 + dx * t, a.1 + dy * t))
}

/// How far a point is from a rectangle with round corners: less than zero inside it.
fn from_box(p: Point, from: Point, to: Point, round: f32) -> f32 {
    let x = (p.0 - (from.0 + to.0) / 2.0).abs() - (to.0 - from.0) / 2.0 + round;
    let y = (p.1 - (from.1 + to.1) / 2.0).abs() - (to.1 - from.1) / 2.0 + round;
    x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - round
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

const fn gray(level: f32) -> Color {
    [level, level * 1.02, level * 1.07]
}

/// A place of the base with all that is around it, measured in pixels of the drawing.
struct Place {
    /// On the base, and in widths and heights of a key.
    base: Point,
    at: Point,
    grain: Point,
    /// How far it is from the hole of the keyboard, and from the nearest key.
    hole: f32,
    key: Option<(usize, usize, f32)>,
}

impl Place {
    fn new(p: Point, keys: &[Vec<Key>; 6]) -> Place {
        let base = unproject(p);
        let at = on_keyboard(base);
        let grain = grain(base);
        let far = |from: Point, to: Point, round| {
            let scale = |(x, y): Point| ((x - at.0) * grain.0, (y - at.1) * grain.1);
            from_box((0.0, 0.0), scale(from), scale(to), round)
        };
        let hole = far((-0.14, -0.16), (UNITS + 0.14, LINES + 0.16), 4.0);
        let key = (hole < 1.0).then(|| {
            let row = (at.1 + 0.4).floor().clamp(0.0, 5.0) as usize;
            let nearest = keys[row].iter().enumerate().map(|(i, key)| {
                let inset = 0.75;
                (row, i, far(key.from, key.to, 2.6 + inset) + inset)
            });
            nearest.min_by(|a, b| a.2.total_cmp(&b.2))
        });
        Place {
            base,
            at,
            grain,
            hole,
            key: key.flatten(),
        }
    }

    /// How far it is from the lines of what is written on its key.
    fn letter_distance(&self, keys: &[Vec<Key>; 6]) -> Option<f32> {
        let (row, i, _) = self.key?;
        let key = &keys[row][i];
        let middle = ((key.from.0 + key.to.0) / 2.0, (key.from.1 + key.to.1) / 2.0);
        let p = (
            (self.at.0 - middle.0) * self.grain.0,
            (self.at.1 - middle.1) * self.grain.1,
        );
        if key.name == '_' {
            // Too small to read, as on the real one: a word becomes a line.
            let half = if row == 0 { 1.6 } else { 2.6 };
            return Some(from_line(p, (-half, 0.0), (half, 0.0)));
        }
        let size = 1.02;
        let place = |pair: &[u8]| {
            let digit = |c: u8| f32::from(c - b'0');
            ((digit(pair[0]) - 2.0) * size, (digit(pair[1]) - 3.0) * size)
        };
        let lines = strokes(key.name).split('/');
        lines
            .flat_map(|line| line.as_bytes().windows(4).step_by(2))
            .map(|two| from_line(p, place(&two[..2]), place(&two[2..])))
            .min_by(f32::total_cmp)
    }
}

/// The part of the light that belongs to a zone. Two colors melt where they meet, the more so the
/// farther the light went.
fn share(zone: usize, x: f32, away: f32) -> f32 {
    let soft = (0.6 + away / 7.0).min(MELT);
    let edge = |end: f32| smooth(end - soft, end + soft, x);
    let after = if zone == 0 { 1.0 } else { edge(ENDS[zone - 1]) };
    let before = if zone == ZONES - 1 {
        0.0
    } else {
        edge(ENDS[zone])
    };
    after - before
}

/// Paints over what is there: a color with an opacity.
fn over(pixel: &mut [f32; 4], color: Color, alpha: f32) {
    let alpha = alpha.clamp(0.0, 1.0);
    let whole = alpha + pixel[3] * (1.0 - alpha);
    let before = pixel[3] * (1.0 - alpha);
    if whole > 0.0 {
        for (channel, new) in pixel.iter_mut().zip(color) {
            *channel = (new * alpha + *channel * before) / whole;
        }
    }
    pixel[3] = whole;
}

/// The laptop with its lights off.
fn body(p: Point, scale: f32, keys: &[Vec<Key>; 6]) -> [f32; 4] {
    let mut pixel = [0.0; 4];
    // One pixel of the screen of soft edge.
    let fill = |distance: f32| (0.5 - distance * scale).clamp(0.0, 1.0);
    let line =
        |distance: f32, wide: f32| ((wide / 2.0 - distance.abs()) * scale + 0.5).clamp(0.0, 1.0);

    // The shadow on the table.
    let below = ((p.0 - MIDDLE) / (NEAR + 8.0)).abs();
    let down = (p.1 - FRONT - LIP) / 5.0;
    let shade = (1.0 - smooth(0.82, 1.02, below)) * (-down * down).exp();
    over(&mut pixel, [0.0; 3], shade * 0.42 * smooth(-2.0, 0.2, down));

    // The lid: a thin metal frame around the glass.
    let lid = from_box(p, LID.0, LID.1, 9.0);
    let high = (p.1 - LID.0 .1) / (LID.1 .1 - LID.0 .1);
    over(
        &mut pixel,
        mix(gray(98.0), gray(44.0), high * 1.6),
        fill(lid),
    );
    let glass = lid + 1.4;
    let sheen = smooth(0.35, 0.0, high + (p.0 - LID.0 .0) / 900.0);
    over(&mut pixel, mix(gray(8.0), gray(22.0), sheen), fill(glass));

    // The hinge.
    let hinge = from_box(
        p,
        (MIDDLE - 128.0, 142.0),
        (MIDDLE + 128.0, HINGE + 2.0),
        2.0,
    );
    over(
        &mut pixel,
        mix(gray(34.0), gray(9.0), (p.1 - 142.0) / 5.0),
        fill(hinge),
    );

    // The front, under the edge of the base.
    let lip = from_box(
        p,
        (MIDDLE - NEAR, FRONT - 8.0),
        (MIDDLE + NEAR, FRONT + LIP),
        5.0,
    );
    if p.1 > FRONT - 1.0 {
        let t = (p.1 - FRONT) / LIP;
        over(&mut pixel, mix(gray(58.0), gray(20.0), t), fill(lip));
        let notch = from_box(
            p,
            (MIDDLE - 30.0, FRONT - 4.0),
            (MIDDLE + 30.0, FRONT + 2.6),
            2.4,
        );
        over(&mut pixel, gray(17.0), fill(notch));
    }

    // The base, brighter where the light of the room falls.
    if !(HINGE - 2.0..FRONT + 2.0).contains(&p.1) {
        return pixel;
    }
    let place = Place::new(p, keys);
    let (u, v) = place.base;
    let half = (project((1.0, v)).0 - MIDDLE).abs();
    let side = (p.0 - MIDDLE).abs() - half;
    let corner = from_box(
        ((p.0 - MIDDLE) / half * NEAR, p.1),
        (-NEAR, HINGE),
        (NEAR, FRONT + 9.0),
        6.0,
    );
    let edge = side.max(corner).max(p.1 - FRONT);
    let shine = (-((u - 0.3 - v * 0.25) / 0.33).powi(2)).exp();
    let deck = mix(gray(34.0), gray(50.0), v * 0.75 + shine * 0.35);
    over(&mut pixel, deck, fill(edge));
    // The metal catches the light along the front edge.
    let bright = fill(edge) * line(p.1 - FRONT + 0.6, 1.0) * (0.35 + shine * 0.5);
    over(&mut pixel, gray(150.0), bright);

    // The touchpad: a thin groove, and glass a little brighter than the metal.
    let (a, b) = (project(TOUCHPAD.0), project(TOUCHPAD.1));
    let slant = |u: f32| project((u, v)).0;
    let pad = from_box(
        (p.0, p.1),
        (slant(TOUCHPAD.0 .0), a.1),
        (slant(TOUCHPAD.1 .0), b.1),
        4.0,
    );
    over(
        &mut pixel,
        mix(deck, gray(66.0), 0.28 + shine * 0.2),
        fill(pad),
    );
    over(&mut pixel, gray(14.0), line(pad, 0.9) * 0.75);

    // The keyboard sits lower than the metal around it.
    over(
        &mut pixel,
        gray(88.0),
        line(place.hole - 0.5, 0.8) * smooth(0.4, 1.0, v / BOTTOM) * 0.5,
    );
    over(&mut pixel, gray(9.0), fill(place.hole));
    if let Some((row, i, distance)) = place.key {
        let key = &keys[row][i];
        let t = (place.at.1 - key.from.1) / (key.to.1 - key.from.1);
        let cap = mix(gray(43.0), gray(26.0), t);
        over(&mut pixel, cap, fill(distance));
        // The upper edge of the key catches the light, and the lower one is in the dark.
        let rim = fill(distance) * line(distance + 0.55, 0.8);
        over(&mut pixel, gray(92.0), rim * smooth(0.35, 0.0, t) * 0.55);
        over(&mut pixel, gray(8.0), rim * smooth(0.7, 1.0, t) * 0.7);
        if let Some(letter) = place.letter_distance(keys) {
            over(&mut pixel, gray(104.0), line(letter, 0.95) * fill(distance));
        }
    }
    pixel
}

/// The light at a place: how strong it is, how strong the letter there, and of which zone.
#[derive(Clone, Copy)]
struct Seen {
    light: f32,
    /// Where it is across the keyboard, and how far from it.
    across: f32,
    away: f32,
    letter: f32,
    zone: Option<usize>,
}

fn light(p: Point, scale: f32, keys: &[Vec<Key>; 6]) -> Seen {
    let fill = |distance: f32| (0.5 - distance * scale).clamp(0.0, 1.0);
    if p.1 < HINGE {
        // The glass and the hinge give a little of it back.
        let x = on_keyboard(unproject((p.0, HINGE))).0;
        let lid = from_box(p, LID.0, LID.1, 9.0) + 1.4;
        let up = (LID.1 .1 - p.1).max(0.0);
        let side = smooth(MIDDLE - LID.0 .0, 120.0, (p.0 - MIDDLE).abs());
        return Seen {
            light: fill(lid) * (0.24 * (-up / 9.0).exp() + 0.1 * (-up / 32.0).exp()) * side,
            across: x,
            away: 14.0 + up,
            letter: 0.0,
            zone: None,
        };
    }
    let place = Place::new(p, keys);
    let half = (project((1.0, place.base.1)).0 - MIDDLE).abs();
    let on_base = fill((p.0 - MIDDLE).abs() - half) * fill(p.1 - FRONT);
    // Across the metal it fades out.
    let away = place.hole.max(0.0);
    let spill = 0.34 * (-away / 7.0).exp() + 0.12 * (-away / 24.0).exp();
    let mut strength = spill * on_base;
    let (mut letter, mut zone) = (0.0, None);
    if let Some((row, i, distance)) = place.key {
        // Under the keys it is bright, and it washes over their edges.
        let under = 0.84 - 0.3 * (distance / 1.6).clamp(0.0, 1.0);
        let washed = 0.07 + 0.2 * (distance / 2.2).min(0.0).exp();
        let inside = under + (washed - under) * fill(distance);
        strength += (inside - strength) * fill(place.hole);
        if let Some(far) = place.letter_distance(keys) {
            let core = ((0.62 - far) * scale + 0.5).clamp(0.0, 1.0);
            let halo = 0.4 * (-(far / 1.5).powi(2)).exp();
            letter = core.max(halo) * fill(distance);
            zone = Some(keys[row][i].zone);
        }
    }
    Seen {
        light: strength,
        across: place.at.0,
        away,
        letter,
        zone,
    }
}

fn paint(from: (u32, u32), to: (u32, u32), at: impl Fn(u32, u32) -> [u8; 4]) -> Picture {
    let rows = from.1..to.1;
    Picture {
        width: to.0 - from.0,
        height: to.1 - from.1,
        pixels: rows
            .flat_map(|y| (from.0..to.0).map(move |x| (x, y)))
            .map(|(x, y)| at(x, y))
            .collect(),
    }
}

/// The laptop, in pixels of the screen.
pub fn picture(scale: f32) -> Picture {
    let keys = keys();
    let end = |side: f32| (side * scale).round() as u32;
    paint((0, 0), (end(SIZE.0), end(SIZE.1)), |x, y| {
        let p = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
        let [r, g, b, a] = body(p, scale, &keys);
        [r, g, b, a * 255.0].map(|c| c.round() as u8)
    })
}

/// What each zone adds when it is lit, in white: the window gives it the color.
pub fn zones(scale: f32) -> [Zone; ZONES] {
    let keys = keys();
    let end = |side: f32| (side * scale).round() as u32;
    let (width, top, bottom) = (end(SIZE.0), end(70.0), end(FRONT));
    let size = (width as usize, (bottom - top) as usize);
    // Looked at once for the four zones.
    let seen: Vec<_> = (0..size.1)
        .flat_map(|y| (0..size.0).map(move |x| (x, y)))
        .map(|(x, y)| {
            let p = (
                (x as f32 + 0.5) / scale,
                (y as f32 + top as f32 + 0.5) / scale,
            );
            light(p, scale, &keys)
        })
        .collect();
    let place = |x: f32| project((LEFT + (x / UNITS) * (RIGHT - LEFT), 1.0)).0;
    let far = |x: f32| project((LEFT + (x / UNITS) * (RIGHT - LEFT), 0.0)).0;
    std::array::from_fn(|zone| {
        let first = if zone == 0 {
            -9.0
        } else {
            ENDS[zone - 1] - MELT
        };
        let last = if zone == ZONES - 1 {
            99.0
        } else {
            ENDS[zone] + MELT
        };
        let left = end(place(first).min(far(first)).max(0.0));
        let right = end(place(last).max(far(last)).min(SIZE.0));
        let white = |alpha: f32| [255, 255, 255, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8];
        let at = |x: u32, y: u32| seen[(y - top) as usize * size.0 + x as usize];
        Zone {
            at: (left, top),
            light: paint((left, top), (right, bottom), |x, y| {
                let seen = at(x, y);
                white(seen.light * share(zone, seen.across, seen.away))
            }),
            letters: paint((left, top), (right, bottom), |x, y| {
                let seen = at(x, y);
                white(if seen.zone == Some(zone) {
                    seen.letter
                } else {
                    0.0
                })
            }),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_is_as_wide_as_the_keyboard() {
        for (widths, names) in ROWS {
            assert_eq!(widths.iter().sum::<f32>(), LETTERS + 4.0);
            assert_eq!(widths.len(), names.chars().count());
            // The numbers start after the letters, and no key crosses the gap.
            let mut x = 0.0;
            assert!(widths.iter().any(|w| {
                x += w;
                x == LETTERS
            }));
            let known = |c: char| "_ ".contains(c) || !strokes(c).is_empty();
            assert!(names.chars().all(known), "{names}");
        }
    }

    #[test]
    fn a_click_in_the_middle_of_a_key_picks_its_zone() {
        for key in keys().iter().flatten() {
            let x = (key.from.0 + key.to.0) / 2.0 / UNITS;
            let y = (key.from.1 + key.to.1) / 2.0 / LINES;
            let p = project((LEFT + x * (RIGHT - LEFT), TOP + y * (BOTTOM - TOP)));
            assert_eq!(zone_at(p.0, p.1), Some(key.zone));
        }
        // The screen, the hinge, the touchpad and the edges are not keys.
        for (x, y) in [
            (226.0, 60.0),
            (226.0, 148.0),
            (208.0, 262.0),
            (18.0, 200.0),
            (440.0, 200.0),
        ] {
            assert_eq!(zone_at(x, y), None);
        }
    }

    #[test]
    fn the_light_of_each_zone_is_strongest_on_its_own_keys() {
        let zones = zones(1.0);
        for key in keys().iter().flatten() {
            let x = (key.from.0 + key.to.0) / 2.0 / UNITS;
            let p = project((
                LEFT + x * (RIGHT - LEFT),
                TOP + key.to.1 / LINES * (BOTTOM - TOP),
            ));
            let shown = |zone: &Zone| {
                let (x, y) = (p.0 as u32, p.1 as u32 - zone.at.1);
                let inside = x.checked_sub(zone.at.0).filter(|x| *x < zone.light.width);
                inside.map_or(0, |x| {
                    zone.light.pixels[(y * zone.light.width + x) as usize][3]
                })
            };
            // Where two zones meet, both are as strong.
            let across = on_keyboard(unproject(p)).0;
            if ENDS.iter().any(|end| (end - across).abs() < 0.3) {
                continue;
            }
            let most = (0..ZONES).max_by_key(|z| shown(&zones[*z])).unwrap();
            assert_eq!(most, zone_of(across));
        }
        let picture = picture(1.0);
        assert_eq!((picture.width, picture.height), (452, 297));
        // Nothing around the laptop.
        assert_eq!(picture.pixels[0][3], 0);
    }
}
