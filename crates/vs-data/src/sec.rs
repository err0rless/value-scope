//! The figures and filings of American companies, from SEC EDGAR.
//!
//! Companies choose among many names for the same figure and report quarters as sums since
//! the start of the business year. This turns them into the last four quarters.

pub(crate) mod all;

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate};
use rust_decimal::Decimal;
use serde::Deserialize;
use vs_core::maths::{add, subtract};
use vs_core::{
    Balance, Basis, Currency, Figures, Filing, FilingKind, Origin, Phrase, Symbol, phrase, tr, trf,
};

use crate::company::plain;
use crate::instance;
use crate::quarterly::{Told, What};
use crate::statements::{NO_OPERATING_INCOME, Statements, TWO_CLASSES, UNKNOWN_EBITDA, derive};

#[derive(Clone, Deserialize)]
pub struct Facts {
    #[serde(default)]
    facts: HashMap<String, HashMap<String, Concept>>,
}

#[derive(Clone, Deserialize)]
struct Concept {
    #[serde(default)]
    units: HashMap<String, Vec<Fact>>,
}

#[derive(Clone, Deserialize)]
struct Fact {
    start: Option<NaiveDate>,
    end: NaiveDate,
    val: serde_json::Number,
    #[serde(default)]
    filed: Option<NaiveDate>,
    #[serde(default)]
    form: String,
}

/// A periodic report with a file for machines.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub form: String,
    /// The last day that it covers.
    pub end: NaiveDate,
    filed: NaiveDate,
    pub url: String,
}

/// Companies file four a year. Older ones are in the collection for sure.
const LATE: usize = 4;

/// The collections of names for figures: American ones, and those of most other countries.
const AMERICAN: &str = "us-gaap";
const INTERNATIONAL: &str = "ifrs-full";

/// What a share got, by its international names.
const ABROAD: [&str; 2] = [
    "DividendsPaidOrdinarySharesPerShare",
    "DividendsRecognisedAsDistributionsToOwnersPerShare",
];
/// International names for what goes by an American one here. The first that a company uses
/// counts. All of them mean nearly the same.
const ALIASES: &[(&str, &str)] = &[
    (ABROAD[0], "CommonStockDividendsPerShareDeclared"),
    (ABROAD[1], "CommonStockDividendsPerShareDeclared"),
    ("Revenue", "Revenues"),
    ("RevenueFromContractsWithCustomers", "Revenues"),
    ("ProfitLossFromOperatingActivities", "OperatingIncomeLoss"),
    ("ProfitLossAttributableToOwnersOfParent", "NetIncomeLoss"),
    (
        "DepreciationAndAmortisationExpense",
        "DepreciationDepletionAndAmortization",
    ),
    (
        "AdjustmentsForDepreciationAndAmortisationExpense",
        "DepreciationDepletionAndAmortization",
    ),
    (
        "DepreciationAmortisationAndImpairmentLossReversalOfImpairmentLossRecognisedInProfitOrLoss",
        "DepreciationDepletionAndAmortization",
    ),
    (
        "AdjustmentsForDepreciationAndAmortisationExpenseAndImpairmentLossReversalOfImpairmentLossRecognisedInProfitOrLoss",
        "DepreciationDepletionAndAmortization",
    ),
    ("DepreciationExpense", "Depreciation"),
    ("AdjustmentsForDepreciationExpense", "Depreciation"),
    ("AmortisationExpense", "AmortizationOfIntangibleAssets"),
    (
        "AdjustmentsForAmortisationExpense",
        "AmortizationOfIntangibleAssets",
    ),
    (
        "CashFlowsFromUsedInOperatingActivities",
        "NetCashProvidedByUsedInOperatingActivities",
    ),
    (
        "PurchaseOfPropertyPlantAndEquipmentClassifiedAsInvestingActivities",
        "PaymentsToAcquirePropertyPlantAndEquipment",
    ),
    (
        "PurchaseOfPropertyPlantAndEquipmentIntangibleAssetsOtherThanGoodwillInvestmentPropertyAndOtherNoncurrentAssets",
        "PaymentsToAcquireProductiveAssets",
    ),
    ("CostOfSales", "CostOfRevenue"),
    (
        "InterestPaidClassifiedAsOperatingActivities",
        "InterestPaidNet",
    ),
    (
        "InterestPaidClassifiedAsFinancingActivities",
        "InterestPaidNet",
    ),
    (
        "IncomeTaxExpenseContinuingOperations",
        "IncomeTaxExpenseBenefit",
    ),
    (
        "DividendsPaidToEquityHoldersOfParentClassifiedAsFinancingActivities",
        "PaymentsOfDividendsCommonStock",
    ),
    (
        "DividendsPaidClassifiedAsFinancingActivities",
        "PaymentsOfDividends",
    ),
    (
        "PurchaseOfTreasuryShares",
        "PaymentsForRepurchaseOfCommonStock",
    ),
    (
        "PaymentsToAcquireOrRedeemEntitysShares",
        "PaymentsForRepurchaseOfEquity",
    ),
    (
        "AdjustedWeightedAverageShares",
        "WeightedAverageNumberOfDilutedSharesOutstanding",
    ),
    (
        "WeightedAverageShares",
        "WeightedAverageNumberOfSharesOutstandingBasic",
    ),
    ("EquityAttributableToOwnersOfParent", "StockholdersEquity"),
    (
        "Equity",
        "StockholdersEquityIncludingPortionAttributableToNoncontrollingInterest",
    ),
    ("NoncontrollingInterests", "MinorityInterest"),
    ("CurrentAssets", "AssetsCurrent"),
    ("CurrentLiabilities", "LiabilitiesCurrent"),
    (
        "CashAndCashEquivalents",
        "CashAndCashEquivalentsAtCarryingValue",
    ),
    ("CurrentInvestments", "ShortTermInvestments"),
    (
        "ShorttermDepositsNotClassifiedAsCashEquivalents",
        "ShortTermInvestments",
    ),
];

/// How many shares a receipt stands for, where the annual report only says so in its text.
/// And companies whose own shares are traded in New York, to spare their large reports.
const RECEIPTS: &[(&str, i64)] = &[
    ("ASML", 1),
    ("AZN", 1),
    ("BHP", 2),
    ("BIDU", 8),
    ("BP", 6),
    ("DEO", 4),
    ("GSK", 2),
    ("JD", 2),
    ("NOK", 1),
    ("NU", 1),
    ("PBR", 2),
    ("RACE", 1),
    ("SONY", 1),
    ("SPOT", 1),
    ("STM", 1),
    ("TM", 10),
    ("TSM", 5),
    ("UBS", 1),
];

pub fn known_receipt(symbol: &Symbol) -> Option<Decimal> {
    let mut known = RECEIPTS.iter();
    let known = known.find(|(ticker, _)| *ticker == symbol.as_str());
    known.map(|(_, shares)| Decimal::from(*shares))
}

/// How many shares a receipt stands for, by what an annual report calls its stocks. One if
/// they aren't receipts.
pub fn receipt(file: &str) -> Option<Decimal> {
    let titles = file.split("<dei:Security12bTitle").skip(1);
    let titles = titles.filter_map(|rest| {
        let text = rest.split_once('>')?.1.split_once("</")?.0;
        Some(
            crate::news::plain(text)
                .replace('\u{a0}', " ")
                .to_lowercase(),
        )
    });
    let titles: Vec<String> = titles.collect();
    let mut receipts = titles.iter().filter(|t| t.contains("deposit")).peekable();
    if receipts.peek().is_none() {
        return (!titles.is_empty()).then_some(Decimal::ONE);
    }
    receipts.find_map(|title| {
        let (_, what) = title.split_once("represent")?;
        if what.contains("one half") || what.contains("one-half") {
            return Some(Decimal::new(5, 1));
        }
        const WORDS: [&str; 10] = [
            "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        ];
        let mut words = what.split(|c: char| !c.is_alphanumeric() && c != '.');
        words.find_map(|word| {
            let number = WORDS.iter().position(|w| *w == word);
            let number = number.map(|i| Decimal::from(i + 1));
            let number = number.or_else(|| word.parse().ok());
            number.filter(|n| *n > Decimal::ZERO)
        })
    })
}

impl Facts {
    /// The collection that holds the newest figures. Some companies have gone from one to
    /// the other.
    fn standard(&self) -> Option<&'static str> {
        let last = |name: &str| {
            let concepts = self.facts.get(name)?.values();
            let facts = concepts.flat_map(|concept| concept.units.values().flatten());
            facts.map(|fact| fact.end).max()
        };
        let all = [INTERNATIONAL, AMERICAN].into_iter();
        let all = all.filter_map(|name| Some((last(name)?, name)));
        all.max_by_key(|(last, _)| *last).map(|(_, name)| name)
    }

    /// How many shares a receipt stands for, if the company tells it as a number.
    pub fn receipt(&self) -> Option<Decimal> {
        let concept = self.facts.get("dei")?;
        let concept = concept.get("EntityListingDepositoryReceiptRatio")?;
        let last = concept.units.values().flatten().max_by_key(|f| f.end)?;
        let ratio: Decimal = last.val.to_string().parse().ok()?;
        (ratio > Decimal::ZERO).then_some(ratio)
    }

    /// Takes what the company told under its number before. Nothing is taken if both
    /// have told a profit, but never the same one for the same time. What is told anew counts.
    pub fn follow(&mut self, before: Facts) {
        let income = |facts: &Facts| -> HashSet<(NaiveDate, NaiveDate, String)> {
            let kinds = facts.facts.values();
            let concepts = kinds.flat_map(|kind| INCOME.iter().filter_map(|name| kind.get(*name)));
            let all = concepts.flat_map(|concept| concept.units.values().flatten());
            let all = all.filter(|fact| fact.val.as_f64() != Some(0.0));
            all.filter_map(|fact| Some((fact.start?, fact.end, fact.val.to_string())))
                .collect()
        };
        let own = income(self);
        if !own.is_empty() && own.is_disjoint(&income(&before)) {
            return;
        }
        for (kind, concepts) in before.facts {
            let known = self.facts.entry(kind).or_default();
            for (name, concept) in concepts {
                let known = known.entry(name).or_insert_with(|| Concept {
                    units: HashMap::new(),
                });
                for (unit, facts) in concept.units {
                    let known = known.units.entry(unit).or_default();
                    let times: HashSet<_> = known.iter().map(|f| (f.start, f.end)).collect();
                    let is_new = |f: &Fact| !times.contains(&(f.start, f.end));
                    known.extend(facts.into_iter().filter(is_new));
                }
            }
        }
    }

    /// Reports that the collection of the SEC lacks, newest first. It has gone without those
    /// of Citigroup for a whole year, although each of them is there.
    pub fn missing(&self, reports: &[Report]) -> Vec<Report> {
        let Some(known) = self.standard().and_then(|name| self.facts.get(name)) else {
            return Vec::new();
        };
        let names = INCOME
            .iter()
            .chain(&["ProfitLossAttributableToOwnersOfParent"]);
        let income = names.filter_map(|name| known.get(*name));
        let facts = income.flat_map(|concept| concept.units.values().flatten());
        let Some(last) = facts.map(|fact| fact.end).max() else {
            return Vec::new();
        };
        let all = known.values().flat_map(|concept| concept.units.values());
        let filed: HashSet<NaiveDate> = all.flatten().filter_map(|fact| fact.filed).collect();
        let missing = reports.iter().filter(|report| {
            let is_new = report.end > last && !near(report.end, last, 8);
            // One that is there tells its income by a name that nobody here knows.
            is_new && !filed.contains(&report.filed)
        });
        missing.take(LATE).cloned().collect()
    }

    /// Adds what the file of a report says about the company as a whole. Returns whether
    /// there was anything.
    pub fn add(&mut self, report: &Report, file: &str) -> bool {
        let is_wanted = |name: &str| {
            let kind = name.split_once(':').map(|(kind, _)| kind);
            matches!(kind, Some(AMERICAN | INTERNATIONAL | "dei"))
        };
        let mut has_any = false;
        for fact in instance::facts(file, is_wanted) {
            let Some(unit) = fact.unit.as_deref().and_then(unit) else {
                continue;
            };
            let (Some(end), true) = (fact.context.end, fact.context.members.is_empty()) else {
                continue;
            };
            let Some((kind, name)) = fact.name.split_once(':') else {
                continue;
            };
            let Ok(val) = serde_json::from_str(&fact.value.to_string()) else {
                continue;
            };
            let concepts = self.facts.entry(kind.to_owned()).or_default();
            let concept = concepts.entry(name.to_owned()).or_insert_with(|| Concept {
                units: HashMap::new(),
            });
            let facts = concept.units.entry(unit).or_default();
            facts.push(Fact {
                start: fact.context.start,
                end,
                val,
                filed: Some(report.filed),
                form: report.form.clone(),
            });
            has_any |= end == report.end;
        }
        has_any
    }
}

/// The unit of a file as the collection calls it: `USD`, `shares` or `USD/shares`.
fn unit(measures: &str) -> Option<String> {
    let parts = measures.split('/').map(|part| match part.split_once(':') {
        Some(("iso4217", currency)) => Some(currency),
        Some(("xbrli", "shares")) => Some("shares"),
        None if part == "shares" => Some(part),
        _ => None,
    });
    Some(parts.collect::<Option<Vec<_>>>()?.join("/"))
}

/// From the first to the last day.
type Span = (NaiveDate, NaiveDate);

/// One figure over time.
#[derive(Default)]
struct Series {
    /// As told last.
    flows: BTreeMap<Span, Decimal>,
    levels: BTreeMap<NaiveDate, Decimal>,
    /// The ends of business years. Some companies report the last twelve months every
    /// quarter, which are as long as a year but aren't one.
    year_ends: BTreeSet<NaiveDate>,
    versions: Versions,
    /// The days of filings that began to count in another way, such as without a part of the
    /// business that is given away. Nothing from before can be set against what comes after.
    turns: Vec<NaiveDate>,
}

fn days((start, end): Span) -> i64 {
    (end - start).num_days() + 1
}

/// Business years of 52 or 53 weeks are years, too.
fn is_year(span: Span) -> bool {
    (350..=380).contains(&days(span))
}

fn is_quarter(span: Span) -> bool {
    (80..=100).contains(&days(span))
}

fn near(a: NaiveDate, b: NaiveDate, by: i64) -> bool {
    (a - b).num_days().abs() <= by
}

/// Whether two numbers differ by a fiftieth at most, as more than that isn't rounding.
fn is_same(a: Decimal, b: Decimal) -> bool {
    let apart = a.checked_sub(b).map(|by| by.abs());
    let apart = apart.and_then(|by| by.checked_mul(Decimal::from(50)));
    apart.is_some_and(|by| by <= a.abs().max(b.abs()))
}

/// What the older and the newer one of two filings say about the same period.
#[derive(Clone, Copy)]
struct Change {
    span: Span,
    before: (NaiveDate, Decimal),
    after: (NaiveDate, Decimal),
}

/// All that was told about a period, with the days of the filings. Oldest first.
type Versions = BTreeMap<Span, Vec<(NaiveDate, Decimal)>>;

