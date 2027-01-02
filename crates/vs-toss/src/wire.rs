//! Reads the answers of the API. Anything can be missing, be of an unknown kind or come as
//! a number instead of text, so nothing here fails: what can't be read is left out.

use chrono::{DateTime, FixedOffset, NaiveDate};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use vs_core::{
    Account, Candle, Country, Currency, DayPart, Filing, FilingKind, Flow, Holding, Level, Money,
    OrderBook, OrderPrice, OrderSize, OrderState, Origin, Phrase, Portfolio, Received, Side, Stock,
    Symbol, Time, TradeMode, is_english, phrase, tr, trf,
};

use crate::hours::trading_date;
use crate::names;

/// Korean time.
pub fn seoul() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).expect("a valid offset")
}

/// `70,100` or `185.5`.
pub fn grouped(value: Decimal) -> String {
    let text = value.normalize().abs().to_string();
    let (whole, part) = match text.split_once('.') {
        Some((whole, part)) => (whole, Some(part)),
        None => (text.as_str(), None),
    };
    let mut out = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    if let Some(part) = part {
        out.push('.');
        out.push_str(part);
    }
    if value.is_sign_negative() && !value.is_zero() {
        out.insert(0, '-');
    }
    out
}

/// `70,100원` or `$185.50`.
pub fn money(value: Decimal, currency: Currency) -> String {
    match currency {
        Currency::Krw if is_english() => {
            let rounded = value.round();
            let sign = if rounded.is_sign_negative() && !rounded.is_zero() {
                "-"
            } else {
                ""
            };
            format!("{sign}₩{}", grouped(rounded.abs()))
        }
        Currency::Krw => format!("{}원", grouped(value.round())),
        Currency::Usd => {
            let rounded = if value.abs() < Decimal::ONE {
                value.round_dp(4)
            } else {
                value.round_dp(2)
            };
            let mut text = grouped(rounded.abs());
            let places = text.split_once('.').map_or(0, |(_, part)| part.len());
            if places < 2 {
                text.push_str([".00", "0"][places.min(1)]);
            }
            let sign = if value.is_sign_negative() && !rounded.is_zero() {
                "-"
            } else {
                ""
            };
            format!("{sign}${text}")
        }
    }
}

/// `3주`, `1 share`, `3 shares`.
pub fn shares(count: Decimal) -> String {
    let number = grouped(count);
    match count == Decimal::ONE {
        true => trf!("{number}주", "{number} share"),
        false => trf!("{number}주", "{number} shares"),
    }
}

/// `1 order`, `2 orders`. For English texts only, as Korean has a word for each kind of thing.
pub fn counted(count: usize, what: &str) -> String {
    match count {
        1 => format!("1 {what}"),
        _ => format!("{count} {what}s"),
    }
}

/// `1월 2일`, `Jan 2`.
pub fn month_day(day: NaiveDate) -> String {
    day.format(tr!("%-m월 %-d일", "%b %-d")).to_string()
}

/// `1월 2일 09:00`, `Jan 2 09:00`.
pub fn clock(at: Time) -> String {
    at.with_timezone(&seoul())
        .format(tr!("%-m월 %-d일 %H:%M", "%b %-d %H:%M"))
        .to_string()
}

/// From text as the API sends it, or from a number.
pub fn number(value: &Value) -> Option<Decimal> {
    let parse = |text: &str| {
        let text = text.trim();
        let plain = text.parse().ok();
        plain.or_else(|| Decimal::from_scientific(text).ok())
    };
    match value {
        Value::String(text) => parse(text),
        Value::Number(number) => parse(&number.to_string()),
        _ => None,
    }
}

/// What to read from an object. A missing field and `null` are the same.
pub trait Fields {
    fn field(&self, key: &str) -> Option<&Value>;
    /// Not if it is empty.
    fn text(&self, key: &str) -> Option<&str>;
    fn number(&self, key: &str) -> Option<Decimal>;
    fn time(&self, key: &str) -> Option<Time>;
    fn date(&self, key: &str) -> Option<NaiveDate>;
    fn flag(&self, key: &str) -> Option<bool>;
    fn list(&self, key: &str) -> &[Value];
}

impl Fields for Value {
    fn field(&self, key: &str) -> Option<&Value> {
        self.get(key).filter(|v| !v.is_null())
    }

