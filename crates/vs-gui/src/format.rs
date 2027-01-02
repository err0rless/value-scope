//! Numbers, money and times as investors read them in the language that is spoken. What the user has is written by
//! [`own`], and the figures that stocks are found by are written and read by [`metric`].

pub mod metric;
pub mod own;

use std::borrow::Cow;

use vs_core::chrono::{Datelike, NaiveDate, Timelike};
use vs_core::rust_decimal::prelude::ToPrimitive;
use vs_core::{
    Country, Currency, Decimal, Language, OrderPrice, Side, Symbol, Time, is_english, language, tr,
    trf,
};

/// Instead of a hyphen, which is too short for a sign.
pub const MINUS: &str = "\u{2212}";
/// Where a number is unknown.
pub const UNKNOWN: &str = "–";

/// For drawing only, never for money.
pub fn float(value: Decimal) -> f64 {
    value.to_f64().unwrap_or(0.0)
}

/// `1,234,567.8`, without a sign.
fn grouped(value: Decimal, places: u32, keeps_zeros: bool) -> String {
    let value = value.abs().round_dp(places);
    let text = if keeps_zeros {
        format!("{value:.0$}", places as usize)
    } else {
        value.normalize().to_string()
    };
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut result = String::with_capacity(text.len() + whole.len() / 3);
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(digit);
    }
    if !part.is_empty() {
        result.push('.');
        result.push_str(part);
    }
    result
}

/// Nothing below the last place counts as negative.
fn sign(value: Decimal, places: u32) -> &'static str {
    let value = value.round_dp(places);
    if value.is_zero() || value.is_sign_positive() {
        ""
    } else {
        MINUS
    }
}

fn plus(value: Decimal, places: u32) -> &'static str {
    let value = value.round_dp(places);
    if value.is_zero() {
        ""
    } else if value.is_sign_positive() {
        "+"
    } else {
        MINUS
    }
}

/// How many places a price in dollars has. Very cheap stocks need more.
fn cents(value: Decimal) -> u32 {
    let value = value.abs();
    if value.is_zero() || value >= Decimal::ONE {
        2
    } else if value >= Decimal::new(1, 2) {
        4
    } else {
        6
    }
}

fn places(currency: Currency, value: Decimal) -> u32 {
    match currency {
        Currency::Krw => 0,
        Currency::Usd => cents(value),
    }
}

fn unsigned(currency: Currency, value: Decimal, places: u32) -> String {
    let number = grouped(value, places, true);
    match currency {
        Currency::Krw => trf!("{number}원"),
        Currency::Usd => format!("${number}"),
    }
}

/// A price, `84,300원` (`₩84,300`) or `$231.42`. Very low ones have more places.
pub fn money(currency: Currency, value: Decimal) -> String {
    let places = places(currency, value);
    let number = unsigned(currency, value, places);
    format!("{}{number}", sign(value, places))
}

/// By how much a price has changed in either direction, `1,200원`. It has the places of the
/// price, as a change of 44 cents is no reason for more of them.
pub fn change(currency: Currency, change: Decimal, price: Decimal) -> String {
    unsigned(currency, change.abs(), places(currency, price))
}

/// The number of a price without its currency, for a column of them.
pub fn price(currency: Currency, value: Decimal) -> String {
    let places = places(currency, value);
    format!("{}{}", sign(value, places), grouped(value, places, true))
}

/// The places that amounts for a share need to stand below each other. Often they are only some
/// cents, of which every part counts.
pub fn cent_parts(currency: Currency, values: impl IntoIterator<Item = Decimal>) -> u32 {
    let needed = |value: Decimal| {
        let value = value.abs();
        if value.is_zero() || value >= Decimal::ONE {
            return 2;
        }
        let places = if value < Decimal::new(1, 4) { 6 } else { 4 };
        value.round_dp(places).normalize().scale().max(2)
    };
    match currency {
        Currency::Krw => 0,
        Currency::Usd => values.into_iter().map(needed).max().unwrap_or(2),
    }
}

/// What a share gets, `361원`, `$1.47` or `$0.0775`.
pub fn per_share(currency: Currency, value: Decimal) -> String {
    per_share_at(currency, value, cent_parts(currency, [value]))
}

/// The same with the places of the others around it.
pub fn per_share_at(currency: Currency, value: Decimal, places: u32) -> String {
    let number = unsigned(currency, value, places);
    format!("{}{number}", sign(value, places))
}

