//! All figures at the end of the page, for who wants to see them all: what the market pays, how
//! the price has moved, and every line of the reports, year by year or quarter by quarter.

use eframe::egui::{Align, Align2, Id, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2};
use vs_core::{
    Balance, Candle, Currency, Decimal, Figures, Fundamentals, Interval, Origin, Part, Phrase,
    Store, Symbol, phrase, tr, trf,
};

use super::find::{self, Entry, Turn};
use super::movement::{Movement, Since};
use crate::app::figures::{self, kind, kind::Kind};
use crate::app::stock::figures_of;
use crate::format;
use crate::theme;
use crate::ui::menus;
use crate::ui::motion;
use crate::ui::page::{self, Grid, SECTION};
use crate::ui::spot::{self, With};
use crate::ui::text;
use crate::ui::widgets::{Choice, words};

const ROW: f32 = 32.0;
/// Between two groups.
const BETWEEN: f32 = 26.0;
/// What the names take in front of the periods.
const NAME: f32 = 190.0;
const SMALL: f32 = 13.0;
const SIZE: f32 = 14.5;

const ALL: Phrase = phrase("모든 지표", "All figures");
const WORTH: Phrase = phrase("기업 가치", "Valuation");
const CHANGE: Phrase = phrase("주가 변화", "Price change");
const PLACE: Phrase = phrase("주가 위치와 변동", "Price range and volatility");
const REPORTS: Phrase = phrase("실적의 모든 항목", "All reported items");

/// How long a period is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum By {
    #[default]
    Year,
    Quarter,
}

#[derive(Default)]
pub struct State {
    by: By,
    /// What somebody looks for is only there among these.
    wanted: Option<By>,
}

impl State {
    pub fn turn_to(&mut self, by: By) {
        self.wanted = Some(by);
    }
}

pub fn show(ui: &mut Ui, store: &Store, grid: &Grid, state: &mut State, symbol: &Symbol) {
    let Some(Ok(f)) = figures_of(store, symbol) else {
        // The top of the page says why there is nothing, or that it is on its way.
        return;
    };
    ui.add_space(SECTION);
    let days = store.candles.get(&(symbol.clone(), Interval::Day));
    let days = days.map_or(&[][..], |(days, _)| days);
    ui.push_id("everything", |ui| {
        market(ui, grid, symbol, f, days);
        ui.add_space(SECTION);
        reports(ui, f, state);
        figures::notes(ui, f);
    });
}

/// All that stands here, for who looks for something of it. Without the figures nothing does.
pub fn entries(
    symbol: &Symbol,
    f: Option<&Fundamentals>,
    days: &[Candle],
    State { by, .. }: &State,
) -> Vec<Entry> {
    let untold = |name, part| Entry::untold(name, part, tr!("알 수 없음", "Unknown"));
    let start = |name: Phrase, id: Id| match f {
        Some(_) => Entry::start(name.get(), id),
        None => untold(name.get(), find::START.get()),
    };
    let line = |name, part: Phrase, value: Option<String>, id: Id| match f {
        Some(_) => Entry::line(name, part.get(), value, id),
        None => untold(name, part.get()),
    };
    let label = |title: Phrase| spot::name(("label", title.get()));
    let mut all = vec![
        start(WORTH, label(ALL)),
        start(CHANGE, label(CHANGE)),
        start(PLACE, label(PLACE)),
        start(REPORTS, label(REPORTS)),
    ];
    for kind in VALUE {
        let id = spot::name(("figure", symbol, kind));
        let value = f.map(|f| figures::text_of(f, kind));
        all.push(line(kind.name(), WORTH, value, id));
    }
    let movement = Movement::of(days);
    let fact = |name: &str| spot::name(("fact", name));
    for (name, since) in SINCE {
        let name = name.get();
        let now = movement.as_ref().and_then(|m| m.since(since));
        let now = now.map(format::signed_percent);
        all.push(line(name, CHANGE, now, fact(name)));
    }
    let currency = f.map_or(symbol.country().currency(), |f| f.currency);
    for (name, now, _) in places(movement.as_ref(), currency) {
        all.push(line(name, PLACE, now, fact(name)));
    }
    let known = f.map(|f| (f, periods(f, By::Year), periods(f, By::Quarter)));
    for (title, lines) in GROUPS {
        let title = title.get();
        let Some((f, years, quarters)) = &known else {
            all.push(untold(title, find::START.get()));
            all.extend(lines.iter().map(|line| untold(line.name.get(), title)));
            continue;
        };
        // What can be seen already needs no turn.
        let mut places = [(By::Year, years), (By::Quarter, quarters)];
        places.sort_by_key(|(at, _)| at != by);
        let place = |line: &Line| {
            let at = places.iter().find(|(by, all)| line.is_told(*by, all));
            at.map(|(by, _)| *by)
        };
        let first = lines.iter().filter_map(place).min_by_key(|at| at != by);
        let start = spot::name(("group", title));
        all.push(match first {
            Some(at) => Entry::start(title, start).after(Turn::By(at)),
            None => Entry::untold(title, find::START.get(), lines[0].why_not()),
        });
        for line in lines {
            let Some(at) = place(line) else {
                all.push(Entry::untold(line.name.get(), title, line.why_not()));
                continue;
            };
            // A single quarter only counts where no year says anything, or it would be taken for
            // one.
            let now = match line.is_told(By::Year, years) {
                true => years.last(),
                false => quarters.last(),
            };
            let now = now.and_then(line.of);
            let now = now.map(|now| write(line, f.currency, now));
            let id = spot::name(("line", symbol, title, line.name.get()));
            all.push(Entry::line(line.name.get(), title, now, id).after(Turn::By(at)));
        }
    }
    all
}

