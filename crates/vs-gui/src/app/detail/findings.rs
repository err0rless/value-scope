//! What the figures of a company say about five subjects, each in one plain sentence. Fixed rules
//! make them from what the company has published and what its stock costs. A company is only
//! compared with its own past here, what can't be known is said to be unknown, and nothing tells
//! anybody what to do about it.

use vs_core::chrono::NaiveDate;
use vs_core::{
    Currency, Decimal, Figures, Fundamentals, Part, Phrase, is_english, phrase, tr, trf,
};

use crate::app::figures::course::{Course, Courses};
use crate::app::figures::kind::{Kind, Value};
use crate::chart::past;
use crate::format;
use crate::ui::widgets::Trend;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Subject {
    /// What the stock costs, measured against what the company earns.
    #[default]
    Price,
    Growth,
    Profit,
    /// Whether it can pay what it owes.
    Safety,
    /// What its owners get.
    Owners,
}

impl Subject {
    /// In the order of the page.
    pub const ALL: [Self; 5] = [
        Self::Price,
        Self::Growth,
        Self::Profit,
        Self::Safety,
        Self::Owners,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Price => tr!("가격", "Price"),
            Self::Growth => tr!("성장", "Growth"),
            Self::Profit => tr!("수익성", "Profitability"),
            Self::Safety => tr!("재무 안전", "Financial health"),
            Self::Owners => tr!("주주환원", "Shareholder returns"),
        }
    }
}

/// A figure that a sentence is made from.
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    pub name: String,
    pub value: String,
    /// What explains it, if it is one that the page of the stock has as well.
    pub kind: Option<Kind>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// The answer in a word or two. `None` if nobody can tell.
    pub verdict: Option<String>,
    /// The same as a sentence, or why there is no answer.
    pub words: String,
    /// Three at most.
    pub figures: Vec<Figure>,
}

impl Finding {
    fn new(
        verdict: impl Into<String>,
        words: String,
        figures: impl IntoIterator<Item = Option<Figure>>,
    ) -> Self {
        Self {
            verdict: Some(verdict.into()),
            words,
            figures: figures.into_iter().flatten().collect(),
        }
    }

    fn unknown(why: impl Into<String>) -> Self {
        Self {
            verdict: None,
            words: why.into(),
            figures: Vec::new(),
        }
    }
}

/// What the figures say about a subject. `courses` is missing if there are no prices of earlier
/// days.
pub fn of(subject: Subject, f: &Fundamentals, courses: Option<&Courses>) -> Finding {
    match subject {
        Subject::Price => price(f, courses),
        Subject::Growth => growth(f),
        Subject::Profit => profit(f),
        Subject::Safety => safety(f),
        Subject::Owners => owners(f),
    }
}

/// What to know first, in two sentences at most: how the business goes, and what the market pays
/// for it.
pub fn headline(f: &Fundamentals, courses: Option<&Courses>) -> String {
    let business = business(f).map(str::to_owned);
    let other = valued(f, courses).or_else(|| {
        let verdict = safety(f).verdict?;
        let is = |word: Phrase| verdict == word.get();
        let words = match () {
            () if is(MORE_CASH) => tr!(
                "가진 현금이 빚보다 많습니다.",
                "It has more cash than debt."
            ),
            () if is(LIGHT) => tr!("빚 부담은 작습니다.", "Its debt burden is light."),
            () if is(HEAVY) => tr!("빚 부담이 큽니다.", "Its debt burden is heavy."),
            () => return None,
        };
        Some(words.to_owned())
    });
    let all: Vec<String> = [business, other].into_iter().flatten().collect();
    match all.is_empty() {
        true => tr!(
            "아직 견줄 만한 실적이 없습니다.",
            "There are no results to compare yet."
        )
        .into(),
        false => all.join("\n"),
    }
}

// --- Words ----------------------------------------------------------------------

/// A word with the particle that fits it. Only Korean has those.
pub fn with(word: &str, with_final: &'static str, without: &'static str) -> String {
    format!("{word}{}", format::particle(word, with_final, without))
}

/// `배당과 자사주 매입`, and with more of them `매출, 영업이익과 순이익`.
pub fn and(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).into(),
        [all @ .., last] if is_english() => format!("{} and {last}", all.join(", ")),
        [all @ .., last] => format!("{} {last}", with(&all.join(", "), "과", "와")),
    }
}

/// The year and the month that a period ends with. `None` for the last four quarters.
pub fn end_of(figures: &Figures) -> Option<(i32, i32)> {
    let period = figures.period.as_str();
    let (year, month) = period.split_once('.').unwrap_or((period, "12"));
    Some((year.parse().ok()?, month.parse().ok()?))
}

fn year_of(figures: &Figures) -> Option<String> {
    let year = end_of(figures)?.0;
    Some(trf!("{year}년", "FY{year}"))
}

/// The same for a sentence. Not every business year ends with the year that it is called by.
fn business_year(figures: &Figures) -> Option<String> {
    Some(match end_of(figures)? {
        (year, 12) => trf!("{year}년", "FY{year}"),
        (year, month) => {
            let end = format::month(month.unsigned_abs());
            trf!("{year}년({month}월 결산)", "FY{year} (ended {end})")
        }
    })
}

/// What the earnings of now are about.
fn time(f: &Fundamentals) -> String {
    year_of(&f.latest).unwrap_or(tr!("최근 1년", "the last year").into())
}

/// The same as the end of an English sentence: `over the last year`, `in FY2025`.
fn during(f: &Fundamentals) -> String {
    match year_of(&f.latest) {
        Some(year) => format!("in {year}"),
        None => "over the last year".into(),
    }
}

/// How much time has passed, as a part of a sentence: `4년 3개월`, `4 years 3 months`, and `year`
/// for a single one.
pub fn span(from: NaiveDate, to: NaiveDate) -> String {
    let time = format::duration(from, to);
    if !is_english() {
        return time;
    }
    let (words, count) = (time.split(' ').collect::<Vec<_>>(), time.as_str());
    let is_single = matches!(count, "1 yr" | "1 mo");
    let all = words.chunks(2).map(|pair| {
        let [number, unit] = pair else {
            return pair.concat();
        };
        let unit = match *unit {
            "yr" => "year",
            _ => "month",
        };
        match *number {
            _ if is_single => unit.into(),
            "1" => format!("1 {unit}"),
            number => format!("{number} {unit}s"),
        }
    });
    all.collect::<Vec<_>>().join(" ")
}

/// Less than something, as a part of a sentence. Alone it is a sign.
pub fn in_words(part: &str) -> String {
    match part.strip_prefix('<') {
        Some(part) => format!("less than {part}"),
        None => part.into(),
    }
}

fn hundred(currency: Currency) -> &'static str {
    match currency {
        Currency::Krw => tr!("100원", "₩100"),
        Currency::Usd => tr!("100달러", "$100"),
    }
}

/// A part of a hundred: 0.257 is `26달러`, and 0.0257 is `2.6달러`. Everybody has an idea of that,
/// and the figures below tell more.
fn of_hundred(currency: Currency, part: Decimal) -> String {
    const TENTH: Decimal = Decimal::from_parts(1, 0, 0, false, 1);
    let value = part.abs().saturating_mul(Decimal::ONE_HUNDRED);
    if is_english() {
        return match (value, currency) {
            (value, _) if value.is_zero() => format::amount(currency, value),
            (value, Currency::Krw) if value < TENTH => "less than ₩0.1".into(),
            (value, Currency::Usd) if value < TENTH => "less than $0.10".into(),
            (value, Currency::Krw) => {
                format!(
                    "₩{}",
                    format::number(value, u32::from(value < Decimal::TEN))
                )
            }
            // Nobody writes a single digit of the cents.
            (value, Currency::Usd) => {
                let places = if value < Decimal::TEN { 2 } else { 0 };
                format!("${}", format::number(value, places))
            }
        };
    }
    let unit = match currency {
        Currency::Krw => "원",
        Currency::Usd => "달러",
    };
    let places = match value {
        value if value.is_zero() => 0,
        value if value < TENTH => return format!("0.1{unit} 미만"),
        value => u32::from(value < Decimal::TEN),
    };
    format!("{}{unit}", format::number(value, places))
}

/// How many times something is another, with three digits: `20.9배`.
fn times(value: Decimal) -> String {
    trf!("{}배", "{}x", past::short(format::float(value)))
}

/// 0.628 is `63%`.
pub fn whole_percent(share: Decimal) -> String {
    let share = share.saturating_mul(Decimal::ONE_HUNDRED);
    match share > Decimal::ZERO && share < Decimal::ONE {
        true => tr!("1% 미만", "<1%").into(),
        false => format!("{}%", format::number(share, 0)),
    }
}

fn is_above_zero(value: &Decimal) -> bool {
    *value > Decimal::ZERO
}

fn known(kind: Kind, f: &Fundamentals) -> Option<Decimal> {
    match kind.value(f) {
        Value::Known(value) => Some(value),
        Value::Word(..) | Value::Unknown => None,
    }
}

/// As the page of the stock says it. Nothing if it is unknown: the sentence tells why then.
fn figure(kind: Kind, f: &Fundamentals) -> Option<Figure> {
    let value = match kind.value(f) {
        Value::Known(value) => kind.text(f.currency, value),
        Value::Word(word, _) => word.into(),
        Value::Unknown => return None,
    };
    Some(Figure {
        name: kind.name().into(),
        value,
        kind: Some(kind),
    })
}

fn named(name: impl Into<String>, value: String) -> Option<Figure> {
    Some(Figure {
        name: name.into(),
        value,
        kind: None,
    })
}

// --- What it costs --------------------------------------------------------------

/// Where something is among the same of earlier days: lower or higher than on two days of three,
/// or somewhere between.
pub fn level(rank: Decimal) -> Trend {
    let thrice = rank.saturating_mul(Decimal::from(3));
    match thrice {
        thrice if thrice < Decimal::ONE => Trend::Down,
        thrice if thrice > Decimal::TWO => Trend::Up,
        _ => Trend::Flat,
    }
}

/// The same as the end of a sentence.
fn level_name(level: Trend) -> &'static str {
    match level {
        Trend::Up => tr!("높은 편", "on the high side"),
        Trend::Down => tr!("낮은 편", "on the low side"),
        Trend::Flat => tr!("중간쯤", "around the middle"),
    }
}

/// What the price is measured against. A loss is no measure, and equity that is gone is none
/// either. A missing PER is no reason to go on with something else.
fn measure(f: &Fundamentals) -> Option<(Kind, Decimal)> {
    let all: &[Kind] = match f.is_loss() {
        true => &[Kind::Pbr, Kind::Psr],
        false => &[Kind::Per],
    };
    all.iter().find_map(|kind| Some((*kind, known(*kind, f)?)))
}

/// What the sentence about the price is made from.
pub fn measured(f: &Fundamentals) -> Option<Kind> {
    measure(f).map(|(kind, _)| kind)
}

