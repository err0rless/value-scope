//! Prices and everything else about the market, American stocks first.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use chrono::{Datelike, Days, NaiveDate};
use rust_decimal::Decimal;
use vs_core::{
    Candle, Country, Currency, Event, Filing, INDICATORS, Indicator, IndicatorKind, Interval,
    Listed, MarketHours, Notable, OrderBook, Origin, Phrase, Quote, Reason, ReasonKind, Stock,
    Symbol, Time, phrase, put_in_order, sample, tr, trf,
};

use super::look::{calendar_call, rate_call, warnings_call};
use super::{Core, Known, Phase, Task};
use crate::client::{Call, Client, encoded};
use crate::directory::{Directory, Entry};
use crate::failure::Failure;
use crate::hours::{Calendar, trading_date};
use crate::limiter::Group;
use crate::paper::Offer;
use crate::ticks::Scale;
use crate::wire::{self, Fields, Kind, Listing, Price, Ranked, Rate, seoul};

const DIRECTORY: &str = "stocks.json";
/// What a request for several stocks takes.
const MOST: usize = 200;
/// Charts that are asked for in one go.
const CHARTS: usize = 10;
/// Days for the history of a stock or an index: five years, as far as it goes back so long.
const YEARS: usize = 1300;
/// A book says what an order would meet, but only for a moment.
const BOOK_AGE: Duration = Duration::from_secs(5);
/// Seconds after which a rate isn't good enough any more to count an order with.
const RATE_AGE: u32 = 300;

/// Who says so, in the words of the screen.
const BROKER: Phrase = phrase!("토스증권");
const DOLLAR: &str = "USDKRW";
const INDICES: [&str; 8] = [
    "KOSPI",
    "KOSDAQ",
    "KR_BOND_2Y",
    "KR_BOND_3Y",
    "KR_BOND_5Y",
    "KR_BOND_10Y",
    "KR_BOND_20Y",
    "KR_BOND_30Y",
];

/// The API has no American index, so funds that follow one stand in for it.
fn funds() -> impl Iterator<Item = Symbol> {
    let funds = INDICATORS.iter().filter(|kind| kind.is_fund);
    funds.map(|kind| Symbol::new(kind.id))
}

fn is_fund(symbol: &Symbol) -> bool {
    let mut funds = INDICATORS.iter().filter(|kind| kind.is_fund);
    funds.any(|kind| kind.id == symbol.as_str())
}

/// Whether the broker knows this indicator.
pub fn is_ours(id: &str) -> bool {
    id == DOLLAR || INDICES.contains(&id) || is_fund(&Symbol::new(id))
}

/// Which rankings make a stock notable, and down to which place.
const RANKINGS: [(&str, ReasonKind, Phrase, usize); 3] = [
    (
        "MARKET_TRADING_AMOUNT",
        ReasonKind::Turnover,
        phrase!("거래대금"),
        10,
    ),
    ("TOP_GAINERS", ReasonKind::Gain, phrase!("상승률"), 5),
    ("TOP_LOSERS", ReasonKind::Loss, phrase!("하락률"), 5),
];
const BOUGHT: usize = 5;
const NOTABLE: usize = 10;

/// How far back a chart goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Depth {
    Short,
    /// More than a year of days.
    Year,
    /// All days for the history of PER and the like.
    Whole,
}

struct Chart {
    candles: Vec<Candle>,
    depth: Depth,
    /// Older candles change with a split, so they are read again on another day.
    day: NaiveDate,
    asked: Instant,
}

/// A chart that is missing or old.
struct Wish {
    symbol: Symbol,
    interval: Interval,
    depth: Depth,
    /// How many candles are needed at least.
    count: usize,
}

/// A stock in a ranking.
struct Place {
    symbol: Symbol,
    price: Option<Decimal>,
    change_rate: Option<Decimal>,
    reasons: Vec<Reason>,
}

#[derive(Default)]
pub struct Market {
    /// The stock on screen.
    pub open: Option<Symbol>,
    pub watched: Vec<Symbol>,
    pub quotes: HashMap<Symbol, Quote>,
    pub listings: HashMap<Symbol, Listing>,
    pub calendars: HashMap<Country, Calendar>,
    pub(super) rate: Option<Known<Rate>>,
    books: HashMap<Symbol, Known<OrderBook>>,
    charts: HashMap<(Symbol, Interval), Chart>,
    /// Charts that the screen waits for.
    awaited: Vec<(Symbol, Interval)>,
    notices: HashMap<Symbol, Known<Vec<Filing>>>,
    /// The close before a trading day.
    bases: HashMap<Symbol, (NaiveDate, Decimal)>,
    /// When a close couldn't be found.
    baseless: HashMap<Symbol, Instant>,
    /// Volume and turnover of a trading day.
    traded: HashMap<Symbol, (NaiveDate, Option<Decimal>, Option<Decimal>)>,
    /// Stocks whose listing has been read since this began.
    listed: Known<HashSet<Symbol>>,
    /// The broker doesn't know these.
    unknown: HashSet<Symbol>,
    places: Vec<Place>,
    /// Indices and when they were as high.
    levels: HashMap<Symbol, (NaiveDate, Decimal)>,
    /// Daily closes of everything in `INDICATORS` that isn't a fund.
    closes: HashMap<String, Vec<(NaiveDate, Decimal)>>,
    /// When the years before were asked for.
    deep: HashMap<&'static str, NaiveDate>,
    directory: Directory,
    /// When all stocks were last told with their prices, or asked for.
    told_all: Option<Instant>,
    /// The list of stocks is missing, and somebody wants all of them.
    is_list_awaited: bool,
    /// What was searched for before the list of stocks was there.
    wanted: Option<String>,
    /// The samples and the prices that they stay close to.
    pub samples: Vec<(Symbol, f64)>,
    /// Changed since the screen was told.
    fresh: BTreeSet<Symbol>,
    fresh_book: Option<Symbol>,
}

fn scale(listing: &Listing) -> Scale {
    Scale {
        country: listing.stock.symbol.country(),
        is_etf: listing.stock.is_etf,
    }
}

/// The API takes nothing else, and one wrong code would spoil the whole request.
pub(super) fn is_askable(symbol: &Symbol) -> bool {
    let is_right = |b: u8| b.is_ascii_alphanumeric() || b == b'.' || b == b'-';
    !symbol.as_str().is_empty() && symbol.as_str().bytes().all(is_right)
}

fn joined(symbols: &[Symbol]) -> String {
    let all: Vec<&str> = symbols.iter().map(Symbol::as_str).collect();
    all.join(",")
}

/// Of [`MOST`] stocks at most. Those that the broker doesn't know are missing.
pub(super) fn read_listings(client: &Client, symbols: &[Symbol]) -> Result<Vec<Listing>, Failure> {
    let call = Call::get(Group::Stock, "/api/v1/stocks").with("symbols", joined(symbols));
    Ok(wire::listings(&client.read(&call)?))
}

