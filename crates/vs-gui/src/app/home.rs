//! The first page: how the markets went in one sentence, the few indicators that say the most,
//! the most important news, and the stocks that the user watches. What they own and how much
//! that is isn't here, but on the page of the account.

use eframe::egui::{Align, Align2, Layout, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2};
use vs_core::chrono::{Datelike, NaiveDate};
use vs_core::{
    Command, Country, Indicator, Interval, Language, Link, News, Origin, Phrase, Source, Store,
    Symbol, Time, language, phrase, tr, trf,
};

use super::lists::{self, Change, List, Names};
use super::refresh::{self, Refresh};
use super::{Act, Cx, Page, market, news, stock};
use crate::chart::spark;
use crate::choices::Choices;
use crate::format;
use crate::theme;
use crate::ui::icons::Icon;
use crate::ui::inside;
use crate::ui::page::{self, Grid};
use crate::ui::text;
use crate::ui::widgets::{Trend, icon_button, more, paint_fitted_change, skeleton};

/// What says the most about the markets, three next to each other. American ones come first.
const MAIN: [[&str; 3]; 2] = [["SPY", "QQQ", "SOXX"], ["KOSPI", "USDKRW", "US_10Y"]];
/// The stocks of America and of Korea, which the sentence at the top is about.
const INDICES: [&str; 2] = ["SPY", "KOSPI"];
/// As many news as it takes to know what goes on, two next to each other.
const NEWS: usize = 6;

pub(super) fn show(ui: &mut Ui, cx: &mut Cx, refresh: Option<&Refresh>, window: Rect) {
    page::scroll(ui, "home", window, 0..3, |ui, grid| {
        let samples = Samples::of(cx.store);
        // A higher window gives the small lines more room, and everything more air.
        let between = (40.0 + grid.spare * 0.1).clamp(26.0, 72.0).round();
        let height = (CELL + grid.spare * 0.2).clamp(CELL - 8.0, CELL + 64.0);
        let summary = Summary::of(cx.store, cx.now);
        markets(ui, cx, grid, summary.as_ref(), samples.indicators, refresh);
        ui.add_space(between);
        let mut all = MAIN.iter().flatten();
        if come(cx.store) || all.any(|id| market::find(cx.store, id).is_some()) {
            let about = About {
                height: height.round(),
                wait: summary.is_none() && come(cx.store),
                day: summary.and_then(|summary| summary.day),
            };
            ui.add_space(-AROUND);
            for three in MAIN {
                page::columns(ui, grid, [1, 1, 1], |columns| {
                    for (ui, id) in columns.into_iter().zip(three) {
                        indicator(ui, cx, id, &about);
                    }
                });
            }
            ui.add_space(between - AROUND);
        }
        page::columns(ui, grid, [2, 1], |[main, side]| {
            headlines(main, cx, grid, samples.news);
            watched(side, cx, samples.stocks);
        });
    });
}

/// Whether prices are on their way, so what nobody knows yet may be known soon.
fn come(store: &Store) -> bool {
    matches!(store.link(Source::Toss), Link::Connecting | Link::Connected)
}

/// Which parts of the page are made up. It is said once, at the top, if all of them are.
struct Samples {
    indicators: bool,
    news: bool,
    stocks: bool,
}

impl Samples {
    fn of(store: &Store) -> Self {
        let is_sample = |origin: Origin| origin == Origin::Sample;
        let shown = MAIN.iter().flatten();
        let mut shown = shown.filter_map(|id| market::find(store, id));
        let mut quotes = store.watched.iter().filter_map(|s| store.quotes.get(s));
        let indicators = shown.any(|i| is_sample(i.origin));
        let news = store.news.iter().any(|n| is_sample(n.origin));
        let stocks = quotes.any(|q| is_sample(q.origin));
        let is_all =
            indicators && (news || store.news.is_empty()) && (stocks || store.watched.is_empty());
        Self {
            indicators,
            news: news && !is_all,
            stocks: stocks && !is_all,
        }
    }
}

// --- The sentence at the top -------------------------------------------------

const NAME: Phrase = phrase("증시", "Stocks");

