//! Depreciation from the notes of a Korean report.
//!
//! Most large companies hide it in one sum on the cash flow statement, and the plain API of
//! OpenDART only has the statements. The notes say it, in the XBRL file of the report.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;

use chrono::NaiveDate;
use quick_xml::events::{BytesStart, Event};
use rust_decimal::Decimal;

/// Ways to say it, best first. All parts of one are needed.
const WAYS: &[&[&str]] = &[
    &["AdjustmentsForDepreciationAndAmortisationExpense"],
    &[
        "AdjustmentsForDepreciationExpense",
        "AdjustmentsForAmortisationExpense",
    ],
    &["DepreciationExpense", "AmortisationExpense"],
    &["DepreciationAndAmortisationExpense"],
    &[
        "DepreciationPropertyPlantAndEquipment",
        "AmortisationIntangibleAssetsOtherThanGoodwill",
    ],
];
const LEASES: &str = "DepreciationRightofuseAssets";

pub type Span = (NaiveDate, NaiveDate);

/// What one report says, by way and period.
#[derive(Debug, Default)]
pub struct Notes {
    ways: Vec<BTreeMap<Span, Decimal>>,
    leases: BTreeMap<Span, Decimal>,
}

#[derive(Default)]
struct Context {
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
    members: Vec<String>,
}

fn attribute(tag: &BytesStart, name: &[u8]) -> Option<String> {
    let found = tag
        .attributes()
        .flatten()
        .find(|a| a.key.as_ref() == name)?;
    Some(String::from_utf8_lossy(&found.value).into_owned())
}

