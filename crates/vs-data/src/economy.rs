//! Exchange rates, yields and statistics from the offices that publish them. None of them
//! needs a key. They are daily or monthly, except for currencies. Other live values come from
//! the broker.

use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use rust_decimal::{Decimal, dec};
use vs_core::chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use vs_core::{Command, Event, INDICATORS, Indicator, Origin};

use crate::company::Cache;
use crate::http::{Failure, Http, agent};
use crate::newsroom::now;
use crate::{Emit, Input};

const MINUTE: Duration = Duration::from_secs(60);
/// Daily values. A new one may come at any hour, as they are from several time zones.
const DAILY: Duration = Duration::from_secs(60 * 60);
/// Without a key the statistics office answers 25 questions a day. So its answers are kept in a
/// file, or they would be used up after some starts of the app.
const MONTHLY: Duration = Duration::from_secs(12 * 60 * 60);
const STATISTICS: &str = "statistics";
/// Old ones are better than none, as they say of which month they are.
const STATISTICS_LAST: Duration = Duration::from_secs(60 * 24 * 60 * 60);

const DAILY_CURRENCIES: &str = "유럽중앙은행";
const LIVE_CURRENCIES: &str = "Coinbase";
/// Without an answer for so long a live rate isn't one any more, and the daily one is shown.
const LIVE_LASTS: Duration = Duration::from_secs(10 * 60);

