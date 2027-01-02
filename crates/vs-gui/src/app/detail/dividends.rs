//! What a share gets: how much of it came in each year, whether that goes on to grow, whether the
//! company can afford it, and when it comes. Who wants to see every single payment gets them all
//! at the same place.

mod words;

use eframe::egui::{Align2, Color32, Rect, Sense, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};
use vs_core::chrono::{Datelike, NaiveDate};
use vs_core::{
    Country, Currency, Decimal, Fundamentals, Link, Origin, Payout, Payouts, Phrase, Source, Store,
    Symbol, TradeMode, is_english, phrase, tr, trf,
};

use self::words::{Afford, Known, Part, afforded};
use super::everything::fact;
use super::find::{self, Entry, Turn};
use crate::app::payouts::{History, rhythm};
use crate::app::stock::figures_of;
use crate::app::{Act, Cx, Page, figures, is_cut_off};
use crate::format::{self, own};
use crate::theme;
use crate::ui::icons::Icon;
use crate::ui::menus;
use crate::ui::motion;
use crate::ui::page::{self, Grid};
use crate::ui::spot;
use crate::ui::text;
use crate::ui::widgets::{icon_button, more, skeleton};

const TITLE: Phrase = phrase("배당", "Dividends");
const ABOUT: Phrase = phrase("한 주에, 세전", "Per share, before tax");
const YEAR: Phrase = phrase("최근 1년", "Last 12 months");
const GROWTH: Phrase = phrase("늘어난 속도", "Dividend growth");
const AFFORD: Phrase = phrase("배당 여력", "Dividend coverage");
const LAST: Phrase = phrase("지난 배당", "Past dividends");
const CUT_OFF: Phrase = phrase(
    "토스증권에 연결하지 못해 지난 배당을 알 수 없습니다.",
    "Not connected to Toss Securities, so past dividends are unknown.",
);

/// The chart with the two lines above it.
const CHART: f32 = 216.0;
/// Between what stands below each other.
const BETWEEN: f32 = 34.0;
/// Of a line in a list.
const ROW: f32 = 34.0;
const SMALL: f32 = 13.5;
const SIZE: f32 = 14.5;

#[derive(Default)]
pub struct State {
    /// Every payment takes the place of what is below the chart.
    has_all: bool,
    /// The user wants it the other way round from the next frame on.
    is_turning: bool,
    past: Option<Past>,
}

/// What was worked out last, and from what.
struct Past {
    payouts: Option<Payouts>,
    reported: Vec<(String, Option<Decimal>)>,
    today: NaiveDate,
    history: Option<History>,
}

impl State {
    /// For another stock.
    pub fn start_over(&mut self) {
        *self = Self::default();
    }

    /// What was made from the payments goes together with them.
    pub fn forget(&mut self) {
        self.past = None;
    }

    /// Back from every single payment to all the rest.
    pub fn show_parts(&mut self) {
        self.is_turning = self.has_all;
    }

    /// All that stands here, for who looks for something of it.
    pub fn entries(&mut self, store: &Store, symbol: &Symbol, today: NaiveDate) -> Vec<Entry> {
        let start = |title: Phrase| {
            let title = title.get();
            Entry::start(title, spot::name(("label", title))).after(Turn::Parts)
        };
        let parts = [GROWTH, AFFORD, LAST];
        // Why there is nothing yet, or nothing at all.
        let without = |why: &str| {
            let rest = [YEAR].into_iter().chain(parts);
            let rest = rest.map(|title| Entry::untold(title.get(), find::START.get(), why));
            [start(TITLE)].into_iter().chain(rest).collect()
        };
        let (Some(found), Some(f)) = (found(store, symbol), figures_of(store, symbol)) else {
            return without(tr!("불러오는 중", "Loading"));
        };
        let (payouts, f) = (found.ok(), f.ok());
        let Some(history) = self.history(symbol, payouts, f, today).cloned() else {
            return without(tr!("알 수 없음", "Unknown"));
        };
        if !history.has_paid() {
            return without(tr!("배당 없음", "No dividend"));
        }
        let known = Known::of(symbol, &history, payouts, f, today);
        let mut all: Vec<Entry> = [TITLE, YEAR].into_iter().chain(parts).map(start).collect();
        let mut add = |part, facts: Vec<Fact>| {
            all.extend(facts.into_iter().map(|fact| {
                let id = spot::name(("fact", &fact.name));
                Entry::line(fact.name, part, fact.value, id).after(Turn::Parts)
            }));
        };
        let currency = symbol.country().currency();
        add(
            tr!("배당 · 최근 1년", "Dividends · last 12 months"),
            year(store, &known, currency),
        );
        if let Some(own) = held(store, &known) {
            add(
                tr!("배당 · 내 보유", "Dividends · my holding"),
                own.facts.into(),
            );
        }
        add(
            tr!("배당 · 늘어난 속도", "Dividends · growth"),
            grown(&known),
        );
        all
    }

