//! Lights the person saved with a name.

use crate::Scene;

pub const MAX_THEMES: usize = 4;
const MAX_NAME: usize = 14;
const VERSION: &str = "1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightTheme {
    pub name: String,
    pub scene: Scene,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LightThemes(pub Vec<LightTheme>);

impl LightThemes {
    /// Saves with this name, over an older one if it exists. `false` if the name does not fit or
    /// there is no room.
    pub fn save(&mut self, name: &str, scene: &Scene) -> bool {
        let Some(name) = clean(name) else {
            return false;
        };
        let scene = scene.clone();
        if let Some(old) = self.0.iter_mut().find(|t| t.name == name) {
            old.scene = scene;
        } else if self.0.len() < MAX_THEMES {
            self.0.push(LightTheme { name, scene });
        } else {
            return false;
        }
        true
    }

    /// The version, then one line per theme: name, tab, scene.
    pub fn to_text(&self) -> String {
        let mut text = VERSION.to_string();
        for theme in &self.0 {
            text += &format!("\n{}\t{}", theme.name, theme.scene.to_text());
        }
        text
    }

    /// Lines that are not exactly as we write them are left out.
    pub fn from_text(text: &str) -> LightThemes {
        let mut themes = LightThemes::default();
        let mut lines = text.split('\n');
        if lines.next() != Some(VERSION) {
            return themes;
        }
        for (name, scene) in lines.filter_map(|line| line.split_once('\t')) {
            if let (Some(scene), true) = (
                Scene::from_text(scene),
                clean(name).as_deref() == Some(name),
            ) {
                themes.save(name, &scene);
            }
        }
        themes
    }
}

fn clean(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    let fits = (1..=MAX_NAME).contains(&name.chars().count());
    fits.then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_survive_being_saved() {
        let mut themes = LightThemes::default();
        let mut scene = Scene::default();
        assert!(themes.save("  Noite\tazul\n ", &scene));
        assert_eq!(themes.0[0].name, "Noiteazul");
        assert!(!themes.save(" \t", &scene));
        assert!(!themes.save("far too long to fit", &scene));
        scene.brightness = 20;
        assert!(themes.save("Noiteazul", &scene));
        assert_eq!((themes.0.len(), themes.0[0].scene.brightness), (1, 20));
        for i in 1..MAX_THEMES {
            assert!(themes.save(&format!("{i} çççççççççççç"), &scene));
        }
        assert!(!themes.save("one more", &scene));
        // What the registry reader accepts.
        assert!(themes.to_text().len() < 1_000);
        assert_eq!(LightThemes::from_text(&themes.to_text()), themes);
    }

    #[test]
    fn damaged_lines_are_left_out() {
        let good = Scene::default().to_text();
        let text = format!("1\nA\t{good}\nB\tv9\n\t{good}\nno tab\n C\t{good}\nD\t{good}");
        let names: Vec<String> = LightThemes::from_text(&text)
            .0
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(names, ["A", "D"]);
        assert_eq!(
            LightThemes::from_text(&format!("2\nA\t{good}")),
            LightThemes::default()
        );
    }
}
