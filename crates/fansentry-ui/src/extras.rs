//! The Lights and Games pages. The window only shows and saves the choices: the tray applies them.

use crate::settings::position;
use crate::ui::{GameRow, MainWindow};
use fansentry_core::mode::Mode;
use fansentry_core::tr;
use fansentry_games::{GameRule, PowerMode, Rules, RunningApp};
use fansentry_lights::{
    colors_at, Color, Effect, LightThemes, OnBattery, Scene, Speed, MAX_THEMES, ZONES,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// What the tray says about the keyboard light.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightStatus {
    Unknown,
    Working,
    NotFound,
    Failed,
}

impl LightStatus {
    const ALL: [LightStatus; 4] = [
        LightStatus::Unknown,
        LightStatus::Working,
        LightStatus::NotFound,
        LightStatus::Failed,
    ];

    pub fn name(self) -> &'static str {
        match self {
            LightStatus::Unknown => "unknown",
            LightStatus::Working => "working",
            LightStatus::NotFound => "not-found",
            LightStatus::Failed => "failed",
        }
    }

    pub fn from_name(name: &str) -> LightStatus {
        let found = LightStatus::ALL.into_iter().find(|s| s.name() == name);
        found.unwrap_or(LightStatus::Unknown)
    }
}

/// What the two pages start from and how they save.
pub struct Extras {
    pub scene: Scene,
    pub light_control: bool,
    pub on_battery: OnBattery,
    pub themes: LightThemes,
    pub rules: Rules,
    pub save_scene: fn(&Scene),
    pub save_light_control: fn(bool),
    pub save_on_battery: fn(OnBattery),
    pub save_themes: fn(&LightThemes),
    pub light_status: fn() -> LightStatus,
    pub save_rules: fn(&Rules) -> bool,
    pub power: fn() -> Option<PowerMode>,
    pub set_power: fn(PowerMode) -> bool,
    pub programs: fn() -> Vec<RunningApp>,
}

pub struct Pages {
    extras: Extras,
    /// A choice not saved yet: dragging a color gives dozens per second.
    unsaved: bool,
    found: Vec<RunningApp>,
    zones: Rc<VecModel<slint::Color>>,
    zones_now: Rc<VecModel<slint::Color>>,
    games: Rc<VecModel<GameRow>>,
    began: Instant,
    power_at: Option<Instant>,
}

type Shared = Rc<RefCell<Pages>>;

pub fn connect(window: &MainWindow, extras: Extras) -> Shared {
    let pages = Rc::new(RefCell::new(Pages {
        zones: Rc::new(VecModel::from(extras.scene.colors.map(to_slint).to_vec())),
        zones_now: Rc::new(VecModel::from(extras.scene.colors.map(to_slint).to_vec())),
        games: Rc::new(VecModel::from(rows(&extras.rules))),
        extras,
        unsaved: false,
        found: Vec::new(),
        began: Instant::now(),
        power_at: None,
    }));
    {
        let p = pages.borrow();
        window.set_zones(ModelRc::from(Rc::clone(&p.zones)));
        window.set_zones_now(ModelRc::from(Rc::clone(&p.zones_now)));
        window.set_games(ModelRc::from(Rc::clone(&p.games)));
        window.set_lights_on(p.extras.light_control);
        window.set_lights_battery(position(&OnBattery::ALL, &p.extras.on_battery));
        show_scene(window, &p.extras.scene);
        show_themes(window, &p.extras.themes);
        window.set_power(-1);
    }
    window.on_color_name(|c| from_slint(c).to_string().into());

    let link = Link {
        pages: Rc::clone(&pages),
        window: window.as_weak(),
    };
    connect_lights(window, &link);
    connect_games(window, &link);
    pages
}

/// What a click needs: the choices and the window that shows them.
#[derive(Clone)]
struct Link {
    pages: Shared,
    window: slint::Weak<MainWindow>,
}

impl Link {
    fn with<T: Default>(&self, run: impl FnOnce(&mut Pages, &MainWindow) -> T) -> T {
        self.window
            .upgrade()
            .map(|window| run(&mut self.pages.borrow_mut(), &window))
            .unwrap_or_default()
    }
}

