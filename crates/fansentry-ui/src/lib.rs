//! FanSentry's window. It only shows what the monitor reads.

use fansentry_core::monitor::{self, Connect, Control, Snapshot, Watchdog};
use fansentry_core::{
    each_since, is_measured, recent, temperature, tr, trf, Health, HeatWarning, Language, State,
    Unit, HEAT_LIMITS, VERSION,
};
use slint::{ComponentHandle, Model, ModelRc, PlatformError, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};

mod chart;
mod day;
mod extras;
mod frame;
pub mod icon;
mod laptop;
mod lights;
mod modes;
mod settings;
mod text;
pub mod usage;
mod wheel;
use chart::{bar_height, Charts, Series, BARS, GAP, PERIOD, SPEED_TOP};
use day::{Day, DAY, RANGES};
pub use extras::{Extras, LightStatus};
pub use frame::uses_light_theme;
pub use modes::ModeLink;
use settings::is_dark;
pub use settings::{Actions, Saved, Startup};
use text::health as health_text;
use text::{ago, capitalize, clock, headline, lasting, speed, speed_now};

mod ui {
    slint::include_modules!();
}
use ui::{Dot, Lang, MainWindow, Range};

pub fn title(simulated: bool) -> &'static str {
    if simulated {
        "FanSentry (simulation)"
    } else {
        "FanSentry"
    }
}

/// What the window needs to open.
pub struct Setup {
    pub connect: Connect,
    /// The file the tray records.
    pub history: Option<PathBuf>,
    pub timestamp: fn() -> String,
    pub simulated: bool,
    pub model: Option<String>,
    pub startup: Startup,
    pub saved: Saved,
    pub actions: Actions,
    pub extras: Extras,
    /// How the laptop cools down, compared with its first days.
    pub health: fn() -> Health,
    /// The way to the tray. Without it (simulation), the window's own monitor changes the mode.
    pub modes: Option<ModeLink>,
}

/// Size of the color wheel, as in `lights.slint`.
const WHEEL: f32 = 144.0;

/// From here on the home page says that the CPU is hot, with any limit chosen for the color.
const HOT_C: u8 = 90;

/// A gap this long between two checks means the laptop slept.
const SLEPT: Duration = Duration::from_secs(10);