// --- What the market says -----------------------------------------------------

const VALUE: [Kind; 11] = [
    Kind::MarketCap,
    Kind::EnterpriseValue,
    Kind::Per,
    Kind::Pbr,
    Kind::Psr,
    Kind::EvEbitda,
    Kind::Peg,
    Kind::CashYield,
    Kind::Dividend,
    Kind::Buyback,
    Kind::ShareholderYield,
];

const SINCE: [(Phrase, Since); 8] = [
    (phrase("7일", "7 days"), Since::Days(7)),
    (phrase("1개월", "1 month"), Since::Months(1)),
    (phrase("3개월", "3 months"), Since::Months(3)),
    (phrase("6개월", "6 months"), Since::Months(6)),
    (phrase("올해", "Year to date"), Since::NewYear),
    (phrase("1년", "1 year"), Since::Months(12)),
    (phrase("3년", "3 years"), Since::Months(36)),
    (phrase("5년", "5 years"), Since::Months(60)),
];

/// How highly the company is valued, side by side with how its price got there.
fn market(ui: &mut Ui, grid: &Grid, symbol: &Symbol, f: &Fundamentals, days: &[Candle]) {
    let is_sample = f.origin == Origin::Sample;
    let movement = Movement::of(days);
    page::columns(ui, grid, [1, 1, 1], |[value, change, place]| {
        page::section_about(value, &ALL, &WORTH, is_sample, |_| {});
        for kind in VALUE {
            figures::row(value, symbol, Some(f), kind);
        }
        page::section_about(
            change,
            &CHANGE,
            tr!("배당 제외", "Without dividends"),
            false,
            |_| {},
        );
        for (name, since) in SINCE {
            let now = movement.as_ref().and_then(|m| m.since(since));
            let what = tr!(
                "그때의 종가와 지금 주가를 견줍니다. 액면분할은 반영하고 배당은 넣지 않았습니다.",
                "The price now against the close at that time. Adjusted for stock splits, without dividends."
            );
            fact(change, &name, now.map(format::signed_percent), what);
        }
        page::section(place, &PLACE, |_| {});
        for (name, text, what) in places(movement.as_ref(), f.currency) {
            fact(place, name, text, what);
        }
    });
}

type Fact = (&'static str, Option<String>, &'static str);

fn places(movement: Option<&Movement>, currency: Currency) -> [Fact; 9] {
    let of = |get: &dyn Fn(&Movement) -> Option<Decimal>, write: &dyn Fn(Decimal) -> String| {
        movement.and_then(get).map(write)
    };
    let price = |v| format::money(currency, v);
    let signed = format::signed_percent;
    [
        (
            tr!("52주 최고가", "52-week high"),
            of(&|m| m.highest(), &price),
            tr!(
                "지난 1년 동안 장중에 가장 높았던 가격입니다.",
                "The highest price during trading in the last year."
            ),
        ),
        (
            tr!("52주 최저가", "52-week low"),
            of(&|m| m.lowest(), &price),
            tr!(
                "지난 1년 동안 장중에 가장 낮았던 가격입니다.",
                "The lowest price during trading in the last year."
            ),
        ),
        (
            tr!("최고가보다", "From 52-week high"),
            of(&|m| m.from(m.highest()), &signed),
            tr!(
                "52주 최고가에서 지금 주가가 얼마나 내려와 있는지 나타냅니다.",
                "How far the price is below its 52-week high."
            ),
        ),
        (
            tr!("최저가보다", "From 52-week low"),
            of(&|m| m.from(m.lowest()), &signed),
            tr!(
                "52주 최저가에서 지금 주가가 얼마나 올라와 있는지 나타냅니다.",
                "How far the price is above its 52-week low."
            ),
        ),
        (
            tr!("50일 평균보다", "vs. 50-day average"),
            of(&|m| m.from(m.average(50)), &signed),
            tr!(
                "최근 50거래일 종가의 평균과 지금 주가를 견줍니다.",
                "The price now against the average close of the last 50 trading days."
            ),
        ),
        (
            tr!("200일 평균보다", "vs. 200-day average"),
            of(&|m| m.from(m.average(200)), &signed),
            tr!(
                "최근 200거래일 종가의 평균과 지금 주가를 견줍니다. 긴 흐름을 볼 때 씁니다.",
                "The price now against the average close of the last 200 trading days. It shows the long trend."
            ),
        ),
        (
            tr!("1년 변동성", "1-year volatility"),
            of(&|m| m.volatility(), &format::percent),
            tr!(
                "하루하루의 등락 폭을 1년 단위로 바꾼 값입니다. 클수록 주가가 크게 오르내립니다.",
                "The size of the daily moves, scaled to a year. The larger it is, the more the price swings."
            ),
        ),
        (
            tr!("1년 최대 낙폭", "1-year max drawdown"),
            of(&|m| m.deepest(), &signed),
            tr!(
                "지난 1년 동안 이전 고점의 종가에서 가장 많이 떨어졌을 때의 폭입니다.",
                "The deepest fall from an earlier highest close within the last year."
            ),
        ),
        (
            tr!("하루 평균 거래대금", "Avg. daily turnover"),
            of(&|m| m.turnover(), &|v| format::amount(currency, v)),
            tr!(
                "최근 20거래일의 종가에 거래량을 곱해 평균한 값입니다. 토스증권이 알려 준 거래량만 셉니다.",
                "Close times volume, averaged over the last 20 trading days. Only volume reported by Toss Securities counts."
            ),
        ),
    ]
}