/// What somebody typed. Commas, spaces and currencies are fine.
pub fn parse(text: &str) -> Option<Decimal> {
    let text: String = text
        .chars()
        .filter(|c| !matches!(c, ',' | ' ' | '원' | '₩' | '$' | '주' | '%'))
        .collect();
    let value: Decimal = text.parse().ok()?;
    (!value.is_sign_negative() || value.is_zero()).then_some(value.abs())
}

/// A large number with its unit: `499조`, `3,251억`, `12.4만`, or `499T`, `325B`, `124K`.
fn with_unit(value: Decimal) -> String {
    const KOREAN: [(u128, &str); 4] = [
        (10_000_000_000_000_000, "경"),
        (1_000_000_000_000, "조"),
        (100_000_000, "억"),
        (10_000, "만"),
    ];
    const ENGLISH: [(u128, &str); 4] = [
        (1_000_000_000_000, "T"),
        (1_000_000_000, "B"),
        (1_000_000, "M"),
        (1_000, "K"),
    ];
    // How many of a unit are one of the next.
    let (units, step) = match language() {
        Language::Korean => (KOREAN, 10_000),
        Language::English => (ENGLISH, 1_000),
    };
    let size = value.abs();
    for (i, (unit, name)) in units.into_iter().enumerate() {
        let unit = Decimal::from(unit);
        if size < unit {
            continue;
        }
        let share = size / unit;
        // About three digits say enough.
        let places = match () {
            _ if share >= Decimal::from(100) => 0,
            _ if share >= Decimal::from(10) => 1,
            _ => 2,
        };
        // 9,999.6억 is 1조.
        if share.round_dp(places) >= Decimal::from(step) && i > 0 {
            return format!("1{}", units[i - 1].1);
        }
        return format!("{}{name}", grouped(share, places, false));
    }
    let places = if size >= Decimal::from(100) { 0 } else { 2 };
    grouped(size, places, false)
}

/// A large sum: `499조원`, `$3.45조`.
pub fn amount(currency: Currency, value: Decimal) -> String {
    let minus = sign(value, 2);
    match currency {
        Currency::Krw => trf!("{minus}{}원", with_unit(value)),
        Currency::Usd => format!("{minus}${}", with_unit(value)),
    }
}

/// A number of shares in a tight place: `1,234만`.
pub fn count(value: Decimal) -> String {
    format!("{}{}", sign(value, 2), with_unit(value))
}

/// A number of shares without its unit: `1,234`, `1.2345`.
pub fn quantity(value: Decimal) -> String {
    format!("{}{}", sign(value, 6), grouped(value, 6, false))
}

/// 0.0123 is `+1.23%`.
pub fn signed_percent(rate: Decimal) -> String {
    let percent = percent_of(rate);
    let places = percent_places(percent);
    format!(
        "{}{}%",
        plus(percent, places),
        grouped(percent, places, true)
    )
}

/// How much a company has grown: 0.123 is `+12.3%`.
pub fn growth(rate: Decimal) -> String {
    let percent = percent_of(rate);
    let sign = plus(percent, percent_places(percent).min(1));
    format!("{sign}{}", self::percent(rate.abs()))
}

/// 0.123 is `12.3%`.
pub fn percent(rate: Decimal) -> String {
    let percent = percent_of(rate);
    let places = percent_places(percent).min(1);
    format!(
        "{}{}%",
        sign(percent, places),
        grouped(percent, places, true)
    )
}

/// 0.0123 is `1.23%`, for small ones.
pub fn percent_fine(rate: Decimal) -> String {
    let percent = percent_of(rate);
    let places = percent_places(percent);
    format!(
        "{}{}%",
        sign(percent, places),
        grouped(percent, places, true)
    )
}

/// What a price brings in a year: 0.0123 is `1.23%`. Nothing at all is no small amount, but `0%`.
pub fn dividend_yield(rate: Decimal) -> String {
    match rate.is_zero() {
        true => "0%".into(),
        false => percent_fine(rate),
    }
}

fn percent_of(rate: Decimal) -> Decimal {
    rate.checked_mul(Decimal::from(100)).unwrap_or(rate)
}

/// The places of 12,345.67 % say nothing any more.
fn percent_places(percent: Decimal) -> u32 {
    if percent.abs() >= Decimal::from(1000) {
        0
    } else {
        2
    }
}

/// How many times something is another: `12.34배`.
pub fn times(value: Decimal) -> String {
    let places = if value.abs() >= Decimal::from(100) {
        0
    } else {
        2
    };
    let number = number(value, places);
    trf!("{number}배")
}

pub fn index(value: Decimal) -> String {
    number(value, 2)
}

