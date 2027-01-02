//! How what somebody types is compared with the names of things. Only letters and digits count,
//! in either case. Hangul goes by the keys that write it, so a syllable that is only half there
//! fits already, as do the first consonants alone.

/// The parts of a syllable in the order of Unicode. Shift makes no other key of one.
const FIRSTS: [char; 19] = [
    'ㄱ', 'ㄱ', 'ㄴ', 'ㄷ', 'ㄷ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅂ', 'ㅅ', 'ㅅ', 'ㅇ', 'ㅈ', 'ㅈ', 'ㅊ', 'ㅋ',
    'ㅌ', 'ㅍ', 'ㅎ',
];
const VOWELS: [&str; 21] = [
    "ㅏ", "ㅐ", "ㅑ", "ㅐ", "ㅓ", "ㅔ", "ㅕ", "ㅔ", "ㅗ", "ㅗㅏ", "ㅗㅐ", "ㅗㅣ", "ㅛ", "ㅜ",
    "ㅜㅓ", "ㅜㅔ", "ㅜㅣ", "ㅠ", "ㅡ", "ㅡㅣ", "ㅣ",
];
const LASTS: [&str; 28] = [
    "", "ㄱ", "ㄱ", "ㄱㅅ", "ㄴ", "ㄴㅈ", "ㄴㅎ", "ㄷ", "ㄹ", "ㄹㄱ", "ㄹㅁ", "ㄹㅂ", "ㄹㅅ",
    "ㄹㅌ", "ㄹㅍ", "ㄹㅎ", "ㅁ", "ㅂ", "ㅂㅅ", "ㅅ", "ㅅ", "ㅇ", "ㅈ", "ㅊ", "ㅋ", "ㅌ", "ㅍ",
    "ㅎ",
];
/// The same letters alone, as they are while nothing follows them, from U+3131 on.
const ALONE: [&str; 51] = [
    "ㄱ", "ㄱ", "ㄱㅅ", "ㄴ", "ㄴㅈ", "ㄴㅎ", "ㄷ", "ㄷ", "ㄹ", "ㄹㄱ", "ㄹㅁ", "ㄹㅂ", "ㄹㅅ",
    "ㄹㅌ", "ㄹㅍ", "ㄹㅎ", "ㅁ", "ㅂ", "ㅂ", "ㅂㅅ", "ㅅ", "ㅅ", "ㅇ", "ㅈ", "ㅈ", "ㅊ", "ㅋ",
    "ㅌ", "ㅍ", "ㅎ", "ㅏ", "ㅐ", "ㅑ", "ㅐ", "ㅓ", "ㅔ", "ㅕ", "ㅔ", "ㅗ", "ㅗㅏ", "ㅗㅐ", "ㅗㅣ",
    "ㅛ", "ㅜ", "ㅜㅓ", "ㅜㅔ", "ㅜㅣ", "ㅠ", "ㅡ", "ㅡㅣ", "ㅣ",
];
/// What the same key gives in either language.
const KEYS: [(char, char); 26] = [
    ('q', 'ㅂ'),
    ('w', 'ㅈ'),
    ('e', 'ㄷ'),
    ('r', 'ㄱ'),
    ('t', 'ㅅ'),
    ('y', 'ㅛ'),
    ('u', 'ㅕ'),
    ('i', 'ㅑ'),
    ('o', 'ㅐ'),
    ('p', 'ㅔ'),
    ('a', 'ㅁ'),
    ('s', 'ㄴ'),
    ('d', 'ㅇ'),
    ('f', 'ㄹ'),
    ('g', 'ㅎ'),
    ('h', 'ㅗ'),
    ('j', 'ㅓ'),
    ('k', 'ㅏ'),
    ('l', 'ㅣ'),
    ('z', 'ㅋ'),
    ('x', 'ㅌ'),
    ('c', 'ㅊ'),
    ('v', 'ㅍ'),
    ('b', 'ㅠ'),
    ('n', 'ㅜ'),
    ('m', 'ㅡ'),
];

/// A text as it is compared.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Letters {
    all: Vec<char>,
    /// Where each syllable and each word begins among them. Nobody looks for what is inside.
    starts: Vec<usize>,
}

impl Letters {
    pub fn of(text: &str) -> Self {
        let mut letters = Self::default();
        let mut last = ' ';
        for c in text.chars() {
            letters.add(c, last);
            last = c;
        }
        letters
    }

