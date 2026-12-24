//! Simulated laptop, with the numbers measured on the Dell G15 5515 in November 2026.

use fansentry_core::{Query, ReadError, Source};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    Idle,
    Load,
    GMode,
    Stuck,
    /// Dell's interface stopped replying.
    Silent,
    /// The firmware returns numbers that make no sense.
    Faulty,
    /// Another laptop: two CPU fans, no graphics card items, no G-Mode and newer profile codes.
    OtherModel,
}

impl Scenario {
    pub const ALL: [(&'static str, Scenario); 7] = [
        ("idle", Scenario::Idle),
        ("load", Scenario::Load),
        ("g-mode", Scenario::GMode),
        ("stuck", Scenario::Stuck),
        ("silent", Scenario::Silent),
        ("faulty", Scenario::Faulty),
        ("other-model", Scenario::OtherModel),
    ];

    pub fn by_name(name: &str) -> Option<Scenario> {
        Scenario::ALL
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, c)| *c)
    }
}

#[derive(Debug)]
pub struct Simulator {
    pub scenario: Scenario,
    /// Everything that was requested, for the tests to check.
    pub requests: Vec<(Query, u8)>,
}

impl Simulator {
    pub fn new(scenario: Scenario) -> Simulator {
        Simulator {
            scenario,
            requests: Vec::new(),
        }
    }
}

impl Source for Simulator {
    fn model(&self) -> Option<String> {
        Some(match self.scenario {
            Scenario::OtherModel => "Alienware x14".into(),
            _ => "Dell G15 5515".into(),
        })
    }

    fn query(&mut self, query: Query, argument: u8) -> Result<u32, ReadError> {
        self.requests.push((query, argument));
        // CPU °C, GPU °C, CPU RPM, GPU RPM, profile, G-Mode
        let (cpu, gpu, cpu_speed, gpu_speed, profile, g) = match self.scenario {
            Scenario::Idle => (48, 44, 0, 0, 0x97, 0),
            Scenario::Load => (90, 74, 3_400, 3_100, 0x97, 0),
            Scenario::GMode => (82, 68, 5_000, 4_700, 0xAB, 1),
            Scenario::Stuck => (91, 78, 2_800, 2_500, 0x97, 0),
            Scenario::Silent => return Err(ReadError::NoReply),
            Scenario::OtherModel => {
                return Ok(match (query, argument) {
                    (Query::Description, _) => 0x01_00_01_02,
                    (Query::Identifier, i) => *[0x32, 0x3B, 0x101, 0xA0]
                        .get(i as usize)
                        .unwrap_or(&u32::MAX),
                    (Query::Temperature, 0x01) => 71,
                    (Query::Speed, 0x32) => 3_300,
                    (Query::Speed, 0x3B) => 3_100,
                    (Query::MaxSpeed, 0x32 | 0x3B) => 5_600,
                    (Query::CurrentProfile, _) => 0xA1,
                    _ => u32::MAX,
                })
            }
            Scenario::Faulty => (0, 250, u32::MAX, 60_000, 0x97, 7),
        };
        let error = u32::MAX;
        Ok(match (query, argument) {
            (Query::Description, _) => 0x01_00_02_02,
            (Query::Identifier, i) => *[0x32, 0x33, 0x101, 0x106, 0x97]
                .get(i as usize)
                .unwrap_or(&error),
            (Query::Temperature, 0x01) => cpu,
            (Query::Temperature, 0x06) => gpu,
            (Query::Speed, 0x32) => cpu_speed,
            (Query::Speed, 0x33) => gpu_speed,
            (Query::MaxSpeed, 0x32) => 5_000,
            (Query::MaxSpeed, 0x33) => 4_700,
            (Query::CurrentProfile, _) => profile,
            (Query::Boost, 0x32 | 0x33) => 0,
            (Query::GMode, _) => g,
            _ => error,
        })
    }
}