fn connect_lights(window: &MainWindow, link: &Link) {
    let l = link.clone();
    window.on_lights_toggled(move || {
        l.with(|p, window| {
            p.save();
            let on = !p.extras.light_control;
            p.extras.light_control = on;
            // The scene first: the tray must never turn on with colors nobody chose.
            (p.extras.save_scene)(&p.extras.scene);
            (p.extras.save_light_control)(on);
            window.set_lights_on(on);
        });
    });
    let l = link.clone();
    window.on_lights_lit_clicked(move || {
        l.with(|p, window| {
            p.change(|scene| scene.on = !scene.on);
            window.set_lights_lit(p.extras.scene.on);
        });
    });
    let l = link.clone();
    window.on_lights_effect_clicked(move |i| {
        l.with(|p, window| {
            if let Some(&effect) = Effect::ALL.get(i as usize) {
                p.change(|scene| scene.effect = effect);
                window.set_lights_effect(i);
            }
        });
    });
    let l = link.clone();
    window.on_lights_speed_clicked(move |i| {
        l.with(|p, window| {
            if let Some(&speed) = Speed::ALL.get(i as usize) {
                p.change(|scene| scene.speed = speed);
                window.set_lights_speed(i);
            }
        });
    });
    let l = link.clone();
    window.on_lights_brightness_moved(move |value| {
        l.with(|p, window| {
            let percent = (value * 100.0).round().clamp(0.0, 100.0) as u8;
            p.change(|scene| scene.brightness = percent);
            window.set_lights_brightness(f32::from(percent) / 100.0);
        });
    });
    let l = link.clone();
    window.on_lights_battery_clicked(move |i| {
        l.with(|p, window| {
            if let Some(&choice) = OnBattery::ALL.get(i as usize) {
                (p.extras.save_on_battery)(choice);
                window.set_lights_battery(i);
            }
        });
    });
    let l = link.clone();
    window.on_zone_painted(move |zone, color| {
        l.with(|p, window| p.paint(window, zone, from_slint(color)));
    });
    let l = link.clone();
    window.on_zone_typed(move |zone, text| {
        let digits = text.trim().trim_start_matches('#');
        if let Some(color) = Color::from_hex(&format!("#{digits}")) {
            l.with(|p, window| p.paint(window, zone, color));
        }
    });
    let l = link.clone();
    window.on_theme_saved(move |name| l.with(|p, window| p.save_theme(window, &name)));
    let l = link.clone();
    window.on_theme_picked(move |i| {
        l.with(|p, window| {
            let Some(theme) = p.extras.themes.0.get(i as usize).cloned() else {
                return;
            };
            for (zone, color) in theme.scene.colors.into_iter().enumerate() {
                p.zones.set_row_data(zone, to_slint(color));
            }
            show_scene(window, &theme.scene);
            p.change(|scene| *scene = theme.scene);
        });
    });
    let l = link.clone();
    let last = Cell::new(None);
    window.on_theme_removed(move |i| {
        l.with(|p, window| {
            if !is_repeated(&last) && (i as usize) < p.extras.themes.0.len() {
                p.extras.themes.0.remove(i as usize);
                (p.extras.save_themes)(&p.extras.themes);
                show_themes(window, &p.extras.themes);
            }
        });
    });
}

/// The second click of a double click: another item is already under the pointer.
fn is_repeated(last: &Cell<Option<Instant>>) -> bool {
    let now = Instant::now();
    last.replace(Some(now))
        .is_some_and(|at| now - at < Duration::from_millis(500))
}