/// Everything that is there in two ways, in the order of the filings that told it anew.
fn changes<'a>(all: impl Iterator<Item = &'a Versions>) -> Vec<Change> {
    let mut found = Vec::new();
    for (span, versions) in all.flatten() {
        let changes = versions.windows(2).map(|pair| Change {
            span: *span,
            before: pair[0],
            after: pair[1],
        });
        found.extend(changes.filter(|c| !is_same(c.before.1, c.after.1)));
    }
    found.sort_by_key(|c| (c.after.0, c.before.0));
    found
}

impl Series {
    fn new(facts: &[Fact]) -> Self {
        let mut facts: Vec<&Fact> = facts.iter().collect();
        // Corrections come later and win.
        facts.sort_by_key(|f| f.filed);
        let mut series = Self::default();
        for fact in facts {
            // What a proxy statement says about pay is rounded, or another kind of income.
            if fact.form.contains("14A") {
                continue;
            }
            let text = fact.val.to_string();
            let Ok(value) = text.parse().or_else(|_| Decimal::from_scientific(&text)) else {
                continue;
            };
            let is_annual = ["10-K", "20-F", "40-F"]
                .iter()
                .any(|form| fact.form.starts_with(form));
            if is_annual && fact.start.is_some_and(|start| is_year((start, fact.end))) {
                series.year_ends.insert(fact.end);
            }
            let Some(start) = fact.start else {
                series.levels.insert(fact.end, value);
                continue;
            };
            series.flows.insert((start, fact.end), value);
            if let Some(filed) = fact.filed {
                let all = series.versions.entry((start, fact.end)).or_default();
                // Thousands in place of dollars were a slip, and nothing else has changed.
                all.retain(|(at, before)| *at < filed && is_like(*before, value, SLIP));
                all.push((filed, value));
            }
        }
        series.find_turns();
        series
    }

    /// Takes what it lacks from another one.
    fn fill(&mut self, other: &Self) {
        for (span, value) in &other.flows {
            if let Entry::Vacant(entry) = self.flows.entry(*span) {
                entry.insert(*value);
                let versions = other.versions.get(span).cloned();
                self.versions.extend(versions.map(|all| (*span, all)));
            }
        }
        for (day, value) in &other.levels {
            self.levels.entry(*day).or_insert(*value);
        }
        self.year_ends.extend(&other.year_ends);
        self.find_turns();
    }

    fn find_turns(&mut self) {
        let mut all: Vec<(NaiveDate, Vec<Change>)> = Vec::new();
        for change in changes([&self.versions].into_iter()) {
            match all.last_mut() {
                // One turn changes many periods, which weren't told at the same times.
                Some((first, same)) if change.before.0 < *first => same.push(change),
                _ => all.push((change.after.0, vec![change])),
            }
        }
        let turns = all.iter().map(|(first, same)| self.turn(*first, same));
        self.turns = turns.collect();
    }

    /// Which filing began with it: the first one that shows it, unless one did since the last
    /// that is known to be of the old way. An annual report may count the whole year anew and
    /// say nothing of its quarters.
    fn turn(&self, first: NaiveDate, changes: &[Change]) -> NaiveDate {
        let old = changes.iter().map(|change| change.before.0).max();
        let between = self.versions.iter().filter_map(|(span, all)| {
            let told = all.iter().find(|(at, _)| Some(*at) > old && *at < first)?;
            let mut later = all.iter().filter(|(at, _)| *at >= first);
            let is_still_so = later.any(|(_, value)| *value == told.1);
            // A slip is far from the longer period around it, and what it was set to is not.
            let fits = |part: Span, value: Decimal| {
                let a_day = told.1.checked_div(days(*span).into());
                let usual = a_day.and_then(|by| by.checked_mul(days(part).into()));
                let same_sign = told.1.is_sign_negative() == value.is_sign_negative();
                same_sign && usual.is_some_and(|by| is_like(value, by, Decimal::TWO))
            };
            let was_slip = changes.iter().any(|change| {
                let part = change.span;
                let is_inside = span.0 <= part.0 + Duration::days(8) && part.1 < span.1;
                is_inside && fits(part, change.after.1) && !fits(part, change.before.1)
            });
            (is_still_so || was_slip).then_some(told.0)
        });
        between.min().unwrap_or(first)
    }

    /// What was told about these periods by filings that count in the same way, and by the
    /// newest of those. `None` if there are none for all of them.
    fn together<const N: usize>(&self, spans: [Span; N]) -> Option<[Decimal; N]> {
        let turn = |filed: NaiveDate| self.turns.partition_point(|turn| *turn <= filed);
        let by = |span: &Span, wanted: usize| match self.versions.get(span) {
            Some(all) => {
                let mut newest = all.iter().rev();
                let found = newest.find(|(filed, _)| turn(*filed) == wanted);
                found.map(|(_, value)| *value)
            }
            // Nobody knows when it was told.
            None => self.flows.get(span).copied(),
        };
        (0..=self.turns.len()).rev().find_map(|wanted| {
            let values = spans.map(|span| by(&span, wanted));
            let is_whole = values.iter().all(Option::is_some);
            is_whole.then(|| values.map(Option::unwrap_or_default))
        })
    }

    fn last_end(&self) -> Option<NaiveDate> {
        self.flows.keys().map(|span| span.1).max()
    }

    /// The four quarters up to a day.
    fn four_quarters(&self, end: NaiveDate) -> Option<Decimal> {
        self.by_year(end).or_else(|| {
            let quarters = self.quarters();
            let last = quarters.range(..=end + Duration::days(8)).rev().take(4);
            let last: Vec<_> = last.collect();
            let [(newest, _), _, _, (oldest, _)] = last.as_slice() else {
                return None;
            };
            let apart = (**newest - **oldest).num_days();
            if !near(**newest, end, 8) || !(260..=290).contains(&apart) {
                return None;
            }
            let mut values = last.iter().map(|(_, value)| **value);
            values.try_fold(Decimal::ZERO, |sum, value| sum.checked_add(value?))
        })
    }

    /// The periods that the four quarters up to a day are made of: a whole year, or this year
    /// so far with the year before and the same part of that one.
    fn parts(&self, end: NaiveDate) -> Option<(Span, Option<[Span; 2]>)> {
        let all = || self.flows.keys().copied();
        let ending = || all().filter(|span| near(span.1, end, 8));
        if let Some(year) = ending().find(|span| is_year(*span)) {
            return Some((year, None));
        }
        let so_far = ending().filter(|span| days(*span) < 350);
        let so_far = so_far.max_by_key(|span| days(*span))?;
        let year = all().find(|span| is_year(*span) && near(span.1, so_far.0, 8))?;
        let before = all()
            .find(|span| near(span.0, year.0, 8) && (days(*span) - days(so_far)).abs() <= 10)?;
        Some((so_far, Some([year, before])))
    }

    /// The four quarters up to a day, by what was reported for a whole year.
    fn by_year(&self, end: NaiveDate) -> Option<Decimal> {
        let (so_far, rest) = self.parts(end)?;
        let value = *self.flows.get(&so_far)?;
        let Some([year, before]) = rest else {
            return Some(value);
        };
        // The rest of last year has to hold together, even if it is by the old rules.
        let [value, year, before] = self.together([so_far, year, before]).or_else(|| {
            let [year, before] = self.together([year, before])?;
            Some([value, year, before])
        })?;
        value.checked_add(year)?.checked_sub(before)
    }

    /// Whether the year so far is counted in another way than what is left of the one before.
    fn is_mixed(&self, end: NaiveDate) -> bool {
        let Some((so_far, Some([year, before]))) = self.parts(end) else {
            return false;
        };
        self.together([so_far, year, before]).is_none()
    }

    fn years(&self) -> BTreeMap<NaiveDate, Decimal> {
        let years = self.flows.iter().filter(|(span, _)| is_year(**span));
        let years = years.filter(|(span, _)| self.year_ends.contains(&span.1));
        years.map(|(span, value)| (span.1, *value)).collect()
    }

    /// `None` for one that was there, but of which nobody knows how much it was: the year and
    /// the rest of it are counted in different ways.
    fn quarters(&self) -> BTreeMap<NaiveDate, Option<Decimal>> {
        let single = self.flows.iter().filter(|(span, _)| is_quarter(**span));
        let mut quarters: BTreeMap<_, _> = single.map(|(span, v)| (span.1, Some(*v))).collect();
        // Sums since the start of the year give the quarters that weren't reported alone,
        // the last one of each year above all.
        for span in self.flows.keys() {
            if days(*span) < 170 || quarters.keys().any(|end| near(*end, span.1, 8)) {
                continue;
            }
            let shorter = self.flows.keys().find(|other| {
                near(other.0, span.0, 8) && (80..=100).contains(&(span.1 - other.1).num_days())
            });
            if let Some(shorter) = shorter {
                let both = self.together([*span, *shorter]);
                let quarter = both.and_then(|[all, before]| all.checked_sub(before));
                quarters.insert(span.1, quarter);
            }
        }
        // Some tell three quarters alone and then the whole year.
        for (span, year) in &self.flows {
            if !is_year(*span) || quarters.keys().any(|end| near(*end, span.1, 8)) {
                continue;
            }
            let inside = quarters.range(span.0 + Duration::days(60)..span.1);
            let inside: Vec<Option<Decimal>> = inside.map(|(_, value)| *value).collect();
            if inside.len() == 3 {
                let mut inside = inside.into_iter();
                let quarter = inside.try_fold(*year, |rest, part| rest.checked_sub(part?));
                quarters.insert(span.1, quarter);
            }
        }
        quarters
    }

    fn values(&self, of: Period) -> BTreeMap<NaiveDate, Option<Decimal>> {
        match of {
            Period::Quarter => self.quarters(),
            Period::Year => {
                let years = self.years().into_iter();
                years.map(|(end, value)| (end, Some(value))).collect()
            }
        }
    }

    /// What was told about a period, which others may have begun or ended some days apart.
    fn of(&self, span: Span) -> Option<Decimal> {
        let mut flows = self.flows.iter();
        let found = flows.find(|(own, _)| near(own.0, span.0, 8) && near(own.1, span.1, 8));
        found.map(|(_, value)| *value)
    }
}

/// Names of a figure, the best one first.
/// Totals first. Revenue from contracts lacks leases at Tesla and interest at banks.
const REVENUE: &[&str] = &[
    "RevenuesNetOfInterestExpense",
    "Revenues",
    "RevenueFromContractWithCustomerExcludingAssessedTax",
    "RevenueFromContractWithCustomerIncludingAssessedTax",
    "SalesRevenueNet",
];
const OPERATING: &[&str] = &["OperatingIncomeLoss"];
const INCOME: &[&str] = &[
    "NetIncomeLossAvailableToCommonStockholdersBasic",
    "NetIncomeLoss",
    "ProfitLoss",
];
const DEPRECIATION: &[&str] = &[
    "DepreciationDepletionAndAmortization",
    "DepreciationAmortizationAndAccretionNet",
    "DepreciationAndAmortization",
];
const CASH_FLOW: &[&str] = &[
    "NetCashProvidedByUsedInOperatingActivities",
    "NetCashProvidedByUsedInOperatingActivitiesContinuingOperations",
];
const INVESTED: &[&str] = &[
    "PaymentsToAcquirePropertyPlantAndEquipment",
    "PaymentsToAcquireProductiveAssets",
    "PaymentsToAcquireOtherPropertyPlantAndEquipment",
];
/// What a share got. Unlike the sums that were paid, every quarter tells it alone.
const PER_SHARE: &[&str] = &[
    "CommonStockDividendsPerShareDeclared",
    "CommonStockDividendsPerShareCashPaid",
];
const DIVIDENDS: &[&str] = &[
    "PaymentsOfDividendsCommonStock",
    "PaymentsOfOrdinaryDividends",
    "PaymentsOfDividends",
];

const GROSS: &[&str] = &["GrossProfit"];
const COST: &[&str] = &["CostOfRevenue", "CostOfGoodsAndServicesSold"];
const RESEARCH: &[&str] = &[
    "ResearchAndDevelopmentExpense",
    "ResearchAndDevelopmentExpenseExcludingAcquiredInProcessCost",
];
/// What is paid comes close if the expense isn't told.
const INTEREST: &[&str] = &[
    "InterestExpense",
    "InterestExpenseNonoperating",
    "InterestAndDebtExpense",
    "InterestExpenseDebt",
    "InterestPaidNet",
    "InterestPaid",
];
const TAXES: &[&str] = &["IncomeTaxExpenseBenefit"];
const BUYBACKS: &[&str] = &[
    "PaymentsForRepurchaseOfCommonStock",
    "PaymentsForRepurchaseOfEquity",
];

/// Whether something with this name tells of dividends for ordinary shares, whatever it says
/// about them. Others are for lenders and partners, or are received.
fn is_dividend(name: &str) -> bool {
    const OTHERS: [&str; 7] = [
        "Preferred",
        "MinorityInterest",
        "NoncontrollingInterest",
        "EquityMethod",
        "Proceeds",
        "Income",
        "Assumption",
    ];
    name.contains("Dividend") && !OTHERS.iter().any(|other| name.contains(other))
}

/// Whether something with this name tells of ordinary shares that were bought back.
fn is_buyback(name: &str) -> bool {
    const OTHERS: [&str; 8] = [
        "Agreement",
        "Debt",
        "Preferred",
        "Warrant",
        "NoncontrollingInterest",
        "Authorized",
        "Reissued",
        "Proceeds",
    ];
    let is_it = name.contains("Repurchase") || name.contains("TreasuryStock");
    is_it && !OTHERS.iter().any(|other| name.contains(other))
}

/// The average of a period. Those of single quarters can't be told from sums, so the
/// shortest period counts.
const SHARES: &[&str] = &[
    "WeightedAverageNumberOfDilutedSharesOutstanding",
    "WeightedAverageNumberOfShareOutstandingBasicAndDiluted",
    "WeightedAverageNumberOfSharesOutstandingBasic",
];
/// What there was at a time. In a year with a loss nothing counts as diluting, so the other
/// ones jump once a company earns something.
const ISSUED: &[&str] = &[SHARES[2], SHARES[1], SHARES[0]];
/// What can be sold at once.
const INVESTMENTS: &[&str] = &[
    "ShortTermInvestments",
    "MarketableSecuritiesCurrent",
    "AvailableForSaleSecuritiesDebtSecuritiesCurrent",
    "AvailableForSaleSecuritiesCurrent",
    "DebtSecuritiesCurrent",
];
/// New shares for an old one.
const SPLITS: &[i64] = &[2, 3, 4, 5, 6, 7, 8, 10, 15, 20, 25, 30, 40, 50];

/// How many new shares an old one became, if the count jumps. `None` if no split explains it.
pub(crate) fn split(older: Decimal, newer: Decimal) -> Option<Decimal> {
    let ratio = newer.checked_div(older)?;
    if ratio > Decimal::new(7, 1) && ratio < Decimal::new(14, 1) {
        return Some(Decimal::ONE);
    }
    let all = SPLITS.iter().map(|n| Decimal::from(*n));
    let mut all = all.flat_map(|n| [n, Decimal::ONE / n]);
    all.find(|by| (ratio / by - Decimal::ONE).abs() < Decimal::new(6, 2))
}

