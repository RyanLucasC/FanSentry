//! FanSentry's window. It only shows what the monitor reads.

use fansentry_core::monitor::{self, Connect, Control, Snapshot, Watchdog};
use fansentry_core::{
    is_measured, recent, temperature, tr, trf, Language, Reading, State, Unit, VERSION,
};
use slint::{ComponentHandle, Model, ModelRc, PlatformError, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fmt::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};

pub mod icon;

mod ui {
    slint::include_modules!();
}
use ui::{Dot, Lang, MainWindow};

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
}

/// Does the tray open when the user signs in?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Startup {
    /// Not the installed copy, or Windows did not answer.
    Unavailable,
    Off,
    On,
}

/// Opens the window and only returns when it closes. `history` is the file the tray records.
pub fn open(
    connect: Connect,
    history: Option<PathBuf>,
    timestamp: fn() -> String,
    simulated: bool,
    model: Option<String>,
    startup: Startup,
    actions: Actions,
) -> Result<(), PlatformError> {
    let window = MainWindow::new()?;
    window.set_window_title(title(simulated).into());
    window.set_version(VERSION.into());
    window.set_measured(model.as_deref().is_some_and(is_measured));
    window.set_model(model.unwrap_or_default().into());
    window.set_simulated(simulated);
    let animated = animations_enabled();
    window.set_animated(animated);
    window.set_opening(if animated { 0 } else { 3 });
    window.set_bars(ModelRc::new(VecModel::from(vec![0.0; BARS])));
    window.set_dots(ModelRc::new(VecModel::from(dots())));

    let past = history.map_or_else(Vec::new, |c| recent(&c, &timestamp(), PERIOD));
    let series = Rc::new(RefCell::new(Series::new(&past)));
    show(&window, &Snapshot::initial(), &series.borrow());
    window.on_chart_hovered({
        let (series, weak) = (Rc::clone(&series), window.as_weak());
        move |at| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let point = series.borrow().point(at);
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
    let mut shown = Snapshot::initial();
    let mut has_icon = false;
    let mut watchdog = Watchdog::default();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(250),
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !has_icon {
                icon::apply();
                has_icon = true;
            }
            window.set_shown(!window.window().is_minimized());
            if switched.take() {
                show(&window, &shown, &series.borrow());
            }
            if let Some(r) = watchdog.check(Instant::now()) {
                show(&window, &r, &series.borrow());
            }
            for r in snapshots.try_iter() {
                watchdog.heard(Instant::now());
                series.borrow_mut().push(&r.reading);
                show(&window, &r, &series.borrow());
                shown = r;
            }
        },
    );
    let result = window.run();
    let _ = controls.send(Control::Stop);
    // A reading stuck in the firmware must not hold the window open.
    let limit = Instant::now() + Duration::from_millis(500);
    while !reading.is_finished() && Instant::now() < limit {
        thread::sleep(Duration::from_millis(20));
    }
    result
}

fn show(window: &MainWindow, r: &Snapshot, series: &Series) {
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
    window.set_gpu_speed(speed(l.gpu_rpm).into());
    window.set_chart(series.line().into());
    // The same rows, so that the bars grow instead of being replaced.
    let (bars, rows) = (series.bars(), window.get_bars());
    for (i, rpm) in bars.iter().enumerate() {
        rows.set_row_data(i, rpm.map_or(0.0, bar_height));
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
fn bar_height(rpm: u16) -> f32 {
    (f32::from(rpm) / SPEED_TOP).clamp(0.02, 1.0)
}

/// `5 min ago`.
fn ago(seconds: u64) -> String {
    match seconds {
        0..30 => tr("now", "agora", "ahora").into(),
        30..60 => trf!("{seconds} s ago", "há {seconds} s", "hace {seconds} s"),
        _ => trf!("{} min ago", "há {} min", "hace {} min", seconds / 60),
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
            let linked = previous.is_some_and(|a| *t - a <= GAP);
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
        assert_eq!((bar_height(5_200), bar_height(0)), (1.0, 0.02));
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
