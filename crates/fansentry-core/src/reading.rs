use crate::{tr, trf, Query, ReadError, Source};
use std::fmt;

pub const CPU_FAN: u8 = 0x32;
pub const GPU_FAN: u8 = 0x33;
const SENSOR_CPU: u8 = 0x01;
const SENSOR_GPU: u8 = 0x06;

/// More items than this means an invalid reply.
const MAX_ITEMS: u32 = 16;
const TEMPERATURES: std::ops::RangeInclusive<u32> = 1..=115;
const SPEED_LIMIT: u32 = 8_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Balanced,
    GMode,
    Custom,
    Other(u8),
}

impl Profile {
    fn from_code(code: u8) -> Profile {
        match code {
            0x97 => Profile::Balanced,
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
            Profile::Balanced => "Balanced".into(),
            Profile::GMode => "G-Mode".into(),
            Profile::Custom => "Custom".into(),
            Profile::Other(c) => format!("0x{c:02X}"),
        }
    }
}

impl fmt::Display for Profile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Profile::Balanced => write!(f, "Balanced"),
            Profile::GMode => write!(f, "G-Mode"),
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
        }
    }
}

fn read_raw(source: &mut dyn Source, query: Query, argument: u8) -> Result<u32, ReadError> {
    match source.query(query, argument)? {
        u32::MAX => Err(ReadError::Firmware),
        value => Ok(value),
    }
}

/// What the firmware says the laptop has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inventory {
    pub fans: Vec<u8>,
    pub sensors: Vec<u8>,
}

impl Inventory {
    pub fn discover(source: &mut dyn Source) -> Result<Inventory, ReadError> {
        let description = read_raw(source, Query::Description, 0)?;
        let (fans, sensors) = (description & 0xFF, description >> 8 & 0xFF);
        if fans == 0 || fans + sensors > MAX_ITEMS {
            return Err(ReadError::ImpossibleValue(description));
        }
        // The firmware lists the fans first, then the sensors. On this model the
        // sensors carry an extra bit (0x101, 0x106); the code is in the first byte.
        let mut codes = Vec::new();
        for position in 0..fans + sensors {
            codes.push((read_raw(source, Query::Identifier, position as u8)? & 0xFF) as u8);
        }
        let sensors = codes.split_off(fans as usize);
        Ok(Inventory {
            fans: codes,
            sensors,
        })
    }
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
    /// What failed and why, to show the user.
    pub failures: Vec<(&'static str, ReadError)>,
}

impl Reading {
    pub fn take(source: &mut dyn Source, inventory: &Inventory) -> Reading {
        let mut reader = Reader {
            source,
            failures: Vec::new(),
        };
        let has_fan = |c| inventory.fans.contains(&c);
        let has_sensor = |c| inventory.sensors.contains(&c);
        let cpu_c = reader.temperature(
            tr(
                "CPU temperature",
                "temperatura da CPU",
                "temperatura de la CPU",
            ),
            SENSOR_CPU,
            has_sensor(SENSOR_CPU),
        );
        let gpu_c = reader.temperature(
            tr(
                "GPU temperature",
                "temperatura da GPU",
                "temperatura de la GPU",
            ),
            SENSOR_GPU,
            has_sensor(SENSOR_GPU),
        );
        let cpu_rpm = reader.speed(
            tr("CPU fan", "ventoinha da CPU", "ventilador de la CPU"),
            CPU_FAN,
            has_fan(CPU_FAN),
        );
        let gpu_rpm = reader.speed(
            tr("GPU fan", "ventoinha da GPU", "ventilador de la GPU"),
            GPU_FAN,
            has_fan(GPU_FAN),
        );
        let profile = reader
            .value(
                tr("profile", "perfil", "perfil"),
                Query::CurrentProfile,
                0,
                |v| v & !0x1FF == 0,
            )
            .map(|v| Profile::from_code((v & 0xFF) as u8));
        let g_mode = reader
            .value("G-Mode", Query::GMode, 0, |v| v <= 1)
            .map(|v| v == 1);
        Reading {
            cpu_c,
            gpu_c,
            cpu_rpm,
            gpu_rpm,
            profile,
            g_mode,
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

    fn temperature(&mut self, name: &'static str, sensor: u8, exists: bool) -> Option<u8> {
        if !exists {
            self.failures.push((name, ReadError::NotPresent));
            return None;
        }
        self.value(name, Query::Temperature, sensor, |v| {
            TEMPERATURES.contains(&v)
        })
        .map(|v| v as u8)
    }

    fn speed(&mut self, name: &'static str, fan: u8, exists: bool) -> Option<u16> {
        if !exists {
            self.failures.push((name, ReadError::NotPresent));
            return None;
        }
        self.value(name, Query::Speed, fan, |v| v <= SPEED_LIMIT)
            .map(|v| v as u16)
    }
}
