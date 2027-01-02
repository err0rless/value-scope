//! Behaves like the API as its documents describe it, on `127.0.0.1`, and remembers what
//! it was asked.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, Duration as Span, NaiveDate, NaiveTime};
use rust_decimal::{Decimal, dec};
use serde_json::{Value, json};
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::{Message, WebSocket};
use vs_core::{Country, INDICATORS, Secret, Time, new_york};

use super::schema;
use crate::client::{Addresses, Keys};
use crate::hours::trading_date;
use crate::wire::{Fields, seoul};

pub const ID: &str = "test-client-id";
pub const SECRET: &str = "test-client-secret";
/// The number of no real account.
pub const NUMBER: &str = "00000001234";
pub const ACCOUNT: i64 = 3;
/// The number of the second account if there is one.
pub const OTHER: i64 = 7;
/// A Thursday evening in Korea, one hour into the regular session in America. The next day
/// is a holiday there.
pub const EVENING: &str = "2026-07-02T23:30:00+09:00";
/// In the day market of America and the regular session of Korea.
pub const MORNING: &str = "2026-07-02T10:00:00+09:00";
/// How long a request is known by the id in it. Later the same one is a new order.
const MEMORY: Span = Span::minutes(10);

pub fn keys() -> Keys {
    Keys {
        id: Secret(ID.into()),
        secret: Secret(SECRET.into()),
    }
}

/// A request as it arrived.
#[derive(Clone, Debug)]
pub struct Seen {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    pub account: Option<String>,
    pub body: Value,
    pub at: Instant,
}

/// What goes wrong instead of the usual answer.
#[derive(Clone, Debug)]
pub enum Act {
    /// Answers this without doing anything.
    Say(u16, Value),
    /// A page that isn't JSON.
    Page(u16),
    /// Takes the request and hangs up before the answer.
    DoAndHangUp,
    /// Hangs up without doing anything.
    HangUp,
    /// Does what was asked, but answers with an error page.
    DoAndPage(u16),
    /// Too many requests, with this `Retry-After`.
    Busy(&'static str),
    Wait(Duration),
    /// Does what was asked at once, but answers only when this is true.
    Late(Arc<AtomicBool>),
    /// Someone else gets a token, so the one of this request isn't valid any more.
    Revoke,
}

pub fn refusal(code: &str) -> Value {
    json!({"error": {"requestId": "test", "code": code, "message": "", "data": null}})
}

struct Trouble {
    method: &'static str,
    path: String,
    act: Act,
    times: usize,
}

#[derive(Clone, Debug)]
pub struct Order {
    pub id: String,
    pub account: i64,
    pub client: Option<String>,
    pub body: Value,
    pub status: String,
    pub filled: Decimal,
    pub average: Option<Decimal>,
    pub at: Time,
    /// When the exchange was asked to cancel it.
    leaving: Option<Instant>,
}

/// Everything the server knows. Tests change it as they need.
pub struct World {
    pub token: Option<String>,
    pub issued: usize,
    pub seen: Vec<Seen>,
    troubles: Vec<Trouble>,
    pub accounts: Value,
    pub prices: BTreeMap<String, Decimal>,
    pub holdings: BTreeMap<String, (Decimal, Decimal)>,
    /// Like the transactions in the documents.
    pub dividends: Vec<Value>,
    pub cash: (Decimal, Decimal),
    pub orders: Vec<Order>,
    /// With an `account`, which is [`ACCOUNT`] if it is missing.
    pub conditionals: Vec<Value>,
    pub strategies: Vec<Value>,
    pub runs: HashMap<String, Vec<Value>>,
    pub rate: Option<Decimal>,
    pub warnings: HashMap<String, Value>,
    pub halted: HashSet<String>,
    /// How many there are of every stock.
    pub shares: Decimal,
    pub holidays: HashSet<(Country, NaiveDate)>,
    /// Daily closes, oldest first, the last one is today.
    pub daily: HashMap<String, Vec<Decimal>>,
    /// The daily candle of today is there.
    pub has_today: bool,
    /// How many candles of a minute there are.
    pub minutes: i64,
    /// When a stock was traded last, if not now.
    pub traded: HashMap<String, Time>,
    /// How many orders or rules fit on a page.
    pub page: usize,
    /// Orders and rules that the lists don't have yet, although each can be read by its id.
    pub hidden: HashSet<String>,
    /// How long the exchange takes to cancel an order.
    pub cancels_in: Duration,
    /// Deletes a conditional order although it has ordered. Nobody knows whether the broker does.
    pub is_lenient: bool,
    /// How many deletions it allows in a second.
    pub deletions: u32,
    clock: (Time, Instant),
    next: u64,
}

impl World {
    fn new() -> Self {
        let prices = [
            ("AAPL", dec!(200.00)),
            ("NVDA", dec!(150.00)),
            ("TSLA", dec!(300.00)),
            ("SPY", dec!(600.00)),
            ("QQQ", dec!(500.00)),
            ("PENY", dec!(0.5)),
            ("005930", dec!(70_000)),
            ("000660", dec!(200_000)),
            ("035420", dec!(210_000)),
            ("196170", dec!(400_000)),
        ];
        Self {
            token: None,
            issued: 0,
            seen: Vec::new(),
            troubles: Vec::new(),
            accounts: json!([
                {"accountNo": NUMBER, "accountSeq": ACCOUNT, "accountType": "BROKERAGE"}
            ]),
            prices: {
                let funds = INDICATORS.iter().filter(|kind| kind.is_fund);
                let funds = funds.map(|kind| (kind.id, dec!(100)));
                let all = funds.chain(prices);
                all.map(|(s, p)| (s.to_owned(), p)).collect()
            },
            holdings: [
                ("AAPL".to_owned(), (dec!(10.5), dec!(150))),
                ("005930".to_owned(), (dec!(20), dec!(60_000))),
            ]
            .into(),
            cash: (dec!(5_000_000), dec!(3_000)),
            dividends: Vec::new(),
            orders: Vec::new(),
            conditionals: Vec::new(),
            strategies: Vec::new(),
            runs: HashMap::new(),
            rate: Some(dec!(1_400)),
            warnings: HashMap::new(),
            halted: HashSet::new(),
            shares: dec!(1_000_000),
            holidays: [(Country::Us, "2026-07-03".parse().unwrap())].into(),
            daily: HashMap::new(),
            has_today: true,
            minutes: 30,
            traded: HashMap::new(),
            page: 100,
            hidden: HashSet::new(),
            cancels_in: Duration::from_millis(20),
            is_lenient: false,
            deletions: 1000,
            clock: (time(EVENING), Instant::now()),
            next: 1,
        }
    }