fn markets(
    ui: &mut Ui,
    cx: &mut Cx,
    grid: &Grid,
    summary: Option<&Summary>,
    is_sample: bool,
    refresh: Option<&Refresh>,
) {
    let link = cx.store.link(Source::Toss);
    let Some(summary) = summary else {
        let (title, text, action) = match link {
            Link::Missing => (
                tr!("내 토스증권을 연결해 주세요", "Connect Toss Securities"),
                tr!(
                    "연결하면 주요 지표와 관심 종목의 시세가 이 화면에 모입니다. 뉴스와 미국 공시는 지금도 볼 수 있습니다.",
                    "Key indicators and quotes of your watchlist will appear here. News and US filings already work without it."
                ),
                tr!("토스증권 연결", "Connect"),
            ),
            Link::Failed(why) => (
                tr!(
                    "토스증권에 연결하지 못했습니다",
                    "Could not connect to Toss Securities"
                ),
                why.as_str(),
                tr!("연결 설정 보기", "Connection settings"),
            ),
            Link::Connecting | Link::Connected => return waiting(ui, cx, grid),
        };
        if page::invitation(ui, grid, &NAME, [title, text], action) {
            cx.act(Act::Go(Page::Settings));
        }
        return;
    };
    let line = page::first_line(ui, grid);
    let day = summary.day.unwrap_or(cx.now.date_naive());
    let about = trf!("{} 기준", "As of {}", date(day));
    let end = page::label(ui, line, &NAME, &about, is_sample);
    // What can be pressed there is higher than the line.
    let place = line.with_min_x(end + 6.0).expand2(vec2(0.0, 8.0));
    let layout = Layout::left_to_right(Align::Center);
    inside(ui, "refresh", place, layout, |ui| {
        refresh::button(ui, cx, refresh);
    });
    if *link == Link::Missing {
        let layout = Layout::right_to_left(Align::Center);
        inside(ui, "connect", place, layout, |ui| {
            if more(
                ui,
                tr!("내 토스증권 연결", "Connect Toss Securities"),
                tr!("내 토스증권 연결", "Connect Toss Securities"),
            )
            .clicked()
            {
                cx.act(Act::Go(Page::Settings));
            }
        });
    }
    page::statement(ui, grid, &summary.text, "");
    sessions(ui, cx, false);
}

/// As high as what will be there, so nothing below it moves when that comes.
fn waiting(ui: &mut Ui, cx: &Cx, grid: &Grid) {
    let line = page::first_line(ui, grid);
    page::label(
        ui,
        line,
        &NAME,
        tr!("시세를 받고 있습니다.", "Loading quotes."),
        false,
    );
    let size = grid.headline();
    let height = text::line(ui, &NAME, theme::semibold(size)).size().y;
    let room = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(room, Sense::hover());
    skeleton(ui, rect.left_center(), 10.0 * size, 0.72 * size);
    sessions(ui, cx, true);
}

/// `1월 2일 토요일`
fn date(day: NaiveDate) -> String {
    const NAMES: [Phrase; 7] = [
        phrase("월", "Mon"),
        phrase("화", "Tue"),
        phrase("수", "Wed"),
        phrase("목", "Thu"),
        phrase("금", "Fri"),
        phrase("토", "Sat"),
        phrase("일", "Sun"),
    ];
    let name = NAMES[day.weekday().num_days_from_monday() as usize];
    let day = format::month_day(day);
    trf!("{day} {name}요일", "{name}, {day}")
}

/// Which way the stocks of America and of Korea went. It says no more than the numbers of both,
/// and only speaks of one day: of the present one or, while no market trades, of the last.
struct Summary {
    text: String,
    /// Nothing if it is the present one.
    day: Option<NaiveDate>,
}

impl Summary {
    fn of(store: &Store, now: Time) -> Option<Self> {
        let known = INDICES.iter().filter_map(|id| {
            let index = market::find(store, id)?;
            let (rate, trend) = market::change(index);
            let is_past = market::past_day(store, index, now).is_some();
            let day = index.date.filter(|_| is_past);
            (rate != format::UNKNOWN).then(|| (market::full_name(id), trend, day))
        });
        let mut known: Vec<_> = known.collect();
        // The other one is no news any more.
        let days = || known.iter().map(|(.., day)| *day);
        let day = match days().any(|day| day.is_none()) {
            true => None,
            false => days().max()?,
        };
        known.retain(|(.., other)| *other == day);
        let known: Vec<_> = known
            .iter()
            .map(|(name, trend, _)| (&**name, *trend))
            .collect();
        let text = sentence(&known)?;
        Some(Self { text, day })
    }
}

