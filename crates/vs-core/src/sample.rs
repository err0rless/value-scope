//! Made-up data, so that every screen can be seen without keys. None of it is real:
//! the names of stocks exist, the numbers and the news do not.

use std::cell::RefCell;
use std::collections::HashMap;

use chrono::{Datelike, Duration, FixedOffset, Months, NaiveDate, Utc};
use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
use rust_decimal::{Decimal, dec};

use crate::*;

/// Korean time.
pub fn now() -> Time {
    Utc::now().with_timezone(&FixedOffset::east_opt(9 * 3600).expect("a valid offset"))
}

/// The same numbers for the same seed.
struct Random(u64);

impl Random {
    fn of(text: &str) -> Self {
        let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        Self(hash | 1)
    }

    /// 0 to 1.
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// Around 0, mostly within ±1.
    fn swing(&mut self) -> f64 {
        (self.next() + self.next() + self.next()) * 2.0 / 3.0 - 1.0
    }
}

/// Symbol, name, market, sample price, shares in millions.
const STOCKS: &[(&str, Phrase, &str, f64, f64)] = &[
    (
        "005930",
        phrase("삼성전자", "Samsung Electronics"),
        "KOSPI",
        84_300.0,
        5_919.0,
    ),
    (
        "000660",
        phrase("SK하이닉스", "SK hynix"),
        "KOSPI",
        271_500.0,
        728.0,
    ),
    (
        "035420",
        phrase("NAVER", "NAVER"),
        "KOSPI",
        214_000.0,
        158.0,
    ),
    (
        "005380",
        phrase("현대차", "Hyundai Motor"),
        "KOSPI",
        246_500.0,
        209.0,
    ),
    (
        "068270",
        phrase("셀트리온", "Celltrion"),
        "KOSPI",
        178_900.0,
        217.0,
    ),
    (
        "035720",
        phrase("카카오", "Kakao"),
        "KOSPI",
        52_700.0,
        443.0,
    ),
    (
        "247540",
        phrase("에코프로비엠", "EcoPro BM"),
        "KOSDAQ",
        131_200.0,
        97.0,
    ),
    (
        "196170",
        phrase("알테오젠", "Alteogen"),
        "KOSDAQ",
        402_500.0,
        53.0,
    ),
    ("AAPL", phrase("애플", "Apple"), "NASDAQ", 231.42, 14_900.0),
    (
        "MSFT",
        phrase("마이크로소프트", "Microsoft"),
        "NASDAQ",
        468.10,
        7_430.0,
    ),
    (
        "NVDA",
        phrase("엔비디아", "NVIDIA"),
        "NASDAQ",
        172.35,
        24_400.0,
    ),
    (
        "GOOGL",
        phrase("알파벳 A", "Alphabet A"),
        "NASDAQ",
        198.77,
        12_200.0,
    ),
    ("TSLA", phrase("테슬라", "Tesla"), "NASDAQ", 318.04, 3_210.0),
    (
        "AMZN",
        phrase("아마존", "Amazon"),
        "NASDAQ",
        224.90,
        10_600.0,
    ),
    (
        "KO",
        phrase("코카콜라", "Coca-Cola"),
        "NYSE",
        69.18,
        4_300.0,
    ),
    (
        "JPM",
        phrase("JP모건", "JPMorgan Chase"),
        "NYSE",
        287.55,
        2_780.0,
    ),
];

pub fn stocks() -> Vec<Stock> {
    STOCKS
        .iter()
        .filter_map(|s| stock(&Symbol::new(s.0)))
        .collect()
}

pub fn stock(symbol: &Symbol) -> Option<Stock> {
    let (_, name, market, _, shares) = find(symbol)?;
    Some(Stock {
        symbol: symbol.clone(),
        name: (*name).into(),
        market: (*market).into(),
        currency: symbol.country().currency(),
        shares_outstanding: Some(number(shares * 1e6, 0)),
        is_etf: false,
    })
}

fn find(symbol: &Symbol) -> Option<&'static (&'static str, Phrase, &'static str, f64, f64)> {
    STOCKS.iter().find(|s| s.0 == symbol.as_str())
}

fn number(value: f64, places: u32) -> Decimal {
    Decimal::from_f64(value)
        .unwrap_or_default()
        .round_dp(places)
}

/// To a price that the exchange accepts.
pub fn on_tick(symbol: &Symbol, price: f64) -> Decimal {
    match symbol.country() {
        Country::Us => number(price, 2),
        Country::Kr => {
            let tick = match price {
                p if p < 2_000.0 => 1.0,
                p if p < 5_000.0 => 5.0,
                p if p < 20_000.0 => 10.0,
                p if p < 50_000.0 => 50.0,
                p if p < 200_000.0 => 100.0,
                p if p < 500_000.0 => 500.0,
                _ => 1_000.0,
            };
            number((price / tick).round() * tick, 0)
        }
    }
}

/// Oldest first, ending now.
pub fn candles(symbol: &Symbol, interval: Interval) -> Vec<Candle> {
    let Some((_, _, _, last, _)) = find(symbol) else {
        return Vec::new();
    };
    let (count, step, size) = match interval {
        Interval::Minute => (200, Duration::minutes(1), 0.0011),
        // Five years.
        Interval::Day => (1300, Duration::days(1), 0.017),
    };
    let mut random = Random::of(&format!("{symbol}{interval:?}"));
    // Backwards from the last price.
    let mut closes = vec![*last];
    for i in 0..count {
        let wave = (i as f64 / 23.0).sin() * size * 0.35;
        let before = closes[i] / (1.0 + random.swing() * size + wave);
        closes.push(before);
    }
    closes.reverse();
    let end = now();
    (0..count)
        .map(|i| {
            let (open, close) = (closes[i], closes[i + 1]);
            let high = open.max(close) * (1.0 + random.next() * size * 0.6);
            let low = open.min(close) * (1.0 - random.next() * size * 0.6);
            let moved = ((close - open) / open).abs() / size;
            Candle {
                at: end - step * (count - 1 - i) as i32,
                open: on_tick(symbol, open),
                high: on_tick(symbol, high),
                low: on_tick(symbol, low),
                close: on_tick(symbol, close),
                volume: number((0.5 + random.next() + moved) * 1.2e6, 0),
            }
        })
        .collect()
}

pub fn quote(symbol: &Symbol) -> Option<Quote> {
    let days = candles(symbol, Interval::Day);
    let [.., before, last] = days.as_slice() else {
        return None;
    };
    Some(Quote {
        symbol: symbol.clone(),
        price: last.close,
        base: Some(before.close),
        volume: Some(last.volume),
        turnover: Some((last.volume * last.close).round()),
        at: Some(now()),
        origin: Origin::Sample,
    })
}

pub fn book(symbol: &Symbol, price: Decimal) -> OrderBook {
    let mut random = Random::of(&format!("{symbol}{price}"));
    let middle = price.to_f64().unwrap_or(1.0);
    let step = match symbol.country() {
        Country::Us => 0.01,
        Country::Kr => (on_tick(symbol, middle * 1.004).to_f64().unwrap_or(middle) - middle)
            .max(middle * 0.001),
    };
    let mut side = |sign: f64| {
        (0..10)
            .map(|i| Level {
                price: on_tick(
                    symbol,
                    middle + sign * step * (i as f64 + f64::from(sign > 0.0)),
                ),
                volume: number((random.next() * 9_000.0) + 300.0, 0),
            })
            .collect::<Vec<_>>()
    };
    let (mut asks, mut bids) = (side(1.0), side(-1.0));
    asks.dedup_by_key(|l| l.price);
    bids.dedup_by_key(|l| l.price);
    OrderBook {
        symbol: symbol.clone(),
        asks,
        bids,
        at: Some(now()),
        origin: Origin::Sample,
    }
}

pub fn flows(symbol: &Symbol) -> Vec<Flow> {
    if symbol.country() == Country::Us {
        return Vec::new();
    }
    let mut random = Random::of(&format!("{symbol}flows"));
    let today = now().date_naive();
    (0..20)
        .map(|i| {
            let foreigner = random.swing() * 1.4e6;
            let institution = random.swing() * 0.9e6;
            Flow {
                date: today - Duration::days(i),
                individual: Some(number(-foreigner - institution, 0)),
                foreigner: Some(number(foreigner, 0)),
                institution: Some(number(institution, 0)),
            }
        })
        .collect()
}

/// Among made-up companies, as [`screening`] has figures for these.
pub fn sectors(symbol: &Symbol) -> Vec<Business> {
    let rows = screening().rows;
    let alike = rows
        .iter()
        .filter(|r| r.symbol.country() == symbol.country());
    let alike: Vec<Symbol> = alike.map(|r| r.symbol.clone()).collect();
    let part = |step: usize| {
        let others = alike.iter().filter(|s| *s != symbol).step_by(step);
        std::iter::once(symbol.clone())
            .chain(others.cloned())
            .collect()
    };
    let sector = |name: &str, depth, step| Business {
        name: name.into(),
        depth,
        members: part(step),
    };
    vec![
        sector(tr!("예시 업종", "Sample sector"), 2, 25),
        sector(tr!("예시 산업", "Sample industry"), 0, 6),
    ]
}