    /// Decades of payments are only gone through again when one of them is new.
    fn history(
        &mut self,
        symbol: &Symbol,
        payouts: Option<&Payouts>,
        f: Option<&Fundamentals>,
        today: NaiveDate,
    ) -> Option<&History> {
        let years = f.map_or(&[][..], |f| &f.years);
        let reported = years
            .iter()
            .map(|y| (y.period.clone(), y.dividend_per_share));
        let reported: Vec<_> = reported.collect();
        let is_same = |past: &&Past| {
            past.today == today && past.payouts.as_ref() == payouts && past.reported == reported
        };
        if self.past.as_ref().filter(is_same).is_none() {
            self.past = Some(Past {
                payouts: payouts.cloned(),
                history: History::of(symbol, payouts, f, today),
                reported,
                today,
            });
        }
        self.past.as_ref()?.history.as_ref()
    }
}

/// What was paid, or why nobody can tell. `None` as long as that is on its way.
fn found<'a>(store: &'a Store, symbol: &Symbol) -> Option<Result<&'a Payouts, &'a str>> {
    let found = store.payouts.as_ref().filter(|(of, _)| of == symbol);
    match found {
        Some((_, found)) => Some(found.as_ref().map(|paid| &**paid).map_err(|why| &**why)),
        // Who doesn't know the price doesn't get here.
        None => is_cut_off(store).then_some(Err(CUT_OFF.get())),
    }
}

pub fn show(ui: &mut Ui, cx: &mut Cx, grid: &Grid, state: &mut State, symbol: &Symbol) {
    let store = cx.store;
    let today = cx.now.date_naive();
    let (Some(found), Some(f)) = (found(store, symbol), figures_of(store, symbol)) else {
        return waiting(ui, grid);
    };
    let (payouts, f) = (found.ok(), f.ok());
    let is_sample = payouts.is_some_and(|p| p.origin == Origin::Sample)
        || f.is_some_and(|f| f.origin == Origin::Sample);
    let now = state.has_all;
    let next = now != std::mem::take(&mut state.is_turning);
    state.has_all = next;
    let history = state.history(symbol, payouts, f, today).cloned();
    let Some(history) = history else {
        page::section_about(ui, &TITLE, "", is_sample, |_| {});
        return missing(ui, cx, symbol, found.err());
    };
    let known = Known::of(symbol, &history, payouts, f, today);
    let payouts = known.payouts;
    if !history.has_paid() {
        page::section_about(ui, &TITLE, "", is_sample, |_| {});
        page::empty(ui, &known.headline(), None);
        return;
    }
    let currency = symbol.country().currency();
    page::columns(ui, grid, [2, 1], |[main, side]| {
        page::section_about(main, &TITLE, &ABOUT, is_sample, |_| {});
        said(main, &known.headline());
        let name = match history.is_reported {
            true => tr!("사업연도별 주당 배당", "Dividend per share by fiscal year"),
            false => tr!("연도별 주당 배당", "Dividend per share by year"),
        };
        let id = main.id().with(("paid", symbol));
        history.chart(main, id, name, currency, [CHART, grid.width(1)]);
        last_year(side, store, &known, currency);
    });
    ui.add_space(BETWEEN);
    let id = ui.id().with(("payments", symbol));
    let ways = [now, next].map(usize::from);
    let is_wanted = motion::swap(ui, id, ways, |ui| match (now, payouts) {
        (true, Some(payouts)) => all(ui, &known, payouts, currency),
        _ => parts(ui, cx, grid, &known, found.err(), currency),
    });
    state.is_turning = is_wanted;
    if is_wanted {
        ui.ctx().request_repaint();
    }
}

