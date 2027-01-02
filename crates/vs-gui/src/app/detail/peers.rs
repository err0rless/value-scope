//! Where a company stands among others in the same business. All numbers are from the figures of
//! all companies, which are made by the same rules for everybody. Nothing here is mixed with what
//! the page of the stock works out, as that compares other times.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use vs_core::screen::Row;
use vs_core::{Business, Country, Metric, Phrase, Symbol, is_english, phrase, tr};

use super::findings::{and, with};
use crate::ui::widgets::Trend;

/// Among fewer companies a rank says nothing.
pub const FEWEST: usize = 6;
/// How many others of about the same size are shown.
const NEAR: usize = 5;

/// What companies are compared by, in the order of the page: first those where people look for
/// the highest values. Not every market tells all of them.
const METRICS: [Metric; 7] = [
    Metric::RevenueGrowth,
    Metric::OperatingMargin,
    Metric::Roe,
    Metric::DividendYield,
    Metric::Per,
    Metric::Pbr,
    Metric::DebtRatio,
];

/// Where the stock is among the others by one figure.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub metric: Metric,
    /// What half of them have less than.
    pub middle: f64,
    /// Missing if the company doesn't tell it, or has none because of a loss.
    pub own: Option<Own>,
    /// How many of them have such a figure.
    pub count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Own {
    pub value: f64,
    /// How many are lower, and how many are higher.
    pub lower: usize,
    pub higher: usize,
    /// From 0 for the lowest of all to 1 for the highest. The middle is about half.
    pub place: f32,
}

impl Own {
    /// Clearly above or below the middle of all, or about there.
    pub fn level(&self) -> Trend {
        match self.place {
            place if place > 0.6 => Trend::Up,
            place if place < 0.4 => Trend::Down,
            _ => Trend::Flat,
        }
    }

    /// Counted from the nearer end: `가장 높음`, `3번째로 낮음`.
    pub fn rank(&self) -> String {
        let (before, word) = match self.lower < self.higher {
            true => (self.lower, tr!("낮음" as rank)),
            false => (self.higher, tr!("높음" as rank)),
        };
        match before {
            0 if is_english() => match self.lower < self.higher {
                true => "Lowest".into(),
                false => "Highest".into(),
            },
            before if is_english() => format!("{} {word}", ordinal(before + 1)),
            0 => format!("가장 {word}"),
            before => format!("{}번째로 {word}", before + 1),
        }
    }
}

