//! The quarters of companies from abroad. The SEC only makes them file a year as numbers for
//! machines. Their quarters are in the tables of what they tell the press or their exchange at
//! home, and some are pictures with the same words behind them.
//!
//! A number counts only if the table says which period and which unit it is in.

use chrono::{Datelike, Duration, Months, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::document::{joined, without};
use crate::news::plain;

/// Goes up when more can be read, so that what was kept is read again.
pub const VERSION: u32 = 1;

/// What a number is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum What {
    Revenue,
    Cost,
    Gross,
    Research,
    Operating,
    Taxes,
    /// What belongs to the owners of the company.
    Income,
    /// The same with what belongs to other owners of its parts.
    Whole,
    /// The average of a period. The unit is not always told.
    Shares,
    Depreciation,
    /// Of what can be touched, and of what can't, where they stand alone.
    Worn,
    Amortized,
    CashFlow,
    Invested,
    Dividends,
    Buybacks,
    Cash,
    Investments,
    CurrentAssets,
    Assets,
    CurrentLiabilities,
    Liabilities,
    Equity,
}

impl What {
    /// Whether it is of a day and not of a period.
    pub fn is_level(self) -> bool {
        use What::*;
        matches!(
            self,
            Cash | Investments | CurrentAssets | Assets | CurrentLiabilities | Liabilities | Equity
        )
    }

    /// Whether companies write it with and without a minus, which means the same.
    fn is_spent(self) -> bool {
        use What::*;
        matches!(
            self,
            Cost | Research | Depreciation | Worn | Amortized | Invested | Dividends | Buybacks
        )
    }

    /// The value with the sign that everybody here goes by. Who writes costs with a minus does
    /// so with taxes, too.
    fn signed(self, value: Decimal, is_cost_negative: &mut Option<bool>) -> Decimal {
        if self == Self::Cost {
            is_cost_negative.get_or_insert(value.is_sign_negative());
        }
        match self {
            Self::Taxes if *is_cost_negative == Some(true) => -value,
            what if what.is_spent() => value.abs(),
            _ => value,
        }
    }
}

/// A number with its period.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Told {
    pub what: What,
    /// How many months it is about. None for a day.
    pub months: Option<u32>,
    pub end: NaiveDate,
    /// In whole units, unless it is bare.
    pub value: Decimal,
    /// Nothing says whether these are thousands or millions.
    pub is_bare: bool,
}

impl Told {
    /// The first day of the period.
    pub fn start(&self) -> Option<NaiveDate> {
        // The last day of a month, whatever day of the week the company closes its books.
        let start = (self.end + Duration::days(5)).with_day(1)?;
        start.checked_sub_months(Months::new(self.months?))
    }
}

/// How a line is called, the best name first. What is in brackets doesn't count.
const NAMES: &[(What, &[&str])] = &[
    (
        What::Revenue,
        &[
            "total net sales",
            "total net revenues",
            "total net revenue",
            "total consolidated net revenues",
            "total revenues",
            "total revenue",
            "total sales revenues",
            "net revenues",
            "net revenue",
            "net sales",
            "revenues",
            "revenue",
            "sales",
            "turnover",
        ],
    ),
    (
        What::Cost,
        &[
            "total cost of sales",
            "total cost of revenue",
            "total cost of revenues",
            "cost of revenue",
            "cost of revenues",
            "costs of revenues",
            "cost of sales",
            "cost of goods sold",
        ],
    ),
    (What::Gross, &["gross profit"]),
    (
        What::Research,
        &[
            "research and development costs",
            "research and development expenses",
            "research and development expense",
            "research and development",
            "product development expenses",
        ],
    ),
    (
        What::Operating,
        &[
            "income from operations",
            "operating income",
            "operating profit",
            "profit from operations",
        ],
    ),
    (
        What::Taxes,
        &[
            "income tax expense",
            "income tax expenses",
            "provision for income taxes",
            "income taxes",
            "taxation",
        ],
    ),
    (
        What::Whole,
        &[
            "net income",
            "net profit",
            "total net profit",
            "profit after tax",
            "profit for the period",
            "income for the period",
        ],
    ),
    (
        What::Depreciation,
        &[
            "depreciation and amortization",
            "depreciation and amortisation",
            "depreciation & amortization",
            "depreciation, amortisation and impairment losses",
            "depreciation, depletion and amortisation",
        ],
    ),
    (
        What::Worn,
        &[
            "depreciation",
            "depreciation expense",
            "depreciation of property and equipment",
            "depreciation of property, plant and equipment",
            "depreciation of property and equipment and lease right-of-use assets",
        ],
    ),
    (
        What::Amortized,
        &[
            "amortization",
            "amortisation",
            "amortization expense",
            "amortization of intangible assets",
            "amortisation of intangible assets",
        ],
    ),
    (
        What::CashFlow,
        &[
            "net cash provided by operating activities",
            "net cash generated from operating activities",
            "net cash generated by operating activities",
            "net cash from operating activities",
            "net cash flows from operating activities",
            "net cash flow from operating activities",
            "net cash inflow from operating activities",
            "cash flow from operating activities",
        ],
    ),
    (
        What::Invested,
        &[
            "purchase of property, plant and equipment",
            "purchases of property, plant and equipment",
            "purchase of property and equipment",
            "purchases of property and equipment",
            "purchase of intangible assets and property, plant, and equipment",
            "acquisitions of property, plant and equipment",
            "payment for purchase of tangible assets",
            "capital expenditures",
            "capital expenditure",
        ],
    ),
    (
        What::Dividends,
        &[
            "dividend paid",
            "dividends paid",
            "cash dividends",
            "dividends paid to stockholders",
            "cash dividends paid to shell plc shareholders",
        ],
    ),
    (
        What::Buybacks,
        &[
            "purchase of treasury shares",
            "purchase of treasury stock",
            "repurchase of ordinary shares",
            "repurchases of ordinary shares",
            "repurchases of shares",
            "repurchase of treasury stock",
            "payments for repurchase of common stock",
        ],
    ),
    (
        What::Cash,
        &[
            "cash and cash equivalents",
            "cash at bank",
            "cash and cash equivalents at end of period",
        ],
    ),
    (
        What::Investments,
        &["short-term investments", "marketable securities"],
    ),
    (What::CurrentAssets, &["total current assets"]),
    (What::Assets, &["total assets"]),
    (What::CurrentLiabilities, &["total current liabilities"]),
    (What::Liabilities, &["total liabilities"]),
    (What::Equity, &["total equity"]),
];