/// The sentence that says it all.
fn said(ui: &mut Ui, words: &str) {
    let width = ui.available_width();
    let galley = text::prose(ui, words, theme::semibold(18.0), width);
    let size = vec2(width, galley.size().y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, words));
    ui.painter().galley(rect.min, galley, theme::text());
    ui.add_space(14.0);
}

/// Why nobody can tell what was paid, and what to do about it.
fn missing(ui: &mut Ui, cx: &mut Cx, symbol: &Symbol, why: Option<&str>) {
    let source = match symbol.country() {
        _ if is_cut_off(cx.store) => Source::Toss,
        Country::Us => Source::Tiingo,
        Country::Kr => Source::Dart,
    };
    let is_keyless = why.is_some() && cx.store.link(source) == &Link::Missing;
    let why = why.unwrap_or(tr!(
        "이 회사의 배당 기록을 찾지 못했습니다.",
        "No dividend record of this company was found."
    ));
    if page::empty(
        ui,
        why,
        is_keyless.then_some(tr!("설정 열기", "Open settings")),
    ) {
        cx.act(Act::Go(Page::Settings));
    }
}

// --- The last year ------------------------------------------------------------

/// A name with what it is now, and what that means.
struct Fact {
    name: String,
    value: Option<String>,
    what: &'static str,
}

impl Fact {
    fn new(name: impl Into<String>, value: Option<String>, what: &'static str) -> Self {
        Self {
            name: name.into(),
            value,
            what,
        }
    }

    fn show(self, ui: &mut Ui) {
        fact(ui, &self.name, self.value, self.what);
    }
}

/// What somebody gets for the price of now, and what the user gets for theirs.
fn last_year(ui: &mut Ui, store: &Store, known: &Known, currency: Currency) {
    page::section(ui, &YEAR, |_| {});
    for fact in year(store, known, currency) {
        fact.show(ui);
    }
    if let Some(own) = held(store, known) {
        ui.add_space(22.0);
        page::section_about(ui, own.title, &own.count, false, |_| {});
        own.facts.into_iter().for_each(|fact| fact.show(ui));
    }
}

/// What a share got in the last year. The reports tell it where nobody tells the payments.
fn each(known: &Known) -> Option<Decimal> {
    match known.last_year() {
        Some(paid) => Some(paid.iter().map(|p| p.amount).sum()),
        None => known.f?.latest.dividend_per_share,
    }
}