pub fn pressure(symbol: &Symbol) -> Option<Pressure> {
    if symbol.country() == Country::Us {
        return None;
    }
    let mut random = Random::of(&format!("{symbol}pressure"));
    let today = now().date_naive();
    let mut walk = |from: f64, by: f64| -> Vec<DayPart> {
        let mut value = from;
        let days = (1..140).rev().map(|i| today - Duration::days(i));
        let open = days.filter(|day| day.weekday().num_days_from_monday() < 5);
        open.map(|day| {
            value = (value + random.swing() * by).clamp(from * 0.3, from * 2.5);
            (day, value)
        })
        .collect()
    };
    Some(Pressure {
        sold_short: walk(0.045, 0.02),
        on_credit: walk(0.006, 0.0002),
        lent: walk(0.021, 0.0006),
        origin: Origin::Sample,
    })
}

pub fn indicators() -> Vec<Indicator> {
    /// The value and its last change, which is a difference for percentages.
    fn of(id: &str) -> (f64, f64) {
        match id {
            "SPY" => (652.10, 0.0044),
            "QQQ" => (561.35, 0.0071),
            "DIA" => (455.80, 0.0019),
            "IWM" => (231.24, -0.0032),
            "SOXX" => (248.90, 0.0126),
            "VIX" => (16.42, -0.0310),
            "KOSPI" => (2_871.34, 0.0062),
            "KOSDAQ" => (842.15, -0.0038),
            "USDKRW" => (1_384.20, 0.0021),
            "JPYKRW" => (921.35, -0.0014),
            "EURKRW" => (1_598.40, 0.0035),
            "CNYKRW" => (193.12, 0.0008),
            "GBPKRW" => (1_842.70, 0.0017),
            "USDJPY" => (150.24, 0.0034),
            "EURUSD" => (1.1547, 0.0013),
            "US_RATE" => (3.88, 0.0),
            "US_3M" => (3.84, -0.01),
            "US_2Y" => (3.62, 0.02),
            "US_5Y" => (3.75, 0.03),
            "US_10Y" => (4.14, 0.04),
            "US_30Y" => (4.72, 0.03),
            "US_10Y_2Y" => (0.52, 0.02),
            "TLT" => (88.90, -0.0042),
            "KR_BOND_2Y" => (2.54, -0.01),
            "KR_BOND_3Y" => (2.61, -0.01),
            "KR_BOND_5Y" => (2.78, 0.0),
            "KR_BOND_10Y" => (2.97, 0.02),
            "KR_BOND_20Y" => (2.95, 0.01),
            "KR_BOND_30Y" => (2.86, 0.01),
            "GLD" => (372.60, 0.0058),
            "SLV" => (44.18, 0.0112),
            "USO" => (72.35, -0.0087),
            "UNG" => (13.06, -0.0155),
            "CPER" => (30.42, 0.0024),
            "IBIT" => (58.77, 0.0214),
            "US_CPI" => (2.9, 0.1),
            "US_CORE_CPI" => (3.0, -0.1),
            "US_JOBLESS" => (4.3, 0.1),
            _ => (100.0, 0.0),
        }
    }
    let today = now().date_naive();
    let all = INDICATORS.iter().filter_map(|kind| {
        let (value, change) = of(kind.id);
        let is_percent = kind.unit == IndicatorUnit::Percent;
        let is_monthly = kind.group == IndicatorGroup::Economy;
        let places = if value < 10.0 && !is_percent { 4 } else { 2 };
        let before = if is_percent {
            value - change
        } else {
            value / (1.0 + change)
        };
        // Backwards from the value before, so that it ends where it has to.
        let mut random = Random::of(kind.id);
        let mut level = before;
        let size = if is_percent { 0.02 } else { value * 0.008 };
        let count = if is_monthly { 61 } else { 1310 };
        let mut values = vec![number(value, places)];
        for _ in 1..count {
            values.push(number(level, places));
            level = (level - random.swing() * size - size * 0.04).max(value * 0.3);
        }
        values.reverse();
        let mut dates: Vec<NaiveDate> = if is_monthly {
            let first = today.with_day(1).unwrap_or(today);
            let months =
                (1..=count as u32).filter_map(|i| first.checked_sub_months(Months::new(i)));
            months.collect()
        } else {
            let days = std::iter::successors(Some(today), |day| day.pred_opt());
            let days = days.filter(|day| day.weekday().num_days_from_monday() < 5);
            days.take(count).collect()
        };
        dates.reverse();
        let values: Vec<(NaiveDate, Decimal)> = dates.into_iter().zip(values).collect();
        Indicator::of(
            kind.id,
            &values,
            None,
            tr!("예시", "Sample"),
            Origin::Sample,
        )
    });
    all.collect()
}

pub fn watched() -> Vec<Symbol> {
    ["035420", "196170", "NVDA", "TSLA"].map(Symbol::new).into()
}

/// How many of which, and what was paid for one as a part of its present price.
const OWNED: [(&str, i64, f64); 6] = [
    ("005930", 42, 0.91),
    ("000660", 6, 0.78),
    ("005380", 9, 1.07),
    ("AAPL", 12, 0.84),
    ("MSFT", 5, 0.95),
    ("KO", 30, 1.02),
];

/// What the user of the samples owns.
pub fn portfolio(quotes: &HashMap<Symbol, Quote>) -> Portfolio {
    let holdings = OWNED.into_iter().filter_map(|(symbol, quantity, paid)| {
        let symbol = Symbol::new(symbol);
        let stock = stock(&symbol)?;
        let quote = quotes
            .get(&symbol)
            .cloned()
            .or_else(|| self::quote(&symbol))?;
        let last = find(&symbol)?.3;
        let quantity = Decimal::from(quantity);
        let average_price = on_tick(&symbol, last * paid);
        Some(holding(&stock, &quote, quantity, average_price))
    });
    total(
        TradeMode::Paper,
        holdings.collect(),
        Money {
            krw: dec!(3_250_000),
            usd: dec!(1_840.55),
        },
        Some(dec!(1_384.20)),
        Origin::Sample,
    )
}

/// A position at the price of a quote.
pub fn holding(stock: &Stock, quote: &Quote, quantity: Decimal, average_price: Decimal) -> Holding {
    let value = quantity * quote.price;
    let cost = quantity * average_price;
    let day = quote.change().unwrap_or_default() * quantity;
    let share = |part: Decimal, whole: Decimal| {
        if whole.is_zero() {
            Decimal::ZERO
        } else {
            (part / whole).round_dp(6)
        }
    };
    Holding {
        symbol: stock.symbol.clone(),
        name: stock.name.clone(),
        country: stock.symbol.country(),
        currency: stock.currency,
        quantity,
        average_price,
        price: quote.price,
        value,
        profit: value - cost,
        profit_rate: share(value - cost, cost),
        day_profit: day,
        day_rate: share(day, value - day),
    }
}

/// Adds up holdings.
pub fn total(
    mode: TradeMode,
    holdings: Vec<Holding>,
    cash: Money,
    usd_krw: Option<Decimal>,
    origin: Origin,
) -> Portfolio {
    let sum = |part: fn(&Holding) -> Decimal| {
        let of = |currency| {
            holdings
                .iter()
                .filter(|h| h.currency == currency)
                .map(part)
                .sum()
        };
        Money {
            krw: of(Currency::Krw),
            usd: of(Currency::Usd),
        }
    };
    Portfolio {
        mode,
        cash: Some(cash),
        value: sum(|h| h.value),
        profit: sum(|h| h.profit),
        day_profit: sum(|h| h.day_profit),
        usd_krw,
        at: Some(now()),
        origin,
        holdings,
    }
}