/// The name of a line as it is looked for: without notes, brackets and capitals.
fn named(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut depth = 0;
    for c in label.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth > 0 => {}
            '’' | '‘' => out.push('\''),
            '\u{a0}' => out.push(' '),
            c => out.extend(c.to_lowercase()),
        }
    }
    let words: Vec<&str> = out.split_whitespace().collect();
    // `Net income 1` has a note, `/income` was `(Loss)/income`.
    let is_edge = |c: char| {
        c.is_ascii_digit() || c.is_whitespace() || matches!(c, '/' | ':' | '*' | ',' | '-' | '.')
    };
    let words = words.join(" ").replace("/ ", " ");
    words.trim_matches(is_edge).to_owned()
}

/// What a line is about, and how good its name is.
fn what(label: &str, section: &str) -> Option<(What, usize)> {
    let name = named(label);
    let section = named(section);
    let is_average = |text: &str| text.contains("weighted") || text.contains("number of");
    if name.contains("diluted")
        && !name.contains("effect")
        && (is_average(&name) || is_average(&section) || section.contains("shares"))
    {
        return Some((What::Shares, 0));
    }
    // `Net income attributable to:` and the owners in the next lines.
    let is_shared = ["net income", "profit", "net profit", "income"]
        .iter()
        .any(|start| {
            section
                .strip_prefix(start)
                .is_some_and(|rest| rest.trim().starts_with("attributable to"))
        });
    // Below the whole income there may be nothing but `Attributable to:`.
    let is_bare = section.starts_with("attributable to");
    if is_shared || is_bare {
        let is_rest = name.contains("controlling") || name.contains("minority");
        let other = [
            "total",
            "basic",
            "diluted",
            "per ",
            "earnings",
            "comprehensive",
        ];
        let is_other = other.iter().any(|word| name.contains(word));
        if !is_rest && !is_other && !name.is_empty() {
            return Some((What::Income, if is_bare { 3 } else { 0 }));
        }
    }
    let mut shares = ["net income", "net profit", "profit", "income"].iter();
    let owners =
        shares.find_map(|start| name.strip_prefix(start)?.strip_prefix(" attributable to "));
    if owners.is_some_and(|rest| !rest.contains("controlling") && !rest.contains("per ")) {
        return Some((What::Income, 0));
    }
    // `Equity attributable to owners of the parent`, `Total JD.com, Inc. shareholders' equity`
    let is_of_owners = name.starts_with("equity attributable to")
        || name.ends_with("shareholders' equity")
        || name.ends_with("stockholders' equity");
    if is_of_owners && !name.contains("controlling") && !name.contains("liabilities") {
        return Some((What::Equity, 0));
    }
    let is_bought = ["acquisition", "purchase", "payment", "addition"]
        .iter()
        .any(|start| section.starts_with(start));
    if is_bought && name == "property, plant and equipment" {
        return Some((What::Invested, 0));
    }
    NAMES.iter().find_map(|(what, names)| {
        let rank = names.iter().position(|known| *known == name)?;
        Some((*what, rank + 1))
    })
}

// --- Words about periods and units ---------------------------------------------

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

fn month(word: &str) -> Option<u32> {
    let start = word.get(..3)?;
    let number = MONTHS.iter().position(|name| *name == start)?;
    const WHOLE: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let is_name = word == start || word == "sept" || word == WHOLE[number];
    is_name.then_some(number as u32 + 1)
}

fn year(word: &str) -> Option<i32> {
    let is_year = word.len() == 4 && (word.starts_with("20") || word.starts_with("19"));
    is_year.then(|| word.parse().ok()).flatten()
}

fn last_day(year: i32, month: u32) -> Option<NaiveDate> {
    let first = NaiveDate::from_ymd_opt(year, month, 1)?;
    first.checked_add_months(Months::new(1))?.pred_opt()
}