/// Opens the window and only returns when it closes.
pub fn open(setup: Setup) -> Result<(), PlatformError> {
    let Setup {
        connect,
        history,
        timestamp,
        simulated,
        model,
        startup,
        saved,
        actions,
        extras,
        health,
        modes,
    } = setup;
    if saved.compact {
        // Appears without taking the keyboard: it must not pull anyone out of a game.
        slint::BackendSelector::new()
            .with_winit_window_attributes_hook(|window| window.with_active(false))
            .select()?;
    }
    let window = MainWindow::new()?;
    window.set_window_title(title(simulated).into());
    window.set_version(VERSION.into());
    window.set_measured(model.as_deref().is_some_and(is_measured));
    window.set_model(model.unwrap_or_default().into());
    window.set_simulated(simulated);
    let animated = animations_enabled();
    window.set_animated(animated);
    window.set_opening(if animated && !saved.compact { 0 } else { 3 });
    window.set_start_compact(saved.compact);
    window.set_bars(ModelRc::new(VecModel::from(vec![0.0; BARS])));
    window.set_dots(ModelRc::new(VecModel::from(dots())));

    let mut day = Day::new();
    let mut past = Vec::new();
    if let Some(path) = history {
        let now = timestamp();
        past = recent(&path, &now, PERIOD);
        each_since(&path, &now, DAY, |age, reading| day.add(age, &reading));
    }
    let series = Rc::new(RefCell::new(Charts {
        recent: Series::new(&past),
        day,
        timestamp,
    }));
    modes::connect_levels(&window, saved.levels, actions.save_levels);
    lights::connect(&window);
    let mark_cleaned = actions.mark_cleaned;
    let choices = settings::connect(&window, &saved, startup, actions);
    let cooling = Rc::new(Cell::new(health()));
    window.on_cleaned_clicked({
        let (cooling, choices) = (Rc::clone(&cooling), Rc::clone(&choices));
        move || {
            mark_cleaned();
            cooling.set(health());
            choices.changed.set(true);
        }
    });
    show_health(&window, cooling.get());
    show(&window, &Snapshot::initial(), &series.borrow(), false);
    window.on_chart_hovered({
        let (series, weak) = (Rc::clone(&series), window.as_weak());
        move |at| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let point = series.borrow().point(at, window.get_period());
            let (x, y, note) = point.unwrap_or_default();
            window.set_hover_x(x);
            window.set_hover_y(y);
            window.set_hover_note(note.into());
        }
    });
    // Old readings are for the chart, not for deciding whether the fan is stuck now.
    let current = past.last().is_some_and(|(age, _)| *age <= GAP);
    let for_detector = if current { past } else { Vec::new() };

    let (controls, queue) = mpsc::channel();
    let weak = window.as_weak();
    let (output, snapshots) = mpsc::channel::<Snapshot>();
    let modes = modes::connect(&window, modes, controls.clone());
    // Only the tray looks for other programs and acts on a stuck fan.
    let rules = monitor::Rules {
        conflict: || false,
        rescue: || false,
        restart: || false,
        cool: || false,
        // In a simulation there is no tray.
        keep: if simulated { || true } else { || false },
        levels: modes::levels,
        start: || false,
        // A simulation shows the countdown, and nobody acts at the end of it.
        hibernate: if simulated { || true } else { || false },
    };
    let reading = thread::spawn(move || {
        monitor::run(
            connect,
            None,
            timestamp,
            &for_detector,
            rules,
            queue,
            move |r| {
                let _ = output.send(r);
            },
        );
    });
    // Receives on the UI thread without blocking: a short timer checks whether anything arrived.
    frame::connect_compact(&window, saved.compact);
    let full = frame::connect_full(&window);
    let pages = extras::connect(&window, extras);
    let visible = Arc::new(AtomicBool::new(true));
    let (output, usages) = mpsc::channel();
    usage::watch(simulated, Arc::clone(&visible), output);
    let mut usage = usage::Usage::default();
    let mut shown = Snapshot::initial();
    let last = Rc::clone(&pages);
    let mut styled = None;
    let drawn = Cell::new(0.0);
    let mut heat = HeatWarning::default();
    let (mut warm, mut is_warm) = (HeatWarning::default(), false);
    let began = Instant::now();
    let mut watchdog = Watchdog::default();
    let (mut silent, mut beat) = (false, Instant::now());
    let awake = controls.clone();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(250),
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // A long gap means the laptop slept, and what came before it does not count.
            if beat.elapsed() > SLEPT {
                let _ = awake.send(Control::Resume);
            }
            beat = Instant::now();
            // Only once the window exists, and again when the theme changes.
            full.fit(&window);
            full.offer(&window);
            let look = (
                window.get_dark(),
                window.get_compact(),
                window.get_full(),
                window.window().scale_factor(),
            );
            if styled != Some(look) {
                if styled.is_none() {
                    icon::apply();
                }
                frame::style(look.0, look.2);
                // One pixel of the picture for each one of the screen: anything else has jagged edges.
                window.set_wheel(wheel::picture(
                    (WHEEL * window.window().scale_factor()).round() as u32,
                ));
                styled = Some(look);
            }
            // Only for who opens that page.
            if window.get_lights_open() {
                lights::draw(&window, &drawn);
            }
            // Drawing and measuring stop while nobody can see them. The compact window is on top.
            let on_screen = !window.window().is_minimized()
                && (window.get_compact() || !frame::covered(&window));
            window.set_shown(on_screen);
            visible.store(on_screen, Ordering::Relaxed);
            if let Some(new) = usages.try_iter().last() {
                usage = new;
                show_usage(&window, &usage);
            }
            if on_screen {
                pages.borrow_mut().tick(&window, shown.reading.cpu_c);
            } else {
                pages.borrow_mut().save();
            }
            if choices.changed.take() {
                show_health(&window, cooling.get());
                show(&window, &shown, &series.borrow(), is_warm);
                show_usage(&window, &usage);
            }
            if let Some(r) = watchdog.check(Instant::now()).filter(|_| !silent) {
                silent = true;
                show(&window, &r, &series.borrow(), is_warm);
                shown = r;
            }
            for r in snapshots.try_iter() {
                silent = false;
                watchdog.heard(Instant::now());
                window.set_hot(heat.observe(
                    began.elapsed(),
                    r.reading.cpu_c,
                    choices.heat_limit.get(),
                ));
                is_warm = warm.observe(began.elapsed(), r.reading.cpu_c, Some(HOT_C));
                window.set_dark(is_dark(choices.theme.get()));
                let animated = animations_enabled();
                if animated != window.get_animated() {
                    window.set_animated(animated);
                    window.set_opening(3);
                }
                series.borrow_mut().push(&r.reading);
                show(&window, &r, &series.borrow(), is_warm);
                shown = r;
            }
            if on_screen {
                modes.tick(&window, shown.modes, &shown.reading);
            }
        },
    );
    let result = window.run();
    last.borrow_mut().save();
    let _ = controls.send(Control::Stop);
    // A reading stuck in the firmware must not hold the window open.
    let limit = Instant::now() + Duration::from_millis(500);
    while !reading.is_finished() && Instant::now() < limit {
        thread::sleep(Duration::from_millis(20));
    }
    result
}