pub fn fundamentals(symbol: &Symbol) -> Option<Fundamentals> {
    let (_, _, _, last, shares) = find(symbol)?;
    let mut random = Random::of(&format!("{symbol}figures"));
    let places = if symbol.country() == Country::Us {
        2
    } else {
        0
    };
    let cap = last * shares * 1e6;
    let income = cap / (9.0 + random.next() * 24.0);
    let margin = 0.08 + random.next() * 0.22;
    let revenue = income / margin;
    let operating = income * 1.27;
    let depreciation = revenue * (0.03 + random.next() * 0.09);
    let equity = income / (0.07 + random.next() * 0.2);
    let liabilities = equity * (0.25 + random.next() * 0.9);
    let debt = liabilities * 0.4;
    let cash = equity * (0.08 + random.next() * 0.2);
    let figures = |period: String, scale: f64| {
        let n = |v: f64| Some(number(v * scale, 0));
        Figures {
            period,
            revenue: n(revenue),
            operating_income: n(operating),
            net_income: n(income),
            depreciation: n(depreciation),
            ebitda: n(operating + depreciation),
            operating_cash_flow: n(income + depreciation),
            capital_expenditure: n(depreciation * 1.2),
            free_cash_flow: n(income - depreciation * 0.2),
            gross_profit: n(revenue * (margin + (1.0 - margin) * 0.4)),
            research: n(revenue * 0.06),
            interest: n(debt * 0.045),
            taxes: n(income * 0.22),
            dividends: n(income * 0.28),
            dividend_per_share: Some(number(income * 0.28 * scale / shares / 1e6, places + 2)),
            buybacks: n(income * 0.35),
            equity: None,
            balance: Balance::default(),
            shares: Some(number(shares * 1e6, 0)),
        }
    };
    let balance = |size: f64| {
        let n = |v: f64| Some(number(v * size, 0));
        Balance {
            assets: n(equity + liabilities),
            liabilities: n(liabilities),
            current_assets: n(liabilities * 0.9),
            current_liabilities: n(liabilities * 0.55),
            debt: n(debt),
            cash: n(cash),
        }
    };
    let years = (0..5)
        .map(|i| {
            let scale = 0.66 + i as f64 * 0.075 + random.swing() * 0.06;
            let mut year = figures(format!("{}", 2021 + i), scale);
            let size = 0.72 + i as f64 * 0.06;
            year.equity = Some(number(equity * size, 0));
            year.balance = balance(size);
            year
        })
        .collect::<Vec<_>>();
    let quarters = (0..8)
        .map(|i| {
            let scale = 0.2 + i as f64 * 0.008 + random.swing() * 0.02;
            let period = format!("{}.{:02}", 2024 + (i + 3) / 4, ((i + 3) % 4 + 1) * 3);
            let mut quarter = figures(period, scale);
            let size = 0.895 + i as f64 * 0.015;
            quarter.equity = Some(number(equity * size, 0));
            quarter.balance = balance(size);
            quarter
        })
        .collect();
    // What was earned grows up to now, and the number of shares shrinks.
    let history = (0..24)
        .map(|i| {
            let ago = (23 - i) as f64;
            let scale = (1.0 - ago * 0.018) * (1.0 + random.swing() * 0.04 * ago.min(1.0));
            // From December 2020 to September 2026.
            let months = 2020 * 12 + 11 + i * 3;
            let end = NaiveDate::from_ymd_opt(months / 12, months as u32 % 12 + 1, 30);
            Basis {
                end: end.unwrap_or_default(),
                revenue: Some(number(revenue * scale, 0)),
                net_income: Some(number(income * scale, 0)),
                equity: Some(number(equity * (1.0 - ago * 0.015), 0)),
                shares: Some(number(shares * 1e6 * (1.0 + ago * 0.004), 0)),
                net_debt: Some(number((debt - cash) * (1.0 - ago * 0.01), 0)),
                ebitda: Some(number((operating + depreciation) * scale, 0)),
                dividends: Some(number(income * 0.28 * (1.0 - ago * 0.02), 0)),
            }
        })
        .collect();
    let value = cap + debt - cash;
    let ratio = |v: f64| Some(number(v, 4));
    let amount = |v: f64| Some(number(v, 0));
    Some(Fundamentals {
        symbol: symbol.clone(),
        currency: symbol.country().currency(),
        price: number(*last, places),
        market_cap: amount(cap),
        latest: figures(tr!("최근 4분기", "Last 4 quarters").into(), 1.0),
        years,
        quarters,
        history,
        equity: amount(equity),
        assets: amount(equity + liabilities),
        liabilities: amount(liabilities),
        current_assets: amount(liabilities * 0.9),
        current_liabilities: amount(liabilities * 0.55),
        debt: amount(debt),
        cash: amount(cash),
        eps: Some(number(income / shares / 1e6, places)),
        bps: Some(number(equity / shares / 1e6, places)),
        per: Some(number(cap / income, 2)),
        pbr: Some(number(cap / equity, 2)),
        psr: Some(number(cap / revenue, 2)),
        enterprise_value: amount(value),
        ev_ebitda: Some(number(value / (operating + depreciation), 2)),
        peg: Some(number(0.7 + random.next() * 1.6, 2)),
        roe: ratio(income / equity),
        roa: ratio(income / (equity + liabilities)),
        operating_margin: ratio(operating / revenue),
        net_margin: ratio(margin),
        debt_ratio: ratio(liabilities / equity),
        current_ratio: ratio(0.9 / 0.55),
        dividend_yield: ratio(income * 0.28 / cap),
        revenue_growth: ratio(random.swing() * 0.2),
        source: tr!("예시 데이터", "Sample data").into(),
        as_of: NaiveDate::from_ymd_opt(2026, 9, 30),
        notes: vec![
            tr!(
                "화면 확인용으로 만든 수치이며 실제 재무제표가 아닙니다.",
                "Made-up figures to show the screen, not real financial statements."
            )
            .into(),
        ],
        origin: Origin::Sample,
    })
}

/// What a share has got, every quarter. The last year fits [`fundamentals`]. America goes back
/// twenty years, and Korea four.
pub fn payouts(symbol: &Symbol) -> Option<Payouts> {
    let f = fundamentals(symbol)?;
    let year = (f.latest.dividends? / f.latest.shares?).to_f64()?;
    let today = now().date_naive();
    let is_korean = symbol.country() == Country::Kr;
    let mut random = Random::of(&format!("{symbol}payouts"));
    let (count, places) = if is_korean { (4, 0) } else { (20, 3) };
    // Most raise it every year. This one had a bad year.
    let bad = (symbol.as_str() == "JPM").then_some(7);
    let mut each = year / 4.0;
    let mut paid = Vec::new();
    for ago in 0..count {
        let of = today.year() - ago;
        for (month, day) in [(12, 9), (9, 12), (6, 13), (3, 14)] {
            let day = if is_korean {
                if month % 9 == 3 { 31 } else { 30 }
            } else {
                day
            };
            let day = NaiveDate::from_ymd_opt(of, month, day)?;
            if day > today {
                continue;
            }
            paid.push(Payout {
                day,
                paid_on: is_korean.then(|| day + Duration::days(52)),
                amount: number(each, places),
            });
        }
        each /= if bad == Some(ago) {
            0.7
        } else {
            1.02 + random.next() * 0.09
        };
    }
    // Once there was much more than usual.
    if symbol.as_str() == "MSFT"
        && let Some(payment) = paid.get_mut(9)
    {
        payment.amount *= dec!(4);
    }
    paid.reverse();
    Some(Payouts {
        symbol: symbol.clone(),
        since: NaiveDate::from_ymd_opt(today.year() - count + 1, 1, 2)?,
        paid,
        source: tr!("예시 데이터", "Sample data").into(),
        origin: Origin::Sample,
    })
}

/// What a share gets in a year.
pub fn yearly(symbol: &Symbol) -> Option<Yearly> {
    let payouts = payouts(symbol)?;
    let today = now().date_naive();
    let paid = payouts.year(today)?;
    Some(Yearly {
        per_share: paid.iter().map(|p| p.amount).sum(),
        until: paid.last().map_or(today, |p| p.day),
        source: payouts.source.clone(),
        origin: Origin::Sample,
    })
}

/// What has come into the account of the samples in three years, and something of a stock that
/// has been sold.
pub fn received() -> Vec<Received> {
    let today = now().date_naive();
    let first = today - Duration::days(3 * 365);
    let sold = ("JPM", 8, 0.0);
    let mut all = Vec::new();
    for (i, (symbol, quantity, _)) in OWNED.into_iter().chain([sold]).enumerate() {
        let symbol = Symbol::new(symbol);
        let Some(payouts) = payouts(&symbol) else {
            continue;
        };
        let (tax, places, rate) = match symbol.country() {
            Country::Kr => (dec!(0.154), 0, None),
            Country::Us => (dec!(0.15), 2, Some(dec!(1_384.20))),
        };
        for payment in &payouts.paid {
            let day = payment.paid_on.unwrap_or(payment.day + Duration::days(20));
            let is_sold = i == OWNED.len() && day > today - Duration::days(500);
            if day > today || day < first || is_sold {
                continue;
            }
            let amount = (payment.amount * Decimal::from(quantity)).round_dp(places);
            let tax = (amount * tax).round_dp(places);
            all.push(Received {
                symbol: Some(symbol.clone()),
                day,
                currency: symbol.country().currency(),
                amount,
                tax,
                net: amount - tax,
                usd_krw: rate,
            });
        }
    }
    all.sort_by_key(|r| std::cmp::Reverse(r.day));
    all
}

/// Made-up companies next to the stocks of the samples, as many as it takes to have to choose.
pub fn screening() -> Screening {
    const MADE_UP: u32 = 1200;
    let known = stocks();
    let mut rows: Vec<Row> = known
        .iter()
        .filter_map(|stock| screened(stock, quote(&stock.symbol)?.price))
        .collect();
    for i in 0..MADE_UP {
        let mut random = Random::of(&format!("company {i}"));
        let is_korean = i % 3 == 0;
        let letter = |n: u32| char::from(b'A' + (n % 26) as u8);
        let code = match is_korean {
            true => format!("{:06}", 900_000 + i),
            false => format!("Q{}{}{}", letter(i / 676), letter(i / 26), letter(i)),
        };
        let (market, price) = match is_korean {
            true => ("KOSDAQ", number(1000.0 + random.next() * 90_000.0, 0)),
            false => ("NASDAQ", number(4.0 + random.next() * 300.0, 2)),
        };
        let mut values = Values::default();
        let is_loss = random.next() < 0.25;
        for metric in Metric::ALL {
            // Most are in the middle, and some far away.
            let stops = metric.stops();
            let at = (random.next() + random.next()) / 2.0 * (stops.len() - 1) as f64;
            let (low, part) = (stops[at as usize], at.fract());
            let high = stops[(at as usize + 1).min(stops.len() - 1)];
            let value = low + (high - low) * part;
            let is_known = random.next() > 0.04
                && !(is_loss && matches!(metric, Metric::Per | Metric::IncomeGrowth))
                && (metric.is_korean() || !is_korean);
            values.set(metric, is_known.then_some(value));
        }
        rows.push(Row {
            symbol: Symbol::new(code),
            name: trf!("예시 기업 {}", "Sample company {}", i + 1),
            market: market.into(),
            price,
            values,
            is_turned: !is_loss && random.next() < 0.05,
            as_of: NaiveDate::from_ymd_opt(2026, 9, 30),
        });
    }
    Screening {
        state: ScreenState::Ready,
        rows: rows.into(),
        notes: Vec::new(),
        origin: Origin::Sample,
    }
}