/// Says which way one or two went, by name.
fn sentence(all: &[(&str, Trend)]) -> Option<String> {
    match language() {
        Language::Korean => korean_sentence(all),
        Language::English => english_sentence(all),
    }
}

fn english_sentence(all: &[(&str, Trend)]) -> Option<String> {
    let way = |trend| match trend {
        Trend::Up => "rose",
        Trend::Down => "fell",
        Trend::Flat => "was unchanged",
    };
    Some(match *all {
        [(name, trend)] => format!("{name} {}", way(trend)),
        [(one, Trend::Flat), (other, Trend::Flat)] => {
            format!("{one} and {other} were both unchanged")
        }
        [(one, trend), (other, same)] if same == trend => {
            format!("{one} and {other} both {}", way(trend))
        }
        [(one, trend), (other, last)] => {
            format!("{one} {}, {other} {}", way(trend), way(last))
        }
        _ => return None,
    })
}

fn korean_sentence(all: &[(&str, Trend)]) -> Option<String> {
    let end = |trend| match trend {
        Trend::Up => "올랐습니다",
        Trend::Down => "내렸습니다",
        Trend::Flat => "그대로였습니다",
    };
    let with = |name: &str, with_final, without| {
        let particle = format::particle(name, with_final, without);
        format!("{name}{particle}")
    };
    let subject = |name: &str, trend| match trend {
        Trend::Flat => with(name, "은", "는"),
        _ => with(name, "이", "가"),
    };
    Some(match *all {
        [(name, trend)] => format!("{} {}", subject(name, trend), end(trend)),
        [(one, trend), (other, same)] if same == trend => {
            let one = with(one, "과", "와");
            format!("{one} {} 모두 {}", subject(other, trend), end(trend))
        }
        [(one, trend), (other, last)] => {
            let way = match trend {
                Trend::Up => "오르고",
                Trend::Down => "내리고",
                Trend::Flat => "그대로이고",
            };
            let (one, other) = (with(one, "은", "는"), with(other, "은", "는"));
            format!("{one} {way} {other} {}", end(last))
        }
        _ => return None,
    })
}

/// Whether both markets trade, and until when or from when on. With `wait` nothing is known yet.
fn sessions(ui: &mut Ui, cx: &Cx, wait: bool) {
    const HEIGHT: f32 = 22.0;
    const SIZE: f32 = 16.0;
    const SPACE: f32 = 28.0;
    if cx.store.hours.is_empty() && !come(cx.store) {
        return;
    }
    ui.add_space(10.0);
    let size = vec2(ui.available_width(), HEIGHT);
    let (line, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut at = line.left_center();
    if cx.store.hours.is_empty() && wait {
        for width in [160.0, 200.0] {
            skeleton(ui, at, width, 12.0);
            at.x += width + SPACE;
        }
    }
    for (name, country) in [
        (tr!("미국", "US"), Country::Us),
        (tr!("국내", "Korea"), Country::Kr),
    ] {
        let mut hours = cx.store.hours.iter();
        let Some(hours) = hours.find(|h| h.country == country) else {
            continue;
        };
        let words = stock::session_text(hours, cx.now);
        let label = format!("{name} {words}");
        let left = Align2::LEFT_CENTER;
        let name = text::line(ui, name, theme::regular(SIZE));
        let words = text::number(ui, &words, theme::regular(SIZE));
        let between = vec2(name.size().x + 8.0, 0.0);
        let size = vec2(between.x + words.size().x, HEIGHT);
        if at.x + size.x > line.right() {
            break;
        }
        let place = left.anchor_size(at, size);
        let id = ui.id().with(("session", country == Country::Us));
        let response = ui.interact(place, id, Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &label));
        text::put(ui.painter(), at, left, name, theme::muted());
        text::put(ui.painter(), at + between, left, words, theme::text());
        at.x += size.x + SPACE;
    }
}

