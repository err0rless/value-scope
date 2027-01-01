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
const STOCKS: &[(&str, &str, &str, f64, f64)] = &[
    ("005930", "삼성전자", "KOSPI", 84_300.0, 5_919.0),
    ("000660", "SK하이닉스", "KOSPI", 271_500.0, 728.0),
    ("035420", "NAVER", "KOSPI", 214_000.0, 158.0),
    ("005380", "현대차", "KOSPI", 246_500.0, 209.0),
    ("068270", "셀트리온", "KOSPI", 178_900.0, 217.0),
    ("035720", "카카오", "KOSPI", 52_700.0, 443.0),
    ("247540", "에코프로비엠", "KOSDAQ", 131_200.0, 97.0),
    ("196170", "알테오젠", "KOSDAQ", 402_500.0, 53.0),
    ("AAPL", "애플", "NASDAQ", 231.42, 14_900.0),
    ("MSFT", "마이크로소프트", "NASDAQ", 468.10, 7_430.0),
    ("NVDA", "엔비디아", "NASDAQ", 172.35, 24_400.0),
    ("GOOGL", "알파벳 A", "NASDAQ", 198.77, 12_200.0),
    ("TSLA", "테슬라", "NASDAQ", 318.04, 3_210.0),
    ("AMZN", "아마존", "NASDAQ", 224.90, 10_600.0),
    ("KO", "코카콜라", "NYSE", 69.18, 4_300.0),
    ("JPM", "JP모건", "NYSE", 287.55, 2_780.0),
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

fn find(symbol: &Symbol) -> Option<&'static (&'static str, &'static str, &'static str, f64, f64)> {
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
        Indicator::of(kind.id, &values, None, "예시", Origin::Sample)
    });
    all.collect()
}

pub fn watched() -> Vec<Symbol> {
    ["035420", "196170", "NVDA", "TSLA"].map(Symbol::new).into()
}

/// What the user of the samples owns.
pub fn portfolio(quotes: &HashMap<Symbol, Quote>) -> Portfolio {
    let owned = [
        ("005930", 42, 0.91),
        ("000660", 6, 0.78),
        ("005380", 9, 1.07),
        ("AAPL", 12, 0.84),
        ("MSFT", 5, 0.95),
        ("KO", 30, 1.02),
    ];
    let holdings = owned.into_iter().filter_map(|(symbol, quantity, paid)| {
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
            buybacks: n(income * 0.35),
            equity: None,
            shares: Some(number(shares * 1e6, 0)),
        }
    };
    let years = (0..5)
        .map(|i| {
            let scale = 0.66 + i as f64 * 0.075 + random.swing() * 0.06;
            let mut year = figures(format!("{}", 2021 + i), scale);
            year.equity = Some(number(equity * (0.72 + i as f64 * 0.06), 0));
            year
        })
        .collect::<Vec<_>>();
    let quarters = (0..8)
        .map(|i| {
            let scale = 0.2 + i as f64 * 0.008 + random.swing() * 0.02;
            figures(
                format!("{}.{:02}", 2024 + (i + 3) / 4, ((i + 3) % 4 + 1) * 3),
                scale,
            )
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
        latest: figures("최근 4분기".into(), 1.0),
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
        source: "예시 데이터".into(),
        as_of: NaiveDate::from_ymd_opt(2026, 9, 30),
        notes: vec!["화면 확인용으로 만든 수치이며 실제 재무제표가 아닙니다.".into()],
        origin: Origin::Sample,
    })
}

