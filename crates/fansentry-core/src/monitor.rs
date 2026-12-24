//! Background reading for the tray and the window. It only delivers snapshots.

use crate::{tr, trf, Detector, History, Inventory, ReadError, Reading, Source, State};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

const INTERVAL: Duration = Duration::from_secs(2);
/// After waking up, the firmware needs a moment before it answers properly.
const SETTLE: Duration = Duration::from_secs(10);

/// While not connected, how often the failure is reported again.
const NOT_CONNECTED: Duration = Duration::from_secs(10);
/// If Windows gives up on sleeping, reading resumes by itself after this.
const MAX_SLEEP: Duration = Duration::from_secs(30);
/// A longer silence means the monitor stopped. Whoever shows the data must say so.
pub const SILENCE: Duration = Duration::from_secs(60);

pub enum Control {
    Suspend,
    Resume,
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub reading: Reading,
    pub state: State,
    pub problem: Option<String>,
}

impl Snapshot {
    pub fn initial() -> Snapshot {
        Snapshot {
            reading: Reading::default(),
            state: State::Normal,
            problem: Some(tr("Connecting...", "Conectando...", "Conectando...").into()),
        }
    }
}

/// Watches the monitor itself: if it stops, the last numbers must not stay on screen as current.
pub struct Watchdog {
    last: Instant,
    beat: Instant,
}

impl Default for Watchdog {
    fn default() -> Watchdog {
        Watchdog {
            last: Instant::now(),
            beat: Instant::now(),
        }
    }
}

impl Watchdog {
    pub fn heard(&mut self, now: Instant) {
        self.last = now;
    }

    /// Call every few seconds. Returns the alert when the monitor has gone silent.
    pub fn check(&mut self, now: Instant) -> Option<Snapshot> {
        // If this very check was late, the laptop was asleep, not the monitor.
        if now.saturating_duration_since(self.beat) > MAX_SLEEP {
            self.last = now;
        }
        self.beat = now;
        (now.saturating_duration_since(self.last) > SILENCE).then(|| Snapshot {
            reading: Reading::default(),
            state: State::NoReading,
            problem: Some(
                tr(
                    "the monitor stopped; close FanSentry and open it again",
                    "o monitor parou; feche e abra o FanSentry",
                    "el monitor se detuvo; cierra FanSentry y ábrelo de nuevo",
                )
                .into(),
            ),
        })
    }
}

pub type Connect = Box<dyn FnMut() -> Result<Box<dyn Source>, ReadError> + Send>;

/// `past` holds recent readings with the age of each one, oldest first.
/// Runs until it receives `Stop` or the owner of the controls goes away.
pub fn run(
    mut connect: Connect,
    path: Option<PathBuf>,
    timestamp: fn() -> String,
    past: &[(Duration, Reading)],
    controls: Receiver<Control>,
    deliver: impl Fn(Snapshot),
) {
    let began = Instant::now();
    let mut detector = Detector::default();
    let base = past.first().map_or(Duration::ZERO, |(age, _)| *age);
    let mut laptop: Option<Inventory> = None;
    let mut opened: Option<(Box<dyn Source>, Inventory)> = None;
    let mut history = None;
    // Each attempt may leave a thread stuck inside Windows: the pause doubles, up to half an hour.
    let (mut attempts, mut next_try, mut reason) = (0u32, Duration::ZERO, ReadError::NoReply);
    loop {
        if opened.is_none() && began.elapsed() >= next_try {
            let new = connect().and_then(|mut f| {
                let i = Inventory::discover(f.as_mut())?;
                Ok((f, i))
            });
            match new {
                Ok(c) => {
                    // The limit depends on the model, so the past is only judged after connecting.
                    if laptop.is_none() {
                        detector = Detector::for_laptop(&c.1);
                        for (age, reading) in past {
                            detector.observe(base.saturating_sub(*age), reading);
                        }
                    }
                    laptop = Some(c.1.clone());
                    opened = Some(c);
                    attempts = 0;
                }
                Err(e) => {
                    let pause = NOT_CONNECTED * 2u32.pow(attempts.min(8));
                    next_try = began.elapsed() + pause.min(Duration::from_secs(1_800));
                    attempts += 1;
                    reason = e;
                }
            }
        }
        let (reading, mut wait) = match &mut opened {
            Some((source, inventory)) => (Reading::take(source.as_mut(), inventory), INTERVAL),
            None => (
                Reading {
                    failures: vec![(tr("connection", "conexão", "conexión"), reason.clone())],
                    ..Reading::default()
                },
                NOT_CONNECTED,
            ),
        };
        let failed = !reading.failures.is_empty();
        let state = detector.observe(base + began.elapsed(), &reading);
        let recorded = record(&mut history, path.as_ref(), &timestamp(), &reading, state);
        let problem = match (reading.failures.first(), recorded) {
            (Some((name, e)), _) => Some(format!("{name}: {e}")),
            (None, Err(e)) => Some(trf!(
                "history not recorded: {e}",
                "histórico não gravado: {e}",
                "historial no guardado: {e}"
            )),
            (None, Ok(())) => None,
        };
        deliver(Snapshot {
            reading,
            state,
            problem,
        });
        loop {
            match controls.recv_timeout(wait) {
                Err(RecvTimeoutError::Timeout) => break,
                Ok(Control::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Control::Suspend) => wait = MAX_SLEEP,
                // Time asleep does not count as a stuck fan.
                Ok(Control::Resume) => {
                    detector = laptop
                        .as_ref()
                        .map_or_else(Detector::default, Detector::for_laptop);
                    if failed {
                        // Starts over instead of waiting for the pause from before the sleep.
                        opened = None;
                    }
                    (attempts, next_try) = (0, Duration::ZERO);
                    wait = SETTLE;
                }
            }
        }
    }
}

/// A failure to record does not stop monitoring; the next round tries to open the file again.
fn record(
    history: &mut Option<History>,
    path: Option<&PathBuf>,
    timestamp: &str,
    reading: &Reading,
    state: State,
) -> std::io::Result<()> {
    let Some(path) = path else {
        return Ok(());
    };
    let mut h = match history.take() {
        Some(h) => h,
        None => History::open(path)?,
    };
    h.record(timestamp, reading, state)?;
    *history = Some(h);
    Ok(())
}