impl Notes {
    /// `whole` is the group with its subsidiaries.
    pub fn read(archive: &[u8], whole: bool) -> Option<Self> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(archive)).ok()?;
        let name = archive
            .file_names()
            .find(|n| n.ends_with(".xbrl"))?
            .to_owned();
        let mut text = String::new();
        let file = archive.by_name(&name).ok()?;
        file.take(200 << 20).read_to_string(&mut text).ok()?;
        Some(Self::parse(&text, whole))
    }

    fn parse(text: &str, whole: bool) -> Self {
        let mut reader = quick_xml::Reader::from_str(text);
        let mut contexts: HashMap<String, Context> = HashMap::new();
        let mut facts: Vec<(&str, String, Decimal)> = Vec::new();
        let mut context: Option<(String, Context)> = None;
        // The fact that is open, and the tag inside of a context.
        let mut fact: Option<(&str, String)> = None;
        let mut inner = Vec::new();
        while let Ok(event) = reader.read_event() {
            match event {
                Event::Start(tag) => {
                    let name = tag.local_name();
                    if name.as_ref() == b"context" {
                        context = attribute(&tag, b"id").map(|id| (id, Context::default()));
                    } else if context.is_some() {
                        inner = name.as_ref().to_vec();
                    } else {
                        let known = WAYS.iter().copied().flatten().chain(&[LEASES]);
                        let wanted = known.copied().find(|w| w.as_bytes() == name.as_ref());
                        fact = wanted.and_then(|w| Some((w, attribute(&tag, b"contextRef")?)));
                    }
                }
                Event::Text(text) => {
                    let Ok(text) = text.decode() else { continue };
                    let text = text.trim();
                    if let Some((_, context)) = &mut context {
                        match inner.as_slice() {
                            b"startDate" => context.start = text.parse().ok(),
                            b"endDate" => context.end = text.parse().ok(),
                            b"explicitMember" | b"typedMember" if !text.is_empty() => {
                                let member = text.rsplit(':').next().unwrap_or(text);
                                context.members.push(member.to_owned());
                            }
                            _ => {}
                        }
                    } else if let Some((name, at)) = fact.take()
                        && let Ok(value) = text.parse()
                    {
                        facts.push((name, at, value));
                    }
                }
                Event::End(tag) => {
                    inner.clear();
                    fact = None;
                    if tag.local_name().as_ref() == b"context" {
                        contexts.extend(context.take());
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }

        let group = if whole {
            "ConsolidatedMember"
        } else {
            "SeparateMember"
        };
        let mut values: HashMap<(&str, Span), Decimal> = HashMap::new();
        for (name, at, value) in facts {
            let Some(Context {
                start: Some(start),
                end: Some(end),
                members,
            }) = contexts.get(&at)
            else {
                continue;
            };
            // Anything else is only a part, such as one segment or kind of asset.
            let is_total = members.iter().any(|m| m == group)
                && members
                    .iter()
                    .all(|m| m == group || m == "ReportedAmountMember");
            if is_total {
                values.entry((name, (*start, *end))).or_insert(value.abs());
            }
        }
        let ways = WAYS.iter().map(|parts| {
            let spans = values
                .keys()
                .filter(|(name, _)| *name == parts[0])
                .map(|(_, span)| *span);
            let sum = |span| -> Option<Decimal> {
                parts
                    .iter()
                    .map(|part| values.get(&(*part, span)).copied())
                    .sum()
            };
            spans.filter_map(|span| Some((span, sum(span)?))).collect()
        });
        let leases = values.iter().filter(|((name, _), _)| *name == LEASES);
        Self {
            leases: leases.map(|((_, span), value)| (*span, *value)).collect(),
            ways: ways.collect(),
        }
    }

    pub fn depreciation(&self, span: Span) -> Option<Decimal> {
        self.ways.iter().find_map(|way| way.get(&span)).copied()
    }

    /// Some companies count leased assets as their own and some don't. If the sum is smaller
    /// than all kinds of assets together, the file doesn't tell which.
    pub fn may_lack_leases(&self, span: Span) -> bool {
        let by_asset = self.ways.last().and_then(|way| way.get(&span));
        let all = by_asset.zip(self.leases.get(&span)).map(|(a, b)| a + b);
        // Companies round, and investment property is left out here.
        let nearly = |all: Decimal| all * Decimal::new(99, 2);
        self.depreciation(span)
            .zip(all)
            .is_some_and(|(sum, all)| sum < nearly(all))
    }

    /// The last four quarters: the last business year and this year so far, without the same
    /// part of the last one. Said in the same way, if possible, so that they fit together.
    pub fn last_year(
        annual: &Self,
        year: Span,
        current: &Self,
        now: Span,
        before: Span,
    ) -> Option<Decimal> {
        let same = annual.ways.iter().zip(&current.ways).find_map(|(a, c)| {
            a.get(&year)?
                .checked_add(*c.get(&now)?)?
                .checked_sub(*c.get(&before)?)
        });
        same.or_else(|| {
            let so_far = current
                .depreciation(now)?
                .checked_sub(current.depreciation(before)?)?;
            annual.depreciation(year)?.checked_add(so_far)
        })
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn only_totals_of_the_group_count() {
        let context = |id: &str, members: &[&str]| {
            let members: String = members
                .iter()
                .map(|m| {
                    format!("<d:explicitMember dimension=\"a\">ifrs-full:{m}</d:explicitMember>")
                })
                .collect();
            format!(
                "<context id=\"{id}\"><entity><identifier>1</identifier></entity><period>\
                 <startDate>2025-01-01</startDate><endDate>2025-12-31</endDate></period>\
                 <scenario>{members}</scenario></context>"
            )
        };
        let text = [
            "<xbrl>".to_owned(),
            context("part", &["ConsolidatedMember", "GoodwillMember"]),
            context("all", &["ConsolidatedMember", "ReportedAmountMember"]),
            context("own", &["SeparateMember"]),
            "<i:AdjustmentsForDepreciationExpense contextRef=\"part\">1</i:AdjustmentsForDepreciationExpense>".into(),
            "<i:AdjustmentsForDepreciationExpense contextRef=\"all\">100</i:AdjustmentsForDepreciationExpense>".into(),
            "<i:AdjustmentsForAmortisationExpense contextRef=\"all\">20</i:AdjustmentsForAmortisationExpense>".into(),
            "<i:AdjustmentsForDepreciationExpense contextRef=\"own\">70</i:AdjustmentsForDepreciationExpense>".into(),
            "</xbrl>".into(),
        ]
        .concat();
        let year = (day("2025-01-01"), day("2025-12-31"));
        assert_eq!(
            Notes::parse(&text, true).depreciation(year),
            Some(dec!(120))
        );
        // Half of it isn't depreciation and amortisation.
        assert_eq!(Notes::parse(&text, false).depreciation(year), None);
    }

    #[test]
    fn parts_of_a_sum_are_said_in_the_same_way() {
        let (a, b, c) = (
            (day("2025-01-01"), day("2025-12-31")),
            (day("2026-01-01"), day("2026-09-30")),
            (day("2025-01-01"), day("2025-09-30")),
        );
        let notes = |ways| Notes {
            ways,
            leases: BTreeMap::new(),
        };
        let annual = notes(vec![
            BTreeMap::from([(a, dec!(999))]),
            BTreeMap::from([(a, dec!(100))]),
        ]);
        let current = notes(vec![
            BTreeMap::new(),
            BTreeMap::from([(b, dec!(90)), (c, dec!(70))]),
        ]);
        assert_eq!(
            Notes::last_year(&annual, a, &current, b, c),
            Some(dec!(120))
        );
    }

    #[test]
    fn leases_that_may_be_missing_are_noticed() {
        let year = (day("2025-01-01"), day("2025-12-31"));
        let with = |sum| Notes {
            ways: vec![
                BTreeMap::from([(year, sum)]),
                BTreeMap::from([(year, dec!(100))]),
            ],
            leases: BTreeMap::from([(year, dec!(20))]),
        };
        assert!(!with(dec!(120)).may_lack_leases(year));
        assert!(with(dec!(100)).may_lack_leases(year));
        assert!(!Notes::default().may_lack_leases(year));
    }
}