    fn text(&self, key: &str) -> Option<&str> {
        let text = self.field(key)?.as_str()?.trim();
        (!text.is_empty()).then_some(text)
    }

    fn number(&self, key: &str) -> Option<Decimal> {
        number(self.field(key)?)
    }

    fn time(&self, key: &str) -> Option<Time> {
        let time = DateTime::parse_from_rfc3339(self.text(key)?).ok()?;
        Some(time.with_timezone(&seoul()))
    }

    fn date(&self, key: &str) -> Option<NaiveDate> {
        self.text(key)?.get(..10)?.parse().ok()
    }

    fn flag(&self, key: &str) -> Option<bool> {
        self.field(key)?.as_bool()
    }

    fn list(&self, key: &str) -> &[Value] {
        self.field(key)
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }
}

fn items(result: &Value) -> &[Value] {
    result.as_array().map_or(&[], Vec::as_slice)
}

fn symbol(value: &Value) -> Option<Symbol> {
    value.text("symbol").map(Symbol::new)
}

fn currency(value: &Value) -> Option<Currency> {
    match value.text("currency")? {
        "KRW" => Some(Currency::Krw),
        "USD" => Some(Currency::Usd),
        _ => None,
    }
}

pub fn side(text: &str) -> Option<Side> {
    match text {
        "BUY" => Some(Side::Buy),
        "SELL" => Some(Side::Sell),
        _ => None,
    }
}

pub fn side_name(side: Side) -> &'static str {
    match side {
        Side::Buy => "BUY",
        Side::Sell => "SELL",
    }
}

/// The usual kind of account.
pub const BROKERAGE: Phrase = phrase("종합매매", "Brokerage");

/// For the screen.
pub fn side_word(side: Side) -> &'static str {
    match side {
        Side::Buy => tr!("매수", "buy"),
        Side::Sell => tr!("매도", "sell"),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Price {
    pub symbol: Symbol,
    pub price: Decimal,
    pub at: Option<Time>,
}

pub fn prices(result: &Value) -> Vec<Price> {
    let read = |v: &Value| {
        Some(Price {
            symbol: symbol(v)?,
            price: v.number("lastPrice").filter(|p| *p > Decimal::ZERO)?,
            at: v.time("timestamp"),
        })
    };
    items(result).iter().filter_map(read).collect()
}

pub fn book(result: &Value, symbol: &Symbol) -> OrderBook {
    let levels = |key| {
        let read = |v: &Value| {
            Some(Level {
                price: v.number("price").filter(|p| *p > Decimal::ZERO)?,
                volume: v.number("volume").filter(|v| *v > Decimal::ZERO)?,
            })
        };
        result.list(key).iter().filter_map(read).collect::<Vec<_>>()
    };
    // The examples and the schema of the API don't agree on the order of asks.
    let (mut asks, mut bids) = (levels("asks"), levels("bids"));
    asks.sort_by_key(|l| l.price);
    bids.sort_by_key(|l| std::cmp::Reverse(l.price));
    OrderBook {
        symbol: symbol.clone(),
        asks,
        bids,
        at: result.time("timestamp"),
        origin: Origin::Live,
    }
}

/// Oldest first, as the app wants them. The API sends the newest first.
pub fn candles(result: &Value) -> Vec<Candle> {
    let read = |v: &Value| {
        let close = v.number("closePrice")?;
        Some(Candle {
            at: v.time("timestamp")?,
            open: v.number("openPrice").unwrap_or(close),
            high: v.number("highPrice").unwrap_or(close),
            low: v.number("lowPrice").unwrap_or(close),
            close,
            volume: v.number("volume").unwrap_or_default(),
        })
    };
    let mut candles: Vec<Candle> = result.list("candles").iter().filter_map(read).collect();
    candles.sort_by_key(|c| c.at);
    candles.dedup_by_key(|c| c.at);
    candles
}

/// The highest and the lowest price allowed today.
pub fn price_limits(result: &Value) -> (Option<Decimal>, Option<Decimal>) {
    (
        result.number("upperLimitPrice"),
        result.number("lowerLimitPrice"),
    )
}

fn is_fund(kind: Option<&str>) -> bool {
    matches!(kind, Some("ETF" | "FOREIGN_ETF" | "ETN"))
}

/// A stock with what matters for orders. Its name is the one that the broker uses, and
/// [`Self::called`] has the one to show.
#[derive(Clone, Debug, PartialEq)]
pub struct Listing {
    pub stock: Stock,
    pub english: Option<String>,
    /// Trading is suspended on all exchanges.
    pub is_halted: bool,
    pub is_delisted: bool,
}

impl Listing {
    pub fn called(&self) -> Stock {
        names::called(&self.stock, self.english.as_deref())
    }
}

pub fn listings(result: &Value) -> Vec<Listing> {
    let read = |v: &Value| {
        let symbol = symbol(v)?;
        let korean = v.field("koreanMarketDetail");
        let is = |key| korean.and_then(|k| k.flag(key));
        Some(Listing {
            stock: Stock {
                name: v
                    .text("name")
                    .or(v.text("englishName"))
                    .unwrap_or(symbol.as_str())
                    .into(),
                market: v.text("market").unwrap_or_default().into(),
                currency: currency(v).unwrap_or(symbol.country().currency()),
                shares_outstanding: v.number("sharesOutstanding").filter(|n| !n.is_zero()),
                is_etf: is_fund(v.text("securityType")),
                symbol,
            },
            english: v.text("englishName").map(Into::into),
            is_halted: is("krxTradingSuspended") == Some(true)
                && is("nxtTradingSuspended") != Some(false),
            is_delisted: v.text("status") == Some("DELISTED"),
        })
    };
    items(result).iter().filter_map(read).collect()
}

/// What kind of stock it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Common,
    /// Stands for shares of a company from abroad.
    Depositary,
    /// Preferred shares, warrants and funds, which say nothing about what a company is worth.
    Other,
}