// --- The indicators ----------------------------------------------------------

/// How high each of them is, with what lights up around it.
const CELL: f32 = 106.0;
/// Of that, what is free above and below it.
const AROUND: f32 = 12.0;

/// What is true of all of them.
struct About {
    height: f32,
    /// The day that the top of the page is about. Nothing if it is the present one.
    day: Option<NaiveDate>,
    /// Those that nobody knows yet are on their way.
    wait: bool,
}

/// What it is called, its value and how much that has changed, with its way of the last weeks
/// beside it. All of it leads to the page of the markets, which has more about it.
fn indicator(ui: &mut Ui, cx: &mut Cx, id: &'static str, about: &About) {
    /// From the middle of the number to the lines above and below it.
    const ABOVE: f32 = 31.0;
    const BELOW: f32 = 29.0;
    let known = market::find(cx.store, id);
    let name = market::full_name(id);
    let value = known.map(|known| market::write(known, known.value));
    let label = format!(
        "{name} {}",
        value.as_deref().unwrap_or(tr!("알 수 없음", "unknown"))
    );
    let response = page::row(ui, id, about.height, &label, |ui, rect, _| {
        let left = Align2::LEFT_CENTER;
        let y = rect.center().y + (ABOVE - BELOW) / 2.0;
        let at = pos2(rect.left(), y - ABOVE);
        let font = theme::semibold(15.0);
        let (place, _) = text::paint_elided(ui, at, rect.width(), &name, font, theme::text());
        let ticker = market::kind(id).is_fund.then(|| id.to_owned());
        let day = known.and_then(|known| other_day(cx.store, known, cx.now, about.day));
        let words: Vec<String> = ticker.into_iter().chain(day).collect();
        let at = pos2(place.right() + 8.0, at.y);
        let (words, font) = (words.join(" · "), theme::regular(13.5));
        text::paint_elided(ui, at, rect.right() - at.x, &words, font, theme::muted());

        let at = pos2(rect.left(), y);
        let (Some(known), Some(value)) = (known, &value) else {
            if about.wait {
                skeleton(ui, at, 112.0, 18.0);
                skeleton(ui, at + vec2(0.0, BELOW), 64.0, 10.0);
                return;
            }
            let font = theme::regular(15.0);
            text::paint(ui, at, left, format::UNKNOWN, font, theme::muted());
            return;
        };
        let line = (0.44 * rect.width()).min(200.0);
        let room = rect.width() - line - 20.0;
        let galley = text::fitted_number(ui, value, theme::semibold, 27.0, 12.0, room);
        text::put(ui.painter(), at, left, galley, theme::text());
        let (change, trend) = market::change(known);
        let at = pos2(rect.left(), y + BELOW);
        paint_fitted_change(ui, at, left, &change, trend, [15.0, 10.0], room);
        // Beside both, and higher where there is more room.
        let size = vec2(line, about.height - 62.0);
        let middle = pos2(rect.right() - line / 2.0, y + 12.0);
        market::small_line(ui, Rect::from_center_size(middle, size), known);
    });
    if response.clicked() {
        cx.act(Act::Indicator(id));
    }
}

/// The day of an indicator if it isn't the one that the top of the page is about.
fn other_day(
    store: &Store,
    indicator: &Indicator,
    now: Time,
    day: Option<NaiveDate>,
) -> Option<String> {
    let date = indicator.date?;
    match market::past_day(store, indicator, now) {
        Some(_) if day == Some(date) => None,
        None if day.is_some() => Some(tr!("오늘", "Today").into()),
        other => other,
    }
}

// --- The news ----------------------------------------------------------------