    /// The time that it tells everyone.
    pub fn now(&self) -> Time {
        self.clock.0 + Span::from_std(self.clock.1.elapsed()).unwrap()
    }

    pub fn set_clock(&mut self, text: &str) {
        self.clock = (time(text), Instant::now());
    }

    fn id(&mut self, kind: &str) -> String {
        self.next += 1;
        format!("{kind}-{}", self.next)
    }

    /// The user has a second account, with nothing in it.
    pub fn add_account(&mut self) {
        let other = json!({"accountNo": "00000005678", "accountSeq": OTHER,
            "accountType": "BROKERAGE"});
        self.accounts.as_array_mut().unwrap().push(other);
    }

    /// What is done to the next requests whose path starts like this.
    pub fn trouble(&mut self, method: &'static str, path: &str, act: Act, times: usize) {
        self.troubles.push(Trouble {
            method,
            path: path.into(),
            act,
            times,
        });
    }

    /// Everything works again.
    pub fn calm(&mut self) {
        self.troubles.clear();
    }

    pub fn calls(&self, method: &str, path: &str) -> Vec<Seen> {
        let wanted = |s: &&Seen| s.method == method && s.path == path;
        self.seen.iter().filter(wanted).cloned().collect()
    }

    /// An order that wasn't made by a request: elsewhere, or by a rule.
    pub fn place(&mut self, id: &str, body: Value) -> &mut Order {
        let at = self.now();
        self.orders.push(Order {
            id: id.into(),
            account: ACCOUNT,
            client: None,
            body,
            status: "PENDING".into(),
            filled: dec!(0),
            average: None,
            at,
            leaving: None,
        });
        self.orders.last_mut().unwrap()
    }

    /// What has happened since somebody has looked.
    fn catch_up(&mut self) {
        let time = self.cancels_in;
        let is_due = |at: Option<Instant>| at.is_some_and(|at| at.elapsed() >= time);
        for order in &mut self.orders {
            if order.status == "PENDING_CANCEL" && is_due(order.leaving) {
                order.status = "CANCELED".into();
            }
        }
    }

    /// Whether the request with this key has been taken before, a moment ago.
    fn is_known(&self, key: &Value, made: &Value) -> bool {
        let at = made.time("createdAt").unwrap();
        !key.is_null() && made["key"] == *key && self.now() - at < MEMORY
    }

    fn is_listed(&self, v: &Value, id: &str) -> bool {
        !self.hidden.contains(v.text(id).unwrap())
    }

    /// Somebody takes all of an order.
    pub fn fill(&mut self, id: &str, price: Decimal) {
        let order = self.orders.iter_mut().find(|o| o.id == id).unwrap();
        order.status = "FILLED".into();
        order.average = Some(price);
        order.filled = match order.body.number("quantity") {
            Some(quantity) => quantity,
            None => (order.body.number("orderAmount").unwrap() / price).round_dp(6),
        };
    }

    fn act(&mut self, method: &str, path: &str) -> Option<Act> {
        let trouble = self
            .troubles
            .iter_mut()
            .find(|t| t.times > 0 && t.method == method && path.starts_with(&t.path))?;
        trouble.times -= 1;
        Some(trouble.act.clone())
    }

    fn is_us(symbol: &str) -> bool {
        !symbol.starts_with(|c: char| c.is_ascii_digit())
    }

    fn currency(symbol: &str) -> &'static str {
        if Self::is_us(symbol) { "USD" } else { "KRW" }
    }

    fn is_open(&self, country: Country, date: NaiveDate) -> bool {
        date.weekday().num_days_from_monday() < 5 && !self.holidays.contains(&(country, date))
    }

    /// The next day with sessions in this direction.
    fn open_day(&self, country: Country, date: NaiveDate, step: i64) -> NaiveDate {
        let mut day = date + Span::days(step);
        while !self.is_open(country, day) {
            day += Span::days(step);
        }
        day
    }

    fn day(&self, country: Country, date: NaiveDate) -> Value {
        let part = |from: &str, to: &str| {
            let at = |text: &str| {
                let (is_next, text) = match text.strip_prefix('+') {
                    Some(text) => (true, text),
                    None => (false, text),
                };
                let day = date + Span::days(is_next.into());
                let time = day.and_time(format!("{text}:00").parse::<NaiveTime>().unwrap());
                time.and_local_timezone(seoul()).unwrap().to_rfc3339()
            };
            let is_open = self.is_open(country, date);
            is_open.then(|| json!({"startTime": at(from), "endTime": at(to)}))
        };
        match country {
            // In summer.
            Country::Us => json!({"date": date, "dayMarket": part("09:00", "16:50"),
                "preMarket": part("17:00", "22:30"), "regularMarket": part("22:30", "+05:00"),
                "afterMarket": part("+05:00", "+07:00")}),
            Country::Kr => json!({"date": date,
                "integrated": self.is_open(country, date).then(|| json!({
                    "preMarket": part("08:00", "09:00"), "regularMarket": part("09:00", "15:30"),
                    "afterMarket": part("15:30", "20:00")}))}),
        }
    }

