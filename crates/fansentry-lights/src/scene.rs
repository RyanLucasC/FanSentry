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

    /// Part of the way to another color: 0 is this one, 1 the other.
    pub(crate) fn mixed(self, other: Color, part: f32) -> Color {
        let mix =
            |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * part).round() as u8;
        Color::new(
            mix(self.r, other.r),
            mix(self.g, other.g),
            mix(self.b, other.b),
        )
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
    /// On and off, without fading.
    Pulse,
    /// Fades between the zone's color and [`Scene::second`].
    TwoColors,
    /// All zones go through the rainbow together. Ignores the chosen colors.
    ColorCycle,
    /// The rainbow runs across the zones. Ignores the chosen colors.
    Wave,
    /// Follows the CPU temperature. Ignores the chosen colors.
    Temperature,
}

impl Effect {
    pub const ALL: [Effect; 7] = [
        Effect::Static,
        Effect::Breathing,
        Effect::Pulse,
        Effect::TwoColors,
        Effect::ColorCycle,
        Effect::Wave,
        Effect::Temperature,
    ];

    /// Name used when saving, not for showing to the user.
    pub fn name(self) -> &'static str {
        match self {
            Effect::Static => "static",
            Effect::Breathing => "breathing",
            Effect::Pulse => "pulse",
            Effect::TwoColors => "two-colors",
            Effect::ColorCycle => "color-cycle",
            Effect::Wave => "wave",
            Effect::Temperature => "temperature",
        }
    }

    pub fn from_name(name: &str) -> Option<Effect> {
        Effect::ALL.into_iter().find(|e| e.name() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Slow,
    Medium,
    Fast,
}

impl Speed {
    pub const ALL: [Speed; 3] = [Speed::Slow, Speed::Medium, Speed::Fast];

    pub fn name(self) -> &'static str {
        match self {
            Speed::Slow => "slow",
            Speed::Medium => "medium",
            Speed::Fast => "fast",
        }
    }

    pub fn from_name(name: &str) -> Option<Speed> {
        Speed::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Time of each step of an effect. Never below one second: quick flashes can hurt people
    /// with photosensitive epilepsy.
    pub(crate) fn step_ms(self) -> u16 {
        match self {
            Speed::Slow => 4_000,
            Speed::Medium => 2_000,
            Speed::Fast => 1_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scene {
    pub on: bool,
    pub effect: Effect,
    /// 0 to 100. Above that counts as 100.
    pub brightness: u8,
    pub colors: [Color; ZONES],
    pub speed: Speed,
    /// Only for [`Effect::TwoColors`].
    pub second: Color,
}

impl Default for Scene {
    fn default() -> Scene {
        Scene {
            on: true,
            effect: Effect::Static,
            brightness: 100,
            colors: [Color::new(255, 255, 255); ZONES],
            speed: Speed::Medium,
            second: Color::new(0, 0, 255),
        }
    }
}

impl Scene {
    /// One line for the registry: `v2 on static 100 medium`, the four colors and the second one.
    pub fn to_text(&self) -> String {
        let [a, b, c, d] = self.colors;
        format!(
            "v2 {} {} {} {} {a} {b} {c} {d} {}",
            if self.on { "on" } else { "off" },
            self.effect.name(),
            self.brightness.min(100),
            self.speed.name(),
            self.second,
        )
    }

    pub fn from_text(text: &str) -> Option<Scene> {
        // The first version had neither speed nor second color.
        if let Some(old) = text.strip_prefix("v1 ") {
            let (start, colors) = old.split_at_checked(old.find(" #")?)?;
            let new = Scene::default();
            let (speed, second) = (new.speed.name(), new.second);
            return Scene::from_text(&format!("v2 {start} {speed}{colors} {second}"));
        }
        let parts: Vec<&str> = text.split(' ').take(ZONES + 7).collect();
        let &["v2", on, effect, brightness, speed, a, b, c, d, second] = parts.as_slice() else {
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
            speed: Speed::from_name(speed)?,
            second: Color::from_hex(second)?,
        };
        // Only the exact form we write is valid: no other spelling, no number out of range.
        (scene.to_text() == text).then_some(scene)
    }
}

/// What to do with the light while the laptop runs on battery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnBattery {
    Same,
    Dim,
    Off,
}

impl OnBattery {
    pub const ALL: [OnBattery; 3] = [OnBattery::Same, OnBattery::Dim, OnBattery::Off];

    pub fn name(self) -> &'static str {
        match self {
            OnBattery::Same => "same",
            OnBattery::Dim => "dim",
            OnBattery::Off => "off",
        }
    }

    /// Anything unknown counts as no change.
    pub fn from_name(name: &str) -> OnBattery {
        let found = OnBattery::ALL.into_iter().find(|b| b.name() == name);
        found.unwrap_or(OnBattery::Same)
    }

    pub fn adapt(self, mut scene: Scene) -> Scene {
        match self {
            OnBattery::Same => {}
            OnBattery::Dim => scene.brightness = scene.brightness.min(100) * 2 / 5,
            OnBattery::Off => scene.on = false,
        }
        scene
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
                speed: Speed::Fast,
                second: Color::new(9, 8, 7),
            };
            assert_eq!(Scene::from_text(&scene.to_text()), Some(scene));
        }
    }

    #[test]
    fn battery_saves_light_only_if_asked() {
        let scene = Scene::default();
        for choice in OnBattery::ALL {
            assert_eq!(OnBattery::from_name(choice.name()), choice);
        }
        assert_eq!(OnBattery::from_name("?").adapt(scene.clone()), scene);
        assert_eq!(OnBattery::Dim.adapt(scene.clone()).brightness, 40);
        assert!(!OnBattery::Off.adapt(scene).on);
    }

    #[test]
    fn damaged_scene_is_refused() {
        let good = Scene::default().to_text();
        assert_eq!(
            good,
            "v2 on static 100 medium #ffffff #ffffff #ffffff #ffffff #0000ff"
        );
        let old = "v1 on static 100 #ffffff #ffffff #ffffff #ffffff";
        assert_eq!(Scene::from_text(old), Some(Scene::default()));
        for bad in [
            String::new(),
            good.replace("v2", "v3"),
            good.replace("v2", "v1"),
            good.replace("medium", "instant"),
            old.replace(" #ffffff #ffffff", " #ffffff"),
            format!("{old} #ffffff"),
            format!("v1 {old}"),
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