fn price(f: &Fundamentals, courses: Option<&Courses>) -> Finding {
    let Some((kind, now)) = measure(f) else {
        return Finding::unknown(match f.is_loss() {
            true => tr!("적자라서 이익과는 견줄 수 없고, 순자산과 매출은 알 수 없습니다.", "After a loss there are no earnings to compare the price with, and book value and revenue are unknown.").into(),
            false => Kind::Per.why_unknown(f),
        });
    };
    // The business itself may have earned something.
    let loss = match f.latest.operating_income.is_some_and(|v| is_above_zero(&v)) {
        true => tr!("순손실이 나서", "Because of a net loss,"),
        false => tr!("적자라서", "Because the company is losing money,"),
    };
    let (front, base) = match (kind, f.equity) {
        (Kind::Pbr, _) => (
            trf!(
                "{loss} 순자산과 견줍니다. ",
                "{loss} the price is measured against book value. "
            ),
            tr!("순자산", "book value"),
        ),
        (Kind::Psr, Some(_)) => (
            trf!(
                "{loss} 이익과 견줄 수 없고 순자산도 남지 않아, 매출과 견줍니다. ",
                "{loss} earnings can't be used, and no book value is left, so the price is measured against revenue. "
            ),
            tr!("1년 매출", "annual revenue"),
        ),
        (Kind::Psr, None) => (
            trf!(
                "{loss} 이익과 견줄 수 없고 순자산은 알 수 없어, 매출과 견줍니다. ",
                "{loss} earnings can't be used, and book value is unknown, so the price is measured against revenue. "
            ),
            tr!("1년 매출", "annual revenue"),
        ),
        _ => (String::new(), tr!("1년 이익", "annual earnings")),
    };
    let costs = trf!(
        "{front}지금 주가는 {base}의 {}",
        "{front}The stock trades at {} {base}",
        times(now)
    );
    let Some(Course { past, .. }) = courses.and_then(|courses| courses.of(kind)) else {
        let why = match courses {
            // Nobody works that out for earlier days.
            _ if kind == Kind::Psr => "",
            None => tr!(
                " 지난 시세가 없어 예전과는 견줄 수 없습니다.",
                " Without past prices this can't be compared with earlier times."
            ),
            Some(_) => tr!(
                " 기록이 짧아 예전과는 견줄 수 없습니다.",
                " The history is too short to compare this with earlier times."
            ),
        };
        return Finding {
            figures: figure(kind, f).into_iter().collect(),
            ..Finding::unknown(trf!("{costs}입니다.{why}", "{costs}.{why}"))
        };
    };
    let level = level(past.rank);
    let time = span(past.from, past.to);
    Finding::new(
        match level {
            Trend::Up => tr!("예전보다 높은 편", "High vs. past"),
            Trend::Down => tr!("예전보다 낮은 편", "Low vs. past"),
            Trend::Flat => tr!("예전의 중간쯤", "Mid-range"),
        },
        trf!(
            "{costs}로, 지난 {time} 가운데 {}입니다.",
            "{costs}, {} for the past {time}.",
            level_name(level)
        ),
        [
            figure(kind, f),
            named(tr!("예전 중간값", "Past median"), times(past.middle)),
            named(
                tr!("지금보다 낮았던 날", "Days lower than now"),
                whole_percent(past.rank),
            ),
        ],
    )
}

/// The same in short, for the headline.
fn valued(f: &Fundamentals, courses: Option<&Courses>) -> Option<String> {
    let (kind, _) = measure(f)?;
    let Course { past, .. } = courses?.of(kind)?;
    let base = match kind {
        Kind::Pbr => tr!("순자산", "book value"),
        _ => tr!("이익", "earnings"),
    };
    let time = match (past.to - past.from).num_days() / 365 {
        0 => span(past.from, past.to),
        1 if is_english() => "year".into(),
        years => trf!("{years}년", "{years} years"),
    };
    let level = level_name(level(past.rank));
    Some(trf!(
        "{base}에 견준 주가는 지난 {time} 가운데 {level}입니다.",
        "Relative to {base}, the stock is {level} for the past {time}."
    ))
}

// --- How it grows ---------------------------------------------------------------

/// How something has changed from one period to a later one.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    /// By that part: 0.12 is 12 %.
    Up(Decimal),
    Down(Decimal),
    Same,
    /// From a loss to a profit, and the other way around.
    Recovered,
    Lost,
    /// One loss after the other. A rate would say nothing.
    LessLoss,
    MoreLoss,
}

/// Less than 2 % is no change worth a word.
const SMALL: Decimal = Decimal::from_parts(2, 0, 0, false, 2);

impl Change {
    fn of(before: Option<Decimal>, now: Option<Decimal>) -> Option<Self> {
        let (before, now) = (before?, now?);
        let is_loss = |value: Decimal| value < Decimal::ZERO;
        Some(match (is_loss(before), is_loss(now)) {
            (true, true) if now > before => Self::LessLoss,
            (true, true) => Self::MoreLoss,
            (true, false) => Self::Recovered,
            (false, true) => Self::Lost,
            (false, false) => {
                let rate = now.checked_sub(before)?.checked_div(before)?;
                match rate {
                    rate if rate >= SMALL => Self::Up(rate),
                    rate if rate <= -SMALL => Self::Down(-rate),
                    _ => Self::Same,
                }
            }
        })
    }

    fn way(self) -> Trend {
        match self {
            Self::Up(_) | Self::Recovered | Self::LessLoss => Trend::Up,
            Self::Down(_) | Self::Lost | Self::MoreLoss => Trend::Down,
            Self::Same => Trend::Flat,
        }
    }

    fn is_from_loss(self) -> bool {
        matches!(self, Self::Recovered | Self::LessLoss | Self::MoreLoss)
    }

    /// What has happened, as a sentence without its end.
    fn stem(self) -> String {
        if is_english() {
            return self.verb(None);
        }
        match self {
            // Three times as much is easier than 200 % more.
            Self::Up(rate) if rate >= Decimal::ONE => {
                format!("{}로 늘었", times(rate.saturating_add(Decimal::ONE)))
            }
            Self::Up(rate) => format!("{} 늘었", format::percent(rate)),
            Self::Down(rate) => format!("{} 줄었", format::percent(rate)),
            Self::Same => "비슷했".into(),
            Self::Recovered => "흑자로 돌아섰".into(),
            Self::Lost => "적자로 돌아섰".into(),
            // It is about the loss then.
            Self::LessLoss => "줄었".into(),
            Self::MoreLoss => "커졌".into(),
        }
    }

    /// The same with what it is compared with.
    fn stem_since(self, time: &str) -> String {
        if is_english() {
            return self.verb(Some(time));
        }
        let stem = self.stem();
        match self {
            Self::Same => format!("{} {stem}", with(time, "과", "와")),
            Self::Recovered | Self::Lost => stem,
            _ => format!("{time}보다 {stem}"),
        }
    }

    /// The same in English, behind what has changed: `rose 12.0% from the year before`.
    fn verb(self, since: Option<&str>) -> String {
        let (words, link) = match self {
            Self::Up(rate) if rate >= Decimal::ONE => {
                let times = times(rate.saturating_add(Decimal::ONE));
                match since {
                    Some(time) => return format!("grew to {times} the level of {time}"),
                    None => return format!("grew to {times}"),
                }
            }
            Self::Up(rate) => (format!("rose {}", format::percent(rate)), "from"),
            Self::Down(rate) => (format!("fell {}", format::percent(rate)), "from"),
            Self::Same => ("was about the same".into(), "as"),
            Self::Recovered => return "turned positive".into(),
            Self::Lost => return "turned negative".into(),
            // It is about the loss then.
            Self::LessLoss => ("narrowed".into(), "from"),
            Self::MoreLoss => ("widened".into(), "from"),
        };
        match since {
            Some(time) => format!("{words} {link} {time}"),
            None => words,
        }
    }

    /// As a figure.
    fn text(self) -> String {
        match self {
            Self::Up(rate) => format::growth(rate),
            Self::Down(rate) => format::growth(-rate),
            Self::Same => tr!("비슷함", "Little change").into(),
            Self::Recovered => tr!("흑자 전환", "To profit").into(),
            Self::Lost => tr!("적자 전환", "To loss").into(),
            Self::LessLoss => tr!("적자 감소", "Loss narrowed").into(),
            Self::MoreLoss => tr!("적자 확대", "Loss widened").into(),
        }
    }
}

/// What a company earns: with its business if it tells that, or else what is left in the end.
struct Earned {
    name: Phrase,
    loss: Phrase,
    part: Part,
    /// The share of sales that is left.
    margin: Part,
    kind: Kind,
}

static EARNED: [Earned; 2] = [
    Earned {
        name: phrase("영업이익", "Operating income"),
        loss: phrase("영업손실", "Operating loss"),
        part: |f| f.operating_income,
        margin: |f| f.margin(|f| f.operating_income),
        kind: Kind::OperatingMargin,
    },
    Earned {
        name: phrase("순이익", "Net income"),
        loss: phrase("순손실", "Net loss"),
        part: |f| f.net_income,
        margin: |f| f.margin(|f| f.net_income),
        kind: Kind::NetMargin,
    },
];

/// What has changed between two periods. At least one of both is known.
struct Steps {
    sales: Option<Change>,
    earned: Option<(&'static Earned, Change)>,
}

impl Steps {
    fn of(before: &Figures, now: &Figures) -> Option<Self> {
        let of = |part: Part| Change::of(part(before), part(now));
        let steps = Self {
            sales: of(|f| f.revenue),
            earned: EARNED.iter().find_map(|all| Some((all, of(all.part)?))),
        };
        (steps.sales.is_some() || steps.earned.is_some()).then_some(steps)
    }

    /// The last business year against the one before.
    fn year(f: &Fundamentals) -> Option<Self> {
        let [.., before, last] = f.years.as_slice() else {
            return None;
        };
        // One between them may be missing, and weeks may shift the end by a month.
        let months = |f| end_of(f).map(|(year, month)| 12 * year + month);
        let apart = months(last)? - months(before)?;
        (11..=13).contains(&apart).then_some(())?;
        Self::of(before, last)
    }