fn words(text: &str) -> Vec<String> {
    let lower = text.to_lowercase().replace(['–', '—', '−'], "-");
    let lower = lower.replace("first half", "h1");
    let parts = lower.split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '/' || c == '%'));
    let parts = parts.map(|word| word.trim_matches(['-', '/']));
    let parts = parts.filter(|word| !word.is_empty());
    parts.map(String::from).collect()
}

/// The quarter and the year of `3Q26`.
fn short_quarter(word: &str) -> Option<(u32, i32)> {
    let (quarter, year) = word.split_once('q')?;
    let quarter = quarter.parse().ok().filter(|q| (1..=4).contains(q))?;
    let year: i32 = year.parse().ok().filter(|_| year.len() == 2)?;
    Some((quarter, 2000 + year))
}

/// How many months these words speak of. The last that says so counts.
fn length(text: &str) -> Option<u32> {
    const COUNTS: [(&str, u32); 8] = [
        ("three", 3),
        ("3", 3),
        ("six", 6),
        ("6", 6),
        ("nine", 9),
        ("9", 9),
        ("twelve", 12),
        ("12", 12),
    ];
    let words = words(text);
    let mut found = None;
    for (i, word) in words.iter().enumerate() {
        let next = words.get(i + 1).map_or("", String::as_str);
        let count = || COUNTS.iter().find(|(name, _)| name == word);
        let here = match (word.as_str(), next) {
            (_, "months" | "month") => count().map(|(_, months)| *months),
            ("three-month", _) => Some(3),
            ("six-month" | "half-year" | "semi-annual" | "6m" | "1h" | "h1" | "q1-q2", _) => {
                Some(6)
            }
            ("nine-month" | "9m" | "q1-q3", _) => Some(9),
            ("fiscal" | "business" | "full", "year") | ("year", "ended") => Some(12),
            ("quarter" | "quarters" | "quarterly" | "q1" | "q2" | "q3" | "q4", _) => Some(3),
            (word, _) if short_quarter(word).is_some() => Some(3),
            _ => None,
        };
        found = here.or(found);
    }
    found
}

/// The last day that these words name: `September 27, 2026`, `30 Sep 2026`, `9/30/2026`, or
/// `Q3 2026`, for companies whose year is that of the calendar.
fn day(text: &str) -> Option<NaiveDate> {
    let words = words(text);
    let last_year = words.iter().rev().find_map(|word| year(word));
    let number = |i: Option<usize>| -> Option<u32> {
        let day = words.get(i?)?.parse().ok()?;
        (1..=31).contains(&day).then_some(day)
    };
    let mut named = Vec::new();
    for (i, word) in words.iter().enumerate() {
        if let Some(month) = month(word) {
            let day = number(Some(i + 1)).or_else(|| number(i.checked_sub(1)));
            let near = words[i + 1..].iter().take(2).find_map(|word| year(word));
            let Some(year) = near.or(last_year) else {
                continue;
            };
            named.extend(match day {
                Some(day) => NaiveDate::from_ymd_opt(year, month, day),
                None => last_day(year, month),
            });
        } else if let [month, day, year] = word.split('/').collect::<Vec<_>>().as_slice()
            && let (Ok(month), Ok(day), Ok(year)) = (month.parse(), day.parse(), year.parse())
        {
            named.extend(NaiveDate::from_ymd_opt(year, month, day));
        }
    }
    // `As at 9/30/2026 and 12/31/2025` above two columns, and a year above each of them.
    let of_year = named.iter().filter(|day| Some(day.year()) == last_year);
    let named = of_year.max().or(named.iter().max()).copied();
    let short = || {
        let (quarter, year) = words.iter().rev().find_map(|word| short_quarter(word))?;
        last_day(year, 3 * quarter)
    };
    named.or_else(short).or_else(|| {
        let quarter = words.iter().rev().find_map(|word| match word.as_str() {
            "q1" => Some(3),
            "q2" | "1h" | "h1" | "6m" | "q1-q2" => Some(6),
            "q3" | "9m" | "q1-q3" => Some(9),
            "q4" | "12m" | "fy" => Some(12),
            _ => None,
        });
        last_day(last_year?, quarter?)
    })
}

/// By how much the numbers have to be multiplied, as the words in front of them say. The last
/// that says so counts.
fn unit(text: &str) -> Option<Decimal> {
    let lower = text.to_lowercase();
    let last = |names: &[&str]| names.iter().filter_map(|name| lower.rfind(name)).max();
    let all = [
        (last(&["thousand", "’000", "'000"]), 1_000),
        (last(&["million", "us$ m", "$ m,", "€m", "$m"]), 1_000_000),
        (last(&["billion"]), 1_000_000_000),
    ];
    let known = all.iter().filter_map(|(at, unit)| Some(((*at)?, *unit)));
    known.max().map(|(_, unit)| Decimal::from(unit))
}

