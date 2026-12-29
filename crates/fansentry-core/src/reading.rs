use crate::mode::Balanced;
use crate::{tr, trf, Query, ReadError, Source};
use std::fmt;

pub const CPU_FAN: u8 = 0x32;
pub const GPU_FAN: u8 = 0x33;
/// Larger models have a second fan for the same part.
const CPU_FANS: [u8; 2] = [CPU_FAN, 0x3B];
const GPU_FANS: [u8; 2] = [GPU_FAN, 0x3C];
const SENSOR_CPU: u8 = 0x01;
const SENSOR_GPU: u8 = 0x06;

/// More items than this means an invalid reply.
const MAX_ITEMS: u32 = 32;
const TEMPERATURES: std::ops::RangeInclusive<u32> = 1..=115;
const SPEED_LIMIT: u32 = 12_000;

/// The only model where a stuck fan was measured: 2,800 RPM, with 3,100 or more when healthy.
const MEASURED_MODEL: &str = "G15 5515";
const MEASURED_SLOW_RPM: u16 = 3_000;
/// Used when the firmware does not report the maximum speed.
const UNKNOWN_SLOW_RPM: u16 = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Quiet,
    Balanced,
    BalancedPerformance,
    Performance,
    Cool,
    LowPower,
    GMode,
    Custom,
    Other(u8),
}

impl Profile {
    fn from_code(code: u8) -> Profile {
        match code {
            // Two families of codes: 0x9_ on older models and 0xA_ on newer ones.
            0x96 | 0xA3 => Profile::Quiet,
            0x97 | 0xA0 => Profile::Balanced,
            0x98 | 0xA1 => Profile::BalancedPerformance,
            0x99 | 0xA4 => Profile::Performance,
            0xA2 => Profile::Cool,
            0xA5 => Profile::LowPower,
            0xAB => Profile::GMode,
            0x00 => Profile::Custom,
            other => Profile::Other(other),
        }
    }
}

impl Profile {
    /// Name for the history, the same in every language.
    pub fn id(self) -> String {
        match self {
            Profile::Quiet => "Quiet".into(),
            Profile::Balanced => "Balanced".into(),
            Profile::BalancedPerformance => "Balanced performance".into(),
            Profile::Performance => "Performance".into(),
            Profile::Cool => "Cool".into(),
            Profile::LowPower => "Low power".into(),
            Profile::GMode => "G-Mode".into(),
            Profile::Custom => "Custom".into(),
            Profile::Other(c) => format!("0x{c:02X}"),
        }
    }
}

impl fmt::Display for Profile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Profile::Custom => f.write_str(&trf!(
                "Custom (AWCC)",
                "Personalizado (AWCC)",
                "Personalizado (AWCC)"
            )),
            Profile::Other(c) => f.write_str(&trf!(
                "unknown (0x{c:02X})",
                "desconhecido (0x{c:02X})",
                "desconocido (0x{c:02X})"
            )),
            Profile::Quiet => f.write_str(tr("Quiet", "Silencioso", "Silencioso")),
            Profile::Balanced => f.write_str(tr("Balanced", "Equilibrado", "Equilibrado")),
            Profile::BalancedPerformance => f.write_str(tr(
                "Balanced performance",
                "Equilibrado forte",
                "Equilibrado alto",
            )),
            Profile::Performance => f.write_str(tr("Performance", "Desempenho", "Rendimiento")),
            Profile::Cool => f.write_str(tr("Cool", "Frio", "Frío")),
            Profile::LowPower => f.write_str(tr("Low power", "Economia", "Ahorro")),
            Profile::GMode => f.write_str("G-Mode"),
        }
    }
}

fn read_raw(source: &mut dyn Source, query: Query, argument: u8) -> Result<u32, ReadError> {
    match source.query(query, argument)? {
        // The Linux driver treats both as "failed".
        0xFFFF_FFFE | u32::MAX => Err(ReadError::Firmware),
        value => Ok(value),
    }
}

/// What the firmware says the laptop has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inventory {
    pub fans: Vec<u8>,
    pub sensors: Vec<u8>,
    /// Alienware models may not have it.
    pub has_g_mode: bool,
    /// Was this model tested on real hardware?
    pub measured: bool,
    /// Below this speed, the fan of a hot CPU is suspected of being stuck.
    pub slow_cpu_rpm: u16,
    /// Same, in the profiles that keep the fan slow on purpose.
    pub quiet_cpu_rpm: u16,
    /// Code that goes back to Balanced. Without it, the mode is never changed: either the model was
    /// not tested, or it has no G-Mode, or its firmware does not list Balanced.
    pub balanced: Option<Balanced>,
}