/// The most important ones, in the order of their own page.
fn headlines(ui: &mut Ui, cx: &mut Cx, grid: &Grid, is_sample: bool) {
    let store = cx.store;
    let mut list = news::ranked(store);
    page::section_about(ui, tr!("주요 뉴스", "Top news"), "", is_sample, |ui| {
        if !list.is_empty()
            && more(
                ui,
                tr!("모두 보기", "See all"),
                tr!("뉴스 모두 보기", "See all news"),
            )
            .clicked()
        {
            cx.act(Act::News(None));
        }
    });
    if list.is_empty() {
        let text = news::why_empty(store, tr!("아직 받은 뉴스가 없습니다.", "No news yet."));
        page::empty(ui, &text, None);
        return;
    }
    list.truncate(NEWS);
    for two in list.chunks(2) {
        page::columns(ui, grid, [1, 1], |columns| {
            for (ui, news) in columns.into_iter().zip(two) {
                news::cell(ui, cx, &for_everybody(news), false);
            }
        });
    }
}

/// Without the reasons that are about what the user owns.
fn for_everybody(news: &News) -> News {
    let mut news = news.clone();
    // Only ever written in Korean.
    news.reasons.retain(|reason| !reason.contains("보유"));
    news
}

// --- The watch list ----------------------------------------------------------

/// The closes of the last days for a small line.
fn closes(store: &Store, symbol: &Symbol, count: usize) -> Vec<f32> {
    let key = (symbol.clone(), Interval::Day);
    let candles = store.candles.get(&key).map_or(&[][..], |(c, _)| c);
    let start = candles.len().saturating_sub(count);
    candles[start..]
        .iter()
        .map(|c| format::float(c.close) as f32)
        .collect()
}

fn watched(ui: &mut Ui, cx: &mut Cx, is_sample: bool) {
    /// As high as a piece of news whose title takes one line, so both stand in the same lines.
    const ROW: f32 = 62.0;
    /// Between the title and the name of the first country, with room for its sign and its ring.
    const TO_COUNTRY: f32 = 26.0;
    let store = cx.store;
    let end = page::section_about(ui, tr!("관심 종목", "Watchlist"), "", is_sample, |ui| {
        ui.add_space(-8.0);
        if icon_button(
            ui,
            Icon::Plus,
            tr!("관심 종목 찾기", "Find stocks to watch"),
            true,
        )
        .clicked()
        {
            cx.act(Act::Search);
        }
    });
    if store.watched.is_empty() {
        let text = tr!(
            "관심 있는 종목의 별을 누르면 여기에 모입니다.",
            "Stocks you star will appear here."
        );
        if page::empty(ui, text, Some(tr!("종목 찾기", "Find stocks"))) {
            cx.act(Act::Search);
        }
        return;
    }
    let wait = come(store) && !store.watched.iter().any(|s| store.quotes.contains_key(s));
    // The first name stands as high as the first title beside it.
    ui.add_space(-2.5);
    let stocks: Vec<_> = store.watched.iter().map(|s| (s.country(), s)).collect();
    let list = List {
        stocks: &stocks,
        korea_first: cx.choices.watches_korea_first,
        height: ROW,
        names: Names::Above(Some(end + vec2(TO_COUNTRY, 0.0))),
    };
    let name = |symbol: &Symbol| trf!("{} 관심 종목", "{}, watchlist", store.name(symbol));
    let shown = lists::show(ui, &list, name, |ui, rect, symbol| {
        stock_row(ui, store, rect, symbol, wait);
    });
    for (symbol, response) in shown.rows {
        if response.clicked() {
            cx.act(Act::Open(symbol));
        }
    }
    match shown.change {
        Some(Change::Stock(step)) => {
            let mut order = store.watched.clone();
            step.take(&mut order);
            cx.send(Command::SortWatched(order));
        }
        Some(Change::KoreaFirst(is_first)) => cx.act(Act::Arrange(Choices {
            watches_korea_first: is_first,
            ..cx.choices.clone()
        })),
        None => {}
    }
}