    fn add(&mut self, c: char, last: char) {
        let start = self.all.len();
        let is_start = match c {
            '가'..='힣' => {
                let i = c as usize - '가' as usize;
                self.all.push(FIRSTS[i / 588]);
                self.all.extend(VOWELS[i % 588 / 28].chars());
                self.all.extend(LASTS[i % 28].chars());
                true
            }
            'ㄱ'..='ㅣ' => {
                self.all.extend(ALONE[c as usize - 'ㄱ' as usize].chars());
                true
            }
            c if c.is_alphanumeric() => {
                self.all.extend(c.to_lowercase());
                // `EV/EBITDA` has two words, and `52주` begins with a number.
                let is_same = |is_it: fn(char) -> bool| is_it(c) && is_it(last);
                let is_digit = |c: char| c.is_ascii_digit();
                !(is_same(|c| c.is_ascii_alphabetic()) || is_same(is_digit))
            }
            _ => return,
        };
        if is_start {
            self.starts.push(start);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    /// The same keys while the keyboard was set to the other language.
    pub fn otherwise(&self) -> Self {
        let other = |c: &char| {
            let keys = KEYS.iter();
            let mut same = keys.filter_map(|(latin, hangul)| match c {
                c if c == latin => Some(*hangul),
                c if c == hangul => Some(*latin),
                _ => None,
            });
            same.next().unwrap_or(*c)
        };
        Self {
            all: self.all.iter().map(other).collect(),
            starts: self.starts.clone(),
        }
    }

    /// Whether it begins with that, or some part of it does.
    pub fn begins(&self, with: &Self) -> bool {
        self.all.starts_with(&with.all)
    }

    pub fn has(&self, part: &Self) -> bool {
        let mut starts = self.starts.iter();
        starts.any(|at| self.all[*at..].starts_with(&part.all))
    }

    /// Whether its syllables begin with these consonants, from the first one on or from any.
    pub fn has_firsts(&self, of: &Self, from_any: bool) -> bool {
        let is_consonant = |c: &char| ('ㄱ'..='ㅎ').contains(c);
        if of.is_empty() || !of.all.iter().all(is_consonant) {
            return false;
        }
        let firsts: Vec<char> = self.starts.iter().map(|at| self.all[*at]).collect();
        let count = of.len();
        match from_any {
            true => firsts.windows(count).any(|part| part == of.all),
            false => firsts.starts_with(&of.all),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> String {
        Letters::of(text).all.into_iter().collect()
    }

    #[test]
    fn only_letters_and_digits_count() {
        assert_eq!(all("P/E"), "pe");
        assert_eq!(all("EV / EBITDA"), "evebitda");
        assert_eq!(all("52주 최고가"), "52ㅈㅜㅊㅗㅣㄱㅗㄱㅏ");
        assert_eq!(all("기업가치(EV)"), all("기업 가치 ev"));
        assert!(Letters::of(" ()/…% ").is_empty());
    }

    /// The input method shows `ㅂ`, `배`, `밷`, `배다` and `배당` while somebody types that.
    #[test]
    fn a_syllable_that_is_half_there_fits() {
        let name = Letters::of("배당수익률");
        for typed in [
            "ㅂ",
            "배",
            "밷",
            "배다",
            "배당",
            "배당ㅅ",
            "배당수이",
            "배당수익률",
        ] {
            assert!(name.begins(&Letters::of(typed)), "{typed}");
        }
        for typed in ["바", "배담", "배당률"] {
            assert!(!name.begins(&Letters::of(typed)), "{typed}");
        }
        // With a letter that goes over to the next syllable, and one that is made from two.
        let name = Letters::of("갑시 과한");
        for typed in ["갑", "값", "갑시", "갑시 고", "갑시 과"] {
            assert!(name.begins(&Letters::of(typed)), "{typed}");
        }
    }

    #[test]
    fn a_part_begins_where_a_syllable_or_a_word_does() {
        let name = Letters::of("순차입금/EBITDA");
        for part in ["차입", "입금", "ebit", "EBITDA"] {
            assert!(name.has(&Letters::of(part)), "{part}");
        }
        for part in ["bitda", "ㅏ", "ㅣㅂㄱ"] {
            assert!(!name.has(&Letters::of(part)), "{part}");
        }
        let name = Letters::of("잉여현금흐름(FCF)");
        assert!(name.has(&Letters::of("fcf")));
        assert!(Letters::of("최근 200일").has(&Letters::of("200")));
        assert!(!Letters::of("최근 200일").has(&Letters::of("00")));
    }

    #[test]
    fn the_first_consonants_are_enough() {
        let name = Letters::of("영업이익률");
        for typed in ["ㅇ", "ㅇㅇ", "ㅇㅇㅇㅇㄹ"] {
            assert!(name.has_firsts(&Letters::of(typed), false), "{typed}");
        }
        assert!(!name.has_firsts(&Letters::of("ㅇㄹ"), false));
        assert!(name.has_firsts(&Letters::of("ㅇㄹ"), true));
        // A word is no list of consonants.
        assert!(!name.has_firsts(&Letters::of("영"), false));
        // Some come together in one letter.
        let name = Letters::of("감가상각비");
        assert!(name.has_firsts(&Letters::of("ㄱㄳㄱㅂ"), false));
    }

    #[test]
    fn the_wrong_language_can_be_read_as_well() {
        for (typed, meant) in [
            ("ㅔㄷㄱ", "per"),
            ("ㅔㅠㄱ", "pbr"),
            ("갣", "roe"),
            ("덴", "eps"),
            ("ㄹㅊㄹ", "fcf"),
            ("qoekd", "배당"),
            ("tlchd", "시총"),
            ("rhdaoeh", "공매도"),
        ] {
            let typed = Letters::of(typed).otherwise();
            assert_eq!(typed.all, Letters::of(meant).all, "{meant}");
        }
        assert_eq!(Letters::of("52").otherwise().all, ['5', '2']);
    }
}