fn year(store: &Store, known: &Known, currency: Currency) -> Vec<Fact> {
    let paid = known.last_year();
    let is_reported = paid.is_none();
    let each = each(known);
    let price = store.quotes.get(known.symbol).map(|quote| quote.price);
    let price = price.filter(|price| *price > Decimal::ZERO);
    let rate = each
        .zip(price)
        .and_then(|(each, price)| each.checked_div(price));
    let rate = match is_reported {
        true => known.f.and_then(|f| f.dividend_yield),
        false => rate,
    };
    let amount = |value: Decimal| match value.is_zero() {
        true => tr!("없음", "None").to_owned(),
        false => format::per_share(currency, value),
    };
    let what = match is_reported {
        true => tr!(
            "실적 보고서에 적힌 최근 1년의 금액입니다.",
            "The amount of the last year as stated in the reports."
        ),
        false => tr!(
            "최근 1년에 배당락일이나 기준일이 지난 배당을 모두 더했습니다.",
            "All dividends whose ex-date or record date was in the last year."
        ),
    };
    let mut all = vec![Fact::new(
        tr!("주당 배당", "Dividend per share"),
        each.map(amount),
        what,
    )];
    if each.is_some_and(|each| each.is_zero()) {
        // Everything that is made from it would say the same again.
        return all;
    }
    // The reports have another sum for it, which may not have the same name.
    let what = match is_reported {
        true => tr!(
            "실적 보고서에 적힌 최근 1년의 배당(세전)을 지금 주가로 나눈 값입니다.",
            "The dividend of the last year from the reports (before tax) divided by the current price."
        ),
        false => {
            tr!(
                "최근 1년에 나온 배당(세전)을 지금 주가로 나눈 값입니다. ‘배당수익률’은 실적 보고서에 \
             적힌 배당으로 계산해서 조금 다를 수 있습니다.",
                "Dividends of the last year (before tax) divided by the current price. “Dividend yield” uses the dividends in the reports, so it may differ slightly."
            )
        }
    };
    all.push(Fact::new(
        tr!("주가 대비", "Yield at current price"),
        rate.map(percent),
        what,
    ));
    if let (Some(paid), Some(payouts)) = (paid, known.payouts) {
        // What came only once is no part of a rhythm.
        let is_usual = |p: &&Payout| {
            let at = payouts.paid.iter().position(|other| other == *p);
            at.is_none_or(|at| !payouts.is_single(at))
        };
        let count = paid.iter().filter(is_usual).count();
        let what = tr!(
            "최근 1년 동안 배당이 나온 횟수로 정했습니다.",
            "Based on how often a dividend came in the last year."
        );
        all.push(Fact::new(
            tr!("주기", "Frequency"),
            Some(rhythm(count)),
            what,
        ));
    }
    all
}

/// What the user has of it, and what that brings.
struct Own {
    title: &'static str,
    count: String,
    facts: [Fact; 2],
}

fn held(store: &Store, known: &Known) -> Option<Own> {
    let each = each(known).filter(|each| !each.is_zero())?;
    let portfolio = store.portfolio()?;
    let mut holdings = portfolio.holdings.iter();
    let h = holdings.find(|h| h.symbol == *known.symbol)?;
    let is_paper = portfolio.mode == TradeMode::Paper && portfolio.origin == Origin::Live;
    let sum = each.checked_mul(h.quantity);
    let sum = sum.map(|sum| own::sum(h.currency, sum));
    let of_all = tr!(
        "지금 가진 수량에 최근 1년의 주당 배당을 곱했습니다. 세금을 떼기 전이고, 앞으로도 \
                  똑같이 나온다는 뜻은 아닙니다.",
        "The shares held now times the dividend per share of the last year. Before tax, and it doesn't mean that the same will be paid in the future."
    );
    let paid = Some(h.average_price).filter(|paid| *paid > Decimal::ZERO);
    let rate = paid.and_then(|paid| each.checked_div(paid));
    let of_price = tr!(
        "최근 1년의 주당 배당을 내가 산 평균 가격으로 나눈 값입니다.",
        "The dividend per share of the last year divided by my average purchase price."
    );
    Some(Own {
        title: if is_paper {
            tr!("모의 보유", "Paper holding")
        } else {
            tr!("내 보유", "My holding")
        },
        count: own::shares(h.quantity),
        facts: [
            Fact::new(tr!("1년 배당", "Yearly dividends"), sum, of_all),
            Fact::new(
                tr!("산 가격 대비", "Yield on cost"),
                rate.map(percent),
                of_price,
            ),
        ],
    })
}

fn percent(rate: Decimal) -> String {
    match rate.is_zero() {
        true => "0%".into(),
        false => format::percent_fine(rate),
    }
}

// --- Below the chart ----------------------------------------------------------

/// How fast it grows, what it is paid from, and the last payments. Returns whether the user
/// wants to see all of these.
fn parts(
    ui: &mut Ui,
    cx: &mut Cx,
    grid: &Grid,
    known: &Known,
    why: Option<&str>,
    currency: Currency,
) -> bool {
    page::columns(ui, grid, [1, 1, 1], |[growth, share, paid]| {
        growth_of(growth, known);
        afford(share, known);
        match known.payouts.filter(|payouts| !payouts.paid.is_empty()) {
            Some(payouts) => last(paid, known, payouts, currency),
            None => {
                page::section(paid, &LAST, |_| {});
                missing(paid, cx, known.symbol, why);
                false
            }
        }
    })
}