/// With the figures that the page of the stock shows, too.
fn screened(stock: &Stock, price: Decimal) -> Option<Row> {
    const WON: f64 = 1390.0;
    let f = fundamentals(&stock.symbol)?;
    let float = |v: Option<Decimal>| v.and_then(|v| v.to_f64());
    let is_korean = stock.symbol.country() == Country::Kr;
    let rate = if is_korean { 1.0 } else { WON };
    let mut random = Random::of(&format!("{}screen", stock.symbol));
    let mut values = Values::default();
    for metric in Metric::ALL {
        let value = match metric {
            Metric::MarketCap => float(f.market_cap).map(|cap| cap * rate),
            Metric::Per => float(f.per),
            Metric::Pbr => float(f.pbr),
            Metric::Psr => float(f.psr),
            Metric::EvEbitda => float(f.ev_ebitda),
            Metric::DividendYield => float(f.dividend_yield),
            Metric::CashYield => float(f.latest.free_cash_flow)
                .zip(float(f.market_cap))
                .map(|(cash, cap)| cash / cap),
            Metric::Roe => float(f.roe),
            Metric::OperatingMargin => float(f.operating_margin),
            Metric::RevenueGrowth => float(f.revenue_growth),
            Metric::IncomeGrowth => Some(random.swing() * 0.5),
            Metric::LongGrowth => Some(random.swing() * 0.2 + 0.06),
            Metric::DebtRatio => float(f.debt_ratio),
            Metric::CurrentRatio => float(f.current_ratio),
        };
        values.set(metric, value.filter(|_| metric.is_korean() || !is_korean));
    }
    Some(Row {
        symbol: stock.symbol.clone(),
        name: stock.name.clone(),
        market: stock.market.clone(),
        price,
        values,
        is_turned: false,
        as_of: f.as_of,
    })
}

pub fn filings(symbol: &Symbol) -> Vec<Filing> {
    let today = now().date_naive();
    let is_kr = symbol.country() == Country::Kr;
    let rows: &[(i64, FilingKind, &str, bool)] = if is_kr {
        &[
            (
                0,
                FilingKind::Notice,
                tr!(
                    "투자주의종목 지정 예고",
                    "Notice of investment caution designation"
                ),
                true,
            ),
            (
                1,
                FilingKind::Earnings,
                tr!(
                    "연결재무제표기준영업(잠정)실적(공정공시)",
                    "Preliminary consolidated results (fair disclosure)"
                ),
                false,
            ),
            (
                4,
                FilingKind::Ownership,
                tr!(
                    "임원ㆍ주요주주특정증권등소유상황보고서",
                    "Insider ownership report"
                ),
                false,
            ),
            (
                9,
                FilingKind::Material,
                tr!("단일판매ㆍ공급계약체결", "Supply contract signed"),
                false,
            ),
            (
                16,
                FilingKind::Capital,
                tr!(
                    "주요사항보고서(자기주식취득결정)",
                    "Decision to buy back shares"
                ),
                true,
            ),
            (
                23,
                FilingKind::Dividend,
                tr!("현금ㆍ현물배당결정", "Dividend declared"),
                false,
            ),
            (
                47,
                FilingKind::Periodic,
                tr!("분기보고서 (2026.09)", "Quarterly report (Sep 2026)"),
                false,
            ),
            (
                139,
                FilingKind::Periodic,
                tr!("반기보고서 (2026.06)", "Half-year report (Jun 2026)"),
                false,
            ),
        ]
    } else {
        &[
            (
                1,
                FilingKind::Ownership,
                tr!("임원·주요주주 지분 변동", "Insider transaction"),
                false,
            ),
            (
                6,
                FilingKind::Material,
                tr!("중요 계약 체결", "Material agreement"),
                true,
            ),
            (
                28,
                FilingKind::Earnings,
                tr!("실적 발표", "Earnings release"),
                false,
            ),
            (
                31,
                FilingKind::Periodic,
                tr!("분기 보고서", "Quarterly report"),
                false,
            ),
            (
                122,
                FilingKind::Periodic,
                tr!("분기 보고서", "Quarterly report"),
                false,
            ),
            (
                214,
                FilingKind::Periodic,
                tr!("연간 보고서", "Annual report"),
                false,
            ),
        ]
    };
    rows.iter()
        .enumerate()
        .map(|(i, (days, kind, title, is_critical))| Filing {
            id: format!("sample-{symbol}-{i}"),
            symbol: symbol.clone(),
            title: (*title).into(),
            kind: *kind,
            date: today - Duration::days(*days),
            source: match (is_kr, kind) {
                (_, FilingKind::Notice) => tr!("토스증권", "Toss Securities"),
                (true, _) => "DART",
                (false, _) => "SEC",
            }
            .into(),
            submitter: None,
            form: (!is_kr).then(|| {
                match kind {
                    FilingKind::Ownership => "4",
                    FilingKind::Periodic if *days > 200 => "10-K",
                    FilingKind::Periodic => "10-Q",
                    _ => "8-K",
                }
                .into()
            }),
            url: None,
            is_critical: *is_critical,
            origin: Origin::Sample,
        })
        .collect()
}

