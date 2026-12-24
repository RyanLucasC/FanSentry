//! The Lights and Games pages. The window only shows and saves the choices: the tray applies them.

use crate::ui::{GameRow, MainWindow};
use fansentry_core::tr;
use fansentry_games::{GameRule, PowerMode, Rules, RunningApp};
use fansentry_lights::{temperature_color, Color, Effect, Scene, ZONES};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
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
    pub rules: Rules,
    pub save_scene: fn(&Scene),
    pub save_light_control: fn(bool),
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
        window.set_lights_effect(crate::position(&Effect::ALL, &p.extras.scene.effect));
        window.set_lights_brightness(f32::from(p.extras.scene.brightness) / 100.0);
        window.set_power(-1);
    }
    window.on_color_name(|c| from_slint(c).to_string().into());

    let share = || (Rc::clone(&pages), window.as_weak());
    window.on_lights_toggled({
        let (pages, weak) = share();
        move || {
            let (mut p, Some(window)) = (pages.borrow_mut(), weak.upgrade()) else {
                return;
            };
            p.save();
            let on = !p.extras.light_control;
            p.extras.light_control = on;
            // The scene first: the tray must never turn on with colors nobody chose.
            (p.extras.save_scene)(&p.extras.scene);
            (p.extras.save_light_control)(on);
            window.set_lights_on(on);
        }
    });
    window.on_lights_effect_clicked({
        let (pages, weak) = share();
        move |i| {
            let (Some(&effect), Some(window)) = (Effect::ALL.get(i as usize), weak.upgrade())
            else {
                return;
            };
            pages.borrow_mut().change(|scene| scene.effect = effect);
            window.set_lights_effect(i);
        }
    });
    window.on_lights_brightness_moved({
        let (pages, weak) = share();
        move |value| {
            let percent = (value * 100.0).round().clamp(0.0, 100.0) as u8;
            pages
                .borrow_mut()
                .change(|scene| scene.brightness = percent);
            if let Some(window) = weak.upgrade() {
                window.set_lights_brightness(f32::from(percent) / 100.0);
            }
        }
    });
    window.on_zone_painted({
        let (pages, _) = share();
        move |zone, color| pages.borrow_mut().paint(zone, from_slint(color))
    });
    window.on_zone_typed({
        let (pages, _) = share();
        move |zone, text| {
            let digits = text.trim().trim_start_matches('#');
            if let Some(color) = Color::from_hex(&format!("#{digits}")) {
                pages.borrow_mut().paint(zone, color);
            }
        }
    });

    window.on_power_clicked({
        let (pages, weak) = share();
        move |i| {
            let (Some(&mode), Some(window)) = (PowerMode::ALL.get(i as usize), weak.upgrade())
            else {
                return;
            };
            if (pages.borrow().extras.set_power)(mode) {
                window.set_power(i);
            }
        }
    });
    window.on_programs_wanted({
        let (pages, weak) = share();
        move || {
            let (mut p, Some(window)) = (pages.borrow_mut(), weak.upgrade()) else {
                return;
            };
            let mut found = (p.extras.programs)();
            found.retain(|app| p.extras.rules.find(&app.program).is_none());
            let names: Vec<SharedString> = found.iter().map(|a| (&a.name).into()).collect();
            window.set_open_programs(ModelRc::new(VecModel::from(names)));
            p.found = found;
        }
    });
    window.on_game_added({
        let (pages, _) = share();
        move |i| {
            let mut p = pages.borrow_mut();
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
                });
            });
        }
    });
    window.on_game_removed({
        let (pages, _) = share();
        move |i| {
            pages.borrow_mut().edit(|rules| {
                if (i as usize) < rules.0.len() {
                    rules.0.remove(i as usize);
                }
            });
        }
    });
    window.on_game_compact_clicked({
        let (pages, _) = share();
        move |i| {
            pages
                .borrow_mut()
                .edit_game(i, |game| game.compact = !game.compact)
        }
    });
    window.on_game_power_clicked({
        let (pages, _) = share();
        move |i, power| {
            // Position 0 is "keep".
            let mode = (power as usize).checked_sub(1);
            let mode = mode.and_then(|m| PowerMode::ALL.get(m).copied());
            pages.borrow_mut().edit_game(i, |game| game.power = mode);
        }
    });
    window.on_game_light_clicked({
        let (pages, _) = share();
        move |i, light| {
            let mut p = pages.borrow_mut();
            let scene = (light == 1).then(|| p.extras.scene.to_text());
            p.edit_game(i, |game| game.scene = scene);
        }
    });
    pages
}