/// As high as the figures beside it.
pub fn fact(ui: &mut Ui, name: &str, value: Option<String>, what: &str) {
    figures::fact(ui, 34.0, name, value, what);
}

fn said(value: &str) -> &str {
    match value {
        format::UNKNOWN => tr!("알 수 없음", "Unknown"),
        value => value,
    }
}

fn color_of(value: &str) -> eframe::egui::Color32 {
    match value {
        format::UNKNOWN => theme::muted(),
        _ => theme::text(),
    }
}

// --- What the reports say -----------------------------------------------------

/// A year, a quarter, or the last four quarters.
struct Period {
    name: String,
    now: Figures,
    /// The same one of the year before.
    before: Option<Figures>,
    /// For each share of today. Of earlier periods it follows from the figures.
    own: Option<[Option<Decimal>; 2]>,
}

type Of = fn(&Period) -> Option<Decimal>;

enum Write {
    Amount,
    Percent,
    Growth,
    Times,
    Money,
    /// Money of which every part of a cent counts.
    Dividend,
    Shares,
}

struct Line {
    name: Phrase,
    of: Of,
    write: Write,
    /// Whether a quarter tells it, too. What is earned with what a company owns is of a year.
    is_short: bool,
    what: Phrase,
}

const fn line(name: Phrase, write: Write, of: Of, what: Phrase) -> Line {
    Line {
        name,
        of,
        write,
        is_short: true,
        what,
    }
}

impl Line {
    /// Whether it stands among these. A bank tells no sales, and many companies no research.
    fn is_told(&self, by: By, periods: &[Period]) -> bool {
        let is_told = periods.iter().any(|p| (self.of)(p).is_some());
        is_told && (by == By::Year || self.is_short)
    }

    /// Why it stands nowhere.
    fn why_not(&self) -> &'static str {
        match self.write {
            Percent | Growth | Times => tr!("계산할 수 없음", "Can't calculate"),
            Amount | Money | Dividend | Shares => tr!("공시에 없음", "Not in filings"),
        }
    }
}

/// Only for a whole year.
const fn yearly(name: Phrase, write: Write, of: Of, what: Phrase) -> Line {
    Line {
        is_short: false,
        ..line(name, write, of, what)
    }
}

fn share(a: Option<Decimal>, b: Option<Decimal>) -> Option<Decimal> {
    a?.checked_div(b.filter(|b| *b > Decimal::ZERO)?)
}

fn minus(a: Option<Decimal>, b: Option<Decimal>) -> Option<Decimal> {
    a?.checked_sub(b?)
}

fn plus(a: Option<Decimal>, b: Option<Decimal>) -> Option<Decimal> {
    a?.checked_add(b?)
}

impl Period {
    fn margin(&self, part: Part) -> Option<Decimal> {
        self.now.margin(part)
    }

    /// Nothing grows from a loss.
    fn growth(&self, part: Part) -> Option<Decimal> {
        let before = part(self.before.as_ref()?);
        share(minus(part(&self.now), before), before)
    }

    fn net_debt(&self) -> Option<Decimal> {
        minus(self.now.balance.debt, self.now.balance.cash)
    }

    fn per_share(&self, part: Part) -> Option<Decimal> {
        share(part(&self.now), self.now.shares)
    }

    fn eps(&self) -> Option<Decimal> {
        self.own.map_or_else(|| self.now.eps(), |[eps, _]| eps)
    }

    fn bps(&self) -> Option<Decimal> {
        self.own
            .map_or_else(|| self.per_share(|f| f.equity), |[_, bps]| bps)
    }

    /// What the company has declared, or else what was paid for each of the shares.
    fn dividend(&self) -> Option<Decimal> {
        let paid = || Some(self.per_share(|f| f.dividends)?.round_dp(4));
        self.now.dividend_per_share.or_else(paid)
    }

    fn roic(&self) -> Option<Decimal> {
        let earned = minus(self.now.operating_income, self.now.taxes);
        share(earned, plus(self.now.equity, self.net_debt()))
    }

    fn paid(&self) -> Option<Decimal> {
        plus(self.now.dividends, self.now.buybacks)
    }
}

use Write::{Amount, Dividend, Growth, Money, Percent, Shares, Times};