/// The same for a period that is told again. Nothing else changes what was counted in it, so
/// even the smallest split shows.
fn split_again(older: Decimal, newer: Decimal) -> Option<Decimal> {
    const SMALL: [Decimal; 2] = [
        Decimal::from_parts(15, 0, 0, false, 1),
        Decimal::from_parts(125, 0, 0, false, 2),
    ];
    let ratio = newer.checked_div(older)?;
    let mut small = SMALL.into_iter();
    let small = small.find(|by| (ratio / by - Decimal::ONE).abs() < Decimal::new(1, 2));
    small.or_else(|| split(older, newer))
}

/// The currency that most of the newer figures are in. Some add the last year in dollars.
fn currency(concepts: &HashMap<String, Concept>) -> Option<String> {
    let units = || concepts.values().flat_map(|concept| &concept.units);
    let is_money = |unit: &str| unit.len() == 3 && unit.bytes().all(|b| b.is_ascii_uppercase());
    let money = || units().filter(|(unit, _)| is_money(unit));
    let last = money().flat_map(|(_, facts)| facts).map(|f| f.end).max()?;
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (unit, facts) in money() {
        let new = facts.iter().filter(|f| (last - f.end).num_days() < 800);
        *counts.entry(unit).or_default() += new.count();
    }
    let most = counts.into_iter().max_by_key(|(_, count)| *count);
    most.map(|(unit, _)| unit.to_owned())
}

#[derive(Default)]
struct Book {
    series: HashMap<String, Series>,
    /// The days of which a page for people told what there is. It has lines that nobody here
    /// can read, so what is missing there isn't nothing.
    read: BTreeSet<NaiveDate>,
    /// The same for the cash flows up to a day.
    read_flows: BTreeSet<NaiveDate>,
}

impl Book {
    fn series(&self, name: &str) -> Option<&Series> {
        self.series.get(name)
    }

    /// The four quarters up to a day under any of these names.
    fn four_quarters(&self, names: &[&str], end: NaiveDate) -> Option<Decimal> {
        let value = |name: &&str| self.series(name)?.four_quarters(end);
        names.iter().find_map(value)
    }

    /// The same for what companies call differently from one year to another.
    fn paid(&self, names: &[&str], end: NaiveDate) -> Option<Decimal> {
        self.four_quarters(names, end).or_else(|| {
            let mut all = Series::default();
            for series in names.iter().filter_map(|name| self.series(name)) {
                all.fill(series);
            }
            all.four_quarters(end)
        })
    }

    /// The same for what isn't paid in every quarter. A statement of cash flows without such a
    /// line means that there was nothing, unless something else is told about it.
    fn spent(&self, names: &[&str], end: NaiveDate, is_it: fn(&str) -> bool) -> Option<Decimal> {
        self.paid(names, end).or_else(|| {
            let mut flows = CASH_FLOW.iter().filter_map(|name| self.series(name));
            let (so_far, rest) = flows.find_map(|flows| flows.parts(end))?;
            let value = |span: Span| {
                let told = names.iter().find_map(|name| self.series(name)?.of(span));
                told.or_else(|| {
                    let is_read = self.read_flows.contains(&span.1);
                    (!is_read && !self.has_any(span.1, is_it)).then_some(Decimal::ZERO)
                })
            };
            let Some([year, before]) = rest else {
                return value(so_far);
            };
            let sum = value(so_far)?.checked_add(value(year)?)?;
            let sum = sum.checked_sub(value(before)?);
            sum.filter(|sum| !sum.is_sign_negative())
        })
    }

    fn at(&self, names: &[&str], when: NaiveDate, of: Period) -> Option<Decimal> {
        names.iter().find_map(|name| {
            let mut values = self.series(name)?.values(of).into_iter();
            values.find(|(end, _)| near(*end, when, 8))?.1
        })
    }

    /// Whether the four quarters up to a day are put together from two ways to count.
    fn is_mixed(&self, names: &[&str], end: NaiveDate) -> bool {
        let mut all = names.iter().filter_map(|name| self.series(name));
        let found = all.find(|series| series.four_quarters(end).is_some());
        found.is_some_and(|series| series.is_mixed(end))
    }

    /// Counts all shares, and what each of them got, as after the splits since they were told.
    /// The first filing after one tells earlier periods with the new number.
    fn count_anew(&mut self) {
        let told = SHARES.iter().filter_map(|name| self.series(name));
        let mut splits: Vec<(NaiveDate, Decimal)> = Vec::new();
        for Change { before, after, .. } in changes(told.map(|series| &series.versions)) {
            let by = split_again(before.1, after.1).filter(|by| *by != Decimal::ONE);
            if let Some(by) = by
                && splits.last().is_none_or(|(at, _)| *at <= before.0)
            {
                splits.push((after.0, by));
            }
        }
        let since = |filed: NaiveDate| {
            let mut later = splits.iter().filter(|(at, _)| *at > filed);
            later.try_fold(Decimal::ONE, |all, (_, by)| all.checked_mul(*by))
        };
        let counts = SHARES.iter().map(|name| (name, true));
        for (name, is_count) in counts.chain(PER_SHARE.iter().map(|name| (name, false))) {
            let Some(series) = self.series.get_mut(*name) else {
                continue;
            };
            for (span, versions) in std::mem::take(&mut series.versions) {
                let Some((filed, value)) = versions.last() else {
                    continue;
                };
                let value = since(*filed).and_then(|by| match is_count {
                    true => value.checked_mul(by),
                    false => value.checked_div(by),
                });
                series.flows.extend(value.map(|value| (span, value)));
            }
            series.turns.clear();
        }
    }

    fn level(&self, name: &str, when: NaiveDate) -> Option<Decimal> {
        self.series(name)?.levels.get(&when).copied()
    }

    fn equity(&self, when: NaiveDate) -> Option<Decimal> {
        let level = |name| self.level(name, when);
        level("StockholdersEquity").or_else(|| {
            // Without other owners there is only one line.
            let whole =
                level("StockholdersEquityIncludingPortionAttributableToNoncontrollingInterest")?;
            whole.checked_sub(level("MinorityInterest").unwrap_or_default())
        })
    }

    /// What there is on a day. What is missing has no note, as those are about now.
    fn balance(&self, when: NaiveDate) -> Balance {
        let level = |name| self.level(name, when);
        let notes = &mut Vec::new();
        Balance {
            assets: level("Assets"),
            liabilities: self.liabilities(when),
            current_assets: level("AssetsCurrent"),
            current_liabilities: level("LiabilitiesCurrent"),
            debt: self.debt(when, notes),
            cash: self.cash(when, notes),
        }
    }

    /// Not everybody has a line for the sum.
    fn liabilities(&self, when: NaiveDate) -> Option<Decimal> {
        let level = |name| self.level(name, when);
        level("Liabilities").or_else(|| {
            let whole =
                level("StockholdersEquityIncludingPortionAttributableToNoncontrollingInterest");
            subtract(
                level("Assets").or_else(|| level("LiabilitiesAndStockholdersEquity")),
                whole.or_else(|| level("StockholdersEquity")),
            )
        })
    }

    /// What the names of a period come to.
    fn figures(
        &self,
        period: String,
        end: NaiveDate,
        get: impl Fn(&[&str]) -> Option<Decimal>,
    ) -> Figures {
        let depreciation = get(DEPRECIATION)
            .or_else(|| {
                add(
                    get(&["Depreciation"]),
                    get(&["AmortizationOfIntangibleAssets"]),
                )
            })
            .or_else(|| get(&["Depreciation"]));
        let revenue = get(REVENUE);
        // Their cost of goods is only a small part of what they spend.
        let is_insurer = get(&["PolicyholderBenefitsAndClaimsIncurredNet"]).is_some();
        let mut figures = Figures {
            period,
            revenue,
            operating_income: get(OPERATING),
            net_income: get(INCOME),
            depreciation,
            operating_cash_flow: get(CASH_FLOW),
            capital_expenditure: get(INVESTED),
            gross_profit: get(GROSS)
                .or_else(|| subtract(revenue, get(COST).filter(|_| !is_insurer))),
            research: get(RESEARCH),
            interest: get(INTEREST),
            taxes: get(TAXES),
            dividends: get(DIVIDENDS),
            dividend_per_share: get(PER_SHARE),
            buybacks: get(BUYBACKS),
            equity: self.equity(end),
            balance: self.balance(end),
            ..Figures::default()
        };
        derive(&mut figures);
        figures
    }

    /// Whether anything with such a name happened in a period that ended on this day.
    fn has_any(&self, end: NaiveDate, is_it: impl Fn(&str) -> bool) -> bool {
        let mut named = self.series.iter().filter(|(name, _)| is_it(name));
        named.any(|(_, s)| {
            let mut ending = s.flows.iter().filter(|(span, _)| span.1 == end);
            ending.any(|(_, value)| !value.is_zero())
        })
    }

    /// The average of the shortest period that ends within so many days around this one.
    fn average(&self, names: &[&str], end: NaiveDate, by: i64) -> Option<Decimal> {
        names.iter().find_map(|name| {
            let flows = self.series(name)?.flows.iter();
            let ending = flows.filter(|(span, v)| near(span.1, end, by) && **v > Decimal::ZERO);
            let shortest = ending.min_by_key(|(span, _)| days(**span));
            shortest.map(|(_, value)| *value)
        })
    }

    /// The number of shares at each of these days, as after the splits since then. Ends
    /// where a jump has no explanation, newest first. With by how much a share has been divided
    /// since then, where that isn't known from a filing.
    fn share_counts(
        &self,
        names: &[&str],
        ends: &[NaiveDate],
    ) -> Vec<(NaiveDate, Decimal, Decimal)> {
        let mut counts: Vec<(NaiveDate, Decimal, Decimal)> = Vec::new();
        let mut known = 0;
        let mut newer: Option<Decimal> = None;
        let mut factor = Decimal::ONE;
        for end in ends.iter().rev() {
            let Some(raw) = self.average(names, *end, 8) else {
                // The change within a quarter is small.
                if let Some((_, value, factor)) = counts.last() {
                    counts.push((*end, *value, *factor));
                }
                continue;
            };
            let by = newer.map_or(Some(Decimal::ONE), |newer| split(raw, newer));
            let Some(all) = by.and_then(|by| factor.checked_mul(by)) else {
                break;
            };
            (newer, factor) = (Some(raw), all);
            let Some(value) = raw.checked_mul(factor) else {
                break;
            };
            counts.push((*end, value.round(), factor));
            known = counts.len();
        }
        // Nothing is known of what was before.
        counts.truncate(known);
        counts
    }

    /// What is borrowed, by its international names. Bonds have a line of their own.
    fn foreign_debt(&self, when: NaiveDate) -> Option<Decimal> {
        let level = |name: &str| self.level(name, when);
        let sum = |names: &[&str]| {
            let known = names.iter().filter_map(|name| level(name));
            known.reduce(|a, b| a + b)
        };
        let short =
            level("CurrentBorrowingsAndCurrentPortionOfNoncurrentBorrowings").or_else(|| {
                sum(&[
                    "ShorttermBorrowings",
                    "CurrentPortionOfLongtermBorrowings",
                    "CurrentBondsIssuedAndCurrentPortionOfNoncurrentBondsIssued",
                ])
            });
        let long = sum(&[
            "LongtermBorrowings",
            "NoncurrentPortionOfNoncurrentBondsIssued",
        ]);
        let parts = match (short, long) {
            (None, None) => None,
            (short, long) => Some(short.unwrap_or_default() + long.unwrap_or_default()),
        };
        // The largest, as some of these lines hold only a part.
        level("Borrowings").max(parts)
    }

    fn debt(&self, when: NaiveDate, notes: &mut Vec<String>) -> Option<Decimal> {
        let level = |name| self.level(name, when);
        if let Some(debt) = self.foreign_debt(when) {
            return Some(debt);
        }
        let long = level("LongTermDebtNoncurrent")
            .or_else(|| level("LongTermDebtAndCapitalLeaseObligations"));
        let borrowed = level("ShortTermBorrowings").or_else(|| level("CommercialPaper"));
        if let Some(long) = long {
            // This one holds everything that is due within a year.
            if let Some(short) = level("DebtCurrent") {
                return long.checked_add(short);
            }
            let due = level("LongTermDebtCurrent")
                .or_else(|| level("LongTermDebtAndCapitalLeaseObligationsCurrent"));
            if due.is_none() && borrowed.is_none() {
                notes.push(tr!("단기차입금이 확인되지 않아 순차입금에서 제외했습니다.").into());
            }
            let short = due.unwrap_or_default() + borrowed.unwrap_or_default();
            return long.checked_add(short);
        }
        if let Some(all) = level("LongTermDebt").or_else(|| level("DebtInstrumentCarryingAmount")) {
            return all.checked_add(borrowed.unwrap_or_default());
        }
        // Companies without debt have no line for it. That is only certain if the balance
        // sheet has the usual form and nothing else hints at loans.
        let hints = [
            "Debt",
            "Borrowing",
            "NotesPayable",
            "SeniorNotes",
            "ConvertibleNotes",
            "BondsIssued",
        ];
        let hints = |name: &str| {
            let is_asset = ["Securities", "AvailableForSale", "Capacity", "Receivable"];
            hints.iter().any(|w| name.contains(w)) && !is_asset.iter().any(|w| name.contains(w))
        };
        let mut owed = self.series.iter().filter(|(name, _)| hints(name));
        let owes = owed.any(|(_, s)| s.levels.get(&when).is_some_and(|v| !v.is_zero()));
        if owes || level("LiabilitiesCurrent").is_none() || self.read.contains(&when) {
            return None;
        }
        notes.push(tr!("재무상태표에 차입금 항목이 없어 차입금을 0으로 계산했습니다.").into());
        Some(Decimal::ZERO)
    }

    /// With what can be turned into cash within a year.
    fn cash(&self, when: NaiveDate, notes: &mut Vec<String>) -> Option<Decimal> {
        let level = |name| self.level(name, when);
        let invested = INVESTMENTS.iter().find_map(|name| level(name));
        level("CashCashEquivalentsAndShortTermInvestments").or_else(|| {
            let cash = level("CashAndCashEquivalentsAtCarryingValue")?;
            if invested.is_none() && level("AvailableForSaleSecuritiesDebtSecurities").is_some() {
                let note = tr!("단기투자 금액을 따로 확인하지 못해 현금에는 현금성자산만 넣었습니다. 순차입금과 EV가 실제보다 클 수 있습니다.");
                notes.push(note.into());
            }
            cash.checked_add(invested.unwrap_or_default())
        })
    }