/// A stock with its way of the last months and its price, which may be on its way.
fn stock_row(ui: &Ui, store: &Store, rect: Rect, symbol: &Symbol, wait: bool) {
    const NUMBERS: f32 = 122.0;
    const LINE: f32 = 92.0;
    let (first, second) = (rect.center().y - 9.5, rect.center().y + 10.0);
    let small = || theme::regular(13.5);
    let has_line = rect.width() > 2.6 * NUMBERS;
    let line = Rect::from_center_size(
        pos2(rect.right() - NUMBERS - LINE / 2.0, rect.center().y),
        vec2(LINE, 30.0),
    );
    let end = if has_line {
        line.left()
    } else {
        rect.right() - NUMBERS
    };
    let width = end - 14.0 - rect.left();
    let at = pos2(rect.left(), first);
    let font = theme::semibold(15.0);
    text::paint_elided(ui, at, width, store.name(symbol), font, theme::text());
    let at = pos2(rect.left(), second);
    text::paint_elided(ui, at, width, symbol.as_str(), small(), theme::muted());
    if has_line {
        spark::prices(ui.painter(), line, &closes(store, symbol, 60));
    }
    let right = Align2::RIGHT_CENTER;
    let Some(quote) = store.quotes.get(symbol) else {
        if wait {
            for (y, width, height) in [(first, 74.0, 12.0), (second, 50.0, 10.0)] {
                skeleton(ui, pos2(rect.right() - width, y), width, height);
            }
            return;
        }
        let at = rect.right_center();
        text::paint(
            ui,
            at,
            right,
            tr!("시세 없음", "No quote"),
            small(),
            theme::muted(),
        );
        return;
    };
    let rate = quote.change_rate();
    let trend = rate.map_or(Trend::Flat, |rate| Trend::of(rate.round_dp(4)));
    let price = format::money(symbol.country().currency(), quote.price);
    let galley = text::fitted_number(ui, &price, theme::semibold, 15.0, 10.0, NUMBERS - 12.0);
    let at = pos2(rect.right(), first);
    text::put(ui.painter(), at, right, galley, theme::text());
    let text = rate.map_or(format::UNKNOWN.into(), |rate| {
        format::percent_fine(rate.abs())
    });
    let at = pos2(rect.right(), second);
    paint_fitted_change(ui, at, right, &text, trend, [13.5, 10.0], NUMBERS - 12.0);
}

#[cfg(test)]
mod tests {
    use vs_core::chrono::{FixedOffset, TimeZone};
    use vs_core::rust_decimal::dec;
    use vs_core::{Decimal, Event, MarketHours, Session, sample};

    use super::*;

