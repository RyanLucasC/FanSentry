use crate::{registry, PowerMode};
use fansentry_core::mode::Mode;
use windows::core::{w, PCWSTR};

pub const MAX_RULES: usize = 50;
/// Longest scene text. Like the other limits, in UTF-16 units, which is how Windows counts.
pub const MAX_SCENE: usize = 200;
const MAX_NAME: usize = 80;
const MAX_PROGRAM: usize = 512;
/// Room for every rule at its longest, with the separators.
const MAX_TEXT: usize = MAX_RULES * (MAX_NAME + MAX_PROGRAM + MAX_SCENE + 48) + 16;
const VERSION: &str = "1";
const GAMES: PCWSTR = w!("Games");

/// What changes while one game is in front.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameRule {
    pub name: String,
    /// Full path of the .exe. Only ever compared: never opened nor executed.
    pub program: String,
    pub compact: bool,
    /// `None` leaves the Windows power mode alone.
    pub power: Option<PowerMode>,
    /// Light scene, in the format of whoever applies it. One line, at most [`MAX_SCENE`].
    /// This crate does not interpret it: parse it as untrusted text.
    pub scene: Option<String>,
    /// `None` leaves the fans alone.
    pub fans: Option<Mode>,
}

impl GameRule {
    /// The rule in the form it is saved, or `None` if a part of it is not acceptable.
    fn checked(&self) -> Option<GameRule> {
        let name = self.name.trim();
        let ok = !name.is_empty()
            && fits(name, MAX_NAME)
            && self
                .scene
                .as_ref()
                .is_none_or(|s| !s.is_empty() && fits(s, MAX_SCENE));
        ok.then_some(GameRule {
            name: name.into(),
            program: normalize(&self.program)?,
            ..self.clone()
        })
    }

    fn to_line(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}{}",
            self.name,
            self.program,
            if self.compact { "compact" } else { "full" },
            self.power.map_or("keep", PowerMode::name),
            // The sign tells "no scene" from a scene whose text is anything at all.
            self.scene
                .as_ref()
                .map_or(String::new(), |s| format!("={s}")),
            // Only when chosen: versions before 0.8.0 drop a rule with one more part.
            self.fans.map_or(String::new(), |m| format!("\t{}", m.id())),
        )
    }

    fn from_line(line: &str) -> Option<GameRule> {
        let parts: Vec<&str> = line.split('\t').collect();
        let (parts, fans) = match parts[..] {
            [ref parts @ .., fans] if parts.len() == 5 => (parts, Some(Mode::from_id(fans)?)),
            ref parts => (parts, None),
        };
        let [name, program, compact, power, scene] = *parts else {
            return None;
        };
        GameRule {
            name: name.into(),
            program: program.into(),
            compact: match compact {
                "compact" => true,
                "full" => false,
                _ => return None,
            },
            power: match power {
                "keep" => None,
                name => Some(PowerMode::from_name(name)?),
            },
            scene: match scene {
                "" => None,
                text => Some(text.strip_prefix('=')?.into()),
            },
            fans,
        }
        .checked()
    }
}

/// The games the person chose, in the order they were added.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules(pub Vec<GameRule>);

impl Rules {
    /// Adds the rule, or replaces the one of the same program. Returns `false`, changing nothing,
    /// if the list is full or the rule is not valid. A name that is too long is shortened.
    pub fn add(&mut self, mut rule: GameRule) -> bool {
        rule.name = clean_name(&rule.name);
        let Some(rule) = rule.checked() else {
            return false;
        };
        match self.position(&rule.program) {
            Some(i) => self.0[i] = rule,
            None if self.0.len() < MAX_RULES => self.0.push(rule),
            None => return false,
        }
        true
    }

    /// Returns whether there was a rule for this program.
    pub fn remove(&mut self, program: &str) -> bool {
        let found = self.position(program);
        if let Some(i) = found {
            self.0.remove(i);
        }
        found.is_some()
    }

    pub fn find(&self, program: &str) -> Option<&GameRule> {
        self.position(program).map(|i| &self.0[i])
    }

    fn position(&self, program: &str) -> Option<usize> {
        let program = key(program)?;
        self.0
            .iter()
            .position(|r| key(&r.program).as_ref() == Some(&program))
    }

