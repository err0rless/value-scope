//! The language that the app speaks. It is chosen before anything starts and stays the same
//! until the end, so a text that somebody has made and kept is never in another one.
//!
//! Both texts stand next to each other where they are used: [`tr!`](crate::tr) for a plain one,
//! [`trf!`](crate::trf) for one with values in it, and [`phrase`] for a constant.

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

pub const fn phrase(korean: &'static str, english: &'static str) -> Phrase {
    Phrase { korean, english }
}

impl Phrase {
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

/// Whether a text wants values, which [`tr!`](crate::tr) wouldn't put in.
#[doc(hidden)]
pub const fn has_values(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            return true;
        }
        i += 1;
    }
    false
}

/// `tr!("저장", "Save")` is the `&'static str` of the language that is spoken.
#[macro_export]
macro_rules! tr {
    ($korean:literal, $english:literal $(,)?) => {{
        const { assert!(!$crate::has_values($korean) && !$crate::has_values($english)) };
        $crate::phrase($korean, $english).get()
    }};
}

/// `trf!("{count}개", "{count} items")` is a `String`, written like `format!`. Arguments behind
/// the texts go to both of them.
#[macro_export]
macro_rules! trf {
    ($korean:literal, $english:literal $(, $($args:tt)*)?) => {
        match $crate::language() {
            $crate::Language::Korean => format!($korean $(, $($args)*)?),
            $crate::Language::English => format!($english $(, $($args)*)?),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_in_the_language_that_is_spoken() {
        const SAVE: Phrase = phrase("저장", "Save");
        let count = 3;
        let all = || {
            [
                tr!("취소", "Cancel").to_owned(),
                trf!("{count}개", "{count} items"),
                trf!("{}원 {:.1}", "₩{} {:.1}", 5, 0.25),
                SAVE.into(),
                format!("{SAVE:>6}"),
            ]
        };
        assert_eq!(all(), ["취소", "3개", "5원 0.2", "저장", "    저장"]);
        speak_here(Language::English);
        assert_eq!(all(), ["Cancel", "3 items", "₩5 0.2", "Save", "  Save"]);
        assert_eq!(SAVE.len(), 4);
    }
}