    /// The last quarter against the same one of the year before.
    fn quarter(f: &Fundamentals) -> Option<Self> {
        // Whether the quarters fit together.
        f.quarter_growth(|_| Some(Decimal::ONE))?;
        match f.quarters.as_slice() {
            [.., before, _, _, _, last] => Self::of(before, last),
            _ => None,
        }
    }
}

/// What the sales of the last quarter did, if they went the other way than those of the year.
/// That is what matters now.
fn turn(year: &Steps, quarter: Option<&Steps>) -> Option<Change> {
    let (before, now) = (year.sales?, quarter?.sales?);
    let ways = (before.way(), now.way());
    let is_turn = matches!(ways, (Trend::Up, Trend::Down) | (Trend::Down, Trend::Up));
    is_turn.then_some(now)
}

fn growth(f: &Fundamentals) -> Finding {
    const BEFORE: Phrase = phrase("한 해 전", "the year before");
    let quarter = Steps::quarter(f);
    let Some(steps) = Steps::year(f) else {
        return lately(f, quarter);
    };
    let turn = turn(&steps, quarter.as_ref());
    let last = f.years.last();
    let named_year = last
        .and_then(year_of)
        .unwrap_or(tr!("지난해", "Last FY").into());
    let when = last
        .and_then(business_year)
        .unwrap_or(tr!("지난 사업연도", "the last fiscal year").into());
    let words = match (steps.sales, &steps.earned, turn) {
        (Some(sales), _, Some(turn)) => trf!(
            "매출은 {}지만, 최근 분기에는 {}습니다.",
            "revenue {}, but in the last quarter it {}.",
            sales.stem_since(&BEFORE),
            turn.stem_since(tr!("1년 전 같은 때", "the same quarter a year earlier"))
        ),
        (Some(sales), Some((earned, change)), None) => both(sales, earned, *change, &BEFORE),
        (Some(sales), None, None) => {
            trf!("매출은 {}습니다.", "revenue {}.", sales.stem_since(&BEFORE))
        }
        (None, Some((earned, change)), _) => {
            trf!(
                "{} {}습니다.",
                "{} {}.",
                about(earned, *change),
                change.stem_since(&BEFORE)
            )
        }
        // There are no such steps.
        (None, None, _) => return lately(f, quarter),
    };
    let verdict = match turn.map(Change::way) {
        Some(Trend::Up) => tr!("최근 늘어남", "Up lately"),
        Some(_) => tr!("최근 줄어듦", "Down lately"),
        None => pace(&steps),
    };
    let recent = quarter.and_then(|quarter| {
        named(
            tr!("최근 분기 매출", "Last quarter revenue"),
            quarter.sales?.text(),
        )
    });
    let average = || {
        let (rate, years) = f.yearly_growth(|f| f.revenue)?;
        named(
            trf!("{years}년 연평균 매출", "Revenue, {years}-yr avg"),
            format::growth(rate),
        )
    };
    Finding::new(
        verdict,
        trf!("{when} {words}", "In {when}, {words}"),
        [
            steps.sales.and_then(|change| {
                named(
                    trf!("{named_year} 매출", "{named_year} revenue"),
                    change.text(),
                )
            }),
            steps
                .earned
                .and_then(|(earned, change)| named(earned.name, change.text())),
            recent.or_else(average),
        ],
    )
}

/// What can be said without two business years.
fn lately(f: &Fundamentals, quarter: Option<Steps>) -> Finding {
    let Some(sales) = quarter.and_then(|quarter| quarter.sales) else {
        return Finding::unknown(match f.years.len() {
            0 | 1 => tr!(
                "두 사업연도의 실적이 있어야 늘었는지 알 수 있습니다.",
                "It takes results of two fiscal years to tell whether it has grown."
            ),
            _ => tr!(
                "공시에서 견줄 매출과 이익을 찾지 못했습니다.",
                "No revenue or profit to compare was found in the filings."
            ),
        });
    };
    let steps = Steps {
        sales: Some(sales),
        earned: None,
    };
    Finding::new(
        pace(&steps),
        trf!(
            "최근 분기 매출은 {}습니다.",
            "Revenue in the last quarter {}.",
            sales.stem_since(tr!("1년 전 같은 때", "the same quarter a year earlier"))
        ),
        [named(
            tr!("최근 분기 매출", "Last quarter revenue"),
            sales.text(),
        )],
    )
}

/// A loss has a name of its own.
fn about(earned: &Earned, change: Change) -> String {
    let name = match change {
        Change::LessLoss | Change::MoreLoss => earned.loss,
        _ => earned.name,
    };
    if is_english() {
        return name.to_lowercase();
    }
    with(&name, "은", "는")
}

/// Sales and what is earned in one sentence.
fn both(sales: Change, earned: &Earned, change: Change, before: &str) -> String {
    let (name, than) = (earned.name, sales.stem_since(before));
    if is_english() {
        let what = about(earned, change);
        let link = match (sales.way(), change.way()) {
            (Trend::Flat, Trend::Flat) => {
                return format!("revenue and {what} were about the same as {before}.");
            }
            (Trend::Up, Trend::Down) | (Trend::Down, Trend::Up) => ", but",
            _ => " and",
        };
        return format!("revenue {than}{link} {what} {}.", change.stem());
    }
    match (sales, change) {
        (Change::Same, Change::Same) => format!("매출과 {name} 모두 {than}습니다."),
        // It went the same way, which needs to be said only once.
        (Change::Up(more), Change::Up(_)) if more < Decimal::ONE => {
            let much = format::percent(more);
            format!(
                "매출은 {before}보다 {much}, {name}은 {}습니다.",
                change.stem()
            )
        }
        (Change::Down(less), Change::Down(_)) => {
            let much = format::percent(less);
            format!(
                "매출은 {before}보다 {much}, {name}은 {}습니다.",
                change.stem()
            )
        }
        _ => {
            let link = match (sales.way(), change.way()) {
                (Trend::Up, Trend::Down) | (Trend::Down, Trend::Up) => "지만",
                _ => "고",
            };
            format!(
                "매출은 {than}{link}, {} {}습니다.",
                about(earned, change),
                change.stem()
            )
        }
    }
}

/// Sales and what is earned in a word or two.
fn pace(steps: &Steps) -> &'static str {
    use Trend::{Down, Flat, Up};
    let earned = steps.earned.as_ref().map(|(_, change)| *change);
    match earned {
        Some(Change::Recovered) => return tr!("흑자 전환", "Now profitable"),
        Some(Change::Lost) => return tr!("적자 전환", "Now at a loss"),
        Some(Change::LessLoss | Change::MoreLoss) => return tr!("적자 지속", "Still at a loss"),
        _ => {}
    }
    match (steps.sales.map(Change::way), earned.map(Change::way)) {
        (Some(Up), Some(Up) | None) => tr!("늘고 있음", "Growing"),
        (Some(Down), Some(Down) | None) => tr!("줄고 있음", "Shrinking"),
        (Some(Up), Some(Down)) => tr!("매출만 늘어남", "Only revenue up"),
        (Some(Down), Some(Up)) => tr!("이익만 늘어남", "Only profit up"),
        (Some(Up), Some(Flat)) => tr!("매출이 늘어남", "Revenue up"),
        (Some(Down), Some(Flat)) => tr!("매출이 줄어듦", "Revenue down"),
        (_, Some(Up)) => tr!("이익이 늘어남", "Profit up"),
        (_, Some(Down)) => tr!("이익이 줄어듦", "Profit down"),
        _ => tr!("비슷함", "Little changed"),
    }
}

/// How the business goes, for the headline.
fn business(f: &Fundamentals) -> Option<&'static str> {
    use Trend::{Down, Flat, Up};
    const NONE: Decimal = Decimal::ZERO;
    // What the business earns may get lost elsewhere, and the other way around.
    match (f.latest.operating_income, f.latest.net_income) {
        (Some(own), Some(all)) if own > NONE && all < NONE => {
            return Some(tr!(
                "본업에서는 벌었지만 순손실이 났습니다.",
                "The core business made money, but there was a net loss."
            ));
        }
        (Some(own), Some(all)) if own < NONE && all > NONE => {
            return Some(tr!(
                "본업은 적자지만 순이익은 남겼습니다.",
                "The core business lost money, but there was a net profit."
            ));
        }
        _ => {}
    }
    let is_loss = EARNED.iter().find_map(|earned| (earned.part)(&f.latest));
    let is_loss = is_loss.is_some_and(|earned| earned < NONE);
    let (year, quarter) = (Steps::year(f), Steps::quarter(f));
    let earned = year.as_ref().and_then(|year| Some(year.earned.as_ref()?.1));
    let turn = year.as_ref().and_then(|year| turn(year, quarter.as_ref()));
    let sales = turn.or(year.and_then(|year| year.sales)).map(Change::way);
    Some(match (is_loss, earned, sales) {
        (true, Some(Change::LessLoss | Change::MoreLoss), Some(Up)) => {
            tr!(
                "매출은 늘지만 아직 적자입니다.",
                "Revenue is growing, but it is still losing money."
            )
        }
        (true, Some(Change::LessLoss | Change::MoreLoss), Some(Down)) => {
            tr!(
                "매출이 줄고 적자가 이어지고 있습니다.",
                "Revenue is shrinking and losses continue."
            )
        }
        (true, Some(Change::LessLoss | Change::MoreLoss), _) => {
            tr!("적자가 이어지고 있습니다.", "Losses continue.")
        }
        (true, Some(_), _) => tr!("적자로 돌아섰습니다.", "It has turned to a loss."),
        (true, None, _) => tr!("적자를 내고 있습니다.", "It is losing money."),
        (false, Some(change), _) if change.is_from_loss() || change == Change::Lost => {
            tr!("흑자로 돌아섰습니다.", "It has become profitable.")
        }
        (false, earned, sales) => match (sales, earned.map(Change::way)) {
            (Some(Up), Some(Up)) => tr!(
                "매출과 이익이 함께 늘고 있습니다.",
                "Revenue and profit are both growing."
            ),
            (Some(Down), Some(Down)) => tr!(
                "매출과 이익이 함께 줄고 있습니다.",
                "Revenue and profit are both shrinking."
            ),
            (Some(Up), Some(Down)) => tr!(
                "매출은 늘지만 이익은 줄었습니다.",
                "Revenue is growing, but profit fell."
            ),
            (Some(Down), Some(Up)) => tr!(
                "이익은 늘었지만 매출이 줄고 있습니다.",
                "Profit rose, but revenue is shrinking."
            ),
            (Some(Up), _) => tr!("매출이 늘고 있습니다.", "Revenue is growing."),
            (Some(Down), _) => tr!("매출이 줄고 있습니다.", "Revenue is shrinking."),
            (Some(Flat), Some(Flat) | None) => tr!(
                "매출이 한 해 전과 비슷합니다.",
                "Revenue is about the same as a year earlier."
            ),
            (_, Some(Up)) => tr!("이익이 늘었습니다.", "Profit rose."),
            (_, Some(Down)) => tr!("이익이 줄었습니다.", "Profit fell."),
            (None, Some(Flat)) => tr!(
                "이익이 한 해 전과 비슷합니다.",
                "Profit is about the same as a year earlier."
            ),
            (None, None) => return None,
        },
    })
}

// --- What is left of it ---------------------------------------------------------

/// The middle of the business years before, of those that tell it. Of a single one nobody could
/// say that it is usual.
fn usual(f: &Fundamentals, share: Part) -> Option<Decimal> {
    // Right after a year has ended, that one is what it is now.
    let is_over = f.years.last().is_some_and(|last| {
        (last.revenue, last.net_income) == (f.latest.revenue, f.latest.net_income)
    });
    let before = f.years.len() - usize::from(is_over);
    let mut shares: Vec<Decimal> = f.years[..before].iter().filter_map(share).collect();
    shares.sort();
    let middle = shares.len() / 2;
    match shares.len() {
        0 | 1 => None,
        count if count.is_multiple_of(2) => {
            let sum = shares[middle - 1].checked_add(shares[middle])?;
            sum.checked_div(Decimal::TWO)
        }
        _ => Some(shares[middle]),
    }
}

/// Whether a share is higher or lower than usual, by more than a point and by more than a tenth.
fn against(now: Decimal, usual: Decimal) -> Trend {
    const POINT: Decimal = Decimal::from_parts(1, 0, 0, false, 2);
    const TENTH: Decimal = Decimal::from_parts(1, 0, 0, false, 1);
    let more = now.saturating_sub(usual);
    match more.abs() > POINT.max(usual.abs().saturating_mul(TENTH)) {
        true => Trend::of(more),
        false => Trend::Flat,
    }
}

/// The word for a share that was compared with the usual one.
fn usually(way: Trend) -> &'static str {
    match way {
        Trend::Up => tr!("예년보다 높음", "Above usual"),
        Trend::Down => tr!("예년보다 낮음", "Below usual"),
        Trend::Flat => tr!("예년 수준", "Usual level"),
    }
}

fn profit(f: &Fundamentals) -> Finding {
    let mut all = EARNED.iter();
    let Some((earned, now)) = all.find_map(|e| Some((e, (e.margin)(&f.latest)?))) else {
        return returns(f);
    };
    let usual = usual(f, earned.margin);
    let way = usual.map(|usual| against(now, usual));
    let before = usual.and_then(|usual| named(tr!("예년", "Usual"), format::percent(usual)));
    let figures = [figure(earned.kind, f), before, figure(Kind::Roe, f)];
    if is_english() {
        let (word, words) = profit_in_english(f.currency, earned, now, usual.zip(way));
        return Finding::new(word, words, figures);
    }
    let hundred = hundred(f.currency);
    let part = with(&of_hundred(f.currency, now), "이", "가");
    let (word, words) = if now < Decimal::ZERO {
        let loss = with(&earned.loss, "이", "가");
        let words = match now < -Decimal::ONE {
            true => format!("{loss} 매출보다 컸"),
            false => format!(
                "매출 {hundred}마다 {loss} {} 났",
                of_hundred(f.currency, now)
            ),
        };
        let end = match way {
            Some(Trend::Up) => "지만, 예년보다는 줄었습니다.",
            Some(Trend::Down) => "고, 예년보다 커졌습니다.",
            Some(Trend::Flat) => "고, 예년과 비슷합니다.",
            None => "습니다.",
        };
        ("적자", format!("{words}{end}"))
    } else if now > Decimal::ONE {
        // It comes from elsewhere then, so it isn't a part of the sales.
        let words = format!("{} 매출보다 많습니다.", with(&earned.name, "이", "가"));
        (way.map_or("흑자", usually), words)
    } else {
        let left = format!("매출 {hundred} 가운데 {part} {}으로 남", earned.name);
        match usual.zip(way) {
            None => ("흑자", format!("{left}았습니다.")),
            Some((usual, _)) if usual < Decimal::ZERO => {
                let words = format!("{left}았습니다. 예년에는 손실이 났습니다.");
                (usually(Trend::Up), words)
            }
            Some((usual, way)) => {
                let usual = of_hundred(f.currency, usual);
                let than = match way {
                    Trend::Up => format!("예년의 {usual}보다 많습니다."),
                    Trend::Down => format!("예년의 {usual}보다 적습니다."),
                    Trend::Flat => "예년과 비슷합니다.".into(),
                };
                (usually(way), format!("{left}아, {than}"))
            }
        }
    };
    Finding::new(word, words, figures)
}

