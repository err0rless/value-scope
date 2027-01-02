//! The figures of all American companies at once.
//!
//! The SEC gives one number of every company that told it for a period. So it takes some
//! hundred requests for everybody, and not one for each of thousands.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Mutex, PoisonError};
use std::time::Duration as Pause;

use chrono::{Datelike, Duration, NaiveDate};
use serde::Deserialize;

use super::*;
use crate::census::{Measured, float};
use crate::http::{Failure, Http};

/// Requests that run at the same time, and how long it is from the start of one to the next. The
/// SEC allows ten in a second, and the stock on screen needs some of them.
const AT_ONCE: usize = 8;
const REST: Pause = Pause::from_millis(140);

/// Before something is asked for again.
const PAUSE: Pause = Pause::from_secs(4);

/// On the last day of a period, next to what [`Book::equity`], [`Book::debt`] and
/// [`Book::cash`] look for. The last ones only hint at debts.
const LEVELS: &[&str] = &[
    "StockholdersEquity",
    "StockholdersEquityIncludingPortionAttributableToNoncontrollingInterest",
    "MinorityInterest",
    "Liabilities",
    "LiabilitiesAndStockholdersEquity",
    "AssetsCurrent",
    "LiabilitiesCurrent",
    "CashCashEquivalentsAndShortTermInvestments",
    "CashAndCashEquivalentsAtCarryingValue",
    "ShortTermInvestments",
    "MarketableSecuritiesCurrent",
    "AvailableForSaleSecuritiesDebtSecuritiesCurrent",
    "LongTermDebtNoncurrent",
    "LongTermDebtAndCapitalLeaseObligations",
    "LongTermDebtCurrent",
    "LongTermDebtAndCapitalLeaseObligationsCurrent",
    "DebtCurrent",
    "ShortTermBorrowings",
    "CommercialPaper",
    "LongTermDebt",
    "DebtInstrumentCarryingAmount",
    "NotesPayable",
    "SeniorNotes",
    "ConvertibleNotesPayable",
    "ConvertibleNotesPayableNoncurrent",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Quarter(i32);

impl Quarter {
    fn new(year: i32, number: i32) -> Self {
        Self(year * 4 + number - 1)
    }

    /// The last one that was over for long enough to be in a report.
    fn last(today: NaiveDate) -> Self {
        let day = today - Duration::days(20);
        Self::new(day.year(), day.month0() as i32 / 3)
    }

    fn year(self) -> i32 {
        self.0.div_euclid(4)
    }

    fn name(self) -> String {
        format!("CY{}Q{}", self.year(), self.0.rem_euclid(4) + 1)
    }

    fn before(self, count: i32) -> Self {
        Self(self.0 - count)
    }
}

/// One figure of everybody in one period.
#[derive(Clone, Debug, PartialEq)]
struct Question {
    name: &'static str,
    unit: &'static str,
    period: String,
}

/// What has to be asked, without the same twice.
fn questions(today: NaiveDate) -> Vec<Question> {
    let last = Quarter::last(today);
    let mut all: Vec<Question> = Vec::new();
    let mut add = |names: &[&'static str], unit, period: String| {
        for name in names {
            all.push(Question {
                name,
                unit,
                period: period.clone(),
            });
        }
    };
    // Revenue before 2019 has names of its own, which nobody uses now.
    let revenue = &REVENUE[..4];
    for ago in 0..12 {
        let quarter = last.before(ago);
        add(revenue, "USD", quarter.name());
        add(INCOME, "USD", quarter.name());
        if ago < 8 {
            add(OPERATING, "USD", quarter.name());
        }
        if ago < 4 {
            add(LEVELS, "USD", format!("{}I", quarter.name()));
            add(SHARES, "shares", quarter.name());
            add(PER_SHARE, "USD-per-shares", quarter.name());
        }
    }
    for ago in 0..5 {
        let year = last.year() - ago;
        let period = format!("CY{year}");
        add(revenue, "USD", period.clone());
        if ago < 4 {
            add(INCOME, "USD", period.clone());
        }
        if ago < 3 {
            add(OPERATING, "USD", period.clone());
            let parts = &["Depreciation", "AmortizationOfIntangibleAssets"];
            for names in [DEPRECIATION, parts, CASH_FLOW, INVESTED, DIVIDENDS] {
                add(names, "USD", period.clone());
            }
            add(SHARES, "shares", period.clone());
            add(PER_SHARE, "USD-per-shares", period);
        }
    }
    all
}

#[derive(Deserialize)]
struct Frame {
    data: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    cik: u32,
    start: Option<NaiveDate>,
    end: NaiveDate,
    val: f64,
}

fn ask(http: &Http, agent: &str, question: &Question) -> Result<Vec<Entry>, Failure> {
    let Question { name, unit, period } = question;
    let url = format!("https://data.sec.gov/api/xbrl/frames/us-gaap/{name}/{unit}/{period}.json");
    let found = http.get(&url, agent);
    match found {
        Ok(bytes) => {
            let frame: Frame = serde_json::from_slice(&bytes).map_err(|_| Failure::Malformed)?;
            Ok(frame.data)
        }
        // Nobody has told it.
        Err(Failure::Status(404)) => Ok(Vec::new()),
        Err(failure) => Err(failure),
    }
}

/// Takes what a company told under its number before, if it has got a new one. Exxon did when it
/// put a holding company on top. A ticker may also have moved to somebody else, so both must
/// have told the same profit for some period.
fn succeed(books: &mut HashMap<u32, Book>, new: u32, old: u32) {
    let (Some(book), Some(before)) = (books.get(&new), books.get(&old)) else {
        return;
    };
    let is_same = INCOME.iter().any(|name| {
        let (Some(a), Some(b)) = (book.series(name), before.series(name)) else {
            return false;
        };
        let mut flows = a.flows.iter().filter(|(_, value)| !value.is_zero());
        flows.any(|(span, value)| b.flows.get(span) == Some(value))
    });
    if !is_same {
        return;
    }
    let Some(before) = books.remove(&old) else {
        return;
    };
    let book = books.entry(new).or_default();
    for (name, series) in before.series {
        book.series.entry(name).or_default().fill(&series);
    }
}

/// Every company by its number. `moved` are new numbers with the ones before. `progress` gets
/// to know which part is done, and is called on the thread of the caller.
pub fn everybody(
    http: &Http,
    agent: &str,
    today: NaiveDate,
    moved: &[(u32, u32)],
    progress: &mut dyn FnMut(f32),
) -> Result<HashMap<u32, Measured>, Failure> {
    let questions = questions(today);
    let next = AtomicUsize::new(0);
    let turn = Mutex::new(());
    let wait = || {
        let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
        std::thread::sleep(REST);
    };
    let mut books: HashMap<u32, Book> = HashMap::new();
    let mut failure = None;
    std::thread::scope(|scope| {
        let (sender, answers) = channel();
        for _ in 0..AT_ONCE {
            let (sender, next, questions) = (sender.clone(), &next, &questions);
            let wait = &wait;
            scope.spawn(move || {
                while let Some(question) = questions.get(next.fetch_add(1, Ordering::Relaxed)) {
                    wait();
                    let mut answer = ask(http, agent, question);
                    if answer.is_err() {
                        std::thread::sleep(PAUSE);
                        wait();
                        answer = ask(http, agent, question);
                    }
                    if sender.send((question.name, answer)).is_err() {
                        return;
                    }
                }
            });
        }
        drop(sender);
        for (done, (name, answer)) in answers.iter().enumerate() {
            match answer {
                Ok(entries) => add(&mut books, name, entries),
                Err(why) => {
                    // With a part of the figures, the others would be wrong.
                    failure = Some(why);
                    next.store(questions.len(), Ordering::Relaxed);
                    break;
                }
            }
            progress((done + 1) as f32 / questions.len() as f32);
        }
    });
    if let Some(failure) = failure {
        return Err(failure);
    }
    for (new, old) in moved {
        succeed(&mut books, *new, *old);
    }
    let measured = books
        .into_iter()
        .filter_map(|(cik, book)| Some((cik, book.measured(today)?)));
    Ok(measured.collect())
}

fn add(books: &mut HashMap<u32, Book>, name: &str, entries: Vec<Entry>) {
    for entry in entries {
        let Some(value) = Decimal::from_f64_retain(entry.val) else {
            continue;
        };
        let (value, end) = (value.round_dp(4), entry.end);
        let book = books.entry(entry.cik).or_default();
        let series = book.series.entry(name.to_owned()).or_default();
        let Some(start) = entry.start else {
            series.levels.insert(end, value);
            continue;
        };
        if is_year((start, end)) {
            series.year_ends.insert(end);
        }
        series.flows.insert((start, end), value);
    }
}

impl Book {
    /// Of twelve months and the ones before, by the same name if there is one for both.
    fn revenues(&self, end: NaiveDate, before: NaiveDate) -> (Option<Decimal>, Option<Decimal>) {
        let names = &REVENUE[..4];
        let both = names.iter().find_map(|name| {
            let series = self.series(name)?;
            Some((series.four_quarters(end)?, series.four_quarters(before)?))
        });
        if let Some((now, then)) = both {
            return (Some(now), Some(then));
        }
        // Google has changed the name. But one may also hold less than the other, as rents, and
        // then the difference would look like growth.
        let (now, then) = (self.paid(names, end), self.paid(names, before));
        let change = now.zip(then).and_then(|(now, then)| now.checked_div(then));
        let is_likely = |by: &Decimal| *by > Decimal::new(6, 1) && *by < Decimal::new(15, 1);
        (now, then.filter(|_| change.as_ref().is_some_and(is_likely)))
    }

    /// Whether the number of shares jumps within the four quarters up to a day.
    fn is_split_before(&self, end: NaiveDate) -> bool {
        let year = (end - Duration::days(290))..=end;
        let told = SHARES.iter().filter_map(|name| self.series(name));
        let ends = told.flat_map(|series| series.flows.keys().map(|span| span.1));
        let mut ends: Vec<NaiveDate> = ends.filter(|end| year.contains(end)).collect();
        ends.sort();
        ends.dedup_by(|a, b| near(*a, *b, 8));
        let counts = self.share_counts(SHARES, &ends);
        let is_steady = |(_, _, by): &(NaiveDate, Decimal, Decimal)| *by == Decimal::ONE;
        counts.len() < ends.len() || !counts.iter().all(is_steady)
    }

    /// What can be compared. `None` if nothing recent is known.
    fn measured(&self, today: NaiveDate) -> Option<Measured> {
        /// Some are late, but who tells nothing for so long is gone.
        const OLD: i64 = 560;
        let income = |end| self.four_quarters(INCOME, end);
        let ends = INCOME.iter().filter_map(|name| self.series(name));
        let ends: BTreeSet<NaiveDate> = ends.flat_map(|s| s.flows.keys().map(|k| k.1)).collect();
        let recent = ends.into_iter().rev();
        let mut recent = recent.take_while(|end| (today - *end).num_days() < OLD);
        let end = recent.find(|end| income(*end).is_some())?;
        // Quarters of cash flows are only told as sums since new year, which aren't given here.
        // So they are those of the last business year.
        let years = CASH_FLOW.iter().filter_map(|name| self.series(name));
        let years = years.flat_map(|s| s.years().into_keys());
        let year = years
            .filter(|year| *year <= end && (end - *year).num_days() < 380)
            .max();
        let of_year = |names: &[&str]| self.four_quarters(names, year?);
        let figures = self.figures(String::new(), end, |names| {
            self.four_quarters(names, end).or_else(|| of_year(names))
        });
        // The day of a quarter moves by a few days in companies that count weeks.
        let before = end - Duration::days(365);
        let (revenue, revenue_before) = self.revenues(end, before);
        let years: BTreeMap<NaiveDate, Decimal> = REVENUE[..4]
            .iter()
            .rev()
            .filter_map(|name| self.series(name))
            .flat_map(Series::years)
            .collect();
        let long_growth = || {
            let (last, now) = years.last_key_value()?;
            if (end - *last).num_days() > 380 {
                return None;
            }
            let wanted = *last - Duration::days(3 * 365);
            let (_, then) = years.iter().find(|(day, _)| near(**day, wanted, 12))?;
            let (now, then) = (float(Some(*now))?, float(Some(*then))?);
            (now > 0.0 && then > 0.0).then(|| (now / then).cbrt() - 1.0)
        };
        let notes = &mut Vec::new();
        let shares = self.average(SHARES, end, 0);
        // After a split only some of the quarters are told for the new shares.
        let per_share = self.four_quarters(PER_SHARE, end);
        let dividends = per_share
            .filter(|_| !self.is_split_before(end))
            .zip(shares)
            .and_then(|(each, shares)| each.checked_mul(shares))
            .or_else(|| of_year(DIVIDENDS));
        Some(Measured {
            end,
            revenue: float(revenue),
            revenue_before: float(revenue_before),
            income: float(income(end)),
            income_before: float(income(before)),
            operating: float(self.four_quarters(OPERATING, end)),
            ebitda: float(figures.ebitda),
            free_cash: float(subtract(of_year(CASH_FLOW), of_year(INVESTED))),
            dividends: float(dividends),
            equity: float(self.equity(end)),
            liabilities: float(self.liabilities(end)),
            current_assets: float(self.level("AssetsCurrent", end)),
            current_liabilities: float(self.level("LiabilitiesCurrent", end)),
            net_debt: float(subtract(self.debt(end, notes), self.cash(end, notes))),
            shares: float(shares),
            long_growth: long_growth(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn only_quarters_that_can_be_in_reports_are_asked_for() {
        assert_eq!(Quarter::last(day("2027-01-02")).name(), "CY2026Q3");
        assert_eq!(Quarter::last(day("2027-02-02")).name(), "CY2026Q4");
        assert_eq!(Quarter::last(day("2027-04-30")).name(), "CY2027Q1");
        assert_eq!(Quarter::new(2027, 1).before(1).name(), "CY2026Q4");
        let all = questions(day("2027-01-02"));
        assert!(all.len() < 400, "{}", all.len());
        for (i, question) in all.iter().enumerate() {
            assert!(!all[..i].contains(question), "{question:?}");
        }
    }

    #[test]
    fn a_year_is_put_together_from_quarters_and_the_year_before() {
        let mut books = HashMap::new();
        let mut tell = |name: &str, start: &str, end: &str, value: f64| {
            let start = (!start.is_empty()).then(|| day(start));
            let (cik, end) = (7, day(end));
            add(
                &mut books,
                name,
                vec![Entry {
                    cik,
                    start,
                    end,
                    val: value,
                }],
            );
        };
        // Each year the first three quarters are told alone, and then the whole year.
        for (year, size) in [(2024, 1.0), (2025, 2.0), (2026, 4.0)] {
            for (from, to, part) in [
                ("01-01", "03-31", 10.0),
                ("04-01", "06-30", 20.0),
                ("07-01", "09-30", 30.0),
                ("01-01", "12-31", 100.0),
            ] {
                if year == 2026 && part == 100.0 {
                    continue;
                }
                let (start, end) = (format!("{year}-{from}"), format!("{year}-{to}"));
                tell("NetIncomeLoss", &start, &end, part * size);
                tell("Revenues", &start, &end, part * size * 10.0);
                if part == 100.0 {
                    tell(CASH_FLOW[0], &start, &end, 90.0 * size);
                    tell(INVESTED[0], &start, &end, 30.0 * size);
                }
            }
        }
        tell("StockholdersEquity", "", "2026-09-30", 640.0);
        tell("LiabilitiesAndStockholdersEquity", "", "2026-09-30", 1000.0);
        let found = books[&7].measured(day("2027-01-02")).unwrap();
        assert_eq!(found.end, day("2026-09-30"));
        // The last quarter of 2025 was 40, twice as much as the year before.
        assert_eq!(found.income, Some(240.0 + 80.0));
        assert_eq!(found.income_before, Some(120.0 + 40.0));
        assert_eq!(found.revenue, Some(3200.0));
        assert_eq!(found.free_cash, Some(120.0));
        assert_eq!(found.liabilities, Some(360.0));
        assert_eq!((found.dividends, found.shares), (None, None));
        // Nobody reports about a company that is gone.
        assert!(books[&7].measured(day("2029-01-02")).is_none());
    }

    #[test]
    fn what_a_share_got_before_a_split_isnt_multiplied_by_the_new_ones() {
        let found = |shares: [f64; 4], paid: [f64; 4]| {
            let quarters = [
                ("2025-10-01", "2025-12-31"),
                ("2026-01-01", "2026-03-31"),
                ("2026-04-01", "2026-06-30"),
                ("2026-07-01", "2026-09-30"),
            ];
            let mut books = HashMap::new();
            let mut tell = |name, (start, end), val| {
                let (start, end) = (Some(day(start)), day(end));
                let entry = Entry {
                    cik: 7,
                    start,
                    end,
                    val,
                };
                add(&mut books, name, vec![entry]);
            };
            for (i, quarter) in quarters.into_iter().enumerate() {
                tell("NetIncomeLoss", quarter, 500.0);
                tell(SHARES[0], quarter, shares[i]);
                tell(PER_SHARE[0], quarter, paid[i]);
            }
            let year = ("2025-01-01", "2025-12-31");
            tell(CASH_FLOW[0], year, 900.0);
            tell(DIVIDENDS[0], year, 380.0);
            books[&7].measured(day("2027-01-02")).unwrap().dividends
        };
        assert_eq!(found([100.0; 4], [1.0; 4]), Some(400.0));
        let split = found([100.0, 100.0, 1000.0, 1000.0], [1.0, 1.0, 0.1, 0.1]);
        assert_eq!(split, Some(380.0));
    }

    #[test]
    fn a_new_number_goes_on_from_the_old_one() {
        let entry = |cik, start, end, val| Entry {
            cik,
            start: Some(day(start)),
            end: day(end),
            val,
        };
        let books = || {
            let mut books = HashMap::new();
            let all = vec![
                entry(1, "2025-01-01", "2025-12-31", 100.0),
                entry(1, "2026-01-01", "2026-03-31", 20.0),
                entry(2, "2026-01-01", "2026-03-31", 20.0),
                entry(3, "2026-01-01", "2026-03-31", 7.0),
            ];
            add(&mut books, "NetIncomeLoss", all);
            books
        };
        let count =
            |books: &HashMap<u32, Book>, cik| books[&cik].series["NetIncomeLoss"].flows.len();
        let mut same = books();
        succeed(&mut same, 2, 1);
        assert_eq!(count(&same, 2), 2);
        assert!(!same.contains_key(&1));
        // Another company has the ticker now.
        let mut other = books();
        succeed(&mut other, 3, 1);
        assert_eq!((count(&other, 3), count(&other, 1)), (1, 2));
    }

    /// `VS_SEC_CONTACT=… cargo test -p vs-data real_everybody -- --ignored --nocapture`
    #[test]
    #[ignore = "uses the internet"]
    fn real_everybody() {
        let var = |name| std::env::var(name).unwrap();
        let agent = crate::http::agent(&var("VS_SEC_CONTACT"));
        let started = std::time::Instant::now();
        let today = chrono::Utc::now().date_naive();
        let all = everybody(&Http::new(), &agent, today, &[], &mut |_| {}).unwrap();
        println!("{} companies in {:?}", all.len(), started.elapsed());
        type Part = (&'static str, fn(&Measured) -> Option<f64>);
        let parts: [Part; 15] = [
            ("revenue", |m| m.revenue),
            ("revenue_before", |m| m.revenue_before),
            ("income", |m| m.income),
            ("income_before", |m| m.income_before),
            ("operating", |m| m.operating),
            ("ebitda", |m| m.ebitda),
            ("free_cash", |m| m.free_cash),
            ("dividends", |m| m.dividends),
            ("equity", |m| m.equity),
            ("liabilities", |m| m.liabilities),
            ("current_assets", |m| m.current_assets),
            ("current_liabilities", |m| m.current_liabilities),
            ("net_debt", |m| m.net_debt),
            ("shares", |m| m.shares),
            ("long_growth", |m| m.long_growth),
        ];
        for (name, part) in parts {
            let known = all.values().filter(|m| part(m).is_some()).count();
            println!("{name:20} {known}");
        }
        for ticker in [
            "AAPL", "NVDA", "MSFT", "KO", "JPM", "TSLA", "WMT", "GOOGL", "BRK-B",
        ] {
            let cik = crate::ciks::known(ticker).unwrap();
            println!("{ticker} {:?}", all.get(&cik));
        }
    }
}