    fn day(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, 1, day).unwrap()
    }

    /// In Korea. The fifth of January is a Tuesday.
    fn at(day: u32, hour: u32) -> Time {
        let korea = FixedOffset::east_opt(9 * 3600).unwrap();
        korea.with_ymd_and_hms(2027, 1, day, hour, 30, 0).unwrap()
    }

    /// Nothing but these indicators: by how much each has changed, and on which day.
    fn store(america: Session, known: &[(&str, Option<Decimal>, u32)]) -> Store {
        let mut all = sample::indicators();
        all.retain(|i| known.iter().any(|(id, ..)| i.id == *id));
        for indicator in &mut all {
            let (_, rate, date) = known.iter().find(|(id, ..)| indicator.id == *id).unwrap();
            indicator.change_rate = *rate;
            indicator.date = Some(day(*date));
        }
        let hours = MarketHours {
            country: Country::Us,
            session: america,
            until: None,
        };
        let mut store = Store::default();
        store.apply(Event::Indicators(all));
        store.apply(Event::Hours(vec![hours]));
        store
    }

    const UP: Option<Decimal> = Some(dec!(0.0044));
    const DOWN: Option<Decimal> = Some(dec!(-0.0107));

    #[test]
    fn the_sentence_says_which_way_both_went_and_no_more() {
        use Trend::{Down, Flat, Up};
        let both = |one, other| sentence(&[("S&P 500", one), ("코스피", other)]).unwrap();
        for (one, other, expected) in [
            (Up, Up, "S&P 500과 코스피가 모두 올랐습니다"),
            (Down, Down, "S&P 500과 코스피가 모두 내렸습니다"),
            (Flat, Flat, "S&P 500과 코스피는 모두 그대로였습니다"),
            (Up, Down, "S&P 500은 오르고 코스피는 내렸습니다"),
            (Down, Up, "S&P 500은 내리고 코스피는 올랐습니다"),
            (Flat, Up, "S&P 500은 그대로이고 코스피는 올랐습니다"),
            (Down, Flat, "S&P 500은 내리고 코스피는 그대로였습니다"),
        ] {
            assert_eq!(both(one, other), expected);
        }
        let one = |name, trend| sentence(&[(name, trend)]).unwrap();
        assert_eq!(one("S&P 500", Up), "S&P 500이 올랐습니다");
        assert_eq!(one("코스피", Down), "코스피가 내렸습니다");
        assert_eq!(one("코스피", Flat), "코스피는 그대로였습니다");
        assert_eq!(sentence(&[]), None);
    }

    #[test]
    fn the_sentence_is_about_one_day() {
        use Session::{Closed, Pre, Regular};
        let check = |now: Time, america, spy, kospi| {
            let known = [("SPY", UP, spy), ("KOSPI", DOWN, kospi)];
            let summary = Summary::of(&store(america, &known), now).unwrap();
            (summary.text, summary.day)
        };
        let both = "S&P 500은 오르고 코스피는 내렸습니다";
        let (america, korea) = ("S&P 500이 올랐습니다", "코스피가 내렸습니다");
        for (now, session, spy, kospi, text, about) in [
            // Korea has closed, and America trades before its market opens.
            (at(5, 22), Pre, 5, 5, both, None),
            // After midnight its day goes on, but that of Korea is over.
            (at(6, 1), Regular, 5, 5, america, None),
            // Nobody trades yet, so both are of the day before.
            (at(6, 8), Closed, 5, 5, both, Some(5)),
            (at(6, 9), Closed, 5, 6, korea, None),
            // On Sunday they are of Friday.
            (at(10, 11), Closed, 8, 8, both, Some(8)),
            // One of them had a holiday.
            (at(10, 11), Closed, 8, 7, america, Some(8)),
            (at(10, 11), Closed, 7, 8, korea, Some(8)),
        ] {
            let expected = (text.to_owned(), about.map(day));
            assert_eq!(check(now, session, spy, kospi), expected, "{now}");
        }
    }

    #[test]
    fn nothing_is_said_about_what_nobody_knows() {
        let of = |known: &[_]| Summary::of(&store(Session::Closed, known), at(10, 11));
        let text = |known: &[_]| of(known).map(|summary| summary.text);
        // The close before may come later than the price.
        let known = [("SPY", None, 8), ("KOSPI", DOWN, 8)];
        assert_eq!(text(&known).as_deref(), Some("코스피가 내렸습니다"));
        assert!(of(&[("SPY", None, 8)]).is_none());
        assert!(of(&[("USDKRW", UP, 8)]).is_none());
        assert!(of(&[]).is_none());
        // Less than what can be read is no way at all.
        let known = [("SPY", Some(dec!(0.00001)), 8)];
        assert_eq!(text(&known).as_deref(), Some("S&P 500은 그대로였습니다"));
    }

    #[test]
    fn a_value_says_its_day_if_it_is_another_one() {
        let known = [("SPY", UP, 8), ("KOSPI", UP, 8), ("USDKRW", UP, 10)];
        let (closed, now) = (store(Session::Closed, &known), at(10, 11));
        let day_of = |store: &Store, id: &str, now: Time| {
            let about = Summary::of(store, now).unwrap().day;
            other_day(store, market::find(store, id).unwrap(), now, about)
        };
        // That of both is at the top.
        assert_eq!(day_of(&closed, "SPY", now), None);
        assert_eq!(day_of(&closed, "KOSPI", now), None);
        assert_eq!(day_of(&closed, "USDKRW", now).as_deref(), Some("오늘"));
        let known = [("SPY", UP, 5), ("KOSPI", UP, 5), ("US_10Y", UP, 4)];
        let (open, now) = (store(Session::Regular, &known), at(6, 1));
        assert_eq!(day_of(&open, "SPY", now), None);
        assert_eq!(day_of(&open, "KOSPI", now).as_deref(), Some("어제"));
        assert_eq!(day_of(&open, "US_10Y", now).as_deref(), Some("1월 4일"));
    }

    #[test]
    fn a_date_has_the_day_of_the_week() {
        assert_eq!(date(day(2)), "1월 2일 토요일");
        assert_eq!(date(day(4)), "1월 4일 월요일");
    }
}