const GROUPS: [(Phrase, &[Line]); 7] = [
    (
        phrase("손익", "Income statement"),
        &[
            line(
                phrase("매출", "Revenue"),
                Amount,
                |p| p.now.revenue,
                phrase(
                    "물건과 서비스를 팔아 번 돈입니다.",
                    "Money earned by selling goods and services.",
                ),
            ),
            line(
                phrase("매출총이익", "Gross profit"),
                Amount,
                |p| p.now.gross_profit,
                phrase(
                    "매출에서 만들거나 사 온 비용만 뺀 이익입니다.",
                    "Revenue minus only the cost of making or buying what was sold.",
                ),
            ),
            line(
                phrase("연구개발비", "R&D"),
                Amount,
                |p| p.now.research,
                phrase(
                    "새 제품과 기술에 쓴 비용입니다.",
                    "Spending on new products and technology.",
                ),
            ),
            line(
                phrase("영업이익", "Operating income"),
                Amount,
                |p| p.now.operating_income,
                phrase(
                    "본업으로 남긴 이익입니다.",
                    "Profit from the core business.",
                ),
            ),
            line(
                phrase("감가상각비", "Depreciation (D&A)"),
                Amount,
                |p| p.now.depreciation,
                phrase(
                    "설비와 무형자산이 닳은 만큼 비용으로 적은 금액입니다. 실제로 나간 현금은 아닙니다.",
                    "The wear of equipment and intangible assets, booked as a cost. No cash goes out for it.",
                ),
            ),
            line(
                phrase("EBITDA", "EBITDA"),
                Amount,
                |p| p.now.ebitda,
                phrase(
                    "영업이익에 감가상각비를 더한 값입니다.",
                    "Operating income plus depreciation and amortization.",
                ),
            ),
            line(
                phrase("이자비용", "Interest expense"),
                Amount,
                |p| p.now.interest,
                phrase("빌린 돈에 낸 이자입니다.", "Interest on borrowed money."),
            ),
            line(
                phrase("법인세", "Income tax"),
                Amount,
                |p| p.now.taxes,
                phrase(
                    "이익에 매겨진 세금입니다. 돌려받으면 0보다 작습니다.",
                    "Tax on the profit. Below zero if it was refunded.",
                ),
            ),
            line(
                phrase("순이익", "Net income"),
                Amount,
                |p| p.now.net_income,
                phrase(
                    "모든 비용과 세금을 빼고 주주에게 남은 이익입니다.",
                    "Profit left for shareholders after all costs and taxes.",
                ),
            ),
        ],
    ),
    (
        phrase("성장", "Growth"),
        &[
            line(
                phrase("매출 증가율", "Revenue growth"),
                Growth,
                |p| p.growth(|f| f.revenue),
                phrase(
                    "1년 전 같은 기간보다 매출이 얼마나 늘었는지 나타냅니다.",
                    "How much revenue has grown from the same period a year earlier.",
                ),
            ),
            line(
                phrase("영업이익 증가율", "Operating income growth"),
                Growth,
                |p| p.growth(|f| f.operating_income),
                phrase(
                    "1년 전 같은 기간과 견줍니다. 그때가 적자였으면 계산하지 않습니다.",
                    "Against the same period a year earlier. Not calculated if that was a loss.",
                ),
            ),
            line(
                phrase("EBITDA 증가율", "EBITDA growth"),
                Growth,
                |p| p.growth(|f| f.ebitda),
                phrase(
                    "1년 전 같은 기간과 견줍니다. 그때가 적자였으면 계산하지 않습니다.",
                    "Against the same period a year earlier. Not calculated if that was a loss.",
                ),
            ),
            line(
                phrase("순이익 증가율", "Net income growth"),
                Growth,
                |p| p.growth(|f| f.net_income),
                phrase(
                    "1년 전 같은 기간과 견줍니다. 그때가 적자였으면 계산하지 않습니다.",
                    "Against the same period a year earlier. Not calculated if that was a loss.",
                ),
            ),
            line(
                phrase("EPS 증가율", "EPS growth"),
                Growth,
                |p| p.growth(Figures::eps),
                phrase(
                    "한 주가 번 순이익이 1년 전 같은 기간보다 얼마나 늘었는지 나타냅니다. 자사주를 사들이면 순이익보다 빨리 늡니다.",
                    "How much the net income of each share has grown from the same period a year earlier. With buybacks it grows faster than net income.",
                ),
            ),
            line(
                phrase("잉여현금흐름 증가율", "Free cash flow growth"),
                Growth,
                |p| p.growth(|f| f.free_cash_flow),
                phrase(
                    "1년 전 같은 기간과 견줍니다. 그때가 0보다 작았으면 계산하지 않습니다.",
                    "Against the same period a year earlier. Not calculated if that was below zero.",
                ),
            ),
        ],
    ),
    (
        phrase("수익성", "Profitability"),
        &[
            line(
                phrase("매출총이익률", "Gross margin"),
                Percent,
                |p| p.margin(|f| f.gross_profit),
                phrase("매출총이익 ÷ 매출입니다.", "Gross profit ÷ revenue."),
            ),
            line(
                phrase("연구개발비 비중", "R&D/revenue"),
                Percent,
                |p| p.margin(|f| f.research),
                phrase("연구개발비 ÷ 매출입니다.", "R&D ÷ revenue."),
            ),
            line(
                phrase("영업이익률", "Operating margin"),
                Percent,
                |p| p.margin(|f| f.operating_income),
                phrase("영업이익 ÷ 매출입니다.", "Operating income ÷ revenue."),
            ),
            line(
                phrase("EBITDA 마진", "EBITDA margin"),
                Percent,
                |p| p.margin(|f| f.ebitda),
                phrase("EBITDA ÷ 매출입니다.", "EBITDA ÷ revenue."),
            ),
            line(
                phrase("순이익률", "Net margin"),
                Percent,
                |p| p.margin(|f| f.net_income),
                phrase("순이익 ÷ 매출입니다.", "Net income ÷ revenue."),
            ),
            yearly(
                phrase("ROE", "ROE"),
                Percent,
                |p| p.now.roe(),
                phrase(
                    "순이익 ÷ 기간 말 자본입니다.",
                    "Net income ÷ equity at the end of the period.",
                ),
            ),
            yearly(
                phrase("ROA", "ROA"),
                Percent,
                |p| share(p.now.net_income, p.now.balance.assets),
                phrase(
                    "순이익 ÷ 기간 말 자산입니다.",
                    "Net income ÷ assets at the end of the period.",
                ),
            ),
            yearly(
                phrase("ROIC", "ROIC"),
                Percent,
                Period::roic,
                phrase(
                    "(영업이익 − 법인세) ÷ (자본 + 차입금 − 현금)입니다. 빚이 많다고 높아지지 않습니다.",
                    "(Operating income − income tax) ÷ (equity + debt − cash). It doesn't rise just because of more debt.",
                ),
            ),
            yearly(
                phrase("자산 회전율", "Asset turnover"),
                Times,
                |p| share(p.now.revenue, p.now.balance.assets),
                phrase(
                    "매출 ÷ 자산입니다. 가진 자산으로 얼마나 많이 파는지 나타냅니다.",
                    "Revenue ÷ assets. How much is sold with the assets there are.",
                ),
            ),
        ],
    ),
    (
        phrase("현금흐름", "Cash flow"),
        &[
            line(
                phrase("영업활동 현금흐름", "Operating cash flow"),
                Amount,
                |p| p.now.operating_cash_flow,
                phrase(
                    "본업으로 실제 들어온 현금입니다.",
                    "Cash that really came in from the core business.",
                ),
            ),
            line(
                phrase("설비투자", "Capex"),
                Amount,
                |p| p.now.capital_expenditure,
                phrase(
                    "공장과 장비 등에 쓴 현금입니다.",
                    "Cash spent on plants, equipment and the like.",
                ),
            ),
            line(
                phrase("잉여현금흐름(FCF)", "Free cash flow (FCF)"),
                Amount,
                |p| p.now.free_cash_flow,
                phrase(
                    "영업활동 현금흐름에서 설비투자를 뺀 돈입니다.",
                    "Operating cash flow minus capex.",
                ),
            ),
            line(
                phrase("FCF 마진", "FCF margin"),
                Percent,
                |p| p.margin(|f| f.free_cash_flow),
                phrase("잉여현금흐름 ÷ 매출입니다.", "Free cash flow ÷ revenue."),
            ),
            line(
                phrase("설비투자 비중", "Capex/revenue"),
                Percent,
                |p| p.margin(|f| f.capital_expenditure),
                phrase("설비투자 ÷ 매출입니다.", "Capex ÷ revenue."),
            ),
            line(
                phrase("순이익 대비 영업현금", "Cash conversion"),
                Percent,
                |p| share(p.now.operating_cash_flow, p.now.net_income),
                phrase(
                    "영업활동 현금흐름 ÷ 순이익입니다. 오래 100%보다 낮으면 장부의 이익만큼 현금이 들어오지 않는 것입니다.",
                    "Operating cash flow ÷ net income. If it stays below 100% for long, less cash comes in than the profit in the books.",
                ),
            ),
        ],
    ),
    (
        phrase("재무 상태", "Balance sheet"),
        &[
            line(
                phrase("자산", "Assets"),
                Amount,
                |p| p.now.balance.assets,
                phrase(
                    "회사가 가진 모든 것입니다. 기간의 마지막 날 기준입니다.",
                    "Everything the company owns, as of the last day of the period.",
                ),
            ),
            line(
                phrase("부채", "Liabilities"),
                Amount,
                |p| p.now.balance.liabilities,
                phrase(
                    "갚거나 내줘야 하는 모든 것입니다. 빌린 돈 말고 외상값 등도 들어갑니다.",
                    "Everything it has to repay or deliver. Besides borrowed money this includes unpaid bills and the like.",
                ),
            ),
            line(
                phrase("자본", "Equity"),
                Amount,
                |p| p.now.equity,
                phrase(
                    "자산에서 부채를 뺀 주주의 몫입니다.",
                    "Assets minus liabilities, the shareholders' part.",
                ),
            ),
            line(
                phrase("유동자산", "Current assets"),
                Amount,
                |p| p.now.balance.current_assets,
                phrase(
                    "1년 안에 현금이 될 자산입니다.",
                    "Assets that turn into cash within a year.",
                ),
            ),
            line(
                phrase("유동부채", "Current liabilities"),
                Amount,
                |p| p.now.balance.current_liabilities,
                phrase(
                    "1년 안에 갚을 부채입니다.",
                    "Liabilities due within a year.",
                ),
            ),
            line(
                phrase("현금", "Cash"),
                Amount,
                |p| p.now.balance.cash,
                phrase(
                    "곧 현금으로 바꿀 수 있는 단기금융상품도 들어갑니다.",
                    "Includes short-term investments that can soon be turned into cash.",
                ),
            ),
            line(
                phrase("차입금", "Debt"),
                Amount,
                |p| p.now.balance.debt,
                phrase("이자를 내고 빌린 돈입니다.", "Money borrowed at interest."),
            ),
            line(
                phrase("순차입금", "Net debt"),
                Amount,
                Period::net_debt,
                phrase(
                    "차입금에서 현금을 뺀 값입니다. 0보다 작으면 현금이 더 많습니다.",
                    "Debt minus cash. Below zero there is more cash.",
                ),
            ),
            line(
                phrase("부채비율", "Liabilities/equity"),
                Percent,
                |p| share(p.now.balance.liabilities, p.now.equity),
                phrase(
                    "부채 ÷ 자본입니다. 은행이나 보험은 원래 높습니다.",
                    "Liabilities ÷ equity. It is always high for banks and insurers.",
                ),
            ),
            line(
                phrase("유동비율", "Current ratio"),
                Percent,
                |p| {
                    share(
                        p.now.balance.current_assets,
                        p.now.balance.current_liabilities,
                    )
                },
                phrase(
                    "유동자산 ÷ 유동부채입니다. 100%보다 낮으면 1년 안에 갚을 돈이 더 많습니다.",
                    "Current assets ÷ current liabilities. Below 100%, more is due within a year than these assets bring in.",
                ),
            ),
            yearly(
                phrase("순차입금/EBITDA", "Net debt/EBITDA"),
                Times,
                |p| share(p.net_debt(), p.now.ebitda),
                phrase(
                    "EBITDA를 모두 빚 갚는 데 쓴다면 걸리는 햇수와 같습니다. 0보다 작으면 현금이 더 많습니다.",
                    "The years it would take to repay the debt with all of EBITDA. Below zero there is more cash.",
                ),
            ),
            line(
                phrase("이자보상배율", "Interest coverage"),
                Times,
                |p| share(p.now.operating_income, p.now.interest),
                phrase(
                    "영업이익 ÷ 이자비용입니다. 1배보다 작으면 본업의 이익만으로 이자를 다 낼 수 없습니다.",
                    "Operating income ÷ interest expense. Below 1x, profit from the core business alone can't pay all the interest.",
                ),
            ),
        ],
    ),
    (
        phrase("한 주의 몫", "Per share"),
        &[
            line(
                phrase("EPS", "EPS"),
                Money,
                Period::eps,
                phrase(
                    "한 주가 번 순이익입니다. 지난 기간은 그때의 주식 수로 계산하고 액면분할을 반영했습니다.",
                    "Net income of each share. Past periods use the number of shares of that time, adjusted for stock splits.",
                ),
            ),
            line(
                phrase("BPS", "BPS"),
                Money,
                Period::bps,
                phrase(
                    "한 주에 해당하는 자본입니다.",
                    "Equity that belongs to each share.",
                ),
            ),
            line(
                phrase("주당 매출", "Revenue per share"),
                Money,
                |p| p.per_share(|f| f.revenue),
                phrase("매출 ÷ 주식 수입니다.", "Revenue ÷ number of shares."),
            ),
            line(
                phrase("주당 잉여현금흐름", "FCF per share"),
                Money,
                |p| p.per_share(|f| f.free_cash_flow),
                phrase(
                    "잉여현금흐름 ÷ 주식 수입니다.",
                    "Free cash flow ÷ number of shares.",
                ),
            ),
            // Some declare that of a whole year in its first quarter.
            yearly(
                phrase("주당 배당", "Dividend per share"),
                Dividend,
                Period::dividend,
                phrase(
                    "한 주가 받은 배당이며, 액면분할을 반영했습니다. 회사가 주당 금액을 밝히지 않은 기간은 지급한 배당을 주식 수로 나눈 값입니다.",
                    "Dividends received by each share, adjusted for stock splits. Where the company states no amount per share, it is the dividends paid divided by the number of shares.",
                ),
            ),
            line(
                phrase("주식 수", "Number of shares"),
                Shares,
                |p| p.now.shares,
                phrase(
                    "옵션으로 늘어날 수 있는 주식까지 센 평균이며, 액면분할을 반영했습니다.",
                    "The average, including shares that options may add, adjusted for stock splits.",
                ),
            ),
        ],
    ),
    (
        phrase("주주환원", "Shareholder returns"),
        &[
            line(
                phrase("배당", "Dividends"),
                Amount,
                |p| p.now.dividends,
                phrase("주주에게 준 현금입니다.", "Cash paid to shareholders."),
            ),
            line(
                phrase("자사주 매입", "Buybacks"),
                Amount,
                |p| p.now.buybacks,
                phrase(
                    "회사가 자기 주식을 사는 데 쓴 현금입니다.",
                    "Cash the company spent on buying its own shares.",
                ),
            ),
            line(
                phrase("배당성향", "Payout ratio"),
                Percent,
                |p| share(p.now.dividends, p.now.net_income),
                phrase(
                    "배당 ÷ 순이익입니다. 100%를 넘으면 번 돈보다 많이 나눠 준 것입니다.",
                    "Dividends ÷ net income. Above 100%, more was paid out than was earned.",
                ),
            ),
            line(
                phrase("총주주환원율", "Total payout ratio"),
                Percent,
                |p| share(p.paid(), p.now.net_income),
                phrase(
                    "(배당 + 자사주 매입) ÷ 순이익입니다.",
                    "(Dividends + buybacks) ÷ net income.",
                ),
            ),
            line(
                phrase("FCF 대비 환원", "Payout/FCF"),
                Percent,
                |p| share(p.paid(), p.now.free_cash_flow),
                phrase(
                    "(배당 + 자사주 매입) ÷ 잉여현금흐름입니다. 100%를 넘으면 남은 현금보다 많이 돌려준 것입니다.",
                    "(Dividends + buybacks) ÷ free cash flow. Above 100%, more was returned than the cash that was left.",
                ),
            ),
        ],
    ),
];