    /// What a price was measured against by the last report up to each of these days. Not every
    /// one tells all of it, and then what the one before said still counts.
    fn history(
        &self,
        ends: &[NaiveDate],
        shares: impl Fn(NaiveDate) -> Option<Decimal>,
    ) -> Vec<Basis> {
        /// So long something may be missing.
        const LATEST: i64 = 380;
        #[derive(Default)]
        struct Last(Option<(NaiveDate, Decimal)>);
        impl Last {
            fn or(&mut self, end: NaiveDate, value: Option<Decimal>) -> Option<Decimal> {
                self.0 = value.map(|value| (end, value)).or(self.0);
                let (at, value) = self.0?;
                ((end - at).num_days() <= LATEST).then_some(value)
            }
        }
        let [mut debt, mut cash, mut worn, mut paid] = [(); 4].map(|()| Last::default());
        // The notes are about now.
        let notes = &mut Vec::new();
        let basis = |&end: &NaiveDate| {
            let all = self.figures(String::new(), end, |names| self.four_quarters(names, end));
            let debt = debt.or(end, self.debt(end, notes));
            let cash = cash.or(end, self.cash(end, notes));
            Basis {
                end,
                revenue: all.revenue,
                net_income: all.net_income,
                equity: all.equity,
                shares: shares(end),
                net_debt: subtract(debt, cash),
                ebitda: add(all.operating_income, worn.or(end, all.depreciation)),
                dividends: paid.or(end, self.spent(DIVIDENDS, end, is_dividend)),
            }
        };
        ends.iter().map(basis).collect()
    }

    /// All classes together.
    fn shares(&self, end: NaiveDate) -> Option<Decimal> {
        let recent = |name: &str| {
            let (when, value) = self.series(name)?.levels.last_key_value()?;
            (*when >= end - Duration::days(10)).then_some(*value)
        };
        let average = || self.average(&SHARES[..1], end, 0);
        let told = recent("EntityCommonStockSharesOutstanding");
        // Alibaba has once told a tenth of them.
        let is_slip = |told: &Decimal| {
            average().is_some_and(|average| *told * Decimal::TEN < average * Decimal::new(11, 1))
        };
        told.filter(|told| !is_slip(told)).or_else(average)
    }
}

/// The names that a number from the pages of a company may go by.
fn names(what: What) -> &'static [&'static str] {
    match what {
        What::Revenue => REVENUE,
        What::Cost => COST,
        What::Gross => GROSS,
        What::Research => RESEARCH,
        What::Operating => OPERATING,
        What::Taxes => TAXES,
        What::Income => &INCOME[..2],
        What::Whole => &["ProfitLoss", "NetIncomeLoss"],
        What::Shares => SHARES,
        What::Depreciation => DEPRECIATION,
        What::Worn => &["Depreciation"],
        What::Amortized => &["AmortizationOfIntangibleAssets"],
        What::CashFlow => CASH_FLOW,
        What::Invested => INVESTED,
        What::Dividends => DIVIDENDS,
        What::Buybacks => BUYBACKS,
        What::Cash => &["CashAndCashEquivalentsAtCarryingValue"],
        What::Investments => INVESTMENTS,
        What::CurrentAssets => &["AssetsCurrent"],
        What::Assets => &["Assets"],
        What::CurrentLiabilities => &["LiabilitiesCurrent"],
        What::Liabilities => &["Liabilities"],
        What::Equity => &["StockholdersEquity"],
    }
}

/// How many times larger or smaller sales and income may be than in the last year.
const WIDEST: Decimal = Decimal::from_parts(6, 0, 0, false, 0);

/// Nothing changes by so much when it is told again, so the unit was wrong.
const SLIP: Decimal = Decimal::from_parts(500, 0, 0, false, 0);

/// What numbers may be counted in.
const UNITS: [Decimal; 3] = [
    Decimal::ONE,
    Decimal::from_parts(1_000, 0, 0, false, 0),
    Decimal::from_parts(1_000_000, 0, 0, false, 0),
];

/// Whether two numbers are of the same size.
fn is_like(value: Decimal, expected: Decimal, by: Decimal) -> bool {
    let (value, expected) = (value.abs(), expected.abs());
    value < expected.saturating_mul(by) && value.saturating_mul(by) > expected
}

impl Book {
    /// How a figure was called in the last business year, and what it was.
    fn expected(&self, what: What, year: NaiveDate) -> Option<(&'static str, Decimal)> {
        names(what).iter().find_map(|name| {
            let series = self.series(name)?;
            let value = if what.is_level() {
                series.levels.get(&year).copied()
            } else {
                series.years().get(&year).copied()
            };
            Some((*name, value?))
        })
    }

    /// Adds what a company told on its pages. `year` is the last day of the last business year
    /// that the SEC has numbers of. They show what to expect, as a table may be about
    /// a part of the company, and a heading may have been misread.
    fn tell(&mut self, told: &[Told], year: NaiveDate) {
        let sales: Vec<&Told> = told.iter().filter(|t| t.what == What::Revenue).collect();
        // Each quarter ends some months after the year did.
        let is_quarter_end = |end: NaiveDate| {
            let end = end + Duration::days(8);
            let months = (end.year() - year.year()) * 12 + end.month() as i32;
            let months = (months - (year + Duration::days(8)).month() as i32).rem_euclid(12);
            months % 3 == 0 && end.day() <= 17
        };
        // The same sales twice belong to the longer period, and else to the one told first.
        let is_repeated = |i: usize, t: &Told| {
            let mut others = sales.iter().enumerate();
            others.any(|(j, other)| {
                let is_better = other.months > t.months || (other.months == t.months && j < i);
                other.value == t.value && is_better
            })
        };
        // Novartis calls its sales by a name of its own.
        let anchors = [What::Revenue, What::Operating, What::Income, What::Whole];
        let anchors = anchors.map(|what| (what, self.expected(what, year)));
        let is_expected = |t: &Told, unit: Decimal| {
            let of_year = anchors.iter().find(|(what, _)| *what == t.what);
            let of_year = of_year.and_then(|(_, of_year)| of_year.as_ref());
            let of_year = of_year.zip(t.months).map(|((_, value), months)| {
                let months = Decimal::from(months) / Decimal::from(12);
                *value * months
            });
            let value = t.value.checked_mul(unit);
            let both = value.zip(of_year);
            both.is_some_and(|(value, of_year)| is_like(value, of_year, WIDEST))
        };
        // Some say in which unit they count where nobody looks for it.
        let mut bare = told.iter().filter(|t| t.is_bare);
        let bare = bare.find_map(|t| UNITS.into_iter().find(|unit| is_expected(t, *unit)));
        let unit = |t: &Told| if t.is_bare { bare } else { Some(Decimal::ONE) };
        let of_period = |what: What, months: Option<u32>, end: NaiveDate| {
            let mut told = told.iter();
            told.find(|t| (t.what, t.months, t.end) == (what, months, end))
        };
        // The periods that hold together.
        let sound = sales.iter().enumerate().filter(|(i, sale)| {
            let known = anchors.iter().filter(|(_, of_year)| of_year.is_some());
            let mut known = known.filter_map(|(what, _)| of_period(*what, sale.months, sale.end));
            let is_sound = known
                .next()
                .is_some_and(|anchor| unit(anchor).is_some_and(|unit| is_expected(anchor, unit)));
            is_sound && is_quarter_end(sale.end) && !is_repeated(*i, sale)
        });
        let periods: Vec<_> = sound.map(|(_, sale)| (sale.months, sale.end)).collect();
        if periods.is_empty() {
            return;
        }
        let mut counted = Vec::new();
        for t in told {
            let of_year = self.expected(t.what, year);
            let is_sound = if t.what.is_level() {
                is_quarter_end(t.end)
            } else {
                periods.contains(&(t.months, t.end))
            };
            if !is_sound {
                continue;
            }
            let value = if t.what == What::Shares {
                // The line may be about earnings per share.
                let mut all = UNITS.iter().filter_map(|unit| t.value.checked_mul(*unit));
                let near = Decimal::new(14, 1);
                let value = all.find(|v| of_year.is_some_and(|(_, y)| is_like(*v, y, near)));
                let value = value.filter(|_| !counted.contains(&(t.months, t.end)));
                if value.is_some() {
                    counted.push((t.months, t.end));
                }
                value
            } else {
                unit(t).and_then(|unit| t.value.checked_mul(unit))
            };
            // Without other costs next to them nothing tells that a minus means paid taxes.
            let value = value.map(|value| {
                let of = |what| of_period(what, t.months, t.end).map(|t| t.value);
                let is_less = of(What::Whole) < of(What::Operating) && of(What::Whole).is_some();
                if t.what == What::Taxes && is_less && value.is_sign_negative() {
                    -value
                } else {
                    value
                }
            });
            let Some(value) = value else { continue };
            let name = of_year.map_or(names(t.what)[0], |(name, _)| name);
            let series = self.series.entry(name.to_owned()).or_default();
            let Some(start) = t.start() else {
                if let Entry::Vacant(entry) = series.levels.entry(t.end) {
                    entry.insert(value);
                    self.read.insert(t.end);
                }
                continue;
            };
            let mut known = series.flows.keys();
            if known.any(|(from, to)| near(*from, start, 8) && near(*to, t.end, 8)) {
                continue;
            }
            series.flows.insert((start, t.end), value);
            if t.what == What::CashFlow {
                self.read_flows.insert(t.end);
            }
            // A year that is over, before its annual report is out.
            let days = (t.end - year).num_days();
            if t.months == Some(12) && days > 300 && near(t.end, year + Duration::days(365), 10) {
                series.year_ends.insert(t.end);
            }
        }
    }
}

/// Quarters for five years of prices, and the one before.
const PAST: usize = 22;

#[derive(Clone, Copy)]
enum Period {
    Year,
    Quarter,
}

/// In the currency that the company reports in, which comes with them.
///
/// `pages` is what the company told in between, newest first, where the SEC has no numbers.
pub fn statements(
    facts: Facts,
    symbol: &Symbol,
    pages: &[Vec<Told>],
) -> Result<(Statements, String), String> {
    let standard = facts.standard();
    let mut facts = facts.facts;
    let Some(known) = standard.and_then(|name| facts.remove(name)) else {
        return Err(tr!(
            "SEC에 숫자로 정리된 재무제표가 없어 지표를 계산하지 못합니다. 공시는 볼 수 있습니다."
        )
        .into());
    };
    let unit = currency(&known).ok_or(tr!("공시에서 금액을 찾지 못했습니다."))?;
    let dei = facts.remove("dei").unwrap_or_default();
    let all = known.into_iter().chain(dei);
    let all = all.filter_map(|(name, mut concept)| {
        let units = &mut concept.units;
        let each = || {
            let is_dividend = PER_SHARE.contains(&name.as_str()) || ABROAD.contains(&name.as_str());
            is_dividend.then(|| format!("{unit}/shares"))
        };
        let facts = units
            .remove(&unit)
            .or_else(|| units.remove("shares"))
            .or_else(|| units.remove(&each()?))?;
        Some((name, Series::new(&facts)))
    });
    let mut book = Book {
        series: all.collect(),
        ..Book::default()
    };
    if standard == Some(INTERNATIONAL) {
        // A company may use one name this year and another one the next.
        for (name, american) in ALIASES {
            if let Some(series) = book.series.remove(*name) {
                book.series
                    .entry((*american).to_owned())
                    .or_default()
                    .fill(&series);
            }
        }
    }
    book.count_anew();

    let last_end = |book: &Book| {
        let ends = INCOME
            .iter()
            .filter_map(|name| book.series(name)?.last_end());
        ends.max()
            .ok_or(tr!("공시에서 손익계산서를 찾지 못했습니다."))
    };
    // The last day that the SEC has numbers of.
    let collected = last_end(&book)?;
    let years = INCOME
        .iter()
        .filter_map(|name| book.series(name)?.years().into_keys().last());
    if let Some(year) = years.max() {
        for page in pages {
            book.tell(page, year);
        }
    }
    let end = last_end(&book)?;
    let is_told = end > collected + Duration::days(8);
    let mut notes = Vec::new();

    let last = |names: &[&str]| book.four_quarters(names, end);
    let mut latest = book.figures(tr!("최근 4분기").into(), end, last);
    let has_both =
        last(DEPRECIATION).is_some() || last(&["AmortizationOfIntangibleAssets"]).is_some();
    if latest.depreciation.is_some() && !has_both {
        notes.push(
            tr!("무형자산상각비가 따로 공시되지 않아 EBITDA에는 유형자산 감가상각비만 더했습니다.")
                .into(),
        );
    }
    latest.dividends = book.spent(DIVIDENDS, end, is_dividend);
    latest.buybacks = book.spent(BUYBACKS, end, is_buyback);
    let main = [REVENUE, OPERATING, INCOME, CASH_FLOW];
    let worn: &[&[&str]] = match last(DEPRECIATION) {
        Some(_) => &[DEPRECIATION],
        None => &[&["Depreciation"], &["AmortizationOfIntangibleAssets"]],
    };
    let mut told = main.iter().chain(worn);
    if told.any(|names| book.is_mixed(names, end)) {
        notes.push(
            tr!("지난해 실적이 새 기준으로 다시 공시되어, 최근 4분기 합계에 이전 기준의 분기가 섞여 있을 수 있습니다.")
                .into(),
        );
    }
    if is_told {
        // A page tells less than a report. What it leaves out is taken from the report, if it
        // is only set against the price.
        let before = book.figures(String::new(), collected, |names| {
            book.four_quarters(names, collected)
        });
        let (paid, bought) = (
            book.spent(DIVIDENDS, collected, is_dividend),
            book.spent(BUYBACKS, collected, is_buyback),
        );
        let mut older = Vec::new();
        let mut take =
            |name: &'static str, value: &mut Option<Decimal>, before: Option<Decimal>| {
                if value.is_none() && before.is_some() {
                    *value = before;
                    // Who has paid nothing will hardly have begun to.
                    older.extend(before.filter(|v| !v.is_zero()).map(|_| name));
                }
            };
        take(
            tr!("감가상각비" as filing),
            &mut latest.depreciation,
            before.depreciation,
        );
        if latest.operating_cash_flow.is_none() || latest.capital_expenditure.is_none() {
            latest.operating_cash_flow = None;
            latest.capital_expenditure = None;
            take(
                tr!("현금흐름"),
                &mut latest.operating_cash_flow,
                before.operating_cash_flow,
            );
            latest.capital_expenditure = before.capital_expenditure;
        }
        take(tr!("배당" as event), &mut latest.dividends, paid);
        take(tr!("자사주 매입" as event), &mut latest.buybacks, bought);
        if !older.is_empty() {
            let day = collected.format(tr!("%Y년 %-m월"));
            notes.push(trf!(
                "{}은 분기 자료에 없어 {day}까지의 1년을 기준으로 했습니다.",
                older.join(", ")
            ));
        }
        derive(&mut latest);
    }
    if latest.operating_income.is_none() {
        notes.push(NO_OPERATING_INCOME.into());
    } else if latest.depreciation.is_none() {
        notes.push(UNKNOWN_EBITDA.into());
    }

    let ends = |of: Period, count: usize| {
        let mut ends = Vec::<NaiveDate>::new();
        for series in INCOME.iter().filter_map(|name| book.series(name)) {
            for end in series.values(of).into_keys() {
                if !ends.iter().any(|known| near(*known, end, 8)) {
                    ends.push(end);
                }
            }
        }
        ends.sort();
        ends.split_off(ends.len().saturating_sub(count))
    };
    let years = ends(Period::Year, 6);
    let mut past = ends(Period::Quarter, PAST);
    // Without one in between, the others would look as if they followed each other.
    let apart = |pair: &[NaiveDate]| (pair[1] - pair[0]).num_days() > 110;
    let first = past.windows(2).rposition(apart).map_or(0, |i| i + 1);
    let mut quarters = past[first.max(past.len().saturating_sub(8))..].to_vec();
    // Companies from abroad mostly file a year only. Old quarters say nothing about now.
    if past
        .last()
        .is_none_or(|last| *last + Duration::days(300) < end)
    {
        if years.iter().any(|year| near(*year, end, 8)) {
            latest.period = end.format("%Y.%m").to_string();
            notes.push(
                tr!("SEC에 낸 문서에서 분기 손익을 찾지 못해 마지막 사업연도를 기준으로 계산했습니다.")
                    .into(),
            );
        } else {
            latest.period = tr!("최근 1년").into();
            notes.push(tr!("분기 손익이 없어 반기 실적으로 최근 1년을 계산했습니다.").into());
        }
        past.clone_from(&years);
        quarters.clear();
    }
    let mut all: Vec<NaiveDate> = years.iter().chain(&past).copied().collect();
    all.sort();
    all.dedup_by(|a, b| near(*a, *b, 8));
    let is_two_priced = matches!(symbol.as_str(), "BRK.B" | "BRK.A");
    // Of two kinds of shares nobody says which one is counted.
    let counts_of = |names: &[&str]| match is_two_priced {
        true => Vec::new(),
        false => book.share_counts(names, &all),
    };
    let (counts, issued) = (counts_of(SHARES), counts_of(ISSUED));
    let count_in = |counts: &[(NaiveDate, Decimal, Decimal)], end: NaiveDate| {
        let found = counts.iter().find(|(at, ..)| near(*at, end, 8));
        found.map(|(_, n, _)| *n)
    };
    let count = |end: NaiveDate| count_in(&counts, end);
    // Without knowing of every split since then it can't be compared with now.
    let each = |end: NaiveDate, told: Option<Decimal>, paid: Option<Decimal>| {
        let split = counts.iter().find(|(at, ..)| near(*at, end, 8));
        let told = told.or(paid.filter(Decimal::is_zero))?;
        Some(told.checked_div(split?.2)?.round_dp(6).normalize())
    };
    let mut history = book.history(&past, |end| count_in(&issued, end));
    // Without the number of shares an earlier price says nothing about the whole company.
    if let Some((first, ..)) = issued.last() {
        history.retain(|basis| basis.end >= *first - Duration::days(8));
    }
    latest.shares = count(end);
    let paid = |end| book.spent(PER_SHARE, end, is_dividend);
    latest.dividend_per_share = match paid(end) {
        None if is_told => each(collected, paid(collected), latest.dividends),
        told => each(end, told, latest.dividends),
    };
    let of_period = |of: Period| {
        let (book, count, each) = (&book, &count, &each);
        move |end: NaiveDate| {
            let period = end.format("%Y.%m").to_string();
            let mut figures = book.figures(period, end, |names| book.at(names, end, of));
            figures.shares = count(end);
            figures.dividend_per_share = each(end, figures.dividend_per_share, figures.dividends);
            figures
        }
    };
    // The press learns of sales before anybody counts what there is.
    let counted = if is_told && book.equity(end).is_none() {
        let days = book.series("StockholdersEquity").into_iter();
        let mut days = days.flat_map(|series| series.levels.keys().rev());
        days.find(|day| **day < end).copied().unwrap_or(end)
    } else {
        end
    };
    let level = |name| book.level(name, counted);
    let assets = level("Assets");
    let liabilities = book.liabilities(counted);
    let cash = book.cash(counted, &mut notes);
    let debt = if is_told {
        // The lines of a page have too many names to tell what is missing.
        let debt = book.debt(collected, &mut notes);
        if debt.is_some() {
            let day = collected.format(tr!("%Y년 %-m월"));
            notes.push(trf!("차입금은 {day} 말 기준입니다."));
        }
        debt
    } else {
        book.debt(end, &mut notes)
    };
    if is_two_priced {
        notes.push(TWO_CLASSES.into());
    }
    let statements = Statements {
        currency: Currency::Usd,
        latest,
        years: years.into_iter().map(of_period(Period::Year)).collect(),
        quarters: quarters
            .into_iter()
            .map(of_period(Period::Quarter))
            .collect(),
        history,
        equity: book.equity(counted),
        assets,
        liabilities,
        current_assets: level("AssetsCurrent"),
        current_liabilities: level("LiabilitiesCurrent"),
        debt,
        cash,
        splits: Vec::new(),
        shares: if is_two_priced {
            None
        } else {
            book.shares(end)
                .or_else(|| count(end))
                .or_else(|| book.shares(collected))
        },
        source: "SEC EDGAR".into(),
        as_of: Some(end),
        notes,
        is_behind: false,
        is_depositary: false,
    };
    Ok((statements, unit))
}