/// `1,384.20`, always with that many places.
pub fn number(value: Decimal, places: u32) -> String {
    format!("{}{}", sign(value, places), grouped(value, places, true))
}

/// `1,350` or `4.2`, with no more places than it needs. For a scale.
pub fn plain(value: Decimal) -> String {
    format!("{}{}", sign(value, 4), grouped(value, 4, false))
}

/// `3분 전`, `2시간 전`, `어제 14:20`, `12월 3일`.
pub fn ago(now: Time, at: Time) -> String {
    let now = now.with_timezone(at.offset());
    let passed = now - at;
    let days = (now.date_naive() - at.date_naive()).num_days();
    match passed.num_minutes() {
        ..0 => format!("{} {}", day(now.date_naive(), at.date_naive()), clock(at)),
        0 => tr!("방금").into(),
        minutes @ 1..60 => trf!("{minutes}분 전"),
        minutes if days == 0 || minutes < 6 * 60 => {
            let hours = minutes / 60;
            trf!("{hours}시간 전")
        }
        _ if days == 1 => trf!("어제 {}", clock(at)),
        _ => day(now.date_naive(), at.date_naive()),
    }
}

pub fn clock(at: Time) -> String {
    format!("{:02}:{:02}", at.hour(), at.minute())
}

/// `오늘`, `어제`, `12월 3일`, `2025년 12월 3일`.
pub fn day(today: NaiveDate, date: NaiveDate) -> String {
    match (today - date).num_days() {
        0 => tr!("오늘").into(),
        1 => tr!("어제").into(),
        _ if today.year() == date.year() || (0..180).contains(&(today - date).num_days()) => {
            month_day(date)
        }
        _ => full_day(date),
    }
}

/// How long something has lasted, in whole months: `4년 3개월`, `5년`, `11개월`.
pub fn duration(from: NaiveDate, to: NaiveDate) -> String {
    let months = |day: NaiveDate| day.year() * 12 + day.month0() as i32;
    // Two weeks more make another month.
    let days = to.day() as i32 - from.day() as i32;
    let rest = i32::from(days > 15) - i32::from(days < -15);
    let all = (months(to) - months(from) + rest).max(1);
    match (all / 12, all % 12) {
        (0, months) => trf!("{months}개월"),
        (years, 0) => trf!("{years}년" as short),
        (years, months) => trf!("{years}년 {months}개월"),
    }
}

/// `12월 3일`, `Dec 3`.
pub fn month_day(date: NaiveDate) -> String {
    let (month, day) = (date.month(), date.day());
    match language() {
        Language::Korean => format!("{month}월 {day}일"),
        Language::English => format!("{} {day}", self::month(month)),
    }
}

/// `12월`, `Dec`.
pub fn month(month: u32) -> String {
    const NAMES: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    match language() {
        Language::Korean => format!("{month}월"),
        Language::English => NAMES[(month.clamp(1, 12) - 1) as usize].into(),
    }
}

/// `2026년 12월`, `Dec 2026`.
pub fn year_month(date: NaiveDate) -> String {
    let (year, month) = (date.year(), month(date.month()));
    trf!("{year}년 {month}")
}

/// The period of a report as it is read: `2026.09`, which is `Sep 2026` in English. What has no
/// month stays.
pub fn period_name(period: &str) -> Cow<'_, str> {
    let parts = period.split_once('.').filter(|_| is_english());
    let month = parts.and_then(|(year, month)| Some((year, month.parse().ok()?)));
    match month {
        Some((year, month @ 1..=12)) => format!("{} {year}", self::month(month)).into(),
        _ => period.into(),
    }
}

/// `2026년 12월 3일`, `Dec 3, 2026`.
pub fn full_day(date: NaiveDate) -> String {
    let (year, day) = (date.year(), month_day(date));
    trf!("{year}년 {day}")
}

/// `2026.12.31`, `2026-12-31`.
pub fn short_day(date: NaiveDate) -> String {
    let (year, month, day) = (date.year(), date.month(), date.day());
    trf!("{year}.{month:02}.{day:02}")
}

/// `s` behind what there isn't exactly one of: `1 share`, `2 shares`. Korean needs nothing.
pub fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// What people call the exchange that the broker names. One that is new stays as it is.
pub fn exchange(market: &str) -> &str {
    match market {
        "KOSPI" => tr!("코스피"),
        "KOSDAQ" => tr!("코스닥"),
        "KR_ETC" => tr!("국내 기타"),
        "NASDAQ" => tr!("나스닥"),
        "NYSE" => tr!("뉴욕증권거래소"),
        "AMEX" => tr!("아멕스"),
        "US_ETC" => tr!("미국 기타"),
        other => other,
    }
}

