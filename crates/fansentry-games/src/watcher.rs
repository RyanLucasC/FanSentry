use crate::rules::key;
use crate::{GameRule, Rules};
use std::time::Duration;

/// Time in front before a game counts. A little under 2 s, so that whoever looks every 2 seconds
/// enters on the second look even if the timer runs early.
const SETTLE: Duration = Duration::from_millis(1500);
/// Time out of the front before leaving. An alt-tab to answer a message is shorter.
const AWAY: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Entered(GameRule),
    Left,
}

/// Decides when a game starts and ends.
///
/// `Entered` and `Left` always alternate. When both are due (another game, or a rule edited
/// during the game), `Left` comes first and the next call gives `Entered`, even with the same
/// `now`: call it until it returns `None`, so as not to wait for the next look.
#[derive(Debug, Default)]
pub struct Watcher {
    current: Option<GameRule>,
    /// Game in front, whether entered or not, and since when.
    front: Option<(String, Duration)>,
    away_since: Option<Duration>,
}

impl Watcher {
    /// The game that was entered: the one `still_running` refers to.
    pub fn current(&self) -> Option<&GameRule> {
        self.current.as_ref()
    }

    /// `now` is any clock that only moves forward. `still_running` only matters while
    /// [`current`](Self::current) is not the program in front.
    ///
    /// Leaves when the game closes, spends about 15 s out of the front, gives way to another
    /// game, or when its rule is deleted.
    pub fn observe(
        &mut self,
        now: Duration,
        foreground: Option<&str>,
        still_running: bool,
        rules: &Rules,
    ) -> Option<Change> {
        let rule = foreground.and_then(|program| rules.find(program));
        let front = rule.and_then(|r| key(&r.program));
        if self.front.as_ref().map(|(program, _)| program) != front.as_ref() {
            self.front = front.map(|program| (program, now));
        }
        let settled = self
            .front
            .as_ref()
            .is_some_and(|(_, since)| now.saturating_sub(*since) >= SETTLE);

        let Some(current) = &mut self.current else {
            let rule = rule.filter(|_| settled)?.clone();
            self.current = Some(rule.clone());
            return Some(Change::Entered(rule));
        };
        let saved = rules.find(&current.program);
        let in_front = rule.is_some() && rule == saved;
        if in_front {
            self.away_since = None;
        } else {
            self.away_since.get_or_insert(now);
        }
        let away = self
            .away_since
            .is_some_and(|since| now.saturating_sub(since) >= AWAY);
        let same = saved.is_some_and(|s| {
            (s.compact, s.power, s.fans, &s.scene)
                == (current.compact, current.power, current.fans, &current.scene)
        });
        if same && (in_front || (still_running && !away && !settled)) {
            // A new name changes nothing in the game.
            if let Some(saved) = saved.filter(|s| s.name != current.name) {
                current.name.clone_from(&saved.name);
            }
            return None;
        }
        self.current = None;
        self.away_since = None;
        Some(Change::Left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PowerMode;

    const A: Option<&str> = Some(r"C:\Games\a.exe");
    const B: Option<&str> = Some(r"C:\Games\b.exe");
    const OTHER: Option<&str> = Some(r"C:\Apps\chat.exe");

    fn rule(program: Option<&str>) -> GameRule {
        GameRule {
            name: "Game".into(),
            program: program.unwrap().into(),
            compact: true,
            power: None,
            scene: None,
            fans: None,
        }
    }

    fn rules() -> Rules {
        Rules(vec![rule(A), rule(B)])
    }

    /// Looks every 2 seconds, with everything still running, and returns what changed and when.
    fn play(watcher: &mut Watcher, start: u64, seen: &[Option<&str>]) -> Vec<(u64, Change)> {
        let mut changes = vec![];
        for (t, program) in (start..).step_by(2).zip(seen) {
            let now = Duration::from_secs(t);
            while let Some(c) = watcher.observe(now, *program, true, &rules()) {
                changes.push((t, c));
            }
        }
        changes
    }

    fn inside(program: Option<&str>) -> Watcher {
        let mut w = Watcher::default();
        let entered = Change::Entered(rule(program));
        assert_eq!(play(&mut w, 0, &[program; 2]), [(2, entered)]);
        w
    }

    #[test]
    fn enters_only_after_settling() {
        inside(A);
        let mut w = Watcher::default();
        assert_eq!(play(&mut w, 0, &[A, OTHER, A, None, A, B, A, B]), []);
        assert_eq!(play(&mut w, 100, &[OTHER; 60]), []);
        assert!(w.current().is_none());
    }

    #[test]
    fn a_short_alt_tab_does_not_leave() {
        let mut w = inside(A);
        let round = [[OTHER; 7], [None; 7]].map(|away| [away.as_slice(), &[A]].concat());
        assert_eq!(play(&mut w, 4, &round.concat().repeat(20)), []);
        // From second 1000 on, for good.
        assert_eq!(play(&mut w, 1000, &[OTHER; 30]), [(1016, Change::Left)]);
    }

    #[test]
    fn leaves_at_once_when_the_game_closes() {
        let mut w = inside(A);
        let t = Duration::from_secs(4);
        // In front it is obviously running, whatever the caller says.
        assert_eq!(w.observe(t, A, false, &rules()), None);
        assert_eq!(w.observe(t, OTHER, false, &rules()), Some(Change::Left));
        assert_eq!(w.observe(t, OTHER, false, &rules()), None);
    }

    #[test]
    fn from_one_game_to_another_leaves_first() {
        let mut w = inside(A);
        let expected = [(6, Change::Left), (6, Change::Entered(rule(B)))];
        assert_eq!(play(&mut w, 4, &[B; 30]), expected);
        // A glance at the other game is just an alt-tab.
        assert_eq!(play(&mut w, 100, &[A, B, A, B, B]), []);
    }

    #[test]
    fn deleting_the_rule_leaves() {
        let mut w = inside(A);
        let t = Duration::from_secs(4);
        let none = Rules::default();
        assert_eq!(w.observe(t, A, true, &none), Some(Change::Left));
        assert_eq!(w.observe(t, A, true, &none), None);
        assert_eq!(w.observe(t * 2, A, true, &none), None);
    }

    #[test]
    fn editing_the_rule_applies_it_again() {
        let mut w = inside(A);
        let t = Duration::from_secs(4);
        let mut edited = rules();
        edited.0[0].name = "Renamed".into();
        assert_eq!(w.observe(t, A, true, &edited), None);
        assert_eq!(w.current().unwrap().name, "Renamed");
        edited.0[0].power = Some(PowerMode::Performance);
        assert_eq!(w.observe(t, A, true, &edited), Some(Change::Left));
        let entered = Change::Entered(edited.0[0].clone());
        assert_eq!(w.observe(t, A, true, &edited), Some(entered));
        assert_eq!(w.observe(t, A, true, &edited), None);
        // Edited from the FanSentry window, with the game behind: waits for the way back.
        edited.0[0].compact = false;
        assert_eq!(w.observe(t, OTHER, true, &edited), Some(Change::Left));
        assert_eq!(w.observe(t, OTHER, true, &edited), None);
        assert_eq!(w.observe(t, A, true, &edited), None);
        let entered = Change::Entered(edited.0[0].clone());
        assert_eq!(w.observe(t * 2, A, true, &edited), Some(entered));
    }

    #[test]
    fn a_clock_that_goes_back_does_not_panic() {
        let mut w = inside(A);
        assert_eq!(w.observe(Duration::ZERO, OTHER, true, &rules()), None);
    }
}