/// Symbol, name, whether it is a fund, and its kind, of all stocks of a market.
pub fn listed(result: &Value) -> Vec<(Symbol, String, bool, Kind)> {
    let read = |v: &Value| {
        let kind = v.text("securityType");
        let of = match kind {
            _ if v.flag("isCommonShare") == Some(false) => Kind::Other,
            Some("DEPOSITARY_RECEIPT") => Kind::Depositary,
            Some("STOCK" | "FOREIGN_STOCK" | "REIT") => Kind::Common,
            _ => Kind::Other,
        };
        Some((symbol(v)?, v.text("name")?.to_owned(), is_fund(kind), of))
    };
    items(result).iter().filter_map(read).collect()
}

/// What the broker warns about before buying. Some of it stands for years.
pub fn notices(result: &Value, symbol: &Symbol, today: NaiveDate) -> Vec<Filing> {
    let read = |v: &Value| {
        let kind = v.text("warningType")?;
        let (title, is_critical) = match kind {
            "LIQUIDATION_TRADING" => (tr!("정리매매 종목", "Liquidation trading"), true),
            "OVERHEATED" => (tr!("단기과열 종목 지정", "Designated as overheated"), true),
            "INVESTMENT_WARNING" => (
                tr!("투자경고 종목 지정", "Designated for investment warning"),
                true,
            ),
            "INVESTMENT_RISK" => (
                tr!("투자위험 종목 지정", "Designated for investment risk"),
                true,
            ),
            "VI_STATIC" => (
                tr!(
                    "정적 변동성 완화장치 발동",
                    "Static volatility interruption triggered"
                ),
                false,
            ),
            "VI_DYNAMIC" => (
                tr!(
                    "동적 변동성 완화장치 발동",
                    "Dynamic volatility interruption triggered"
                ),
                false,
            ),
            "VI_STATIC_AND_DYNAMIC" => (
                tr!(
                    "정적·동적 변동성 완화장치 발동",
                    "Static and dynamic volatility interruption triggered"
                ),
                false,
            ),
            "STOCK_WARRANTS" => (tr!("신주인수권증권", "Stock warrant certificate"), false),
            other => (other, false),
        };
        let start = v.date("startDate");
        let mut title = title.to_owned();
        if let Some(end) = v.date("endDate") {
            let end = month_day(end);
            title.push_str(&trf!(" ({end}까지)", " (until {end})"));
        }
        let exchange = v.text("exchange");
        Some(Filing {
            id: format!(
                "toss-{symbol}-{kind}-{}-{}",
                exchange.unwrap_or_default(),
                start.map(|d| d.to_string()).unwrap_or_default()
            ),
            symbol: symbol.clone(),
            title,
            kind: FilingKind::Notice,
            date: start.unwrap_or(today),
            source: tr!("토스증권", "Toss Securities").into(),
            submitter: exchange.map(Into::into),
            form: None,
            url: None,
            is_critical,
            origin: Origin::Live,
        })
    };
    let mut notices: Vec<Filing> = items(result).iter().filter_map(read).collect();
    notices.sort_by_key(|f| std::cmp::Reverse(f.date));
    notices.dedup_by(|a, b| a.id == b.id);
    notices
}