/// How many minutes ago, how important, what it is about, the stocks that it names, why it is
/// important, and the title. It is about the theme of the market or the fields that it names,
/// `시장` if that has no theme, or `기업`. There is much about a few things and little about the
/// others, as on a real day.
const NEWS: &str = "\
22  | 94 | 금리 | | 기준금리, 5개 매체 보도 | 한국은행, 기준금리 동결… 물가 흐름 지켜보기로
48  | 88 | 물가·경기 | | 물가, 4개 매체 보도 | 미국 소비자물가 예상치 부합, 달러 약세
75  | 81 | 반도체 | 005930, 000660 | 수출, 반도체, 7개 매체 보도 | 반도체 수출 석 달 연속 증가
96  | 73 | 기업 | 005930 | 6개 매체 보도 | 삼성전자, 차세대 메모리 양산 일정 공개
130 | 62 | 기업 | AAPL | 실적, 2개 매체 보도 | 애플, 서비스 매출 비중 확대
155 | 58 | 기업 | 035420 | 3개 매체 보도 | NAVER, 검색 서비스 개편
190 | 67 | 기업 | NVDA | 4개 매체 보도 | 엔비디아 공급망에 쏠린 눈… 거래대금 급증
240 | 55 | 기업 | 247540 | 수주·계약 | 에코프로비엠, 공급 계약 공시 후 거래 급증
310 | 52 | 기업 | 005380 | 실적 | 현대차, 미국 판매 실적 발표
400 | 64 | 금리 | | 국채 금리 | 국고채 금리 하락… 3년물 2.61%
35  | 84 | 무역 | | 무역, 12개 매체 보도 | 미국, 수입 부품 관세 인하 검토… 다음 주 협상 재개
140 | 77 | 무역 | | 수출, 8개 매체 보도 | 지난달 수출 3.1% 증가… 석 달째 늘어
85  | 59 | 무역 | 005380 | 무역, 3개 매체 보도 | \"관세 내려도 공장은 그대로\"… 완성차 업계가 현지 생산을 늘리는 까닭
260 | 54 | 무역 | | 무역, 2개 매체 보도 | [초점] 관세 협상에서 남은 쟁점 세 가지
520 | 49 | 무역 | | 수출 | 무역수지 흑자 폭 축소… 에너지 수입액이 늘어난 영향
610 | 46 | 무역 | | 무역 | 부품 수입처를 바꾸는 중소 제조업체들, 관세 부담은 여전
880 | 41 | 무역 | | 수출 | 수출 기업 절반 \"내년 물류비 오를 것\"
990 | 33 | 무역 | | 무역 | 통관 절차 간소화 방안 다음 달 발표
18  | 79 | 미국 증시 | NVDA, MSFT | 미국 증시, 9개 매체 보도 | 뉴욕증시 혼조 마감… 기술주는 나흘 만에 반등
160 | 61 | 미국 증시 | | 미국 증시, 실적 | 월가, 실적 발표 앞두고 관망… \"숫자보다 전망에 주목\"
330 | 55 | 미국 증시 | AAPL, TSLA, NVDA | 미국 증시 | 대형 기술주 7곳의 한 해 성적표… 오른 종목과 내린 종목
700 | 38 | 미국 증시 | | 미국 증시 | 미국 증시 휴장일 안내: 다음 주 월요일 거래 없음
210 | 71 | 금리 | | 미 연준, 4개 매체 보도 | 미 연준 위원 \"물가 지표 더 지켜봐야\"
55  | 68 | 국내 증시 | 005930 | 국내 증시, 6개 매체 보도 | 코스피 이틀째 상승… 외국인 3천억원 순매수
450 | 46 | 국내 증시 | | 국내 증시 | 코스닥 거래대금 한 달 만에 최대
120 | 63 | 환율 | | 환율, 3개 매체 보도 | 원/달러 환율 사흘째 하락… 수입 업체는 한숨 돌려
370 | 44 | 원자재 | | 유가 | 국제유가 소폭 상승… 산유국 회의 결과 대기
600 | 35 | 시장 | | | 이번 주 주요 경제 일정
65  | 66 | 반도체 | 000660 | 3개 매체 보도 | D램 고정 거래가격 두 달째 보합… 서버용 수요가 받쳐
280 | 64 | 반도체, AI·소프트웨어 | NVDA | 수주·계약, 2개 매체 보도 | AI 서버에 들어가는 메모리 공급 계약 잇따라
430 | 57 | 반도체 | | 수주·계약, 반도체 | 반도체 장비 업계, 내년 투자 계획 속속 확정
560 | 51 | 반도체 | | 반도체 | 파운드리 가동률 80% 회복… 하반기 증설 논의
820 | 43 | 반도체 | | 수출, 반도체 | 중고 반도체 장비 수출액 3년 만에 증가
1100 | 32 | 반도체 | | | 반도체 인력 양성 과정, 올해 1천2백 명 모집
105 | 74 | 자동차, 2차전지 | TSLA | 5개 매체 보도 | 미국 전기차 세액공제 연장 논의… 업계는 환영
230 | 60 | 자동차 | 005380 | 실적, 2개 매체 보도 | 완성차 5개사 지난달 판매 2.4% 증가
640 | 45 | 자동차 | | 무역 | 자동차 부품 물류비 부담 완화… 운임 석 달째 내려
930 | 37 | 자동차 | | | 수입차 등록 대수 소폭 감소
150 | 69 | AI·소프트웨어, 에너지 | MSFT | 4개 매체 보도 | 데이터센터 전력 수요 급증… 지역별 공급 계획 다시 짠다
680 | 48 | AI·소프트웨어 | | | 생성형 AI를 쓰는 기업 절반 넘어, 용도는 문서 작성이 최다
90  | 56 | 가상자산 | | 3개 매체 보도 | 비트코인 2% 하락… 거래량도 감소
760 | 39 | 가상자산 | | | 가상자산 거래소 이용자 보호 기준 정비
350 | 53 | 제약·바이오 | 196170, 068270 | 2개 매체 보도 | 제약·바이오 업계 임상 결과 발표 이번 주 집중
500 | 55 | 방산·조선 | | 수주·계약 | 조선업 수주 잔량 3년 치 확보
40  | 72 | 기업 | NVDA | 11개 매체 보도 | 엔비디아, 개발자 행사에서 새 가속기 계획 공개
300 | 63 | 기업 | NVDA, MSFT | 수주·계약, 2개 매체 보도 | 엔비디아·마이크로소프트, 데이터센터 협력 범위 확대
470 | 51 | 기업 | MSFT | | 마이크로소프트, 업무용 소프트웨어 요금제 개편
115 | 70 | 기업 | 005930 | 실적, 9개 매체 보도 | 삼성전자, 4분기 잠정 실적 다음 주 발표
270 | 60 | 기업 | 005930, 000660 | 3개 매체 보도 | 삼성전자·SK하이닉스, 차세대 메모리 규격 표준화에 참여
720 | 42 | 기업 | 005930 | | 삼성전자, 신제품 공개 행사 일정 확정
390 | 54 | 기업 | 000660 | | SK하이닉스, 연구소 증축 계획 이사회 의결
70  | 65 | 기업 | TSLA | 6개 매체 보도 | 테슬라, 일부 차종 가격 조정… 소비자 반응은 엇갈려
580 | 47 | 기업 | TSLA | | 테슬라 충전망, 다른 제조사 차량에도 추가 개방
540 | 49 | 기업 | AAPL | | 애플, 새 운영체제 시험판 배포 시작
650 | 45 | 기업 | KO | 배당 | 코카콜라, 분기 배당 유지
420 | 52 | 기업 | 196170 | | 알테오젠, 기술 이전 협의 진행 상황 설명회 개최
790 | 44 | 기업 | 068270 | | 셀트리온, 해외 판매망 정비
";

/// The reasons and the titles of [`NEWS`], row by row.
const NEWS_IN_ENGLISH: &str = "\
Interest rates, 5 outlets | Bank of Korea holds its policy rate and watches inflation
Inflation, 4 outlets | US consumer prices meet forecasts, dollar weakens
Exports, Chips, 7 outlets | Chip exports rise for a third month
6 outlets | Samsung Electronics sets a date for mass production of next-generation memory
Earnings, 2 outlets | Apple's services take a larger share of revenue
3 outlets | NAVER redesigns its search service
4 outlets | NVIDIA's supply chain draws attention as turnover jumps
Orders & contracts | EcoPro BM trading surges after a supply contract filing
Earnings | Hyundai Motor reports its US sales
Treasury yields | Korean treasury yields fall, 3-year at 2.61%
Trade, 12 outlets | US considers lower tariffs on imported parts as talks resume next week
Exports, 8 outlets | Exports rose 3.1% last month, the third gain in a row
Trade, 3 outlets | \"Lower tariffs, same factories\": why carmakers keep building abroad
Trade, 2 outlets | [Focus] Three open questions in the tariff talks
Exports | Trade surplus narrows as energy imports grow
Trade | Small manufacturers change suppliers of parts, tariffs still weigh
Exports | Half of exporters expect higher shipping costs next year
Trade | Plan for simpler customs clearance due next month
US market, 9 outlets | Wall Street closes mixed as tech stocks rebound after four days
US market, Earnings | Wall Street waits for earnings: \"Watch the outlook, not the numbers\"
US market | A year of seven big tech stocks: which rose and which fell
US market | US markets closed next Monday for a holiday
Federal Reserve, 4 outlets | Fed official: \"We need to see more inflation data\"
Korean market, 6 outlets | KOSPI rises for a second day on ₩300bn of net foreign buying
Korean market | KOSDAQ turnover at its highest in a month
Exchange rates, 3 outlets | Dollar falls against the won for a third day, relief for importers
Oil | Oil edges up ahead of a producers' meeting
 | Key economic events this week
3 outlets | DRAM contract prices flat for a second month, supported by server demand
Orders & contracts, 2 outlets | Supply contracts for memory in AI servers keep coming
Orders & contracts, Chips | Chip equipment makers settle their investment plans for next year
Chips | Foundry utilization back at 80%, expansion under discussion
Exports, Chips | Exports of used chip equipment rise for the first time in three years
 | Chip training courses to take 1,200 people this year
5 outlets | US debates extending its EV tax credit, industry welcomes it
Earnings, 2 outlets | Five Korean carmakers sold 2.4% more last month
Trade | Shipping costs of car parts ease as freight rates fall for a third month
 | Registrations of imported cars fall slightly
4 outlets | Power demand of data centers surges, regional supply plans redrawn
 | More than half of companies use generative AI, mostly for writing documents
3 outlets | Bitcoin falls 2% on lower volume
 | Crypto exchanges revise their rules to protect users
2 outlets | Drug makers to publish trial results this week
Orders & contracts | Shipbuilders' order backlog covers three years
11 outlets | NVIDIA shows plans for a new accelerator at its developer event
Orders & contracts, 2 outlets | NVIDIA and Microsoft widen their data center partnership
 | Microsoft changes the pricing of its business software
Earnings, 9 outlets | Samsung Electronics to publish preliminary Q4 results next week
3 outlets | Samsung Electronics and SK hynix join a next-generation memory standard
 | Samsung Electronics sets the date of its product launch
 | SK hynix board approves a larger research center
6 outlets | Tesla changes the price of some models, buyers are divided
 | Tesla opens more chargers to cars of other makers
 | Apple starts the beta of its new operating system
Dividend | Coca-Cola keeps its quarterly dividend
 | Alteogen to hold a briefing on its licensing talks
 | Celltrion reorganizes its sales network abroad
";

pub fn news() -> Vec<News> {
    let rows = NEWS.lines().enumerate();
    rows.filter_map(|(i, row)| article(i, row)).collect()
}

