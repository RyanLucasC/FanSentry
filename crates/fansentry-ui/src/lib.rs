//! FanSentry's window. It only shows what the monitor reads.

use fansentry_core::monitor::{self, Connect, Control, Snapshot, Watchdog};
use fansentry_core::{
    each_since, is_measured, recent, temperature, tr, trf, HeatWarning, Language, ReadError,
    Reading, State, Theme, Unit, HEAT_LIMITS, VERSION,
};
use slint::{ComponentHandle, Model, ModelRc, PlatformError, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fmt::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};

mod day;
mod extras;
mod frame;
pub mod icon;
mod usage;
mod wheel;
use day::{Day, DAY, RANGES};
pub use extras::{Extras, LightStatus};

mod ui {
    slint::include_modules!();
}
use ui::{Dot, Lang, MainWindow, Range};

const PERIOD: Duration = Duration::from_secs(600);
/// A longer gap breaks the chart line instead of joining the points.
const GAP: Duration = Duration::from_secs(15);
const BARS: usize = 20;
/// Full height of the bars: a little above G-Mode.
const SPEED_TOP: f32 = 5_200.0;

pub fn title(simulated: bool) -> &'static str {
    if simulated {
        "FanSentry (simulation)"
    } else {
        "FanSentry"
    }
}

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
}