/// `1st`, `22nd`, `113th`.
fn ordinal(number: usize) -> String {
    let end = match (number % 100, number % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{number}{end}")
}

/// A line of business with enough companies to compare.
#[derive(Clone, Debug)]
pub struct Group {
    pub name: String,
    /// How many companies belong to it, and how many of them have figures. Both with the stock
    /// itself.
    pub all: usize,
    pub count: usize,
    /// At least one.
    pub standings: Vec<Standing>,
    /// The stock with others of about the same size, the largest first.
    pub near: Vec<Row>,
    /// The stock itself, if it has figures.
    pub own: Option<Row>,
}

impl Group {
    pub fn standing(&self, metric: Metric) -> Option<&Standing> {
        self.standings.iter().find(|s| s.metric == metric)
    }

    /// How the stock compares with the middle of them, in one sentence. Of each subject the first
    /// figure counts that is known. `None` if there is none at all.
    pub fn words(&self) -> Option<String> {
        const SUBJECTS: [&[(Metric, Phrase)]; 3] = [
            &[
                (Metric::OperatingMargin, phrase!("이익률")),
                (Metric::Roe, phrase!("자본으로 버는 이익")),
            ],
            &[(Metric::RevenueGrowth, phrase!("매출 성장률" as inline))],
            &[
                (Metric::Per, phrase!("이익에 견준 주가")),
                (Metric::Pbr, phrase!("순자산에 견준 주가")),
            ],
        ];
        let level = |metric| Some(self.standing(metric)?.own?.level());
        let known = SUBJECTS.iter().filter_map(|all| {
            let mut all = all.iter();
            all.find_map(|(metric, name)| Some((name.get(), level(*metric)?)))
        });
        // What has the same answer needs it only once. A name that stood before the price would
        // read as a part of what that is measured against.
        let mut parts: Vec<(Trend, Vec<&str>)> = Vec::new();
        for (name, level) in known {
            match parts.iter_mut().find(|(other, _)| *other == level) {
                Some((_, names)) if is_english() => names.push(name),
                Some((_, names)) => names.insert(0, name),
                None => parts.push((level, vec![name])),
            }
        }
        let last = parts.len().checked_sub(1)?;
        if is_english() {
            return Some(words_in_english(&parts));
        }
        let parts = parts.iter().enumerate().map(|(i, (level, names))| {
            let word = match (level, i == last) {
                (Trend::Up, false) => "높고",
                (Trend::Up, true) => "높습니다.",
                (Trend::Down, false) => "낮고",
                (Trend::Down, true) => "낮습니다.",
                (Trend::Flat, false) => "비슷하고",
                (Trend::Flat, true) => "비슷합니다.",
            };
            format!("{} {word}", together(names))
        });
        let parts = parts.collect::<Vec<_>>().join(", ");
        Some(format!("이 업종의 중간과 견주면 {parts}"))
    }
}

/// `Compared with the industry median, margin is higher, and revenue growth is similar.`
fn words_in_english(parts: &[(Trend, Vec<&str>)]) -> String {
    let parts = parts.iter().map(|(level, names)| {
        let verb = match names.as_slice() {
            [_] => "is",
            [_, _] => "are",
            _ => "are all",
        };
        let word = match level {
            Trend::Up => "higher",
            Trend::Down => "lower",
            Trend::Flat => "similar",
        };
        format!("{} {verb} {word}", and(names))
    });
    let parts: Vec<String> = parts.collect();
    let all = match parts.as_slice() {
        [all @ .., last] if !all.is_empty() => format!("{}, and {last}", all.join(", ")),
        all => all.concat(),
    };
    format!("Compared with the industry median, {all}.")
}

/// `이익률은`, `매출 성장률과 이익률은`.
fn together(names: &[&str]) -> String {
    match names {
        [_, _, _, ..] => format!("{} 모두", with(&names.join(", "), "은", "는")),
        names => with(&and(names), "은", "는"),
    }
}

/// What [`Peers`] was made from.
struct Key {
    symbol: Symbol,
    rows: Arc<Vec<Row>>,
    businesses: Vec<usize>,
}

/// The lines of business of a stock, the narrowest first. They are worked out once, as thousands
/// of companies have to be looked through.
#[derive(Default)]
pub struct Peers {
    key: Option<Key>,
    groups: Vec<Group>,
}

impl Peers {
    pub fn update(&mut self, symbol: &Symbol, businesses: &[Business], rows: &Arc<Vec<Row>>) {
        let sizes: Vec<usize> = businesses.iter().map(|b| b.members.len()).collect();
        let is_same = self.key.as_ref().is_some_and(|key| {
            key.symbol == *symbol && Arc::ptr_eq(&key.rows, rows) && key.businesses == sizes
        });
        if is_same {
            return;
        }
        self.groups = groups(symbol, businesses, rows);
        self.key = Some(Key {
            symbol: symbol.clone(),
            rows: rows.clone(),
            businesses: sizes,
        });
    }

    pub fn groups(&self) -> &[Group] {
        &self.groups
    }
}

fn groups(symbol: &Symbol, businesses: &[Business], rows: &[Row]) -> Vec<Group> {
    let wanted: HashSet<&Symbol> = businesses.iter().flat_map(|b| &b.members).collect();
    let rows = rows.iter().filter(|row| wanted.contains(&row.symbol));
    let known: HashMap<&Symbol, &Row> = rows.map(|row| (&row.symbol, row)).collect();
    let mut seen: HashSet<Vec<&Symbol>> = HashSet::new();
    let mut groups = Vec::new();
    for business in businesses {
        let members = companies(symbol, business, &known);
        let mut names: Vec<&Symbol> = members.iter().map(|row| &row.symbol).collect();
        names.sort();
        // A wider one with nobody else in it is the same again.
        if members.len() >= FEWEST && seen.insert(names) {
            groups.extend(group(symbol, business, &members));
        }
    }
    groups
}

/// Every company once, whatever kinds of shares it has. The stock itself stays.
fn companies<'a>(
    symbol: &Symbol,
    business: &Business,
    known: &HashMap<&Symbol, &'a Row>,
) -> Vec<&'a Row> {
    let (own, others): (Vec<_>, Vec<_>) = business
        .members
        .iter()
        .filter_map(|member| known.get(member).copied())
        .partition(|row| row.symbol == *symbol);
    let mut seen = HashSet::new();
    let all = own.into_iter().chain(others);
    all.filter(|row| trace(row).is_none_or(|trace| seen.insert(trace)))
        .collect()
}