/// Writes a list into the rows that already exist, and returns a new one only if it does not fit.
/// Replacing the rows would take the keyboard focus, or a click, away from whoever is there.
fn update_rows<T: Clone + PartialEq + 'static>(
    rows: ModelRc<T>,
    new: Vec<T>,
) -> Option<ModelRc<T>> {
    if rows.row_count() != new.len() {
        return Some(ModelRc::new(VecModel::from(new)));
    }
    for (i, value) in new.into_iter().enumerate() {
        if rows.row_data(i).as_ref() != Some(&value) {
            rows.set_row_data(i, value);
        }
    }
    None
}

fn show(window: &MainWindow, r: &Snapshot, series: &Charts, is_warm: bool) {
    window.global::<Lang>().set_id(Language::current() as i32);
    let unit = Unit::current();
    window.set_unit(unit as i32);
    window.set_scale(ModelRc::new(VecModel::from(
        [100, 70, 40].map(|c| i32::from(unit.convert(c))).to_vec(),
    )));
    let l = &r.reading;
    let (headline_text, detail) = headline(r, is_warm);
    window.set_headline(headline_text.into());
    window.set_detail(capitalize(&detail).into());
    // Losing the readings does not mean that the fan recovered: what to do stays on screen.
    window.set_stuck(r.state.is_alert() || (r.state == State::NoReading && window.get_stuck()));
    window.set_fan_stopped(
        r.state == State::GpuFanStopped || (r.state == State::Stuck && l.cpu_rpm == Some(0)),
    );
    window.set_profile(l.profile.map(|p| p.to_string()).unwrap_or_default().into());
    window.set_cpu_c(l.cpu_c.map_or(0, |c| unit.convert(c).into()));
    window.set_gpu_c(l.gpu_c.map_or(0, |c| unit.convert(c).into()));
    if !r.settling || l.cpu_rpm.is_some() {
        // The dial goes on turning until the new speed is known.
        window.set_cpu_rpm(l.cpu_rpm.map_or(-1, i32::from));
    }
    window.set_cpu_speed(speed_now(l.cpu_rpm, r.settling).into());
    window.set_gpu_missing(l.no_gpu_sensor);
    window.set_gpu_speed(if l.no_gpu_fan {
        SharedString::default()
    } else {
        speed_now(l.gpu_rpm, r.settling).into()
    });
    window.set_chart(series.line(window.get_period()).into());
    show_summary(window, series);
    let limits = HEAT_LIMITS.map(|l| match l {
        None => tr("Never", "Nunca", "Nunca").into(),
        Some(c) => SharedString::from(temperature(c)),
    });
    if let Some(rows) = update_rows(window.get_heat_options(), limits.to_vec()) {
        window.set_heat_options(rows);
    }
    // The same rows, so that the bars grow instead of being replaced.
    let (bars, rows) = (series.recent.bars(), window.get_bars());
    // Some models have faster fans.
    let top = bars
        .iter()
        .flatten()
        .max()
        .copied()
        .map_or(SPEED_TOP, f32::from);
    let top = top.max(SPEED_TOP);
    for (i, rpm) in bars.iter().enumerate() {
        rows.set_row_data(i, rpm.map_or(0.0, |v| bar_height(v, top)));
    }
    let notes: Vec<SharedString> = bars
        .iter()
        .enumerate()
        .map(|(i, rpm)| {
            let seconds = (BARS - 1 - i) as u64 * PERIOD.as_secs() / BARS as u64;
            format!("{}, {}", speed(*rpm), ago(seconds)).into()
        })
        .collect();
    window.set_bar_notes(ModelRc::new(VecModel::from(notes)));
}