impl Inventory {
    pub fn discover(source: &mut dyn Source) -> Result<Inventory, ReadError> {
        let description = read_raw(source, Query::Description, 0)?;
        let (fans, sensors) = (description & 0xFF, description >> 8 & 0xFF);
        if fans == 0 || fans + sensors > MAX_ITEMS {
            return Err(ReadError::ImpossibleValue(description));
        }
        // The firmware lists the fans first, then the sensors. The
        // sensors carry an extra bit (0x101, 0x106); the code is in the first byte.
        let mut codes = Vec::new();
        for position in 0..fans + sensors {
            codes.push((read_raw(source, Query::Identifier, position as u8)? & 0xFF) as u8);
        }
        let listed = fans + sensors;
        let sensors = codes.split_off(fans as usize);
        let has_g_mode = match insist(source, Query::GMode, 0) {
            Ok(_) => true,
            Err(e @ (ReadError::NoReply | ReadError::NoPermission)) => return Err(e),
            Err(_) => false,
        };
        let measured = source.model().is_some_and(|m| is_measured(&m));
        let mut balanced = None;
        if measured && has_g_mode {
            // The profiles come last, after items nobody has explained yet.
            let first = listed + (description >> 16 & 0xFF);
            let profiles = description >> 24;
            if first + profiles <= MAX_ITEMS {
                for position in first..first + profiles {
                    // Without this list the mode cannot change, but the readings go on.
                    match insist(source, Query::Identifier, position as u8) {
                        Ok(code) => balanced = balanced.or(Balanced::from_code(code)),
                        Err(e @ (ReadError::NoReply | ReadError::NoPermission)) => return Err(e),
                        Err(_) => {}
                    }
                }
            }
        }
        let slow_cpu_rpm = if measured {
            MEASURED_SLOW_RPM
        } else {
            // Not measured on these models: only a clearly slow fan counts, to avoid false alarms.
            // With two CPU fans, the smaller maximum counts, since the slowest fan is the one judged.
            let mut limit = None;
            for fan in CPU_FANS.into_iter().filter(|f| codes.contains(f)) {
                match max_speed(source, fan) {
                    Ok(max) => {
                        let slow = max / 5 * 2;
                        limit = Some(limit.map_or(slow, |l: u16| l.min(slow)));
                    }
                    Err(e @ (ReadError::NoReply | ReadError::NoPermission)) => return Err(e),
                    Err(_) => {}
                }
            }
            limit.unwrap_or(UNKNOWN_SLOW_RPM)
        };
        Ok(Inventory {
            fans: codes,
            sensors,
            has_g_mode,
            measured,
            slow_cpu_rpm,
            quiet_cpu_rpm: if measured {
                slow_cpu_rpm
            } else {
                slow_cpu_rpm.min(UNKNOWN_SLOW_RPM)
            },
            balanced,
        })
    }
}

/// Reads again after a passing error, which must not hide an item until the next start.
fn insist(source: &mut dyn Source, query: Query, argument: u8) -> Result<u32, ReadError> {
    match read_raw(source, query, argument) {
        Err(ReadError::System(_) | ReadError::Firmware) => read_raw(source, query, argument),
        result => result,
    }
}

/// Was this model tested on real hardware?
pub fn is_measured(model: &str) -> bool {
    model.contains(MEASURED_MODEL)
}

/// Highest speed the firmware reports for the fan.
pub fn max_speed(source: &mut dyn Source, fan: u8) -> Result<u16, ReadError> {
    match read_raw(source, Query::MaxSpeed, fan)? {
        v if (1..=SPEED_LIMIT).contains(&v) => Ok(v as u16),
        v => Err(ReadError::ImpossibleValue(v)),
    }
}

/// One look at the laptop. `None` means "no reading".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reading {
    pub cpu_c: Option<u8>,
    pub gpu_c: Option<u8>,
    pub cpu_rpm: Option<u16>,
    pub gpu_rpm: Option<u16>,
    pub profile: Option<Profile>,
    pub g_mode: Option<bool>,
    /// What is added to the speed of the CPU fan and of the graphics card fan, from 0 to 255. Only read
    /// on a laptop where the mode can change.
    pub boost: Option<[u8; 2]>,
    /// This model has no such item: not a failure.
    pub no_gpu_sensor: bool,
    pub no_gpu_fan: bool,
    /// What failed and why, to show the user.
    pub failures: Vec<(&'static str, ReadError)>,
}

impl Reading {
    /// The model does not report the CPU items, so there will never be a fan alert.
    pub fn cpu_not_reported(&self) -> bool {
        let absent = |f: &(&str, ReadError)| f.1 == ReadError::NotPresent;
        self.failures.iter().any(absent)
    }

    /// Speeds of the CPU fan and of the graphics card fan.
    pub fn fans(&self) -> [Option<u16>; 2] {
        [self.cpu_rpm, self.gpu_rpm]
    }