/// Newest first.
pub fn flows(result: &Value) -> Vec<Flow> {
    let read = |v: &Value| {
        let net = |who| v.field(who).and_then(|who| who.number("netBuyVolume"));
        Some(Flow {
            date: v.date("date")?,
            individual: net("individual"),
            foreigner: net("foreigner"),
            institution: net("institution"),
        })
    };
    result.list("records").iter().filter_map(read).collect()
}

/// A sector with the one that it belongs to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Branch {
    pub id: String,
    pub name: String,
    pub depth: u32,
    pub parent: Option<String>,
}

pub fn branches(result: &Value) -> Vec<Branch> {
    let read = |v: &Value| {
        Some(Branch {
            id: v.text("sectorId")?.into(),
            name: v.text("name")?.into(),
            depth: v.field("depth")?.as_u64()? as u32,
            parent: v.text("parentSectorId").map(str::to_owned),
        })
    };
    let mut all: Vec<Branch> = result.list("sectors").iter().filter_map(read).collect();
    all.sort_by_key(|b| b.depth);
    all
}

pub fn members(result: &Value) -> Vec<Symbol> {
    let all = result.list("stocks").iter();
    all.filter_map(|v| Some(Symbol::new(v.text("symbol")?)))
        .collect()
}

/// One number of each day, newest first.
fn parts(result: &Value, read: impl Fn(&Value) -> Option<Decimal>) -> Vec<DayPart> {
    let part = |v: &Value| Some((v.date("date")?, read(v)?.to_f64()?));
    result.list("records").iter().filter_map(part).collect()
}

pub fn sold_short(result: &Value) -> Vec<DayPart> {
    parts(result, |v| v.number("shortSellingAmountRate"))
}

pub fn on_credit(result: &Value) -> Vec<DayPart> {
    parts(result, |v| v.field("marginLoan")?.number("balanceRate"))
}

/// Nothing without knowing how many shares there are.
pub fn lent(result: &Value, shares: Option<Decimal>) -> Vec<DayPart> {
    parts(result, |v| {
        v.number("balanceQuantity")?
            .checked_div(shares.filter(|s| *s > Decimal::ZERO)?)
    })
}

/// Won for a dollar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rate {
    /// What a dollar costs the user.
    pub buying: Decimal,
    /// Without the margin of the broker, for display.
    pub middle: Decimal,
    pub at: Option<Time>,
}

pub fn rate(result: &Value) -> Option<Rate> {
    let is_sane = |rate: &Decimal| *rate > Decimal::ZERO;
    let buying = result.number("rate").filter(is_sane);
    let middle = result.number("midRate").filter(is_sane);
    Some(Rate {
        buying: buying.or(middle)?,
        middle: middle.or(buying)?,
        at: result.time("validFrom"),
    })
}

/// Only the last digits of the number are kept.
pub fn accounts(result: &Value) -> Vec<Account> {
    let read = |v: &Value| {
        let id = v.field("accountSeq")?;
        let id = id.as_i64().or_else(|| id.as_str()?.parse().ok())?;
        let digits: Vec<char> = match v.field("accountNo") {
            Some(Value::String(text)) => text.chars().filter(char::is_ascii_digit).collect(),
            Some(Value::Number(number)) => number.to_string().chars().collect(),
            _ => Vec::new(),
        };
        // A number of four digits would be shown in full.
        let last: String = match digits.len() {
            8.. => digits[digits.len() - 4..].iter().collect(),
            _ => "····".into(),
        };
        let kind = match v.text("accountType") {
            Some("BROKERAGE") | None => BROKERAGE.get(),
            Some(other) => other,
        };
        Some(Account {
            id,
            label: format!("···· {last}"),
            kind: kind.into(),
        })
    };
    items(result).iter().filter_map(read).collect()
}

fn pair(value: Option<&Value>) -> Money {
    let of = |key| value.and_then(|v| v.number(key)).unwrap_or_default();
    Money {
        krw: of("krw"),
        usd: of("usd"),
    }
}