/// The verdict about a margin, and the sentence.
fn profit_in_english(
    currency: Currency,
    earned: &Earned,
    now: Decimal,
    usual: Option<(Decimal, Trend)>,
) -> (&'static str, String) {
    let hundred = hundred(currency);
    let way = usual.map(|(_, way)| way);
    let verdict = way.map_or("Profitable", usually);
    if now < Decimal::ZERO {
        let (loss, end) = (
            earned.loss.to_lowercase(),
            match way {
                Some(Trend::Up) => ", smaller than usual.",
                Some(Trend::Down) => ", larger than usual.",
                Some(Trend::Flat) => ", about the same as usual.",
                None => ".",
            },
        );
        let words = match now < -Decimal::ONE {
            true => format!("The {loss} was larger than revenue itself{end}"),
            false => {
                let article = if loss.starts_with('o') { "an" } else { "a" };
                let lost = of_hundred(currency, now);
                format!("Every {hundred} of revenue came with {article} {loss} of {lost}{end}")
            }
        };
        return ("Loss", words);
    }
    if now > Decimal::ONE {
        // It comes from elsewhere then, so it isn't a part of the sales.
        return (verdict, format!("{} is larger than revenue.", earned.name));
    }
    let (left, name) = (of_hundred(currency, now), earned.name.to_lowercase());
    let front = format!("Of every {hundred} of revenue, {left} was left as {name}");
    match usual {
        None => (verdict, format!("{front}.")),
        Some((usual, _)) if usual < Decimal::ZERO => (
            usually(Trend::Up),
            format!("{front}. In earlier years there was usually a loss."),
        ),
        Some((usual, way)) => {
            let usual = of_hundred(currency, usual);
            let usual = match usual.starts_with("less") {
                true => format!("usual ({usual})"),
                false => format!("the usual {usual}"),
            };
            let end = match way {
                Trend::Up => format!("more than {usual}"),
                Trend::Down => format!("less than {usual}"),
                Trend::Flat => "about as much as usual".into(),
            };
            (verdict, format!("{front}, {end}."))
        }
    }
}

/// Banks and insurers tell no sales. What they earn with their equity says as much.
fn returns(f: &Fundamentals) -> Finding {
    let Some(now) = f.roe else {
        return Finding::unknown(Kind::OperatingMargin.why_unknown(f));
    };
    let usual = usual(f, Figures::roe);
    let way = usual.map(|usual| against(now, usual));
    let hundred = hundred(f.currency);
    let part = with(&of_hundred(f.currency, now), "을", "를");
    let (word, words) = match now < Decimal::ZERO {
        is_loss if is_english() => {
            let part = of_hundred(f.currency, now);
            let (verb, end) = match (is_loss, way) {
                (true, _) => ("lost", ""),
                (false, Some(Trend::Up)) => ("earned", ", more than usual"),
                (false, Some(Trend::Down)) => ("earned", ", less than usual"),
                (false, Some(Trend::Flat)) => ("earned", ", about as much as usual"),
                (false, None) => ("earned", ""),
            };
            let word = match is_loss {
                true => "Loss",
                false => way.map_or("Profitable", usually),
            };
            let words = format!("Every {hundred} of equity {verb} {part} in a year{end}.");
            (word, words)
        }
        true => (
            "적자",
            format!("자본 {hundred}마다 1년에 {part} 잃었습니다."),
        ),
        false => {
            let than = match way {
                Some(Trend::Up) => "벌어, 예년보다 많습니다.",
                Some(Trend::Down) => "벌어, 예년보다 적습니다.",
                Some(Trend::Flat) => "벌어, 예년과 비슷합니다.",
                None => "벌었습니다.",
            };
            let hundred = with(hundred, "으로", "로");
            (
                way.map_or("흑자", usually),
                format!("자본 {hundred} 1년에 {part} {than}"),
            )
        }
    };
    let before = usual.and_then(|usual| named(tr!("예년", "Usual"), format::percent(usual)));
    Finding::new(word, words, [figure(Kind::Roe, f), before])
}

// --- What it owes ---------------------------------------------------------------

const MORE_CASH: Phrase = phrase("현금이 더 많음", "Net cash");
const LIGHT: Phrase = phrase("빚 부담 작음", "Light debt");
const MIDDLING: Phrase = phrase("빚 부담 보통", "Moderate debt");
const HEAVY: Phrase = phrase("빚 부담 큼", "Heavy debt");

fn safety(f: &Fundamentals) -> Finding {
    /// As much of its own money as that is rare, except at a bank. What people keep there is
    /// owed to them, and nobody counts it as borrowed.
    const BANK: Decimal = Decimal::from_parts(4, 0, 0, false, 0);
    let is_bank = f.latest.ebitda.is_none() && f.debt_ratio.is_some_and(|ratio| ratio > BANK);
    let sum = |value: Decimal| format::amount(f.currency, value.abs());
    let is_loss = |value: Option<Decimal>| value.is_some_and(|v| v <= Decimal::ZERO);
    let (word, words) = match (f.net_debt(), f.net_debt_to_ebitda()) {
        _ if is_bank => return liabilities(f),
        (Some(debt), _) if debt < Decimal::ZERO => {
            let words = trf!(
                "가진 현금이 빚보다 {} 많습니다.",
                "It has {} more cash than debt.",
                sum(debt)
            );
            let spent = f.latest.free_cash_flow.filter(|v| *v < Decimal::ZERO);
            // It doesn't last forever then.
            let spent = spent.map(|spent| {
                if is_english() {
                    let (spent, time) = (sum(spent), during(f));
                    return format!(" However, {spent} of cash flowed out {time}.");
                }
                let spent = with(&sum(spent), "이", "가");
                format!(" 다만 {} 동안 현금 {spent} 나갔습니다.", time(f))
            });
            (MORE_CASH, words + &spent.unwrap_or_default())
        }
        (Some(debt), Some(ratio)) => {
            let word = match ratio {
                ratio if ratio < Decimal::ONE => LIGHT,
                ratio if ratio < Decimal::from(3) => MIDDLING,
                _ => HEAVY,
            };
            let words = match debt.is_zero() {
                true => tr!("가진 현금이 빚과 같습니다.", "Its cash equals its debt.").into(),
                false if is_english() => {
                    let (debt, time) = (sum(debt), earned_in(ratio));
                    format!("Debt left after using all cash is {debt}, {time}")
                }
                false => {
                    let debt = with(&sum(debt), "으로", "로");
                    format!("현금으로 갚고 남는 빚은 {debt}, {}", earned_in(ratio))
                }
            };
            (word, words)
        }
        (Some(debt), None) if is_loss(f.latest.ebitda) => {
            let (left, debt) = (sum(debt), with(&sum(debt), "이", "가"));
            let words = trf!(
                "현금으로 갚고도 빚 {debt} 남는데, 본업으로는 벌지 못했습니다.",
                "Even after using all cash, {left} of debt is left, and the core business made no money."
            );
            (HEAVY, words)
        }
        _ => return liabilities(f),
    };
    let kinds = [Kind::NetDebt, Kind::InterestCover, Kind::DebtRatio];
    Finding::new(word, words, kinds.map(|kind| figure(kind, f)))
}

/// How long it takes to earn so many times the EBITDA of a year, which is easier to imagine.
fn earned_in(ratio: Decimal) -> String {
    const MANY: u32 = 18;
    let months = ratio.saturating_mul(Decimal::from(12)).round();
    match months {
        months if months.is_zero() => tr!(
            "한 달치 벌이(EBITDA)에 못 미칩니다.",
            "less than a month of earnings (EBITDA)."
        )
        .into(),
        months if months <= Decimal::from(MANY) => {
            let is_one = months == Decimal::ONE;
            let months = format::number(months, 0);
            if is_one && is_english() {
                return "about 1 month of earnings (EBITDA).".into();
            }
            trf!(
                "약 {months}개월치 벌이(EBITDA)와 같습니다.",
                "about {months} months of earnings (EBITDA)."
            )
        }
        _ => {
            let places = u32::from(ratio < Decimal::TEN);
            let years = format::number(ratio, places);
            trf!(
                "약 {years}년치 벌이(EBITDA)와 같습니다.",
                "about {years} years of earnings (EBITDA)."
            )
        }
    }
}

/// Where nobody tells what is borrowed, all that is owed has to do.
fn liabilities(f: &Fundamentals) -> Finding {
    let is_gone = f.equity.is_some_and(|equity| equity <= Decimal::ZERO);
    let (word, words) = match f.debt_ratio {
        _ if is_gone => (
            phrase("자본잠식", "Negative equity"),
            tr!("부채가 자산보다 많습니다.", "Liabilities exceed assets.").into(),
        ),
        None => return Finding::unknown(Kind::NetDebt.why_unknown(f)),
        Some(ratio) => {
            let words = trf!(
                "갚아야 할 부채가 자본의 {}입니다.",
                "Liabilities are {} equity.",
                times(ratio)
            );
            match ratio {
                ratio if ratio < Decimal::ONE => (LIGHT, words),
                ratio if ratio < Decimal::TWO => (MIDDLING, words),
                ratio if ratio < Decimal::from(4) => (HEAVY, words),
                _ => (
                    phrase("부채가 많음", "High liabilities"),
                    words
                        + tr!(
                            " 은행이나 보험은 원래 높습니다.",
                            " For banks and insurers that is always so."
                        ),
                ),
            }
        }
    };
    let kinds = [Kind::DebtRatio, Kind::CurrentRatio];
    Finding::new(word, words, kinds.map(|kind| figure(kind, f)))
}

// --- What its owners get --------------------------------------------------------