    /// Invalid rules, repeated ones and those over the limit are left out.
    pub fn to_text(&self) -> String {
        let mut text = String::from(VERSION);
        for rule in Rules::accepted(self.0.iter().filter_map(GameRule::checked)).0 {
            text.push('\n');
            text += &rule.to_line();
        }
        text
    }

    /// Any user program can write to the registry: each damaged rule is dropped, and a text of
    /// another version, or longer than FanSentry would write, counts as no rules.
    pub fn from_text(text: &str) -> Rules {
        let mut lines = text.split('\n');
        if text.len() > MAX_TEXT * 3 || lines.next() != Some(VERSION) {
            return Rules::default();
        }
        // The text has a limited size, so going through every line is cheap.
        Rules::accepted(lines.filter_map(GameRule::from_line))
    }

    fn accepted(checked: impl Iterator<Item = GameRule>) -> Rules {
        let mut rules = Rules::default();
        for rule in checked {
            if rules.0.len() == MAX_RULES {
                break;
            }
            if rules.find(&rule.program).is_none() {
                rules.0.push(rule);
            }
        }
        rules
    }
}

pub fn load_rules() -> Rules {
    registry::read(registry::SETTINGS, GAMES, MAX_TEXT)
        .map(|text| Rules::from_text(&text))
        .unwrap_or_default()
}

/// Returns whether Windows saved it.
pub fn save_rules(rules: &Rules) -> bool {
    registry::write(registry::SETTINGS, GAMES, &rules.to_text())
}

/// Characters that break the format or disguise a text on screen.
fn is_strange(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

fn fits(text: &str, limit: usize) -> bool {
    text.encode_utf16().count() <= limit && !text.contains(is_strange)
}

/// A name that is always accepted, unless nothing is left of it.
pub fn clean_name(name: &str) -> String {
    let mut units = 0;
    let name: String = name.chars().filter(|c| !is_strange(*c)).collect();
    let short: String = name
        .trim()
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= MAX_NAME
        })
        .collect();
    short.trim_end().into()
}

/// The path written in a single way, or `None` if it is not the full path of an .exe on a drive.
/// Network paths and those with `..` are refused.
pub fn normalize(program: &str) -> Option<String> {
    let path = program.replace('/', "\\");
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    let (drive, rest) = path.split_once(":\\")?;
    if drive.len() != 1 || !drive.as_bytes()[0].is_ascii_alphabetic() || !fits(path, MAX_PROGRAM) {
        return None;
    }
    let parts: Vec<&str> = rest.split('\\').filter(|p| !p.is_empty()).collect();
    // Windows does not create names ending in a dot or a space, and this also covers `..`.
    let bad = |p: &&str| p.ends_with(['.', ' ']) || p.contains([':', '*', '?', '"', '<', '>', '|']);
    let file = parts.last()?.to_ascii_lowercase();
    let ok = !parts.iter().any(bad) && file.len() > 4 && file.ends_with(".exe");
    ok.then(|| format!("{}:\\{}", drive.to_ascii_uppercase(), parts.join("\\")))
}