pub fn side(side: Side) -> &'static str {
    match side {
        Side::Buy => tr!("매수"),
        Side::Sell => tr!("매도"),
    }
}

pub fn order_price(currency: Currency, price: OrderPrice) -> String {
    match price {
        OrderPrice::Limit(price) => money(currency, price),
        OrderPrice::Market => tr!("시장가").into(),
    }
}

/// The step between two prices that the exchange accepts.
pub fn tick(symbol: &Symbol, is_etf: bool, price: Decimal) -> Decimal {
    match symbol.country() {
        Country::Us if price < Decimal::ONE => Decimal::new(1, 4),
        Country::Us => Decimal::new(1, 2),
        Country::Kr => {
            let steps: &[(i64, i64)] = if is_etf {
                &[(2_000, 1)]
            } else {
                &[
                    (2_000, 1),
                    (5_000, 5),
                    (20_000, 10),
                    (50_000, 50),
                    (200_000, 100),
                    (500_000, 500),
                ]
            };
            let last = if is_etf { 5 } else { 1_000 };
            let step = steps.iter().find(|(below, _)| price < (*below).into());
            step.map_or(last, |(_, step)| *step).into()
        }
    }
}

/// The closest price that the exchange accepts.
pub fn on_tick(symbol: &Symbol, is_etf: bool, price: Decimal) -> Decimal {
    let step = tick(symbol, is_etf, price);
    let steps = price.checked_div(step).map(|steps| steps.round());
    // Somebody may type a price with more digits than can be counted in steps.
    let near = steps.and_then(|steps| steps.checked_mul(step));
    near.unwrap_or(price)
}