/// What two kinds of shares of a company have in common, whatever they cost. `None` if too little
/// is known to tell companies apart.
fn trace(row: &Row) -> Option<[Option<u64>; 5]> {
    const ALL: [Metric; 5] = [
        Metric::Roe,
        Metric::OperatingMargin,
        Metric::RevenueGrowth,
        Metric::DebtRatio,
        Metric::CurrentRatio,
    ];
    let all = ALL.map(|metric| row.values.get(metric).map(f64::to_bits));
    (all.iter().flatten().count() >= 3).then_some(all)
}

/// `None` if there is nothing to compare them by.
fn group(symbol: &Symbol, business: &Business, members: &[&Row]) -> Option<Group> {
    let is_korean = symbol.country() == Country::Kr;
    let told = METRICS.into_iter();
    let told = told.filter(|metric| !is_korean || metric.is_korean());
    let standings: Vec<Standing> = told
        .filter_map(|metric| standing(symbol, metric, members))
        .collect();
    (!standings.is_empty()).then(|| Group {
        name: business.name.clone(),
        all: business.members.len().max(members.len()),
        count: members.len(),
        standings,
        near: near(symbol, members).into_iter().cloned().collect(),
        own: members
            .iter()
            .find(|row| row.symbol == *symbol)
            .map(|row| (*row).clone()),
    })
}

/// `None` if too few of them have such a figure.
fn standing(symbol: &Symbol, metric: Metric, members: &[&Row]) -> Option<Standing> {
    let mut values: Vec<f64> = members
        .iter()
        .filter_map(|row| row.values.get(metric))
        .collect();
    if values.len() < FEWEST {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let count = values.len();
    let own = members.iter().find(|row| row.symbol == *symbol);
    let own = own.and_then(|row| row.values.get(metric)).map(|value| {
        let lower = values.partition_point(|other| *other < value);
        let higher = count - values.partition_point(|other| *other <= value);
        let equal = count - lower - higher;
        Own {
            value,
            lower,
            higher,
            place: (lower as f32 + (equal as f32 - 1.0) / 2.0) / (count as f32 - 1.0),
        }
    });
    let (half, is_even) = (count / 2, count.is_multiple_of(2));
    let middle = match is_even {
        true => (values[half - 1] + values[half]) / 2.0,
        false => values[half],
    };
    Some(Standing {
        metric,
        middle,
        own,
        count,
    })
}

/// The next larger and the next smaller ones. Without a size of its own, the largest.
fn near<'a>(symbol: &Symbol, members: &[&'a Row]) -> Vec<&'a Row> {
    let cap = |row: &Row| row.values.get(Metric::MarketCap);
    let mut sized: Vec<&Row> = members
        .iter()
        .copied()
        .filter(|r| cap(r).is_some())
        .collect();
    sized.sort_by(|a, b| cap(b).unwrap_or(0.0).total_cmp(&cap(a).unwrap_or(0.0)));
    let Some(own) = sized.iter().position(|row| row.symbol == *symbol) else {
        sized.truncate(NEAR);
        return sized;
    };
    let start = own.saturating_sub(NEAR / 2);
    let end = (start + NEAR + 1).min(sized.len());
    sized[end.saturating_sub(NEAR + 1)..end].to_vec()
}