fn connect_games(window: &MainWindow, link: &Link) {
    let l = link.clone();
    window.on_power_clicked(move |i| {
        l.with(|p, window| {
            if let Some(&mode) = PowerMode::ALL.get(i as usize) {
                if (p.extras.set_power)(mode) {
                    window.set_power(i);
                }
            }
        });
    });
    let l = link.clone();
    window.on_programs_wanted(move || {
        l.with(|p, window| {
            let mut found = (p.extras.programs)();
            found.retain(|app| p.extras.rules.find(&app.program).is_none());
            let names: Vec<SharedString> = found.iter().map(|a| (&a.name).into()).collect();
            window.set_open_programs(ModelRc::new(VecModel::from(names)));
            p.found = found;
        });
    });
    let l = link.clone();
    window.on_game_added(move |i| {
        l.with(|p, _| {
            let Some(app) = p.found.get(i as usize).cloned() else {
                return;
            };
            p.edit(|rules| {
                rules.add(GameRule {
                    name: app.name,
                    program: app.program,
                    compact: false,
                    power: None,
                    scene: None,
                    fans: None,
                });
            });
        });
    });
    let l = link.clone();
    let last = Cell::new(None);
    window.on_game_removed(move |i| {
        l.with(|p, _| {
            if is_repeated(&last) {
                return;
            }
            p.edit(|rules| {
                if (i as usize) < rules.0.len() {
                    rules.0.remove(i as usize);
                }
            });
        });
    });
    let l = link.clone();
    window.on_game_compact_clicked(move |i| {
        l.with(|p, _| p.edit_game(i, |game| game.compact = !game.compact));
    });
    let l = link.clone();
    window.on_game_power_clicked(move |i, power| {
        // Position 0 is "keep".
        let mode = (power as usize).checked_sub(1);
        let mode = mode.and_then(|m| PowerMode::ALL.get(m).copied());
        l.with(|p, _| p.edit_game(i, |game| game.power = mode));
    });
    let l = link.clone();
    window.on_game_fans_clicked(move |i, fans| {
        let mode = (fans as usize).checked_sub(1);
        let mode = mode.and_then(|m| Mode::ALL.get(m).copied());
        l.with(|p, _| p.edit_game(i, |game| game.fans = mode));
    });
    let l = link.clone();
    window.on_game_light_clicked(move |i, light| {
        l.with(|p, _| {
            let scene = (light == 1).then(|| p.lit_scene().to_text());
            p.edit_game(i, |game| game.scene = scene);
        });
    });
}

impl Pages {
    /// Called a few times per second by the window's timer.
    pub fn tick(&mut self, window: &MainWindow, cpu_c: Option<u8>) {
        self.save();
        if window.get_lights_open() {
            for (i, color) in colors_at(&self.extras.scene, cpu_c, self.began.elapsed())
                .into_iter()
                .enumerate()
            {
                let color = to_slint(color);
                if self.zones_now.row_data(i) != Some(color) {
                    self.zones_now.set_row_data(i, color);
                }
            }
            let note = note(self.extras.light_control, (self.extras.light_status)());
            window.set_lights_note(note.into());
        }
        // Windows, or a game, may have changed it meanwhile.
        let old = self
            .power_at
            .is_none_or(|at| at.elapsed() > Duration::from_secs(2));
        if window.get_games_open() && old {
            self.power_at = Some(Instant::now());
            let mode = (self.extras.power)();
            window.set_power(mode.map_or(-1, |m| position(&PowerMode::ALL, &m)));
        }
    }

    pub fn save(&mut self) {
        if std::mem::take(&mut self.unsaved) {
            (self.extras.save_scene)(&self.extras.scene);
        }
    }

    /// The light as chosen, even if it is off for now: who saves it wants its colors.
    fn lit_scene(&self) -> Scene {
        Scene {
            on: true,
            ..self.extras.scene.clone()
        }
    }

    /// Returns whether it was saved. A theme without a name gets one.
    fn save_theme(&mut self, window: &MainWindow, name: &str) -> bool {
        let scene = self.lit_scene();
        let themes = &mut self.extras.themes;
        let name = if name.trim().is_empty() {
            let free = |n: &String| themes.0.iter().all(|t| t.name != *n);
            (1..=MAX_THEMES)
                .map(|i| format!("{} {i}", tr("Theme", "Tema", "Tema")))
                .find(free)
                .unwrap_or_default()
        } else {
            name.into()
        };
        let saved = themes.save(&name, &scene);
        if saved {
            (self.extras.save_themes)(themes);
            show_themes(window, themes);
        }
        saved
    }

    fn change(&mut self, change: impl FnOnce(&mut Scene)) {
        change(&mut self.extras.scene);
        self.unsaved = true;
    }