/// The real holdings. Profits are after fees and taxes, as the broker estimates them.
pub fn portfolio(
    result: &Value,
    cash: Option<Money>,
    usd_krw: Option<Decimal>,
    at: Time,
) -> Portfolio {
    let read = |v: &Value| {
        let symbol = symbol(v)?;
        let (value, profit) = (v.field("marketValue"), v.field("profitLoss"));
        let day = v.field("dailyProfitLoss");
        let quantity = v.number("quantity")?;
        let price = v.number("lastPrice").unwrap_or_default();
        let of = |part: Option<&Value>, keys: [&str; 2]| {
            let part = part?;
            part.number(keys[0]).or_else(|| part.number(keys[1]))
        };
        let value = of(value, ["amount", "amount"]);
        let value = value.unwrap_or_else(|| quantity.saturating_mul(price));
        let day_profit = of(day, ["amount", "amount"]).unwrap_or_default();
        Some(Holding {
            name: v.text("name").unwrap_or(symbol.as_str()).into(),
            country: match v.text("marketCountry") {
                Some("KR") => Country::Kr,
                Some("US") => Country::Us,
                _ => symbol.country(),
            },
            currency: currency(v).unwrap_or(symbol.country().currency()),
            quantity,
            average_price: v.number("averagePurchasePrice").unwrap_or_default(),
            price,
            value,
            profit: of(profit, ["amountAfterCost", "amount"]).unwrap_or_default(),
            profit_rate: of(profit, ["rateAfterCost", "rate"]).unwrap_or_default(),
            day_profit,
            // The rate that comes with it is one of what was paid for the shares, not of what
            // they were worth the day before.
            day_rate: day_profit
                .checked_div(value - day_profit)
                .unwrap_or_default(),
            symbol,
        })
    };
    let sums = |part: &str, keys: [&str; 2]| {
        let part = result.field(part);
        pair(part.and_then(|p| p.field(keys[0]).or_else(|| p.field(keys[1]))))
    };
    Portfolio {
        mode: TradeMode::Live,
        holdings: result.list("items").iter().filter_map(read).collect(),
        cash,
        value: sums("marketValue", ["amount", "amount"]),
        profit: sums("profitLoss", ["amountAfterCost", "amount"]),
        day_profit: sums("dailyProfitLoss", ["amount", "amount"]),
        usd_krw,
        at: Some(at),
        origin: Origin::Live,
    }
}

/// Share of the amount that the broker takes, for a country on a day.
pub fn commission(result: &Value, country: Country, today: NaiveDate) -> Option<Decimal> {
    let code = match country {
        Country::Kr => "KR",
        Country::Us => "US",
    };
    let valid = items(result).iter().filter(|v| {
        v.text("marketCountry") == Some(code)
            && v.date("startDate").is_none_or(|d| d <= today)
            && v.date("endDate").is_none_or(|d| d >= today)
    });
    // If several overlap, the dearest, so that nothing costs more than shown.
    valid.filter_map(|v| v.number("commissionRate")).max()
}

/// A place in a ranking.
#[derive(Clone, Debug, PartialEq)]
pub struct Ranked {
    pub rank: usize,
    pub symbol: Symbol,
    pub price: Option<Decimal>,
    pub base: Option<Decimal>,
    pub change_rate: Option<Decimal>,
    pub volume: Option<Decimal>,
    pub turnover: Option<Decimal>,
}

pub fn ranked(result: &Value) -> Vec<Ranked> {
    let read = |(i, v): (usize, &Value)| {
        let price = v.field("price");
        let of = |key| price.and_then(|p| p.number(key));
        Some(Ranked {
            rank: rank(v, i),
            symbol: symbol(v)?,
            price: of("lastPrice"),
            base: of("basePrice").filter(|b| *b > Decimal::ZERO),
            change_rate: of("changeRate"),
            volume: v.number("tradingVolume"),
            turnover: v.number("tradingAmount"),
        })
    };
    let all = result.list("rankings").iter().enumerate();
    all.filter_map(read).collect()
}

/// Whom `foreigner` or `institution` bought most of.
pub fn bought(result: &Value, who: &str) -> Vec<(usize, Symbol)> {
    let Some(part) = result.field(who) else {
        return Vec::new();
    };
    let all = part.list("netBuyRankings").iter().enumerate();
    all.filter_map(|(i, v)| Some((rank(v, i), symbol(v)?)))
        .collect()
}