    /// Is any fan at 0 RPM?
    pub fn fan_stopped(&self) -> bool {
        self.fans().contains(&Some(0))
    }

    pub fn take(source: &mut dyn Source, inventory: &Inventory) -> Reading {
        let mut reader = Reader {
            source,
            failures: Vec::new(),
        };
        let present = |fans: [u8; 2]| -> Vec<u8> {
            fans.into_iter()
                .filter(|f| inventory.fans.contains(f))
                .collect()
        };
        // The CPU is always expected. A model without GPU items has nothing wrong with it.
        let has_gpu_sensor = inventory.sensors.contains(&SENSOR_GPU);
        if !inventory.sensors.contains(&SENSOR_CPU) {
            reader.missing(tr(
                "CPU temperature",
                "temperatura da CPU",
                "temperatura de la CPU",
            ));
        }
        let cpu_c = if !inventory.sensors.contains(&SENSOR_CPU) {
            None
        } else {
            reader.temperature(
                tr(
                    "CPU temperature",
                    "temperatura da CPU",
                    "temperatura de la CPU",
                ),
                SENSOR_CPU,
            )
        };
        let gpu_c = has_gpu_sensor
            .then(|| {
                reader.temperature(
                    tr(
                        "GPU temperature",
                        "temperatura da GPU",
                        "temperatura de la GPU",
                    ),
                    SENSOR_GPU,
                )
            })
            .flatten();
        let cpu_rpm = reader.speed(
            tr("CPU fan", "ventoinha da CPU", "ventilador de la CPU"),
            &present(CPU_FANS),
        );
        let gpu_fans = present(GPU_FANS);
        let gpu_rpm = (!gpu_fans.is_empty())
            .then(|| {
                reader.speed(
                    tr("GPU fan", "ventoinha da GPU", "ventilador de la GPU"),
                    &gpu_fans,
                )
            })
            .flatten();
        let profile = reader
            .value(
                tr("profile", "perfil", "perfil"),
                Query::CurrentProfile,
                0,
                |v| v & !0x1FF == 0,
            )
            .map(|v| Profile::from_code((v & 0xFF) as u8));
        let g_mode = inventory
            .has_g_mode
            .then(|| reader.value("G-Mode", Query::GMode, 0, |v| v <= 1))
            .flatten()
            .map(|v| v == 1);
        // Without it only the name of the mode is less exact, so it is not a failed reading.
        let silent = reader.failures.iter().any(|f| f.1 == ReadError::NoReply);
        let boost = inventory.balanced.filter(|_| !silent).and_then(|_| {
            let mut one = |fan| reader.source.query(Query::Boost, fan).ok();
            let (cpu, gpu) = (one(CPU_FAN)?, one(GPU_FAN)?);
            Some([u8::try_from(cpu).ok()?, u8::try_from(gpu).ok()?])
        });
        Reading {
            cpu_c,
            gpu_c,
            cpu_rpm,
            gpu_rpm,
            profile,
            g_mode,
            boost,
            no_gpu_sensor: !has_gpu_sensor,
            no_gpu_fan: gpu_fans.is_empty(),
            failures: reader.failures,
        }
    }
}

struct Reader<'a> {
    source: &'a mut dyn Source,
    failures: Vec<(&'static str, ReadError)>,
}

impl Reader<'_> {
    fn value(
        &mut self,
        name: &'static str,
        query: Query,
        argument: u8,
        is_valid: impl Fn(u32) -> bool,
    ) -> Option<u32> {
        // After a general error, insisting would only make the program wait longer.
        let result = match self.failures.last() {
            Some((_, e)) if e.is_fatal() => Err(e.clone()),
            _ => read_raw(self.source, query, argument),
        };
        match result {
            Ok(v) if is_valid(v) => Some(v),
            Ok(v) => {
                self.failures.push((name, ReadError::ImpossibleValue(v)));
                None
            }
            Err(e) => {
                self.failures.push((name, e));
                None
            }
        }
    }

    fn temperature(&mut self, name: &'static str, sensor: u8) -> Option<u8> {
        self.value(name, Query::Temperature, sensor, |v| {
            TEMPERATURES.contains(&v)
        })
        .map(|v| v as u8)
    }

    fn missing(&mut self, name: &'static str) {
        self.failures.push((name, ReadError::NotPresent));
    }

    /// With two fans, the slowest one counts: the other must not hide it.
    /// If any of them fails, there is no reading.
    fn speed(&mut self, name: &'static str, fans: &[u8]) -> Option<u16> {
        if fans.is_empty() {
            self.missing(name);
        }
        let speeds: Option<Vec<u32>> = fans
            .iter()
            .map(|&fan| self.value(name, Query::Speed, fan, |v| v <= SPEED_LIMIT))
            .collect();
        speeds?.into_iter().min().map(|v| v as u16)
    }
}