/// Years have the last twelve months at the end, unless those are the last year.
fn periods(f: &Fundamentals, by: By) -> Vec<Period> {
    let all = match by {
        By::Year => &f.years,
        By::Quarter => &f.quarters,
    };
    let period = |now: &Figures| Period {
        name: match by {
            By::Year => now.period.split('.').next().unwrap_or_default().into(),
            By::Quarter => kind::period_name(&now.period),
        },
        now: now.clone(),
        before: a_year_before(all, now).cloned(),
        own: None,
    };
    let mut periods: Vec<_> = all.iter().map(period).collect();
    let is_over = f.years.last().is_some_and(|last| {
        (last.revenue, last.net_income) == (f.latest.revenue, f.latest.net_income)
    });
    if by == By::Year && !is_over {
        let mut now = f.latest.clone();
        // The press may learn of sales before anybody counts what there is.
        now.equity = f.equity;
        now.balance = Balance {
            assets: f.assets,
            liabilities: f.liabilities,
            current_assets: f.current_assets,
            current_liabilities: f.current_liabilities,
            debt: f.debt,
            cash: f.cash,
        };
        let name = match now.period.contains('.') {
            true => tr!("최근", "TTM").into(),
            false => now.period.clone(),
        };
        periods.push(Period {
            name,
            now,
            before: four_quarters_before(&f.quarters),
            own: Some([f.eps, f.bps]),
        });
    }
    periods
}