/// One unknown stock makes the whole request fail, so then each half is asked for alone.
fn read_prices(
    client: &Client,
    symbols: &[Symbol],
    found: &mut Vec<Price>,
    unknown: &mut Vec<Symbol>,
) -> Result<(), Failure> {
    let call = Call::get(Group::MarketData, "/api/v1/prices").with("symbols", joined(symbols));
    match (client.read(&call), symbols) {
        (Ok(prices), _) => found.extend(wire::prices(&prices)),
        (Err(failure), [one]) if failure.is("stock-not-found") => unknown.push(one.clone()),
        (Err(failure), _) if failure.is("stock-not-found") => {
            let (first, second) = symbols.split_at(symbols.len() / 2);
            read_prices(client, first, found, unknown)?;
            read_prices(client, second, found, unknown)?;
        }
        (Err(failure), _) => return Err(failure),
    }
    Ok(())
}

pub fn candle_call(symbol: &str, interval: Interval, count: usize) -> Call {
    let interval = match interval {
        Interval::Minute => "1m",
        Interval::Day => "1d",
    };
    Call::get(Group::Chart, "/api/v1/candles")
        .with("symbol", symbol)
        .with("interval", interval)
        .with("count", count.to_string())
}

/// Daily or minute candles, oldest first. Goes on with older ones until there are enough.
pub fn read_candles(
    client: &Client,
    symbol: &Symbol,
    interval: Interval,
    count: usize,
) -> Result<Vec<Candle>, Failure> {
    read_pages(client, &candle_call(symbol.as_str(), interval, MOST), count)
}

/// The daily candles of an index or a bond.
fn index_call(id: &str) -> Call {
    let path = format!("/api/v1/market-indicators/{id}/candles");
    Call::get(Group::IndicatorChart, path)
        .with("interval", "1d")
        .with("count", MOST.to_string())
}

fn read_pages(client: &Client, first: &Call, count: usize) -> Result<Vec<Candle>, Failure> {
    let mut all: Vec<Candle> = Vec::new();
    let mut before: Option<String> = None;
    while all.len() < count {
        let mut call = first.clone();
        if let Some(before) = &before {
            call = call.with("before", before);
        }
        let page = client.read(&call)?;
        let mut candles = wire::candles(&page);
        // The last one of a page is the first one of the next.
        if let Some(first) = all.first() {
            candles.retain(|c| c.at < first.at);
        }
        let is_end = candles.is_empty();
        candles.append(&mut all);
        all = candles;
        before = page.text("nextBefore").map(Into::into);
        if is_end || before.is_none() {
            break;
        }
    }
    Ok(all)
}

/// The close before a trading day. That of a Korean stock is its price at the end of the
/// regular session, as its daily candle goes on until the evening.
fn read_base(
    client: &Client,
    symbol: &Symbol,
    day: NaiveDate,
    calendar: Option<&Calendar>,
) -> Result<Option<Decimal>, Failure> {
    let other;
    let mut calendar = calendar.filter(|c| c.knows_before(day));
    if calendar.is_none() {
        // The price is from another time than now.
        let call = calendar_call(symbol.country()).with("date", day.to_string());
        other = Calendar::read(&client.read(&call)?, symbol.country());
        calendar = other.as_ref();
    }
    let Some(before) = calendar.and_then(|c| c.regular_before(day)) else {
        return Ok(None);
    };
    match symbol.country() {
        Country::Us => {
            let call = candle_call(symbol.as_str(), Interval::Day, 5);
            let candles = wire::candles(&client.read(&call)?);
            let close = candles.iter().find(|c| c.at.date_naive() == before.date);
            Ok(close.map(|c| c.close))
        }
        Country::Kr => {
            // The closing auction may be counted to the minute after the end.
            let end = before.end + chrono::Duration::minutes(1);
            let call = candle_call(symbol.as_str(), Interval::Minute, 1);
            let call = call.with("before", end.to_rfc3339());
            Ok(wire::candles(&client.read(&call)?).last().map(|c| c.close))
        }
    }
}

/// An answer about one thing of many. Only what says nothing about that thing spoils the others:
/// trouble with the connection, or too many requests.
pub fn or_none<T>(answer: Result<T, Failure>) -> Result<Option<T>, Failure> {
    let is_about_it = |failure: &Failure| {
        let is_too_much = failure.refusal().is_some_and(|r| r.status == 429);
        !(failure.is_general() || is_too_much || *failure == Failure::Stopped)
    };
    match answer {
        Ok(value) => Ok(Some(value)),
        Err(failure) if is_about_it(&failure) => Ok(None),
        Err(failure) => Err(failure),
    }
}

impl Market {
    pub fn has_news(&self) -> bool {
        !self.fresh.is_empty() || self.fresh_book.is_some()
    }

    /// No answer comes any more to what was asked for.
    pub fn forget_questions(&mut self) {
        self.told_all = None;
        self.deep.clear();
    }

    /// From now on all listings are read once more, as the number of shares changes and a stock may
    /// be new to the broker.
    fn renew_listings(&mut self) {
        self.listed = Known::default();
        self.unknown.clear();
    }

    /// Whether the broker can be asked about it.
    fn is_known(&self, symbol: &Symbol) -> bool {
        is_askable(symbol) && !self.unknown.contains(symbol)
    }

    /// The calendar of a market if it says something about this moment.
    pub fn calendar(&self, country: Country, at: Time) -> Option<&Calendar> {
        self.calendars.get(&country).filter(|c| c.covers(at))
    }

    pub fn scale(&self, symbol: &Symbol) -> Option<Scale> {
        self.listings.get(symbol).map(scale)
    }

    pub fn name(&self, symbol: &Symbol) -> String {
        let name = self.known_name(symbol);
        name.unwrap_or_else(|| symbol.to_string())
    }

    /// What is kept in files may have a name in another language, so this one goes first.
    pub fn known_name(&self, symbol: &Symbol) -> Option<String> {
        Some(self.listings.get(symbol)?.called().name)
    }

    /// As long as it is new.
    pub fn book(&self, symbol: &Symbol) -> Option<&OrderBook> {
        let book = self.books.get(symbol).filter(|b| b.age() < BOOK_AGE);
        book.map(|b| &b.value)
    }