    fn calendar(&self, country: Country, date: Option<NaiveDate>) -> Value {
        let today = match country {
            Country::Us => new_york(self.now()).date(),
            Country::Kr => self.now().date_naive(),
        };
        let date = date.unwrap_or(today);
        json!({"today": self.day(country, date),
            "previousBusinessDay": self.day(country, self.open_day(country, date, -1)),
            "nextBusinessDay": self.day(country, self.open_day(country, date, 1))})
    }

    fn stock(&self, symbol: &str) -> Value {
        let is_us = Self::is_us(symbol);
        let is_halted = self.halted.contains(symbol);
        json!({
            "symbol": symbol,
            "name": format!("종목 {symbol}"),
            "englishName": format!("{symbol} INC"),
            "market": if is_us { "NASDAQ" } else { "KOSPI" },
            "securityType": match symbol {
                _ if INDICATORS.iter().any(|kind| kind.id == symbol) => "FOREIGN_ETF",
                _ => "STOCK",
            },
            "status": "ACTIVE",
            "currency": Self::currency(symbol),
            "sharesOutstanding": self.shares.to_string(),
            "koreanMarketDetail": (!is_us).then(|| json!({
                "liquidationTrading": false, "nxtSupported": true,
                "krxTradingSuspended": is_halted, "nxtTradingSuspended": is_halted})),
        })
    }

    fn placed(&self, order: &Order) -> Value {
        let b = &order.body;
        let symbol = b.text("symbol").unwrap_or_default();
        json!({
            "orderId": order.id, "symbol": symbol, "side": b["side"],
            "orderType": b["orderType"], "timeInForce": "DAY", "status": order.status,
            "price": b["price"], "quantity": b.text("quantity").unwrap_or("0"),
            "orderAmount": b["orderAmount"], "currency": Self::currency(symbol),
            "orderedAt": order.at.to_rfc3339(), "canceledAt": null,
            "execution": {
                "filledQuantity": order.filled.to_string(),
                "averageFilledPrice": order.average.map(|a| a.to_string()),
                "filledAmount": order.average.map(|a| (a * order.filled).to_string()),
                "commission": null, "tax": null, "filledAt": null, "settlementDate": null},
        })
    }

    fn open(status: &str) -> bool {
        status.starts_with("PENDING") || status == "PARTIAL_FILLED"
    }

    /// The close before the one of today.
    fn close_before(&self, symbol: &str) -> Decimal {
        if let Some([.., before, _]) = self.daily.get(symbol).map(Vec::as_slice) {
            return *before;
        }
        let price = self.prices.get(symbol).copied().unwrap_or(dec!(100));
        price - price / dec!(50)
    }

    /// Newest first. The last one of a page is the first one of the next.
    fn candles(&self, query: &HashMap<String, String>, symbol: &str) -> Value {
        let price = self.prices.get(symbol).copied().unwrap_or(dec!(100));
        let close = self.close_before(symbol);
        let before = query.get("before").map(|b| time(b));
        let count = query.get("count").map_or(100, |c| c.parse().unwrap());
        assert!((1..=200).contains(&count));
        let candle = |at: Time, close: Decimal| {
            json!({"timestamp": at.to_rfc3339(), "openPrice": close.to_string(),
                "highPrice": close.to_string(), "lowPrice": close.to_string(),
                "closePrice": close.to_string(), "volume": "1000", "currency": "USD"})
        };
        let mut candles: Vec<Value> = if query["interval"] == "1d" {
            let closes = self.daily.get(symbol).cloned();
            let closes = closes.unwrap_or_else(|| vec![close, price]);
            let (country, hour) = match Self::is_us(symbol) {
                true => (Country::Us, 13),
                false => (Country::Kr, 0),
            };
            let mut date = trading_date(country, self.now()) + Span::days(1);
            let days = closes.iter().rev().map(|close| {
                date = self.open_day(country, date, -1);
                let at = date.and_hms_opt(hour, 0, 0).unwrap();
                candle(at.and_local_timezone(seoul()).unwrap(), *close)
            });
            days.skip(usize::from(!self.has_today)).collect()
        } else {
            let end = before.unwrap_or(self.now()).timestamp() / 60 * 60;
            let end = DateTime::from_timestamp(end, 0).unwrap();
            let end = end.with_timezone(&seoul());
            let minute = |i| candle(end - Span::minutes(i), close);
            (0..self.minutes).map(minute).collect()
        };
        if let Some(before) = before {
            candles.retain(|c| c.time("timestamp").unwrap() <= before);
        }
        let has_more = candles.len() > count;
        candles.truncate(count);
        let next = candles.last().filter(|_| has_more);
        json!({"candles": candles, "nextBefore": next.map(|c| &c["timestamp"])})
    }

    fn rankings(&self, query: &HashMap<String, String>) -> Value {
        let is_us = query["marketCountry"] == "US";
        let kind = query["type"].as_str();
        let all = self.prices.iter().filter(|(s, _)| Self::is_us(s) == is_us);
        let rankings: Vec<Value> = all
            .take(3)
            .enumerate()
            .map(|(i, (symbol, price))| {
                let base = self.close_before(symbol);
                json!({"rank": i + 1, "symbol": symbol, "currency": Self::currency(symbol),
                    "price": {"lastPrice": price.to_string(), "basePrice": base.to_string(),
                        "changeRate": ((price - base) / base).to_string()},
                    "tradingVolume": "1000", "tradingAmount": "123456"})
            })
            .collect();
        let is_known = matches!(kind, "MARKET_TRADING_AMOUNT" | "TOP_GAINERS" | "TOP_LOSERS");
        assert!(is_known && !(kind.starts_with("TOP") && query["duration"] == "realtime"));
        json!({"rankedAt": self.now().to_rfc3339(), "rankings": rankings})
    }