fn owners(f: &Fundamentals) -> Finding {
    /// A multiple of the earnings that says nothing any more.
    const MANY: Decimal = Decimal::TEN;
    let (dividends, buybacks) = (f.latest.dividends, f.latest.buybacks);
    let (time, during) = (time(f), during(f));
    let paid = dividends.filter(is_above_zero);
    let bought = buybacks.filter(is_above_zero);
    let income = f.latest.net_income.filter(is_above_zero);
    let (word, words) = match (paid, bought) {
        (None, None) => match (dividends, buybacks) {
            (None, None) => {
                return Finding::unknown(tr!(
                    "공시에서 배당과 자사주 매입을 찾지 못했습니다.",
                    "No dividends or buybacks were found in the filings."
                ));
            }
            (Some(_), Some(_)) => (
                tr!("없음", "None").into(),
                trf!(
                    "{time} 동안 배당도 자사주 매입도 없었습니다.",
                    "There were no dividends or buybacks {during}."
                ),
            ),
            (Some(_), None) => (
                tr!("배당 없음", "No dividend").into(),
                trf!(
                    "{time} 동안 배당은 없었습니다.",
                    "There were no dividends {during}."
                ),
            ),
            (None, Some(_)) => (
                tr!("자사주 매입 없음", "No buybacks").into(),
                trf!(
                    "{time} 동안 자사주 매입은 없었습니다.",
                    "There were no buybacks {during}."
                ),
            ),
        },
        _ => {
            let all = [paid, bought].into_iter().flatten();
            let all = all.fold(Decimal::ZERO, Decimal::saturating_add);
            let share = income.and_then(|income| all.checked_div(income));
            let sums = sums(f.currency, [paid, bought]);
            match (income, share) {
                (Some(income), Some(share)) if share <= MANY => (
                    trf!("이익의 {}", "{} of profit", whole_percent(share)),
                    given(f, income, share, [paid, bought]),
                ),
                (Some(_), _) => (
                    tr!("이익보다 많음", "More than profit").into(),
                    trf!(
                        "{time} 동안 순이익보다 훨씬 많은 {sums} 돌려줬습니다.",
                        "It returned far more than its net income {during}: {sums}."
                    ),
                ),
                (None, _) if f.is_loss() => (
                    tr!("적자에도 지급", "Paid at a loss").into(),
                    trf!(
                        "{time} 적자였지만 {sums} 돌려줬습니다.",
                        "It made a loss {during} but returned {sums}."
                    ),
                ),
                (None, _) => (
                    tr!("있음", "Paid").into(),
                    trf!(
                        "{time} 동안 {sums} 돌려줬습니다.",
                        "It returned {sums} {during}."
                    ),
                ),
            }
        }
    };
    // More shares make each of them less.
    let more = f.share_change().filter(|change| *change >= SMALL);
    let more = more.map(|change| {
        let change = format::percent(change);
        trf!(
            " 주식 수가 1년 새 {change} 늘어 한 주의 몫은 작아졌습니다.",
            " The number of shares rose {change} in a year, so the part of each share got smaller."
        )
    });
    let kinds = [Kind::Dividend, Kind::Buyback, Kind::ShareChange];
    Finding::new(
        word,
        words + &more.unwrap_or_default(),
        kinds.map(|kind| figure(kind, f)),
    )
}

/// `배당 $12억, 자사주 매입 $30억을`.
fn sums(currency: Currency, [paid, bought]: [Option<Decimal>; 2]) -> String {
    let all = [("배당", paid), ("자사주 매입", bought)].into_iter();
    if is_english() {
        let all = [("dividends", paid), ("buybacks", bought)].into_iter();
        let all = all.filter_map(|(name, sum)| {
            let sum = format::amount(currency, sum?);
            Some(format!("{sum} in {name}"))
        });
        return all.collect::<Vec<_>>().join(" and ");
    }
    let all = all.filter_map(|(name, sum)| {
        let sum = format::amount(currency, sum?);
        Some(format!("{name} {sum}"))
    });
    with(&all.collect::<Vec<_>>().join(", "), "을", "를")
}