fn grown(known: &Known) -> Vec<Fact> {
    let what = tr!(
        "연평균은 그 기간에 해마다 같은 비율로 늘었다고 볼 때의 값입니다. 평소보다 크게 많았던 \
                배당은 한 번뿐이라 빼고 견줍니다.",
        "Averages are the rate at which it would have grown evenly each year. Unusually large one-off dividends are left out."
    );
    let all = match known.has_stopped() {
        true => Vec::new(),
        false => known.history.growth(),
    };
    let all = all
        .into_iter()
        .map(|(name, rate)| Fact::new(name, rate.map(format::growth), what));
    let what = tr!(
        "한 해에 나온 배당이 전해보다 적었던 마지막 해입니다.",
        "The last year in which dividends were lower than the year before."
    );
    let cut = known.last_cut();
    let cut = cut.map(|cut| Fact::new(tr!("마지막으로 줄어든 해", "Last cut"), Some(cut), what));
    all.chain(cut).collect()
}

fn growth_of(ui: &mut Ui, known: &Known) {
    page::section_about(
        ui,
        &GROWTH,
        tr!("전해보다", "From the year before"),
        false,
        |_| {},
    );
    let all = grown(known);
    if all.is_empty() {
        page::empty(
            ui,
            tr!(
                "두 해를 견줄 만큼 기록이 쌓이지 않았습니다.",
                "The history is too short to compare two years."
            ),
            None,
        );
    }
    all.into_iter().for_each(|fact| fact.show(ui));
    if known.is_converted() {
        ui.add_space(6.0);
        let words = tr!(
            "다른 나라 회사라서 달러로 바꾼 금액은 환율에 따라서도 늘고 줍니다.",
            "This is a foreign company, so the amounts in dollars also rise and fall with the exchange rate."
        );
        text::paragraph(ui, words, SMALL, theme::muted());
    }
}

/// What part of what was earned went to the owners, year by year.
fn afford(ui: &mut Ui, known: &Known) {
    const MOST: usize = 6;
    page::section_about(
        ui,
        &AFFORD,
        tr!("번 돈에서 배당으로 나간 비율", "Share of earnings paid out"),
        false,
        |_| {},
    );
    let mut all = known.f.map_or(Vec::new(), afforded);
    all.truncate(MOST);
    if all.is_empty() {
        let words = tr!(
            "공시에서 배당과 이익을 찾지 못해 계산할 수 없습니다.",
            "Dividends and profit weren't found in the filings, so this can't be calculated."
        );
        page::empty(ui, words, None);
        return;
    }
    let has_cash = all.iter().any(|row| row.of_cash != Part::Unknown);
    let right = Align2::RIGHT_CENTER;
    let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let ends = [head.right() - 0.36 * head.width(), head.right()];
    let ends = if has_cash { ends } else { [head.right(); 2] };
    for (i, name) in [
        tr!("순이익 대비", "Of net income"),
        tr!("FCF 대비", "Of FCF"),
    ]
    .into_iter()
    .enumerate()
    {
        if i == 0 || has_cash {
            let at = pos2(ends[i], head.center().y);
            text::paint(ui, at, right, name, theme::regular(13.0), theme::muted());
        }
    }
    for row in &all {
        afford_row(ui, row, ends, has_cash);
    }
}

