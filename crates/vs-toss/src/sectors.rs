//! The sectors of Toss in English, as its API only names them in Korean.

use vs_core::{find_name, is_english, names};

/// What a sector is called on screen. One that is new stays as Toss names it.
pub fn shown(name: &str) -> &str {
    let known = is_english().then(|| find_name(NAMES, name));
    known.flatten().unwrap_or(name)
}

const NAMES: &[(&str, &str)] = names!(sectors);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sector_is_found_and_new_ones_stay() {
        assert_eq!(shown("반도체"), "반도체");
        vs_core::speak_here(vs_core::Language::English);
        for (korean, english) in NAMES {
            assert_eq!(shown(korean), *english);
        }
        assert_eq!(shown("IT"), "IT");
        assert_eq!(shown("새 업종"), "새 업종");
    }
}