fn show_health(window: &MainWindow, health: Health) {
    window.set_health_note(health_text(health).into());
    window.set_health_hot(health.is_hotter());
    window.set_health_known(health != Health::Learning(0));
}

fn show_usage(window: &MainWindow, usage: &usage::Usage) {
    let percent =
        |value: Option<u8>| SharedString::from(value.map(|v| format!("{v}%")).unwrap_or_default());
    window.set_cpu_use(percent(usage.cpu));
    window.set_gpu_use(percent(usage.gpu));
    window.set_memory_use(percent(usage.memory));
}

fn show_summary(window: &MainWindow, charts: &Charts) {
    let s = charts.day.summary();
    let unit = Unit::current();
    let or_dash = |text: Option<String>| SharedString::from(text.unwrap_or("–".into()));
    window.set_top_c(s.cpu_max.map_or(0, |(c, _)| unit.convert(c).into()));
    let when = s
        .cpu_max
        .and_then(|(_, age)| clock(&(charts.timestamp)(), age));
    window.set_top_when(
        when.map(|t| trf!("at {t}", "às {t}", "a las {t}"))
            .unwrap_or_default()
            .into(),
    );
    window.set_average(or_dash(s.cpu_average.map(temperature)));
    window.set_gpu_top(or_dash(s.gpu_max.map(temperature)));
    window.set_fan_top(or_dash(s.rpm_max.map(|v| speed(Some(v)))));
    let total: u32 = s.ranges.iter().sum();
    window.set_measured_time(or_dash((total > 0).then(|| lasting(total.into()))));
    let [a, b, c] = RANGES;
    let last = |c: u8| unit.convert(c) - 1;
    let names = [
        trf!("Below {}", "Abaixo de {}", "Menos de {}", temperature(a)),
        format!("{}–{} {}", unit.convert(a), last(b), unit.symbol()),
        format!("{}–{} {}", unit.convert(b), last(c), unit.symbol()),
        trf!("{} or more", "{} ou mais", "{} o más", temperature(c)),
    ];
    let rows = names
        .into_iter()
        .zip(s.ranges)
        .map(|(name, seconds)| Range {
            name: name.into(),
            share: seconds as f32 / total.max(1) as f32,
            time: if seconds == 0 {
                "–".into()
            } else {
                lasting(seconds.into()).into()
            },
        });
    if let Some(rows) = update_rows(window.get_ranges(), rows.collect()) {
        window.set_ranges(rows);
    }
}

/// Dial: 8 bands of dots. The lit one leads and the others fade behind it.
fn dots() -> Vec<Dot> {
    let mut list = Vec::new();
    for band in 0..8u8 {
        for ring in 0..8u8 {
            for side in [-1.0f32, 0.0, 1.0] {
                let (b, k) = (f32::from(band), f32::from(ring) / 7.0);
                let spread = 4.0 + 9.0 * (std::f32::consts::PI * (0.12 + k * 0.8)).sin();
                list.push(Dot {
                    radius: 76.0 + f32::from(ring) * 9.3,
                    degrees: -150.0 + b * 45.0 + k * 82.0 + side * spread,
                    size: 1.5 + k * 1.7,
                    lit: band == 0,
                    strength: if band == 0 {
                        1.0
                    } else {
                        0.3 + 0.7 * (b - 1.0) / 6.0
                    },
                });
            }
        }
    }
    list
}

/// The Windows "Animation effects" option.
fn animations_enabled() -> bool {
    let mut enabled = BOOL(1);
    // SAFETY: this query writes a BOOL to the pointer, which is valid during the call.
    let r = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            Default::default(),
        )
    };
    r.is_err() || enabled.as_bool()
}