fn rank(value: &Value, index: usize) -> usize {
    let rank = value.field("rank").and_then(Value::as_u64);
    rank.map_or(index + 1, |r| r as usize)
}

/// An order as the broker knows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub id: String,
    pub symbol: Symbol,
    pub side: Side,
    pub price: OrderPrice,
    pub size: OrderSize,
    pub currency: Currency,
    pub state: OrderState,
    pub filled: Decimal,
    pub average_fill: Option<Decimal>,
    pub filled_amount: Option<Decimal>,
    pub at: Time,
    /// The record of a refused cancellation or change. The order itself goes on.
    pub is_refused_change: bool,
}

/// Where an order was read. Its state alone doesn't tell whether a partly filled one is over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// The list of those that are open.
    Open,
    Closed,
    /// Its own page, at this moment.
    Page(Time),
}

pub fn placed(v: &Value, place: Place) -> Option<Placed> {
    let symbol = symbol(v)?;
    let at = v.time("orderedAt")?;
    let is_open = match place {
        Place::Open => true,
        Place::Closed => false,
        // Orders are for one day. Until that is over, what is left can still be filled.
        Place::Page(now) => {
            let day = |at| trading_date(symbol.country(), at);
            v.time("canceledAt").is_none() && day(at) == day(now)
        }
    };
    let status = v.text("status").unwrap_or_default();
    let state = match status {
        "PENDING" => OrderState::Pending,
        "PENDING_CANCEL" => OrderState::Canceling,
        "PENDING_REPLACE" => OrderState::Replacing,
        "PARTIAL_FILLED" if is_open => OrderState::Partial,
        "PARTIAL_FILLED" | "CANCELED" => OrderState::Canceled,
        "FILLED" => OrderState::Filled,
        "REJECTED" | "CANCEL_REJECTED" | "REPLACE_REJECTED" => OrderState::Rejected,
        "REPLACED" => OrderState::Replaced,
        _ if is_open => OrderState::Pending,
        _ => OrderState::Canceled,
    };
    let execution = v.field("execution");
    let of = |key| execution.and_then(|e| e.number(key));
    let price = v.number("price").filter(|p| *p > Decimal::ZERO);
    Some(Placed {
        id: v.text("orderId")?.into(),
        side: side(v.text("side")?)?,
        price: match (v.text("orderType"), price) {
            (Some("MARKET"), _) | (_, None) => OrderPrice::Market,
            (_, Some(price)) => OrderPrice::Limit(price),
        },
        size: match v.number("orderAmount") {
            Some(amount) => OrderSize::Amount(amount),
            None => OrderSize::Shares(v.number("quantity").unwrap_or_default()),
        },
        currency: currency(v).unwrap_or(symbol.country().currency()),
        state,
        filled: of("filledQuantity").unwrap_or_default(),
        average_fill: of("averageFilledPrice"),
        filled_amount: of("filledAmount"),
        at,
        is_refused_change: matches!(status, "CANCEL_REJECTED" | "REPLACE_REJECTED"),
        symbol,
    })
}

/// The orders of a page and where the next one starts.
pub fn orders(result: &Value, place: Place) -> (Vec<Placed>, Option<String>) {
    let orders = result.list("orders").iter();
    let orders = orders.filter_map(|v| placed(v, place)).collect();
    (orders, next_page(result))
}

pub fn next_page(result: &Value) -> Option<String> {
    if result.flag("hasNext") == Some(false) {
        return None;
    }
    result.text("nextCursor").map(Into::into)
}