    /// What the API does with a request that is allowed in.
    fn answer(&mut self, seen: &Seen) -> (u16, Value) {
        let ok = |result: Value| (200, json!({"result": result}));
        let no = |status: u16, code: &str| (status, refusal(code));
        let query = |key: &str| seen.query.get(key).cloned().unwrap_or_default();
        let parts: Vec<&str> = seen
            .path
            .trim_start_matches("/api/v1/")
            .split('/')
            .collect();
        let needs_account = matches!(
            parts[0],
            "holdings"
                | "buying-power"
                | "sellable-quantity"
                | "commissions"
                | "orders"
                | "conditional-orders"
                | "strategies"
        );
        let account: i64 = seen.account.as_deref().unwrap_or("0").parse().unwrap();
        let mut accounts = self.accounts.as_array().unwrap().iter();
        if needs_account && !accounts.any(|a| a["accountSeq"] == account) {
            return no(400, "account-not-found");
        }
        let now = self.now();
        match (seen.method.as_str(), parts.as_slice()) {
            ("GET", ["accounts"]) => ok(self.accounts.clone()),
            ("GET", ["prices"]) => {
                let wanted = query("symbols");
                let wanted: Vec<&str> = wanted.split(',').collect();
                if wanted.iter().any(|s| !self.prices.contains_key(*s)) {
                    return no(404, "stock-not-found");
                }
                let price = |s: &&str| {
                    let at = self.traded.get(*s).unwrap_or(&now);
                    json!({"symbol": s, "timestamp": at.to_rfc3339(),
                        "lastPrice": self.prices[*s].to_string(), "currency": Self::currency(s)})
                };
                ok(wanted.iter().map(price).collect())
            }
            ("GET", ["orderbook"]) => {
                let Some(price) = self.prices.get(&query("symbol")).copied() else {
                    return no(404, "stock-not-found");
                };
                let step = if Self::is_us(&query("symbol")) {
                    dec!(0.01)
                } else {
                    dec!(500)
                };
                let side = |sign: Decimal| -> Vec<Value> {
                    let level = |i: i64| {
                        let price = price + sign * step * Decimal::from(i);
                        json!({"price": price.to_string(), "volume": "100"})
                    };
                    (1..=5).map(level).collect()
                };
                ok(json!({"timestamp": now.to_rfc3339(), "currency": "USD",
                    "asks": side(dec!(1)), "bids": side(dec!(-1))}))
            }
            ("GET", ["price-limits"]) => {
                let symbol = query("symbol");
                let price = self.prices.get(&symbol).copied().unwrap_or(dec!(100));
                let limit = |share: Decimal| {
                    (!Self::is_us(&symbol)).then(|| (price * share).round().to_string())
                };
                ok(
                    json!({"upperLimitPrice": limit(dec!(1.3)), "lowerLimitPrice": limit(dec!(0.7))}),
                )
            }
            ("GET", ["candles"]) => ok(self.candles(&seen.query, &query("symbol"))),
            ("GET", ["stocks"]) => {
                let wanted = query("symbols");
                let known = wanted.split(',').filter(|s| self.prices.contains_key(*s));
                ok(known.map(|s| self.stock(s)).collect())
            }
            ("GET", ["stocks", "all"]) => {
                let is_us = matches!(query("market").as_str(), "NASDAQ");
                let is_kr = query("market") == "KOSPI";
                let all = self.prices.keys().filter(|s| match Self::is_us(s) {
                    true => is_us,
                    false => is_kr,
                });
                // English names and everything else are only in the details.
                let brief = |s: &String| {
                    let stock = self.stock(s);
                    json!({"symbol": s, "name": stock["name"], "isCommonShare": true,
                        "securityType": stock["securityType"], "isinCode": ""})
                };
                ok(all.map(brief).collect())
            }
            ("GET", ["stocks", symbol, "warnings"]) => {
                ok(self.warnings.get(*symbol).cloned().unwrap_or(json!([])))
            }
            ("GET", ["stocks", symbol, "investor-trading"]) => {
                if Self::is_us(symbol) {
                    return no(400, "unsupported-market");
                }
                ok(
                    json!({"records": [{"date": "2026-07-16", "individual": null,
                    "foreigner": {"netBuyVolume": "119900"}}], "nextUntil": null}),
                )
            }
            ("GET", ["stocks", _, "short-selling"]) => ok(json!({"records": [
                {"date": "2026-07-16", "shortSellingAmountRate": "0.05"},
                {"date": "2026-07-15", "shortSellingAmountRate": null},
                {"date": "2026-07-14", "shortSellingAmountRate": "0.03"}]})),
            ("GET", ["stocks", _, "credit-trades"]) => ok(json!({"records": [
                {"date": "2026-07-15", "marginLoan": {"balanceRate": "0.0042"}},
                {"date": "2026-07-14", "marginLoan": null}]})),
            ("GET", ["stocks", _, "securities-lending"]) => {
                ok(json!({"records": [{"date": "2026-07-15", "balanceQuantity": "1000"}]}))
            }
            ("GET", ["sectors"]) => {
                let sector = |id: &str, depth: u32, parent: Option<&str>| {
                    json!({"sectorId": id, "name": format!("업종 {id}"), "depth": depth,
                        "parentSectorId": parent})
                };
                ok(
                    json!({"sectors": [sector("1", 0, None), sector("2", 0, None),
                    sector("11", 1, Some("1")), sector("21", 1, Some("2")),
                    sector("111", 2, Some("11"))]}),
                )
            }
            ("GET", ["sectors", id, "stocks"]) => {
                let all: &[&str] = match (*id, query("marketCountry").as_str()) {
                    ("1", "US") => &["AAPL", "NVDA", "TSLA"],
                    ("11" | "111", "US") => &["NVDA", "AAPL"],
                    ("2", "KR") => &["005930", "000660"],
                    _ => &[],
                };
                let stock = |s: &&str| json!({"symbol": s, "name": s});
                ok(json!({"stocks": all.iter().map(stock).collect::<Vec<_>>()}))
            }
            ("GET", ["exchange-rate"]) => match self.rate {
                Some(rate) => ok(json!({"rate": (rate + dec!(5)).to_string(),
                    "midRate": rate.to_string(), "validFrom": now.to_rfc3339()})),
                None => no(404, "exchange-rate-not-found"),
            },
            ("GET", ["market-calendar", country]) => {
                let country = if *country == "US" {
                    Country::Us
                } else {
                    Country::Kr
                };
                ok(self.calendar(country, query("date").parse().ok()))
            }
            ("GET", ["rankings"]) => ok(self.rankings(&seen.query)),
            ("GET", ["rankings", "investor-trading"]) => {
                let bought = json!({"rankedAt": null, "netBuyRankings": [
                    {"rank": 1, "symbol": "005930", "netBuyAmount": "5"}], "netSellRankings": []});
                ok(json!({"foreigner": bought, "institution": bought, "individual": bought}))
            }
            ("GET", ["market-indicators", "prices"]) => {
                let wanted = query("symbols");
                let price = |s| json!({"symbol": s, "timestamp": null, "lastPrice": "2812.45"});
                ok(wanted.split(',').map(price).collect())
            }
            ("GET", ["market-indicators", symbol, "candles"]) => {
                if symbol.starts_with("KR_BOND") && query("interval") == "1m" {
                    return no(400, "invalid-request");
                }
                ok(self.candles(&seen.query, "INDEX"))
            }
            ("GET", ["holdings"]) => {
                let item = |(symbol, (quantity, average)): (&String, &(Decimal, Decimal))| {
                    let price = self.prices[symbol];
                    let (value, cost) = (quantity * price, quantity * average);
                    json!({"symbol": symbol, "name": format!("{symbol} Inc."),
                        "marketCountry": if Self::is_us(symbol) { "US" } else { "KR" },
                        "currency": Self::currency(symbol), "quantity": quantity.to_string(),
                        "lastPrice": price.to_string(),
                        "averagePurchasePrice": average.to_string(),
                        "marketValue": {"amount": value.to_string()},
                        "profitLoss": {"amount": (value - cost).to_string(), "rate": "0.1"},
                        "dailyProfitLoss": {"amount": "0", "rate": "0"}})
                };
                let mine = self.holdings.iter().filter(|_| account == ACCOUNT);
                let items: Vec<Value> = mine.map(item).collect();
                ok(
                    json!({"marketValue": {"amount": {"krw": "1400000", "usd": "2100"}},
                    "profitLoss": {"amount": {"krw": "200000", "usd": "525"}},
                    "dailyProfitLoss": {"amount": {"krw": "0", "usd": "0"}}, "items": items}),
                )
            }
            ("GET", ["buying-power"]) => {
                let is_usd = query("currency") == "USD";
                let cash = if is_usd { self.cash.1 } else { self.cash.0 };
                ok(json!({"currency": query("currency"), "cashBuyingPower": cash.to_string()}))
            }
            ("GET", ["transactions"]) => {
                assert_eq!(query("transactionTypes"), "DIVIDEND");
                let all = self.dividends.iter().filter(|_| account == ACCOUNT);
                let all: Vec<Value> = all.cloned().collect();
                ok(paged("transactions", &all, &query("cursor"), self.page))
            }
            ("GET", ["sellable-quantity"]) => {
                let held = self.holdings.get(&query("symbol")).map(|h| h.0);
                ok(json!({"sellableQuantity": held.unwrap_or_default().to_string()}))
            }
            ("GET", ["commissions"]) => ok(json!([
                {"marketCountry": "KR", "commissionRate": "0.00015", "startDate": null},
                {"marketCountry": "US", "commissionRate": "0.001", "startDate": null}])),
            ("GET", ["orders"]) => {
                let is_open = query("status") == "OPEN";
                let from = query("from").parse().unwrap_or(NaiveDate::MIN);
                let orders = self.orders.iter().rev().filter(|o| o.account == account);
                let orders = orders.filter(|o| !self.hidden.contains(&o.id));
                let orders: Vec<Value> = orders
                    .filter(|o| Self::open(&o.status) == is_open && o.at.date_naive() >= from)
                    .map(|o| self.placed(o))
                    .collect();
                let size = if is_open { orders.len() } else { self.page };
                ok(paged("orders", &orders, &query("cursor"), size))
            }
            ("GET", ["orders", id]) => {
                let mut mine = self.orders.iter().filter(|o| o.account == account);
                match mine.find(|o| o.id == *id) {
                    Some(order) => ok(self.placed(order)),
                    None => no(404, "order-not-found"),
                }
            }
            ("POST", ["orders"]) => {
                if let Some(why) = schema::trouble("OrderCreateRequest", &seen.body) {
                    return no(400, &why);
                }
                let client = seen.body.text("clientOrderId").map(str::to_owned);
                let mut known = self.orders.iter();
                let known =
                    known.find(|o| o.client == client && client.is_some() && now - o.at < MEMORY);
                if let Some(known) = known {
                    if known.body != seen.body {
                        return no(422, "idempotency-key-conflict");
                    }
                    return ok(json!({"orderId": known.id, "clientOrderId": client}));
                }
                let id = self.id("order");
                self.orders.push(Order {
                    id: id.clone(),
                    account,
                    client: client.clone(),
                    body: seen.body.clone(),
                    status: "PENDING".into(),
                    filled: dec!(0),
                    average: None,
                    at: now,
                    leaving: None,
                });
                ok(json!({"orderId": id, "clientOrderId": client}))
            }
            ("POST", ["orders", id, "cancel"]) => {
                let new = self.id("cancel");
                let mut mine = self.orders.iter_mut().filter(|o| o.account == account);
                match mine.find(|o| o.id == *id) {
                    Some(order) if order.status == "FILLED" => no(409, "already-filled"),
                    Some(order) if order.status == "CANCELED" => no(409, "already-canceled"),
                    Some(order) if order.status == "PENDING_CANCEL" => {
                        no(409, "already-processing")
                    }
                    Some(order) => {
                        // That it was asked for doesn't say that it is canceled.
                        order.status = "PENDING_CANCEL".into();
                        order.leaving = Some(Instant::now());
                        ok(json!({"orderId": new}))
                    }
                    None => no(404, "order-not-found"),
                }
            }
            ("GET", ["conditional-orders"]) => {
                let is_open = query("status") == "OPEN";
                let over = |v: &&Value| {
                    matches!(v.text("status"), Some("COMPLETED" | "EXPIRED")) != is_open
                };
                let all = self.conditionals.iter().filter(over);
                let all = all.filter(|c| is_in(c, account));
                let all = all.filter(|c| self.is_listed(c, "conditionalOrderId"));
                let all: Vec<Value> = all.map(shown).collect();
                ok(paged(
                    "conditionalOrders",
                    &all,
                    &query("cursor"),
                    self.page,
                ))
            }
            ("GET", ["conditional-orders", id]) => {
                let mut all = self.conditionals.iter().filter(|c| is_in(c, account));
                // A canceled one is as if it had never been there.
                match all.find(|c| c["conditionalOrderId"] == *id) {
                    Some(found) => ok(shown(found)),
                    None => no(404, "conditional-order-not-found"),
                }
            }
            ("POST", ["conditional-orders"]) => {
                let b = &seen.body;
                if let Some(why) = schema::trouble("ConditionalOrderCreateRequest", b) {
                    return no(400, &why);
                }
                let key = &b["clientOrderId"];
                let mut known = self.conditionals.iter();
                if let Some(known) = known.find(|c| self.is_known(key, c)) {
                    return ok(json!({"conditionalOrderId": known["conditionalOrderId"]}));
                }
                let is_twin = |c: &Value| {
                    let is_same = c["type"] == "OCO" && c["symbol"] == b["symbol"];
                    is_same && c["status"] == "WATCHING" && is_in(c, account)
                };
                if b["type"] == "OCO" && self.conditionals.iter().any(is_twin) {
                    return no(409, "duplicate-conditional-order");
                }
                let id = self.id("conditional");
                let leg = |leg: &Value| {
                    if leg.is_null() {
                        return Value::Null;
                    }
                    json!({"type": "STOP", "status": "WATCHING", "orderSide": leg["orderSide"],
                        "triggerPrice": leg["triggerPrice"], "orderPrice": leg["orderPrice"],
                        "targetProfitRate": null, "triggeredOrderId": null})
                };
                self.conditionals.push(json!({"key": key, "account": account,
                    "conditionalOrderId": id,
                    "type": b["type"], "status": "WATCHING", "symbol": b["symbol"],
                    "market": if Self::is_us(b.text("symbol").unwrap_or("A")) { "US" } else { "KR" },
                    "quantity": b["quantity"], "orderType": b["orderType"],
                    "expireDate": b["expireDate"], "first": leg(&b["first"]),
                    "second": leg(&b["second"]), "createdAt": now.to_rfc3339()}));
                ok(json!({"conditionalOrderId": id, "clientOrderId": key}))
            }
            ("DELETE", ["conditional-orders", id]) => {
                let mut all = self.conditionals.iter();
                let is_it = |c: &Value| c["conditionalOrderId"] == *id && is_in(c, account);
                let Some(found) = all.position(is_it) else {
                    return no(404, "conditional-order-not-found");
                };
                let is_waiting = ["WATCHING", "PAUSED"].map(Value::from);
                let is_waiting = is_waiting.contains(&self.conditionals[found]["status"]);
                if !is_waiting && !self.is_lenient {
                    return no(409, "already-processing");
                }
                self.conditionals.remove(found);
                (204, Value::Null)
            }
            ("GET", ["strategies"]) => {
                let is_open = query("status") == "OPEN";
                let wanted =
                    |s: &&Value| matches!(s.text("status"), Some("ACTIVE" | "PAUSED")) == is_open;
                let all = self.strategies.iter().filter(wanted);
                let all = all.filter(|s| is_in(s, account));
                let all = all.filter(|s| self.is_listed(s, "strategyId"));
                // What they do is only on their own page.
                let brief = |mut s: Value| {
                    s.as_object_mut().unwrap().remove("tradingRules");
                    s
                };
                let all: Vec<Value> = all.map(|s| brief(shown(s))).collect();
                ok(paged("strategies", &all, &query("cursor"), self.page))
            }
            ("GET", ["strategies", id]) => {
                let mut mine = self.strategies.iter().filter(|s| is_in(s, account));
                match mine.find(|s| s["strategyId"] == *id) {
                    Some(strategy) => ok(shown(strategy)),
                    None => no(404, "strategy-not-found"),
                }
            }
            ("GET", ["strategies", id, "runs"]) => {
                let mut others = self.strategies.iter().filter(|s| !is_in(s, account));
                if others.any(|s| s["strategyId"] == *id) {
                    return no(404, "strategy-not-found");
                }
                let runs = self.runs.get(*id).cloned().unwrap_or_default();
                ok(json!({"runs": runs, "nextCursor": null, "hasNext": false}))
            }
            ("POST", ["strategies"]) => {
                let b = seen.body.clone();
                if let Some(why) = schema::trouble("StrategyCreateRequest", &b) {
                    return no(400, &why);
                }
                let key = b["clientStrategyId"].clone();
                let mut known = self.strategies.iter();
                if let Some(known) = known.find(|s| self.is_known(&key, s)) {
                    return ok(json!({"strategyId": known["strategyId"]}));
                }
                let id = self.id("strategy");
                self.strategies.push(
                    json!({"key": key, "account": account, "strategyId": id, "name": b["name"],
                    "status": "ACTIVE", "baseMarket": b["baseMarket"], "endDate": b["endDate"],
                    "tradingRules": b["tradingRules"], "createdAt": now.to_rfc3339()}),
                );
                ok(json!({"strategyId": id, "clientStrategyId": key}))
            }
            ("DELETE", ["strategies", id]) => {
                let orders = self.runs.get(*id).and_then(|runs| runs.first());
                let orders = orders.map_or(&[][..], |run| run.list("orders"));
                if orders.iter().any(|o| o["status"] == "ORDERING") {
                    return no(409, "already-processing");
                }
                let mut mine = self.strategies.iter_mut().filter(|s| is_in(s, account));
                match mine.find(|s| s["strategyId"] == *id) {
                    Some(strategy)
                        if matches!(strategy.text("status"), Some("ACTIVE" | "PAUSED")) =>
                    {
                        strategy["status"] = json!("DELETED");
                        (204, Value::Null)
                    }
                    Some(_) => no(422, "modify-restricted"),
                    None => no(404, "strategy-not-found"),
                }
            }
            _ => no(404, "edge-blocked"),
        }
    }
}