/// None for a row that can't be read.
fn article(i: usize, row: &str) -> Option<News> {
    let publishers = [
        tr!("예시경제", "Sample Economy"),
        tr!("예시뉴스", "Sample News"),
        tr!("예시일보", "Sample Daily"),
        tr!("예시테크", "Sample Tech"),
    ];
    fn list(text: &str) -> Vec<&str> {
        text.split(", ").filter(|part| !part.is_empty()).collect()
    }
    let mut parts = row.splitn(6, '|').map(str::trim);
    let minutes = parts.next()?.parse().ok()?;
    let importance = parts.next()?.parse().ok()?;
    let about = list(parts.next()?);
    let symbols: Vec<Symbol> = list(parts.next()?).into_iter().map(Symbol::new).collect();
    let (mut reasons, mut title) = (parts.next()?, parts.next()?);
    if is_english() {
        (reasons, title) = NEWS_IN_ENGLISH.lines().nth(i)?.split_once('|')?;
    }
    let reasons = list(reasons.trim()).into_iter().map(Into::into).collect();
    let title = title.trim();
    let theme = Theme::ALL.into_iter().find(|t| about == [t.names().korean]);
    let sectors = Sector::ALL
        .into_iter()
        .filter(|s| about.contains(&s.names().korean));
    let sectors: Vec<Sector> = sectors.collect();
    let scope = match about[..] {
        ["기업"] => Scope::Company,
        ["시장"] => Scope::Market,
        _ if theme.is_some() => Scope::Market,
        _ if !sectors.is_empty() => Scope::Sector,
        _ => return None,
    };
    let names = |known: &[Symbol]| symbols.iter().any(|symbol| known.contains(symbol));
    let own: Vec<Symbol> = OWNED.iter().map(|(s, ..)| Symbol::new(*s)).collect();
    let topics = [
        (Topic::Holding, names(&own)),
        (Topic::Watched, names(&watched())),
        (Topic::Economy, scope != Scope::Company),
    ];
    let topics = topics.into_iter().filter(|(_, is_it)| *is_it);
    Some(News {
        id: format!("sample-{i}"),
        title: trf!("[예시] {title}", "[Sample] {title}"),
        publisher: publishers[i % publishers.len()].into(),
        url: String::new(),
        summary: Some(
            tr!(
                "화면 확인용 예시 기사입니다. 실제 뉴스가 아닙니다.",
                "A made-up article to show the screen. Not real news."
            )
            .into(),
        ),
        at: Some(now() - Duration::minutes(minutes)),
        topics: topics.map(|(topic, _)| topic).collect(),
        scope,
        theme,
        sectors,
        symbols,
        importance,
        reasons,
        origin: Origin::Sample,
    })
}

pub fn notable() -> Vec<Notable> {
    use ReasonKind::*;
    let rows: &[(&str, &[(ReasonKind, &str)])] = &[
        (
            "247540",
            &[
                (Turnover, tr!("거래대금 4위", "Turnover #4")),
                (Filing, tr!("공급계약 공시", "Supply contract filed")),
            ],
        ),
        (
            "NVDA",
            &[
                (Turnover, tr!("미국 거래대금 1위", "US turnover #1")),
                (News, tr!("관련 기사 12건", "12 related articles")),
            ],
        ),
        (
            "196170",
            &[
                (
                    ForeignBuying,
                    tr!("외국인 순매수 3위", "Foreign net buying #3"),
                ),
                (Gain, tr!("상승률 8위", "Gainers #8")),
            ],
        ),
        (
            "068270",
            &[(
                InstitutionBuying,
                tr!("기관 순매수 2위", "Institutional net buying #2"),
            )],
        ),
        (
            "TSLA",
            &[
                (Loss, tr!("하락률 15위", "Losers #15")),
                (Turnover, tr!("미국 거래대금 3위", "US turnover #3")),
            ],
        ),
    ];
    rows.iter()
        .filter_map(|(symbol, reasons)| {
            let symbol = Symbol::new(*symbol);
            let quote = quote(&symbol)?;
            Some(Notable {
                name: stock(&symbol)?.name,
                price: Some(quote.price),
                change_rate: quote.change_rate(),
                reasons: reasons
                    .iter()
                    .map(|(kind, text)| Reason {
                        kind: *kind,
                        text: (*text).into(),
                    })
                    .collect(),
                symbol,
                origin: Origin::Sample,
            })
        })
        .collect()
}

/// What an assistant could say, for tests and pictures.
pub fn ai_models(tool: AiTool) -> AiModels {
    let codex = [
        ("gpt-6.3-astra", "GPT-6.3-Astra"),
        ("gpt-6.2-astra", "GPT-6.2-Astra"),
        ("gpt-6.2-sol", "GPT-6.2-Sol"),
        ("gpt-6.1-terra", "GPT-6.1 Terra"),
        ("gpt-6.1-sol", "GPT-6.1-Sol"),
        ("gpt-6-astra", "GPT-6-Astra"),
        ("gpt-6-sol", "GPT-6-Sol"),
        ("gpt-6-luna", "GPT-6-Luna"),
        ("gpt-5.6-luna", "GPT-5.6-Luna"),
    ];
    let model = |(id, name): (&str, &str)| AiModel {
        id: id.into(),
        name: name.into(),
        efforts: AiEffort::ALL.into(),
        effort: Some(AiEffort::Medium),
    };
    AiModels {
        all: match tool {
            AiTool::Claude => claude_models(),
            AiTool::Codex => codex.map(model).into(),
        },
        ..AiModels::default()
    }
}

pub fn ai_answer(task: &AiTask) -> AiAnswer {
    let point = |text: &str, sources: &[usize]| AiPoint {
        text: text.into(),
        sources: sources.into(),
    };
    let section = |title: &str, points: Vec<AiPoint>| AiSection {
        title: title.into(),
        points,
    };
    let rule = match task {
        AiTask::Rule(symbol, _) => Some(RuleDraft {
            name: tr!("하락 시 매수", "Buy the dip").into(),
            symbol: symbol.clone(),
            trigger: Trigger::PriceAtMost(dec!(200)),
            side: Side::Buy,
            quantity: dec!(1),
            price: OrderPrice::Limit(dec!(200)),
            profit_limit: None,
            until: now().date_naive() + Duration::days(30),
        }),
        _ => None,
    };
    let summary = match task {
        AiTask::Screen(_) => tr!(
            "예시 답변이라 적은 내용과 상관없이 늘 같은 조건입니다.",
            "A sample answer: the conditions are always the same, whatever was asked."
        ),
        _ => tr!(
            "예시 답변입니다. 매출과 이익이 함께 늘었지만 설비투자 부담도 커졌습니다.",
            "A sample answer. Revenue and profit both grew, but so did the burden of capex."
        ),
    };
    AiAnswer {
        tool: AiTool::Claude,
        model: Some("Sonnet 5.6".into()),
        effort: Some(AiEffort::Medium),
        summary: summary.into(),
        sections: vec![
            section(
                tr!("무엇이 달라졌나", "What changed"),
                vec![
                    point(
                        tr!(
                            "최근 4분기 매출이 직전 사업연도보다 늘었습니다.",
                            "Revenue of the last 4 quarters is above the last fiscal year."
                        ),
                        &[0],
                    ),
                    point(
                        tr!(
                            "영업이익률이 개선됐습니다.",
                            "The operating margin improved."
                        ),
                        &[0],
                    ),
                ],
            ),
            section(
                tr!("확인할 위험", "Risks to check"),
                vec![
                    point(
                        tr!(
                            "설비투자가 늘어 잉여현금흐름이 줄었습니다.",
                            "Higher capex reduced free cash flow."
                        ),
                        &[0],
                    ),
                    point(
                        tr!(
                            "규제 관련 보도가 이어지고 있습니다.",
                            "Reports about regulation continue."
                        ),
                        &[1],
                    ),
                ],
            ),
        ],
        sources: vec![
            AiSource {
                title: tr!("분기 보고서 (10-Q)", "Quarterly report (10-Q)").into(),
                url: Some("https://www.sec.gov/".into()),
            },
            AiSource {
                title: tr!("예시 뉴스", "Sample news").into(),
                url: None,
            },
        ],
        rule,
        filter: matches!(task, AiTask::Screen(_)).then(|| Preset::Cheap.filter()),
        at: now(),
    }
}

pub fn orders() -> Vec<Order> {
    let order =
        |id: &str, symbol: &str, side, price, shares: i64, state, minutes, rule: Option<&str>| {
            let symbol = Symbol::new(symbol);
            let shares = Decimal::from(shares);
            let filled = if state == OrderState::Filled {
                shares
            } else {
                Decimal::ZERO
            };
            Order {
                id: id.into(),
                mode: TradeMode::Paper,
                name: stock(&symbol).map(|s| s.name).unwrap_or_default(),
                side,
                price,
                size: OrderSize::Shares(shares),
                currency: symbol.country().currency(),
                state,
                filled,
                average_fill: (!filled.is_zero())
                    .then(|| quote(&symbol).map(|q| q.price))
                    .flatten(),
                at: now() - Duration::minutes(minutes),
                rule: rule.map(Into::into),
                note: None,
                symbol,
            }
        };
    vec![
        order(
            "p-4",
            "035420",
            Side::Buy,
            OrderPrice::Limit(dec!(208_000)),
            2,
            OrderState::Pending,
            12,
            None,
        ),
        order(
            "p-3",
            "AAPL",
            Side::Sell,
            OrderPrice::Limit(dec!(240.00)),
            3,
            OrderState::Pending,
            64,
            None,
        ),
        order(
            "p-2",
            "000660",
            Side::Buy,
            OrderPrice::Market,
            1,
            OrderState::Filled,
            210,
            Some(tr!("하이닉스 골든크로스", "SK hynix golden cross")),
        ),
        order(
            "p-1",
            "KO",
            Side::Buy,
            OrderPrice::Market,
            10,
            OrderState::Filled,
            1_500,
            None,
        ),
    ]
}