    /// What an order on paper would meet.
    pub fn offer(&self, symbol: &Symbol) -> Option<Offer<'_>> {
        let quote = self.quotes.get(symbol)?;
        Some(Offer {
            price: quote.price,
            at: quote.at?,
            book: self.book(symbol),
            scale: self.scale(symbol)?,
        })
    }

    /// Daily closes up to a day, without that day.
    pub fn closes_before(&self, symbol: &Symbol, day: NaiveDate) -> Vec<Decimal> {
        let days = self.days_before(symbol, day).into_iter();
        days.map(|(_, close)| close).collect()
    }

    fn days_before(&self, symbol: &Symbol, day: NaiveDate) -> Vec<(NaiveDate, Decimal)> {
        let chart = self.charts.get(&(symbol.clone(), Interval::Day));
        let candles = chart.map_or(&[][..], |c| c.candles.as_slice());
        let days = candles.iter().map(|c| (c.at.date_naive(), c.close));
        days.filter(|(date, _)| *date < day).collect()
    }

    fn day_of(&self, symbol: &Symbol, now: Time) -> NaiveDate {
        let at = self.quotes.get(symbol).and_then(|q| q.at);
        trading_date(symbol.country(), at.unwrap_or(now))
    }

    /// The close before a day if the chart of an American stock has it.
    fn base_in_chart(&self, symbol: &Symbol, day: NaiveDate) -> Option<Decimal> {
        if symbol.country() == Country::Kr {
            return None;
        }
        let calendar = self.calendars.get(&Country::Us)?;
        let calendar = calendar.knows_before(day).then_some(calendar)?;
        let before = calendar.regular_before(day)?.date;
        let chart = self.charts.get(&(symbol.clone(), Interval::Day))?;
        let mut candles = chart.candles.iter().rev();
        let last = candles.find(|c| c.at.date_naive() == before)?;
        Some(last.close)
    }

    fn set_base(&mut self, symbol: &Symbol, day: NaiveDate, close: Decimal, now: Time) {
        self.bases.insert(symbol.clone(), (day, close));
        if self.day_of(symbol, now) == day
            && let Some(quote) = self.quotes.get_mut(symbol)
            && quote.base != Some(close)
        {
            quote.base = Some(close);
            self.fresh.insert(symbol.clone());
        }
    }

    fn set_traded(
        &mut self,
        symbol: &Symbol,
        day: NaiveDate,
        volume: Option<Decimal>,
        turnover: Option<Decimal>,
        now: Time,
    ) {
        self.traded.insert(symbol.clone(), (day, volume, turnover));
        if self.day_of(symbol, now) == day
            && let Some(quote) = self.quotes.get_mut(symbol)
            && (quote.volume, quote.turnover) != (volume, turnover)
        {
            (quote.volume, quote.turnover) = (volume, turnover);
            self.fresh.insert(symbol.clone());
        }
    }

    pub fn set_sample(&mut self, quote: Quote) {
        self.fresh.insert(quote.symbol.clone());
        self.quotes.insert(quote.symbol.clone(), quote);
    }

    /// Made-up candles that end with the price of now.
    pub fn sample_chart(&mut self, symbol: &Symbol, interval: Interval) -> Vec<Candle> {
        let now = sample::now();
        let chart = self.charts.entry((symbol.clone(), interval));
        let chart = chart.or_insert_with(|| Chart {
            candles: sample::candles(symbol, interval),
            depth: Depth::Whole,
            day: now.date_naive(),
            asked: Instant::now(),
        });
        chart.asked = Instant::now();
        let price = self.quotes.get(symbol).map(|q| q.price);
        if let (Some(price), Some(mut last)) = (price, chart.candles.last().cloned()) {
            let minute = chrono::Duration::minutes(1);
            // A few hours are enough, if the computer has slept for long.
            let mut left = 300;
            while interval == Interval::Minute && now - last.at >= minute && left > 0 {
                left -= 1;
                last = Candle {
                    at: last.at + minute,
                    open: last.close,
                    high: last.close,
                    low: last.close,
                    ..last
                };
                chart.candles.push(last.clone());
            }
            if let Some(last) = chart.candles.last_mut() {
                last.close = price;
                last.high = last.high.max(price);
                last.low = last.low.min(price);
            }
        }
        chart.candles.clone()
    }

    pub fn is_old_chart(&self, symbol: &Symbol, age: Duration) -> bool {
        let chart = self.charts.get(&(symbol.clone(), Interval::Minute));
        chart.is_some_and(|c| c.asked.elapsed() > age)
    }

    fn indicators(&self, now: Time) -> Vec<Indicator> {
        let of = |kind: &IndicatorKind| {
            let symbol = Symbol::new(kind.id);
            let build =
                |values: &[_], base| Indicator::of(kind.id, values, base, &BROKER, Origin::Live);
            if kind.is_fund {
                let quote = self.quotes.get(&symbol)?;
                let day = self.day_of(&symbol, now);
                let mut values = self.days_before(&symbol, day);
                values.push((day, quote.price));
                let mut fund = build(&values, quote.base)?;
                if quote.base.is_none() {
                    // The last candle may be of an earlier day than the one before.
                    (fund.change, fund.change_rate) = (None, None);
                }
                return Some(fund);
            }
            let (day, value) = match kind.id {
                DOLLAR => (now.date_naive(), self.rate.as_ref()?.value.middle),
                _ => *self.levels.get(&symbol)?,
            };
            let closes = self.closes.get(kind.id).into_iter().flatten();
            let mut values: Vec<_> = closes.filter(|(d, _)| *d < day).copied().collect();
            values.push((day, value));
            build(&values, None)
        };
        INDICATORS.iter().filter_map(of).collect()
    }

    /// Newer closes take the place of the same days, and what is older stays.
    fn learn_closes(&mut self, id: &str, closes: Vec<(NaiveDate, Decimal)>) {
        let Some((first, _)) = closes.first().copied() else {
            return;
        };
        let known = self.closes.entry(id.into()).or_default();
        known.retain(|(day, _)| *day < first);
        known.extend(closes);
    }

    fn notable(&self) -> Vec<Notable> {
        let notable = self.places.iter().map(|place| {
            let quote = self.quotes.get(&place.symbol);
            Notable {
                symbol: place.symbol.clone(),
                name: self.name(&place.symbol),
                price: quote.map(|q| q.price).or(place.price),
                change_rate: quote.and_then(Quote::change_rate).or(place.change_rate),
                reasons: place.reasons.clone(),
                origin: Origin::Live,
            }
        });
        notable.collect()
    }
}

/// Rankings of one country merged by stock. The first ranking counts the most.
#[derive(Default)]
struct Places(Vec<Place>);

impl Places {
    fn add(&mut self, symbol: &Symbol, kind: ReasonKind, text: String) -> &mut Place {
        let known = self.0.iter().position(|p| p.symbol == *symbol);
        let at = known.unwrap_or_else(|| {
            self.0.push(Place {
                symbol: symbol.clone(),
                price: None,
                change_rate: None,
                reasons: Vec::new(),
            });
            self.0.len() - 1
        });
        let place = &mut self.0[at];
        place.reasons.push(Reason { kind, text });
        place
    }

    /// More reasons first, and otherwise the order of the rankings.
    fn best(mut self) -> Vec<Place> {
        self.0.sort_by_key(|p| std::cmp::Reverse(p.reasons.len()));
        self.0.truncate(NOTABLE);
        self.0
    }
}

/// The rankings of a country, in the order of [`RANKINGS`], with the time of the first.
struct Ranks {
    country: Country,
    at: Option<Time>,
    lists: Vec<Vec<Ranked>>,
}

impl Core {
    /// Every stock whose price matters to anything.
    fn followed(&self) -> Vec<Symbol> {
        let market = &self.market;
        let real = self.real.symbols().chain(self.kept_symbols());
        let all = market.open.iter().chain(&market.watched).chain(real);
        let all = all.chain(self.ledger().symbols());
        let all = all.chain(market.places.iter().map(|p| &p.symbol));
        let all: BTreeSet<Symbol> = all.cloned().chain(funds()).collect();
        all.into_iter().filter(|s| market.is_known(s)).collect()
    }

    /// Of real money or of paper.
    fn held(&self) -> impl Iterator<Item = Symbol> {
        let held = self.real.held().chain(self.ledger().held_symbols());
        held.cloned()
    }