/// What the owners got of what was earned, which is that share of it.
fn given(
    f: &Fundamentals,
    income: Decimal,
    share: Decimal,
    [paid, bought]: [Option<Decimal>; 2],
) -> String {
    let part = |value: Option<Decimal>| {
        let share = value?.checked_div(income)?;
        Some(of_hundred(f.currency, share))
    };
    let hundred = hundred(f.currency);
    if is_english() {
        let front = match share > Decimal::ONE {
            true => format!("For every {hundred} of net income earned,"),
            false => format!("Of every {hundred} of net income,"),
        };
        return match (part(paid), part(bought)) {
            (Some(paid), Some(bought)) => {
                format!("{front} {paid} went to dividends and {bought} to buybacks.")
            }
            (Some(paid), None) => {
                let end = match f.latest.buybacks {
                    Some(_) => ", and there were no buybacks",
                    None => "",
                };
                format!("{front} {paid} went to dividends{end}.")
            }
            (None, bought) => {
                let end = match f.latest.dividends {
                    Some(_) => ", and there was no dividend",
                    None => "",
                };
                let bought = bought.unwrap_or_default();
                format!("{front} {bought} went to buybacks{end}.")
            }
        };
    }
    let front = match share > Decimal::ONE {
        // More than all of it can't be a part of it.
        true => format!("순이익 {} 버는 동안", with(hundred, "을", "를")),
        false => format!("순이익 {hundred} 가운데"),
    };
    match (part(paid), part(bought)) {
        (Some(paid), Some(bought)) => {
            let (paid, bought) = (with(&paid, "은", "는"), with(&bought, "은", "는"));
            format!("{front} {paid} 배당으로, {bought} 자사주 매입으로 돌려줬습니다.")
        }
        (Some(paid), None) => {
            let paid = with(&paid, "을", "를");
            let end = match f.latest.buybacks {
                Some(_) => "돌려줬고, 자사주는 사지 않았습니다.",
                None => "돌려줬습니다.",
            };
            format!("{front} {paid} 배당으로 {end}")
        }
        (None, bought) => {
            let bought = with(&bought.unwrap_or_default(), "으로", "로");
            let none = match f.latest.dividends {
                Some(_) => "배당은 없었고, ",
                None => "",
            };
            format!("{none}{front} {bought} 자사주를 샀습니다.")
        }
    }
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;
    use vs_core::{Interval, Language, Symbol, sample, speak_here};

    use super::*;

    const BILLION: Decimal = dec!(1_000_000_000);

    fn billions(sum: Decimal) -> Option<Decimal> {
        Some(sum * BILLION)
    }

    /// Sales, and what was earned with the business and in the end. All in billions.
    fn period(name: &str, [sales, own, all]: [Decimal; 3]) -> Figures {
        Figures {
            period: name.into(),
            revenue: billions(sales),
            operating_income: billions(own),
            net_income: billions(all),
            ..Figures::default()
        }
    }

    /// A company that has told nothing yet.
    fn silent() -> Fundamentals {
        let sample = sample::fundamentals(&Symbol::new("AAPL")).unwrap();
        Fundamentals {
            latest: Figures {
                period: "최근 4분기".into(),
                ..Figures::default()
            },
            years: Vec::new(),
            quarters: Vec::new(),
            history: Vec::new(),
            market_cap: None,
            equity: None,
            assets: None,
            liabilities: None,
            current_assets: None,
            current_liabilities: None,
            debt: None,
            cash: None,
            eps: None,
            bps: None,
            per: None,
            pbr: None,
            psr: None,
            enterprise_value: None,
            ev_ebitda: None,
            peg: None,
            roe: None,
            roa: None,
            operating_margin: None,
            net_margin: None,
            debt_ratio: None,
            current_ratio: None,
            dividend_yield: None,
            revenue_growth: None,
            notes: Vec::new(),
            ..sample
        }
    }

    /// With the ratios that follow from the sums, as the sources work them out.
    fn settled(mut f: Fundamentals) -> Fundamentals {
        let share =
            |sum: Option<Decimal>, of: Option<Decimal>| sum?.checked_div(of.filter(is_above_zero)?);
        f.per = share(f.market_cap, f.latest.net_income);
        f.pbr = share(f.market_cap, f.equity);
        f.psr = share(f.market_cap, f.latest.revenue);
        f.operating_margin = share(f.latest.operating_income, f.latest.revenue);
        f.net_margin = share(f.latest.net_income, f.latest.revenue);
        f.roe = share(f.latest.net_income, f.equity);
        f.debt_ratio = share(f.liabilities, f.equity);
        f
    }

    /// A company with two business years.
    fn grown(before: [Decimal; 3], now: [Decimal; 3]) -> Fundamentals {
        let mut f = silent();
        f.years = vec![period("2024.12", before), period("2025.12", now)];
        f.latest = period("최근 4분기", now);
        settled(f)
    }

    /// What it costs, with what it has cost on earlier days.
    fn usual() -> (Fundamentals, Courses) {
        let symbol = Symbol::new("AAPL");
        let f = sample::fundamentals(&symbol).unwrap();
        let mut courses = Courses::default();
        courses.update(&f, &sample::candles(&symbol, Interval::Day));
        (f, courses)
    }

    fn said(finding: &Finding) -> (&str, &str) {
        (
            finding.verdict.as_deref().unwrap_or(format::UNKNOWN),
            &finding.words,
        )
    }

    fn figures(finding: &Finding) -> Vec<(&str, &str)> {
        let figures = finding.figures.iter();
        figures.map(|f| (&*f.name, &*f.value)).collect()
    }

    fn growth_of(before: [Decimal; 3], now: [Decimal; 3]) -> String {
        let finding = growth(&grown(before, now));
        let (verdict, words) = said(&finding);
        format!("{verdict}: {words}")
    }

    #[test]
    fn a_price_is_measured_against_earlier_ones() {
        let (mut f, mut courses) = usual();
        let days = sample::candles(&f.symbol, Interval::Day);
        let middle = courses.of(Kind::Per).unwrap().past.middle;
        let cases = [
            (dec!(0.3), "예전보다 낮은 편", "낮은 편입니다."),
            (dec!(1), "예전의 중간쯤", "중간쯤입니다."),
            (dec!(3), "예전보다 높은 편", "높은 편입니다."),
        ];
        for (times, verdict, end) in cases {
            f.per = Some(middle * times);
            courses.update(&f, &days);
            let finding = price(&f, Some(&courses));
            let (word, words) = said(&finding);
            assert_eq!(word, verdict);
            assert!(words.starts_with("지금 주가는 1년 이익의 "), "{words}");
            assert!(words.ends_with(end), "{words}");
            let names: Vec<&str> = finding.figures.iter().map(|f| &*f.name).collect();
            assert_eq!(names, ["PER", "예전 중간값", "지금보다 낮았던 날"]);
        }
    }

    #[test]
    fn a_rank_is_low_or_high_only_at_the_ends() {
        let level = |rank| match super::level(rank) {
            Trend::Up => "high",
            Trend::Down => "low",
            Trend::Flat => "middle",
        };
        let ranks = [
            dec!(0),
            dec!(0.33),
            dec!(0.34),
            dec!(0.66),
            dec!(0.67),
            dec!(1),
        ];
        let wanted = ["low", "low", "middle", "middle", "high", "high"];
        assert_eq!(ranks.map(level), wanted);
    }

    #[test]
    fn a_loss_is_measured_against_what_the_company_owns_or_sells() {
        let (mut f, mut courses) = usual();
        let days = sample::candles(&f.symbol, Interval::Day);
        f.latest.operating_income = billions(dec!(-3));
        f.latest.net_income = billions(dec!(-5));
        f.per = None;
        courses.update(&f, &days);
        let finding = price(&f, Some(&courses));
        let words = &finding.words;
        let start = "적자라서 순자산과 견줍니다. 지금 주가는 순자산의 ";
        assert!(words.starts_with(start), "{words}");
        assert_eq!(finding.figures[0].name, "PBR");
        assert!(finding.verdict.is_some());
        // The business alone has earned something.
        f.latest.operating_income = billions(dec!(3));
        let words = price(&f, Some(&courses)).words;
        assert!(
            words.starts_with("순손실이 나서 순자산과 견줍니다."),
            "{words}"
        );
        // Nothing is left that belongs to the owners. Nobody keeps the PSR of earlier days.
        (f.equity, f.pbr, f.psr) = (billions(dec!(-1)), None, Some(dec!(4.2)));
        let finding = price(&f, Some(&courses));
        let wanted = "순손실이 나서 이익과 견줄 수 없고 순자산도 남지 않아, 매출과 견줍니다. \
                      지금 주가는 1년 매출의 4.20배입니다.";
        assert_eq!(said(&finding), (format::UNKNOWN, wanted));
        assert_eq!(figures(&finding), [("PSR", "4.20배")]);
        f.equity = None;
        let words = price(&f, None).words;
        assert!(words.contains("순자산은 알 수 없어, 매출과"), "{words}");
        // And then there is nothing to measure it with.
        f.psr = None;
        let finding = price(&f, None);
        assert_eq!(finding.verdict, None);
        assert!(
            finding.words.contains("알 수 없습니다"),
            "{}",
            finding.words
        );
    }

    #[test]
    fn without_earlier_prices_only_the_one_of_now_is_told() {
        let (mut f, _) = usual();
        f.per = Some(dec!(31.06));
        let none = price(&f, None);
        let wanted = "지금 주가는 1년 이익의 31.1배입니다. \
                      지난 시세가 없어 예전과는 견줄 수 없습니다.";
        assert_eq!(said(&none), (format::UNKNOWN, wanted));
        assert_eq!(figures(&none), [("PER", "31.06배")]);
        // A company that is new on the market.
        let mut courses = Courses::default();
        let days = sample::candles(&f.symbol, Interval::Day);
        courses.update(&f, &days[days.len() - 30..]);
        let few = price(&f, Some(&courses));
        assert!(
            few.words
                .ends_with("기록이 짧아 예전과는 견줄 수 없습니다.")
        );
        // No profit is known, and a loss isn't either.
        (f.per, f.latest.net_income) = (None, None);
        let unknown = price(&f, Some(&courses));
        let wanted = "순이익을 공시에서 찾지 못해 계산하지 못했습니다.";
        assert_eq!(said(&unknown), (format::UNKNOWN, wanted));
    }

    #[test]
    fn growth_is_told_for_sales_and_for_what_is_earned() {
        let before = [dec!(100), dec!(10), dec!(8)];
        let both = growth_of(before, [dec!(112), dec!(13), dec!(9)]);
        let wanted = "늘고 있음: 2025년 매출은 한 해 전보다 12.0%, 영업이익은 30.0% 늘었습니다.";
        assert_eq!(both, wanted);
        let both = growth_of(before, [dec!(88), dec!(8), dec!(9)]);
        let wanted = "줄고 있음: 2025년 매출은 한 해 전보다 12.0%, 영업이익은 20.0% 줄었습니다.";
        assert_eq!(both, wanted);
        let other = growth_of(before, [dec!(112), dec!(8), dec!(9)]);
        let wanted = "매출만 늘어남: 2025년 매출은 한 해 전보다 12.0% 늘었지만, \
                      영업이익은 20.0% 줄었습니다.";
        assert_eq!(other, wanted);
        let other = growth_of(before, [dec!(101), dec!(13), dec!(9)]);
        let wanted = "이익이 늘어남: 2025년 매출은 한 해 전과 비슷했고, \
                      영업이익은 30.0% 늘었습니다.";
        assert_eq!(other, wanted);
        // Less than 2 % isn't worth a word.
        let same = growth_of(before, [dec!(101), dec!(10.1), dec!(9)]);
        let wanted = "비슷함: 2025년 매출과 영업이익 모두 한 해 전과 비슷했습니다.";
        assert_eq!(same, wanted);
        let more = growth_of(before, [dec!(250), dec!(40), dec!(9)]);
        let wanted = "늘고 있음: 2025년 매출은 한 해 전보다 2.50배로 늘었고, \
                      영업이익은 4.00배로 늘었습니다.";
        assert_eq!(more, wanted);
    }

    #[test]
    fn a_rate_of_a_loss_would_say_nothing() {
        let with = |own| [dec!(100), own, own];
        let cases = [
            (
                dec!(-5),
                dec!(4),
                "흑자 전환",
                "영업이익은 흑자로 돌아섰습니다.",
            ),
            (
                dec!(5),
                dec!(-4),
                "적자 전환",
                "영업이익은 적자로 돌아섰습니다.",
            ),
            (dec!(-5), dec!(-4), "적자 지속", "영업손실은 줄었습니다."),
            (dec!(-5), dec!(-6), "적자 지속", "영업손실은 커졌습니다."),
        ];
        for (before, now, verdict, end) in cases {
            let finding = growth(&grown(with(before), with(now)));
            let wanted = format!("2025년 매출은 한 해 전과 비슷했고, {end}");
            assert_eq!(said(&finding), (verdict, wanted.as_str()));
            assert!(!figures(&finding)[1].1.contains('%'), "{finding:?}");
        }
    }

    #[test]
    fn a_last_quarter_that_goes_the_other_way_matters_more() {
        let mut f = grown(
            [dec!(100), dec!(10), dec!(8)],
            [dec!(120), dec!(12), dec!(9)],
        );
        let quarter = |name: &str, sales| period(name, [sales, dec!(3), dec!(2)]);
        f.quarters = vec![
            quarter("2025.09", dec!(30)),
            quarter("2025.12", dec!(31)),
            quarter("2026.03", dec!(30)),
            quarter("2026.06", dec!(29)),
            quarter("2026.09", dec!(27)),
        ];
        let finding = growth(&f);
        let wanted = "2025년 매출은 한 해 전보다 20.0% 늘었지만, \
                      최근 분기에는 1년 전 같은 때보다 10.0% 줄었습니다.";
        assert_eq!(said(&finding), ("최근 줄어듦", wanted));
        let figures = figures(&finding);
        assert_eq!(figures[2], ("최근 분기 매출", "−10.0%"));
        let headline = headline(&f, None);
        assert!(
            headline.starts_with("이익은 늘었지만 매출이 줄고 있습니다."),
            "{headline}"
        );
        // One that goes the same way is only a figure.
        f.quarters[4].revenue = billions(dec!(33));
        let finding = growth(&f);
        assert_eq!(finding.verdict.as_deref(), Some("늘고 있음"));
        assert!(!finding.words.contains("분기"), "{}", finding.words);
        // A quarter is missing, so the first and the last one don't belong together.
        f.quarters.remove(2);
        assert_eq!(growth(&f).figures.len(), 2);
    }

    #[test]
    fn one_business_year_says_nothing_about_growth() {
        let mut f = grown(
            [dec!(100), dec!(10), dec!(8)],
            [dec!(120), dec!(12), dec!(9)],
        );
        f.years.remove(0);
        let why = "두 사업연도의 실적이 있어야 늘었는지 알 수 있습니다.";
        assert_eq!(said(&growth(&f)), (format::UNKNOWN, why));
        // The quarters may know more.
        let quarter = |name: &str, sales| period(name, [sales, dec!(3), dec!(2)]);
        let names = ["2025.09", "2025.12", "2026.03", "2026.06", "2026.09"];
        let sales = [dec!(20), dec!(21), dec!(22), dec!(23), dec!(25)];
        f.quarters = names
            .into_iter()
            .zip(sales)
            .map(|(n, s)| quarter(n, s))
            .collect();
        let wanted = "최근 분기 매출은 1년 전 같은 때보다 25.0% 늘었습니다.";
        assert_eq!(said(&growth(&f)), ("늘고 있음", wanted));
        // A single quarter doesn't.
        f.quarters.truncate(1);
        assert_eq!(growth(&f).verdict, None);
    }

    #[test]
    fn years_are_only_compared_if_they_follow_each_other() {
        let (before, now) = (
            [dec!(100), dec!(10), dec!(8)],
            [dec!(120), dec!(12), dec!(9)],
        );
        let mut f = grown(before, now);
        f.years[0].period = "2023.12".into();
        let why = "공시에서 견줄 매출과 이익을 찾지 못했습니다.";
        assert_eq!(said(&growth(&f)), (format::UNKNOWN, why));
        // A year of 53 weeks ends in the next month.
        (f.years[0].period, f.years[1].period) = ("2024.12".into(), "2026.01".into());
        let finding = growth(&f);
        assert!(
            finding.words.starts_with("2026년(1월 결산) 매출은 "),
            "{finding:?}"
        );
        assert_eq!(finding.figures[0].name, "2026년 매출");
    }

    #[test]
    fn a_margin_is_a_part_of_a_hundred() {
        let profit_of = |before: Decimal, now: Decimal| {
            let year = |own| [dec!(100), own, own];
            let mut f = grown(year(before), year(now));
            let first = period("2023.12", year(before));
            f.years.insert(0, first);
            f.years[2].revenue = billions(dec!(99));
            let finding = profit(&f);
            let (verdict, words) = said(&finding);
            format!("{verdict}: {words}")
        };
        let cases = [
            (
                dec!(20),
                dec!(25.7),
                "예년보다 높음: 매출 100달러 가운데 26달러가 영업이익으로 남아, 예년의 20달러보다 많습니다.",
            ),
            (
                dec!(20),
                dec!(20.6),
                "예년 수준: 매출 100달러 가운데 21달러가 영업이익으로 남아, 예년과 비슷합니다.",
            ),
            (
                dec!(9),
                dec!(2.57),
                "예년보다 낮음: 매출 100달러 가운데 2.6달러가 영업이익으로 남아, 예년의 9.0달러보다 적습니다.",
            ),
            (
                dec!(0.5),
                dec!(0.02),
                "예년 수준: 매출 100달러 가운데 0.1달러 미만이 영업이익으로 남아, 예년과 비슷합니다.",
            ),
            (
                dec!(-30),
                dec!(5),
                "예년보다 높음: 매출 100달러 가운데 5.0달러가 영업이익으로 남았습니다. 예년에는 손실이 났습니다.",
            ),
            (
                dec!(-30),
                dec!(-12),
                "적자: 매출 100달러마다 영업손실이 12달러 났지만, 예년보다는 줄었습니다.",
            ),
            (
                dec!(5),
                dec!(-12),
                "적자: 매출 100달러마다 영업손실이 12달러 났고, 예년보다 커졌습니다.",
            ),
            (
                dec!(-130),
                dec!(-131),
                "적자: 영업손실이 매출보다 컸고, 예년과 비슷합니다.",
            ),
            (
                dec!(20),
                dec!(140),
                "예년보다 높음: 영업이익이 매출보다 많습니다.",
            ),
        ];
        for (before, now, wanted) in cases {
            assert_eq!(profit_of(before, now), wanted, "{before} → {now}");
        }
    }

    #[test]
    fn what_is_usual_takes_more_than_a_single_year() {
        let f = grown(
            [dec!(100), dec!(5), dec!(4)],
            [dec!(100), dec!(20), dec!(16)],
        );
        // The last year is the present one, and then there is only one before.
        let finding = profit(&f);
        let wanted = "매출 100달러 가운데 20달러가 영업이익으로 남았습니다.";
        assert_eq!(said(&finding), ("흑자", wanted));
        assert_eq!(figures(&finding), [("영업이익률", "20.0%")]);
    }

    #[test]
    fn a_bank_is_judged_by_its_equity() {
        let mut f = silent();
        let year = |name: &str, income| Figures {
            period: name.into(),
            net_income: billions(income),
            equity: billions(dec!(100)),
            ..Figures::default()
        };
        f.years = vec![
            year("2023.12", dec!(8)),
            year("2024.12", dec!(8)),
            year("2025.12", dec!(12)),
        ];
        f.latest = year("최근 4분기", dec!(12));
        (f.equity, f.liabilities) = (billions(dec!(100)), billions(dec!(1100)));
        let f = settled(f);
        let finding = profit(&f);
        let wanted = "자본 100달러로 1년에 12달러를 벌어, 예년보다 많습니다.";
        assert_eq!(said(&finding), ("예년보다 높음", wanted));
        let finding = safety(&f);
        let wanted = "갚아야 할 부채가 자본의 11.0배입니다. 은행이나 보험은 원래 높습니다.";
        assert_eq!(said(&finding), ("부채가 많음", wanted));
        // It has no sales, but what it has earned is known.
        let finding = growth(&f);
        let wanted = "2025년 순이익은 한 해 전보다 50.0% 늘었습니다.";
        assert_eq!(said(&finding), ("이익이 늘어남", wanted));
        assert_eq!(headline(&f, None), "이익이 늘었습니다.");
    }

    /// With that much debt and cash, and so much earned before interest and taxes. In billions.
    fn owing(debt: Decimal, cash: Decimal, ebitda: Decimal) -> Fundamentals {
        let mut f = silent();
        (f.debt, f.cash) = (billions(debt), billions(cash));
        f.latest.ebitda = billions(ebitda);
        f
    }

    #[test]
    fn debt_is_told_in_the_time_that_it_takes_to_earn_it() {
        let cases = [
            (dec!(10.2), LIGHT, "한 달치 벌이(EBITDA)에 못 미칩니다."),
            (dec!(15), LIGHT, "약 6개월치 벌이(EBITDA)와 같습니다."),
            (dec!(25), MIDDLING, "약 18개월치 벌이(EBITDA)와 같습니다."),
            (dec!(34), MIDDLING, "약 2.4년치 벌이(EBITDA)와 같습니다."),
            (dec!(60), HEAVY, "약 5.0년치 벌이(EBITDA)와 같습니다."),
            (dec!(210), HEAVY, "약 20년치 벌이(EBITDA)와 같습니다."),
        ];
        for (debt, verdict, end) in cases {
            let finding = safety(&owing(debt, dec!(10), dec!(10)));
            let (word, words) = said(&finding);
            assert_eq!(word, verdict.get(), "{words}");
            assert!(words.starts_with("현금으로 갚고 남는 빚은 $"), "{words}");
            assert!(words.ends_with(end), "{words}");
        }
        let even = safety(&owing(dec!(10), dec!(10), dec!(10)));
        assert_eq!(said(&even), (LIGHT.get(), "가진 현금이 빚과 같습니다."));
        let lost = safety(&owing(dec!(30), dec!(10), dec!(-2)));
        let wanted = "현금으로 갚고도 빚 $200억이 남는데, 본업으로는 벌지 못했습니다.";
        assert_eq!(said(&lost), (HEAVY.get(), wanted));
    }

    #[test]
    fn cash_that_is_spent_doesnt_last() {
        let mut f = owing(dec!(1), dec!(6), dec!(-2));
        let finding = safety(&f);
        assert_eq!(
            said(&finding),
            (MORE_CASH.get(), "가진 현금이 빚보다 $50억 많습니다.")
        );
        assert_eq!(finding.figures[0].value, "순현금");
        f.latest.free_cash_flow = billions(dec!(-2));
        let wanted = "가진 현금이 빚보다 $50억 많습니다. \
                      다만 최근 1년 동안 현금 $20억이 나갔습니다.";
        assert_eq!(safety(&f).words, wanted);
    }

    #[test]
    fn equity_that_is_gone_has_no_ratio() {
        let mut f = silent();
        (f.equity, f.liabilities) = (billions(dec!(-3)), billions(dec!(40)));
        let finding = safety(&settled(f));
        assert_eq!(said(&finding), ("자본잠식", "부채가 자산보다 많습니다."));
        assert_eq!(figures(&finding), [("부채비율", "자본잠식")]);
        let unknown = safety(&silent());
        assert_eq!(unknown.verdict, None);
        assert!(
            unknown.words.ends_with("찾지 못해 계산하지 못했습니다."),
            "{unknown:?}"
        );
    }

    /// A company that has earned so much and given that to its owners. In billions.
    fn giving(
        income: Option<Decimal>,
        dividends: Option<Decimal>,
        buybacks: Option<Decimal>,
    ) -> Finding {
        let billions = |sum: Option<Decimal>| sum.map(|sum| sum * BILLION);
        let mut f = silent();
        f.latest.net_income = billions(income);
        f.latest.dividends = billions(dividends);
        f.latest.buybacks = billions(buybacks);
        owners(&f)
    }

    #[test]
    fn owners_get_a_part_of_what_was_earned() {
        let (ten, none) = (Some(dec!(10)), Some(dec!(0)));
        let some = |sum: Decimal| Some(sum);
        let cases = [
            (
                giving(ten, some(dec!(2.8)), some(dec!(3.5))),
                "이익의 63%",
                "순이익 100달러 가운데 28달러는 배당으로, 35달러는 자사주 매입으로 돌려줬습니다.",
            ),
            (
                giving(ten, some(dec!(2.8)), none),
                "이익의 28%",
                "순이익 100달러 가운데 28달러를 배당으로 돌려줬고, 자사주는 사지 않았습니다.",
            ),
            // What is unknown isn't nothing.
            (
                giving(ten, some(dec!(2.8)), None),
                "이익의 28%",
                "순이익 100달러 가운데 28달러를 배당으로 돌려줬습니다.",
            ),
            (
                giving(ten, none, some(dec!(3))),
                "이익의 30%",
                "배당은 없었고, 순이익 100달러 가운데 30달러로 자사주를 샀습니다.",
            ),
            (
                giving(ten, some(dec!(8)), some(dec!(9.5))),
                "이익의 175%",
                "순이익 100달러를 버는 동안 80달러는 배당으로, 95달러는 자사주 매입으로 돌려줬습니다.",
            ),
            (
                giving(some(dec!(0.1)), some(dec!(8)), none),
                "이익보다 많음",
                "최근 1년 동안 순이익보다 훨씬 많은 배당 $80억을 돌려줬습니다.",
            ),
            (
                giving(ten, none, none),
                "없음",
                "최근 1년 동안 배당도 자사주 매입도 없었습니다.",
            ),
            (
                giving(ten, none, None),
                "배당 없음",
                "최근 1년 동안 배당은 없었습니다.",
            ),
            (
                giving(ten, None, none),
                "자사주 매입 없음",
                "최근 1년 동안 자사주 매입은 없었습니다.",
            ),
            (
                giving(some(dec!(-4)), some(dec!(2)), some(dec!(1))),
                "적자에도 지급",
                "최근 1년 적자였지만 배당 $20억, 자사주 매입 $10억을 돌려줬습니다.",
            ),
            // Nobody knows whether that was a loss.
            (
                giving(None, some(dec!(2)), none),
                "있음",
                "최근 1년 동안 배당 $20억을 돌려줬습니다.",
            ),
            (
                giving(ten, None, None),
                format::UNKNOWN,
                "공시에서 배당과 자사주 매입을 찾지 못했습니다.",
            ),
        ];
        for (finding, verdict, words) in &cases {
            assert_eq!(said(finding), (*verdict, *words));
        }
    }

    #[test]
    fn new_shares_make_the_part_of_everybody_smaller() {
        let (mut f, _) = usual();
        let last = f.history.len() - 1;
        let now = f.history[last].shares.unwrap();
        f.history[last - 4].shares = Some(now / dec!(1.05));
        let words = owners(&f).words;
        let wanted = " 주식 수가 1년 새 5.0% 늘어 한 주의 몫은 작아졌습니다.";
        assert!(words.ends_with(wanted), "{words}");
        f.history[last - 4].shares = Some(now / dec!(1.01));
        assert!(!owners(&f).words.contains("주식 수"));
    }

    #[test]
    fn the_headline_tells_what_goes_on_and_what_it_costs() {
        let (f, courses) = usual();
        let words = headline(&f, Some(&courses));
        let lines: Vec<&str> = words.lines().collect();
        assert_eq!(lines.len(), 2, "{words}");
        assert!(
            lines[1].starts_with("이익에 견준 주가는 지난 3년 가운데 "),
            "{words}"
        );
        // Without earlier prices it tells how safe the company is.
        let mut safe = grown(
            [dec!(100), dec!(10), dec!(8)],
            [dec!(120), dec!(12), dec!(9)],
        );
        (safe.debt, safe.cash) = (billions(dec!(1)), billions(dec!(6)));
        let wanted = "매출과 이익이 함께 늘고 있습니다.\n가진 현금이 빚보다 많습니다.";
        assert_eq!(headline(&safe, None), wanted);
        assert_eq!(headline(&silent(), None), "아직 견줄 만한 실적이 없습니다.");
    }

    #[test]
    fn the_headline_tells_apart_what_is_lost_where() {
        let of = |before: [Decimal; 3], now: [Decimal; 3]| headline(&grown(before, now), None);
        let usual = [dec!(100), dec!(10), dec!(8)];
        let deep = [dec!(100), dec!(-10), dec!(-8)];
        let cases = [
            (
                usual,
                [dec!(90), dec!(-2), dec!(-3)],
                "적자로 돌아섰습니다.",
            ),
            (deep, [dec!(130), dec!(9), dec!(7)], "흑자로 돌아섰습니다."),
            (
                deep,
                [dec!(130), dec!(-9), dec!(-7)],
                "매출은 늘지만 아직 적자입니다.",
            ),
            (
                deep,
                [dec!(80), dec!(-9), dec!(-7)],
                "매출이 줄고 적자가 이어지고 있습니다.",
            ),
            (
                deep,
                [dec!(100), dec!(-9), dec!(-7)],
                "적자가 이어지고 있습니다.",
            ),
            (
                usual,
                [dec!(120), dec!(12), dec!(-7)],
                "본업에서는 벌었지만 순손실이 났습니다.",
            ),
            (
                usual,
                [dec!(120), dec!(-2), dec!(7)],
                "본업은 적자지만 순이익은 남겼습니다.",
            ),
            (
                usual,
                [dec!(120), dec!(7), dec!(7)],
                "매출은 늘지만 이익은 줄었습니다.",
            ),
        ];
        for (before, now, wanted) in cases {
            assert_eq!(of(before, now), wanted);
        }
    }

    #[test]
    fn a_price_is_told_in_english() {
        speak_here(Language::English);
        let (mut f, mut courses) = usual();
        let days = sample::candles(&f.symbol, Interval::Day);
        let middle = courses.of(Kind::Per).unwrap().past.middle;
        for (times, verdict, end) in [
            (dec!(0.3), "Low vs. past", "on the low side for the past "),
            (dec!(1), "Mid-range", "around the middle for the past "),
            (dec!(3), "High vs. past", "on the high side for the past "),
        ] {
            f.per = Some(middle * times);
            courses.update(&f, &days);
            let finding = price(&f, Some(&courses));
            let (word, words) = said(&finding);
            assert_eq!(word, verdict);
            assert!(words.starts_with("The stock trades at "), "{words}");
            assert!(
                words.contains(&format!("x annual earnings, {end}")),
                "{words}"
            );
            let names: Vec<&str> = finding.figures.iter().map(|f| &*f.name).collect();
            assert_eq!(names, ["P/E", "Past median", "Days lower than now"]);
        }
        f.per = Some(dec!(31.06));
        let wanted = "The stock trades at 31.1x annual earnings. \
                      Without past prices this can't be compared with earlier times.";
        assert_eq!(said(&price(&f, None)), (format::UNKNOWN, wanted));
        f.latest.operating_income = billions(dec!(3));
        f.latest.net_income = billions(dec!(-5));
        (f.per, f.equity, f.pbr, f.psr) = (None, billions(dec!(-1)), None, Some(dec!(4.2)));
        let wanted = "Because of a net loss, earnings can't be used, and no book value is left, \
                      so the price is measured against revenue. \
                      The stock trades at 4.20x annual revenue.";
        assert_eq!(said(&price(&f, None)), (format::UNKNOWN, wanted));
    }

    #[test]
    fn growth_is_told_in_english() {
        speak_here(Language::English);
        let before = [dec!(100), dec!(10), dec!(8)];
        let loss = [dec!(100), dec!(-5), dec!(-5)];
        for (before, now, wanted) in [
            (
                before,
                [dec!(112), dec!(13), dec!(9)],
                "Growing: In FY2025, revenue rose 12.0% from the year before and operating income rose 30.0%.",
            ),
            (
                before,
                [dec!(112), dec!(8), dec!(9)],
                "Only revenue up: In FY2025, revenue rose 12.0% from the year before, but operating income fell 20.0%.",
            ),
            (
                before,
                [dec!(101), dec!(10.1), dec!(9)],
                "Little changed: In FY2025, revenue and operating income were about the same as the year before.",
            ),
            (
                before,
                [dec!(250), dec!(40), dec!(9)],
                "Growing: In FY2025, revenue grew to 2.50x the level of the year before and operating income grew to 4.00x.",
            ),
            (
                before,
                [dec!(100), dec!(-4), dec!(-4)],
                "Now at a loss: In FY2025, revenue was about the same as the year before and operating income turned negative.",
            ),
            (
                loss,
                [dec!(100), dec!(-4), dec!(-4)],
                "Still at a loss: In FY2025, revenue was about the same as the year before and operating loss narrowed.",
            ),
        ] {
            assert_eq!(growth_of(before, now), wanted);
        }
        let mut f = grown(before, [dec!(120), dec!(12), dec!(9)]);
        f.years[1].period = "2026.01".into();
        let words = growth(&f).words;
        assert!(
            words.starts_with("In FY2026 (ended Jan), revenue rose 20.0%"),
            "{words}"
        );
        f.years[1].period = "2025.12".into();
        let quarter = |name: &str, sales| period(name, [sales, dec!(3), dec!(2)]);
        let names = ["2025.09", "2025.12", "2026.03", "2026.06", "2026.09"];
        let sales = [dec!(30), dec!(31), dec!(30), dec!(29), dec!(27)];
        let quarters = names.into_iter().zip(sales);
        f.quarters = quarters.map(|(name, sales)| quarter(name, sales)).collect();
        let wanted = "In FY2025, revenue rose 20.0% from the year before, but in the last quarter \
                      it fell 10.0% from the same quarter a year earlier.";
        assert_eq!(said(&growth(&f)), ("Down lately", wanted));
        f.years.clear();
        let wanted = "Revenue in the last quarter fell 10.0% from the same quarter a year earlier.";
        assert_eq!(said(&growth(&f)), ("Shrinking", wanted));
    }

    #[test]
    fn a_margin_is_told_in_english() {
        speak_here(Language::English);
        let of = |before: Decimal, now: Decimal| {
            let year = |own| [dec!(100), own, own];
            let mut f = grown(year(before), year(now));
            f.years.insert(0, period("2023.12", year(before)));
            f.years[2].revenue = billions(dec!(99));
            let finding = profit(&f);
            let (verdict, words) = said(&finding);
            format!("{verdict}: {words}")
        };
        for (before, now, wanted) in [
            (
                dec!(20),
                dec!(25.7),
                "Above usual: Of every $100 of revenue, $26 was left as operating income, more than the usual $20.",
            ),
            (
                dec!(20),
                dec!(20.6),
                "Usual level: Of every $100 of revenue, $21 was left as operating income, about as much as usual.",
            ),
            (
                dec!(9),
                dec!(2.57),
                "Below usual: Of every $100 of revenue, $2.57 was left as operating income, less than the usual $9.00.",
            ),
            (
                dec!(-30),
                dec!(5),
                "Above usual: Of every $100 of revenue, $5.00 was left as operating income. In earlier years there was usually a loss.",
            ),
            (
                dec!(-30),
                dec!(-12),
                "Loss: Every $100 of revenue came with an operating loss of $12, smaller than usual.",
            ),
            (
                dec!(-130),
                dec!(-131),
                "Loss: The operating loss was larger than revenue itself, about the same as usual.",
            ),
            (
                dec!(20),
                dec!(140),
                "Above usual: Operating income is larger than revenue.",
            ),
        ] {
            assert_eq!(of(before, now), wanted);
        }
        let mut f = silent();
        f.roe = Some(dec!(0.12));
        let wanted = "Every $100 of equity earned $12 in a year.";
        assert_eq!(said(&profit(&f)), ("Profitable", wanted));
    }

    #[test]
    fn debt_is_told_in_english() {
        speak_here(Language::English);
        for (debt, verdict, end) in [
            (
                dec!(10.2),
                "Light debt",
                "$200M, less than a month of earnings (EBITDA).",
            ),
            (
                dec!(10.8),
                "Light debt",
                "$800M, about 1 month of earnings (EBITDA).",
            ),
            (
                dec!(15),
                "Light debt",
                "$5B, about 6 months of earnings (EBITDA).",
            ),
            (
                dec!(34),
                "Moderate debt",
                "$24B, about 2.4 years of earnings (EBITDA).",
            ),
            (
                dec!(210),
                "Heavy debt",
                "$200B, about 20 years of earnings (EBITDA).",
            ),
        ] {
            let finding = safety(&owing(debt, dec!(10), dec!(10)));
            let wanted = format!("Debt left after using all cash is {end}");
            assert_eq!(said(&finding), (verdict, &*wanted));
        }
        let lost = safety(&owing(dec!(30), dec!(10), dec!(-2)));
        let wanted =
            "Even after using all cash, $20B of debt is left, and the core business made no money.";
        assert_eq!(said(&lost), ("Heavy debt", wanted));
        let mut f = owing(dec!(1), dec!(6), dec!(-2));
        f.latest.free_cash_flow = billions(dec!(-2));
        let wanted = "It has $5B more cash than debt. \
                      However, $2B of cash flowed out over the last year.";
        assert_eq!(said(&safety(&f)), ("Net cash", wanted));
        let mut f = silent();
        f.debt_ratio = Some(dec!(11));
        let wanted = "Liabilities are 11.0x equity. For banks and insurers that is always so.";
        assert_eq!(said(&safety(&f)), ("High liabilities", wanted));
        f.equity = billions(dec!(-3));
        let wanted = ("Negative equity", "Liabilities exceed assets.");
        assert_eq!(said(&safety(&f)), wanted);
    }

    #[test]
    fn what_owners_get_is_told_in_english() {
        speak_here(Language::English);
        let (ten, none) = (Some(dec!(10)), Some(dec!(0)));
        for (finding, verdict, words) in [
            (
                giving(ten, Some(dec!(2.8)), Some(dec!(3.5))),
                "63% of profit",
                "Of every $100 of net income, $28 went to dividends and $35 to buybacks.",
            ),
            (
                giving(ten, Some(dec!(2.8)), none),
                "28% of profit",
                "Of every $100 of net income, $28 went to dividends, and there were no buybacks.",
            ),
            // What is unknown isn't nothing.
            (
                giving(ten, Some(dec!(2.8)), None),
                "28% of profit",
                "Of every $100 of net income, $28 went to dividends.",
            ),
            (
                giving(ten, none, Some(dec!(3))),
                "30% of profit",
                "Of every $100 of net income, $30 went to buybacks, and there was no dividend.",
            ),
            (
                giving(ten, Some(dec!(8)), Some(dec!(9.5))),
                "175% of profit",
                "For every $100 of net income earned, $80 went to dividends and $95 to buybacks.",
            ),
            (
                giving(Some(dec!(0.1)), Some(dec!(8)), none),
                "More than profit",
                "It returned far more than its net income over the last year: $8B in dividends.",
            ),
            (
                giving(ten, none, none),
                "None",
                "There were no dividends or buybacks over the last year.",
            ),
            (
                giving(Some(dec!(-4)), Some(dec!(2)), Some(dec!(1))),
                "Paid at a loss",
                "It made a loss over the last year but returned $2B in dividends and $1B in buybacks.",
            ),
            (
                giving(None, Some(dec!(2)), none),
                "Paid",
                "It returned $2B in dividends over the last year.",
            ),
        ] {
            assert_eq!(said(&finding), (verdict, words));
        }
    }

    #[test]
    fn a_time_is_told_in_words() {
        speak_here(Language::English);
        let day = |text: &str| text.parse::<NaiveDate>().unwrap();
        for (from, wanted) in [
            ("2022-10-03", "4 years 3 months"),
            ("2025-11-30", "1 year 1 month"),
            ("2025-12-31", "year"),
            ("2024-12-31", "2 years"),
            ("2026-11-30", "month"),
            ("2026-01-31", "11 months"),
        ] {
            assert_eq!(span(day(from), day("2026-12-31")), wanted);
        }
    }

    /// Everything that a company may leave out or make strange is left out or made strange, in
    /// many combinations.
    #[test]
    fn whatever_is_missing_the_sentences_stay_whole() {
        for language in [Language::Korean, Language::English] {
            speak_here(language);
            try_everything(language);
        }
    }

    fn try_everything(language: Language) {
        let (usual, mut courses) = usual();
        let days = sample::candles(&usual.symbol, Interval::Day);
        let days = &days[days.len() - 150..];
        let mut state = 7u32;
        let mut next = |count: u32| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 16) % count
        };
        for round in 0..1_000 {
            let mut f = usual.clone();
            let Fundamentals {
                latest,
                years,
                quarters,
                market_cap,
                equity,
                liabilities,
                debt,
                cash,
                ..
            } = &mut f;
            let periods = years.iter_mut().chain(quarters).chain([latest]);
            let parts = periods.flat_map(|p| {
                [
                    &mut p.revenue,
                    &mut p.operating_income,
                    &mut p.net_income,
                    &mut p.ebitda,
                    &mut p.free_cash_flow,
                    &mut p.dividends,
                    &mut p.buybacks,
                    &mut p.equity,
                ]
            });
            let levels = [market_cap, equity, liabilities, debt, cash];
            for part in parts.chain(levels) {
                match next(8) {
                    0 | 1 => *part = None,
                    2 => *part = part.map(|v| -v),
                    3 => *part = Some(Decimal::ZERO),
                    4 => *part = part.map(|v| v * dec!(1000)),
                    5 => *part = part.map(|v| v / dec!(1000)),
                    _ => {}
                }
            }
            f.years.truncate(next(6) as usize);
            f.quarters.truncate(next(9) as usize);
            let f = settled(f);
            let courses = (next(3) > 0).then(|| {
                courses.update(&f, days);
                &courses
            });
            let mut all: Vec<String> = vec![headline(&f, courses)];
            for subject in Subject::ALL {
                let finding = of(subject, &f, courses);
                assert!(finding.figures.len() <= 3, "{finding:?}");
                assert_ne!(finding.verdict.as_deref(), Some(""));
                all.push(finding.words);
                all.extend(finding.verdict);
                all.extend(
                    finding
                        .figures
                        .into_iter()
                        .map(|f| format!("{} {}", f.name, f.value)),
                );
            }
            for words in &all {
                let is_whole = !words.is_empty() && words.trim() == words;
                assert!(is_whole && !words.contains("  "), "{round}: {words:?}");
                if language == Language::English {
                    let is_hangul = |c: char| ('가'..='힣').contains(&c);
                    assert!(!words.contains(is_hangul), "{round}: {words:?}");
                    assert!(
                        words.is_ascii() || !words.contains(['원', '배']),
                        "{words:?}"
                    );
                    let begins = words
                        .replace("vs. ", "")
                        .split(". ")
                        .all(|part| !part.starts_with(|c: char| c.is_lowercase()));
                    assert!(begins, "{round}: {words:?}");
                    for twice in ["the the", "the usual less", "less than less", "<1% of net"] {
                        assert!(!words.contains(twice), "{round}: {words:?}");
                    }
                }
                for strange in ["None", "NaN", "inf", "Some", "()", "..", " ,"] {
                    // Who returns nothing has this verdict.
                    let is_verdict = words == "None" && language == Language::English;
                    assert!(is_verdict || !words.contains(strange), "{round}: {words:?}");
                }
            }
            for sentence in all[0].lines().chain([&*all[1]]) {
                let end = match language {
                    Language::Korean => "니다.",
                    Language::English => ".",
                };
                assert!(sentence.ends_with(end), "{round}: {sentence:?}");
            }
        }
    }
}