/// A number of a table. None for words and for what is missing.
fn number(text: &str) -> Option<Decimal> {
    let mut is_negative = false;
    let mut digits = String::new();
    for c in text.chars() {
        match c {
            '0'..='9' | '.' => digits.push(c),
            '(' | '-' | '–' | '−' if digits.is_empty() => is_negative = true,
            ',' | ')' | ' ' | '\u{a0}' | '$' | '€' | '£' | '¥' => {}
            _ => return None,
        }
    }
    let value: Decimal = digits.parse().ok()?;
    Some(if is_negative { -value } else { value })
}

// --- Tables ---------------------------------------------------------------------

/// A cell, and the columns that it covers.
struct Cell {
    from: usize,
    to: usize,
    text: String,
}

struct Table {
    /// The words in front of it.
    before: String,
    rows: Vec<Vec<Cell>>,
}

fn attribute(tag: &str, name: &str) -> usize {
    let lower = tag.to_ascii_lowercase();
    let value = lower.split_once(name).and_then(|(_, rest)| {
        let rest = rest.trim_start().strip_prefix('=')?.trim_start();
        let rest = rest.trim_start_matches(['"', '\'']);
        let end = rest.find(|c: char| !c.is_ascii_digit());
        rest[..end.unwrap_or(rest.len())].parse().ok()
    });
    value.unwrap_or(1).clamp(1, 200)
}

/// The start of the last so many bytes.
fn tail(text: &str, most: usize) -> &str {
    let mut start = text.len().saturating_sub(most);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

/// The tables of a page. Of one in another one only the inner one counts.
fn tables(page: &str) -> Vec<Table> {
    let mut all = Vec::new();
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    let mut row: Vec<Cell> = Vec::new();
    // Cells of rows above that go on, by column.
    let mut covered: Vec<usize> = Vec::new();
    let mut column = 0;
    let mut cell: Option<(usize, usize, usize)> = None;
    let mut is_open = false;
    let (mut ended, mut started) = (0, 0);
    let mut at = 0;
    while let Some(start) = page[at..].find('<').map(|n| n + at) {
        let Some(end) = page[start..].find('>').map(|n| n + start + 1) else {
            break;
        };
        at = end;
        let tag = &page[start..end];
        let name = tag[1..].split(|c: char| !(c.is_ascii_alphanumeric() || c == '/'));
        let name = name.into_iter().next().unwrap_or_default();
        let name = name.to_ascii_lowercase();
        let is_edge = matches!(
            name.as_str(),
            "td" | "th" | "/td" | "/th" | "tr" | "/tr" | "table" | "/table"
        );
        if !is_edge {
            continue;
        }
        // Whatever was open ends here, as some pages leave out what closes it.
        if let Some((from, to, inside)) = cell.take() {
            let text = plain(&page[inside..start]);
            if !text.is_empty() {
                row.push(Cell { from, to, text });
            }
        }
        match name.as_str() {
            "td" | "th" if is_open => {
                while covered.get(column).is_some_and(|rows| *rows > 0) {
                    column += 1;
                }
                let (wide, high) = (attribute(tag, "colspan"), attribute(tag, "rowspan"));
                if high > 1 {
                    covered.resize(covered.len().max(column + wide), 0);
                    covered[column..column + wide].fill(high);
                }
                cell = Some((column, column + wide, end));
                column += wide;
            }
            "tr" | "/tr" | "/table" => {
                if name != "tr" || !row.is_empty() {
                    if !row.is_empty() {
                        rows.push(std::mem::take(&mut row));
                    }
                    for rows in &mut covered {
                        *rows = rows.saturating_sub(1);
                    }
                }
                column = 0;
                if name == "/table" {
                    let is_long = rows.iter().filter(|row| row.len() > 1).count() > 2;
                    if is_open && is_long {
                        let before = tail(&page[ended..started], 12_000);
                        let before = before.find('>').map_or(before, |at| &before[at + 1..]);
                        let before = plain(before);
                        let before = tail(&before, 400).to_owned();
                        let rows = std::mem::take(&mut rows);
                        all.push(Table { before, rows });
                    }
                    // Some pages put a title into a table of its own.
                    if is_long {
                        ended = end;
                    }
                    rows.clear();
                    is_open = false;
                }
            }
            "table" => {
                rows.clear();
                row.clear();
                covered.clear();
                column = 0;
                is_open = true;
                started = start;
            }
            _ => {}
        }
    }
    all
}

/// Whether the words above a column say that its numbers are something else than what was
/// reported, or a part of it.
fn is_other(text: &str) -> bool {
    const OTHER: [&str; 16] = [
        "%",
        "∆",
        "growth",
        "yoy",
        "qoq",
        "y/y",
        "q/q",
        "adjust",
        "non-ifrs",
        "non-gaap",
        "non-u.s",
        "pro forma",
        "variance",
        "outlook",
        "guidance",
        "forecast",
    ];
    let lower = text.to_lowercase();
    let is_change = || {
        words(&lower)
            .iter()
            .any(|word| word == "change" || word == "changes")
    };
    OTHER.iter().any(|word| lower.contains(word)) || is_change()
}

/// How much the words in front of a table speak for it. Zero is the best. None if they say
/// nothing about that.
fn doubt(title: &str) -> Option<usize> {
    let lower = title.to_lowercase();
    let last = |words: &[&str]| words.iter().filter_map(|word| lower.rfind(word)).max();
    let other = last(&[
        "reconciliation",
        "non-gaap",
        "non-ifrs",
        "segment",
        "parent company only",
        "changes in equity",
    ]);
    let statement = last(&[
        "statement of",
        "statements of",
        "income statement",
        "profit and loss",
        "balance sheet",
        "cash flow statement",
        "financial position",
    ]);
    // What stands closer to the table is about it.
    match (other, statement) {
        (None, None) => None,
        (other, statement) => Some(if other > statement { 2 } else { 0 }),
    }
}

/// What was found, and how far it can be trusted. The least comes first.
struct Found {
    doubt: (usize, usize),
    told: Told,
}

/// A table with what its header says so far.
struct Reading<'a> {
    before: &'a str,
    /// Of other money than what the company reports in.
    is_dollar: bool,
    header: Vec<&'a [Cell]>,
    unit: Option<Decimal>,
    doubt: usize,
}