/// `2026.09` and `2025` in months.
fn months(period: &str) -> Option<i32> {
    let (year, month) = period.split_once('.').unwrap_or((period, "12"));
    Some(year.parse::<i32>().ok()? * 12 + month.parse::<i32>().ok()?)
}

fn a_year_before<'a>(all: &'a [Figures], now: &Figures) -> Option<&'a Figures> {
    let end = months(&now.period)?;
    // Weeks may shift the end by a month.
    let is_it = |f: &&Figures| months(&f.period).is_some_and(|m| (11..=13).contains(&(end - m)));
    all.iter().find(is_it)
}

/// The sums of the four quarters before the last four, without a gap between them.
fn four_quarters_before(quarters: &[Figures]) -> Option<Figures> {
    let last = &quarters[quarters.len().checked_sub(8)?..];
    let ends: Option<Vec<i32>> = last.iter().map(|f| months(&f.period)).collect();
    let is_whole = ends?
        .windows(2)
        .all(|pair| (2..=4).contains(&(pair[1] - pair[0])));
    if !is_whole {
        return None;
    }
    let sum = |part: Part| last[..4].iter().map(part).sum::<Option<Decimal>>();
    Some(Figures {
        revenue: sum(|f| f.revenue),
        operating_income: sum(|f| f.operating_income),
        net_income: sum(|f| f.net_income),
        ebitda: sum(|f| f.ebitda),
        free_cash_flow: sum(|f| f.free_cash_flow),
        shares: last[3].shares,
        ..Figures::default()
    })
}