/// Whether the company had a loss, which is why it has no PER. What its business earns only counts
/// where nobody knows what was left in the end.
pub fn is_loss(row: &Row) -> bool {
    let value = |metric| row.values.get(metric);
    let earned = value(Metric::Roe).or_else(|| value(Metric::OperatingMargin));
    value(Metric::Per).is_none() && earned.is_some_and(|earned| earned < 0.0)
}

#[cfg(test)]
mod tests {
    use vs_core::{Decimal, Values};

    use super::*;

    fn row(symbol: &str, values: &[(Metric, f64)]) -> Row {
        let mut all = Values::default();
        for (metric, value) in values {
            all.set(*metric, Some(*value));
        }
        Row {
            symbol: Symbol::new(symbol),
            name: symbol.into(),
            market: "NASDAQ".into(),
            price: Decimal::ONE,
            values: all,
            is_turned: false,
            as_of: None,
        }
    }

    /// Companies with a size, a PER and a margin that all grow with their number.
    fn rows(count: u32) -> Vec<Row> {
        let names = (0..count).map(|i| char::from(b'A' + i as u8).to_string());
        let rows = names.enumerate().map(|(i, name)| {
            let i = i as f64;
            row(
                &name,
                &[
                    (Metric::MarketCap, 1e12 * (i + 1.0)),
                    (Metric::Per, 10.0 + i),
                    (Metric::OperatingMargin, 0.1 * i),
                    (Metric::Roe, 0.2 + 0.01 * i),
                    (Metric::DebtRatio, 1.0 + i),
                ],
            )
        });
        rows.collect()
    }

    fn business(name: &str, depth: u32, rows: &[Row]) -> Business {
        Business {
            name: name.into(),
            depth,
            members: rows.iter().map(|row| row.symbol.clone()).collect(),
        }
    }

    fn of(group: &Group, metric: Metric) -> &Standing {
        let mut all = group.standings.iter();
        all.find(|standing| standing.metric == metric).unwrap()
    }

    #[test]
    fn every_company_has_its_place_among_the_others() {
        let rows = rows(7);
        let groups = groups(&Symbol::new("B"), &[business("반도체", 2, &rows)], &rows);
        let per = of(&groups[0], Metric::Per);
        assert_eq!((per.middle, per.count), (13.0, 7));
        let own = per.own.unwrap();
        assert_eq!((own.lower, own.higher), (1, 5));
        assert!((own.place - 1.0 / 6.0).abs() < 1e-6, "{}", own.place);
        // Nobody tells it.
        let has_growth = |s: &Standing| s.metric == Metric::RevenueGrowth;
        assert!(!groups[0].standings.iter().any(has_growth));
    }

    #[test]
    fn equal_ones_share_a_rank_and_stand_in_the_middle() {
        let same =
            |name: &str, cap: f64| row(name, &[(Metric::MarketCap, cap), (Metric::DebtRatio, 1.0)]);
        let all: Vec<Row> = ["A", "B", "C", "D", "E", "F"]
            .map(|name| same(name, 1.0))
            .into();
        let groups = groups(&Symbol::new("C"), &[business("은행", 1, &all)], &all);
        let own = of(&groups[0], Metric::DebtRatio).own.unwrap();
        assert_eq!((own.lower, own.higher, own.place), (0, 0, 0.5));
        assert_eq!(own.level(), Trend::Flat);
    }

    #[test]
    fn ranks_count_from_the_nearer_end() {
        let rows = rows(7);
        let rank = |symbol: &str| {
            let businesses = [business("반도체", 2, &rows)];
            let groups = groups(&Symbol::new(symbol), &businesses, &rows);
            of(&groups[0], Metric::Per).own.unwrap().rank()
        };
        let ranks = ["A", "B", "C", "E", "F", "G"].map(rank);
        let wanted = [
            "가장 낮음",
            "2번째로 낮음",
            "3번째로 낮음",
            "3번째로 높음",
            "2번째로 높음",
            "가장 높음",
        ];
        assert_eq!(ranks, wanted);
    }