impl Reading<'_> {
    /// Everything above a column.
    fn above(&self, cell: &Cell) -> String {
        let mut above = String::new();
        for row in &self.header {
            for head in row.iter() {
                if head.from < cell.to && cell.from < head.to {
                    above += &head.text;
                    above.push(' ');
                }
            }
        }
        above
    }

    /// The length and the end of the period in a column.
    fn period(&self, cell: &Cell, what: What) -> Option<(Option<u32>, NaiveDate)> {
        let above = self.above(cell);
        let upper = above.to_uppercase();
        let is_foreign = !self.is_dollar && (upper.contains("US$") || upper.contains("USD"));
        if is_other(&above) || is_foreign {
            return None;
        }
        // What isn't above the column is in the title, such as `Nine months ended September 30`.
        let words = self.header.iter().flat_map(|row| row.iter());
        let title = words.map(|cell| cell.text.as_str()).collect::<Vec<_>>();
        let title = || format!("{} {}", self.before, title.join(" "));
        let end = day(&above).or_else(|| {
            let year = words_year(&above)?;
            let title = title();
            let named = day(&format!("{title} {year}"))?;
            NaiveDate::from_ymd_opt(year, named.month(), named.day())
        })?;
        if what.is_level() {
            return Some((None, end));
        }
        let months = length(&above).or_else(|| length(&title()))?;
        Some((Some(months), end))
    }
}

/// The only year that these words name.
fn words_year(text: &str) -> Option<i32> {
    let mut years = words(text).into_iter().filter_map(|word| year(&word));
    let first = years.next()?;
    years.all(|other| other == first).then_some(first)
}

fn from_table(table: &Table, is_dollar: bool, found: &mut Vec<Found>) {
    let mut reading = Reading {
        before: &table.before,
        is_dollar,
        header: Vec::new(),
        unit: unit(tail(&table.before, 250)),
        doubt: doubt(tail(&table.before, 250)).unwrap_or(1),
    };
    let mut is_data = false;
    let mut section = "";
    // Taxes are a cost, which some write with a minus.
    let mut is_cost_negative = None;
    let mut last = None;
    for row in &table.rows {
        let is_number = |cell: &&Cell| {
            number(&cell.text).is_some() && year(cell.text.trim()).is_none_or(|_| is_data)
        };
        let first = row.iter().position(|cell| is_number(&cell));
        let has_words = |cell: &Cell| cell.text.chars().any(char::is_alphabetic);
        let before = &row[..first.unwrap_or(row.len())];
        // Shell has the newest quarters in front of the names.
        let label = before.iter().find(|cell| has_words(cell)).or_else(|| {
            let mut words = row.iter().filter(|cell| has_words(cell));
            words
                .next()
                .filter(|_| is_data || !before.is_empty() || row.len() > 3)
        });
        let whole = || row.iter().map(|c| c.text.as_str()).collect::<Vec<_>>();
        let (Some(first), Some(label)) = (first, label) else {
            let whole = whole().join(" ");
            let is_head = row.iter().any(|cell| year(cell.text.trim()).is_some())
                || day(&whole).is_some()
                || (length(&whole).is_some() && row.len() < 4);
            if is_head && is_data {
                // Another header in the middle.
                reading.header.clear();
                is_data = false;
            }
            if !is_data {
                reading.header.push(row);
                reading.unit = unit(&whole).or(reading.unit);
                reading.doubt = doubt(&whole).unwrap_or(reading.doubt);
            }
            if let [only] = row.as_slice()
                && !is_head
            {
                section = &only.text;
            }
            continue;
        };
        let mut line = what(&label.text, section);
        if last == Some(What::Whole)
            && line.is_none()
            && let name = named(&label.text)
            && name.starts_with("attributable to")
            && !name.contains("controlling")
        {
            line = Some((What::Income, 0));
        }
        last = line.map(|(what, _)| what);
        let Some((what, rank)) = line else {
            // `Q3 2026 | Q2 2026` with words in front is a header, too.
            if !is_data && is_other(&label.text) {
                reading.header.push(row);
            }
            is_data |= row[first..].iter().any(|cell| {
                let value = number(&cell.text);
                value.is_some_and(|value| value.abs() > Decimal::from(2100))
            });
            continue;
        };
        is_data = true;
        let own = unit(&label.text).or_else(|| unit(section).filter(|_| what == What::Shares));
        for (i, cell) in row.iter().enumerate().skip(first) {
            let Some(value) = number(&cell.text) else {
                continue;
            };
            let is_share = row.get(i + 1).is_some_and(|next| {
                next.from <= cell.to + 1 && next.text.trim_start_matches(')').starts_with('%')
            });
            if is_share {
                continue;
            }
            let Some((months, end)) = reading.period(cell, what) else {
                continue;
            };
            let value = what.signed(value, &mut is_cost_negative);
            // How shares are counted is told elsewhere, so others have to find out.
            let unit = match what {
                What::Shares => own,
                _ => own.or(reading.unit),
            };
            let Some(value) = value.checked_mul(unit.unwrap_or(Decimal::ONE)) else {
                continue;
            };
            found.push(Found {
                doubt: (reading.doubt, rank),
                told: Told {
                    what,
                    months,
                    end,
                    value,
                    is_bare: unit.is_none(),
                },
            });
        }
    }
}