/// Dividends among the transactions of an account. One that was taken back stands there instead
/// of the first one, so both are as if they had never been.
pub fn received(result: &Value) -> Vec<Received> {
    let read = |v: &Value| {
        let is_one =
            v.text("transactionType") == Some("DIVIDEND") && v.flag("isCancellation") != Some(true);
        let tax = v.number("tax").unwrap_or_default();
        let (amount, net) = (v.number("amount"), v.number("netAmount"));
        let net = net.or_else(|| amount?.checked_sub(tax))?;
        is_one.then_some(Received {
            symbol: symbol(v),
            day: v.date("settlementDate")?,
            currency: currency(v)?,
            amount: amount.unwrap_or(net),
            tax,
            net,
            usd_krw: v
                .number("exchangeRate")
                .filter(|rate| *rate > Decimal::ZERO),
        })
    };
    let all = result.list("transactions").iter();
    all.filter_map(read).collect()
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;
    use serde_json::json;

    use super::*;
    use crate::hours::tests::at;

    #[test]
    fn amounts_read_like_amounts() {
        assert_eq!(money(dec!(1234567), Currency::Krw), "1,234,567원");
        assert_eq!(money(dec!(-900.4), Currency::Krw), "-900원");
        assert_eq!(money(dec!(1185.5), Currency::Usd), "$1,185.50");
        assert_eq!(money(dec!(0.1234), Currency::Usd), "$0.1234");
        assert_eq!(money(dec!(-2), Currency::Usd), "-$2.00");
        assert_eq!(grouped(dec!(100.10)), "100.1");
    }

    #[test]
    fn numbers_come_as_text_or_as_numbers() {
        let v = json!({"a": "1.50", "b": 2.5, "c": null, "d": "n/a", "e": "1E+3", "f": ["1"]});
        assert_eq!(v.number("a"), Some(dec!(1.50)));
        assert_eq!(v.number("b"), Some(dec!(2.5)));
        assert_eq!(v.number("e"), Some(dec!(1000)));
        for key in ["c", "d", "f", "missing"] {
            assert_eq!(v.number(key), None, "{key}");
        }
        assert_eq!(Value::Null.number("a"), None);
    }

    #[test]
    fn candles_come_out_oldest_first() {
        let result = json!({"candles": [
            {"timestamp": "2026-03-25T00:00:00+09:00", "openPrice": "2", "highPrice": "3",
             "lowPrice": "1", "closePrice": "2.5", "volume": "10"},
            {"timestamp": "broken", "closePrice": "1"},
            {"timestamp": "2026-03-24T00:00:00+09:00", "closePrice": "2"},
        ], "nextBefore": null});
        let candles = candles(&result);
        assert_eq!(candles.len(), 2);
        assert!(candles[0].at < candles[1].at);
        assert_eq!(candles[0].open, dec!(2));
    }

    #[test]
    fn a_book_starts_with_the_best_price_on_both_sides() {
        let result = json!({"timestamp": null, "asks": [
            {"price": "72300", "volume": "1"}, {"price": "72100", "volume": "2"},
            {"price": "72200", "volume": "0"},
        ], "bids": [{"price": "71900", "volume": "1"}, {"price": "72000", "volume": "1"}]});
        let book = book(&result, &Symbol::new("005930"));
        assert_eq!(book.asks.len(), 2);
        assert_eq!(book.asks[0].price, dec!(72100));
        assert_eq!(book.bids[0].price, dec!(72000));
    }

    #[test]
    fn only_the_end_of_an_account_number_is_kept() {
        let result = json!([
            {"accountNo": "12345678901", "accountSeq": 7, "accountType": "BROKERAGE"},
            {"accountNo": "1234", "accountSeq": "8", "accountType": "NEW_KIND"},
            {"accountNo": "1234"},
        ]);
        let accounts = accounts(&result);
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].label, "···· 8901");
        assert_eq!(accounts[0].kind, "종합매매");
        assert_eq!(
            (accounts[1].id, accounts[1].label.as_str()),
            (8, "···· ····")
        );
    }

    #[test]
    fn a_partly_filled_order_is_over_in_the_list_of_closed_ones_or_after_its_day() {
        let mut order = json!({"orderId": "a", "symbol": "AAPL", "side": "SELL",
            "orderType": "LIMIT", "status": "PARTIAL_FILLED", "price": "185.5", "quantity": "5",
            "orderAmount": null, "currency": "USD", "orderedAt": "2026-03-30T23:40:00+09:00",
            "canceledAt": null,
            "execution": {"filledQuantity": "2", "averageFilledPrice": "185.25"}});
        let state = |order: &Value, place| placed(order, place).unwrap().state;
        assert_eq!(state(&order, Place::Open), OrderState::Partial);
        let closed = placed(&order, Place::Closed).unwrap();
        assert_eq!(closed.state, OrderState::Canceled);
        assert_eq!(closed.filled, dec!(2));
        // Its page doesn't say which list it is in. The American day goes on after midnight.
        let page = |text| Place::Page(at(text));
        assert_eq!(
            state(&order, page("2026-03-31T02:00:00+09:00")),
            OrderState::Partial
        );
        assert_eq!(
            state(&order, page("2026-03-31T22:40:00+09:00")),
            OrderState::Canceled
        );
        order["canceledAt"] = json!("2026-03-31T00:10:00+09:00");
        assert_eq!(
            state(&order, page("2026-03-31T02:00:00+09:00")),
            OrderState::Canceled
        );
    }

    #[test]
    fn unknown_kinds_dont_hide_an_order() {
        let order = json!({"orderId": "a", "symbol": "005930", "side": "BUY", "status": "HELD",
            "orderType": "PEGGED", "price": "70000", "quantity": "1",
            "orderedAt": "2026-03-29T10:00:00+09:00"});
        // And they don't make it look as if it were over.
        for place in [Place::Open, Place::Page(at("2026-03-29T10:05:00+09:00"))] {
            let order = placed(&order, place).unwrap();
            assert_eq!(order.state, OrderState::Pending);
            assert_eq!(order.price, OrderPrice::Limit(dec!(70000)));
        }
        assert!(placed(&json!({"orderId": "a"}), Place::Open).is_none());
    }

    #[test]
    fn the_account_of_the_documents_is_read_in_full() {
        let result = json!({
            "marketValue": {"amount": {"krw": "7200000", "usd": null}},
            "profitLoss": {"amount": {"krw": "700000"}, "amountAfterCost": {"krw": "550000"}},
            "dailyProfitLoss": {"amount": {"krw": "100000", "usd": "25"}},
            "items": [{"symbol": "005930", "name": "삼성전자", "marketCountry": "KR",
                "currency": "KRW", "quantity": "100", "lastPrice": "72000",
                "averagePurchasePrice": "65000", "marketValue": {"amount": "7200000"},
                "profitLoss": {"amount": "700000", "amountAfterCost": "550000", "rate": "0.1077",
                    "rateAfterCost": "0.0846"},
                "dailyProfitLoss": {"amount": "100000", "rate": "0.0154"}}]});
        let at = json!({"t": "2026-03-25T09:30:00+09:00"}).time("t").unwrap();
        let portfolio = portfolio(&result, None, Some(dec!(1380)), at);
        assert_eq!(portfolio.value.krw, dec!(7200000));
        assert_eq!(portfolio.value.usd, dec!(0));
        assert_eq!(portfolio.profit.krw, dec!(550000));
        assert_eq!(portfolio.day_profit.usd, dec!(25));
        assert_eq!(portfolio.holdings[0].profit_rate, dec!(0.0846));
        // Of the 7,100,000 of the day before, while Toss tells it of the 6,500,000 paid.
        assert_eq!(portfolio.holdings[0].day_rate.round_dp(4), dec!(0.0141));
    }

    #[test]
    fn the_commission_of_the_day_counts() {
        let result = json!([
            {"marketCountry": "KR", "commissionRate": "0.00015", "endDate": "2026-12-31"},
            {"marketCountry": "KR", "commissionRate": "0.0001", "startDate": "2027-01-01"},
            {"marketCountry": "US", "commissionRate": "0.001", "startDate": null},
        ]);
        let day = |text: &str| text.parse().unwrap();
        let korean = |on| commission(&result, Country::Kr, day(on));
        assert_eq!(korean("2026-12-31"), Some(dec!(0.00015)));
        assert_eq!(korean("2027-01-01"), Some(dec!(0.0001)));
        assert_eq!(commission(&json!({}), Country::Us, day("2027-01-01")), None);
    }

    #[test]
    fn a_warning_becomes_a_notice_with_its_end() {
        let result = json!([
            {"warningType": "OVERHEATED", "exchange": "KRX", "startDate": "2026-03-20",
             "endDate": "2026-03-27"},
            {"warningType": "SOMETHING_NEW", "exchange": null, "startDate": null},
        ]);
        let today = "2026-03-25".parse().unwrap();
        let notices = notices(&result, &Symbol::new("005930"), today);
        assert_eq!(notices.len(), 2);
        assert_eq!(notices[1].title, "단기과열 종목 지정 (3월 27일까지)");
        assert!(notices[1].is_critical);
        assert!(
            notices
                .iter()
                .all(|n| n.kind == FilingKind::Notice && n.source == "토스증권")
        );
    }
}