/// Whether a rule belongs to this account.
fn is_in(v: &Value, account: i64) -> bool {
    v["account"].as_i64().unwrap_or(ACCOUNT) == account
}

/// Without what only this server knows, and without parts that there aren't.
fn shown(v: &Value) -> Value {
    let all = v.as_object().unwrap().iter();
    let all = all.filter(|(key, value)| match key.as_str() {
        "key" | "account" => false,
        "second" => !value.is_null(),
        _ => true,
    });
    Value::Object(all.map(|(k, v)| (k.clone(), v.clone())).collect())
}

pub fn time(text: &str) -> Time {
    DateTime::parse_from_rfc3339(text)
        .unwrap()
        .with_timezone(&seoul())
}

/// One page of a list. The cursor is the place of its first item.
fn paged(key: &str, all: &[Value], cursor: &str, size: usize) -> Value {
    let start: usize = cursor.parse().unwrap_or(0);
    let end = all.len().min(start + size);
    let next = (end < all.len()).then(|| end.to_string());
    json!({key: all[start..end], "nextCursor": next, "hasNext": next.is_some()})
}

/// A socket of a client and what it has subscribed to.
struct Listener {
    id: u64,
    topics: HashSet<String>,
    out: std::sync::mpsc::Sender<Value>,
}