    #[test]
    fn ranks_and_sentences_are_told_in_english() {
        vs_core::speak_here(vs_core::Language::English);
        assert_eq!(
            [1, 2, 3, 4, 11, 12, 13, 21, 102, 111].map(ordinal),
            [
                "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "102nd", "111th"
            ]
        );
        let rank = |lower, higher| {
            let (value, place) = (1.0, 0.5);
            Own {
                value,
                lower,
                higher,
                place,
            }
            .rank()
        };
        assert_eq!([rank(0, 5), rank(5, 0)], ["Lowest", "Highest"]);
        assert_eq!([rank(2, 5), rank(5, 1)], ["3rd lowest", "2nd highest"]);
        let (up, flat, down) = (Trend::Up, Trend::Flat, Trend::Down);
        for (parts, wanted) in [
            (vec![(up, vec!["margin"])], "margin is higher."),
            (
                vec![
                    (up, vec!["margin", "revenue growth"]),
                    (down, vec!["price to earnings"]),
                ],
                "margin and revenue growth are higher, and price to earnings is lower.",
            ),
            (
                vec![(up, vec!["a"]), (flat, vec!["b"]), (down, vec!["c"])],
                "a is higher, b is similar, and c is lower.",
            ),
            (
                vec![(flat, vec!["a", "b", "c"])],
                "a, b and c are all similar.",
            ),
        ] {
            let wanted = format!("Compared with the industry median, {wanted}");
            assert_eq!(words_in_english(&parts), wanted);
        }
    }

    #[test]
    fn a_sentence_says_everything_only_once() {
        let words = |values: [Option<f64>; 4]| {
            let [margin, growth, per, pbr] = values;
            let metrics = [
                Metric::OperatingMargin,
                Metric::RevenueGrowth,
                Metric::Per,
                Metric::Pbr,
            ];
            let mut all = Vec::new();
            for i in 0..9 {
                let values = metrics.map(|metric| (metric, 0.1 * f64::from(i)));
                all.push(row(&format!("R{i}"), &values));
            }
            let mut own = row("OWN", &[]);
            for (metric, value) in metrics.into_iter().zip([margin, growth, per, pbr]) {
                own.values.set(metric, value);
            }
            all.push(own);
            let businesses = [business("반도체", 2, &all)];
            groups(&Symbol::new("OWN"), &businesses, &all)[0].words()
        };
        let start = "이 업종의 중간과 견주면";
        let (low, middle, high) = (Some(0.0), Some(0.41), Some(2.0));
        assert_eq!(
            words([high, high, low, None]).unwrap(),
            format!("{start} 매출 성장률과 이익률은 높고, 이익에 견준 주가는 낮습니다.")
        );
        assert_eq!(
            words([high, low, high, None]).unwrap(),
            format!("{start} 이익에 견준 주가와 이익률은 높고, 매출 성장률은 낮습니다.")
        );
        assert_eq!(
            words([low, middle, high, None]).unwrap(),
            format!("{start} 이익률은 낮고, 매출 성장률은 비슷하고, 이익에 견준 주가는 높습니다.")
        );
        assert_eq!(
            words([low, low, low, None]).unwrap(),
            format!("{start} 이익에 견준 주가, 매출 성장률, 이익률은 모두 낮습니다.")
        );
        // A loss has no PER, and what nobody tells is left out.
        assert_eq!(
            words([low, None, None, high]).unwrap(),
            format!("{start} 이익률은 낮고, 순자산에 견준 주가는 높습니다.")
        );
        assert_eq!(words([None; 4]), None);
    }

    #[test]
    fn a_few_companies_are_no_business() {
        let all = rows(20);
        let businesses = [
            business("아주 좁은", 3, &all[..5]),
            business("좁은", 2, &all[..8]),
            business("같은 회사들", 1, &all[..8]),
            business("넓은", 0, &all),
        ];
        let groups = groups(&Symbol::new("A"), &businesses, &all);
        let names: Vec<&str> = groups.iter().map(|group| group.name.as_str()).collect();
        assert_eq!(names, ["좁은", "넓은"]);
        // Those without figures don't count.
        let few = super::groups(&Symbol::new("A"), &businesses[1..2], &all[..5]);
        assert!(few.is_empty());
    }

