//! The language that the app speaks. It is chosen before anything starts and stays the same
//! until the end, so a text that somebody has made and kept is never in another one.
//!
//! The code has the Korean text, and `lang/en.toml` what it is in English: [`tr!`](crate::tr) for a
//! plain one, [`trf!`](crate::trf) for one with values in it, and [`phrase!`](crate::phrase) for a
//! constant.

use std::cell::Cell;
use std::fmt;
use std::ops::Deref;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Korean,
    English,
}

static IS_ENGLISH: AtomicBool = AtomicBool::new(false);

thread_local! {
    static HERE: Cell<Option<Language>> = const { Cell::new(None) };
}

/// The one of the whole app. Only for its start.
pub fn speak(language: Language) {
    IS_ENGLISH.store(language == Language::English, Ordering::Relaxed);
}

/// Only what this thread says, for tests, as those run next to each other.
pub fn speak_here(language: Language) {
    HERE.set(Some(language));
}

pub fn language() -> Language {
    HERE.get()
        .unwrap_or_else(|| match IS_ENGLISH.load(Ordering::Relaxed) {
            true => Language::English,
            false => Language::Korean,
        })
}

pub fn is_english() -> bool {
    language() == Language::English
}

/// A text in both languages. It can be used like the one that is spoken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Phrase {
    pub korean: &'static str,
    pub english: &'static str,
}

impl Phrase {
    pub const fn of(korean: &'static str, english: &'static str) -> Self {
        Self { korean, english }
    }

    pub fn get(self) -> &'static str {
        match language() {
            Language::Korean => self.korean,
            Language::English => self.english,
        }
    }
}

impl Deref for Phrase {
    type Target = str;

    fn deref(&self) -> &str {
        self.get()
    }
}

impl fmt::Display for Phrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.get())
    }
}

impl From<Phrase> for String {
    fn from(phrase: Phrase) -> Self {
        phrase.get().into()
    }
}

impl From<Phrase> for &'static str {
    fn from(phrase: Phrase) -> Self {
        phrase.get()
    }
}

/// The English name of what comes from outside in Korean, in a table of [`names!`](crate::names).
pub fn find_name(names: &[(&str, &'static str)], korean: &str) -> Option<&'static str> {
    let found = names.binary_search_by_key(&korean, |(korean, _)| korean);
    found.ok().map(|i| names[i].1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{phrase, tr, trf};

    #[test]
    fn texts_are_in_the_language_that_is_spoken() {
        const SAVE: Phrase = phrase!("저장");
        let count = 3;
        let all = || {
            [
                tr!("취소").to_owned(),
                trf!("{count}개"),
                trf!("{} 추이, {}", 5, 3),
                SAVE.into(),
                format!("{SAVE:>6}"),
            ]
        };
        assert_eq!(all(), ["취소", "3개", "5 추이, 3", "저장", "    저장"]);
        speak_here(Language::English);
        assert_eq!(all(), ["Cancel", "3", "5 over time, 3", "Save", "  Save"]);
        assert_eq!(SAVE.len(), 4);
    }
}
