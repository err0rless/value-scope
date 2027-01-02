//! The file with the texts, as it was when this crate was built. Cargo builds it again when the
//! file changes, and then everything that uses it.

use std::collections::BTreeMap;
use std::sync::OnceLock;

const FILE: &str = include_str!("../../../lang/en.toml");

type Table = BTreeMap<String, String>;

struct Texts {
    plain: Table,
    tables: BTreeMap<String, Table>,
}

fn texts() -> Result<&'static Texts, String> {
    static TEXTS: OnceLock<Result<Texts, String>> = OnceLock::new();
    let texts = TEXTS.get_or_init(|| Texts::read(FILE));
    texts.as_ref().map_err(|why| format!("lang/en.toml: {why}"))
}

pub fn english(table: Option<&str>, korean: &str) -> Result<&'static str, String> {
    texts()?.get(table, korean)
}

/// A whole one, in the order of its keys.
pub fn table(name: &str) -> Result<&'static BTreeMap<String, String>, String> {
    texts()?.table(name)
}

impl Texts {
    fn read(file: &str) -> Result<Self, String> {
        let file: toml::Table = file
            .parse()
            .map_err(|why: toml::de::Error| why.to_string())?;
        let (mut plain, mut tables) = (Table::new(), BTreeMap::new());
        for (key, value) in file {
            match value {
                toml::Value::String(text) => {
                    plain.insert(key, text);
                }
                other => {
                    let table = other.try_into().map_err(|why| format!("{key}: {why}"))?;
                    tables.insert(key, table);
                }
            }
        }
        Ok(Self { plain, tables })
    }

    fn get(&self, table: Option<&str>, korean: &str) -> Result<&str, String> {
        let (texts, place) = match table {
            Some(name) => (self.table(name)?, format!(" in [{name}]")),
            None => (&self.plain, String::new()),
        };
        let found = texts.get(korean).map(String::as_str);
        found.ok_or_else(|| format!("lang/en.toml has no {korean:?}{place}"))
    }

    fn table(&self, name: &str) -> Result<&Table, String> {
        let found = self.tables.get(name);
        found.ok_or_else(|| format!("lang/en.toml has no table [{name}]"))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    use proc_macro2::{Delimiter, TokenStream, TokenTree};

    use super::*;
    use crate::{Filled, Plain};

    /// A key with its table. A whole table has no key.
    type Used = BTreeSet<(Option<String>, Option<String>)>;

    fn look(code: TokenStream, used: &mut Used) {
        let code: Vec<TokenTree> = code.into_iter().collect();
        for (i, token) in code.iter().enumerate() {
            let TokenTree::Group(group) = token else {
                continue;
            };
            let name = match &code[..i] {
                [.., TokenTree::Ident(name), TokenTree::Punct(mark)] if mark.as_char() == '!' => {
                    name.to_string()
                }
                _ => String::new(),
            };
            let inner = group.stream();
            let text = match name.as_str() {
                _ if group.delimiter() != Delimiter::Parenthesis => None,
                "tr" | "phrase" => syn::parse2::<Plain>(inner.clone()).ok().map(|p| p.0),
                "trf" => syn::parse2::<Filled>(inner.clone()).ok().map(|f| f.text),
                "names" => {
                    used.insert((Some(inner.to_string()), None));
                    None
                }
                _ => None,
            };
            if let Some(text) = text {
                let table = text.table.map(|t| t.to_string());
                used.insert((table, Some(text.korean.value())));
            }
            look(inner, used);
        }
    }

    fn look_in(folder: &Path, used: &mut Used) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                look_in(&path, used);
            } else if path.extension().is_some_and(|e| e == "rs") {
                look(fs::read_to_string(&path).unwrap().parse().unwrap(), used);
            }
        }
    }

    #[test]
    fn every_text_is_used() {
        let mut used = Used::new();
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        look_in(crates, &mut used);
        let texts = Texts::read(FILE).unwrap();
        let plain = texts.plain.keys().map(|key| (None, Some(key.clone())));
        let others = texts.tables.iter().flat_map(|(name, table)| {
            table
                .keys()
                .map(move |key| (Some(name.clone()), Some(key.clone())))
        });
        let is_used = |(table, key): &(Option<String>, Option<String>)| {
            used.contains(&(table.clone(), key.clone())) || used.contains(&(table.clone(), None))
        };
        let left: Vec<_> = plain.chain(others).filter(|text| !is_used(text)).collect();
        assert!(left.is_empty(), "nothing uses {left:#?}");
    }

    #[test]
    fn everything_is_in_order() {
        let keys = FILE.lines().filter(|line| line.starts_with('"'));
        let parts = FILE.split("\n[");
        assert!(keys.count() > 2000);
        for part in parts {
            let lines = part.lines().filter(|line| line.starts_with('"'));
            let keys = lines.map(|line| line.split("\" = ").next().unwrap());
            let keys: Vec<&str> = keys.map(|key| &key[1..]).collect();
            let wrong = keys.windows(2).find(|pair| pair[0] >= pair[1]);
            assert_eq!(wrong, None);
        }
    }

    #[test]
    fn what_is_missing_is_named() {
        let texts = Texts::read("\"매수\" = \"Buy\"\n[inline]\n\"매수\" = \"buy\"").unwrap();
        assert_eq!(texts.get(None, "매수"), Ok("Buy"));
        assert_eq!(texts.get(Some("inline"), "매수"), Ok("buy"));
        assert!(texts.get(None, "매도").unwrap_err().contains("매도"));
        assert!(
            texts
                .get(Some("inline"), "매도")
                .unwrap_err()
                .contains("[inline]")
        );
        assert!(
            texts
                .get(Some("short"), "매수")
                .unwrap_err()
                .contains("[short]")
        );
        assert!(Texts::read("\"매수\" = \"Buy\"\n\"매수\" = \"Buy\"").is_err());
    }
}
