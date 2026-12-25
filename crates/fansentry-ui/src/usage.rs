//! How busy the processor, the graphics card and the memory are. Read-only Windows counters.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{FILETIME, LUID};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

const EVERY: Duration = Duration::from_secs(2);

/// Percentages. `None` when Windows did not say.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub cpu: Option<u8>,
    pub gpu: Option<u8>,
    pub memory: Option<u8>,
}

/// Sends the usage every two seconds while the window is visible, until the receiver is gone.
pub fn watch(simulated: bool, visible: Arc<AtomicBool>, output: Sender<Usage>) {
    thread::spawn(move || {
        if simulated {
            let _ = output.send(Usage {
                cpu: Some(64),
                gpu: Some(87),
                memory: Some(52),
            });
            return;
        }
        let mut meter = Meter::new();
        let (mut usage, mut seen) = (Usage::default(), true);
        loop {
            thread::sleep(EVERY);
            let visible = visible.load(Ordering::Relaxed);
            if visible && seen {
                usage = meter.read();
            } else if visible {
                // Back on screen: the time without measuring must not count.
                meter.read();
            }
            seen = visible;
            if output.send(usage).is_err() {
                return;
            }
        }
    });
}

pub struct Meter {
    /// Idle and total processor time at the last reading.
    cpu: Option<(u64, u64)>,
    gpu: Option<Gpu>,
}

impl Meter {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Meter {
        Meter {
            cpu: cpu_times(),
            gpu: Gpu::open(),
        }
    }

    /// Since the last time.
    pub fn read(&mut self) -> Usage {
        let now = cpu_times();
        let cpu = self.cpu.zip(now).and_then(|(old, new)| busy(old, new));
        self.cpu = now;
        Usage {
            cpu,
            gpu: self.gpu.as_ref().and_then(Gpu::read),
            memory: memory(),
        }
    }
}

fn busy((idle, total): (u64, u64), (new_idle, new_total): (u64, u64)) -> Option<u8> {
    let total = new_total.checked_sub(total).filter(|t| *t > 0)?;
    let idle = new_idle.checked_sub(idle)?.min(total);
    Some(((total - idle) * 100 / total) as u8)
}

fn cpu_times() -> Option<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = Default::default();
    // SAFETY: the pointers refer to live local variables.
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    let number = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    // The kernel time includes the idle time.
    Some((number(idle), number(kernel) + number(user)))
}

fn memory() -> Option<u8> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure states its own size.
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some(status.dwMemoryLoad.min(100) as u8)
}

/// The counters that Task Manager shows, only for the graphics card with the most memory.
struct Gpu {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    /// How the counters name that card.
    card: String,
}

impl Gpu {
    fn open() -> Option<Gpu> {
        let card = main_card()?;
        let card = format!("_luid_0x{:08x}_0x{:08x}_", card.HighPart, card.LowPart);
        let mut gpu = Gpu {
            query: PDH_HQUERY::default(),
            counter: PDH_HCOUNTER::default(),
            card,
        };
        // SAFETY: the pointers refer to live variables; `Drop` closes the query only if it opened.
        unsafe {
            if PdhOpenQueryW(None, 0, &mut gpu.query) != 0 {
                std::mem::forget(gpu);
                return None;
            }
            let path = w!("\\GPU Engine(*)\\Utilization Percentage");
            if PdhAddEnglishCounterW(gpu.query, path, 0, &mut gpu.counter) != 0 {
                return None;
            }
            // Two samples are needed: this is the first.
            PdhCollectQueryData(gpu.query);
        }
        Some(gpu)
    }

    fn read(&self) -> Option<u8> {
        const ITEM: usize = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let (mut bytes, mut count) = (0, 0);
        // SAFETY: the first call only asks for the size. The second writes at most `bytes` in a
        // buffer of at least that size, aligned for the items, which the names also point into.
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let format = PDH_FMT_DOUBLE;
            let r =
                PdhGetFormattedCounterArrayW(self.counter, format, &mut bytes, &mut count, None);
            if r != PDH_MORE_DATA {
                return None;
            }
            let mut items =
                vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); (bytes as usize).div_ceil(ITEM)];
            let to = Some(items.as_mut_ptr());
            if PdhGetFormattedCounterArrayW(self.counter, format, &mut bytes, &mut count, to) != 0 {
                return None;
            }
            let values = items.iter().take(count as usize).filter_map(|item| {
                let valid = [PDH_CSTATUS_VALID_DATA, PDH_CSTATUS_NEW_DATA];
                if !valid.contains(&item.FmtValue.CStatus) || item.szName.is_null() {
                    return None;
                }
                Some((
                    item.szName.to_string().ok()?,
                    item.FmtValue.Anonymous.doubleValue,
                ))
            });
            busiest_engine(values, &self.card)
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: the query was opened in `open` and is closed once.
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// Adds up the programs on each engine of the card. The busiest engine counts.
///
/// The names look like `pid_12_luid_0x00000000_0x0000C2D4_phys_0_eng_3_engtype_3D`.
fn busiest_engine(values: impl Iterator<Item = (String, f64)>, card: &str) -> Option<u8> {
    let mut engines: HashMap<String, f64> = HashMap::new();
    for (name, value) in values {
        let name = name.to_ascii_lowercase();
        if let Some((_, engine)) = name.split_once(card) {
            *engines.entry(engine.to_string()).or_default() += value;
        }
    }
    let top = engines.into_values().reduce(f64::max)?;
    Some(top.clamp(0.0, 100.0).round() as u8)
}

fn main_card() -> Option<LUID> {
    // SAFETY: plain queries on objects that live until the end of the block.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        (0..16)
            .map_while(|i| factory.EnumAdapters1(i).ok())
            .filter_map(|adapter| adapter.GetDesc1().ok())
            .max_by_key(|card| card.DedicatedVideoMemory)
            .map(|card| card.AdapterLuid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processor_time_becomes_a_percentage() {
        assert_eq!(busy((100, 1_000), (150, 1_200)), Some(75));
        assert_eq!(busy((0, 0), (0, 10)), Some(100));
        // No time passed, or the counters went back.
        assert_eq!(busy((5, 10), (5, 10)), None);
        assert_eq!(busy((5, 10), (4, 20)), None);
    }

    #[test]
    fn busiest_engine_of_the_right_card_counts() {
        let card = "_luid_0x00000000_0x0000c2d4_";
        let name = |pid, luid: &str, engine| {
            format!("pid_{pid}_luid_0x00000000_0x{luid}_phys_0_eng_{engine}_engtype_3D")
        };
        let values = [
            (name(1, "0000C2D4", 0), 30.4),
            (name(2, "0000C2D4", 0), 20.0),
            (name(1, "0000C2D4", 3), 40.0),
            (name(1, "0000AAAA", 0), 99.0),
        ];
        assert_eq!(busiest_engine(values.into_iter(), card), Some(50));
        let over = [(name(1, "0000C2D4", 0), 130.0)];
        assert_eq!(busiest_engine(over.into_iter(), card), Some(100));
        assert_eq!(busiest_engine(std::iter::empty(), card), None);
    }

    #[test]
    fn this_computer_can_be_read() {
        let mut meter = Meter::new();
        thread::sleep(Duration::from_millis(300));
        let began = std::time::Instant::now();
        let usage = meter.read();
        println!("{usage:?} in {:?}", began.elapsed());
        assert!(usage.cpu.is_some_and(|v| v <= 100));
        assert!(usage.memory.is_some_and(|v| (1..=100).contains(&v)));
        // A build machine may have no graphics card.
        assert!(usage.gpu.is_none_or(|v| v <= 100));
    }
}