#[derive(Deserialize)]
pub struct Submissions {
    /// Empty for some companies that have one.
    #[serde(default)]
    tickers: Vec<Option<String>>,
    filings: Recent,
}

impl Submissions {
    pub fn is_of(&self, symbol: &Symbol) -> bool {
        let mut tickers = self.tickers.iter().flatten();
        self.tickers.is_empty() || tickers.any(|t| plain(t) == plain(symbol.as_str()))
    }

    /// Whether the company goes on from that one, like a holding company that was put on top.
    /// The old one isn't traded any more, and both have signed some papers.
    pub fn follows(&self, before: &Submissions, today: NaiveDate) -> bool {
        let first = self.filings.recent.filing_date.iter().min();
        let first: Option<NaiveDate> = first.and_then(|day| day.parse().ok());
        // After some years the new one has a history of its own.
        let is_young = first.is_some_and(|day| (today - day).num_days() < 5 * 366);
        let papers: HashSet<&String> = self.filings.recent.accession_number.iter().collect();
        let mut others = before.filings.recent.accession_number.iter();
        is_young && before.tickers.is_empty() && others.any(|number| papers.contains(number))
    }

    /// The latest annual and quarterly reports, newest first.
    pub fn reports(&self, cik: u32) -> Vec<Report> {
        let all = &self.filings.recent;
        let report = |(i, form): (usize, &String)| {
            let is_periodic = matches!(form.as_str(), "10-K" | "10-Q" | "20-F" | "40-F");
            if !is_periodic || *all.is_inline_xbrl.get(i)? != 1 {
                return None;
            }
            // `c-20260930.htm` comes with `c-20260930_htm.xml`.
            let name = all.primary_document.get(i)?.strip_suffix(".htm")?;
            let file = format!("{name}_htm.xml");
            Some(Report {
                form: form.clone(),
                end: all.report_date.get(i)?.parse().ok()?,
                filed: all.filing_date.get(i)?.parse().ok()?,
                url: address(cik, all.accession_number.get(i)?, &file),
            })
        };
        let all = all.form.iter().enumerate();
        all.filter_map(report).take(2 * LATE).collect()
    }

    /// What a company from abroad filed in the last months that is long enough for the figures
    /// of a quarter, those first that say which period they are about.
    pub fn releases(&self, cik: u32, today: NaiveDate) -> Vec<Release> {
        /// A letter and a page, without any pictures or tables.
        const SHORT: u64 = 150_000;
        let all = &self.filings.recent;
        let release = |(i, form): (usize, &String)| {
            if form != "6-K" || all.size.get(i).is_some_and(|size| *size < SHORT) {
                return None;
            }
            let filed: NaiveDate = all.filing_date.get(i)?.parse().ok()?;
            if (today - filed).num_days() > 480 {
                return None;
            }
            let about: Option<NaiveDate> = all.report_date.get(i).and_then(|d| d.parse().ok());
            let is_period = about.is_some_and(|day| (filed - day).num_days() > 8);
            let number = all.accession_number.get(i)?;
            let release = Release {
                number: number.clone(),
                filed,
                folder: address(cik, number, "").trim_end_matches('/').to_owned(),
            };
            Some((!is_period, release))
        };
        let all = all.form.iter().enumerate();
        let mut all: Vec<_> = all.filter_map(release).collect();
        all.sort_by_key(|(is_unsure, _)| *is_unsure);
        all.into_iter().map(|(_, release)| release).collect()
    }
}

/// Something that a company from abroad told.
#[derive(Clone, Debug)]
pub struct Release {
    pub number: String,
    pub filed: NaiveDate,
    /// The address of what belongs to it.
    pub folder: String,
}

