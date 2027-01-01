//! Facts from the XBRL file of one report, be it from Korea or from America.

use std::collections::HashMap;

use chrono::NaiveDate;
use quick_xml::events::{BytesStart, Event};
use rust_decimal::Decimal;

/// What a fact is about.
#[derive(Clone, Default)]
pub struct Context {
    /// Nothing for what holds on a day, such as the cash at the end of a quarter.
    pub start: Option<NaiveDate>,
    pub end: Option<NaiveDate>,
    /// Parts of the company, if it isn't about all of it.
    pub members: Vec<String>,
}

pub struct Fact {
    /// With the short name of the collection it is from: `us-gaap:NetIncomeLoss`.
    pub name: String,
    /// `iso4217:USD`. Nothing for what is a share of something else, such as dollars per share.
    pub unit: Option<String>,
    pub context: Context,
    pub value: Decimal,
}

fn attribute(tag: &BytesStart, name: &[u8]) -> Option<String> {
    let mut all = tag.attributes().flatten();
    let found = all.find(|a| a.key.as_ref() == name)?;
    Some(String::from_utf8_lossy(&found.value).into_owned())
}

/// A fact as it stands in the file, where its context may come later.
struct Raw {
    name: String,
    context: String,
    unit: Option<String>,
    value: Decimal,
}

/// All facts with a name that is wanted, in the order of the file.
pub fn facts(text: &str, is_wanted: impl Fn(&str) -> bool) -> Vec<Fact> {
    let mut reader = quick_xml::Reader::from_str(text);
    let mut contexts: HashMap<String, Context> = HashMap::new();
    let mut units: HashMap<String, Vec<String>> = HashMap::new();
    let mut found: Vec<Raw> = Vec::new();
    let mut context: Option<(String, Context)> = None;
    let mut unit: Option<(String, Vec<String>)> = None;
    // The fact that is open, and the tag inside of a context or unit.
    let mut fact: Option<(String, String, Option<String>)> = None;
    let mut inner = Vec::new();
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(tag) => {
                let local = tag.local_name();
                if local.as_ref() == b"context" {
                    context = attribute(&tag, b"id").map(|id| (id, Context::default()));
                } else if local.as_ref() == b"unit" {
                    unit = attribute(&tag, b"id").map(|id| (id, Vec::new()));
                } else if context.is_some() || unit.is_some() {
                    inner = local.as_ref().to_vec();
                    // Its value is inside of a tag of the company's own.
                    if let (b"typedMember", Some((_, context))) = (local.as_ref(), &mut context) {
                        let part = attribute(&tag, b"dimension");
                        context.members.push(part.unwrap_or_default());
                    }
                } else {
                    let name = tag.name();
                    let name = std::str::from_utf8(name.as_ref()).ok();
                    fact = name.filter(|name| is_wanted(name)).and_then(|name| {
                        let context = attribute(&tag, b"contextRef")?;
                        Some((name.to_owned(), context, attribute(&tag, b"unitRef")))
                    });
                }
            }
            Event::Text(text) => {
                let Ok(text) = text.decode() else { continue };
                let text = text.trim();
                if let Some((_, context)) = &mut context {
                    match inner.as_slice() {
                        b"startDate" => context.start = text.parse().ok(),
                        b"endDate" | b"instant" => context.end = text.parse().ok(),
                        b"explicitMember" if !text.is_empty() => {
                            let member = text.rsplit(':').next().unwrap_or(text);
                            context.members.push(member.to_owned());
                        }
                        _ => {}
                    }
                } else if let Some((_, measures)) = &mut unit {
                    if inner == b"measure" {
                        measures.push(text.to_owned());
                    }
                } else if let Some((name, context, unit)) = fact.take()
                    && let Ok(value) = text.parse()
                {
                    found.push(Raw {
                        name,
                        context,
                        unit,
                        value,
                    });
                }
            }
            Event::End(tag) => {
                inner.clear();
                fact = None;
                match tag.local_name().as_ref() {
                    b"context" => contexts.extend(context.take()),
                    b"unit" => units.extend(unit.take()),
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let facts = found.into_iter().filter_map(|raw| {
        let unit = raw.unit.and_then(|id| units.get(&id));
        Some(Fact {
            name: raw.name,
            unit: unit.filter(|all| all.len() == 1).map(|all| all[0].clone()),
            context: contexts.get(&raw.context)?.clone(),
            value: raw.value,
        })
    });
    facts.collect()
}