// --- Words behind pictures ------------------------------------------------------

/// The words of each picture, in white on white.
fn pictures(page: &str) -> Vec<String> {
    let parts = page.split("<FONT").skip(1);
    let parts = parts.filter_map(|part| {
        let (tag, rest) = part.split_once('>')?;
        let tag = tag.to_ascii_lowercase();
        (tag.contains("color:white") || tag.contains("color: white")).then_some(())?;
        Some(plain(rest.split("</FONT>").next()?))
    });
    parts.filter(|words| words.len() > 300).collect()
}

/// A table without lines: a header with as many days and years as there are columns, and then
/// names with as many numbers behind each.
fn from_picture(text: &str, found: &mut Vec<Found>) {
    let all: Vec<&str> = text.split_whitespace().collect();
    let Some((ends, months, unit)) = columns(&all) else {
        return;
    };
    let mut label: Vec<&str> = Vec::new();
    let mut values: Vec<Option<Decimal>> = Vec::new();
    let mut section = String::new();
    let mut is_cost_negative = None;
    for word in all.iter().copied().chain(["end"]) {
        let is_missing = matches!(word, "—" | "–" | "-");
        let value = number(word);
        if value.is_some() || is_missing {
            values.push(value);
            continue;
        }
        if values.len() >= ends.len() {
            // A name may end with the number of a note.
            let values = &values[values.len() - ends.len()..];
            let name = label.join(" ");
            // Names of parts come right in front of the first name in them.
            let starts = (0..label.len().min(14)).filter(|start| {
                let is_name = label[*start].starts_with(char::is_uppercase);
                *start == 0 || is_name
            });
            let mut known = starts.filter_map(|start| what(&label[start..].join(" "), &section));
            if let Some((what, rank)) = known.next() {
                for ((end, months), value) in ends.iter().zip(&months).zip(values) {
                    let Some(value) = *value else { continue };
                    let value = what.signed(value, &mut is_cost_negative);
                    let Some(value) = value.checked_mul(unit) else {
                        continue;
                    };
                    let months = if what.is_level() { None } else { *months };
                    if months.is_none() != what.is_level() {
                        continue;
                    }
                    found.push(Found {
                        doubt: (0, rank),
                        told: Told {
                            what,
                            months,
                            end: *end,
                            value,
                            is_bare: false,
                        },
                    });
                }
            }
            if name.to_lowercase().contains("weighted average") {
                section = "weighted average number of shares".into();
            }
            label.clear();
        } else if !values.is_empty() {
            label.clear();
        }
        values.clear();
        label.push(word);
    }
}

type Columns = (Vec<NaiveDate>, Vec<Option<u32>>, Decimal);

/// `Three months ended Nine months ended Sep 28, Sep 27, Sep 28, Sep 27, (€, in millions) 2025
/// 2026 2025 2026`
fn columns(all: &[&str]) -> Option<Columns> {
    let is_year = |word: &&str| year(word).is_some();
    // The first years in a row.
    let start = all.windows(2).position(|pair| pair.iter().all(is_year))?;
    let years: Vec<i32> = all[start..].iter().map_while(|word| year(word)).collect();
    let before = &all[start.saturating_sub(40)..start];
    let mut days = Vec::new();
    for pair in before.windows(2) {
        let month = month(&pair[0].to_lowercase());
        let day = pair[1].trim_end_matches(',').parse().ok();
        days.extend(month.zip(day));
    }
    if days.len() != years.len() {
        return None;
    }
    let ends = days.iter().zip(&years);
    let ends = ends.map(|((month, day), year)| NaiveDate::from_ymd_opt(*year, *month, *day));
    let ends: Vec<NaiveDate> = ends.collect::<Option<_>>()?;
    let text = before.join(" ");
    let spans = text.match_indices("months ended");
    let spans: Vec<u32> = spans
        .filter_map(|(at, _)| length(&format!("{} months ended", text[..at].trim_end())))
        .collect();
    let months = match spans.len() {
        0 => vec![None; ends.len()],
        count if ends.len().is_multiple_of(count) => {
            let each = ends.len() / count;
            let spans = spans.iter().flat_map(|months| vec![Some(*months); each]);
            spans.collect()
        }
        _ => return None,
    };
    Some((ends, months, unit(&text)?))
}