    /// Stocks whose past is on the first page, as a small chart, or on that of the account.
    fn lined(&self) -> Vec<Symbol> {
        let market = &self.market;
        let all = market.watched.iter().cloned().chain(self.held());
        let all: BTreeSet<Symbol> = all.chain(funds()).collect();
        all.into_iter().filter(|s| market.is_known(s)).collect()
    }

    // --- What is learned ------------------------------------------------------

    pub(super) fn see(&mut self, symbol: &Symbol, price: Decimal, at: Option<Time>) {
        let now = self.now();
        let market = &mut self.market;
        let old = market.quotes.get(symbol);
        // The list of prices may be behind the socket.
        if old.is_some_and(|old| matches!((old.at, at), (Some(old), Some(at)) if at < old)) {
            return;
        }
        let at = at.unwrap_or(now);
        let day = trading_date(symbol.country(), at);
        let base = market.bases.get(symbol).filter(|(d, _)| *d == day);
        let traded = market.traded.get(symbol).filter(|(d, ..)| *d == day);
        let quote = Quote {
            symbol: symbol.clone(),
            price,
            base: base.map(|(_, close)| *close),
            volume: traded.and_then(|t| t.1),
            turnover: traded.and_then(|t| t.2),
            at: Some(at),
            origin: Origin::Live,
        };
        let minute = chrono::Duration::minutes(1);
        let is_news = old.is_none_or(|old| {
            let is_same = Quote {
                at: old.at,
                ..quote.clone()
            } == *old;
            !is_same || old.at.is_none_or(|old| at - old > minute)
        });
        let is_trade = old.is_none_or(|old| (old.price, old.at) != (price, Some(at)));
        if is_news {
            market.fresh.insert(symbol.clone());
        }
        market.quotes.insert(symbol.clone(), quote);
        if is_trade {
            self.on_price(symbol);
        }
    }

    /// `asked` is when the broker was asked for it. What was learned since then is newer.
    pub(super) fn see_book(&mut self, book: OrderBook, asked: Option<Instant>) {
        let symbol = book.symbol.clone();
        let old = self.market.books.get(&symbol);
        if old.is_some_and(|old| asked.is_some_and(|asked| old.at.0 > asked)) {
            return;
        }
        if old.is_none_or(|old| old.value != book) {
            self.market.fresh_book = Some(symbol.clone());
        }
        let mut known = Known::new(book);
        if let Some(asked) = asked {
            // It may be as old as the question.
            known.at.0 = asked;
        }
        self.market.books.insert(symbol.clone(), known);
        self.on_price(&symbol);
    }

    pub(super) fn learn_rate(&mut self, rate: Rate) {
        self.market.rate = Some(Known::new(rate));
        self.stale.indicators = true;
        self.stale.real = true;
        self.stale.paper = true;
    }

    /// Won for a unit of a currency, as long as it is known well enough to count with.
    pub(super) fn rate_of(&self, currency: Currency) -> Option<Decimal> {
        if currency == Currency::Krw {
            return Some(Decimal::ONE);
        }
        let rate = self.market.rate.as_ref()?;
        let limit = self.setup.pace.second * RATE_AGE;
        let is_good = self.is_sample || rate.age() < limit;
        // The dearer one, so that an order never costs more than it was counted with.
        is_good.then(|| rate.value.buying.max(rate.value.middle))
    }

    pub(super) fn usd_krw(&self) -> Option<Decimal> {
        self.market.rate.as_ref().map(|r| r.value.middle)
    }

    pub(super) fn learn_calendar(&mut self, country: Country, calendar: Calendar) {
        self.market.calendars.insert(country, calendar);
    }

    pub(super) fn learn_listings(&mut self, listings: Vec<Listing>) {
        for listing in listings {
            let symbol = listing.stock.symbol.clone();
            let old = self.market.listings.insert(symbol, listing.clone());
            if old.is_none_or(|old| old.called() != listing.called()) {
                self.tell(Event::Stock(listing.called()));
                // They show names.
                self.stale.orders = true;
                self.stale.paper = true;
                self.stale.real = true;
                self.stale.notable = true;
            }
        }
    }

    // --- What the user does ---------------------------------------------------

    pub(super) fn open(&mut self, symbol: Symbol) {
        self.market.open = Some(symbol.clone());
        if self.is_sample {
            return self.show_sample(&symbol);
        }
        if symbol.country() == Country::Us {
            // Nobody publishes them.
            self.tell(Event::Flows(symbol.clone(), Vec::new()));
        }
        for interval in [Interval::Day, Interval::Minute] {
            self.tell_chart(&symbol, interval);
        }
        self.follow();
        self.hurry(&[
            Task::Listings,
            Task::Prices,
            Task::Charts,
            Task::Book,
            Task::Flows,
            Task::Notices,
        ]);
    }

    pub(super) fn load_candles(&mut self, symbol: Symbol, interval: Interval) {
        if self.is_sample {
            return self.show_sample_chart(&symbol, interval);
        }
        self.tell_chart(&symbol, interval);
        self.market.awaited.push((symbol, interval));
        self.hurry(&[Task::Charts]);
    }

    fn tell_chart(&self, symbol: &Symbol, interval: Interval) {
        if let Some(chart) = self.market.charts.get(&(symbol.clone(), interval)) {
            let candles = chart.candles.clone();
            self.tell(Event::Candles(
                symbol.clone(),
                interval,
                candles,
                Origin::Live,
            ));
        }
    }

    pub(super) fn watch(&mut self, symbol: Symbol, is_on: bool) {
        let watched = &mut self.market.watched;
        watched.retain(|s| *s != symbol);
        if is_on {
            watched.push(symbol);
        }
        self.settings.watched = Some(watched.clone());
        self.save_settings();
        self.tell(Event::Watched(self.market.watched.clone()));
        self.hurry(&[Task::Listings, Task::Prices, Task::Charts]);
    }

    /// It is about the same stocks as before, so nothing has to be asked.
    pub(super) fn sort_watched(&mut self, order: &[Symbol]) {
        let mut watched = self.market.watched.clone();
        put_in_order(&mut watched, order, |symbol| symbol);
        if watched != self.market.watched {
            self.settings.watched = Some(watched.clone());
            self.save_settings();
            self.market.watched = watched;
        }
        self.tell(Event::Watched(self.market.watched.clone()));
    }

    pub(super) fn tell_watched(&mut self) {
        self.market.watched = self.settings.watched.clone().unwrap_or_default();
        self.tell(Event::Watched(self.market.watched.clone()));
    }

    pub(super) fn refresh(&mut self) {
        match self.phase {
            Phase::Up => {
                for chart in self.market.charts.values_mut() {
                    chart.day = NaiveDate::MIN;
                }
                self.market.renew_listings();
                self.market.notices.clear();
                self.income = Default::default();
                self.market.baseless.clear();
                self.real.is_awaited = self.account.is_some();
                self.shown.paper = None;
                self.hurry(&Task::SHOWN);
            }
            Phase::Connecting | Phase::Down => self.hurry(&[Task::Probe]),
            Phase::Idle => {}
        }
    }