/// What identifies a program: Windows does not tell upper from lower case in paths.
pub fn key(program: &str) -> Option<String> {
    normalize(program).map(|p| p.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(name: &str, program: &str) -> GameRule {
        GameRule {
            name: name.into(),
            program: program.into(),
            compact: true,
            power: Some(PowerMode::Performance),
            scene: Some("=wave 1".into()),
            fans: Some(Mode::GMode),
        }
    }

    #[test]
    fn survives_saving() {
        let mut rules = Rules::default();
        assert!(rules.add(rule("Pokémon 游戏", r"D:\Jogos\Ação\a.exe")));
        assert!(rules.add(GameRule {
            compact: false,
            power: None,
            scene: None,
            fans: None,
            ..rule("B", r"C:\b.exe")
        }));
        assert_eq!(Rules::from_text(&rules.to_text()), rules);
        assert_eq!(Rules::from_text(&Rules::default().to_text()).0, []);
    }

    #[test]
    fn finds_the_same_path_written_in_other_ways() {
        let mut rules = Rules::default();
        assert!(rules.add(rule("A", r"c:/Games//A.exe")));
        assert_eq!(rules.0[0].program, r"C:\Games\A.exe");
        assert!(rules.find(r"\\?\C:\GAMES\a.EXE").is_some());
        assert!(rules.find(r"C:\Games\B.exe").is_none());
        assert!(rules.add(rule("New name", r"C:\games\a.exe")));
        assert_eq!(rules.0.len(), 1);
        assert_eq!(rules.0[0].name, "New name");
        assert!(rules.remove(r"C:\GAMES\A.EXE"));
        assert!(!rules.remove(r"C:\GAMES\A.EXE"));
        assert_eq!(rules, Rules::default());
    }

    #[test]
    fn refuses_paths_that_are_not_a_local_program() {
        for bad in [
            "",
            "a.exe",
            r"\\server\share\a.exe",
            r"\\?\UNC\server\a.exe",
            r"\\.\C:\a.exe",
            r"C:a.exe",
            r"C:\",
            r"C:\.exe",
            r"C:\a.dll",
            r"C:\x\..\a.exe",
            r"C:\x\.\a.exe",
            r"C:\a.exe:b.exe",
            "C:\\a\n.exe",
            r"C:\a?.exe",
            r"1:\a.exe",
            r"é:\a.exe",
            &format!(r"C:\{}.exe", "a".repeat(MAX_PROGRAM)),
        ] {
            assert_eq!(normalize(bad), None, "{bad}");
        }
    }

    #[test]
    fn drops_only_the_damaged_rules() {
        let good = "Good\tC:\\good.exe\tfull\tkeep\t";
        let long = "x".repeat(MAX_SCENE + 1);
        let text = [
            "1",
            "",
            "Few\tC:\\a.exe\tfull",
            "Many\tC:\\a.exe\tfull\tkeep\t\t",
            "\tC:\\a.exe\tfull\tkeep\t",
            "Net\t\\\\host\\a.exe\tfull\tkeep\t",
            "Compact\tC:\\a.exe\tyes\tkeep\t",
            "Power\tC:\\a.exe\tfull\tTurbo\t",
            "Scene\tC:\\a.exe\tfull\tkeep\twave",
            "Empty\tC:\\a.exe\tfull\tkeep\t=",
            &format!("Long\tC:\\a.exe\tfull\tkeep\t={long}"),
            "Fans\tC:\\a.exe\tfull\tkeep\t\tTurbo",
            "Disguise\u{202E}\tC:\\a.exe\tfull\tkeep\t",
            "Return\tC:\\a.exe\tfull\tkeep\t\r",
            good,
            "Repeated\tc:\\GOOD.exe\tcompact\tkeep\t",
        ]
        .join("\n");
        let rules = Rules::from_text(&text);
        assert_eq!(rules.0.len(), 1);
        assert_eq!(rules.0[0].name, "Good");
        for other in [
            format!("2\n{good}"),
            format!("1\r\n{good}"),
            good.into(),
            String::new(),
        ] {
            assert_eq!(Rules::from_text(&other), Rules::default());
        }
    }

    #[test]
    fn limits_count_and_size() {
        let mut rules = Rules::default();
        // Emoji take two units each: the worst case in bytes and in units must fit.
        for i in 0..MAX_RULES {
            let folder = "é".repeat(MAX_PROGRAM - 9);
            let mut r = rule(&"🎮".repeat(500), &format!(r"C:\{folder}{i:02}.exe"));
            r.scene = Some("🎮".repeat(MAX_SCENE / 2));
            assert!(rules.add(r));
        }
        assert!(!rules.add(rule("One more", r"C:\more.exe")));
        assert!(rules.add(rule("Replaces", &rules.0[3].program.clone())));
        let text = rules.to_text();
        assert!(text.encode_utf16().count() <= MAX_TEXT);
        assert_eq!(Rules::from_text(&text), rules);
        let extra = format!("{text}\nMore\tC:\\more.exe\tfull\tkeep\t");
        assert_eq!(Rules::from_text(&extra).0.len(), MAX_RULES);
        assert_eq!(
            Rules::from_text(&format!("1\n{}", "\n".repeat(MAX_TEXT * 3))),
            Rules::default()
        );
    }

    #[test]
    fn an_invalid_rule_made_in_memory_is_not_saved() {
        let mut bad = rule("Bad", r"C:\bad.exe");
        bad.scene = Some("a\nb".into());
        assert!(!Rules::default().add(bad.clone()));
        assert_eq!(Rules(vec![bad]).to_text(), "1");
    }
}