fn write(line: &Line, currency: Currency, value: Decimal) -> String {
    match line.write {
        Percent if value.is_zero() => "0%".into(),
        Amount => format::amount(currency, value),
        Percent => format::percent(value),
        Growth => format::growth(value),
        Times => format::times(value),
        Money => format::money(currency, value),
        Dividend => format::per_share(currency, value),
        Shares => trf!("{}주", "{} shares", format::count(value)),
    }
}

fn reports(ui: &mut Ui, f: &Fundamentals, State { by, wanted }: &mut State) {
    let now = *by;
    let top = ui.cursor().top();
    let is_sample = f.origin == Origin::Sample;
    page::section_about(
        ui,
        &REPORTS,
        tr!("공시한 항목만", "Only what was filed"),
        is_sample,
        |_| {},
    );
    let line = Rect::from_min_max(
        pos2(ui.max_rect().left(), top - 6.0),
        pos2(ui.max_rect().right(), top + 26.0),
    );
    let choices = [
        Choice::new(By::Year, tr!("연간", "Yearly")),
        Choice::new(By::Quarter, tr!("분기", "Quarterly")),
    ];
    words(ui, "periods", (line, Align::Max), by, &choices);
    *by = wanted.take().unwrap_or(*by);
    let periods = periods(f, now);
    if periods.is_empty() {
        page::empty(
            ui,
            tr!(
                "공시에서 찾은 기간별 실적이 없습니다.",
                "No results by period were found in the filings."
            ),
            None,
        );
        return;
    }
    let way = [now as usize, *by as usize];
    motion::swap(ui, ui.id().with("periods"), way, |ui| {
        let mut is_first = true;
        for (title, lines) in GROUPS {
            let known = lines.iter().filter(|line| line.is_told(now, &periods));
            let known: Vec<&Line> = known.collect();
            let title = title.get();
            if known.is_empty() {
                continue;
            }
            if !is_first {
                ui.add_space(BETWEEN);
            }
            is_first = false;
            let top = heading(ui, title, &periods);
            for line in known {
                row(ui, f, (title, top), line, &periods);
            }
        }
    });
}

/// Where the values of a period end. A few of them keep as much room as five would take.
fn end_of(rect: Rect, i: usize, count: usize) -> f32 {
    let width = (rect.width() - NAME) / count.max(5) as f32;
    rect.right() - (count - 1 - i) as f32 * width
}

/// The periods stand above each group, as the page is too long to remember them. Returns where
/// that begins.
fn heading(ui: &mut Ui, title: &str, periods: &[Period]) -> f32 {
    let size = vec2(ui.available_width(), 30.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, title));
    spot::mark(ui, spot::name(("group", title)), rect, With::Below);
    let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
    let at = rect.left_center();
    text::paint(ui, at, left, title, theme::semibold(15.5), theme::text());
    for (i, period) in periods.iter().enumerate() {
        let at = pos2(end_of(rect, i, periods.len()), rect.center().y);
        let font = theme::regular(SMALL);
        text::paint_number(ui, at, right, &period.name, font, theme::muted());
    }
    rect.top()
}