    pub(super) fn search(&mut self, text: String) {
        let market = &mut self.market;
        let found = if market.directory.entries.is_empty() {
            market.wanted = Some(text.clone());
            let known = market.listings.values();
            let known = known.map(|l| Entry::of(&l.stock, l.english.clone()));
            let known = Directory {
                day: None,
                entries: known.collect(),
            };
            known.find(&text)
        } else {
            market.wanted = None;
            market.directory.find(&text)
        };
        self.tell(Event::Found(text, found));
    }

    /// All stocks of companies with their prices and numbers of shares, for the research.
    pub(super) fn list_all(&mut self) {
        /// Seconds in which nothing is asked for again.
        const PAUSE: u32 = 60;
        if self.is_sample {
            return self.tell(Event::Screening(sample::screening()));
        }
        let pause = self.setup.pace.second * PAUSE;
        if self.market.told_all.is_some_and(|at| at.elapsed() < pause) {
            return;
        }
        let companies = self.market.directory.companies();
        if self.phase != Phase::Up || companies.is_empty() {
            self.market.is_list_awaited = true;
            return self.hurry(&[Task::Stocks]);
        }
        self.market.told_all = Some(Instant::now());
        let rate = self.usd_krw();
        self.work(
            move |client| {
                let symbols: Vec<Symbol> = companies.iter().map(|e| e.symbol.clone()).collect();
                let (mut prices, mut unknown) = (Vec::new(), Vec::new());
                let mut shares = HashMap::new();
                for part in symbols.chunks(MOST) {
                    read_prices(client, part, &mut prices, &mut unknown)?;
                    let found = read_listings(client, part)?.into_iter();
                    let found = found.filter(|l| !l.is_delisted);
                    shares.extend(
                        found.map(|l| (l.stock.symbol, (l.stock.shares_outstanding, l.english))),
                    );
                }
                let mut prices: HashMap<Symbol, Decimal> =
                    prices.into_iter().map(|p| (p.symbol, p.price)).collect();
                let listed = companies.into_iter().filter_map(|mut entry| {
                    let (shares, english) = shares.remove(&entry.symbol)?;
                    entry.english = english.or(entry.english);
                    Some(Listed {
                        name: entry.called(),
                        price: prices.remove(&entry.symbol)?,
                        shares,
                        is_depositary: entry.kind == Some(Kind::Depositary),
                        symbol: entry.symbol,
                        market: entry.market,
                    })
                });
                Ok(listed.collect())
            },
            move |core, result: Result<Vec<Listed>, Failure>| match result {
                Ok(listed) => core.tell(Event::Listed(listed, rate)),
                Err(failure) => {
                    core.market.told_all = None;
                    core.problem(tr!("종목의 시세를 모두 받지 못함"), &failure.text());
                }
            },
        );
    }

    fn list_awaited(&mut self) {
        if std::mem::take(&mut self.market.is_list_awaited) {
            self.list_all();
        }
    }

    pub(super) fn set_directory(&mut self, stocks: &[Stock]) {
        let entries = stocks.iter().map(|s| Entry::of(s, None)).collect();
        self.market.directory = Directory { day: None, entries };
    }

    /// The list of the last start is good enough until there is a new one.
    pub(super) fn load_directory(&mut self) {
        self.market.directory = self.folder.load(DIRECTORY).value().unwrap_or_default();
    }

    // --- What is shown --------------------------------------------------------

    pub(super) fn show_market(&mut self) {
        for symbol in std::mem::take(&mut self.market.fresh) {
            if let Some(quote) = self.market.quotes.get(&symbol) {
                self.tell(Event::Quote(quote.clone()));
            }
            self.stale.indicators |= is_fund(&symbol);
        }
        let book = self.market.fresh_book.take();
        if let Some(book) = book.and_then(|s| self.market.books.get(&s)) {
            self.tell(Event::Book(book.value.clone()));
        }
        if self.is_sample {
            return;
        }
        if std::mem::take(&mut self.stale.indicators) {
            let indicators = self.market.indicators(self.now());
            self.tell(Event::Indicators(indicators));
        }
        if std::mem::take(&mut self.stale.notable) {
            self.tell(Event::Notable(self.market.notable()));
        }
    }

    pub(super) fn show_hours(&mut self, now: Time) {
        let of = |country| {
            let calendar = self.market.calendar(country, now)?;
            Some(calendar.state(country, now))
        };
        let hours = [Country::Us, Country::Kr].into_iter().filter_map(of);
        let hours: Vec<MarketHours> = hours.collect();
        if hours != self.shown.hours {
            self.shown.hours = hours.clone();
            self.tell(Event::Hours(hours));
        }
    }

    // --- What is asked --------------------------------------------------------

    pub(super) fn ask_calendars(&mut self) {
        self.ask(
            Task::Calendars,
            |client| {
                let mut found = Vec::new();
                for country in [Country::Us, Country::Kr] {
                    let result = client.read(&calendar_call(country))?;
                    found.extend(Calendar::read(&result, country).map(|c| (country, c)));
                }
                Ok(found)
            },
            |core, found| {
                for (country, calendar) in found {
                    core.learn_calendar(country, calendar);
                }
                let now = core.now();
                let is_known = |c| core.market.calendar(c, now).is_some();
                if !(is_known(Country::Us) && is_known(Country::Kr)) {
                    core.settle_for(Task::Calendars, 60);
                }
                // Now it is known which day was before.
                core.hurry(&[Task::Bases]);
            },
        );
    }

    pub(super) fn ask_rate(&mut self) {
        self.ask(
            Task::Rate,
            |client| Ok(wire::rate(&client.read(&rate_call())?)),
            |core, rate| {
                if let Some(rate) = rate {
                    core.learn_rate(rate);
                }
            },
        );
    }

    pub(super) fn ask_prices(&mut self) {
        let symbols = self.followed();
        let asked = self.now();
        self.ask(
            Task::Prices,
            move |client| {
                let (mut found, mut unknown) = (Vec::new(), Vec::new());
                for part in symbols.chunks(MOST) {
                    read_prices(client, part, &mut found, &mut unknown)?;
                }
                Ok((found, unknown))
            },
            move |core, (found, unknown)| {
                core.market.unknown.extend(unknown);
                for price in &found {
                    core.see(&price.symbol, price.price, price.at);
                }
                core.check_sides(asked, &found);
                // What is held may be worth the same as before, but that is known anew.
                core.stale.paper |= !found.is_empty();
            },
        );
    }

    pub(super) fn ask_listings(&mut self) {
        /// Seconds after which they are read again.
        const AGE: u32 = 3600;
        if self.market.listed.age() > self.setup.pace.second * AGE {
            self.market.renew_listings();
        }
        let mut symbols = self.followed();
        symbols.retain(|s| !self.market.listed.value.contains(s));
        symbols.truncate(MOST);
        if symbols.is_empty() {
            return self.settle(Task::Listings);
        }
        self.ask(
            Task::Listings,
            move |client| {
                let listings = read_listings(client, &symbols)?;
                Ok((symbols, listings))
            },
            |core, (symbols, listings)| {
                core.learn_listings(listings);
                let market = &mut core.market;
                // One that was known before stays so, as an answer may be wrong.
                let missing = symbols.iter().filter(|s| !market.listings.contains_key(s));
                market.unknown.extend(missing.cloned());
                market.listed.value.extend(symbols);
            },
        );
    }