struct Shared {
    world: Mutex<World>,
    listeners: Mutex<Vec<Listener>>,
    declared: Mutex<Vec<Value>>,
    connections: Mutex<Vec<TcpStream>>,
    /// The socket refuses to connect.
    is_deaf: AtomicBool,
    is_over: AtomicBool,
}

pub struct Server {
    pub addresses: Addresses,
    shared: Arc<Shared>,
}

fn whole<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn world(&self) -> MutexGuard<'_, World> {
        let mut world = whole(&self.world);
        world.catch_up();
        world
    }
}

impl Server {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = Arc::new(Shared {
            world: Mutex::new(World::new()),
            listeners: Mutex::default(),
            declared: Mutex::default(),
            connections: Mutex::default(),
            is_deaf: AtomicBool::new(false),
            is_over: AtomicBool::new(false),
        });
        let all = shared.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if all.is_over.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(stream) = stream else { continue };
                whole(&all.connections).push(stream.try_clone().unwrap());
                let all = all.clone();
                std::thread::spawn(move || serve(&all, stream));
            }
        });
        Self {
            addresses: Addresses {
                api: format!("http://127.0.0.1:{port}"),
                socket: format!("ws://127.0.0.1:{port}/ws/v1"),
            },
            shared,
        }
    }

    pub fn world(&self) -> MutexGuard<'_, World> {
        self.shared.world()
    }

    /// Until something has happened at the server.
    #[track_caller]
    pub fn wait(&self, what: &str, is_done: impl Fn(&World) -> bool) {
        let start = Instant::now();
        while !is_done(&self.world()) {
            assert!(start.elapsed() < Duration::from_secs(10), "{what}");
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    /// Sends a message to all sockets that subscribed to the topic.
    pub fn publish(&self, topic: &str, data: Value) {
        let message = json!({"type": "message", "topic": topic, "data": data});
        for listener in whole(&self.shared.listeners).iter() {
            if listener.topics.contains(topic) {
                let _ = listener.out.send(message.clone());
            }
        }
    }

    pub fn is_heard(&self, topic: &str) -> bool {
        let listeners = whole(&self.shared.listeners);
        listeners.iter().any(|l| l.topics.contains(topic))
    }

    /// Every list of subscriptions that arrived.
    pub fn declared(&self) -> Vec<Value> {
        whole(&self.shared.declared).clone()
    }

    pub fn set_deaf(&self, is_deaf: bool) {
        self.shared.is_deaf.store(is_deaf, Ordering::Relaxed);
    }

    /// Cuts all connections, as a lost network does.
    pub fn cut(&self) {
        for stream in whole(&self.shared.connections).drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
        whole(&self.shared.listeners).clear();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.is_over.store(true, Ordering::Relaxed);
        self.cut();
        let address = self.addresses.api.trim_start_matches("http://");
        let _ = TcpStream::connect(address);
    }
}

fn serve(shared: &Shared, stream: TcpStream) {
    let mut start = [0; 8];
    if matches!(stream.peek(&mut start), Ok(n) if start[..n].starts_with(b"GET /ws/")) {
        return listen(shared, stream);
    }
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    while let Some(request) = receive(&mut reader) {
        if !respond(shared, &stream, request) {
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
    }
}

/// The request and its token.
fn receive(reader: &mut BufReader<TcpStream>) -> Option<(Seen, Option<String>, String)> {
    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut words = line.split_whitespace();
    let (method, target) = (words.next()?.to_owned(), words.next()?.to_owned());
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim_end().split_once(':') else {
            break;
        };
        headers.insert(name.to_lowercase(), value.trim().to_owned());
    }
    let size = headers.get("content-length");
    let mut body = vec![0; size.map_or(0, |s| s.parse().unwrap())];
    reader.read_exact(&mut body).ok()?;
    let body = String::from_utf8(body).unwrap();
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let query = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (key.to_owned(), decoded(value)))
        .collect();
    let token = headers.get("authorization");
    let token = token
        .and_then(|t| t.strip_prefix("Bearer "))
        .map(str::to_owned);
    let agent = &headers["user-agent"];
    assert!(agent.starts_with("ValueScope/"), "{agent}");
    let seen = Seen {
        method,
        path: path.into(),
        query,
        account: headers.get("x-tossinvest-account").cloned(),
        body: serde_json::from_str(&body).unwrap_or_default(),
        at: Instant::now(),
    };
    Some((seen, token, body))
}