fn row(ui: &mut Ui, f: &Fundamentals, (group, top): (&str, f32), line: &Line, periods: &[Period]) {
    let size = vec2(ui.available_width(), ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let values: Vec<String> = periods
        .iter()
        .map(|p| (line.of)(p).map_or(format::UNKNOWN.into(), |v| write(line, f.currency, v)))
        .collect();
    let info = || {
        let all = periods.iter().zip(&values);
        let all = all.map(|(period, value)| format!("{} {}", period.name, said(value)));
        let all = all.collect::<Vec<_>>().join(", ");
        WidgetInfo::labeled(WidgetType::Label, true, format!("{}: {all}", line.name))
    };
    let id = ("line", &f.symbol, group, line.name.get());
    spot::here(ui, spot::name(id), rect, With::Above(top));
    let response = figures::place(ui, id, rect, figures::read(), info);
    // Over the numbers it would only be in the way.
    let name = rect.with_max_x(rect.left() + NAME - 20.0);
    if response.has_focus() || ui.rect_contains_pointer(name) {
        menus::explain(&response, 320.0, |ui| {
            text::paragraph(ui, &line.what, 13.5, theme::text());
        });
    }
    if !ui.is_rect_visible(rect) {
        return;
    }
    let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
    let font = theme::regular(SIZE);
    text::paint(
        ui,
        rect.left_center(),
        left,
        &line.name,
        font,
        theme::muted(),
    );
    let count = periods.len();
    let room = (rect.width() - NAME) / count.max(5) as f32 - 10.0;
    for (i, value) in values.iter().enumerate() {
        // The newest one is what most people look for.
        let font = match i + 1 == count {
            true => theme::semibold,
            false => theme::regular,
        };
        let at = pos2(end_of(rect, i, count), rect.center().y);
        let galley = text::fitted_number(ui, value, font, SIZE, 10.0, room);
        text::put(ui.painter(), at, right, galley, color_of(value));
    }
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;
    use vs_core::sample;

    use super::*;

    fn nvidia() -> Fundamentals {
        sample::fundamentals(&Symbol::new("NVDA")).unwrap()
    }

    fn value(title: &str, name: &str, period: &Period) -> Option<Decimal> {
        let (_, lines) = GROUPS
            .iter()
            .find(|(group, _)| group.korean == title)
            .unwrap();
        let line = lines.iter().find(|line| line.name.korean == name).unwrap();
        (line.of)(period)
    }

    #[test]
    fn the_last_twelve_months_say_the_same_as_the_rest_of_the_page() {
        let f = nvidia();
        let periods = periods(&f, By::Year);
        let now = periods.last().unwrap();
        assert_eq!(now.name, "최근 4분기");
        assert_eq!(periods.len(), f.years.len() + 1);
        let near = |title, name, other: Option<Decimal>| {
            let (own, other) = (value(title, name, now).unwrap(), other.unwrap());
            assert!((own - other).abs() < dec!(0.01), "{name}: {own} {other}");
        };
        near("수익성", "ROE", f.roe);
        near("수익성", "ROA", f.roa);
        near("수익성", "ROIC", f.roic());
        near("수익성", "영업이익률", f.operating_margin);
        near("재무 상태", "부채비율", f.debt_ratio);
        near("재무 상태", "유동비율", f.current_ratio);
        near("재무 상태", "순차입금/EBITDA", f.net_debt_to_ebitda());
        near("한 주의 몫", "EPS", f.eps);
        near("한 주의 몫", "BPS", f.bps);
        near("주주환원", "배당성향", f.payout());
    }

    #[test]
    fn what_a_company_declares_for_a_share_comes_before_what_follows_from_the_sum() {
        let mut f = nvidia();
        for year in &mut f.years {
            year.dividend_per_share = Some(dec!(1.47));
        }
        let of = |f: &Fundamentals| value("한 주의 몫", "주당 배당", &periods(f, By::Year)[0]);
        assert_eq!(of(&f), Some(dec!(1.47)));
        f.years[0].dividend_per_share = None;
        let (paid, shares) = (f.years[0].dividends.unwrap(), f.years[0].shares.unwrap());
        assert_eq!(of(&f), Some((paid / shares).round_dp(4)));
        // A quarter may have all of a year, or nothing.
        let (_, lines) = GROUPS
            .iter()
            .find(|(group, _)| group.korean == "한 주의 몫")
            .unwrap();
        let line = lines
            .iter()
            .find(|line| line.name.korean == "주당 배당")
            .unwrap();
        assert!(!line.is_short);
    }

    #[test]
    fn a_year_that_has_just_ended_stands_there_once() {
        let mut f = nvidia();
        f.latest = f.years.last().unwrap().clone();
        assert_eq!(periods(&f, By::Year).len(), f.years.len());
    }

    #[test]
    fn a_quarter_is_measured_against_the_same_one_of_the_year_before() {
        let mut f = nvidia();
        let quarters = periods(&f, By::Quarter);
        let first = value("성장", "매출 증가율", &quarters[0]);
        assert_eq!(first, None);
        let last = value("성장", "매출 증가율", quarters.last().unwrap());
        let (now, before) = (
            f.quarters[7].revenue.unwrap(),
            f.quarters[3].revenue.unwrap(),
        );
        assert_eq!(last, Some((now - before) / before));
        // Nothing grows from a loss, and a gap is no year.
        f.quarters[3].net_income = Some(dec!(-5));
        let quarters = periods(&f, By::Quarter);
        assert_eq!(value("성장", "순이익 증가율", &quarters[7]), None);
        assert!(four_quarters_before(&f.quarters).is_some());
        f.quarters.remove(2);
        assert!(four_quarters_before(&f.quarters).is_none());
    }
}
