//! Simulated laptop, with the numbers measured on the Dell G15 5515 in November 2026.

use fansentry_core::mode::Command;
use fansentry_core::{Query, ReadError, Source};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    Idle,
    Load,
    GMode,
    Stuck,
    /// Both fans at 0 RPM in Balanced, as seen on a cold laptop. That a boost gets fans that already
    /// stopped going is a guess: on the real one it kept them from stopping.
    Stopped,
    /// Only the graphics card fan stopped.
    GpuFanStopped,
    /// Both fans stopped, whatever the mode, and the CPU goes on heating up.
    Emergency,
    /// Cold graphics card, in G-Mode. Without a boost, Balanced stops both fans, as measured on the G15
    /// 5515 on 2026-12-28.
    Cool,
    /// Too hot in Balanced, and cool enough in G-Mode to go back.
    Hot,
    /// Dell's interface stopped replying.
    Silent,
    /// The firmware returns numbers that make no sense.
    Faulty,
    /// Another laptop: two CPU fans, no graphics card items, no G-Mode and newer profile codes.
    OtherModel,
    /// Same as `Load`, but the laptop accepts a change of mode and stays as it was.
    ModeFails,
}

impl Scenario {
    pub const ALL: [(&'static str, Scenario); 13] = [
        ("idle", Scenario::Idle),
        ("load", Scenario::Load),
        ("g-mode", Scenario::GMode),
        ("stuck", Scenario::Stuck),
        ("stopped", Scenario::Stopped),
        ("gpu-stopped", Scenario::GpuFanStopped),
        ("emergency", Scenario::Emergency),
        ("cool", Scenario::Cool),
        ("hot", Scenario::Hot),
        ("silent", Scenario::Silent),
        ("faulty", Scenario::Faulty),
        ("other-model", Scenario::OtherModel),
        ("mode-fails", Scenario::ModeFails),
    ];

    pub fn by_name(name: &str) -> Option<Scenario> {
        Scenario::ALL
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, c)| *c)
    }
}

/// What goes wrong when the mode is changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Commands get the firmware's error number.
    Refuses,
    /// The profile command is accepted and changes nothing.
    IgnoresProfile,
    /// Same, for the Game Shift toggle.
    IgnoresToggle,
    /// The interface stops replying at the first command.
    GoesSilent,
    /// The mode changes, but the fans stay at the same speed.
    FansStay,
    /// Stopped fans stay stopped in Balanced, and only G-Mode gets them going.
    OnlyGModeTurns,
    /// The boost command is accepted and changes nothing.
    IgnoresBoost,
    /// The CPU is at this temperature outside G-Mode.
    Heats(u32),
    /// The mode changes and the fans really stop.
    FansStop,
}

#[derive(Debug)]
pub struct Simulator {
    pub scenario: Scenario,
    /// Everything that was requested, for the tests to check.
    pub requests: Vec<(Query, u8)>,
    /// Every command received.
    pub commands: Vec<Command>,
    pub fault: Option<Fault>,
    /// Speed readings that still come as zero: the real firmware does this after a change of mode.
    pub zeros: u32,
    /// Readings that still fail with a passing Windows error.
    pub failing_reads: u32,
    /// Current profile and Game Shift, once a command changed them.
    changed: Option<(u32, u32)>,
    /// Boost of the CPU fan and of the graphics card fan.
    pub boost: [u32; 2],
}

impl Simulator {
    /// Someone pressed the G key: Game Shift changes behind the program's back.
    pub fn press_g_key(&mut self) {
        let (profile, shift) = self.mode();
        self.changed = Some((profile, 1 - shift));
    }

    /// Alienware Command Center left the laptop in this profile.
    pub fn set_profile(&mut self, code: u8) {
        self.changed = Some((code.into(), self.mode().1));
    }

    fn mode(&self) -> (u32, u32) {
        self.changed.unwrap_or(match self.scenario {
            Scenario::GMode | Scenario::Cool => (0xAB, 1),
            _ => (0x97, 0),
        })
    }