/// `이`/`가`, `을`/`를` and so on, after a word. Words in Latin letters are read by their
/// last letter.
pub fn particle(word: &str, with_final: &'static str, without: &'static str) -> &'static str {
    let last = word.chars().rfind(|c| c.is_alphanumeric());
    let has_final = match last {
        Some(c @ '가'..='힣') => (c as u32 - '가' as u32) % 28 != 0,
        Some(c) if c.is_ascii_digit() => matches!(c, '0' | '1' | '3' | '6' | '7' | '8'),
        Some(c) => matches!(c.to_ascii_lowercase(), 'l' | 'm' | 'n' | 'r'),
        None => false,
    };
    if has_final { with_final } else { without }
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;

    use super::*;

    #[test]
    fn money_has_signs_and_commas() {
        assert_eq!(money(Currency::Krw, dec!(84300)), "84,300원");
        assert_eq!(money(Currency::Usd, dec!(-1231.4)), "−$1,231.40");
        assert_eq!(money(Currency::Usd, dec!(0.000123)), "$0.000123");
        assert_eq!(change(Currency::Krw, dec!(0.2), dec!(84300)), "0원");
        assert_eq!(change(Currency::Krw, dec!(1200), dec!(84300)), "1,200원");
        assert_eq!(change(Currency::Usd, dec!(-0.44), dec!(172.35)), "$0.44");
        assert_eq!(change(Currency::Usd, dec!(-0.0012), dec!(0.31)), "$0.0012");
        assert_eq!(signed_percent(dec!(-0.01234)), "−1.23%");
        assert_eq!(signed_percent(dec!(-0.000001)), "0.00%");
    }

    #[test]
    fn what_a_share_gets_has_every_part_of_a_cent() {
        let usd = |value| per_share(Currency::Usd, value);
        assert_eq!(usd(dec!(1.4749)), "$1.47");
        assert_eq!(usd(dec!(0.51)), "$0.51");
        assert_eq!(usd(dec!(0.0775)), "$0.0775");
        assert_eq!(usd(dec!(0.4)), "$0.40");
        assert_eq!(usd(dec!(0.00003)), "$0.00003");
        assert_eq!(usd(dec!(0)), "$0.00");
        assert_eq!(per_share(Currency::Krw, dec!(361.4)), "361원");
        // Below each other they have the same number of places.
        let all = [dec!(0.485), dec!(0.51), dec!(1.02)];
        let places = cent_parts(Currency::Usd, all);
        let all = all.map(|value| per_share_at(Currency::Usd, value, places));
        assert_eq!(all, ["$0.485", "$0.510", "$1.020"]);
        assert_eq!(cent_parts(Currency::Krw, [dec!(0.5)]), 0);
    }

    #[test]
    fn growth_has_a_sign_and_one_place() {
        assert_eq!(growth(dec!(0.1234)), "+12.3%");
        assert_eq!(growth(dec!(-0.25)), "−25.0%");
        assert_eq!(growth(dec!(0.0001)), "0.0%");
        assert_eq!(growth(dec!(123.456)), "+12,346%");
    }

    #[test]
    fn multiples_stand_below_each_other() {
        assert_eq!(times(dec!(32.567)), "32.57배");
        assert_eq!(times(dec!(2.9)), "2.90배");
        assert_eq!(times(dec!(-0.4)), "−0.40배");
        assert_eq!(times(dec!(1234.5)), "1,234배");
    }

    #[test]
    fn a_duration_is_told_in_years_and_months() {
        let day = |text: &str| text.parse::<NaiveDate>().unwrap();
        let of = |from, to| duration(day(from), day(to));
        assert_eq!(of("2022-10-03", "2026-12-31"), "4년 3개월");
        assert_eq!(of("2022-01-03", "2026-12-31"), "5년");
        assert_eq!(of("2021-12-31", "2026-12-31"), "5년");
        assert_eq!(of("2026-01-31", "2026-12-30"), "11개월");
        assert_eq!(of("2026-12-30", "2026-12-31"), "1개월");
    }

    #[test]
    fn large_numbers_have_korean_units() {
        assert_eq!(amount(Currency::Krw, dec!(498971700000000)), "499조원");
        assert_eq!(amount(Currency::Krw, dec!(325100000000)), "3,251억원");
        assert_eq!(amount(Currency::Krw, dec!(999960000000)), "1조원");
        assert_eq!(amount(Currency::Usd, dec!(3447158000000)), "$3.45조");
        assert_eq!(amount(Currency::Krw, dec!(-123400)), "−12.3만원");
        assert_eq!(count(Decimal::MAX), "7,922,816,251,426경");
        assert_eq!(count(dec!(0)), "0");
    }

    #[test]
    fn everything_has_an_english_form() {
        vs_core::speak_here(Language::English);
        assert_eq!(money(Currency::Krw, dec!(-84300)), "−₩84,300");
        assert_eq!(amount(Currency::Krw, dec!(498971700000000)), "₩499T");
        assert_eq!(amount(Currency::Usd, dec!(999960000000)), "$1T");
        assert_eq!(amount(Currency::Usd, dec!(-123400)), "−$123K");
        assert_eq!(count(dec!(1234)), "1.23K");
        assert_eq!(times(dec!(-2.9)), "−2.90x");
        assert_eq!(parse("₩84,300"), Some(dec!(84300)));
        let day = |text: &str| text.parse::<NaiveDate>().unwrap();
        let (from, to) = (day("2022-10-03"), day("2026-12-31"));
        assert_eq!(duration(from, to), "4 yr 3 mo");
        assert_eq!(self::day(to, from), "Oct 3, 2022");
        assert_eq!(self::day(to, day("2026-12-03")), "Dec 3");
        assert_eq!(year_month(to), "Dec 2026");
        assert_eq!(period_name("2026.09"), "Sep 2026");
        assert_eq!(period_name("2025"), "2025");
        assert_eq!(short_day(to), "2026-12-31");
    }

    #[test]
    fn what_is_typed_is_understood() {
        assert_eq!(parse(" 84,300원"), Some(dec!(84300)));
        assert_eq!(parse("$1.50"), Some(dec!(1.50)));
        assert_eq!(parse("-3"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse("1.2.3"), None);
    }

    #[test]
    fn prices_follow_the_steps_of_the_exchange() {
        let samsung = Symbol::new("005930");
        assert_eq!(on_tick(&samsung, false, dec!(84333)), dec!(84300));
        assert_eq!(on_tick(&samsung, true, dec!(84333)), dec!(84335));
        let apple = Symbol::new("AAPL");
        assert_eq!(tick(&apple, false, dec!(231)), dec!(0.01));
        assert_eq!(on_tick(&apple, false, dec!(231.126)), dec!(231.13));
        // Nobody accepts that much, but it can be typed.
        for symbol in [&samsung, &apple] {
            let price = parse(&"9".repeat(28)).unwrap();
            assert!(on_tick(symbol, false, price) >= price, "{symbol}");
        }
    }

    #[test]
    fn particles_fit_the_word() {
        assert_eq!(particle("삼성전자", "이", "가"), "가");
        assert_eq!(particle("카카오뱅크", "을", "를"), "를");
        assert_eq!(particle("애플", "이", "가"), "이");
    }
}