fn afford_row(ui: &mut Ui, row: &Afford, ends: [f32; 2], has_cash: bool) {
    let size = vec2(ui.available_width(), ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let write = |part: &Part, nothing: &str| match part {
        Part::Share(share) if share.is_zero() => "0%".into(),
        Part::Share(share) => format::percent(*share),
        Part::Nothing => nothing.into(),
        Part::Unknown => format::UNKNOWN.to_owned(),
    };
    let (income, cash) = (
        write(&row.of_income, tr!("적자", "Loss")),
        write(&row.of_cash, tr!("부족", "No FCF")),
    );
    let spoken = |text: &str| match text {
        format::UNKNOWN => tr!("알 수 없음", "Unknown").to_owned(),
        text => text.to_owned(),
    };
    let info = || {
        let mut words = trf!(
            "{} 배당, 순이익 대비 {}",
            "{} dividends, of net income {}",
            row.time,
            spoken(&income)
        );
        if has_cash {
            words += &trf!(", FCF 대비 {}", ", of FCF {}", spoken(&cash));
        }
        WidgetInfo::labeled(WidgetType::Label, true, words)
    };
    let response = figures::place(ui, ("afford", &row.time), rect, figures::read(), info);
    menus::explain_beside(&response, |ui| {
        let mut words = tr!(
            "그해에 준 배당이 순이익의 얼마인지 나타냅니다.",
            "The dividends paid in that year as a share of net income."
        )
        .to_owned();
        if has_cash {
            words += tr!(
                " FCF는 사업으로 번 현금에서 설비투자를 뺀 돈입니다. 감가상각이 큰 회사는 \
                      순이익보다 FCF를 보는 편이 맞습니다.",
                " FCF is the cash from operations minus capex. For companies with much depreciation it says more than net income."
            );
        }
        text::paragraph(ui, &words, SMALL, theme::text());
        if row.of_income == Part::Nothing {
            let words = tr!(
                "이해에는 순이익이 0보다 작아 번 돈으로 준 배당이 아닙니다.",
                "Net income was below zero in this year, so the dividend wasn't paid from profit."
            );
            text::paragraph(ui, words, 13.0, theme::muted());
        }
        if row.of_cash == Part::Nothing {
            let words = tr!(
                "이해에는 FCF가 0보다 작아 사업에서 남은 현금으로 준 배당이 아닙니다.",
                "FCF was below zero in this year, so the dividend wasn't paid from cash left by the business."
            );
            text::paragraph(ui, words, 13.0, theme::muted());
        }
    });
    let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
    let font = theme::regular(SIZE);
    text::paint_number(
        ui,
        rect.left_center(),
        left,
        &row.time,
        font,
        theme::muted(),
    );
    for (i, value) in [&income, &cash].into_iter().enumerate() {
        if i == 0 || has_cash {
            let at = pos2(ends[i], rect.center().y);
            let font = theme::semibold(SIZE);
            text::paint_number(ui, at, right, value, font, color_of(value));
        }
    }
}

fn color_of(text: &str) -> Color32 {
    match text {
        format::UNKNOWN => theme::muted(),
        _ => theme::text(),
    }
}

/// The next payment and the last ones. Returns whether the user wants to see all of them.
fn last(ui: &mut Ui, known: &Known, payouts: &Payouts, currency: Currency) -> bool {
    /// As many as there are lines beside them.
    const MOST: usize = 4;
    let paid: Vec<&Payout> = payouts.paid.iter().rev().collect();
    let mut is_wanted = false;
    let day = match known.symbol.country() {
        Country::Us => tr!("배당락일", "Ex-date"),
        Country::Kr => tr!("기준일", "Record date"),
    };
    page::section_about(ui, &LAST, day, false, |ui| {
        if paid.len() > MOST {
            is_wanted = more(
                ui,
                tr!("모두 보기", "See all"),
                tr!("지난 배당 모두 보기", "See all past dividends"),
            )
            .clicked();
        }
    });
    let shown = &paid[..paid.len().min(MOST)];
    let places = format::cent_parts(currency, shown.iter().map(|p| p.amount));
    for payment in shown {
        payment_row(ui, payment, known.today, |v| {
            format::per_share_at(currency, v, places)
        });
    }
    ui.add_space(8.0);
    if let Some(next) = known.next() {
        text::paragraph(ui, &next, SMALL, theme::text());
        ui.add_space(2.0);
        text::paragraph(ui, known.who(), SMALL, theme::muted());
    }
    is_wanted
}

/// The day that counts, the one on which the money came if that is known, and how much it was.
fn payment_row(ui: &mut Ui, p: &Payout, today: NaiveDate, write: impl Fn(Decimal) -> String) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let amount = write(p.amount);
    let day = format::short_day(p.day);
    let paid = p.paid_on.map(|paid| {
        let is_ahead = paid > today;
        let day = match paid.year() == p.day.year() {
            true if is_english() => format::month_day(paid),
            true => format!("{}.{:02}", paid.month(), paid.day()),
            false => format::short_day(paid),
        };
        match (is_english(), is_ahead) {
            (true, true) => format!("pays {day}"),
            (true, false) => format!("paid {day}"),
            (false, true) => format!("{day} 지급 예정"),
            (false, false) => format!("{day} 지급"),
        }
    });
    response.widget_info(|| {
        let paid = paid
            .as_ref()
            .map_or(String::new(), |paid| format!(", {paid}"));
        WidgetInfo::labeled(WidgetType::Label, true, format!("{day} {amount}{paid}"))
    });
    let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
    let font = theme::regular(SIZE);
    let at = rect.left_center();
    let end = text::paint_number(ui, at, left, &day, font, theme::muted());
    let at = rect.right_center();
    let font = theme::semibold(SIZE);
    text::paint_number(ui, at, right, &amount, font, theme::text());
    if let Some(paid) = paid {
        let at = pos2(end.right() + 14.0, rect.center().y);
        let font = theme::regular(13.0);
        text::paint_number(ui, at, left, &paid, font, theme::muted());
    }
}