    /// Which charts are missing or old, the most wanted first.
    fn due_charts(&self) -> Vec<Wish> {
        let market = &self.market;
        let (second, now) = (self.setup.pace.second, self.now());
        let of_open = |interval, seconds| market.open.iter().map(move |s| (s, interval, seconds));
        let awaited = market.awaited.iter().map(|(s, i)| (s, *i, 60));
        let lined = self.lined();
        let lined = lined.iter().map(|s| (s, Interval::Day, 3600));
        let wanted = awaited
            .chain(of_open(Interval::Day, 60))
            .chain(of_open(Interval::Minute, 20))
            .chain(lined);
        let mut due: Vec<Wish> = Vec::new();
        for (symbol, interval, seconds) in wanted {
            if due
                .iter()
                .any(|w| (&w.symbol, w.interval) == (symbol, interval))
            {
                continue;
            }
            let is_open = market.open.as_ref() == Some(symbol);
            let has_history = is_open && interval == Interval::Day;
            let day = trading_date(symbol.country(), now);
            let known = market.charts.get(&(symbol.clone(), interval));
            // Of a day before, or without the candles of the year before.
            let known = known.filter(|c| c.day == day && (c.depth > Depth::Short || !has_history));
            // The chart is there first, and the years before it follow.
            let lacks_years = has_history && known.is_some_and(|c| c.depth < Depth::Whole);
            if !lacks_years && known.is_some_and(|c| c.asked.elapsed() < second * seconds) {
                continue;
            }
            let depth = match (has_history, lacks_years) {
                (false, _) => Depth::Short,
                (true, false) => known.map_or(Depth::Year, |c| c.depth),
                (true, true) => Depth::Whole,
            };
            due.push(Wish {
                symbol: symbol.clone(),
                interval,
                depth,
                // A year and some months, or a whole American session of minutes. After that
                // only the newest candles can have changed during a day.
                count: match is_open && known.is_none() {
                    true => 2 * MOST,
                    false if lacks_years => YEARS,
                    false => 1,
                },
            });
        }
        // Nobody waits for the years before of the funds and of what is held, so they come one by
        // one at last.
        if due.is_empty() {
            let lacks_years = |symbol: &Symbol| {
                let known = market.charts.get(&(symbol.clone(), Interval::Day));
                known.is_some_and(|c| c.depth < Depth::Whole)
            };
            let next = funds().chain(self.held()).find(lacks_years);
            due.extend(next.map(|symbol| Wish {
                symbol,
                interval: Interval::Day,
                depth: Depth::Whole,
                count: YEARS,
            }));
        }
        due
    }

    pub(super) fn ask_charts(&mut self) {
        let mut due = self.due_charts();
        let has_more = due.len() > CHARTS;
        due.truncate(CHARTS);
        // The years before follow at once, one stock after the other.
        let is_first = due.iter().any(|wish| wish.interval == Interval::Day);
        if due.is_empty() {
            self.market.awaited.clear();
            return self.settle(Task::Charts);
        }
        self.ask(
            Task::Charts,
            move |client| {
                let mut found = Vec::new();
                for wish in due {
                    let candles = read_candles(client, &wish.symbol, wish.interval, wish.count);
                    found.push((wish, or_none(candles)?.unwrap_or_default()));
                }
                Ok(found)
            },
            move |core, found| {
                for (wish, candles) in found {
                    core.take_chart(&wish.symbol, wish.interval, wish.depth, candles);
                }
                if has_more || is_first {
                    core.settle_for(Task::Charts, 0);
                }
            },
        );
    }

    fn take_chart(
        &mut self,
        symbol: &Symbol,
        interval: Interval,
        depth: Depth,
        mut candles: Vec<Candle>,
    ) {
        let now = self.now();
        let day = trading_date(symbol.country(), now);
        let key = (symbol.clone(), interval);
        self.market.awaited.retain(|awaited| *awaited != key);
        let old = self.market.charts.remove(&key).filter(|c| c.day == day);
        let before = old.as_ref().map_or(Depth::Short, |c| c.depth);
        // If they don't meet, such as after a long sleep, there would be a hole in the chart.
        let old = old.filter(|old| {
            let meets = |last: &Candle| candles.first().is_none_or(|first| first.at <= last.at);
            old.candles.last().is_some_and(meets)
        });
        if let Some(mut old) = old {
            if let Some(first) = candles.first() {
                old.candles.retain(|c| c.at < first.at);
            }
            old.candles.append(&mut candles);
            candles = old.candles;
        }
        // A stock that isn't in a ranking gets its volume from here. A ranking knows the turnover,
        // too, and the chart may still end with the day before.
        let last = candles.last().filter(|_| interval == Interval::Day);
        if let Some(last) = last {
            let (date, volume) = (last.at.date_naive(), last.volume);
            let traded = self.market.traded.get(symbol);
            if traded.is_none_or(|t| t.0 < date || (t.0 == date && t.2.is_none())) {
                self.market
                    .set_traded(symbol, date, Some(volume), None, now);
            }
        }
        let chart = Chart {
            candles,
            depth: depth.max(before),
            day,
            asked: Instant::now(),
        };
        self.market.charts.insert(key, chart);
        self.tell_chart(symbol, interval);
        self.stale.indicators |= is_fund(symbol);
    }

    pub(super) fn ask_book(&mut self) {
        let Some(symbol) = self.market.open.clone().filter(is_askable) else {
            return self.settle(Task::Book);
        };
        let known = self.market.books.get(&symbol).map(|book| book.at.0);
        let is_heard = self.heard.as_ref().is_some_and(|(topics, since)| {
            topics.symbol.as_ref() == Some(&symbol) && known > Some(*since)
        });
        // The socket tells about every change, but not how it was before the first one.
        if is_heard {
            return self.settle(Task::Book);
        }
        let asked = Instant::now();
        self.ask(
            Task::Book,
            move |client| {
                let call = Call::get(Group::MarketData, "/api/v1/orderbook");
                let result = or_none(client.read(&call.with("symbol", symbol.as_str())))?;
                Ok(result.map(|v| wire::book(&v, &symbol)))
            },
            move |core, book| {
                if let Some(book) = book {
                    core.see_book(book, Some(asked));
                }
            },
        );
    }