fn decoded(text: &str) -> String {
    let (mut out, mut rest) = (Vec::new(), text.as_bytes());
    while let [first, after @ ..] = rest {
        rest = after;
        match first {
            b'%' => {
                let code = std::str::from_utf8(&after[..2]).unwrap();
                out.push(u8::from_str_radix(code, 16).unwrap());
                rest = &after[2..];
            }
            b'+' => out.push(b' '),
            other => out.push(*other),
        }
    }
    String::from_utf8(out).unwrap()
}

/// Whether the connection goes on.
fn respond(
    shared: &Shared,
    mut stream: &TcpStream,
    (seen, token, form): (Seen, Option<String>, String),
) -> bool {
    let mut world = shared.world();
    world.seen.push(seen.clone());
    let act = world.act(&seen.method, &seen.path);
    let mut extra = String::new();
    let (status, body) = match &act {
        Some(Act::Say(status, body)) => (*status, body.to_string()),
        Some(Act::Page(status)) => (*status, "<html><body>Bad gateway</body></html>".into()),
        Some(Act::HangUp) => return false,
        Some(Act::Busy(after)) => {
            extra = format!("Retry-After: {after}\r\nX-RateLimit-Remaining: 0\r\n");
            (429, refusal("rate-limit-exceeded").to_string())
        }
        _ => {
            if let Some(Act::Wait(time)) = act {
                drop(world);
                std::thread::sleep(time);
                world = shared.world();
            }
            if let Some(Act::Revoke) = act {
                world.token = Some("someone-elses".into());
            }
            let (status, body) = if seen.path == "/oauth2/token" {
                issue(&mut world, &form)
            } else if token.is_none() {
                (401, refusal("edge-blocked"))
            } else if token != world.token {
                (401, refusal("token-revoked"))
            } else {
                world.answer(&seen)
            };
            match act {
                Some(Act::DoAndHangUp) => return false,
                Some(Act::DoAndPage(status)) => (status, "<html>Gateway timeout</html>".into()),
                Some(Act::Late(gate)) => {
                    drop(world);
                    while !gate.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    world = whole(&shared.world);
                    (status, body.to_string())
                }
                _ => (status, body.to_string()),
            }
        }
    };
    let date = world.now().to_utc().format("%a, %d %b %Y %H:%M:%S GMT");
    let limit = match seen.method.as_str() {
        "DELETE" => world.deletions,
        _ => 1000,
    };
    drop(world);
    let body = if status == 204 { String::new() } else { body };
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nDate: {date}\r\n\
         X-RateLimit-Limit: {limit}\r\n{extra}Content-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(format!("{head}{body}").as_bytes()).is_ok()
}