// --- Every payment ------------------------------------------------------------

/// A year in each line, with its payments below those of the other years. Returns whether the
/// user has seen enough.
fn all(ui: &mut Ui, known: &Known, payouts: &Payouts, currency: Currency) -> bool {
    /// What the year and its sum take.
    const YEAR: f32 = 68.0;
    const SUM: f32 = 92.0;
    const GAP: f32 = 26.0;
    /// Of a payment with its day above it.
    const LINE: f32 = 42.0;
    /// The size of an amount that is longer than its place.
    const LEAST: f32 = 9.0;
    const PAD: f32 = 5.0;
    let mut is_enough = false;
    let about = match known.symbol.country() {
        Country::Us => tr!("배당락일과 금액", "Ex-date and amount"),
        Country::Kr => tr!("기준일과 지급일, 금액", "Record date, pay date and amount"),
    };
    page::section_about(
        ui,
        tr!("모든 배당", "All dividends"),
        about,
        false,
        |ui| {
            ui.add_space(-8.0);
            is_enough = icon_button(
                ui,
                Icon::Close,
                tr!("모든 배당 접기", "Close all dividends"),
                true,
            )
            .clicked();
        },
    );
    let paid = |year: i32| payouts.paid.iter().filter(move |p| p.day.year() == year);
    let mut years: Vec<i32> = payouts.paid.iter().map(|p| p.day.year()).collect();
    years.dedup();
    years.reverse();
    let most = years
        .iter()
        .map(|year| paid(*year).count())
        .max()
        .unwrap_or(0);
    let has_pay_days = payouts.paid.iter().any(|p| p.paid_on.is_some());
    let least = if has_pay_days { 150.0 } else { 66.0 };
    let room = ui.available_width() - YEAR - SUM - GAP;
    // A year takes several lines where one hasn't enough room for all of it.
    let columns = ((room / least).floor() as usize).clamp(1, most.clamp(1, 12));
    let lines = most.div_ceil(columns).max(1);
    let wide = (room / columns as f32).min(190.0);
    let places = format::cent_parts(currency, payouts.paid.iter().map(|p| p.amount));
    let height = lines as f32 * LINE + 2.0 * PAD;
    page::rows(ui, years.len(), height, |ui, i| {
        let year = years[i];
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let sum: Decimal = paid(year).map(|p| p.amount).sum();
        let sum = format::per_share(currency, sum);
        let cells: Vec<[String; 2]> = paid(year)
            .map(|p| [days_of(p), format::per_share_at(currency, p.amount, places)])
            .collect();
        response.widget_info(|| {
            let all = cells.iter().map(|[day, amount]| format!("{day} {amount}"));
            let all = all.collect::<Vec<_>>().join(", ");
            WidgetInfo::labeled(
                WidgetType::Label,
                true,
                trf!("{year}년 {sum}: {all}", "{year} {sum}: {all}"),
            )
        });
        if !ui.is_rect_visible(rect) {
            return;
        }
        let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
        let y = rect.top() + PAD + LINE / 2.0;
        let at = pos2(rect.left(), y);
        let font = theme::regular(SIZE);
        text::paint_number(ui, at, left, &year.to_string(), font, theme::muted());
        let at = pos2(rect.left() + YEAR + SUM, y);
        let sum = text::fitted_number(ui, &sum, theme::semibold, SIZE, LEAST, SUM + 20.0);
        text::put(ui.painter(), at, right, sum, theme::text());
        for (i, [day, amount]) in cells.iter().enumerate() {
            let way = Vec2::new((i % columns) as f32 * wide, (i / columns) as f32 * LINE);
            let at = pos2(rect.left() + YEAR + SUM + GAP, rect.top() + PAD) + way;
            let place = Rect::from_min_size(at, vec2(wide, LINE));
            let at = place.left_center() - vec2(0.0, 9.0);
            let font = theme::regular(12.5);
            text::paint_number(ui, at, left, day, font, theme::muted());
            let at = place.left_center() + vec2(0.0, 9.0);
            let room = wide - 10.0;
            let amount = text::fitted_number(ui, amount, theme::regular, 14.0, LEAST, room);
            text::put(ui.painter(), at, left, amount, theme::text());
        }
    });
    is_enough
}