/// Choices saved earlier.
pub struct Saved {
    pub theme: Theme,
    pub heat_limit: Option<u8>,
    pub tray_number: bool,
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

#[allow(clippy::too_many_arguments)] // Called from a single place.
/// Opens the window and only returns when it closes. `history` is the file the tray records.
pub fn open(
    connect: Connect,
    history: Option<PathBuf>,
    timestamp: fn() -> String,
    simulated: bool,
    model: Option<String>,
    startup: Startup,
    saved: Saved,
    actions: Actions,
    extras: Extras,
) -> Result<(), PlatformError> {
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
    let theme = Rc::new(Cell::new(saved.theme));
    let heat_limit = Rc::new(Cell::new(saved.heat_limit));
    window.set_theme(position(&Theme::ALL, &saved.theme));
    window.set_dark(is_dark(saved.theme));
    window.set_heat(position(&HEAT_LIMITS, &saved.heat_limit));
    window.set_tray_number(saved.tray_number);
    show(&window, &Snapshot::initial(), &series.borrow());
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
    let reading = thread::spawn(move || {
        monitor::run(connect, None, timestamp, &for_detector, queue, move |r| {
            let _ = output.send(r);
        });
    });
    // Receives on the UI thread without blocking: a short timer checks whether anything arrived.
    // Changes in the running window; the tray notices the saved choice at its next reading.
    let switched = Rc::new(Cell::new(false));
    window.on_language_clicked({
        let switched = Rc::clone(&switched);
        move |id| {
            let Some(&language) = Language::ALL.get(id as usize) else {
                return;
            };
            language.set();
            (actions.save_language)(language);
            switched.set(true);
        }
    });
    window.on_unit_clicked({
        let switched = Rc::clone(&switched);
        move |id| {
            let Some(&unit) = Unit::ALL.get(id as usize) else {
                return;
            };
            unit.set();
            (actions.save_unit)(unit);
            switched.set(true);
        }
    });
    window.on_period_clicked({
        let switched = Rc::clone(&switched);
        move || switched.set(true)
    });
    window.on_theme_clicked({
        let (theme, weak) = (Rc::clone(&theme), window.as_weak());
        move |id| {
            let (Some(&new), Some(window)) = (Theme::ALL.get(id as usize), weak.upgrade()) else {
                return;
            };
            theme.set(new);
            (actions.save_theme)(new);
            window.set_theme(id);
            window.set_dark(is_dark(new));
        }
    });
    window.on_heat_clicked({
        let (heat_limit, weak) = (Rc::clone(&heat_limit), window.as_weak());
        move |id| {
            let (Some(&new), Some(window)) = (HEAT_LIMITS.get(id as usize), weak.upgrade()) else {
                return;
            };
            heat_limit.set(new);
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
    window.set_wheel(wheel::picture(416));
    frame::connect_compact(&window, saved.compact);
    let pages = extras::connect(&window, extras);
    window.on_history_clicked(actions.open_history);
    window.on_releases_clicked(actions.open_releases);
    window.set_startup(startup as i32);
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
    let visible = Arc::new(AtomicBool::new(true));
    let (output, usages) = mpsc::channel();
    usage::watch(simulated, Arc::clone(&visible), output);
    let mut usage = usage::Usage::default();
    let mut shown = Snapshot::initial();
    let last = Rc::clone(&pages);
    let mut styled = None;
    let mut heat = HeatWarning::default();
    let began = Instant::now();
    let mut watchdog = Watchdog::default();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(250),
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Only once the window exists, and again when the theme changes.
            let look = (window.get_dark(), window.get_compact());
            if styled != Some(look) {
                if styled.is_none() {
                    icon::apply();
                }
                frame::style(look.0);
                styled = Some(look);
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
            pages.borrow_mut().tick(&window, shown.reading.cpu_c);
            if switched.take() {
                show(&window, &shown, &series.borrow());
                show_usage(&window, &usage);
            }
            if let Some(r) = watchdog.check(Instant::now()) {
                show(&window, &r, &series.borrow());
            }
            for r in snapshots.try_iter() {
                watchdog.heard(Instant::now());
                window.set_hot(heat.observe(began.elapsed(), r.reading.cpu_c, heat_limit.get()));
                window.set_dark(is_dark(theme.get()));
                let animated = animations_enabled();
                if animated != window.get_animated() {
                    window.set_animated(animated);
                    window.set_opening(3);
                }
                series.borrow_mut().push(&r.reading);
                show(&window, &r, &series.borrow());
                shown = r;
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

fn position<T: PartialEq>(all: &[T], chosen: &T) -> i32 {
    all.iter().position(|t| t == chosen).unwrap_or(0) as i32
}

fn is_dark(theme: Theme) -> bool {
    match theme {
        Theme::Auto => frame::windows_is_dark(),
        Theme::Light => false,
        Theme::Dark => true,
    }
}

fn show(window: &MainWindow, r: &Snapshot, series: &Charts) {
    window.global::<Lang>().set_id(Language::current() as i32);
    let unit = Unit::current();
    window.set_unit(unit as i32);
    window.set_scale(ModelRc::new(VecModel::from(
        [100, 70, 40].map(|c| i32::from(unit.convert(c))).to_vec(),
    )));
    let l = &r.reading;
    let (headline_text, detail) = headline(r);
    window.set_headline(headline_text.into());
    window.set_detail(capitalize(&detail).into());
    window.set_stuck(r.state == State::Stuck);
    window.set_profile(l.profile.map(|p| p.to_string()).unwrap_or_default().into());
    window.set_cpu_c(l.cpu_c.map_or(0, |c| unit.convert(c).into()));
    window.set_gpu_c(l.gpu_c.map_or(0, |c| unit.convert(c).into()));
    window.set_cpu_rpm(l.cpu_rpm.map_or(-1, i32::from));
    window.set_cpu_speed(speed(l.cpu_rpm).into());
    window.set_gpu_missing(l.no_gpu_sensor);
    window.set_gpu_speed(if l.no_gpu_fan {
        SharedString::default()
    } else {
        speed(l.gpu_rpm).into()
    });
    window.set_chart(series.line(window.get_period()).into());
    show_summary(window, series);
    let limits = HEAT_LIMITS.map(|l| match l {
        None => tr("Never", "Nunca", "Nunca").into(),
        Some(c) => SharedString::from(temperature(c)),
    });
    window.set_heat_options(ModelRc::new(VecModel::from(limits.to_vec())));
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

fn show_usage(window: &MainWindow, usage: &usage::Usage) {
    let percent =
        |value: Option<u8>| SharedString::from(value.map(|v| format!("{v}%")).unwrap_or_default());
    window.set_cpu_use(percent(usage.cpu));
    window.set_gpu_use(percent(usage.gpu));
    window.set_memory_use(percent(usage.memory));
}

fn headline(r: &Snapshot) -> (&'static str, String) {
    let l = &r.reading;
    match (r.state, l.cpu_c, l.cpu_rpm) {
        (State::Stuck, Some(c), Some(rpm)) => (
            tr("Fan stuck?", "Ventoinha travada?", "¿Ventilador atascado?"),
            trf!(
                "CPU at {} and fan not going above {}.",
                "Processador a {} e rotação parada em {}.",
                "Procesador a {} y el ventilador no pasa de {}.",
                temperature(c),
                speed(Some(rpm))
            ),
        ),
        (State::Stuck, ..) => (
            tr("Fan stuck?", "Ventoinha travada?", "¿Ventilador atascado?"),
            tr("The last reading failed.", "A última leitura falhou.", "La última lectura falló.").into(),
        ),
        (State::Suspected, ..) => (
            tr("Checking the fan", "Conferindo a ventoinha", "Comprobando el ventilador"),
            tr(
                "Hot CPU with a slow fan. You will be warned if it lasts 20 seconds.",
                "Processador quente com rotação baixa. Aviso se continuar por 20 segundos.",
                "Procesador caliente con el ventilador lento. Recibirás un aviso si dura 20 segundos.",
            )
            .into(),
        ),
        (State::Normal, Some(_), Some(_)) => (
            tr("Fans are responding", "Ventoinhas respondendo", "Los ventiladores responden"),
            r.problem.clone().unwrap_or_default(),
        ),
        _ if l.cpu_not_reported() => (
            tr("No fan alert on this model", "Sem alerta neste modelo", "Sin aviso en este modelo"),
            r.problem.clone().unwrap_or_default(),
        ),
        // The number received only matters to whoever reads the terminal.
        _ if l
            .failures
            .iter()
            .any(|f| matches!(f.1, ReadError::ImpossibleValue(_))) =>
        {
            (
                tr("No reading", "Sem leitura", "Sin lectura"),
                tr(
                    "The laptop sent an invalid reading. Trying again.",
                    "O notebook enviou uma leitura inválida. Tentando de novo.",
                    "El portátil envió una lectura no válida. Intentando de nuevo.",
                )
                .into(),
            )
        }
        _ => (
            tr("No reading", "Sem leitura", "Sin lectura"),
            r.problem
                .clone()
                .unwrap_or_else(|| tr("Trying again.", "Tentando de novo.", "Intentando de nuevo.").into()),
        ),
    }
}

fn capitalize(headline: &str) -> String {
    let mut letters = headline.chars();
    letters
        .next()
        .map(|c| c.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

/// `3800` becomes `3,800 RPM`, or `3.800 RPM` in Portuguese and Spanish.
fn speed(rpm: Option<u16>) -> String {
    match rpm {
        None => tr("no reading", "sem leitura", "sin lectura").into(),
        Some(v) if v >= 1_000 => trf!(
            "{},{:03} RPM",
            "{}.{:03} RPM",
            "{}.{:03} RPM",
            v / 1_000,
            v % 1_000
        ),
        Some(v) => format!("{v} RPM"),
    }
}

/// From 0 to 1. Zero is only for no reading, which hides the bar.
fn bar_height(rpm: u16, top: f32) -> f32 {
    (f32::from(rpm) / top).clamp(0.02, 1.0)
}

/// `5 min ago`.
fn ago(seconds: u64) -> String {
    match seconds {
        0..30 => tr("now", "agora", "ahora").into(),
        30..60 => trf!("{seconds} s ago", "há {seconds} s", "hace {seconds} s"),
        60..3_600 => trf!("{} min ago", "há {} min", "hace {} min", seconds / 60),
        _ => trf!("{} ago", "há {}", "hace {}", lasting(seconds)),
    }
}

/// `5 h 20 min`.
fn lasting(seconds: u64) -> String {
    match (seconds / 3_600, seconds / 60 % 60) {
        (0, 0) => format!("{seconds} s"),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// `21:34`, some time before a moment written as `2026-12-24 22:00:00`.
fn clock(now: &str, age: Duration) -> Option<String> {
    let mut parts = now
        .split(' ')
        .nth(1)?
        .split(':')
        .map(|p| p.parse::<u64>().ok());
    let minutes = parts.next()?? * 60 + parts.next()??;
    let then = (minutes + 2 * 1_440).checked_sub(age.as_secs() / 60)? % 1_440;
    Some(format!("{:02}:{:02}", then / 60, then % 60))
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
    window.set_ranges(ModelRc::new(VecModel::from(rows.collect::<Vec<_>>())));
}

/// Everything the charts and the summary need.
struct Charts {
    recent: Series,
    day: Day,
    timestamp: fn() -> String,
}

impl Charts {
    /// Span and minutes per point of the longer periods the person can choose.
    fn long(period: i32) -> Option<(Duration, u64)> {
        match period {
            1 => Some((Duration::from_secs(3_600), 1)),
            2 => Some((DAY, 5)),
            _ => None,
        }
    }

    fn push(&mut self, l: &Reading) {
        self.recent.push(l);
        self.day.add(Duration::ZERO, l);
    }

    fn line(&self, period: i32) -> String {
        match Charts::long(period) {
            Some((span, step)) => self.day.line(span, step),
            None => self.recent.line(),
        }
    }

    fn point(&self, at: f32, period: i32) -> Option<(f32, f32, String)> {
        match Charts::long(period) {
            Some((span, step)) => self.day.point(at, span, step),
            None => self.recent.point(at),
        }
    }
}

/// Last 10 minutes of CPU temperature and fan speed.
struct Series {
    began: Instant,
    /// Moment, counted from `began - PERIOD`, temperature and speed.
    itens: VecDeque<(Duration, Option<u8>, Option<u16>)>,
}

impl Series {
    fn new(past: &[(Duration, Reading)]) -> Series {
        Series {
            began: Instant::now(),
            itens: past
                .iter()
                .map(|(age, l)| (PERIOD.saturating_sub(*age), l.cpu_c, l.cpu_rpm))
                .collect(),
        }
    }

    fn now(&self) -> Duration {
        PERIOD + self.began.elapsed()
    }

    fn push(&mut self, l: &Reading) {
        let now = self.now();
        self.itens.push_back((now, l.cpu_c, l.cpu_rpm));
        while self.itens.front().is_some_and(|(t, ..)| *t + PERIOD < now) {
            self.itens.pop_front();
        }
    }

    /// Position from 0 (ten minutes ago) to 1 (now).
    fn position(&self, t: Duration, now: Duration) -> f32 {
        1.0 - now.saturating_sub(t).as_secs_f32() / PERIOD.as_secs_f32()
    }

    /// Drawing in 680 x 84, from 40 to 100 degrees. Without a reading, the line breaks.
    fn line(&self) -> String {
        let now = self.now();
        let mut d = String::new();
        let mut previous: Option<Duration> = None;
        for (t, c, _) in &self.itens {
            let Some(c) = c else {
                previous = None;
                continue;
            };
            let linked = previous.is_some_and(|a| t.saturating_sub(a) <= GAP);
            let x = self.position(*t, now).max(0.0) * 680.0;
            let y = chart_y(*c);
            let _ = write!(d, "{}{x:.1} {y:.1}", if linked { 'L' } else { 'M' });
            previous = Some(*t);
        }
        d
    }

    /// Reading closest to a position of the chart, from 0 to 1: its place in pixels and its text.
    fn point(&self, at: f32) -> Option<(f32, f32, String)> {
        let now = self.now();
        let distance = |t: Duration| (self.position(t, now) - at).abs();
        let (t, c) = self
            .itens
            .iter()
            .filter_map(|(t, c, _)| Some((*t, (*c)?)))
            .min_by(|a, b| distance(a.0).total_cmp(&distance(b.0)))?;
        // Far from any reading there is nothing to say.
        if distance(t) > GAP.as_secs_f32() / PERIOD.as_secs_f32() {
            return None;
        }
        let x = self.position(t, now).max(0.0) * 680.0;
        let note = format!(
            "{}, {}",
            temperature(c),
            ago(now.saturating_sub(t).as_secs())
        );
        Some((x, chart_y(c), note))
    }

    /// Last speed of each 30-second slice.
    fn bars(&self) -> Vec<Option<u16>> {
        let now = self.now();
        let mut c = vec![None; BARS];
        for (t, _, rpm) in &self.itens {
            let i = (self.position(*t, now).max(0.0) * BARS as f32) as usize;
            c[i.min(BARS - 1)] = *rpm;
        }
        c
    }
}

/// Height in the drawing, which goes from 40 to 100 degrees in 84 pixels.
fn chart_y(celsius: u8) -> f32 {
    (100.0 - f32::from(celsius)).clamp(0.0, 60.0) / 60.0 * 84.0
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

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(c: u8, rpm: u16) -> Reading {
        Reading {
            cpu_c: Some(c),
            cpu_rpm: Some(rpm),
            ..Reading::default()
        }
    }

    #[test]
    fn numbers_and_sentences_in_every_language() {
        assert_eq!(speed(Some(3_050)), "3,050 RPM");
        assert_eq!(speed(Some(0)), "0 RPM");
        assert_eq!(speed(None), "no reading");
        assert_eq!(capitalize("é só"), "É só");
        assert_eq!(ago(3 * 3_600 + 1_200), "3 h 20 min ago");
        let at = |age| clock("2026-12-24 00:10:00", Duration::from_secs(age)).unwrap();
        assert_eq!(
            (at(0), at(1_200), at(86_400)),
            ("00:10".into(), "23:50".into(), "00:10".into())
        );
        assert_eq!(clock("?", Duration::ZERO), None);
        let mut r = Snapshot {
            reading: reading(91, 2_800),
            state: State::Stuck,
            problem: None,
        };
        assert!(headline(&r).1.contains("91 °C") && headline(&r).1.contains("2,800"));
        r.state = State::Normal;
        assert_eq!(headline(&r).0, "Fans are responding");
        r.reading = Reading::default();
        assert_eq!(headline(&r).0, "No reading");
        Language::Portuguese.set();
        assert_eq!(headline(&r).0, "Sem leitura");
        assert_eq!(speed(Some(3_050)), "3.050 RPM");
        Language::Spanish.set();
        assert_eq!(headline(&r).0, "Sin lectura");
    }

    #[test]
    fn chart_breaks_where_readings_are_missing() {
        let s = |t| Duration::from_secs(t);
        let series = Series::new(&[
            (s(600), reading(100, 5_200)),
            (s(598), reading(40, 5_200)),
            (s(300), reading(70, 2_600)),
            (s(298), Reading::default()),
            (s(296), reading(70, 2_600)),
        ]);
        assert_eq!(series.line().matches('M').count(), 3);
        assert_eq!(series.line().matches('L').count(), 1);
        let c = series.bars();
        assert_eq!((c[0], c[5]), (Some(5_200), None));
        assert_eq!(
            (bar_height(5_200, SPEED_TOP), bar_height(0, SPEED_TOP)),
            (1.0, 0.02)
        );
    }

    #[test]
    fn the_chart_tells_the_reading_under_the_mouse() {
        let s = |t| Duration::from_secs(t);
        let series = Series::new(&[(s(300), reading(70, 2_600)), (s(0), reading(100, 5_200))]);
        let (x, y, note) = series.point(0.5).expect("there is a reading in the middle");
        assert_eq!((x.round(), y), (340.0, 42.0));
        assert!(note.starts_with("70") && note.contains('5'), "{note}");
        assert_eq!(series.point(0.2), None);
    }
}