#[derive(Deserialize)]
struct Recent {
    recent: Columns,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Columns {
    accession_number: Vec<String>,
    filing_date: Vec<String>,
    form: Vec<String>,
    #[serde(default)]
    items: Vec<String>,
    #[serde(default)]
    primary_document: Vec<String>,
    #[serde(default)]
    report_date: Vec<String>,
    #[serde(default)]
    size: Vec<u64>,
    #[serde(default, rename = "isInlineXBRL")]
    is_inline_xbrl: Vec<u8>,
}

fn address(cik: u32, number: &str, file: &str) -> String {
    let folder = number.replace('-', "");
    format!("https://www.sec.gov/Archives/edgar/data/{cik}/{folder}/{file}")
}

/// Newest first.
pub fn filings(submissions: Submissions, symbol: &Symbol, cik: u32) -> Vec<Filing> {
    let all = submissions.filings.recent;
    let text = |column: &Vec<String>, i: usize| column.get(i).cloned().unwrap_or_default();
    let mut filings = Vec::new();
    let (mut insiders, mut prospectuses) = (0, 0);
    for (i, form) in all.form.iter().enumerate() {
        let (Some(number), Some(date)) = (all.accession_number.get(i), all.filing_date.get(i))
        else {
            continue;
        };
        let Ok(date) = date.parse() else { continue };
        let (kind, title, is_critical) = match form.trim_end_matches("/A") {
            "6-K" => abroad(&text(&all.primary_document, i)),
            _ => describe(form, &text(&all.items, i)),
        };
        // Managers sell a few shares all the time. They would push out everything else.
        if kind == FilingKind::Ownership {
            insiders += 1;
            if insiders > 10 {
                continue;
            }
        }
        // Banks sell dozens of notes a day, each with a document of its own.
        if form.starts_with("424B") || form == "FWP" {
            prospectuses += 1;
            if prospectuses > 5 {
                continue;
            }
        }
        let document = text(&all.primary_document, i);
        filings.push(Filing {
            id: number.clone(),
            symbol: symbol.clone(),
            title,
            kind,
            date,
            source: "SEC".into(),
            submitter: None,
            form: Some(form.clone()),
            url: Some(address(cik, number, &document)),
            is_critical,
            origin: Origin::Live,
        });
        if filings.len() == 80 {
            break;
        }
    }
    filings
}

/// What a company from abroad tells in between. There are no numbers of items, but some say
/// it with the name of the file.
fn abroad(file: &str) -> (FilingKind, String, bool) {
    use FilingKind::*;
    const NAMES: &[(&[&str], FilingKind, Phrase)] = &[
        (&["quarterly", "interim"], Earnings, phrase!("분기 실적")),
        (&["annual"], Periodic, phrase!("연간 실적과 보고서")),
        (&["revenue"], Earnings, phrase!("월 매출")),
        (&["earning", "result"], Earnings, phrase!("실적 발표")),
        (&["dividend"], Dividend, phrase!("배당" as event)),
        (
            &["buyback", "repurchase"],
            Capital,
            phrase!("자사주 매입" as event),
        ),
        (&["agm", "egm"], Other, phrase!("주주총회")),
        (&["board"], Material, phrase!("이사회 결의")),
    ];
    let file = file.to_lowercase();
    let mut names = NAMES.iter();
    let found = names.find(|(words, ..)| words.iter().any(|word| file.contains(word)));
    match found {
        Some((_, kind, title)) => (*kind, (*title).into(), false),
        None => (Material, tr!("해외기업 수시 보고").into(), false),
    }
}

/// What a form is about, in plain words.
fn describe(form: &str, items: &str) -> (FilingKind, String, bool) {
    use FilingKind::*;
    let base = form.trim_end_matches("/A");
    let (kind, title, is_critical) = match base {
        "10-K" | "20-F" | "40-F" => (Periodic, tr!("연간 보고서"), false),
        "10-Q" => (Periodic, tr!("분기 보고서"), false),
        "NT 10-K" | "NT 10-Q" | "NT 20-F" => (Periodic, tr!("정기보고서 제출 지연 통지"), true),
        "8-K" => return event(form, items),
        "3" | "4" | "5" => (Ownership, tr!("임원·주요주주 지분 변동"), false),
        "144" => (Ownership, tr!("임원·주요주주 매도 예정"), false),
        "SC 13D" | "SCHEDULE 13D" => (Ownership, tr!("5% 이상 보유 (경영 참여)"), false),
        "SC 13G" | "SCHEDULE 13G" | "13F-HR" => (Ownership, tr!("5% 이상 보유 (단순 투자)"), false),
        "S-1" | "S-3" | "S-3ASR" | "F-1" | "F-3" => (Capital, tr!("증권 발행 등록"), true),
        "424B2" | "424B3" | "424B4" | "424B5" | "424B7" | "FWP" => {
            (Capital, tr!("증권 발행 조건"), false)
        }
        "S-8" => (Capital, tr!("임직원 주식보상용 등록"), false),
        "S-8 POS" => (Capital, tr!("임직원 주식보상용 등록 변경"), false),
        "POS AM" | "POSASR" => (Capital, tr!("증권 발행 등록 변경"), false),
        "F-6" | "F-6EF" | "F-6 POS" => (Capital, tr!("ADR 발행 등록"), false),
        "SD" => (Other, tr!("분쟁광물·자원 지급 보고서"), false),
        "11-K" => (Periodic, tr!("임직원 저축제도 연간 보고서"), false),
        "CORRESP" | "UPLOAD" => (Other, tr!("SEC와 주고받은 서신"), false),
        "EFFECT" => (Notice, tr!("증권 등록 효력 발생"), false),
        "CERT" => (Notice, tr!("상장 승인 확인"), false),
        "S-4" | "425" => (Material, tr!("합병·교환 관련 서류"), true),
        "25" | "25-NSE" | "15-12B" | "15-12G" => (Notice, tr!("상장 폐지 또는 등록 말소"), true),
        "DEF 14A" | "DEFA14A" | "PRE 14A" => (Other, tr!("주주총회 안내"), false),
        "ARS" => (Periodic, tr!("주주용 연차 보고서"), false),
        _ => {
            return (Other, trf!("기타 서류 ({form})"), false);
        }
    };
    let correction = if form.ends_with("/A") {
        tr!(" 정정")
    } else {
        ""
    };
    (kind, format!("{title}{correction}"), is_critical)
}

/// The numbers of what happened, the weightiest first.
const EVENTS: &[(&str, Phrase, FilingKind, bool)] = &[
    (
        "1.03",
        phrase!("파산 또는 법정관리"),
        FilingKind::Material,
        true,
    ),
    (
        "3.01",
        phrase!("상장 유지 요건 미달 통지",),
        FilingKind::Notice,
        true,
    ),
    (
        "4.02",
        phrase!("과거 재무제표 신뢰 불가",),
        FilingKind::Material,
        true,
    ),
    (
        "2.04",
        phrase!("채무 조기상환 사유 발생",),
        FilingKind::Material,
        true,
    ),
    (
        "1.05",
        phrase!("중대한 사이버 보안 사고"),
        FilingKind::Material,
        true,
    ),
    ("5.01", phrase!("경영권 변동"), FilingKind::Material, true),
    (
        "2.06",
        phrase!("중대한 자산 손상"),
        FilingKind::Material,
        true,
    ),
    ("2.02", phrase!("실적 발표"), FilingKind::Earnings, false),
    (
        "2.01",
        phrase!("인수 또는 매각 완료"),
        FilingKind::Material,
        false,
    ),
    (
        "3.02",
        phrase!("미등록 지분증권 발행"),
        FilingKind::Capital,
        true,
    ),
    (
        "1.01",
        phrase!("중요 계약 체결"),
        FilingKind::Material,
        false,
    ),
    (
        "1.02",
        phrase!("중요 계약 해지"),
        FilingKind::Material,
        false,
    ),
    (
        "2.03",
        phrase!("대규모 채무 발생"),
        FilingKind::Capital,
        false,
    ),
    ("2.05", phrase!("구조조정"), FilingKind::Material, false),
    ("4.01", phrase!("감사인 변경"), FilingKind::Material, true),
    ("5.02", phrase!("임원 선임·퇴임"), FilingKind::Other, false),
    (
        "5.07",
        phrase!("주주총회 표결 결과"),
        FilingKind::Other,
        false,
    ),
    ("5.03", phrase!("정관 변경"), FilingKind::Other, false),
    ("7.01", phrase!("공정공시"), FilingKind::Material, false),
    (
        "8.01",
        phrase!("기타 주요 사항"),
        FilingKind::Material,
        false,
    ),
];

fn event(form: &str, items: &str) -> (FilingKind, String, bool) {
    let items: Vec<&str> = items.split(',').map(str::trim).collect();
    let mut found = EVENTS.iter().filter(|(number, ..)| items.contains(number));
    let Some((_, title, kind, is_critical)) = found.next() else {
        return (FilingKind::Material, tr!("수시 보고").into(), false);
    };
    let mut title = title.to_string();
    if let Some((_, second, ..)) = found.next() {
        title = format!("{title}, {second}");
    }
    if form.ends_with("/A") {
        title.push_str(tr!(" 정정"));
    }
    (*kind, title, *is_critical)
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;
    use serde_json::json;

    use super::*;

    #[test]
    fn forms_are_named_in_english() {
        vs_core::speak_here(vs_core::Language::English);
        let forms = [
            "10-K", "10-Q/A", "NT 10-K", "4", "144", "SC 13D", "SC 13G", "S-3", "424B5", "S-8",
            "S-8 POS", "POS AM", "F-6", "SD", "11-K", "CORRESP", "EFFECT", "CERT", "S-4", "25",
            "DEF 14A", "ARS", "X-1",
        ];
        for form in forms {
            let title = describe(form, "").1;
            assert!(title.is_ascii(), "{title}");
        }
        assert_eq!(describe("10-Q/A", "").1, "Quarterly report (amended)");
        let (_, title, _) = describe("8-K", "9.01,5.02,2.02");
        assert_eq!(title, "Earnings release, Executive change");
        assert_eq!(describe("8-K/A", "9.01").1, "Current report");
        assert_eq!(abroad("quarterlyresults.htm").1, "Quarterly results");
        assert!(EVENTS.iter().all(|(_, title, ..)| title.is_ascii()));
    }

    fn flow(start: &str, end: &str, val: i64) -> serde_json::Value {
        let form = if end.ends_with("12-31") {
            "10-K"
        } else {
            "10-Q"
        };
        json!({ "start": start, "end": end, "val": val, "filed": end, "form": form })
    }

    fn facts(concepts: serde_json::Value) -> Facts {
        serde_json::from_value(json!({ "facts": { "us-gaap": concepts } })).unwrap()
    }

    fn usd(facts: Vec<serde_json::Value>) -> serde_json::Value {
        json!({ "units": { "USD": facts } })
    }

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    /// The day of a filing, and what it told.
    type Filed<'a> = (&'a str, &'a [(&'a str, &'a str, i64)]);

    fn filed(filings: &[Filed]) -> Vec<serde_json::Value> {
        let all = filings.iter().flat_map(|(filed, flows)| {
            flows.iter().map(move |(start, end, val)| {
                let is_annual = is_year((day(start), day(end)));
                let form = if is_annual { "10-K" } else { "10-Q" };
                json!({ "start": start, "end": end, "val": val, "filed": filed, "form": form })
            })
        });
        all.collect()
    }

    fn series(filings: &[Filed]) -> Series {
        let facts: Vec<Fact> = serde_json::from_value(filed(filings).into()).unwrap();
        Series::new(&facts)
    }

    /// Without the currency, which is the dollar in most tests.
    fn statements(facts: Facts, symbol: &Symbol) -> Result<Statements, String> {
        super::statements(facts, symbol, &[]).map(|(statements, _)| statements)
    }

    #[test]
    fn companies_from_abroad_report_in_their_currency_and_by_other_names() {
        let year = |start: i32, val: i64| {
            json!({ "start": format!("{start}-01-01"), "end": format!("{start}-12-31"),
                "val": val, "form": "20-F", "filed": format!("{}-02-20", start + 1) })
        };
        let money = |values: [i64; 2]| {
            json!({ "units": {
                "TWD": [year(2024, values[0]), year(2025, values[1])],
                "USD": [year(2025, values[1] / 30)],
            } })
        };
        let level = |val: i64| {
            json!({ "units": { "TWD": [
                { "end": "2025-12-31", "val": val, "form": "20-F" }
            ] } })
        };
        let facts: Facts = serde_json::from_value(json!({ "facts": {
            // From before it changed to the other collection.
            "us-gaap": { "NetIncomeLoss": { "units": { "USD": [year(2012, 7)] } } },
            "ifrs-full": {
                "Revenue": { "units": { "TWD": [year(2024, 2000)] } },
                "RevenueFromContractsWithCustomers": money([1900, 3000]),
                "ProfitLossAttributableToOwnersOfParent": money([600, 900]),
                "ProfitLoss": money([610, 920]),
                "ProfitLossFromOperatingActivities": money([800, 1200]),
                "DepreciationExpense": money([300, 360]),
                "EquityAttributableToOwnersOfParent": level(5000),
                "LongtermBorrowings": level(40),
                "NoncurrentPortionOfNoncurrentBondsIssued": level(500),
                "CurrentPortionOfLongtermBorrowings": level(60),
            },
        } }))
        .unwrap();
        let (s, currency) = super::statements(facts, &Symbol::new("TSM"), &[]).unwrap();
        assert_eq!(currency, "TWD");
        assert_eq!(s.latest.period, "2025.12");
        assert_eq!(s.latest.net_income, Some(dec!(900)));
        assert_eq!(s.latest.revenue, Some(dec!(3000)));
        assert_eq!(s.years[0].revenue, Some(dec!(2000)));
        assert_eq!(s.latest.ebitda, Some(dec!(1560)));
        assert_eq!(s.equity, Some(dec!(5000)));
        assert_eq!(s.debt, Some(dec!(600)));
        // Each year has its own, and nothing is made up for the one that tells none.
        let debts: Vec<_> = s.years.iter().map(|year| year.balance.debt).collect();
        assert_eq!(debts, [None, Some(dec!(600))]);
        assert!(s.quarters.is_empty());
    }

    fn told(what: What, months: u32, end: &str, value: i64) -> Told {
        Told {
            what,
            months: (months > 0).then_some(months),
            end: end.parse().unwrap(),
            value: value.into(),
            is_bare: false,
        }
    }

    /// A company that tells the SEC the numbers of 2025, and the rest only on its pages.
    fn from_abroad(pages: &[Vec<Told>]) -> Statements {
        let year = |val: i64| {
            json!({ "units": { "EUR": [
                { "start": "2025-01-01", "end": "2025-12-31", "val": val, "form": "20-F" }
            ] } })
        };
        let facts: Facts = serde_json::from_value(json!({ "facts": { "ifrs-full": {
            "Revenue": year(4_000_000_000),
            "ProfitLoss": year(800_000_000),
            "ProfitLossFromOperatingActivities": year(1_000_000_000),
            "DepreciationExpense": year(100_000_000),
            "CashFlowsFromUsedInOperatingActivities": year(900_000_000),
            "EquityAttributableToOwnersOfParent": { "units": { "EUR": [
                { "end": "2025-12-31", "val": 5_000_000_000_i64, "form": "20-F" }
            ] } },
        } } }))
        .unwrap();
        super::statements(facts, &Symbol::new("X"), pages)
            .unwrap()
            .0
    }

    #[test]
    fn quarters_come_from_what_a_company_publishes() {
        let quarter = |end: &str, sales: i64, income: i64| {
            [
                told(What::Revenue, 3, end, sales * 1_000_000),
                told(What::Whole, 3, end, income * 1_000_000),
            ]
        };
        let third = [
            quarter("2026-09-27", 1500, 400),
            quarter("2025-09-28", 1000, 200),
        ];
        let mut third = third.concat();
        third.push(told(What::Equity, 0, "2026-09-27", 6_000_000_000));
        third.push(told(What::CurrentLiabilities, 0, "2026-09-27", 900_000_000));
        let second = [
            quarter("2026-06-28", 1300, 300),
            quarter("2025-06-29", 1000, 200),
        ];
        let first = [
            quarter("2026-03-29", 1100, 250),
            quarter("2025-03-30", 900, 150),
        ];
        // The half year below a heading that was misread, and a part of the company.
        let wrong = [
            quarter("2026-08-05", 2400, 550),
            quarter("2024-12-31", 2, 1),
        ];
        let s = from_abroad(&[third, second.concat(), first.concat(), wrong.concat()]);
        let quarters = s
            .quarters
            .iter()
            .map(|q| (q.period.as_str(), q.revenue.unwrap()));
        let quarters: Vec<_> = quarters.map(|(at, v)| (at, v / dec!(1_000_000))).collect();
        assert_eq!(
            quarters,
            [
                ("2025.03", dec!(900)),
                ("2025.06", dec!(1000)),
                ("2025.09", dec!(1000)),
                // What is left of the year.
                ("2025.12", dec!(1100)),
                ("2026.03", dec!(1100)),
                ("2026.06", dec!(1300)),
                ("2026.09", dec!(1500)),
            ]
        );
        assert_eq!(s.as_of, NaiveDate::from_ymd_opt(2026, 9, 27));
        assert_eq!(s.latest.period, "최근 4분기");
        assert_eq!(s.latest.revenue, Some(dec!(5_000_000_000)));
        assert_eq!(s.latest.net_income, Some(dec!(1_200_000_000)));
        assert_eq!(s.equity, Some(dec!(6_000_000_000)));
        // A page without a line that can be read as debt doesn't say that there is none.
        let balance = &s.quarters.last().unwrap().balance;
        assert_eq!(balance.current_liabilities, Some(dec!(900_000_000)));
        assert_eq!(balance.debt, None);
        // The page said nothing about these.
        assert_eq!(s.latest.operating_cash_flow, Some(dec!(900_000_000)));
        assert!(s.notes.iter().any(|n| n.contains("감가상각비, 현금흐름")));
        assert_eq!(s.latest.dividends, Some(Decimal::ZERO));
    }

    #[test]
    fn what_a_quarter_leaves_out_counts_as_before_for_a_year() {
        let level = |end: &str, val: i64| json!({ "end": end, "val": val });
        let usd = |facts| json!({ "units": { "USD": facts } });
        let quarter = |from: &str, to: &str, val| flow(from, to, val);
        let all = [
            ("2024-10-01", "2024-12-31"),
            ("2025-01-01", "2025-03-31"),
            ("2025-04-01", "2025-06-30"),
            ("2025-07-01", "2025-09-30"),
            ("2025-10-01", "2025-12-31"),
        ];
        let each = |val| {
            usd(all
                .iter()
                .map(|(a, b)| quarter(a, b, val))
                .collect::<Vec<_>>())
        };
        let s = statements(
            facts(json!({
                "NetIncomeLoss": each(10),
                "OperatingIncomeLoss": each(20),
                "DepreciationDepletionAndAmortization": usd(vec![
                    quarter("2024-10-01", "2025-09-30", 40)
                ]),
                "PaymentsOfDividends": each(3),
                "LongTermDebtNoncurrent": usd(vec![level("2025-09-30", 500)]),
                "LongTermDebtCurrent": usd(vec![level("2025-09-30", 50)]),
                "CashAndCashEquivalentsAtCarryingValue":
                    usd(vec![level("2025-09-30", 100), level("2025-12-31", 150)]),
            })),
            &Symbol::new("X"),
        )
        .unwrap();
        let [.., before, last] = s.history.as_slice() else {
            panic!("{:?}", s.history);
        };
        assert_eq!(
            (before.net_debt, before.ebitda),
            (Some(dec!(450)), Some(dec!(120)))
        );
        assert_eq!(
            (last.net_debt, last.ebitda),
            (Some(dec!(400)), Some(dec!(120)))
        );
        assert_eq!(last.dividends, Some(dec!(12)));
    }

    #[test]
    fn a_missing_unit_is_found_by_the_last_year() {
        let bare = |what, end: &str, value| Told {
            is_bare: true,
            ..told(what, 3, end, value)
        };
        let s = from_abroad(&[vec![
            bare(What::Revenue, "2026-03-31", 1100),
            bare(What::Whole, "2026-03-31", 250),
            told(What::Operating, 3, "2026-03-31", 300_000_000),
        ]]);
        let quarter = s.quarters.last().unwrap();
        assert_eq!(quarter.revenue, Some(dec!(1_100_000_000)));
        assert_eq!(quarter.net_income, Some(dec!(250_000_000)));
        assert_eq!(quarter.operating_income, Some(dec!(300_000_000)));
    }

    #[test]
    fn a_year_counts_as_soon_as_it_is_announced() {
        let s = from_abroad(&[vec![
            told(What::Revenue, 12, "2026-12-31", 5_200_000_000),
            told(What::Whole, 12, "2026-12-31", 1_300_000_000),
        ]]);
        let years: Vec<_> = s.years.iter().map(|y| y.period.as_str()).collect();
        assert_eq!(years, ["2025.12", "2026.12"]);
        assert_eq!(s.latest.net_income, Some(dec!(1_300_000_000)));
    }

    #[test]
    fn halves_of_a_year_are_enough_for_the_last_twelve_months() {
        let s = from_abroad(&[vec![
            told(What::Revenue, 6, "2026-06-30", 2_300_000_000),
            told(What::Whole, 6, "2026-06-30", 500_000_000),
            told(What::Revenue, 6, "2025-06-30", 1_900_000_000),
            told(What::Whole, 6, "2025-06-30", 300_000_000),
        ]]);
        assert_eq!(s.latest.period, "최근 1년");
        assert_eq!(s.latest.net_income, Some(dec!(1_000_000_000)));
        assert!(s.quarters.is_empty());
    }

    #[test]
    fn releases_about_a_period_are_asked_for_first() {
        let submissions: Submissions = serde_json::from_value(json!({
            "filings": { "recent": {
                "accessionNumber": ["0-26-5", "0-26-4", "0-26-3", "0-26-2", "0-25-1"],
                "filingDate": ["2026-11-20", "2026-11-05", "2026-10-14", "2026-10-02", "2025-01-10"],
                "reportDate": ["2026-11-20", "2026-11-05", "2026-09-27", "2026-09-30", "2024-12-31"],
                "form": ["6-K", "6-K", "6-K", "6-K", "6-K"],
                "size": [900_000, 20_000, 900_000, 900_000, 900_000],
            } }
        }))
        .unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let releases = submissions.releases(7, today);
        let numbers: Vec<_> = releases.iter().map(|r| r.number.as_str()).collect();
        assert_eq!(numbers, ["0-26-3", "0-26-5", "0-26-2"]);
        let folder = "https://www.sec.gov/Archives/edgar/data/7/0263";
        assert_eq!(releases[0].folder, folder);
    }

    #[test]
    fn a_report_tells_how_many_shares_a_receipt_stands_for() {
        let of = |titles: &[&str]| {
            let titles = titles.iter().map(|title| {
                format!("<dei:Security12bTitle contextRef=\"c\">{title}</dei:Security12bTitle>")
            });
            receipt(&titles.collect::<String>())
        };
        let eight = "American Depositary Shares, each representing eight Ordinary Shares";
        assert_eq!(of(&["Ordinary Shares", eight]), Some(dec!(8)));
        let five = "American Depositary Shares, each representing 5 Ordinary Shares";
        assert_eq!(of(&[five]), Some(dec!(5)));
        let half = "American&#160;Depositary&#160;Shares,&#160;each&#160;representing one half of one ordinary share";
        assert_eq!(of(&[half]), Some(dec!(0.5)));
        let right =
            "American Depositary Shares, each representing the right to receive one ordinary share";
        assert_eq!(of(&[right]), Some(dec!(1)));
        assert_eq!(of(&["Common Shares"]), Some(dec!(1)));
        assert_eq!(of(&["American Depositary Shares", "Common Stock"]), None);
        assert_eq!(of(&[]), None);
    }

    #[test]
    fn the_file_of_a_report_from_abroad_says_what_it_is_about() {
        let title = |file| abroad(file).1;
        assert_eq!(title("form6-kquarterlyfilings.htm"), "분기 실적");
        assert_eq!(title("form6-kagmdisclosureofagmr.htm"), "주주총회");
        assert_eq!(abroad("dividend.htm").0, FilingKind::Dividend);
        assert_eq!(title("tsm-revenue20261210.htm"), "월 매출");
        assert_eq!(title("tm2631280d1_6k.htm"), "해외기업 수시 보고");
    }

    #[test]
    fn the_last_four_quarters_come_from_sums_since_new_year() {
        let income = usd(vec![
            flow("2025-01-01", "2025-09-30", 70),
            flow("2025-01-01", "2025-12-31", 100),
            flow("2026-01-01", "2026-03-31", 25),
            flow("2026-01-01", "2026-06-30", 55),
            flow("2026-01-01", "2026-09-30", 90),
            flow("2026-07-01", "2026-09-30", 35),
        ]);
        let s = statements(facts(json!({ "NetIncomeLoss": income })), &Symbol::new("X")).unwrap();
        assert_eq!(s.latest.net_income, Some(dec!(120)));
        assert_eq!(s.as_of, NaiveDate::from_ymd_opt(2026, 9, 30));
        // The fourth quarter is never reported alone.
        let quarter = s.quarters.iter().find(|q| q.period == "2025.12").unwrap();
        assert_eq!(quarter.net_income, Some(dec!(30)));
    }

    #[test]
    fn a_company_goes_on_under_its_new_number() {
        let company = |tickers: &[&str], papers: &[&str], first: &str| -> Submissions {
            let days = vec![first; papers.len()];
            let forms = vec!["8-K"; papers.len()];
            let recent = json!({ "accessionNumber": papers, "filingDate": days, "form": forms });
            let all = json!({ "tickers": tickers, "filings": { "recent": recent } });
            serde_json::from_value(all).unwrap()
        };
        let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let old = company(&[], &["1-26-1", "1-26-2"], "2001-01-01");
        let new = company(&["XOM"], &["1-26-2", "2-26-1"], "2026-07-01");
        assert!(new.follows(&old, today));
        // It may be somebody else who has the ticker now, or a part that is traded on its own.
        assert!(!company(&["XOM"], &["2-26-1"], "2026-07-01").follows(&old, today));
        assert!(!new.follows(&company(&["BN"], &["1-26-2"], "2001-01-01"), today));
        assert!(!company(&["XOM"], &["1-26-2"], "2014-07-01").follows(&old, today));

        let year = flow("2025-01-01", "2025-12-31", 100);
        let spring = flow("2026-04-01", "2026-06-30", 30);
        let told = |income: Vec<_>| facts(json!({ "NetIncomeLoss": usd(income) }));
        let before = told(vec![year, spring.clone()]);
        let count = |facts: &Facts| facts.facts[AMERICAN]["NetIncomeLoss"].units["USD"].len();
        let summer = flow("2026-07-01", "2026-09-30", 40);
        let mut same = told(vec![spring, summer.clone()]);
        same.follow(before.clone());
        assert_eq!(count(&same), 3);
        let mut silent = told(Vec::new());
        silent.follow(before.clone());
        assert_eq!(count(&silent), 2);
        let mut other = told(vec![flow("2026-04-01", "2026-06-30", 31), summer]);
        other.follow(before);
        assert_eq!(count(&other), 2);
    }

    #[test]
    fn reports_that_the_collection_lacks_are_read_from_their_own_files() {
        let submissions: Submissions = serde_json::from_value(json!({
            "tickers": ["C"],
            "filings": { "recent": {
                "accessionNumber": ["1-26-4", "1-26-3", "1-26-2", "1-26-1"],
                "filingDate": ["2026-12-31", "2026-11-05", "2026-08-06", "2026-02-20"],
                "reportDate": ["", "2026-09-30", "2026-06-30", "2025-12-31"],
                "form": ["424B2", "10-Q", "10-Q", "10-K"],
                "primaryDocument": ["n.htm", "c-20260930.htm", "c-20260630.htm", "c-20251231.htm"],
                "isInlineXBRL": [0, 1, 1, 1],
            } },
        }))
        .unwrap();
        let reports = submissions.reports(7);
        assert_eq!(reports.len(), 3);
        let income = usd(vec![
            flow("2025-01-01", "2025-09-30", 70),
            flow("2025-01-01", "2025-12-31", 100),
        ]);
        let mut facts = facts(json!({ "NetIncomeLoss": income }));
        let missing = facts.missing(&reports);
        assert_eq!(missing, reports[..2]);
        assert_eq!(
            missing[0].url,
            "https://www.sec.gov/Archives/edgar/data/7/1263/c-20260930_htm.xml"
        );

        let context = |id: &str, period: &str, part: &str| {
            format!(
                "<context id=\"{id}\"><entity><identifier>7</identifier><segment>{part}</segment>\
                 </entity><period>{period}</period></context>"
            )
        };
        let so_far = "<startDate>2026-01-01</startDate><endDate>2026-09-30</endDate>";
        let file = [
            "<xbrl>",
            &context("all", so_far, ""),
            &context("part", so_far, "<x:explicitMember dimension=\"a\">c:Cards</x:explicitMember>"),
            &context("own", so_far, "<x:typedMember dimension=\"c:Deal\"><c:deal>4</c:deal></x:typedMember>"),
            &context("end", "<instant>2026-09-30</instant>", ""),
            "<unit id=\"u\"><measure>iso4217:USD</measure></unit>",
            "<unit id=\"each\"><divide><unitNumerator><measure>iso4217:USD</measure></unitNumerator>\
             <unitDenominator><measure>shares</measure></unitDenominator></divide></unit>",
            "<us-gaap:NetIncomeLoss contextRef=\"part\" unitRef=\"u\">1</us-gaap:NetIncomeLoss>",
            "<us-gaap:NetIncomeLoss contextRef=\"own\" unitRef=\"u\">2</us-gaap:NetIncomeLoss>",
            "<us-gaap:NetIncomeLoss contextRef=\"all\" unitRef=\"u\">90</us-gaap:NetIncomeLoss>",
            "<us-gaap:Assets contextRef=\"end\" unitRef=\"u\">5000</us-gaap:Assets>",
            "<us-gaap:Revenues contextRef=\"all\" unitRef=\"each\">3</us-gaap:Revenues>",
            "</xbrl>",
        ]
        .concat();
        assert!(facts.add(&missing[0], &file));
        assert!(!facts.add(&missing[1], "<xbrl></xbrl>"));
        assert!(facts.missing(&reports).is_empty());
        let s = statements(facts, &Symbol::new("C")).unwrap();
        assert_eq!(s.as_of, NaiveDate::from_ymd_opt(2026, 9, 30));
        assert_eq!(s.latest.net_income, Some(dec!(120)));
        assert_eq!(s.latest.revenue, None);
        assert_eq!(s.assets, Some(dec!(5000)));
    }

    #[test]
    fn notes_of_a_bank_dont_push_out_its_reports() {
        let count = 200;
        let mut forms = vec!["424B2"; count];
        forms.push("10-Q");
        let submissions = serde_json::from_value(json!({ "filings": { "recent": {
            "accessionNumber": vec!["1"; count + 1],
            "filingDate": vec!["2026-12-31"; count + 1],
            "form": forms,
        } } }))
        .unwrap();
        let filings = filings(submissions, &Symbol::new("C"), 7);
        assert_eq!(filings.len(), 6);
        assert_eq!(filings[5].form.as_deref(), Some("10-Q"));
    }

    #[test]
    fn twelve_months_in_the_middle_of_a_year_are_not_a_business_year() {
        let income = usd(vec![
            flow("2025-01-01", "2025-12-31", 100),
            flow("2025-07-01", "2026-06-30", 130),
        ]);
        let s = statements(facts(json!({ "NetIncomeLoss": income })), &Symbol::new("X")).unwrap();
        assert_eq!(s.latest.net_income, Some(dec!(130)));
        assert_eq!(s.years.len(), 1);
    }

    #[test]
    fn a_company_without_debt_is_told_from_one_that_hides_it() {
        let level = |val: i64| {
            usd(vec![
                json!({ "end": "2025-12-31", "val": val, "form": "10-K" }),
            ])
        };
        let read = |extra: &str, val: i64| {
            let income = usd(vec![flow("2025-01-01", "2025-12-31", 100)]);
            let concepts = json!({
                "NetIncomeLoss": income,
                "LiabilitiesCurrent": level(10),
                "StockholdersEquityIncludingPortionAttributableToNoncontrollingInterest": level(70),
                extra: level(val),
            });
            statements(facts(concepts), &Symbol::new("X")).unwrap()
        };
        let clean = read("OtherAssetsNoncurrent", 1);
        assert_eq!(clean.debt, Some(Decimal::ZERO));
        assert_eq!(clean.equity, Some(dec!(70)));
        assert_eq!(read("ConvertibleNotesPayable", 5).debt, None);
        assert_eq!(read("MinorityInterest", 5).equity, Some(dec!(65)));
    }

    #[test]
    fn names_that_are_no_longer_used_do_not_count() {
        let s = statements(
            facts(json!({
                "NetIncomeLoss": usd(vec![flow("2025-01-01", "2025-12-31", 10)]),
                "RevenueFromContractWithCustomerExcludingAssessedTax":
                    usd(vec![flow("2019-01-01", "2019-12-31", 999)]),
                "Revenues": usd(vec![flow("2025-01-01", "2025-12-31", 50)]),
            })),
            &Symbol::new("X"),
        )
        .unwrap();
        assert_eq!(s.latest.revenue, Some(dec!(50)));
    }

    #[test]
    fn earlier_quarters_are_told_with_shares_as_after_a_split() {
        let quarter = |year: i32, n: u32| {
            let start = NaiveDate::from_ymd_opt(year, n * 3 - 2, 1).unwrap();
            let end = start + chrono::Months::new(3) - Duration::days(1);
            (start.to_string(), end.to_string())
        };
        let all: Vec<_> = (2024..=2025)
            .flat_map(|y| (1..=4).map(move |n| (y, n)))
            .collect();
        let of = |value: &dyn Fn(i32, u32) -> i64| -> Vec<serde_json::Value> {
            let one = |(y, n): &(i32, u32)| {
                let (start, end) = quarter(*y, *n);
                flow(&start, &end, value(*y, *n))
            };
            all.iter().map(one).collect()
        };
        // Ten for one in the middle of 2025, and some bought back before.
        let shares = of(&|y, n| match (y, n) {
            (2025, 3..) => 1000,
            (2025, _) => 101,
            _ => 104,
        });
        let name = "WeightedAverageNumberOfDilutedSharesOutstanding";
        let s = |shares: Vec<serde_json::Value>| {
            let mut facts = facts(json!({ "NetIncomeLoss": usd(of(&|_, n| i64::from(n))) }));
            let concept = serde_json::from_value(json!({ "units": { "shares": shares } })).unwrap();
            facts
                .facts
                .get_mut("us-gaap")
                .unwrap()
                .insert(name.into(), concept);
            statements(facts, &Symbol::new("X")).unwrap()
        };
        let found = s(shares.clone());
        let counts: Vec<_> = found.history.iter().map(|b| b.shares.unwrap()).collect();
        assert_eq!(counts[0], dec!(1040));
        assert_eq!(counts[5..], [dec!(1010), dec!(1000), dec!(1000)]);
        // Nothing is made up before there are four quarters.
        let income: Vec<_> = found.history.iter().map(|b| b.net_income).collect();
        assert_eq!(income[2], None);
        assert_eq!(income[3..], [Some(dec!(10)); 5]);
        // No split makes 1.7 of one, so nothing before that can be compared.
        let odd = of(&|y, _| if y == 2025 { 170 } else { 100 });
        assert_eq!(s(odd).history.len(), 4);
    }

    #[test]
    fn nothing_paid_is_told_from_something_unknown() {
        let year = |val| usd(vec![flow("2025-01-01", "2025-12-31", val)]);
        let with = |name: &str| {
            let concepts = json!({
                "NetIncomeLoss": year(10),
                "NetCashProvidedByUsedInOperatingActivities": year(12),
                name: year(3),
            });
            let s = statements(facts(concepts), &Symbol::new("X")).unwrap();
            (s.latest.dividends, s.latest.buybacks)
        };
        let zero = Some(Decimal::ZERO);
        assert_eq!(with("IncomeTaxExpenseBenefit"), (zero, zero));
        assert_eq!(with("PaymentsOfDividends"), (Some(dec!(3)), zero));
        assert_eq!(with("DividendsCommonStock"), (None, zero));
        assert_eq!(with("TreasuryStockValueAcquiredCostMethod"), (zero, None));
    }

    #[test]
    fn corrections_replace_what_was_reported_first() {
        let first = json!({"start":"2025-01-01","end":"2025-12-31","val":10,"filed":"2026-02-01"});
        let later = json!({"start":"2025-01-01","end":"2025-12-31","val":7,"filed":"2026-08-01"});
        let s = statements(
            facts(json!({ "NetIncomeLoss": usd(vec![later, first]) })),
            &Symbol::new("X"),
        )
        .unwrap();
        assert_eq!(s.latest.net_income, Some(dec!(7)));
    }

    #[test]
    fn a_proxy_statement_doesnt_correct_a_report() {
        let year = |val: i64, filed: &str, form: &str| {
            json!({ "start": "2025-01-01", "end": "2025-12-31", "val": val, "filed": filed,
                "form": form })
        };
        let told = [
            year(3_794, "2026-01-29", "10-K"),
            year(3_855, "2026-10-19", "DEF 14A"),
        ];
        let facts = facts(json!({ "NetIncomeLoss": usd(told.to_vec()) }));
        let s = statements(facts, &Symbol::new("X")).unwrap();
        assert_eq!(s.latest.net_income, Some(dec!(3_794)));
    }

    #[test]
    fn the_rest_of_a_year_comes_from_filings_that_count_alike() {
        // A part of the business was given away in the second year.
        let (half, year) = (("2023-07-01", "2024-03-31"), ("2023-07-01", "2024-06-30"));
        let mut told: Vec<Filed> = vec![
            ("2024-04-30", &[("2023-07-01", "2024-03-31", 9_239)]),
            ("2024-08-20", &[("2023-07-01", "2024-06-30", 13_003)]),
            (
                "2025-04-30",
                &[
                    ("2024-07-01", "2025-03-31", 6_915),
                    ("2023-07-01", "2024-03-31", 4_314),
                ],
            ),
        ];
        let s = series(&told);
        let spring = day("2025-03-31");
        assert_eq!(s.quarters()[&day(year.1)], Some(dec!(3_764)));
        assert_eq!(s.four_quarters(spring), Some(dec!(10_679)));
        assert!(s.is_mixed(spring));
        // The next annual report tells the year before anew, too.
        let next = [(year.0, year.1, 6_317)];
        told.push(("2025-08-20", &next));
        let s = series(&told);
        assert_eq!(s.flows[&(day(half.0), day(half.1))], dec!(4_314));
        assert_eq!(s.quarters()[&day(year.1)], Some(dec!(2_003)));
        assert_eq!(s.four_quarters(spring), Some(dec!(8_918)));
        assert!(!s.is_mixed(spring));
    }

    #[test]
    fn a_quarter_that_nobody_can_tell_stays_in_the_list() {
        let s = series(&[
            ("2024-02-20", &[("2023-01-01", "2023-12-31", 100)]),
            ("2024-11-01", &[("2024-01-01", "2024-09-30", 80)]),
            (
                "2025-02-20",
                &[
                    ("2024-01-01", "2024-12-31", 70),
                    ("2023-01-01", "2023-12-31", 66),
                ],
            ),
        ]);
        let winter = day("2024-12-31");
        assert_eq!(s.quarters().get(&winter), Some(&None));
        assert_eq!(s.four_quarters(winter), Some(dec!(70)));
    }

    #[test]
    fn a_year_that_is_still_told_so_was_counted_anew_at_once() {
        let mut told: Vec<Filed> = vec![
            ("2024-04-24", &[("2024-01-01", "2024-03-31", 1_129)]),
            ("2025-01-30", &[("2024-01-01", "2024-12-31", 7_091)]),
            (
                "2025-04-23",
                &[
                    ("2025-01-01", "2025-03-31", 409),
                    ("2024-01-01", "2024-03-31", 1_390),
                ],
            ),
        ];
        let spring = day("2025-03-31");
        // By which rules the year was counted isn't known yet.
        let s = series(&told);
        assert_eq!(s.four_quarters(spring), Some(dec!(6_371)));
        assert!(s.is_mixed(spring));
        told.push(("2026-01-29", &[("2024-01-01", "2024-12-31", 7_091)]));
        let s = series(&told);
        assert_eq!(s.four_quarters(spring), Some(dec!(6_110)));
        assert!(!s.is_mixed(spring));
    }

    #[test]
    fn a_slip_that_was_corrected_leaves_nothing_behind() {
        let s = |slip: i64| {
            series(&[
                ("2018-06-14", &[("2017-10-30", "2018-05-06", slip)]),
                ("2018-12-21", &[("2017-10-30", "2018-11-04", 3_566)]),
                (
                    "2019-06-14",
                    &[
                        ("2018-11-05", "2019-05-05", 2_621),
                        ("2017-10-30", "2018-05-06", 1_894),
                    ],
                ),
            ])
        };
        let spring = day("2019-05-05");
        for slip in [406, -1_894] {
            assert_eq!(s(slip).four_quarters(spring), Some(dec!(4_293)));
            assert!(!s(slip).is_mixed(spring));
        }
    }

    #[test]
    fn a_sum_of_two_ways_to_count_is_told() {
        let sales: [Filed; 3] = [
            ("2024-04-30", &[("2024-01-01", "2024-03-31", 100)]),
            ("2025-02-20", &[("2024-01-01", "2024-12-31", 400)]),
            (
                "2025-04-30",
                &[
                    ("2025-01-01", "2025-03-31", 70),
                    ("2024-01-01", "2024-03-31", 65),
                ],
            ),
        ];
        let is_told = |sales: &[Filed]| {
            let income = vec![
                flow("2024-01-01", "2024-03-31", 10),
                flow("2024-01-01", "2024-12-31", 40),
                flow("2025-01-01", "2025-03-31", 12),
            ];
            let concepts = json!({ "NetIncomeLoss": usd(income), "Revenues": usd(filed(sales)) });
            let s = statements(facts(concepts), &Symbol::new("X")).unwrap();
            let is_told = s.notes.iter().any(|note| note.contains("새 기준"));
            (s.latest.revenue, is_told)
        };
        assert_eq!(is_told(&sales), (Some(dec!(370)), true));
        let as_before: [Filed; 3] = [
            sales[0],
            sales[1],
            ("2025-04-30", &[("2025-01-01", "2025-03-31", 70)]),
        ];
        assert_eq!(is_told(&as_before), (Some(dec!(370)), false));
    }

    #[test]
    fn a_filing_after_a_split_tells_how_much_less_each_share_got() {
        let s = |shares: [i64; 4], paid: [i64; 4]| {
            let told = |[before, year, again, now]: [i64; 4]| {
                let nine = ("2022-10-31", "2023-07-30");
                let filings: [Filed; 3] = [
                    ("2023-09-07", &[(nine.0, nine.1, before)]),
                    ("2023-12-14", &[("2022-10-31", "2023-10-29", year)]),
                    (
                        "2024-09-12",
                        &[("2023-10-30", "2024-08-04", now), (nine.0, nine.1, again)],
                    ),
                ];
                filed(&filings)
            };
            let mut income = told([10, 14, 10, 4]);
            income.push(flow("2024-05-06", "2024-08-04", 1));
            let concepts = json!({
                "NetIncomeLoss": usd(income),
                SHARES[0]: { "units": { "shares": told(shares) } },
                PER_SHARE[0]: { "units": { "USD/shares": told(paid) } },
            });
            let s = statements(facts(concepts), &Symbol::new("X")).unwrap();
            let year = &s.years[0];
            [
                s.latest.shares,
                s.latest.dividend_per_share,
                year.shares,
                year.dividend_per_share,
            ]
        };
        // Broadcom made ten of one.
        let ten = s([432, 427, 4_320, 4_800], [1_380, 1_840, 138, 158]);
        assert_eq!(
            ten,
            [dec!(4_800), dec!(204), dec!(4_270), dec!(184)].map(Some)
        );
        // Three of two could also be new shares, if the same period weren't told twice.
        let small = s([432, 440, 648, 650], [1_350, 1_800, 900, 960]);
        assert_eq!(
            small,
            [dec!(650), dec!(1_260), dec!(660), dec!(1_200)].map(Some)
        );
    }

    #[test]
    fn what_isnt_paid_in_every_quarter_is_told_of_four() {
        let year = |val: i64| flow("2025-01-01", "2025-12-31", val);
        let quarters = || {
            vec![
                flow("2025-01-01", "2025-03-31", 10),
                year(40),
                flow("2026-01-01", "2026-03-31", 12),
            ]
        };
        let paid = |others: serde_json::Value| {
            let mut concepts = json!({
                "NetIncomeLoss": usd(quarters()),
                "NetCashProvidedByUsedInOperatingActivities": usd(quarters()),
                // In June and December, and bought back in autumn.
                "PaymentsOfDividends": usd(vec![year(100)]),
                "PaymentsForRepurchaseOfCommonStock": usd(vec![year(300)]),
            });
            let others = others.as_object().unwrap().clone();
            concepts.as_object_mut().unwrap().extend(others);
            let s = statements(facts(concepts), &Symbol::new("X")).unwrap();
            (s.latest.dividends, s.latest.buybacks)
        };
        let all = (Some(dec!(100)), Some(dec!(300)));
        assert_eq!(paid(json!({})), all);
        let spring = |val: i64| usd(vec![flow("2026-01-01", "2026-03-31", val)]);
        // What goes to others, or comes in, is nothing to ordinary shares.
        let others = json!({
            "PaymentsOfDividendsPreferredStockAndPreferenceStock": spring(5),
            "StockRepurchaseProgramAuthorizedAmount": spring(900),
        });
        assert_eq!(paid(others), all);
        // Something was paid, by a name that nobody here knows.
        let hints = json!({
            "DividendsCommonStockCash": spring(50),
            "TreasuryStockValueAcquiredCostMethod": spring(20),
        });
        assert_eq!(paid(hints), (None, None));
    }

    #[test]
    fn a_first_profit_doesnt_look_like_new_shares() {
        let years = |values: [i64; 3]| {
            let all = (2023..).zip(values);
            let all = all
                .map(|(year, val)| flow(&format!("{year}-01-01"), &format!("{year}-12-31"), val));
            all.collect::<Vec<_>>()
        };
        let shares = |values| json!({ "units": { "shares": years(values) } });
        let concepts = json!({
            "NetIncomeLoss": usd(years([-5, 3, 9])),
            "WeightedAverageNumberOfDilutedSharesOutstanding": shares([100, 130, 131]),
            "WeightedAverageNumberOfSharesOutstandingBasic": shares([100, 101, 102]),
        });
        let s = statements(facts(concepts), &Symbol::new("X")).unwrap();
        let counts = s.history.iter().filter_map(|basis| basis.shares);
        assert_eq!(
            counts.collect::<Vec<_>>(),
            [100, 101, 102].map(Decimal::from)
        );
        assert_eq!(s.latest.shares, Some(dec!(131)));
    }

    #[test]
    fn a_report_is_missing_however_long_the_collection_has_been_silent() {
        let report = Report {
            form: "10-Q".into(),
            end: day("2026-09-30"),
            filed: day("2026-11-05"),
            url: String::new(),
        };
        let reports = [report];
        let income = usd(vec![flow("2024-01-01", "2024-12-31", 100)]);
        let silent = facts(json!({ "NetIncomeLoss": income }));
        assert_eq!(silent.missing(&reports), reports);
        // It is there, only its income has a name that nobody here knows.
        let assets =
            json!({ "end": "2026-09-30", "val": 5, "filed": "2026-11-05", "form": "10-Q" });
        let known = facts(json!({ "NetIncomeLoss": income, "Assets": usd(vec![assets]) }));
        assert!(known.missing(&reports).is_empty());
    }

    #[test]
    fn what_each_share_got_is_read_from_the_file_of_a_report() {
        let unit = |measures| super::unit(measures);
        assert_eq!(
            unit("iso4217:USD/xbrli:shares").as_deref(),
            Some("USD/shares")
        );
        assert_eq!(unit("iso4217:USD").as_deref(), Some("USD"));
        assert_eq!(unit("xbrli:shares").as_deref(), Some("shares"));
        assert_eq!(unit("xbrli:pure"), None);
        assert_eq!(unit("iso4217:USD/utr:bbl"), None);
    }

    #[test]
    fn two_kinds_of_shares_at_two_prices_arent_counted() {
        let year = |val: i64| vec![flow("2025-01-01", "2025-12-31", val)];
        let of = |symbol: &str| {
            let concepts = json!({
                "NetIncomeLoss": usd(year(10)),
                SHARES[0]: { "units": { "shares": year(100) } },
            });
            let s = statements(facts(concepts), &Symbol::new(symbol)).unwrap();
            let is_told = s.notes.contains(&String::from(TWO_CLASSES));
            (s.shares, s.latest.shares, is_told)
        };
        assert_eq!(of("X"), (Some(dec!(100)), Some(dec!(100)), false));
        assert_eq!(of("BRK.A"), (None, None, true));
        assert_eq!(of("BRK.B"), (None, None, true));
    }

    #[test]
    fn a_bank_has_no_ebitda_and_says_why() {
        let s = statements(
            facts(json!({
                "NetIncomeLoss": usd(vec![flow("2025-01-01", "2025-12-31", 10)]),
                "DepreciationAndAmortization": usd(vec![flow("2025-01-01", "2025-12-31", 3)]),
            })),
            &Symbol::new("X"),
        )
        .unwrap();
        assert_eq!(s.latest.ebitda, None);
        assert!(s.notes.iter().any(|n| n.contains("영업이익")));
    }

    #[test]
    fn events_are_named_by_what_weighs_most() {
        let (kind, title, is_critical) = describe("8-K", "9.01,5.02,2.02");
        assert_eq!((kind, is_critical), (FilingKind::Earnings, false));
        assert_eq!(title, "실적 발표, 임원 선임·퇴임");
        assert!(describe("8-K", "4.02").2);
        assert_eq!(describe("10-K/A", "").1, "연간 보고서 정정");
    }

    /// Looks at real companies: `VS_FACTS=/folder cargo test -p vs-data real -- --ignored --nocapture`
    #[test]
    #[ignore = "needs downloaded files"]
    fn real_companies_look_right() {
        let folder = std::env::var("VS_FACTS").unwrap();
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if !entry.file_name().to_string_lossy().starts_with('f') {
                continue;
            }
            let facts = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let s = match statements(facts, &Symbol::new("X")) {
                Ok(s) => s,
                Err(why) => {
                    println!("== {} {why}", path.display());
                    continue;
                }
            };
            let m = |v: Option<Decimal>| v.map(|v| (v / dec!(1_000_000)).round());
            let f = |f: &Figures| {
                format!(
                    "{} rev {:?} op {:?} net {:?} da {:?} ebitda {:?} fcf {:?}",
                    f.period,
                    m(f.revenue),
                    m(f.operating_income),
                    m(f.net_income),
                    m(f.depreciation),
                    m(f.ebitda),
                    m(f.free_cash_flow)
                )
            };
            println!(
                "== {} as of {:?} shares {:?}",
                path.display(),
                s.as_of,
                m(s.shares)
            );
            println!("   {}", f(&s.latest));
            println!(
                "   equity {:?} liab {:?} debt {:?} cash {:?} div {:?}",
                m(s.equity),
                m(s.liabilities),
                m(s.debt),
                m(s.cash),
                m(s.latest.dividends)
            );
            s.years.iter().for_each(|y| println!("   Y {}", f(y)));
            s.quarters.iter().for_each(|q| println!("   Q {}", f(q)));
            println!("   {:?}", s.notes);
        }
    }
}