impl Pages {
    /// Called a few times per second by the window's timer.
    pub fn tick(&mut self, window: &MainWindow, cpu_c: Option<u8>) {
        self.save();
        if window.get_lights_open() {
            for (i, color) in preview(&self.extras.scene, self.began.elapsed(), cpu_c)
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
            window.set_power(mode.map_or(-1, |m| crate::position(&PowerMode::ALL, &m)));
        }
    }

    pub fn save(&mut self) {
        if std::mem::take(&mut self.unsaved) {
            (self.extras.save_scene)(&self.extras.scene);
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Scene)) {
        change(&mut self.extras.scene);
        self.unsaved = true;
    }

    /// Paints a zone, or all of them with a negative number.
    fn paint(&mut self, zone: i32, color: Color) {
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

fn rows(rules: &Rules) -> Vec<GameRow> {
    rules
        .0
        .iter()
        .map(|game| GameRow {
            name: (&game.name).into(),
            compact: game.compact,
            power: game
                .power
                .map_or(0, |m| 1 + crate::position(&PowerMode::ALL, &m)),
            light: game.scene.is_some().into(),
        })
        .collect()
}

fn note(on: bool, status: LightStatus) -> &'static str {
    match status {
        _ if !on => tr(
            "Still being tested. Turn it on to choose the colors of the laptop keyboard.",
            "Ainda em teste. Ligue para escolher as cores do teclado do notebook.",
            "Aún en pruebas. Actívalo para elegir los colores del teclado del portátil.",
        ),
        LightStatus::NotFound => tr(
            "The light control of this laptop was not found.",
            "Não encontrei o controle de luz deste notebook.",
            "No se encontró el control de luz de este portátil.",
        ),
        LightStatus::Failed => tr(
            "The keyboard did not accept the change. Turn this off and on to try again.",
            "O teclado não aceitou a mudança. Desligue e ligue aqui para tentar de novo.",
            "El teclado no aceptó el cambio. Desactívalo y actívalo para reintentar.",
        ),
        LightStatus::Unknown | LightStatus::Working => tr(
            "Alienware Command Center may change the colors back while it is open.",
            "O Alienware Command Center pode trocar as cores de volta enquanto estiver aberto.",
            "Alienware Command Center puede cambiar los colores de nuevo mientras esté abierto.",
        ),
    }
}

/// Close to what the keyboard shows at a moment of the effect.
fn preview(scene: &Scene, elapsed: Duration, cpu_c: Option<u8>) -> [Color; ZONES] {
    let seconds = elapsed.as_secs_f32();
    let brightness = f32::from(scene.brightness) / 100.0;
    let colors = match scene.effect {
        Effect::Static | Effect::Breathing => scene.colors,
        Effect::ColorCycle => {
            // Two seconds between each of the six colors of the rainbow.
            let hue = seconds * 30.0 % 360.0;
            [crate::wheel::pure(hue).map(|c| (c * 255.0) as u8); ZONES]
                .map(|[r, g, b]| Color::new(r, g, b))
        }
        Effect::Temperature => [temperature_color(cpu_c); ZONES],
    };
    let strength = if scene.effect == Effect::Breathing {
        brightness * (seconds % 4.0 / 2.0 - 1.0).abs()
    } else {
        brightness
    };
    let dim = |c: u8| (f32::from(c) * strength).round() as u8;
    colors.map(|c| Color::new(dim(c.r), dim(c.g), dim(c.b)))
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
    fn the_preview_follows_the_effect() {
        let mut scene = Scene {
            brightness: 50,
            ..Scene::default()
        };
        let at = |scene: &Scene, s, c| preview(scene, Duration::from_secs(s), c)[0].to_string();
        assert_eq!(at(&scene, 0, None), "#808080");
        scene.effect = Effect::Breathing;
        assert_eq!(
            (at(&scene, 0, None), at(&scene, 2, None)),
            ("#808080".into(), "#000000".into())
        );
        scene.effect = Effect::ColorCycle;
        assert_eq!(at(&scene, 4, None), "#008000");
        scene.effect = Effect::Temperature;
        assert_ne!(at(&scene, 0, Some(40)), at(&scene, 0, Some(95)));
    }

    #[test]
    fn status_names_come_back() {
        for status in LightStatus::ALL {
            assert_eq!(LightStatus::from_name(status.name()), status);
        }
        assert_eq!(LightStatus::from_name("?"), LightStatus::Unknown);
    }
}