pub fn filings(symbol: &Symbol) -> Vec<Filing> {
    let today = now().date_naive();
    let is_kr = symbol.country() == Country::Kr;
    let rows: &[(i64, FilingKind, &str, bool)] = if is_kr {
        &[
            (0, FilingKind::Notice, "투자주의종목 지정 예고", true),
            (
                1,
                FilingKind::Earnings,
                "연결재무제표기준영업(잠정)실적(공정공시)",
                false,
            ),
            (
                4,
                FilingKind::Ownership,
                "임원ㆍ주요주주특정증권등소유상황보고서",
                false,
            ),
            (9, FilingKind::Material, "단일판매ㆍ공급계약체결", false),
            (
                16,
                FilingKind::Capital,
                "주요사항보고서(자기주식취득결정)",
                true,
            ),
            (23, FilingKind::Dividend, "현금ㆍ현물배당결정", false),
            (47, FilingKind::Periodic, "분기보고서 (2026.09)", false),
            (139, FilingKind::Periodic, "반기보고서 (2026.06)", false),
        ]
    } else {
        &[
            (1, FilingKind::Ownership, "임원·주요주주 지분 변동", false),
            (6, FilingKind::Material, "중요 계약 체결", true),
            (28, FilingKind::Earnings, "실적 발표", false),
            (31, FilingKind::Periodic, "분기 보고서", false),
            (122, FilingKind::Periodic, "분기 보고서", false),
            (214, FilingKind::Periodic, "연간 보고서", false),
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
                (_, FilingKind::Notice) => "토스증권",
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

pub fn news() -> Vec<News> {
    use Topic::*;
    /// The scope with what belongs to it.
    enum About {
        Market(Theme),
        Sector(Sector),
        Company(&'static [Sector]),
    }
    #[allow(clippy::type_complexity)]
    let rows: &[(&str, &str, i64, About, &[Topic], &[&str], u8, &[&str])] = &[
        (
            "[예시] 한국은행, 기준금리 동결… 물가 흐름 지켜보기로",
            "예시경제",
            22,
            About::Market(Theme::Rates),
            &[Economy],
            &[],
            94,
            &["기준금리", "5개 매체 보도"],
        ),
        (
            "[예시] 미국 소비자물가 예상치 부합, 달러 약세",
            "예시뉴스",
            48,
            About::Market(Theme::Growth),
            &[Economy],
            &[],
            88,
            &["소비자물가", "4개 매체 보도"],
        ),
        (
            "[예시] 반도체 수출 석 달 연속 증가",
            "예시경제",
            75,
            About::Sector(Sector::Chips),
            &[Economy, Holding],
            &["005930", "000660"],
            81,
            &["수출", "보유 종목 2개"],
        ),
        (
            "[예시] 삼성전자, 차세대 메모리 양산 일정 공개",
            "예시일보",
            96,
            About::Company(&[Sector::Chips]),
            &[Holding],
            &["005930"],
            73,
            &["보유 종목"],
        ),
        (
            "[예시] 애플, 서비스 매출 비중 확대",
            "예시뉴스",
            130,
            About::Company(&[]),
            &[Holding],
            &["AAPL"],
            62,
            &["보유 종목"],
        ),
        (
            "[예시] NAVER, 검색 서비스 개편",
            "예시테크",
            155,
            About::Company(&[]),
            &[Watched],
            &["035420"],
            58,
            &["관심 종목"],
        ),
        (
            "[예시] 엔비디아 공급망에 쏠린 눈… 거래대금 급증",
            "예시경제",
            190,
            About::Company(&[Sector::Chips]),
            &[Watched, Notable],
            &["NVDA"],
            67,
            &["관심 종목", "거래대금 상위"],
        ),
        (
            "[예시] 에코프로비엠, 공급 계약 공시 후 거래 급증",
            "예시일보",
            240,
            About::Company(&[Sector::Batteries]),
            &[Notable],
            &["247540"],
            55,
            &["신규 공시"],
        ),
        (
            "[예시] 현대차, 미국 판매 실적 발표",
            "예시뉴스",
            310,
            About::Company(&[Sector::Cars]),
            &[Holding],
            &["005380"],
            52,
            &["보유 종목"],
        ),
        (
            "[예시] 국고채 금리 하락… 3년물 2.61%",
            "예시경제",
            400,
            About::Market(Theme::Rates),
            &[Economy],
            &[],
            64,
            &["국고채"],
        ),
    ];
    rows.iter()
        .enumerate()
        .map(
            |(i, (title, publisher, minutes, about, topics, symbols, importance, reasons))| News {
                id: format!("sample-{i}"),
                title: (*title).into(),
                publisher: (*publisher).into(),
                url: String::new(),
                summary: Some("화면 확인용 예시 기사입니다. 실제 뉴스가 아닙니다.".into()),
                at: Some(now() - Duration::minutes(*minutes)),
                topics: topics.to_vec(),
                scope: match about {
                    About::Market(_) => Scope::Market,
                    About::Sector(_) => Scope::Sector,
                    About::Company(_) => Scope::Company,
                },
                theme: match about {
                    About::Market(theme) => Some(*theme),
                    _ => None,
                },
                sectors: match about {
                    About::Market(_) => Vec::new(),
                    About::Sector(sector) => vec![*sector],
                    About::Company(sectors) => sectors.to_vec(),
                },
                symbols: symbols.iter().map(|s| Symbol::new(*s)).collect(),
                importance: *importance,
                reasons: reasons.iter().map(|r| (*r).into()).collect(),
                origin: Origin::Sample,
            },
        )
        .collect()
}

pub fn notable() -> Vec<Notable> {
    use ReasonKind::*;
    let rows: &[(&str, &[(ReasonKind, &str)])] = &[
        (
            "247540",
            &[(Turnover, "거래대금 4위"), (Filing, "공급계약 공시")],
        ),
        (
            "NVDA",
            &[(Turnover, "미국 거래대금 1위"), (News, "관련 기사 12건")],
        ),
        (
            "196170",
            &[(ForeignBuying, "외국인 순매수 3위"), (Gain, "상승률 8위")],
        ),
        ("068270", &[(InstitutionBuying, "기관 순매수 2위")]),
        (
            "TSLA",
            &[(Loss, "하락률 15위"), (Turnover, "미국 거래대금 3위")],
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
            name: "하락 시 매수".into(),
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
    AiAnswer {
        tool: AiTool::Claude,
        model: Some("Sonnet 5.6".into()),
        effort: Some(AiEffort::Medium),
        summary: "예시 답변입니다. 매출과 이익이 함께 늘었지만 설비투자 부담도 커졌습니다.".into(),
        sections: vec![
            section(
                "무엇이 달라졌나",
                vec![
                    point("최근 4분기 매출이 직전 사업연도보다 늘었습니다.", &[0]),
                    point("영업이익률이 개선됐습니다.", &[0]),
                ],
            ),
            section(
                "확인할 위험",
                vec![
                    point("설비투자가 늘어 잉여현금흐름이 줄었습니다.", &[0]),
                    point("규제 관련 보도가 이어지고 있습니다.", &[1]),
                ],
            ),
        ],
        sources: vec![
            AiSource {
                title: "분기 보고서 (10-Q)".into(),
                url: Some("https://www.sec.gov/".into()),
            },
            AiSource {
                title: "예시 뉴스".into(),
                url: None,
            },
        ],
        rule,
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
            Some("하이닉스 골든크로스"),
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
            "삼성전자 손절·익절",
            "005930",
            Trigger::Bracket {
                stop_loss: dec!(76_000),
                take_profit: dec!(95_000),
            },
            Side::Sell,
            20,
            RuleState::Watching,
            &[(2, "현재가 확인: 조건 미충족")],
        ),
        rule(
            "r-2",
            "하이닉스 골든크로스",
            "000660",
            Trigger::GoldenCross {
                short: 20,
                long: 60,
            },
            Side::Buy,
            1,
            RuleState::Done,
            &[(3, "20일선이 60일선을 상향 돌파, 모의 매수 1주")],
        ),
        rule(
            "r-3",
            "엔비디아 과매도 매수",
            "NVDA",
            Trigger::RsiAtMost {
                period: 14,
                value: dec!(30),
            },
            Side::Buy,
            2,
            RuleState::Paused,
            &[(20, "일시 정지됨")],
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
                [Source::Toss, Source::Dart, Source::Sec].map(|s| Event::Link(s, Link::Missing)),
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
                        "예시 데이터에 없는 종목입니다.".into(),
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
                let found = stocks()
                    .into_iter()
                    .filter(|s| {
                        !wanted.is_empty()
                            && (s.name.to_lowercase().contains(&wanted)
                                || s.symbol.as_str().to_lowercase().contains(&wanted))
                    })
                    .collect();
                inner.events.push(Event::Found(text, found));
            }
            Command::Watch(symbol, is_on) => {
                inner.watched.retain(|s| *s != symbol);
                if is_on {
                    inner.watched.push(symbol);
                }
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
                        .then(|| "시장가 주문은 표시된 금액과 다르게 체결될 수 있습니다.".into())
                        .into_iter()
                        .collect(),
                    blocks: if amount.is_zero() {
                        vec!["수량을 입력해 주세요.".into()]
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
                inner
                    .events
                    .push(say(Tone::Done, "모의 주문 접수", &ticket.name));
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
                    "실거래를 켤 수 없음",
                    "먼저 설정에서 토스증권 키를 연결해 주세요.",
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
                    "모두 중지함",
                    "자동매매 규칙을 일시 정지했습니다.",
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
