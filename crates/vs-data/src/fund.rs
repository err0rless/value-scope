//! What American stocks and funds pay, from the daily prices of Tiingo. A fund files no figures
//! that the SEC collects, and the broker doesn't say it either.

use chrono::{Duration, NaiveDate};
use rust_decimal::Decimal;
use rust_decimal::prelude::FromPrimitive;
use serde::Deserialize;
use vs_core::{Origin, Payout, Payouts, Phrase, Secret, Symbol, phrase, tr, trf};

use crate::http::{Failure, Http, agent};

const BASE: &str = "https://api.tiingo.com/tiingo/daily";
/// Some have raised it for longer than that, but this is half a megabyte already.
const DAYS: i64 = 30 * 366;

const NO_TOKEN: Phrase = phrase(
    "Tiingo가 토큰을 받아들이지 않았습니다. 토큰을 다시 확인해 주세요.",
    "Tiingo did not accept the token. Check the token.",
);

/// What went wrong, for the user.
#[derive(Debug, PartialEq)]
pub enum Trouble {
    /// There is no such fund.
    Empty,
    Key(String),
    Other(String),
}

impl From<Failure> for Trouble {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Status(404) => Self::Empty,
            Failure::Status(401 | 403) => Self::Key(NO_TOKEN.into()),
            Failure::Status(429) => Self::Other(
                tr!(
                    "Tiingo의 무료 요청 한도를 다 썼습니다. 한 시간쯤 뒤에 다시 받습니다.",
                    "The free Tiingo requests are used up. Loading resumes in about an hour."
                )
                .into(),
            ),
            Failure::Status(code) => Self::Other(trf!(
                "Tiingo가 응답하지 않습니다 ({code}).",
                "Tiingo is not responding ({code})."
            )),
            Failure::Offline => Self::Other(
                phrase("인터넷에 연결할 수 없습니다.", "No internet connection.").into(),
            ),
            Failure::Malformed => Self::Other(
                tr!(
                    "Tiingo의 응답을 읽지 못했습니다.",
                    "Could not read the answer from Tiingo."
                )
                .into(),
            ),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Day {
    /// `2026-12-09T00:00:00.000Z`
    date: String,
    #[serde(default)]
    div_cash: f64,
    #[serde(default = "one")]
    split_factor: f64,
}

fn one() -> f64 {
    1.0
}

fn above_zero(value: f64) -> Option<Decimal> {
    Decimal::from_f64(value).filter(|v| *v > Decimal::ZERO)
}

/// Some dividends from abroad are there twice, a day or a weekend apart, once without a tax.
fn is_same(one: &Payout, next: &Payout) -> bool {
    let like = one.amount.checked_div(next.amount);
    let like = like.is_some_and(|by| by > Decimal::new(6, 1) && by < Decimal::new(16, 1));
    (next.day - one.day).num_days() <= 3 && like
}

/// It goes into a header, so nothing else may be in it.
pub fn is_plausible(key: &Secret) -> bool {
    (20..=80).contains(&key.0.len()) && key.0.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn ask(http: &Http, key: &Secret, path: &str) -> Result<Vec<u8>, Trouble> {
    let url = format!("{BASE}/{path}");
    Ok(http.get_as(&url, &agent(""), &format!("Token {}", key.0))?)
}

/// Whether the token works.
pub fn check(http: &Http, key: &Secret) -> Result<(), Trouble> {
    ask(http, key, "SPY").map(|_| ())
}

pub fn load(
    http: &Http,
    key: &Secret,
    symbol: &Symbol,
    today: NaiveDate,
) -> Result<Payouts, Trouble> {
    let ticker = symbol.as_str().replace(['.', '/'], "-");
    if !ticker
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(Trouble::Empty);
    }
    let from = today - Duration::days(DAYS);
    let path = format!("{ticker}/prices?startDate={from}&columns=date,divCash,splitFactor");
    read(symbol, &ask(http, key, &path)?)
}

fn read(symbol: &Symbol, bytes: &[u8]) -> Result<Payouts, Trouble> {
    let days: Vec<Day> = serde_json::from_slice(bytes).map_err(|_| Failure::Malformed)?;
    let day = |day: &Day| day.date.get(..10)?.parse::<NaiveDate>().ok();
    let since = days.first().ok_or(Trouble::Empty)?;
    let since = day(since).ok_or(Failure::Malformed)?;
    // Who had one share then has more of them now.
    let mut split = Decimal::ONE;
    let mut paid = Vec::new();
    for known in days.iter().rev() {
        if let Some(cash) = above_zero(known.div_cash)
            && let Some(amount) = cash.checked_div(split)
        {
            paid.push(Payout {
                day: day(known).ok_or(Failure::Malformed)?,
                paid_on: None,
                amount: amount.round_dp(6).normalize(),
            });
        }
        if let Some(factor) = above_zero(known.split_factor) {
            split = split.checked_mul(factor).ok_or(Failure::Malformed)?;
        }
    }
    paid.reverse();
    paid.dedup_by(|next, last| {
        let is_twice = is_same(last, next);
        if is_twice {
            // The later one is what the company told.
            std::mem::swap(last, next);
        }
        is_twice
    });
    Ok(Payouts {
        symbol: symbol.clone(),
        since,
        paid,
        source: "Tiingo".into(),
        origin: Origin::Live,
    })
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;

    #[test]
    fn what_was_paid_is_as_after_the_splits_since_then() {
        let text = r#"[
            {"date":"2024-09-24T00:00:00.000Z","divCash":0.0,"splitFactor":1.0},
            {"date":"2024-09-25T00:00:00.000Z","divCash":0.7545,"splitFactor":1.0},
            {"date":"2024-10-11T00:00:00.000Z","divCash":0.0,"splitFactor":3.0},
            {"date":"2024-12-11T00:00:00.000Z","divCash":0.2645,"splitFactor":1.0}]"#;
        let fund = read(&Symbol::new("SCHD"), text.as_bytes()).unwrap();
        assert_eq!(fund.since.to_string(), "2024-09-24");
        let paid = fund.paid.iter().map(|p| (p.day.to_string(), p.amount));
        let wanted = [("2024-09-25", dec!(0.2515)), ("2024-12-11", dec!(0.2645))];
        assert!(paid.eq(wanted.map(|(day, amount)| (day.to_owned(), amount))));
        assert_eq!(read(&Symbol::new("X"), b"[]"), Err(Trouble::Empty));
        let words = br#"{"detail":"no"}"#;
        assert!(matches!(
            read(&Symbol::new("X"), words),
            Err(Trouble::Other(_))
        ));
    }