/// Values by day with the newest last, by indicator.
type Found = Vec<(&'static str, Vec<(NaiveDate, Decimal)>)>;
type Ask = fn(&Http, NaiveDate) -> Result<Found, Failure>;

struct Office {
    name: &'static str,
    ask: Ask,
    every: Duration,
}

const OFFICES: [Office; 6] = [
    Office {
        name: DAILY_CURRENCIES,
        ask: currencies,
        every: DAILY,
    },
    Office {
        name: LIVE_CURRENCIES,
        ask: live_currencies,
        every: MINUTE,
    },
    Office {
        name: "미국 재무부",
        ask: yields,
        every: DAILY,
    },
    Office {
        name: "뉴욕 연방준비은행",
        ask: policy_rate,
        every: DAILY,
    },
    Office {
        name: "Cboe",
        ask: volatility,
        every: DAILY,
    },
    Office {
        name: "미국 노동통계국",
        ask: statistics,
        every: MONTHLY,
    },
];

pub fn run(cache: &Cache, inbox: &Receiver<Input>, emit: &Emit) {
    let http = Http::new();
    let mut known: HashMap<&str, Found> = HashMap::new();
    let mut shown = Vec::new();
    let mut next = [Instant::now(); OFFICES.len()];
    let mut asked: [Option<Instant>; OFFICES.len()] = [None; OFFICES.len()];
    let mut live_at = Instant::now();
    if let Some(found) = cache.get(STATISTICS, STATISTICS_LAST).map(named)
        && let Some(i) = OFFICES.iter().position(|office| office.every == MONTHLY)
    {
        let age = cache.age(STATISTICS).unwrap_or(MONTHLY);
        next[i] += MONTHLY.saturating_sub(age);
        known.insert(OFFICES[i].name, found);
    }
    loop {
        for (i, office) in OFFICES.iter().enumerate() {
            if Instant::now() < next[i] {
                continue;
            }
            let found = (office.ask)(&http, now().date_naive());
            let is_live = office.name == LIVE_CURRENCIES;
            asked[i] = Some(Instant::now());
            next[i] = Instant::now() + office.every;
            if let Ok(found) = found {
                if office.every == MONTHLY {
                    cache.put(STATISTICS, &found);
                }
                known.insert(office.name, found);
                if is_live {
                    live_at = Instant::now();
                }
            } else {
                // What was known before stays, and it says of which day it is.
                next[i] = Instant::now()
                    + match office.every {
                        // Maybe it has no more answers for today.
                        MONTHLY => 120 * MINUTE,
                        every => every.min(10 * MINUTE),
                    };
                if is_live && live_at.elapsed() > LIVE_LASTS {
                    known.remove(office.name);
                }
            }
            let all = indicators(&known);
            if all != shown {
                shown.clone_from(&all);
                emit(Event::Indicators(all));
            }
        }
        match inbox.recv_timeout(MINUTE) {
            Ok(Input::Command(Command::Refresh)) => {
                for (i, office) in OFFICES.iter().enumerate() {
                    let age = asked[i].map_or(Duration::MAX, |at| at.elapsed());
                    if office.every == DAILY && age > 5 * MINUTE {
                        next[i] = Instant::now();
                    }
                }
            }
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// The same from a file, without what the app doesn't know any more.
fn named(found: Vec<(String, Vec<(NaiveDate, Decimal)>)>) -> Found {
    let found = found.into_iter().filter_map(|(id, values)| {
        let kind = INDICATORS.iter().find(|kind| kind.id == id)?;
        Some((kind.id, values))
    });
    found.collect()
}

/// Everything that is known. A live rate follows the daily ones of the days before.
fn indicators(known: &HashMap<&str, Found>) -> Vec<Indicator> {
    let live = known.get(LIVE_CURRENCIES);
    let mut all: HashMap<&str, Indicator> = HashMap::new();
    for (name, found) in known.iter().filter(|(name, _)| **name != LIVE_CURRENCIES) {
        let found = found.iter().filter_map(|(id, values)| {
            let indicator = Indicator::of(id, values, None, name, Origin::Live)?;
            Some((*id, indicator))
        });
        all.extend(found);
    }
    for (id, newest) in live.into_iter().flatten() {
        let Some((today, _)) = newest.first() else {
            continue;
        };
        let daily = known.get(DAILY_CURRENCIES).into_iter().flatten();
        let daily = daily.filter(|(other, _)| other == id);
        let before = daily.flat_map(|(_, values)| values);
        let before = before.filter(|(day, _)| day < today);
        let values: Vec<_> = before.chain(newest).copied().collect();
        if let Some(indicator) = Indicator::of(id, &values, None, LIVE_CURRENCIES, Origin::Live) {
            all.insert(id, indicator);
        }
    }
    let mut all: Vec<Indicator> = all.into_values().collect();
    all.sort_by_key(Indicator::rank);
    all
}

fn text(http: &Http, url: &str) -> Result<String, Failure> {
    let bytes = http.get(url, &agent(""))?;
    String::from_utf8(bytes).map_err(|_| Failure::Malformed)
}

fn some(found: Found) -> Result<Found, Failure> {
    let is_empty = found.iter().all(|(_, values)| values.is_empty());
    if is_empty {
        Err(Failure::Malformed)
    } else {
        Ok(found)
    }
}

fn currencies(http: &Http, today: NaiveDate) -> Result<Found, Failure> {
    let from = today - Months::new(12);
    let url = format!(
        "https://data-api.ecb.europa.eu/service/data/EXR/D.USD+KRW+JPY+CNY+GBP.EUR.SP00.A\
         ?startPeriod={from}&format=csvdata&detail=dataonly"
    );
    some(read_currencies(&text(http, &url)?))
}

/// The rates of this minute, without a key.
fn live_currencies(http: &Http, today: NaiveDate) -> Result<Found, Failure> {
    let url = "https://api.coinbase.com/v2/exchange-rates?currency=EUR";
    some(read_live_currencies(&text(http, url)?, today))
}

fn read_live_currencies(text: &str, today: NaiveDate) -> Found {
    let answer: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let rates = ["USD", "KRW", "JPY", "CNY", "GBP"].into_iter();
    let rates = rates.filter_map(|currency| {
        let rate = Decimal::from_str(answer["data"]["rates"][currency].as_str()?).ok()?;
        (rate > Decimal::ZERO).then_some((currency, rate))
    });
    // Nobody trades on a weekend, so the rate is still that of Friday.
    let closed = match today.weekday() {
        Weekday::Sat => 1,
        Weekday::Sun => 2,
        _ => 0,
    };
    pairs(&BTreeMap::from([(
        today - Days::new(closed),
        rates.collect(),
    )]))
}

fn read_currencies(text: &str) -> Found {
    let mut days: BTreeMap<NaiveDate, HashMap<&str, Decimal>> = BTreeMap::new();
    for line in text.lines() {
        let cells: Vec<&str> = line.split(',').collect();
        if let [_, _, currency, .., day, rate] = cells[..]
            && let (Ok(day), Ok(rate)) = (day.parse(), Decimal::from_str(rate))
            && rate > Decimal::ZERO
        {
            days.entry(day).or_default().insert(currency, rate);
        }
    }
    pairs(&days)
}

/// All rates are for one euro, so those between others are a division away.
fn pairs(days: &BTreeMap<NaiveDate, HashMap<&str, Decimal>>) -> Found {
    let pair = |base: &str, other: &str, units: Decimal, places: u32| {
        let of = |rates: &HashMap<&str, Decimal>, currency: &str| match currency {
            "EUR" => Some(Decimal::ONE),
            _ => rates.get(currency).copied(),
        };
        let values = days.iter().filter_map(|(day, rates)| {
            let rate = of(rates, other)? / of(rates, base)? * units;
            Some((*day, rate.round_dp(places)))
        });
        values.collect::<Vec<_>>()
    };
    vec![
        ("USDKRW", pair("USD", "KRW", dec!(1), 2)),
        ("JPYKRW", pair("JPY", "KRW", dec!(100), 2)),
        ("EURKRW", pair("EUR", "KRW", dec!(1), 2)),
        ("CNYKRW", pair("CNY", "KRW", dec!(1), 2)),
        ("GBPKRW", pair("GBP", "KRW", dec!(1), 2)),
        ("USDJPY", pair("USD", "JPY", dec!(1), 2)),
        ("EURUSD", pair("EUR", "USD", dec!(1), 4)),
    ]
}

fn yields(http: &Http, today: NaiveDate) -> Result<Found, Failure> {
    let of = |year: i32| {
        let url = format!(
            "https://home.treasury.gov/resource-center/data-chart-center/interest-rates/pages/xml\
             ?data=daily_treasury_yield_curve&field_tdr_date_value={year}"
        );
        text(http, &url)
    };
    let last = of(today.year() - 1)?;
    // Until the first trading day of a year there is nothing about it, which is a 404.
    let current = match of(today.year()) {
        Err(Failure::Status(404)) if today.month() == 1 => String::new(),
        other => other?,
    };
    some(read_yields(&(last + &current)))
}

fn read_yields(text: &str) -> Found {
    let mut days: BTreeMap<NaiveDate, &str> = BTreeMap::new();
    for entry in text.split("<entry>").skip(1) {
        let day = inside(entry, "NEW_DATE").and_then(|day| day.get(..10)?.parse().ok());
        days.extend(day.map(|day| (day, entry)));
    }
    let of = |name: &str| {
        let values = days.iter().filter_map(|(day, entry)| {
            let value = Decimal::from_str(inside(entry, name)?).ok()?;
            Some((*day, value))
        });
        values.collect::<Vec<_>>()
    };
    let (two, ten) = (of("BC_2YEAR"), of("BC_10YEAR"));
    let twos: HashMap<NaiveDate, Decimal> = two.iter().copied().collect();
    let between = ten.iter();
    let between = between.filter_map(|(day, ten)| Some((*day, *ten - twos.get(day)?)));
    vec![
        ("US_10Y_2Y", between.collect()),
        ("US_3M", of("BC_3MONTH")),
        ("US_2Y", two),
        ("US_5Y", of("BC_5YEAR")),
        ("US_10Y", ten),
        ("US_30Y", of("BC_30YEAR")),
    ]
}

/// What is in `<d:NAME …>…</d:NAME>`.
fn inside<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(&format!("<d:{name} "))?;
    let (attributes, rest) = rest.split_once('>')?;
    // An empty one has no end of its own.
    if attributes.ends_with('/') {
        return None;
    }
    Some(rest.split_once('<')?.0.trim())
}

fn policy_rate(http: &Http, _: NaiveDate) -> Result<Found, Failure> {
    let url = "https://markets.newyorkfed.org/api/rates/unsecured/effr/last/260.json";
    some(read_policy_rate(&text(http, url)?))
}

fn read_policy_rate(text: &str) -> Found {
    let answer: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let rates = answer["refRates"].as_array().into_iter().flatten();
    let mut values: Vec<(NaiveDate, Decimal)> = rates
        .filter_map(|rate| {
            let day = rate["effectiveDate"].as_str()?.parse().ok()?;
            let value = Decimal::from_str(&rate["percentRate"].to_string()).ok()?;
            Some((day, value))
        })
        .collect();
    values.sort_by_key(|(day, _)| *day);
    vec![("US_RATE", values)]
}

fn volatility(http: &Http, today: NaiveDate) -> Result<Found, Failure> {
    let url = "https://cdn.cboe.com/api/global/us_indices/daily_prices/VIX_History.csv";
    let from = today - Days::new(370);
    some(read_volatility(&text(http, url)?, from))
}

/// Day, open, high, low and close.
fn read_volatility(text: &str, from: NaiveDate) -> Found {
    let values = text.lines().filter_map(|line| {
        let (day, rest) = line.split_once(',')?;
        let day = NaiveDate::parse_from_str(day, "%m/%d/%Y").ok()?;
        let close = Decimal::from_str(rest.rsplit(',').next()?.trim()).ok()?;
        (day >= from).then_some((day, close.round_dp(2)))
    });
    vec![("VIX", values.collect())]
}

fn statistics(http: &Http, _: NaiveDate) -> Result<Found, Failure> {
    let of = |series: &str| {
        let url = format!("https://api.bls.gov/publicAPI/v1/timeseries/data/{series}");
        Ok(read_statistics(&text(http, &url)?))
    };
    let jobless = of("LNS14000000")?.into_iter().collect();
    some(vec![
        ("US_CPI", over_a_year(&of("CUUR0000SA0")?)),
        ("US_CORE_CPI", over_a_year(&of("CUUR0000SA0L1E")?)),
        ("US_JOBLESS", jobless),
    ])
}

/// By the first day of the month. Months without a value are left out.
fn read_statistics(text: &str) -> BTreeMap<NaiveDate, Decimal> {
    let answer: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let values = answer["Results"]["series"][0]["data"].as_array();
    let values = values.into_iter().flatten().filter_map(|value| {
        let year = value["year"].as_str()?.parse().ok()?;
        // `M13` is the average of a year.
        let month = value["period"].as_str()?.strip_prefix('M')?.parse().ok()?;
        let day = NaiveDate::from_ymd_opt(year, month, 1)?;
        let value = Decimal::from_str(value["value"].as_str()?).ok()?;
        (value > Decimal::ZERO).then_some((day, value))
    });
    values.collect()
}

/// By how many percent prices have gone up, to one place as it is published.
fn over_a_year(levels: &BTreeMap<NaiveDate, Decimal>) -> Vec<(NaiveDate, Decimal)> {
    let values = levels.iter().filter_map(|(day, level)| {
        let before = levels.get(&(*day - Months::new(12)))?;
        Some((*day, ((level / before - dec!(1)) * dec!(100)).round_dp(1)))
    });
    values.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of<'a>(found: &'a Found, id: &str) -> &'a [(NaiveDate, Decimal)] {
        &found.iter().find(|(other, _)| *other == id).unwrap().1
    }

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn rates_between_currencies_come_from_those_of_the_euro() {
        let text = "KEY,FREQ,CURRENCY,CURRENCY_DENOM,EXR_TYPE,EXR_SUFFIX,TIME_PERIOD,OBS_VALUE\n\
                    E,D,JPY,EUR,SP00,A,2026-12-31,160\n\
                    E,D,KRW,EUR,SP00,A,2026-12-30,1590\n\
                    E,D,KRW,EUR,SP00,A,2026-12-31,1600\n\
                    E,D,USD,EUR,SP00,A,2026-12-31,1.25\n\
                    E,D,CNY,EUR,SP00,A,2026-12-31,";
        let found = read_currencies(text);
        let last = day("2026-12-31");
        assert_eq!(of(&found, "USDKRW"), [(last, dec!(1280))]);
        assert_eq!(of(&found, "JPYKRW"), [(last, dec!(1000))]);
        assert_eq!(of(&found, "EURKRW").len(), 2);
        assert_eq!(of(&found, "EURUSD"), [(last, dec!(1.25))]);
        assert!(of(&found, "CNYKRW").is_empty());
    }

    #[test]
    fn a_live_rate_follows_the_daily_ones() {
        let text = r#"{"data":{"currency":"EUR","rates":{"USD":"1.25","KRW":"1620","JPY":"160"}}}"#;
        // A Saturday.
        let live = read_live_currencies(text, day("2027-01-02"));
        let friday = day("2027-01-01");
        assert_eq!(of(&live, "JPYKRW"), [(friday, dec!(1012.5))]);
        assert!(of(&live, "CNYKRW").is_empty());

        let (before, last) = (day("2026-12-31"), dec!(1000));
        // The daily one of the same day is older than the live one.
        let yen = vec![(before, last), (friday, dec!(1005))];
        let yuan = vec![(before, dec!(200))];
        let daily: Found = vec![("JPYKRW", yen), ("CNYKRW", yuan)];
        let mut known = HashMap::from([(DAILY_CURRENCIES, daily), (LIVE_CURRENCIES, live)]);
        let find = |all: &[Indicator], id: &str| all.iter().find(|i| i.id == id).unwrap().clone();
        let all = indicators(&known);
        let yen = find(&all, "JPYKRW");
        assert_eq!((yen.value, yen.change), (dec!(1012.5), Some(dec!(12.5))));
        assert_eq!((yen.date, yen.history.len()), (Some(friday), 2));
        assert_eq!(yen.source, LIVE_CURRENCIES);
        assert_eq!(find(&all, "CNYKRW").source, DAILY_CURRENCIES);

        known.remove(LIVE_CURRENCIES);
        assert_eq!(find(&indicators(&known), "JPYKRW").value, dec!(1005));
    }

    #[test]
    fn yields_are_read_and_subtracted() {
        let text = r#"<feed><entry><d:NEW_DATE m:type="Edm.DateTime">2026-12-31T00:00:00</d:NEW_DATE>
            <d:BC_2YEAR m:type="Edm.Double">4.98</d:BC_2YEAR><d:BC_10YEAR m:type="Edm.Double">5.21</d:BC_10YEAR>
            <d:BC_30YEAR m:type="Edm.Double" m:null="true" /><d:BC_30YEARDISPLAY m:type="Edm.Double">0</d:BC_30YEARDISPLAY>
            </entry></feed>"#;
        let found = read_yields(text);
        assert_eq!(of(&found, "US_10Y_2Y")[0].1, dec!(0.23));
        assert!(of(&found, "US_30Y").is_empty());
    }

    #[test]
    fn inflation_needs_the_month_of_the_year_before() {
        let text = r#"{"Results":{"series":[{"data":[
            {"year":"2026","period":"M11","value":"336.0"},{"year":"2026","period":"M10","value":"337.5"},
            {"year":"2025","period":"M13","value":"1"},{"year":"2025","period":"M11","value":"320.0"},
            {"year":"2025","period":"M10","value":"-"}]}]}}"#;
        let inflation = over_a_year(&read_statistics(text));
        assert_eq!(inflation, [(day("2026-11-01"), dec!(5.0))]);
    }

    #[test]
    fn nonsense_is_no_value() {
        assert!(read_currencies("<html>").iter().all(|(_, v)| v.is_empty()));
        let live = read_live_currencies("<html>", day("2026-01-01"));
        assert!(live.iter().all(|(_, v)| v.is_empty()));
        assert!(of(&read_policy_rate("{}"), "US_RATE").is_empty());
        assert!(of(&read_volatility("DATE,OPEN\nx,y", day("2026-01-01")), "VIX").is_empty());
    }

    /// `cargo test -p vs-data real_economy -- --ignored --nocapture`
    #[test]
    #[ignore = "uses the internet"]
    fn real_economy() {
        let http = Http::new();
        for office in &OFFICES {
            let started = Instant::now();
            let found = (office.ask)(&http, now().date_naive()).expect(office.name);
            println!("{} {:?}", office.name, started.elapsed());
            for (id, values) in found {
                let shown = Indicator::of(id, &values, None, office.name, Origin::Live).unwrap();
                println!(
                    "  {} {} ({:?}, {:?}) {:?}, {} values",
                    shown.name,
                    shown.value,
                    shown.change,
                    shown.change_rate,
                    shown.date,
                    values.len()
                );
            }
        }
    }
}