    pub(super) fn ask_bases(&mut self) {
        const ROUND: usize = 10;
        let now = self.now();
        let second = self.setup.pace.second;
        let missing: Vec<Symbol> = {
            let quotes = self.market.quotes.values().filter(|q| q.base.is_none());
            quotes.map(|q| q.symbol.clone()).collect()
        };
        let mut due = Vec::new();
        for symbol in missing {
            let day = self.market.day_of(&symbol, now);
            if let Some(close) = self.market.base_in_chart(&symbol, day) {
                self.market.set_base(&symbol, day, close, now);
                continue;
            }
            let tried = self.market.baseless.get(&symbol);
            if tried.is_none_or(|at| at.elapsed() > second * 600) {
                due.push((symbol, day));
            }
        }
        let has_more = due.len() > ROUND;
        due.truncate(ROUND);
        if due.is_empty() {
            return self.settle(Task::Bases);
        }
        let calendars = self.market.calendars.clone();
        self.ask(
            Task::Bases,
            move |client| {
                let mut found = Vec::new();
                for (symbol, day) in due {
                    let calendar = calendars.get(&symbol.country());
                    let base = or_none(read_base(client, &symbol, day, calendar))?;
                    found.push((symbol, day, base.flatten()));
                }
                Ok(found)
            },
            move |core, found| {
                for (symbol, day, close) in found {
                    match close {
                        Some(close) => core.market.set_base(&symbol, day, close, now),
                        None => {
                            core.market.baseless.insert(symbol, Instant::now());
                        }
                    }
                }
                if has_more {
                    core.settle_for(Task::Bases, 0);
                }
            },
        );
    }

    pub(super) fn ask_rankings(&mut self) {
        self.ask(
            Task::Rankings,
            |client| {
                let mut all = Vec::new();
                for country in [Country::Us, Country::Kr] {
                    let (mut at, mut lists) = (None, Vec::new());
                    for (kind, ..) in RANKINGS {
                        let call = Call::get(Group::Ranking, "/api/v1/rankings")
                            .with("type", kind)
                            .with("marketCountry", wire::country_code(country))
                            .with("duration", "1d")
                            .with("excludeInvestmentCaution", "true")
                            .with("count", "100");
                        let result = or_none(client.read(&call))?.unwrap_or_default();
                        at = at.or(result.time("rankedAt"));
                        lists.push(wire::ranked(&result));
                    }
                    all.push(Ranks { country, at, lists });
                }
                let call = Call::get(Group::Ranking, "/api/v1/rankings/investor-trading");
                let call = call.with("count", BOUGHT.to_string());
                let bought = or_none(client.read(&call))?.unwrap_or_default();
                let bought = ["foreigner", "institution"].map(|who| wire::bought(&bought, who));
                Ok((all, bought))
            },
            |core, (all, bought)| core.take_rankings(all, &bought),
        );
    }

    fn take_rankings(&mut self, all: Vec<Ranks>, bought: &[Vec<(usize, Symbol)>; 2]) {
        let now = self.now();
        let mut notable = Vec::new();
        for ranks in all {
            let mut places = Places::default();
            let country = match ranks.country {
                Country::Us => tr!("미국 "),
                Country::Kr => "",
            };
            for ((_, kind, name, most), list) in RANKINGS.iter().zip(&ranks.lists) {
                for ranked in list.iter().filter(|r| r.rank <= *most) {
                    let rank = ranked.rank;
                    let text = match country {
                        "" => trf!("{name} {rank}위"),
                        _ => {
                            let low = name.to_lowercase();
                            trf!("{country}{name} {rank}위")
                        }
                    };
                    let place = places.add(&ranked.symbol, *kind, text);
                    place.price = place.price.or(ranked.price);
                    place.change_rate = place.change_rate.or(ranked.change_rate);
                }
            }
            if ranks.country == Country::Kr {
                let kinds = [
                    (ReasonKind::ForeignBuying, tr!("외국인")),
                    (ReasonKind::InstitutionBuying, tr!("기관" as reason)),
                ];
                for ((kind, who), list) in kinds.into_iter().zip(bought) {
                    for (rank, symbol) in list.iter().filter(|(rank, _)| *rank <= BOUGHT) {
                        places.add(symbol, kind, trf!("{who} 순매수 {rank}위"));
                    }
                }
            }
            notable.extend(places.best());

            // The turnover comes with the close of the day before and the volume. Only
            // during a session it is clear which day that is.
            let calendar = self.market.calendars.get(&ranks.country);
            let part = ranks.at.and_then(|at| calendar?.part(at));
            if let (Some(day), Some(list)) = (part.map(|p| p.date), ranks.lists.first()) {
                for ranked in list {
                    let symbol = &ranked.symbol;
                    if let Some(base) = ranked.base {
                        self.market.set_base(symbol, day, base, now);
                    }
                    let (volume, turnover) = (ranked.volume, ranked.turnover);
                    self.market.set_traded(symbol, day, volume, turnover, now);
                }
            }
        }
        self.market.places = notable;
        self.stale.notable = true;
        self.hurry(&[Task::Listings, Task::Prices]);
    }

    pub(super) fn ask_indices(&mut self) {
        self.ask(
            Task::Indices,
            |client| {
                let call = Call::get(Group::Indicator, "/api/v1/market-indicators/prices");
                let call = call.with("symbols", INDICES.join(","));
                Ok(wire::prices(&client.read(&call)?))
            },
            |core, levels| {
                let today = core.now().date_naive();
                for level in levels {
                    let day = level.at.map_or(today, |at| at.date_naive());
                    let old = core.market.levels.insert(level.symbol, (day, level.price));
                    core.stale.indicators |= old != Some((day, level.price));
                }
            },
        );
    }

    /// Closes of the last years, to draw a line and to compare with the day before.
    pub(super) fn ask_trends(&mut self) {
        let today = self.now().date_naive();
        if let Some(id) = self.lacks_years(today) {
            return self.ask_years(id, today);
        }
        let known = self.market.closes.get(DOLLAR).and_then(|c| c.last());
        // The dollar has no candles. Its rates of the past don't change, so once a day does.
        let days = match known {
            Some((day, _)) if Some(*day) == weekdays_before(today, 1).first().copied() => vec![],
            _ => weekdays_before(today, 12),
        };
        self.ask(
            Task::Trends,
            move |client| {
                let mut found = Vec::new();
                for id in INDICES {
                    let candles = or_none(client.read(&index_call(id)))?.unwrap_or_default();
                    let closes = wire::candles(&candles).into_iter();
                    let closes = closes.map(|c| (c.at.date_naive(), c.close));
                    found.push((id, closes.collect::<Vec<_>>()));
                }
                let mut dollar = Vec::new();
                for day in days {
                    // When the Korean market for dollars closes.
                    let end = day.and_hms_opt(15, 30, 0).unwrap_or_default();
                    let end = end.and_local_timezone(seoul()).single();
                    let Some(end) = end else { continue };
                    let call = rate_call().with("dateTime", end.to_rfc3339());
                    let rate = or_none(client.read(&call))?.and_then(|v| wire::rate(&v));
                    dollar.extend(rate.map(|r| (day, r.middle)));
                }
                found.push((DOLLAR, dollar));
                Ok(found)
            },
            move |core, found| core.take_closes(found, today),
        );
    }

    fn take_closes(&mut self, found: Vec<(&str, Vec<(NaiveDate, Decimal)>)>, today: NaiveDate) {
        for (id, closes) in found {
            self.market.learn_closes(id, closes);
        }
        self.stale.indicators = true;
        if self.lacks_years(today).is_some() {
            self.settle_for(Task::Trends, 0);
        }
    }