    #[test]
    fn rivals_are_about_as_large() {
        let all = rows(20);
        let near = |symbol: &str| {
            let businesses = [business("넓은", 0, &all)];
            let groups = groups(&Symbol::new(symbol), &businesses, &all);
            let names = groups[0].near.iter().map(|row| row.symbol.to_string());
            names.collect::<String>()
        };
        // The largest first, and as many at both ends.
        assert_eq!(near("J"), "LKJIHG");
        assert_eq!(near("T"), "TSRQPO");
        assert_eq!(near("A"), "FEDCBA");
        // One that isn't among them has the largest.
        assert_eq!(near("X"), "TSRQP");
    }

    #[test]
    fn another_kind_of_share_is_no_rival() {
        let mut all = rows(8);
        let mut other = all[3].clone();
        other.symbol = Symbol::new("D.B");
        other.values.set(Metric::MarketCap, Some(3.9e12));
        all.push(other);
        let businesses = [business("검색", 1, &all)];
        for symbol in ["D", "D.B"] {
            let groups = groups(&Symbol::new(symbol), &businesses, &all);
            assert_eq!(groups[0].count, 8);
            let names: Vec<_> = groups[0].near.iter().map(|r| r.symbol.as_str()).collect();
            let has = |name: &str| names.contains(&name);
            assert!(has(symbol) && !(has("D") && has("D.B")), "{names:?}");
        }
    }

    #[test]
    fn korean_companies_have_no_rows_that_nobody_can_fill() {
        let all = vs_core::sample::screening();
        let symbol = Symbol::new("005930");
        let groups = groups(&symbol, &vs_core::sample::sectors(&symbol), &all.rows);
        let metrics = groups[0].standings.iter().map(|s| s.metric);
        assert!(metrics.into_iter().all(Metric::is_korean));
        let apple = Symbol::new("AAPL");
        let groups = super::groups(&apple, &vs_core::sample::sectors(&apple), &all.rows);
        assert_eq!(groups[0].standings.len(), METRICS.len());
    }

    #[test]
    fn a_loss_has_no_rank_and_says_why() {
        let mut all = rows(8);
        all[2].values.set(Metric::Per, None);
        all[2].values.set(Metric::Roe, Some(-0.1));
        let groups = groups(&Symbol::new("C"), &[business("바이오", 1, &all)], &all);
        let per = of(&groups[0], Metric::Per);
        assert_eq!((per.own, per.count), (None, 7));
        let own = groups[0].near.iter().find(|r| r.symbol.as_str() == "C");
        assert!(is_loss(own.unwrap()));
        assert!(!is_loss(&all[3]));
        // What nobody knows is no loss.
        all[3].values.set(Metric::Per, None);
        assert!(!is_loss(&all[3]));
        // Something else has made up for what its business lost.
        all[3].values.set(Metric::OperatingMargin, Some(-0.1));
        assert!(!is_loss(&all[3]));
        all[3].values.set(Metric::Roe, None);
        assert!(is_loss(&all[3]));
    }

    #[test]
    fn they_are_worked_out_again_when_something_has_changed() {
        let all = Arc::new(rows(8));
        let businesses = [business("반도체", 2, &all)];
        let mut peers = Peers::default();
        peers.update(&Symbol::new("A"), &businesses, &all);
        peers.groups[0].count = 99;
        peers.update(&Symbol::new("A"), &businesses, &all);
        assert_eq!(peers.groups()[0].count, 99, "worked out for nothing");
        peers.update(&Symbol::new("A"), &businesses, &Arc::new(rows(8)));
        assert_eq!(peers.groups()[0].count, 8);
        peers.update(&Symbol::new("A"), &[], &all);
        assert!(peers.groups().is_empty());
    }
}
