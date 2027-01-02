//! What the user has chosen for the window itself. The engine knows nothing about it, so it has
//! a small file of its own next to those of the engine.

use std::path::Path;
use std::{fs, io};

use eframe::egui::Theme;
use serde::{Deserialize, Serialize};
use vs_core::{Language, Symbol};

const FILE: &str = "window.json";

/// Whether the screen is light or dark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    Light,
    Dark,
    /// Like the other apps of Windows, also when that changes.
    System,
}

impl Appearance {
    pub fn is_dark(self, system: Option<Theme>) -> bool {
        match self {
            Self::Light => false,
            Self::Dark => true,
            Self::System => system == Some(Theme::Dark),
        }
    }
}

/// What an older version didn't know yet is as at first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    pub appearance: Appearance,
    /// Spoken from the next start on.
    pub language: Language,
    /// Nobody can see how much the user has.
    pub hides_money: bool,
    /// What the user has, in the order that they have put it in. Without one it is sorted by its
    /// value. What was sold keeps its place, and so does what only another account has.
    pub holdings: Vec<Symbol>,
    /// There Korean stocks stand above the American ones.
    pub holds_korea_first: bool,
    /// The same for what is watched. The order of the stocks themselves belongs to the engine.
    pub watches_korea_first: bool,
}

impl Choices {
    /// Without a file, or with one that can't be read, everything is as at first.
    pub fn read(dir: &Path) -> Self {
        let text = fs::read(dir.join(FILE)).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }

    /// The old file stays whole until the new one is there.
    pub fn write(&self, dir: &Path) -> io::Result<()> {
        let (path, unfinished) = (dir.join(FILE), dir.join(format!("{FILE}.new")));
        fs::write(&unfinished, serde_json::to_vec(self)?)?;
        fs::rename(unfinished, path)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An empty folder that is gone afterwards.
    pub struct Folder(pub std::path::PathBuf);

    impl Folder {
        pub fn new(name: &str) -> Self {
            let id = std::process::id();
            let dir = std::env::temp_dir().join(format!("value-scope-{name}-{id}"));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn at_first_everything_is_light_and_can_be_seen() {
        let folder = Folder::new("first");
        assert_eq!(Choices::read(&folder.0), Choices::default());
        assert_eq!(Choices::default().appearance, Appearance::Light);
        assert!(!Choices::default().hides_money);
        // Nothing is written before the user has chosen something.
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 0);
        assert_eq!(Choices::read(&folder.0.join("missing")), Choices::default());
    }

    #[test]
    fn choices_outlive_the_app() {
        let folder = Folder::new("kept");
        for (appearance, hides_money) in [
            (Appearance::Dark, false),
            (Appearance::System, true),
            (Appearance::Light, true),
            (Appearance::Light, false),
        ] {
            let choices = Choices {
                appearance,
                hides_money,
                ..Choices::default()
            };
            choices.write(&folder.0).unwrap();
            assert_eq!(Choices::read(&folder.0), choices);
        }
        // Only its own file is there.
        let files = fs::read_dir(&folder.0).unwrap();
        let names: Vec<_> = files.map(|file| file.unwrap().file_name()).collect();
        assert_eq!(names, [FILE]);
    }

    #[test]
    fn the_order_of_stocks_outlives_the_app() {
        let folder = Folder::new("order");
        let choices = Choices {
            holdings: ["KO", "005930", "AAPL"].map(Symbol::new).into(),
            holds_korea_first: true,
            watches_korea_first: true,
            ..Choices::default()
        };
        choices.write(&folder.0).unwrap();
        assert_eq!(Choices::read(&folder.0), choices);
        // An older version didn't ask, and everything is where it was then.
        let text = r#"{"appearance":"dark","hides_money":true}"#;
        fs::write(folder.0.join(FILE), text).unwrap();
        let old = Choices::read(&folder.0);
        assert!(old.hides_money && old.appearance == Appearance::Dark);
        assert!(old.holdings.is_empty());
        assert!(!old.holds_korea_first && !old.watches_korea_first);
    }

    #[test]
    fn a_broken_file_changes_nothing() {
        let folder = Folder::new("broken");
        for text in [
            "",
            "{",
            "[]",
            "null",
            "\0\0\0\0",
            r#"{"appearance":"sepia"}"#,
            r#"{"appearance":7}"#,
            r#"{"hides_money":"yes"}"#,
            r#"{"holdings":"AAPL"}"#,
        ] {
            fs::write(folder.0.join(FILE), text).unwrap();
            assert_eq!(Choices::read(&folder.0), Choices::default(), "{text}");
        }
        // One of another version may know less or more.
        for (text, appearance, hides_money) in [
            ("{}", Appearance::Light, false),
            (r#"{"appearance":"dark"}"#, Appearance::Dark, false),
            (r#"{"hides_money":true}"#, Appearance::Light, true),
            (
                r#"{"appearance":"dark","hides_money":true,"other":[1]}"#,
                Appearance::Dark,
                true,
            ),
        ] {
            fs::write(folder.0.join(FILE), text).unwrap();
            let choices = Choices {
                appearance,
                hides_money,
                ..Choices::default()
            };
            assert_eq!(Choices::read(&folder.0), choices, "{text}");
        }
    }

    #[test]
    fn a_choice_that_cant_be_kept_says_so() {
        let folder = Folder::new("nowhere");
        let missing = folder.0.join("missing");
        assert!(Choices::default().write(&missing).is_err());
    }
}