pub fn rules() -> Vec<Rule> {
    let until = now().date_naive() + Duration::days(60);
    let rule = |id: &str,
                name: &str,
                symbol: &str,
                trigger,
                side,
                quantity: i64,
                state,
                history: &[(i64, &str)]| Rule {
        id: id.into(),
        mode: TradeMode::Paper,
        draft: RuleDraft {
            name: name.into(),
            symbol: Symbol::new(symbol),
            trigger,
            side,
            quantity: Decimal::from(quantity),
            price: OrderPrice::Market,
            profit_limit: None,
            until,
        },
        state,
        is_registered: false,
        created: now() - Duration::days(9),
        history: history
            .iter()
            .map(|(hours, text)| RuleEntry {
                at: now() - Duration::hours(*hours),
                text: (*text).into(),
            })
            .collect(),
    };
    vec![
        rule(
            "r-1",
            tr!("삼성전자 손절·익절", "Samsung stop-loss/take-profit"),
            "005930",
            Trigger::Bracket {
                stop_loss: dec!(76_000),
                take_profit: dec!(95_000),
            },
            Side::Sell,
            20,
            RuleState::Watching,
            &[(
                2,
                tr!(
                    "현재가 확인: 조건 미충족",
                    "Price checked: condition not met"
                ),
            )],
        ),
        rule(
            "r-2",
            tr!("하이닉스 골든크로스", "SK hynix golden cross"),
            "000660",
            Trigger::GoldenCross {
                short: 20,
                long: 60,
            },
            Side::Buy,
            1,
            RuleState::Done,
            &[(
                3,
                tr!(
                    "20일선이 60일선을 상향 돌파, 모의 매수 1주",
                    "20-day average crossed above the 60-day, paper buy of 1 share"
                ),
            )],
        ),
        rule(
            "r-3",
            tr!("엔비디아 과매도 매수", "NVIDIA oversold buy"),
            "NVDA",
            Trigger::RsiAtMost {
                period: 14,
                value: dec!(30),
            },
            Side::Buy,
            2,
            RuleState::Paused,
            &[(20, tr!("일시 정지됨", "Paused"))],
        ),
    ]
}

/// A service that answers at once with samples and keeps simple orders and rules. For
/// tests and pictures of the screen; the app itself uses the real engine.
#[derive(Default)]
pub struct SampleService {
    inner: RefCell<Inner>,
}

#[derive(Default)]
struct Inner {
    events: Vec<Event>,
    watched: Vec<Symbol>,
    orders: Vec<Order>,
    rules: Vec<Rule>,
    tickets: Vec<Ticket>,
    ai_models: HashMap<AiTool, AiModels>,
    next: u64,
    sent: Vec<Command>,
}

impl SampleService {
    pub fn new() -> Self {
        let service = Self::default();
        {
            let inner = &mut *service.inner.borrow_mut();
            inner.watched = watched();
            inner.orders = orders();
            inner.rules = rules();
            inner.next = 100;
            let quotes: HashMap<_, _> = stocks()
                .iter()
                .filter_map(|s| Some((s.symbol.clone(), quote(&s.symbol)?)))
                .collect();
            inner.events.extend(
                [Source::Toss, Source::Dart, Source::Sec, Source::Tiingo]
                    .map(|s| Event::Link(s, Link::Missing)),
            );
            inner
                .events
                .push(Event::Link(Source::News, Link::Connected));
            inner.events.extend(stocks().into_iter().map(Event::Stock));
            inner.events.push(Event::Portfolio(portfolio(&quotes)));
            for symbol in quotes.keys() {
                inner.events.push(Event::Candles(
                    symbol.clone(),
                    Interval::Day,
                    candles(symbol, Interval::Day),
                    Origin::Sample,
                ));
            }
            inner.events.extend(quotes.into_values().map(Event::Quote));
            inner.events.extend([
                Event::Indicators(indicators()),
                Event::News(news()),
                Event::Notable(notable()),
                Event::Watched(inner.watched.clone()),
                Event::Orders(inner.orders.clone()),
                Event::Rules(inner.rules.clone()),
                Event::Mode(TradeMode::Paper),
                Event::Limits(Limits::default()),
                Event::AiSettings(AiSettings {
                    tool: Some(AiTool::Claude),
                    shares_amounts: false,
                    untrained: None,
                }),
                Event::AiLink(AiTool::Claude, Link::Connected),
                Event::AiLink(AiTool::Codex, Link::Missing),
            ]);
            let models = AiTool::ALL.map(|tool| Event::AiModels(tool, ai_models(tool)));
            inner.events.extend(models);
        }
        service
    }

    /// Everything the screen asked for so far.
    pub fn sent(&self) -> Vec<Command> {
        self.inner.borrow().sent.clone()
    }

    /// Makes something happen, for tests.
    pub fn push(&self, event: Event) {
        self.inner.borrow_mut().events.push(event);
    }
}