    /// Paints a zone, or all of them with a negative number. After the zones comes the second color.
    fn paint(&mut self, window: &MainWindow, zone: i32, color: Color) {
        if zone == ZONES as i32 {
            self.change(|scene| scene.second = color);
            window.set_second(to_slint(color));
        }
        for i in (0..ZONES).filter(|i| zone < 0 || zone as usize == *i) {
            self.change(|scene| scene.colors[i] = color);
            self.zones.set_row_data(i, to_slint(color));
        }
    }

    /// Changes the list and only keeps the change if it was saved.
    fn edit(&mut self, change: impl FnOnce(&mut Rules)) {
        let mut rules = self.extras.rules.clone();
        change(&mut rules);
        if !(self.extras.save_rules)(&rules) {
            return;
        }
        let new = rows(&rules);
        self.extras.rules = rules;
        // The same rows when possible, so that the highlights slide and the focus stays.
        if new.len() == self.games.row_count() {
            for (i, row) in new.into_iter().enumerate() {
                self.games.set_row_data(i, row);
            }
        } else {
            self.games.set_vec(new);
        }
    }

    fn edit_game(&mut self, i: i32, change: impl FnOnce(&mut GameRule)) {
        self.edit(|rules| {
            if let Some(game) = rules.0.get_mut(i as usize) {
                change(game);
            }
        });
    }
}

fn show_scene(window: &MainWindow, scene: &Scene) {
    window.set_lights_lit(scene.on);
    window.set_lights_effect(position(&Effect::ALL, &scene.effect));
    window.set_lights_speed(position(&Speed::ALL, &scene.speed));
    window.set_lights_brightness(f32::from(scene.brightness) / 100.0);
    window.set_second(to_slint(scene.second));
}

fn show_themes(window: &MainWindow, themes: &LightThemes) {
    let names: Vec<SharedString> = themes.0.iter().map(|t| (&t.name).into()).collect();
    window.set_light_themes_full(names.len() >= MAX_THEMES);
    window.set_light_themes(ModelRc::new(VecModel::from(names)));
}

fn rows(rules: &Rules) -> Vec<GameRow> {
    rules
        .0
        .iter()
        .map(|game| GameRow {
            name: (&game.name).into(),
            compact: game.compact,
            power: game.power.map_or(0, |m| 1 + position(&PowerMode::ALL, &m)),
            light: game.scene.is_some().into(),
            fans: game.fans.map_or(0, |m| 1 + position(&Mode::ALL, &m)),
        })
        .collect()
}

fn note(on: bool, status: LightStatus) -> &'static str {
    match status {
        _ if !on => tr(
            "Choose On to set the colors of the laptop keyboard.",
            "Escolha Acesa para definir as cores do teclado do notebook.",
            "Elige Encendida para definir los colores del teclado del portátil.",
        ),
        LightStatus::NotFound => tr(
            "FanSentry does not know the keyboard light of this laptop, so it changes nothing.",
            "O FanSentry não conhece a luz do teclado deste notebook e não muda nada.",
            "FanSentry no conoce la luz del teclado de este portátil y no cambia nada.",
        ),
        LightStatus::Failed => tr(
            "The keyboard did not accept the change. Choose Don't control and then On to try again.",
            "O teclado não aceitou a mudança. Escolha Não controlar e depois Acesa para tentar de novo.",
            "El teclado no aceptó el cambio. Elige No controlar y luego Encendida para reintentar.",
        ),
        LightStatus::Unknown | LightStatus::Working => tr(
            "If Alienware Command Center is open, it may change the colors.",
            "Se o Alienware Command Center estiver aberto, pode trocar as cores.",
            "Si Alienware Command Center está abierto, puede cambiar los colores.",
        ),
    }
}

fn to_slint(c: Color) -> slint::Color {
    slint::Color::from_rgb_u8(c.r, c.g, c.b)
}

fn from_slint(c: slint::Color) -> Color {
    Color::new(c.red(), c.green(), c.blue())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_names_come_back() {
        for status in LightStatus::ALL {
            assert_eq!(LightStatus::from_name(status.name()), status);
        }
        assert_eq!(LightStatus::from_name("?"), LightStatus::Unknown);
    }
}