    #[test]
    fn what_is_there_twice_counts_once() {
        let text = r#"[
            {"date":"2025-02-10T00:00:00.000Z","divCash":1.347686,"splitFactor":1.0},
            {"date":"2025-02-11T00:00:00.000Z","divCash":1.570464,"splitFactor":1.0},
            {"date":"2025-04-25T00:00:00.000Z","divCash":1.631409,"splitFactor":1.0},
            {"date":"2025-04-28T00:00:00.000Z","divCash":2.090608,"splitFactor":1.0},
            {"date":"2025-04-29T00:00:00.000Z","divCash":15.0,"splitFactor":1.0}]"#;
        let found = read(&Symbol::new("ASML"), text.as_bytes()).unwrap();
        let amounts: Vec<Decimal> = found.paid.iter().map(|p| p.amount).collect();
        assert_eq!(amounts, [dec!(1.570464), dec!(2.090608), dec!(15)]);
    }

    #[test]
    fn only_what_looks_like_a_token_goes_into_a_header() {
        assert!(is_plausible(&Secret(
            "0123456789abcdef0123456789abcdef01234567".into()
        )));
        for key in ["", "abc", "0123456789abcdef0123\r\nHost: x0000"] {
            assert!(!is_plausible(&Secret(key.into())), "{key}");
        }
    }

    /// `VS_FUND_KEY=… VS_STOCKS="SCHD=30 TFLO=50" cargo test -p vs-data real_funds -- --ignored --nocapture`
    #[test]
    #[ignore = "uses the internet"]
    fn real_funds() {
        let var = |name| std::env::var(name).unwrap();
        let (http, key) = (Http::new(), Secret(var("VS_FUND_KEY").trim().into()));
        check(&http, &key).unwrap();
        let today = crate::newsroom::now().date_naive();
        for stock in var("VS_STOCKS").split(' ') {
            let (symbol, price) = stock.split_once('=').unwrap();
            let fund = load(&http, &key, &Symbol::new(symbol), today);
            let Ok(fund) = fund else {
                println!("{symbol}: {fund:?}");
                continue;
            };
            let price = price.parse().unwrap();
            let year = fund.year(today).map(<[Payout]>::len);
            let counts = (0..365 * 4).filter_map(|i| fund.year(today - Duration::days(i)));
            let mut counts: Vec<usize> = counts.map(<[Payout]>::len).collect();
            counts.sort();
            counts.dedup();
            println!(
                "{symbol}: yield {:?}, {year:?} in a year, {counts:?} before, since {}, last {:?}",
                fund.yield_at(today, price),
                fund.since,
                fund.paid.last()
            );
        }
        let wrong = Secret("0".repeat(40));
        assert_eq!(check(&http, &wrong), Err(Trouble::Key(NO_TOKEN.into())));
    }
}
