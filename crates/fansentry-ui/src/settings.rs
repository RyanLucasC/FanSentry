//! The Settings page: each choice changes the window at once and is saved.

use crate::frame::uses_light_theme;
use crate::ui::MainWindow;
use fansentry_core::mode::Levels;
use fansentry_core::{Language, Theme, Unit, HEAT_LIMITS};
use slint::ComponentHandle;
use std::cell::Cell;
use std::rc::Rc;
use windows::core::w;

/// What the window asks the program to do.
pub struct Actions {
    pub save_language: fn(Language),
    pub save_unit: fn(Unit),
    pub open_history: fn(),
    pub open_releases: fn(),
    /// Returns whether Windows accepted.
    pub set_startup: fn(bool) -> bool,
    pub save_theme: fn(Theme),
    pub save_heat_limit: fn(Option<u8>),
    pub save_tray_number: fn(bool),
    pub save_rescue: fn(bool),
    pub save_restart: fn(bool),
    pub save_cool: fn(bool),
    /// What Custom adds to each fan.
    pub save_levels: fn(Levels),
    pub save_start_custom: fn(bool),
    pub save_hibernate: fn(bool),
    /// The person cleaned the fans.
    pub mark_cleaned: fn(),
}

/// Choices saved earlier.
pub struct Saved {
    pub theme: Theme,
    pub heat_limit: Option<u8>,
    pub tray_number: bool,
    /// Turn G-Mode on when a fan gets stuck?
    pub rescue: bool,
    /// Get the CPU fan going again if it stops?
    pub restart: bool,
    /// Cool a hot CPU with G-Mode?
    pub cool: bool,
    pub levels: Levels,
    /// Go to Custom when the laptop is turned on?
    pub start_custom: bool,
    /// Hibernate in an emergency? `None` when Windows cannot hibernate.
    pub hibernate: Option<bool>,
    /// Starts as the compact window, for a game.
    pub compact: bool,
}

/// Does the tray open when the user signs in?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Startup {
    /// Not the installed copy, or Windows did not answer.
    Unavailable,
    Off,
    On,
}

/// The choices the window looks at while it runs.
pub struct Choices {
    pub theme: Cell<Theme>,
    pub heat_limit: Cell<Option<u8>>,
    /// The texts and the chart must be written again.
    pub changed: Cell<bool>,
}

pub fn connect(
    window: &MainWindow,
    saved: &Saved,
    startup: Startup,
    actions: Actions,
) -> Rc<Choices> {
    window.set_theme(position(&Theme::ALL, &saved.theme));
    window.set_dark(is_dark(saved.theme));
    window.set_heat(position(&HEAT_LIMITS, &saved.heat_limit));
    window.set_tray_number(saved.tray_number);
    window.set_rescue(saved.rescue);
    window.set_restart(saved.restart);
    window.set_cool(saved.cool);
    window.set_start_custom(saved.start_custom);
    window.set_can_hibernate(saved.hibernate.is_some());
    window.set_hibernate(saved.hibernate.unwrap_or_default());
    window.set_startup(startup as i32);
    let choices = Rc::new(Choices {
        theme: Cell::new(saved.theme),
        heat_limit: Cell::new(saved.heat_limit),
        changed: Cell::new(false),
    });

    let share = || (Rc::clone(&choices), window.as_weak());
    window.on_language_clicked({
        let (choices, _) = share();
        move |id| {
            if let Some(&language) = Language::ALL.get(id as usize) {
                language.set();
                (actions.save_language)(language);
                choices.changed.set(true);
            }
        }
    });
    window.on_unit_clicked({
        let (choices, _) = share();
        move |id| {
            if let Some(&unit) = Unit::ALL.get(id as usize) {
                unit.set();
                (actions.save_unit)(unit);
                choices.changed.set(true);
            }
        }
    });
    window.on_period_clicked({
        let (choices, _) = share();
        move || choices.changed.set(true)
    });
    window.on_theme_clicked({
        let (choices, weak) = share();
        move |id| {
            let (Some(&new), Some(window)) = (Theme::ALL.get(id as usize), weak.upgrade()) else {
                return;
            };
            choices.theme.set(new);
            (actions.save_theme)(new);
            window.set_theme(id);
            window.set_dark(is_dark(new));
        }
    });
    window.on_heat_clicked({
        let (choices, weak) = share();
        move |id| {
            let (Some(&new), Some(window)) = (HEAT_LIMITS.get(id as usize), weak.upgrade()) else {
                return;
            };
            choices.heat_limit.set(new);
            (actions.save_heat_limit)(new);
            window.set_heat(id);
        }
    });
    window.on_tray_number_clicked({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                let on = !window.get_tray_number();
                (actions.save_tray_number)(on);
                window.set_tray_number(on);
            }
        }
    });
    window.on_rescue_clicked({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                let on = !window.get_rescue();
                (actions.save_rescue)(on);
                window.set_rescue(on);
            }
        }
    });
    window.on_restart_clicked({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                let on = !window.get_restart();
                (actions.save_restart)(on);
                window.set_restart(on);
            }
        }
    });
    window.on_cool_clicked({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                let on = !window.get_cool();
                (actions.save_cool)(on);
                window.set_cool(on);
            }
        }
    });
    window.on_start_custom_clicked({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                let on = !window.get_start_custom();
                (actions.save_start_custom)(on);
                window.set_start_custom(on);
            }
        }
    });
    window.on_hibernate_clicked({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                let on = !window.get_hibernate();
                (actions.save_hibernate)(on);
                window.set_hibernate(on);
            }
        }
    });
    window.on_protect_clicked({
        let weak = window.as_weak();
        move |on| {
            if let Some(window) = weak.upgrade() {
                (actions.save_rescue)(on);
                window.set_rescue(on);
                (actions.save_restart)(on);
                window.set_restart(on);
                (actions.save_cool)(on);
                window.set_cool(on);
                // Where Windows cannot hibernate, the saved choice stays as it is.
                if window.get_can_hibernate() {
                    (actions.save_hibernate)(on);
                    window.set_hibernate(on);
                }
            }
        }
    });
    window.on_history_clicked(actions.open_history);
    window.on_releases_clicked(actions.open_releases);
    window.on_startup_clicked({
        let weak = window.as_weak();
        move |on| {
            let accepted = (actions.set_startup)(on);
            if let Some(window) = weak.upgrade() {
                window.set_startup_refused(!accepted);
                if accepted {
                    let new = if on { Startup::On } else { Startup::Off };
                    window.set_startup(new as i32);
                }
            }
        }
    });
    choices
}

pub fn position<T: PartialEq>(all: &[T], chosen: &T) -> i32 {
    all.iter().position(|t| t == chosen).unwrap_or(0) as i32
}

pub fn is_dark(theme: Theme) -> bool {
    match theme {
        Theme::Auto => !uses_light_theme(w!("AppsUseLightTheme")),
        Theme::Light => false,
        Theme::Dark => true,
    }
}