    /// An index whose last months are known, but not the years before. They are asked for once
    /// a day at most.
    fn lacks_years(&self, today: NaiveDate) -> Option<&'static str> {
        let market = &self.market;
        let lacks = |id: &&str| {
            let known = market.closes.get(*id).map_or(0, Vec::len);
            known > 0 && known < YEARS && market.deep.get(id) != Some(&today)
        };
        INDICES.into_iter().find(lacks)
    }

    fn ask_years(&mut self, id: &'static str, today: NaiveDate) {
        // Even if it fails, as the newest values matter more.
        self.market.deep.insert(id, today);
        self.ask(
            Task::Trends,
            move |client| {
                let candles = or_none(read_pages(client, &index_call(id), YEARS))?;
                let closes = candles.unwrap_or_default().into_iter();
                let closes = closes.map(|c| (c.at.date_naive(), c.close));
                Ok(vec![(id, closes.collect())])
            },
            move |core, found| core.take_closes(found, today),
        );
    }

    pub(super) fn ask_flows(&mut self) {
        let is_korean = |s: &Symbol| s.country() == Country::Kr && is_askable(s);
        let Some(symbol) = self.market.open.clone().filter(is_korean) else {
            return self.settle(Task::Flows);
        };
        self.ask(
            Task::Flows,
            move |client| {
                let code = encoded(symbol.as_str());
                let path = format!("/api/v1/stocks/{code}/investor-trading");
                let call = Call::get(Group::TradingTrend, path).with("count", "30");
                let result = or_none(client.read(&call))?.unwrap_or_default();
                Ok((symbol, wire::flows(&result)))
            },
            |core, (symbol, flows)| core.tell(Event::Flows(symbol, flows)),
        );
    }

    /// Warnings of the broker about the stock on screen.
    pub(super) fn ask_notices(&mut self) {
        /// Seconds in which the same stock isn't asked about again.
        const PAUSE: u32 = 60;
        let pause = self.setup.pace.second * PAUSE;
        let is_old = |symbol: &Symbol| {
            let known = self.market.notices.get(symbol);
            known.is_none_or(|k| k.age() > pause)
        };
        let open = self.market.open.clone().filter(is_askable);
        let Some(symbol) = open.filter(is_old) else {
            return self.settle(Task::Notices);
        };
        let today = self.now().date_naive();
        self.ask(
            Task::Notices,
            move |client| {
                let result = or_none(client.read(&warnings_call(&symbol)))?;
                let notices = result.map(|v| wire::notices(&v, &symbol, today));
                Ok((symbol, notices.unwrap_or_default()))
            },
            |core, (symbol, notices)| {
                let known = core.market.notices.get(&symbol);
                if known.is_none_or(|k| k.value != notices) {
                    core.tell(Event::Filings(symbol.clone(), notices.clone()));
                }
                core.market.notices.insert(symbol, Known::new(notices));
            },
        );
    }

    /// The list of all stocks, once a day.
    pub(super) fn ask_stocks(&mut self) {
        const MARKETS: [&str; 7] = [
            "NASDAQ", "NYSE", "AMEX", "US_ETC", "KOSPI", "KOSDAQ", "KR_ETC",
        ];
        let today = self.now().date_naive();
        if !self.market.directory.is_old(today) {
            self.settle(Task::Stocks);
            return self.list_awaited();
        }
        self.ask(
            Task::Stocks,
            |client| {
                let mut entries = Vec::new();
                for market in MARKETS {
                    let call = Call::get(Group::StockAll, "/api/v1/stocks/all");
                    let result = client.read(&call.with("market", market))?;
                    let listed = wire::listed(&result).into_iter();
                    entries.extend(listed.map(|(symbol, name, is_etf, kind)| Entry {
                        symbol,
                        name,
                        market: market.into(),
                        is_etf,
                        english: None,
                        kind: Some(kind),
                    }));
                }
                Ok(entries)
            },
            move |core, entries| {
                // An empty list is a mistake, and an older one better than that.
                if entries.is_empty() {
                    return;
                }
                core.market.directory.renew(today, entries);
                core.save(DIRECTORY, &core.market.directory);
                if let Some(text) = core.market.wanted.take() {
                    core.search(text);
                }
                core.hurry(&[Task::English]);
                core.list_awaited();
            },
        );
    }

    /// English names come in small parts, as there are many and nobody waits for them.
    pub(super) fn ask_english(&mut self) {
        let symbols = self.market.directory.nameless(MOST);
        if symbols.is_empty() {
            return self.settle_for(Task::English, 3600);
        }
        self.ask(
            Task::English,
            move |client| {
                let listings = read_listings(client, &symbols)?;
                Ok((symbols, listings))
            },
            |core, (symbols, listings)| {
                let directory = &mut core.market.directory;
                directory.learn(&symbols, &listings);
                // Not after every part, as the file is large.
                let left = directory.nameless(usize::MAX).len() / MOST;
                if left % 16 == 0 {
                    core.save(DIRECTORY, &core.market.directory);
                }
            },
        );
    }
}

/// The last days before this one on which offices are open, oldest first.
fn weekdays_before(day: NaiveDate, count: usize) -> Vec<NaiveDate> {
    let mut days = Vec::new();
    let mut day = day;
    while days.len() < count {
        let Some(before) = day.checked_sub_days(Days::new(1)) else {
            break;
        };
        day = before;
        if day.weekday().num_days_from_monday() < 5 {
            days.push(day);
        }
    }
    days.reverse();
    days
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use vs_core::{Language, speak_here};

    use super::*;

    #[test]
    fn a_stock_with_more_reasons_comes_before_those_of_the_first_ranking() {
        let mut places = Places::default();
        for i in 0..15 {
            let kind = match i < 10 {
                true => ReasonKind::Turnover,
                false => ReasonKind::Gain,
            };
            places.add(&Symbol::new(format!("S{i}")), kind, String::new());
        }
        let last = Symbol::new("LAST");
        for kind in [ReasonKind::ForeignBuying, ReasonKind::InstitutionBuying] {
            places.add(&last, kind, String::new());
        }
        let best = places.best();
        let best: Vec<(&str, usize)> = best
            .iter()
            .map(|place| (place.symbol.as_str(), place.reasons.len()))
            .collect();
        assert_eq!(best.len(), NOTABLE);
        assert_eq!(best[..2], [("LAST", 2), ("S0", 1)]);
    }

    #[test]
    fn a_listing_names_its_stock_in_the_language_that_is_spoken() {
        let listed = json!([
            {"symbol": "AAPL", "name": "애플", "englishName": "APPLE INC", "market": "NASDAQ"},
            {"symbol": "005930", "name": "삼성전자", "market": "KOSPI"},
        ]);
        let mut market = Market::default();
        for listing in wire::listings(&listed) {
            market
                .listings
                .insert(listing.stock.symbol.clone(), listing);
        }
        let names = || ["AAPL", "005930", "KO"].map(|s| market.name(&Symbol::new(s)));
        assert_eq!(names(), ["애플", "삼성전자", "KO"]);
        speak_here(Language::English);
        // The Korean one only as long as there is no other.
        assert_eq!(names(), ["Apple Inc", "삼성전자", "KO"]);
        assert_eq!(market.known_name(&Symbol::new("KO")), None);
    }
}