fn issue(world: &mut World, form: &str) -> (u16, Value) {
    let form: HashMap<&str, String> = form
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (key, decoded(value)))
        .collect();
    assert_eq!(form["grant_type"], "client_credentials");
    if form["client_id"] != ID || form["client_secret"] != SECRET {
        return (
            401,
            json!({"error": "invalid_client",
            "error_description": "Client authentication failed."}),
        );
    }
    world.issued += 1;
    let token = format!("token-{}", world.issued);
    world.token = Some(token.clone());
    (
        200,
        json!({"access_token": token, "token_type": "Bearer", "expires_in": 86400}),
    )
}

#[allow(clippy::result_large_err)]
fn listen(shared: &Shared, stream: TcpStream) {
    let wire = stream.try_clone().unwrap();
    let check = |request: &Request, response: Response| {
        let token = request.headers().get("authorization");
        let token = token.and_then(|t| t.to_str().ok()?.strip_prefix("Bearer "));
        let refused = |status: u16| {
            let mut response = ErrorResponse::new(None);
            *response.status_mut() = status.try_into().unwrap();
            Err(response)
        };
        if shared.is_deaf.load(Ordering::Relaxed) {
            return refused(503);
        }
        if token != whole(&shared.world).token.as_deref() {
            return refused(401);
        }
        Ok(response)
    };
    let Ok(mut socket) = tungstenite::accept_hdr(stream, check) else {
        return;
    };
    let _ = wire.set_read_timeout(Some(Duration::from_millis(5)));
    let (out, inbox) = std::sync::mpsc::channel();
    let id = crate::client::random();
    whole(&shared.listeners).push(Listener {
        id,
        topics: HashSet::new(),
        out,
    });
    let say = |socket: &mut WebSocket<TcpStream>, value: Value| {
        socket.send(Message::text(value.to_string())).is_ok()
    };
    loop {
        for message in inbox.try_iter() {
            if !say(&mut socket, message) {
                return;
            }
        }
        match socket.read() {
            Ok(Message::Text(text)) if text.as_str() == "PING" => {
                say(&mut socket, json!({"type": "pong"}));
            }
            Ok(Message::Text(text)) => {
                let list: Value = serde_json::from_str(&text).unwrap();
                whole(&shared.declared).push(list.clone());
                let mut topics = HashSet::new();
                for item in list.as_array().unwrap() {
                    let kind = item.text("type").unwrap_or_default();
                    for code in item.list("codes") {
                        topics.insert(format!("{kind}:{}", code.as_str().unwrap()));
                    }
                }
                let all: Vec<&String> = topics.iter().collect();
                let answer = json!({"type": "subscriptions", "id": list[0]["id"],
                    "subscribed": all, "rejected": []});
                let mut listeners = whole(&shared.listeners);
                if let Some(listener) = listeners.iter_mut().find(|l| l.id == id) {
                    listener.topics = topics;
                }
                drop(listeners);
                say(&mut socket, answer);
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => return,
        }
    }
}