/// `3.14`, and with the day on which the money came `3.31 기준 · 5.22 지급`.
fn days_of(p: &Payout) -> String {
    let short = |day: NaiveDate| match is_english() {
        true => format::month_day(day),
        false => format!("{}.{:02}", day.month(), day.day()),
    };
    match p.paid_on {
        Some(paid) => trf!(
            "{} 기준 · {} 지급",
            "{} · paid {}",
            short(p.day),
            short(paid)
        ),
        None => short(p.day),
    }
}

// --- Before all that ------------------------------------------------------------

/// The same lines before there is anything in them.
fn waiting(ui: &mut Ui, grid: &Grid) {
    const LINES: usize = 4;
    let lines = |ui: &mut Ui, title: &str, count: usize| {
        page::section(ui, title, |_| {});
        for i in 0..count {
            let size = vec2(ui.available_width(), ROW);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let wide = 64.0 + ((i * 29) % 40) as f32;
            skeleton(ui, rect.left_center(), wide, 11.0);
            let end = rect.right_center() - vec2(54.0, 0.0);
            skeleton(ui, end, 54.0, 11.0);
        }
    };
    page::columns(ui, grid, [2, 1], |[main, side]| {
        page::section_about(main, &TITLE, &ABOUT, false, |_| {});
        let height = text::leading(18.0) + 14.0 + CHART;
        let size = vec2(main.available_width(), height);
        let (rect, _) = main.allocate_exact_size(size, Sense::hover());
        let at = |y: f32| pos2(rect.left(), rect.top() + y);
        skeleton(main, at(13.0), 0.5 * rect.width(), 15.0);
        skeleton(main, at(50.0), 110.0, 11.0);
        skeleton(main, at(70.0), 72.0, 14.0);
        lines(side, &YEAR, 3);
    });
    ui.add_space(BETWEEN);
    page::columns(ui, grid, [1, 1, 1], |[growth, share, paid]| {
        lines(growth, &GROWTH, LINES);
        lines(share, &AFFORD, LINES);
        lines(paid, &LAST, LINES);
    });
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;

    use super::*;
    use crate::app::payouts::tests::{day, quarterly};

    /// The terms of Tiingo ask for it.
    #[test]
    fn nothing_is_kept_of_payments_that_are_gone() {
        let mut state = State::default();
        let (symbol, today) = (Symbol::new("KO"), day("2027-01-02"));
        let paid = quarterly("KO", 2017, &[dec!(0.1); 10]);
        let history = state.history(&symbol, Some(&paid), None, today);
        assert!(history.is_some_and(|history| history.has_paid()));
        state.forget();
        assert!(state.past.is_none());
        assert!(state.history(&symbol, None, None, today).is_none());
    }
}