impl Service for SampleService {
    fn send(&self, command: Command) {
        let inner = &mut *self.inner.borrow_mut();
        inner.sent.push(command.clone());
        let say = |tone, title: &str, detail: &str| Event::Message {
            tone,
            title: title.into(),
            detail: detail.into(),
        };
        match command {
            Command::Open(symbol) => {
                inner.events.extend(stock(&symbol).map(Event::Stock));
                let quote = quote(&symbol);
                if let Some(quote) = &quote {
                    inner.events.push(Event::Book(book(&symbol, quote.price)));
                }
                inner.events.extend(quote.map(Event::Quote));
                for interval in [Interval::Day, Interval::Minute] {
                    inner.events.push(Event::Candles(
                        symbol.clone(),
                        interval,
                        candles(&symbol, interval),
                        Origin::Sample,
                    ));
                }
                inner
                    .events
                    .push(Event::Flows(symbol.clone(), flows(&symbol)));
                inner.events.push(match fundamentals(&symbol) {
                    Some(f) => Event::Fundamentals(Box::new(f)),
                    None => Event::NoFundamentals(
                        symbol.clone(),
                        tr!(
                            "예시 데이터에 없는 종목입니다.",
                            "This stock is not in the sample data."
                        )
                        .into(),
                    ),
                });
                inner
                    .events
                    .push(Event::Filings(symbol.clone(), filings(&symbol)));
            }
            Command::LoadCandles(symbol, interval) => {
                let candles = candles(&symbol, interval);
                inner
                    .events
                    .push(Event::Candles(symbol, interval, candles, Origin::Sample));
            }
            Command::Search(text) => {
                let wanted = text.trim().to_lowercase();
                // Both names find it, whatever the app speaks.
                let is_wanted = |text: &str| text.to_lowercase().contains(&wanted);
                let found = STOCKS.iter().filter(|(symbol, name, ..)| {
                    let all = [*symbol, name.korean, name.english];
                    !wanted.is_empty() && all.into_iter().any(is_wanted)
                });
                let found = found.filter_map(|s| stock(&Symbol::new(s.0))).collect();
                inner.events.push(Event::Found(text, found));
            }
            Command::LoadDetail(symbol) => {
                inner
                    .events
                    .push(Event::Sectors(symbol.clone(), sectors(&symbol)));
                if let Some(pressure) = pressure(&symbol) {
                    inner
                        .events
                        .push(Event::Pressure(symbol, Box::new(pressure)));
                }
            }
            Command::LoadPayouts(symbol) => {
                let found = symbol.map(|symbol| {
                    let found = payouts(&symbol).map(Box::new);
                    (
                        symbol,
                        found.ok_or(
                            tr!(
                                "예시 데이터에 없는 종목입니다.",
                                "This stock is not in the sample data."
                            )
                            .into(),
                        ),
                    )
                });
                inner.events.push(Event::Payouts(found));
            }
            Command::LoadIncome(symbols) => {
                let is_wanted = symbols.is_some();
                let all = symbols.into_iter().flatten().map(|symbol| {
                    let found = yearly(&symbol);
                    (
                        symbol,
                        found.ok_or(
                            tr!(
                                "예시 데이터에 없는 종목입니다.",
                                "This stock is not in the sample data."
                            )
                            .into(),
                        ),
                    )
                });
                inner.events.push(Event::Yearly(all.collect()));
                if is_wanted {
                    inner.events.push(Event::Received(Ok(received())));
                }
            }
            Command::LoadScreening => inner.events.push(Event::Screening(screening())),
            Command::Watch(symbol, is_on) => {
                inner.watched.retain(|s| *s != symbol);
                if is_on {
                    inner.watched.push(symbol);
                }
                inner.events.push(Event::Watched(inner.watched.clone()));
            }
            Command::SortWatched(order) => {
                put_in_order(&mut inner.watched, &order, |symbol| symbol);
                inner.events.push(Event::Watched(inner.watched.clone()));
            }
            Command::CheckOrder(draft) => {
                let Some(stock) = stock(&draft.symbol) else {
                    return;
                };
                let price = match draft.price {
                    OrderPrice::Limit(price) => price,
                    OrderPrice::Market => quote(&draft.symbol).map(|q| q.price).unwrap_or_default(),
                };
                let amount = match draft.size {
                    OrderSize::Shares(shares) => shares * price,
                    OrderSize::Amount(amount) => amount,
                };
                inner.next += 1;
                let ticket = Ticket {
                    id: inner.next,
                    mode: TradeMode::Paper,
                    name: stock.name,
                    currency: stock.currency,
                    amount,
                    fee: Some((amount * dec!(0.00015)).round_dp(2)),
                    available: None,
                    warnings: matches!(draft.price, OrderPrice::Market)
                        .then(|| {
                            tr!(
                                "시장가 주문은 표시된 금액과 다르게 체결될 수 있습니다.",
                                "A market order may fill at a different amount than shown."
                            )
                            .into()
                        })
                        .into_iter()
                        .collect(),
                    blocks: if amount.is_zero() {
                        vec![tr!("수량을 입력해 주세요.", "Enter a quantity.").into()]
                    } else {
                        Vec::new()
                    },
                    expires: now() + Duration::seconds(30),
                    draft,
                };
                inner.tickets.push(ticket.clone());
                inner.events.push(Event::Ticket(Box::new(ticket)));
            }
            Command::ConfirmOrder(id) => {
                let Some(at) = inner.tickets.iter().position(|t| t.id == id) else {
                    return;
                };
                let ticket = inner.tickets.remove(at);
                if !ticket.blocks.is_empty() {
                    return;
                }
                inner.orders.insert(
                    0,
                    Order {
                        id: format!("p-{id}"),
                        mode: ticket.mode,
                        symbol: ticket.draft.symbol,
                        name: ticket.name.clone(),
                        side: ticket.draft.side,
                        price: ticket.draft.price,
                        size: ticket.draft.size,
                        currency: ticket.currency,
                        state: OrderState::Pending,
                        filled: Decimal::ZERO,
                        average_fill: None,
                        at: now(),
                        rule: None,
                        note: None,
                    },
                );
                inner.events.push(Event::Orders(inner.orders.clone()));
                inner.events.push(say(
                    Tone::Done,
                    tr!("모의 주문 접수", "Paper order placed"),
                    &ticket.name,
                ));
            }
            Command::CancelOrder(id) => {
                for order in inner.orders.iter_mut().filter(|o| o.id == id) {
                    order.state = OrderState::Canceled;
                }
                inner.events.push(Event::Orders(inner.orders.clone()));
            }
            Command::SetMode(TradeMode::Live) => {
                inner.events.push(Event::Mode(TradeMode::Paper));
                inner.events.push(say(
                    Tone::Problem,
                    tr!("실거래를 켤 수 없음", "Can't turn on live trading"),
                    tr!(
                        "먼저 설정에서 토스증권 키를 연결해 주세요.",
                        "Connect your Toss Securities keys in Settings first."
                    ),
                ));
            }
            Command::SetMode(mode) => inner.events.push(Event::Mode(mode)),
            Command::SetLimits(limits) => inner.events.push(Event::Limits(limits)),
            Command::StopAll => {
                for rule in inner
                    .rules
                    .iter_mut()
                    .filter(|r| r.state == RuleState::Watching)
                {
                    rule.state = RuleState::Paused;
                }
                inner.events.push(Event::Rules(inner.rules.clone()));
                inner.events.push(Event::Mode(TradeMode::Paper));
                inner.events.push(say(
                    Tone::Done,
                    tr!("모두 중지함", "All stopped"),
                    tr!(
                        "자동매매 규칙을 일시 정지했습니다.",
                        "Trading rules are paused."
                    ),
                ));
            }
            Command::CheckRule(draft) => {
                let price = quote(&draft.symbol).map(|q| q.price);
                let (amount, profit_amount) = draft.amounts(price);
                let ticket = RuleTicket {
                    mode: TradeMode::Paper,
                    price: draft.price,
                    currency: draft.symbol.country().currency(),
                    amount,
                    profit_amount,
                    warnings: Vec::new(),
                    blocks: Vec::new(),
                    draft,
                };
                inner.events.push(Event::RuleTicket(Box::new(ticket)));
            }
            Command::CreateRule(draft) => {
                inner.next += 1;
                inner.rules.insert(
                    0,
                    Rule {
                        id: format!("r-{}", inner.next),
                        mode: TradeMode::Paper,
                        draft,
                        state: RuleState::Watching,
                        is_registered: false,
                        created: now(),
                        history: Vec::new(),
                    },
                );
                inner.events.push(Event::Rules(inner.rules.clone()));
            }
            Command::SetRuleActive(id, is_on) => {
                for rule in inner.rules.iter_mut().filter(|r| r.id == id) {
                    rule.state = if is_on {
                        RuleState::Watching
                    } else {
                        RuleState::Paused
                    };
                }
                inner.events.push(Event::Rules(inner.rules.clone()));
            }
            Command::DeleteRule(id) => {
                inner.rules.retain(|r| r.id != id);
                inner.events.push(Event::Rules(inner.rules.clone()));
            }
            Command::AskAi(id, task) => {
                let job = |state| AiJob {
                    id,
                    task: task.clone(),
                    asked: now(),
                    state,
                };
                inner.events.push(Event::Ai(job(AiState::Working)));
                let answer = AiState::Done(Box::new(ai_answer(&task)));
                inner.events.push(Event::Ai(job(answer)));
            }
            Command::SetAi(settings) => inner.events.push(Event::AiSettings(settings)),
            Command::SetAiModel(tool, id) => {
                let models = inner.ai_models.entry(tool);
                let models = models.or_insert_with(|| ai_models(tool));
                models.chosen = Some(id);
                inner.events.push(Event::AiModels(tool, models.clone()));
            }
            Command::SetAiEffort(tool, effort) => {
                let models = inner.ai_models.entry(tool);
                let models = models.or_insert_with(|| ai_models(tool));
                models.chosen_effort = Some(effort);
                inner.events.push(Event::AiModels(tool, models.clone()));
            }
            Command::CancelAi(_)
            | Command::SaveTossKeys { .. }
            | Command::DeleteTossKeys
            | Command::SaveDartKey(_)
            | Command::DeleteDartKey
            | Command::SaveFundKey(_)
            | Command::DeleteFundKey
            | Command::SetSecContact(_)
            | Command::Reconnect
            | Command::SelectAccount(_)
            | Command::Refresh
            | Command::ResetPaper => {}
        }
    }

    fn poll(&self) -> Vec<Event> {
        std::mem::take(&mut self.inner.borrow_mut().events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_speak_english() {
        let korean = format!(
            "{:?}",
            news().iter().map(|n| n.importance).collect::<Vec<_>>()
        );
        assert_eq!(NEWS.lines().count(), NEWS_IN_ENGLISH.lines().count());
        speak_here(Language::English);
        let english = format!(
            "{:?}",
            news().iter().map(|n| n.importance).collect::<Vec<_>>()
        );
        assert_eq!(korean, english);
        let service = SampleService::new();
        service.send(Command::SetMode(TradeMode::Live));
        service.send(Command::StopAll);
        service.send(Command::LoadScreening);
        service.send(Command::LoadPayouts(Some(Symbol::new("MSFT"))));
        for stock in stocks() {
            service.send(Command::LoadDetail(stock.symbol.clone()));
            service.send(Command::AskAi(1, AiTask::Company(stock.symbol.clone())));
            service.send(Command::Open(stock.symbol));
        }
        for event in service.poll() {
            let text = format!("{event:?}");
            let is_korean = |c: char| ('가'..='힣').contains(&c);
            assert!(!text.contains(is_korean), "{text}");
        }
        let names = (Theme::ALL.iter().map(|t| t.name()))
            .chain(Sector::ALL.iter().map(|s| s.name()))
            .chain(Metric::ALL.iter().flat_map(|m| [m.name(), m.about()]))
            .chain(Preset::ALL.iter().flat_map(|p| [p.name(), p.about()]))
            .chain(MetricGroup::ALL.iter().map(|g| g.name()))
            .chain(AiEffort::ALL.iter().map(|e| e.name()));
        for name in names {
            assert!(name.is_ascii(), "{name}");
        }
    }

    #[test]
    fn samples_fill_every_screen() {
        let service = SampleService::new();
        for stock in stocks() {
            service.send(Command::Open(stock.symbol));
        }
        let mut store = Store::default();
        for event in service.poll() {
            assert!(store.apply(event).is_none());
        }
        for stock in stocks() {
            let symbol = &stock.symbol;
            assert_eq!(
                store.candles[&(symbol.clone(), Interval::Day)].0.len(),
                1300
            );
            assert!(store.fundamentals[symbol].is_ok());
            let book = &store.books[symbol];
            assert!(book.asks[0].price > book.bids[0].price, "{symbol}");
        }
        assert!(
            store
                .portfolio()
                .is_some_and(|p| p.in_krw(p.value).is_some())
        );
    }

    #[test]
    fn what_is_watched_stands_as_the_user_has_put_it() {
        let service = SampleService::new();
        service.poll();
        let all = |text: &str| text.split(' ').map(Symbol::new).collect::<Vec<_>>();
        service.send(Command::SortWatched(all("TSLA NVDA AAPL 035420")));
        let events = service.poll();
        let [Event::Watched(watched)] = &events[..] else {
            panic!("{events:?}");
        };
        // Nothing has come, and what wasn't named is still there.
        assert_eq!(*watched, all("TSLA NVDA 035420 196170"));
    }

    #[test]
    fn a_ticket_counts_once() {
        let service = SampleService::new();
        let draft = OrderDraft {
            symbol: Symbol::new("005930"),
            side: Side::Buy,
            price: OrderPrice::Market,
            size: OrderSize::Shares(dec!(1)),
        };
        service.send(Command::CheckOrder(draft));
        let id = service
            .poll()
            .into_iter()
            .find_map(|e| match e {
                Event::Ticket(t) => Some(t.id),
                _ => None,
            })
            .unwrap();
        let before = service.inner.borrow().orders.len();
        service.send(Command::ConfirmOrder(id));
        service.send(Command::ConfirmOrder(id));
        assert_eq!(service.inner.borrow().orders.len(), before + 1);
    }
}