/// What a page tells of periods up to a day, the most reliable first. `currency` is what the
/// company reports in, as others stand next to it only for comparison.
pub fn read(page: &[u8], currency: &str, until: NaiveDate) -> Vec<Told> {
    let page = String::from_utf8_lossy(page);
    let mut found = Vec::new();
    for words in pictures(&page) {
        from_picture(&words, &mut found);
    }
    let page = joined(&without(&without(&page, "style"), "ix:header"));
    for table in tables(&page) {
        from_table(&table, currency == "USD", &mut found);
    }
    found.retain(|f| f.told.end <= until && (until - f.told.end).num_days() < 800);
    // Those in front win among equals.
    found.sort_by_key(|f| (f.doubt.0, f.told.is_bare, f.doubt.1));
    let mut all: Vec<Told> = Vec::new();
    for Found { doubt, mut told } in found {
        // `Q3 2026` is the quarter to September 26 if another table says so.
        let near = |known: &&Told| (known.end - told.end).num_days().abs() <= 8;
        if let Some(known) = all.iter().find(near) {
            told.end = known.end;
        }
        // A table about something else may have lines of the same name.
        let is_known = all.iter().any(|known| {
            (known.what, known.months, known.end) == (told.what, told.months, told.end)
        });
        // Of shares the first may turn out to be earnings per share.
        if doubt.0 < 2 && (!is_known || told.what == What::Shares) && !all.contains(&told) {
            all.push(told);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;

    fn day_of(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    /// A page with one table. Cells are parted by `|`, and `3*` covers three columns.
    fn page(title: &str, rows: &[&str]) -> String {
        let cell = |cell: &str| match cell.trim().split_once('*') {
            Some((wide, text)) => format!("<td colspan=\"{wide}\">{text}</td>"),
            None => format!("<td>{}</td>", cell.trim()),
        };
        let row = |row: &&str| {
            let cells: String = row.split('|').map(cell).collect();
            format!("<tr>{cells}</tr>")
        };
        let rows: String = rows.iter().map(row).collect();
        format!("<html><body><p>{title}</p><table>{rows}</table></body></html>")
    }

    fn told(page: &str) -> Vec<Told> {
        read(page.as_bytes(), "EUR", day_of(2026, 10, 30))
    }

    fn value(all: &[Told], what: What, months: u32, end: NaiveDate) -> Option<Decimal> {
        let months = (months > 0).then_some(months);
        let mut all = all.iter();
        let told = all.find(|t| (t.what, t.months, t.end) == (what, months, end))?;
        assert!(!told.is_bare);
        Some(told.value)
    }

    #[test]
    fn columns_say_which_quarter_and_which_money_they_are_about() {
        let all = told(&page(
            "Consolidated statements of operations (in millions of euros)",
            &[
                "|3*Three months ended September 30,|2*Nine months ended September 30,",
                "|2025|2026|2026|2025|2026",
                "|€|€|US$|€|€",
                "Total revenue|1,000|1,200|1,400|2,900|3,500",
                "Cost of revenue|(400)|(450)|(520)|(1,200)|(1,300)",
                "Income tax expense|(50)|(60)|(70)|(150)|(170)",
                "Net income attributable to:",
                "Non-controlling interests|5|5|6|9|9",
                "Owners of the company|95|(115)|(121)|290|340",
            ],
        ));
        let (before, now) = (day_of(2025, 9, 30), day_of(2026, 9, 30));
        let of = |what, months, end| value(&all, what, months, end);
        assert_eq!(of(What::Revenue, 3, before), Some(dec!(1_000_000_000)));
        assert_eq!(of(What::Revenue, 3, now), Some(dec!(1_200_000_000)));
        assert_eq!(of(What::Revenue, 9, now), Some(dec!(3_500_000_000)));
        assert_eq!(of(What::Cost, 3, now), Some(dec!(450_000_000)));
        // Written as a cost like the others.
        assert_eq!(of(What::Taxes, 3, now), Some(dec!(60_000_000)));
        assert_eq!(of(What::Income, 3, before), Some(dec!(95_000_000)));
        assert_eq!(of(What::Income, 3, now), Some(dec!(-115_000_000)));
    }

    #[test]
    fn short_names_of_quarters_and_halves_are_known() {
        let all = told(&page(
            "Results in € million",
            &[
                "|Q3 2026|Q3 2025|% change|1H26|First half 2025",
                "Revenue|120|100|20|210|190",
                "Operating profit|30|20|50|40|35",
                "Net profit|20|10|100|30|25",
            ],
        ));
        let quarter = value(&all, What::Revenue, 3, day_of(2026, 9, 30));
        assert_eq!(quarter, Some(dec!(120_000_000)));
        let half = value(&all, What::Revenue, 6, day_of(2025, 6, 30));
        assert_eq!(half, Some(dec!(190_000_000)));
        // The change is not about any period.
        let sales = all.iter().filter(|t| t.what == What::Revenue);
        assert!(sales.clone().count() >= 3 && sales.into_iter().all(|t| t.value > dec!(99)));
    }

    #[test]
    fn owners_below_an_income_are_not_what_they_own() {
        let all = told(&page(
            "Consolidated income statement",
            &[
                "€ million|2*First Half",
                "(unaudited)|2026|2025(a)",
                "Turnover|25,623|25,506",
                "Total net profit|3,579|3,811",
                "Attributable to:",
                "Non-controlling interests|263|299",
                "Shareholders’ equity|3,316|3,512",
            ],
        ));
        let end = day_of(2026, 6, 30);
        let of = |what, months| value(&all, what, months, end);
        assert_eq!(of(What::Revenue, 6), Some(dec!(25_623_000_000)));
        assert_eq!(of(What::Income, 6), Some(dec!(3_316_000_000)));
        assert_eq!(of(What::Whole, 6), Some(dec!(3_579_000_000)));
        assert!(all.iter().all(|t| t.what != What::Equity));
    }

    #[test]
    fn a_title_in_a_table_of_its_own_belongs_to_the_next_one() {
        let title = "<table><tr><td>Consolidated balance sheets</td></tr><tr><td>September 30, \
                     2026 and 2025</td></tr><tr><td>(In Thousands of New Taiwan Dollars)</td></tr>\
                     </table>";
        let rows = [
            "|2026|2025",
            "Total assets|9,000|8,000",
            "Total liabilities|3,000|2,000",
        ];
        let all = told(&page(title, &rows));
        let assets = value(&all, What::Assets, 0, day_of(2026, 9, 30));
        assert_eq!(assets, Some(dec!(9_000_000)));
    }

    #[test]
    fn what_nobody_gave_a_unit_is_marked() {
        let rows = [
            "|Q3 2026|Q3 2025",
            "Net sales|14,522|13,909",
            "Net income|1,196|3,930",
        ];
        let all = told(&page("Key figures", &rows));
        let sales = all.iter().find(|t| t.what == What::Revenue).unwrap();
        assert!(sales.is_bare);
        assert_eq!(sales.value, dec!(14_522));
    }

    /// ASML files pictures of its tables, with the words in white below them.
    #[test]
    fn words_behind_a_picture_are_read_by_their_order() {
        let words = "ASML - Summary US GAAP Consolidated Statements of Operations \
            Three months ended, Nine months ended, Sep 28, Sep 27, Sep 28, Sep 27, \
            (unaudited, in millions €, except per share data) 2025 2026 2025 2026 \
            Net system sales 5,554.0 8,000.1 16,856.2 20,000.5 \
            Total net sales 7,516.0 11,662.0 22,949.3 29,756.0 \
            Total cost of sales (3,635.9) (5,300.0) (10,800.1) (13,900.0) \
            Gross profit 3,880.1 6,362.0 12,149.2 15,856.0 \
            Income tax expense (433.4) (900.0) (1,400.0) (2,000.0) \
            Net income 2,124.5 4,960.4 6,770.2 10,634.7 \
            Basic net income per ordinary share 5.49 12.93 17.38 27.60";
        let page = format!("<html><FONT size=1 style=\"color:white\">{words}</FONT></html>");
        let all = told(&page);
        let of = |what, months| value(&all, what, months, day_of(2026, 9, 27));
        assert_eq!(of(What::Revenue, 3), Some(dec!(11_662_000_000)));
        assert_eq!(of(What::Revenue, 9), Some(dec!(29_756_000_000)));
        assert_eq!(of(What::Taxes, 3), Some(dec!(900_000_000)));
        let income = all
            .iter()
            .filter(|t| matches!(t.what, What::Income | What::Whole));
        let income: Vec<_> = income
            .filter(|t| t.months == Some(3))
            .map(|t| t.value)
            .collect();
        assert_eq!(income, [dec!(2_124_500_000), dec!(4_960_400_000)]);
    }

    #[test]
    fn a_period_ends_with_the_month_whatever_the_day() {
        let told = Told {
            what: What::Revenue,
            months: Some(3),
            end: day_of(2026, 9, 27),
            value: dec!(1),
            is_bare: false,
        };
        assert_eq!(told.start(), Some(day_of(2026, 7, 1)));
    }

    /// What is read from downloaded pages:
    /// `VS_PAGES=dir VS_MONEY=EUR cargo test -p vs-data pages_tell -- --ignored --nocapture`
    #[test]
    #[ignore = "needs downloaded pages"]
    fn pages_tell() {
        let pages = std::fs::read_dir(std::env::var("VS_PAGES").unwrap()).unwrap();
        let money = std::env::var("VS_MONEY").unwrap_or_default();
        let until = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let mut pages: Vec<_> = pages.map(|page| page.unwrap().path()).collect();
        pages.sort();
        for path in pages {
            let Ok(page) = std::fs::read(&path) else {
                continue;
            };
            let told = read(&page, &money, until);
            println!("== {:?} {}", path.file_name().unwrap(), told.len());
            for t in told {
                println!("  {:?} {:?} {} {}", t.what, t.months, t.end, t.value);
            }
        }
    }
}