    pub fn new(scenario: Scenario) -> Simulator {
        Simulator {
            scenario,
            requests: Vec::new(),
            commands: Vec::new(),
            fault: (scenario == Scenario::ModeFails).then_some(Fault::IgnoresToggle),
            zeros: 0,
            failing_reads: 0,
            changed: None,
            boost: [0; 2],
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

    fn command(&mut self, command: Command) -> Result<u32, ReadError> {
        self.commands.push(command);
        let (profile, shift) = self.mode();
        match (self.scenario, self.fault) {
            (Scenario::Silent, _) => return Err(ReadError::NoReply),
            (_, Some(Fault::GoesSilent)) => {
                self.scenario = Scenario::Silent;
                return Err(ReadError::NoReply);
            }
            (_, Some(Fault::Refuses)) => return Ok(u32::MAX),
            _ => {}
        }
        match command.call() {
            ("Thermal_Control", number) if number & 0xFF == 1 => {
                if self.fault != Some(Fault::IgnoresProfile) {
                    self.changed = Some((number >> 8, shift));
                    self.zeros = match self.fault {
                        Some(Fault::FansStop) => u32::MAX,
                        _ => 6,
                    };
                }
            }
            ("Thermal_Control", number) if number & 0xFF == 2 => {
                let fan = match number >> 8 & 0xFF {
                    0x32 => 0,
                    0x33 => 1,
                    _ => return Ok(u32::MAX),
                };
                if self.fault != Some(Fault::IgnoresBoost) {
                    self.boost[fan] = number >> 16;
                }
            }
            ("GameShiftStatus", 1) => {
                if self.fault != Some(Fault::IgnoresToggle) {
                    self.changed = Some((profile, 1 - shift));
                }
            }
            _ => return Ok(u32::MAX),
        }
        Ok(0)
    }

    fn query(&mut self, query: Query, argument: u8) -> Result<u32, ReadError> {
        self.requests.push((query, argument));
        if self.failing_reads > 0 {
            self.failing_reads -= 1;
            return Err(ReadError::System("busy".into()));
        }
        // CPU °C, GPU °C, CPU RPM, GPU RPM, profile, G-Mode
        let (mut cpu, gpu, mut cpu_speed, mut gpu_speed, mut profile, mut g) = match self.scenario {
            Scenario::Idle => (48, 44, 0, 0, 0x97, 0),
            Scenario::Load | Scenario::ModeFails => (90, 74, 3_400, 3_100, 0x97, 0),
            Scenario::GMode => (82, 68, 5_000, 4_700, 0xAB, 1),
            Scenario::Stuck => (91, 78, 2_800, 2_500, 0x97, 0),
            Scenario::Stopped => (80, 60, 0, 0, 0x97, 0),
            Scenario::GpuFanStopped => (78, 72, 2_900, 0, 0x97, 0),
            Scenario::Emergency => (96, 80, 0, 0, 0x97, 0),
            Scenario::Cool => (60, 42, 5_000, 4_700, 0xAB, 1),
            Scenario::Hot => (94, 78, 3_600, 3_300, 0x97, 0),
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
        if let Some(mode) = self.changed.filter(|_| self.scenario != Scenario::Faulty) {
            (profile, g) = mode;
            if self.fault != Some(Fault::FansStay) {
                (cpu, cpu_speed, gpu_speed) = match (profile, self.scenario) {
                    (_, Scenario::Emergency) => (cpu, cpu_speed, gpu_speed),
                    (0xAB, Scenario::Hot) => (68, 5_000, 4_700),
                    (0xAB, _) => (cpu.min(82), 5_000, 4_700),
                    (_, Scenario::Cool) => (60, 0, 0),
                    (_, Scenario::GMode) => (88, 3_400, 3_100),
                    _ => (cpu, cpu_speed, gpu_speed),
                };
            }
        }
        let deaf = matches!(
            self.fault,
            Some(Fault::FansStay | Fault::OnlyGModeTurns | Fault::FansStop)
        );
        if profile != 0xAB && !deaf && self.scenario != Scenario::Emergency {
            // Measured: 41 and 38 RPM for each point. Whether it adds to the speed of a warm laptop is
            // not known, so here it does not.
            cpu_speed = cpu_speed.max(self.boost[0] * 41);
            gpu_speed = gpu_speed.max(self.boost[1] * 38);
        }
        if let (Some(Fault::Heats(c)), false) = (self.fault, profile == 0xAB) {
            cpu = c;
        }
        if query == Query::Speed && self.zeros > 0 {
            self.zeros -= 1;
            return Ok(0);
        }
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
            (Query::Boost, 0x32) => self.boost[0],
            (Query::Boost, 0x33) => self.boost[1],
            (Query::GMode, _) => g,
            _ => error,
        })
    }
}
