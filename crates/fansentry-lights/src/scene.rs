//! What the user chooses for the lights.

use std::fmt;

pub const ZONES: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const BLACK: Color = Color::new(0, 0, 0);

    pub const fn new(r: u8, g: u8, b: u8) -> Color {
        Color { r, g, b }
    }

    /// Reads `#rrggbb`, and nothing else.
    pub fn from_hex(text: &str) -> Option<Color> {
        let digits = text.strip_prefix('#')?;
        // `from_str_radix` alone would accept a sign.
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
        Some(Color { r, g, b })
    }

    pub(crate) fn dimmed(self, percent: u8) -> Color {
        let part = |c: u8| ((u16::from(c) * u16::from(percent.min(100)) + 50) / 100) as u8;
        Color::new(part(self.r), part(self.g), part(self.b))
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Static,
    Breathing,
    /// All zones go through the rainbow together. Ignores the chosen colors.
    ColorCycle,
    /// Follows the CPU temperature. Ignores the chosen colors.
    Temperature,
}

impl Effect {
    pub const ALL: [Effect; 4] = [
        Effect::Static,
        Effect::Breathing,
        Effect::ColorCycle,
        Effect::Temperature,
    ];

    /// Name used when saving, not for showing to the user.
    pub fn name(self) -> &'static str {
        match self {
            Effect::Static => "static",
            Effect::Breathing => "breathing",
            Effect::ColorCycle => "color-cycle",
            Effect::Temperature => "temperature",
        }
    }

    pub fn from_name(name: &str) -> Option<Effect> {
        Effect::ALL.into_iter().find(|e| e.name() == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scene {
    pub on: bool,
    pub effect: Effect,
    /// 0 to 100. Above that counts as 100.
    pub brightness: u8,
    pub colors: [Color; ZONES],
}

impl Default for Scene {
    fn default() -> Scene {
        Scene {
            on: true,
            effect: Effect::Static,
            brightness: 100,
            colors: [Color::new(255, 255, 255); ZONES],
        }
    }
}

impl Scene {
    /// One line for the registry: `v1 on static 100 #ffffff #ffffff #ffffff #ffffff`.
    pub fn to_text(&self) -> String {
        let [a, b, c, d] = self.colors;
        format!(
            "v1 {} {} {} {a} {b} {c} {d}",
            if self.on { "on" } else { "off" },
            self.effect.name(),
            self.brightness.min(100),
        )
    }

    pub fn from_text(text: &str) -> Option<Scene> {
        let parts: Vec<&str> = text.split(' ').take(ZONES + 5).collect();
        let &["v1", on, effect, brightness, a, b, c, d] = parts.as_slice() else {
            return None;
        };
        let scene = Scene {
            on: on == "on",
            effect: Effect::from_name(effect)?,
            brightness: brightness.parse().ok()?,
            colors: [
                Color::from_hex(a)?,
                Color::from_hex(b)?,
                Color::from_hex(c)?,
                Color::from_hex(d)?,
            ],
        };
        // Only the exact form we write is valid: no other spelling, no number out of range.
        (scene.to_text() == text).then_some(scene)
    }
}

/// From cool blue to hot red. Gray when the temperature is unknown.
pub fn temperature_color(cpu_c: Option<u8>) -> Color {
    const STOPS: [(u8, Color); 4] = [
        (40, Color::new(0, 80, 255)),
        (60, Color::new(0, 220, 120)),
        (75, Color::new(255, 160, 0)),
        (90, Color::new(255, 0, 0)),
    ];
    let Some(celsius) = cpu_c else {
        return Color::new(128, 128, 128);
    };
    let celsius = celsius.clamp(STOPS[0].0, STOPS[3].0);
    for [(low, from), (high, to)] in STOPS.array_windows() {
        if celsius <= *high {
            let (step, width) = (i32::from(celsius - low), i32::from(high - low));
            let mix =
                |a: u8, b: u8| (i32::from(a) + (i32::from(b) - i32::from(a)) * step / width) as u8;
            return Color::new(mix(from.r, to.r), mix(from.g, to.g), mix(from.b, to.b));
        }
    }
    STOPS[3].1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_is_strict() {
        let orange = Color::new(255, 136, 0);
        assert_eq!(Color::from_hex("#ff8800"), Some(orange));
        assert_eq!(Color::from_hex("#FF8800"), Some(orange));
        assert_eq!(orange.to_string(), "#ff8800");
        for bad in [
            "", "#", "ff8800", "#ff880", "#ff88000", "#+f8800", "#ff88é", "#gg8800",
        ] {
            assert_eq!(Color::from_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn scene_survives_being_saved() {
        for effect in Effect::ALL {
            assert_eq!(Effect::from_name(effect.name()), Some(effect));
            let scene = Scene {
                on: false,
                effect,
                brightness: 7,
                colors: [1, 2, 3, 4].map(|n| Color::new(n, 0, 255)),
            };
            assert_eq!(Scene::from_text(&scene.to_text()), Some(scene));
        }
    }

    #[test]
    fn damaged_scene_is_refused() {
        let good = Scene::default().to_text();
        assert_eq!(good, "v1 on static 100 #ffffff #ffffff #ffffff #ffffff");
        for bad in [
            String::new(),
            good.replace("v1", "v2"),
            good.replace("on", "maybe"),
            good.replace("static", "strobe"),
            good.replace("100", "101"),
            good.replace("100", "+99"),
            good.replace("100", "099"),
            good.to_uppercase(),
            format!("{good} "),
            format!("{good}\n"),
            format!("{good} #ffffff"),
            good[..good.len() - 1].into(),
        ] {
            assert_eq!(Scene::from_text(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn temperature_goes_smoothly_from_blue_to_red() {
        let at = |c| temperature_color(Some(c));
        assert_eq!(at(0), at(40));
        assert_eq!(at(255), Color::new(255, 0, 0));
        assert!(at(40).b > at(40).r);
        for c in 0..255 {
            let (a, b) = (at(c), at(c + 1));
            for (x, y) in [(a.r, b.r), (a.g, b.g), (a.b, b.b)] {
                assert!(x.abs_diff(y) <= 20, "jump at {c}");
            }
        }
        let unknown = temperature_color(None);
        assert!(unknown.r == unknown.g && unknown.g == unknown.b);
    }
}
