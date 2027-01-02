//! The figures of all companies, to find some by conditions.
//!
//! America starts when the broker is there, so that hardly anybody has to wait, and Korea when
//! the broker tells all stocks with their prices, which it does once somebody wants to search or
//! to compare. What was collected is good for a day, and prices are put on it anew.

use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use vs_core::{
    Command, Country, Event, Figures, Listed, Metric, Origin, Phrase, ScreenState, Screening,
    Secret, Symbol, Values, phrase, screen, tr, trf,
};

use crate::company::{Cache, american_companies, korean_companies, plain, sec_contact, trouble};
use crate::dart::all::Owned;
use crate::dart::{Dart, Trouble};
use crate::http::{Http, agent};
use crate::newsroom::now;
use crate::statements::Statements;
use crate::{Emit, Input, Settings, ciks, sec, statements};

const DAY: Duration = Duration::from_secs(20 * 3600);
/// Old figures are better than none while new ones are on the way.
const MONTH: Duration = Duration::from_secs(30 * 24 * 3600);
/// Go up when more is made of the reports, as what was kept lacks it.
const AMERICAN: &str = "census-us-2";
const KOREAN: &str = "census-kr-1";

const NO_KEY: Phrase = phrase(
    "국내 종목의 재무 지표를 보려면 설정에서 OpenDART 인증키를 입력해 주세요.",
    "To see figures of Korean stocks, enter an OpenDART key in Settings.",
);
const NO_CONTACT: Phrase = phrase(
    "설정에서 SEC 연락처를 입력하면 미국 중소형주까지 모두 찾습니다. 지금은 일부가 빠져 있습니다.",
    "Enter an SEC contact in Settings to include all smaller US stocks. Some are missing now.",
);
const NO_RATE: Phrase = phrase(
    "환율을 받지 못해 미국 종목의 시가총액을 원화로 바꾸지 못했습니다.",
    "No exchange rate available, so market caps of US stocks could not be converted to won.",
);
const MINORITIES: Phrase = phrase(
    "시가총액 3,000억 원 미만인 국내 종목의 순이익과 자본에는 자회사의 다른 주주 몫도 들어 있어, 지주회사는 PER와 PBR이 실제보다 낮을 수 있습니다.",
    "For Korean stocks below ₩300bn in market cap, net income and equity include minority interests, so P/E and P/B of holding companies may look too low.",
);
const OWNED: &str = "census-owned-1";
const NEWER: &str = "census-newer-1";
/// The last day of a quarter isn't always told as the same one.
const SAME_QUARTER: i64 = 20;
/// In won. Who belongs to whom takes a request for each company, so only for those that
/// somebody may look for.
const LARGE: f64 = 3e11;

pub fn float(value: Option<Decimal>) -> Option<f64> {
    value?.to_f64()
}

/// What companies are compared by, before there is a price. In the currency of the country.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measured {
    /// The last day of the twelve months that it is about.
    pub end: NaiveDate,
    pub revenue: Option<f64>,
    /// In the twelve months before.
    pub revenue_before: Option<f64>,
    pub income: Option<f64>,
    pub income_before: Option<f64>,
    pub operating: Option<f64>,
    pub ebitda: Option<f64>,
    pub free_cash: Option<f64>,
    pub dividends: Option<f64>,
    pub equity: Option<f64>,
    pub liabilities: Option<f64>,
    pub current_assets: Option<f64>,
    pub current_liabilities: Option<f64>,
    /// Without cash. Negative if there is more cash than debt.
    pub net_debt: Option<f64>,
    /// Of all classes.
    pub shares: Option<f64>,
    /// Of revenue, for each of three years.
    pub long_growth: Option<f64>,
}

impl Measured {
    /// Nothing is known yet.
    pub fn new(end: NaiveDate) -> Self {
        Self {
            end,
            revenue: None,
            revenue_before: None,
            income: None,
            income_before: None,
            operating: None,
            ebitda: None,
            free_cash: None,
            dividends: None,
            equity: None,
            liabilities: None,
            current_assets: None,
            current_liabilities: None,
            net_debt: None,
            shares: None,
            long_growth: None,
        }
    }

    /// The same of one company, from all that it told. `None` without a day.
    pub fn of(s: &Statements, symbol: &Symbol) -> Option<Self> {
        let now = &s.latest;
        let before = |part: fn(&Figures) -> Option<Decimal>| {
            let quarters = (s.quarters.len() == 8).then(|| &s.quarters[..4])?;
            float(quarters.iter().map(part).sum::<Option<Decimal>>())
        };
        let long_growth = || {
            let [.., then, _, _, now] = s.years.as_slice() else {
                return None;
            };
            let (now, then) = (float(now.revenue)?, float(then.revenue)?);
            (now > 0.0 && then > 0.0).then(|| (now / then).cbrt() - 1.0)
        };
        // Here the shares behind receipts count, as the others tell those.
        let each = match s.is_depositary {
            true => sec::known_receipt(symbol),
            false => Some(Decimal::ONE),
        };
        let shares = s.shares.zip(each).and_then(|(n, each)| n.checked_mul(each));
        Some(Self {
            end: s.as_of?,
            revenue: float(now.revenue),
            revenue_before: before(|f| f.revenue),
            income: float(now.net_income),
            income_before: before(|f| f.net_income),
            operating: float(now.operating_income),
            ebitda: float(now.ebitda),
            free_cash: float(now.free_cash_flow),
            dividends: float(now.dividends),
            equity: float(s.equity),
            liabilities: float(s.liabilities),
            current_assets: float(s.current_assets),
            current_liabilities: float(s.current_liabilities),
            net_debt: float(statements::subtract(s.debt, s.cash)),
            shares: float(shares),
            long_growth: long_growth(),
        })
    }
}

fn divide(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    Some(a? / b.filter(|b| *b > 0.0)?)
}

/// What all shares of the company cost, in the currency of the stock. `classes` is the sum of
/// all its stocks, if there are several.
fn market_cap(stock: &Listed, company: &Measured, classes: Option<f64>) -> Option<f64> {
    /// A company that tells more than this many times the shares of the broker has made a slip,
    /// or joined its shares since then.
    const MOST: f64 = 6.0;
    let price = stock.price.to_f64()?;
    if stock.is_depositary {
        // Only if it is known how many shares a receipt stands for.
        let each = float(sec::known_receipt(&stock.symbol))?;
        return Some(company.shares? / each * price);
    }
    // Berkshire tells its shares only by class.
    if let (None, Some(all)) = (company.shares, classes) {
        return Some(all);
    }
    let broker = float(stock.shares);
    if let (Some(broker), Some(company)) = (broker, company.shares)
        && company > broker * MOST
    {
        return None;
    }
    let told = company.shares.and_then(Decimal::from_f64_retain);
    Some(float(statements::shares(stock.shares, told))? * price)
}

/// Puts a price on the figures, by the same rules as the page of the stock. `rate` is how
/// many won the currency of the stock is worth.
fn row(stock: &Listed, company: &Measured, classes: Option<f64>, rate: Option<f64>) -> screen::Row {
    /// Nobody sells a company for a few months of its profit, so a figure must be wrong.
    const LEAST_PER: f64 = 0.5;
    let c = company;
    let cap = market_cap(stock, c, classes)
        .filter(|cap| divide(Some(*cap), c.income).is_none_or(|per| per >= LEAST_PER));
    let growth = |now: Option<f64>, before: Option<f64>| divide(Some(now? - before?), before);
    let mut values = Values::default();
    for metric in Metric::ALL {
        let value = match metric {
            Metric::MarketCap => cap.zip(rate).map(|(cap, rate)| cap * rate),
            Metric::Per => divide(cap, c.income),
            Metric::Pbr => divide(cap, c.equity),
            Metric::Psr => divide(cap, c.revenue),
            Metric::EvEbitda => divide(cap.zip(c.net_debt).map(|(cap, debt)| cap + debt), c.ebitda),
            Metric::DividendYield => divide(c.dividends, cap),
            Metric::CashYield => divide(c.free_cash, cap),
            Metric::Roe => divide(c.income, c.equity),
            Metric::OperatingMargin => divide(c.operating, c.revenue),
            Metric::RevenueGrowth => growth(c.revenue, c.revenue_before),
            Metric::IncomeGrowth => growth(c.income, c.income_before),
            Metric::LongGrowth => c.long_growth,
            Metric::DebtRatio => divide(c.liabilities, c.equity),
            Metric::CurrentRatio => divide(c.current_assets, c.current_liabilities),
        };
        values.set(metric, value);
    }
    screen::Row {
        symbol: stock.symbol.clone(),
        name: stock.name.clone(),
        market: stock.market.clone(),
        price: stock.price,
        values,
        is_turned: c
            .income
            .zip(c.income_before)
            .is_some_and(|(now, before)| now > 0.0 && before < 0.0),
        as_of: Some(c.end),
    }
}

pub struct Setup {
    dir: PathBuf,
    contact: String,
    dart_key: Option<Secret>,
}

impl Setup {
    pub fn of(settings: &Settings) -> Self {
        Self {
            dir: settings.dir.clone(),
            contact: sec_contact(&settings.dir),
            dart_key: settings.dart_key.clone(),
        }
    }
}

struct Census<'a> {
    emit: &'a Emit,
    http: Http,
    cache: Cache,
    setup: Setup,
    stocks: Vec<Listed>,
    /// How many won a dollar is.
    rate: Option<f64>,
    american: HashMap<u32, Measured>,
    /// Of stocks that somebody has looked at. The SEC is late with some of the others, or has
    /// nothing at all because they aren't told in dollars.
    newer: HashMap<Symbol, Measured>,
    korean: HashMap<String, Measured>,
    /// By the code of the stock.
    owned: HashMap<String, Owned>,
    /// The whole list of the SEC, and the one that comes with the app.
    ciks: HashMap<String, u32>,
    known: HashMap<&'static str, u32>,
    /// Why something is missing, by country.
    troubles: HashMap<Country, String>,
    /// How much is there of what is asked for, until all of it is.
    parts: HashMap<Country, f32>,
    results: Sender<(Country, Progress)>,
    /// Whose other owners nobody has asked for yet, with the day of the report.
    unowned: Vec<(String, NaiveDate)>,
}

impl<'a> Census<'a> {
    fn new(setup: Setup, emit: &'a Emit, results: Sender<(Country, Progress)>) -> Self {
        Self {
            emit,
            http: Http::new(),
            cache: Cache::new(&setup.dir),
            setup,
            stocks: Vec::new(),
            rate: None,
            american: HashMap::new(),
            newer: HashMap::new(),
            korean: HashMap::new(),
            owned: HashMap::new(),
            ciks: HashMap::new(),
            known: ciks::all(),
            troubles: HashMap::new(),
            parts: HashMap::new(),
            results,
            unowned: Vec::new(),
        }
    }

    fn cik(&self, symbol: &Symbol) -> Option<u32> {
        let ticker = plain(symbol.as_str());
        let told = self.ciks.get(&ticker).copied();
        told.or_else(|| self.known.get(ticker.as_str()).copied())
    }

    /// What all stocks of a company cost, for those that have several.
    fn classes(&self) -> HashMap<u32, f64> {
        let mut all: HashMap<u32, (u32, f64)> = HashMap::new();
        for stock in self.stocks.iter().filter(|s| !s.is_depositary) {
            let cost = float(stock.shares).zip(stock.price.to_f64());
            if let (Country::Us, Some((shares, price))) = (stock.symbol.country(), cost)
                && let Some(cik) = self.cik(&stock.symbol)
            {
                let (count, sum) = all.entry(cik).or_default();
                *count += 1;
                *sum += shares * price;
            }
        }
        let several = all.into_iter().filter(|(_, (count, _))| *count > 1);
        several.map(|(cik, (_, sum))| (cik, sum)).collect()
    }

    fn company(&self, symbol: &Symbol) -> Option<&Measured> {
        match symbol.country() {
            Country::Us => {
                let found = self.cik(symbol).and_then(|cik| self.american.get(&cik));
                let newer = self.newer.get(symbol).filter(|newer| {
                    found.is_none_or(|found| (newer.end - found.end).num_days() > SAME_QUARTER)
                });
                newer.or(found)
            }
            // Preferred shares have a price of their own, which says nothing about the company.
            Country::Kr => self.korean.get(symbol.as_str()),
        }
    }

    fn tell(&self, state: ScreenState) {
        let classes = self.classes();
        let rows = self.stocks.iter().filter_map(|stock| {
            let rate = match stock.symbol.country() {
                Country::Us => self.rate,
                Country::Kr => Some(1.0),
            };
            let company = self.company(&stock.symbol)?;
            let classes = self.cik(&stock.symbol).and_then(|cik| classes.get(&cik));
            let mut company = company.clone();
            if let Some(owned) = self.owned.get(stock.symbol.as_str()) {
                owned.apply(&mut company);
            }
            let row = row(stock, &company, classes.copied(), rate);
            let is_known = |metric: &Metric| row.values.get(*metric).is_some();
            Metric::ALL.iter().any(is_known).then_some(row)
        });
        let rows: Vec<screen::Row> = rows.collect();
        let mut notes: Vec<String> = Vec::new();
        for country in [Country::Us, Country::Kr] {
            notes.extend(self.troubles.get(&country).cloned());
        }
        if !self.american.is_empty() {
            if self.ciks.is_empty() {
                notes.push(NO_CONTACT.into());
            }
            if self.rate.is_none() {
                notes.push(NO_RATE.into());
            }
        }
        if !self.korean.is_empty() {
            notes.push(MINORITIES.into());
        }
        let missing = self.stocks.len() - rows.len();
        if state == ScreenState::Ready && missing > 0 {
            notes.push(trf!("재무제표를 찾지 못한 {missing}개 종목은 빠져 있습니다. 우선주, 새로 상장한 회사, SEC에 분기 실적을 내지 않는 해외 기업이 많습니다.", "Stocks without financial statements are left out ({missing}). Most are preferred shares, newly listed companies and foreign companies that file no quarterly results with the SEC."
            ));
        }
        let state = match state {
            ScreenState::Ready if rows.is_empty() => {
                let why = notes.first().cloned();
                ScreenState::Failed(why.unwrap_or_else(|| {
                    tr!(
                        "재무 자료를 받지 못했습니다.",
                        "Could not load financial data."
                    )
                    .into()
                }))
            }
            state => state,
        };
        (self.emit)(Event::Screening(Screening {
            state,
            rows: rows.into(),
            notes,
            origin: Origin::Live,
        }));
    }

    fn take(&mut self, input: Input) {
        match input {
            Input::Seen(Event::Listed(stocks, rate)) => {
                self.stocks = stocks;
                self.rate = float(rate).or(self.rate);
            }
            Input::Command(Command::SaveDartKey(key)) => {
                let key = key.0.trim().to_owned();
                // Another part tells the user what is wrong with it.
                let is_plausible =
                    key.len() == 40 && key.bytes().all(|b| b.is_ascii_alphanumeric());
                if is_plausible {
                    self.setup.dart_key = Some(Secret(key));
                }
            }
            Input::Command(Command::DeleteDartKey) => self.setup.dart_key = None,
            Input::Command(Command::SetSecContact(contact)) => {
                self.setup.contact = contact.trim().to_owned();
                self.ciks.clear();
            }
            Input::Measured(symbol, measured) => self.compare_anew(symbol, measured),
            _ => {}
        }
    }

    /// Takes what the page of a stock knows.
    fn compare_anew(&mut self, symbol: Symbol, measured: Measured) {
        /// Who tells nothing for so long is gone.
        const OLD: i64 = 560;
        if self.newer.get(&symbol) == Some(&measured) {
            return;
        }
        self.newer.insert(symbol, measured);
        let today = now().date_naive();
        self.newer.retain(|_, m| (today - m.end).num_days() < OLD);
        self.cache.put(NEWER, &self.newer);
        if !self.stocks.is_empty() && !self.american.is_empty() {
            self.tell(self.state());
        }
    }

    /// What was collected before. Nobody has to wait with figures of yesterday.
    fn remember(&mut self) {
        if self.american.is_empty() {
            self.american = self.cache.get(AMERICAN, MONTH).unwrap_or_default();
        }
        if self.korean.is_empty() {
            self.korean = self.cache.get(KOREAN, MONTH).unwrap_or_default();
        }
        if self.owned.is_empty() {
            self.owned = self.cache.get(OWNED, Duration::MAX).unwrap_or_default();
        }
        if self.ciks.is_empty() {
            let list = american_companies(&self.http, &self.setup.contact, &self.cache);
            self.ciks = list.unwrap_or_default();
        }
    }

    fn is_old(&self, name: &str) -> bool {
        self.cache.age(name).is_none_or(|age| age >= DAY)
    }

    /// Asks for everything that isn't from today. The countries don't wait for each other.
    fn renew(&mut self) {
        self.remember();
        let is_american_old = self.american.is_empty() || self.is_old(AMERICAN);
        if is_american_old && !self.works_on(Country::Us) {
            self.count_americans();
        }
        // The Korean list has many that aren't traded any more, so it takes the one of the broker.
        if self.stocks.is_empty() {
            return;
        }
        let is_korean_old = self.korean.is_empty() || self.is_old(KOREAN);
        match self.setup.dart_key.clone() {
            Some(key) if is_korean_old && !self.works_on(Country::Kr) => self.count_koreans(key),
            None if self.korean.is_empty() => {
                self.troubles.insert(Country::Kr, NO_KEY.into());
            }
            _ => {}
        }
        self.tell(self.state());
        if self.parts.is_empty() {
            self.find_owners();
        }
    }

    fn works_on(&self, country: Country) -> bool {
        self.parts.get(&country).is_some_and(|part| *part < 1.0)
    }

    /// Whether somebody has to wait, and how much is done of what is asked for.
    fn state(&self) -> ScreenState {
        let lacks = |country: &Country| match country {
            Country::Us => self.american.is_empty(),
            Country::Kr => self.korean.is_empty(),
        };
        let waits = |country: &Country| self.works_on(*country) && lacks(country);
        match self.parts.keys().any(waits) {
            true => {
                let sum: f32 = self.parts.values().sum();
                ScreenState::Loading(sum / self.parts.len() as f32)
            }
            false => ScreenState::Ready,
        }
    }

    fn count_americans(&mut self) {
        let moved = self.ciks.iter().filter_map(|(ticker, new)| {
            let old = self.known.get(ticker.as_str())?;
            (new != old).then_some((*new, *old))
        });
        let moved: Vec<(u32, u32)> = moved.collect();
        let (http, agent) = (self.http.clone(), agent(&self.setup.contact));
        self.count(Country::Us, move |progress| {
            let today = now().date_naive();
            let found = sec::all::everybody(&http, &agent, today, &moved, progress);
            let found = found.map_err(|failure| trouble("SEC", &failure))?;
            Ok(Found::American(found))
        });
    }

    fn count_koreans(&mut self, key: Secret) {
        let (http, cache) = (self.http.clone(), self.cache.clone());
        let stocks = self.stocks.iter().map(|s| s.symbol.as_str().to_owned());
        let stocks: HashSet<String> = stocks.collect();
        self.count(Country::Kr, move |progress| {
            let dart = Dart {
                http: &http,
                key: &key,
                agent: &agent(""),
            };
            let found = korean_companies(&dart, &cache).and_then(|mut companies| {
                // Many aren't traded any more.
                companies.retain(|stock, _| stocks.contains(stock));
                dart.everybody(&companies, now().date_naive(), progress)
            });
            let found = found.map_err(|trouble| match trouble {
                Trouble::Empty => tr!(
                    "OpenDART에 재무 자료가 없습니다.",
                    "OpenDART has no financial data."
                )
                .into(),
                Trouble::Key(why) | Trouble::Other(why) => why,
            })?;
            Ok(Found::Korean(found))
        });
    }

    /// Collects in a thread of its own.
    fn count(
        &mut self,
        country: Country,
        work: impl FnOnce(&mut dyn FnMut(f32)) -> Result<Found, String> + Send + 'static,
    ) {
        self.parts.insert(country, 0.0);
        self.troubles.remove(&country);
        let results = self.results.clone();
        std::thread::spawn(move || {
            let mut told = 0.0;
            // A panic may not leave anybody waiting for ever.
            let found = catch_unwind(AssertUnwindSafe(|| {
                work(&mut |part| {
                    // The rows are the same all the time, and there are thousands.
                    if part - told >= 0.05 {
                        told = part;
                        let _ = results.send((country, Progress::Part(part.min(0.99))));
                    }
                })
            }));
            let found = found.unwrap_or_else(|_| {
                Err(tr!(
                    "재무 자료를 읽지 못했습니다.",
                    "Could not read the financial data."
                )
                .into())
            });
            let _ = results.send((country, Progress::Done(found)));
        });
    }

    fn learn(&mut self, country: Country, progress: Progress) {
        match progress {
            Progress::Part(part) => {
                self.parts.insert(country, part);
                // With figures of yesterday there is nothing to tell.
                if self.state() == ScreenState::Ready {
                    return;
                }
            }
            Progress::Done(found) => {
                self.parts.insert(country, 1.0);
                match found {
                    Ok(Found::American(found)) => {
                        self.cache.put(AMERICAN, &found);
                        self.american = found;
                    }
                    Ok(Found::Korean(found)) => {
                        self.cache.put(KOREAN, &found);
                        self.korean = found;
                    }
                    Err(why) => {
                        self.troubles.insert(country, why);
                    }
                }
            }
        }
        let is_over = self.parts.values().all(|part| *part >= 1.0);
        if !self.stocks.is_empty() {
            self.tell(self.state());
        }
        if is_over {
            self.parts.clear();
            self.find_owners();
        }
    }

    /// Lines up the large Korean companies, each of which is asked once for every report. The
    /// list is there already, and only gets better.
    fn find_owners(&mut self) {
        let mut large: Vec<(f64, String, NaiveDate)> = Vec::new();
        for stock in &self.stocks {
            let code = stock.symbol.as_str();
            let Some(company) = self.korean.get(code) else {
                continue;
            };
            let cap = float(stock.shares).zip(stock.price.to_f64());
            let cap = cap.map_or(0.0, |(shares, price)| shares * price);
            let is_known = self.owned.get(code).is_some_and(|o| o.end == company.end);
            if cap >= LARGE && !is_known {
                large.push((cap, code.to_owned(), company.end));
            }
        }
        // The largest one is the last, which is the first to be taken.
        large.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.unowned = large
            .into_iter()
            .map(|(_, code, end)| (code, end))
            .collect();
    }

    fn find_owner(&mut self, code: String, end: NaiveDate) {
        /// A list that changes all the time can't be read.
        const TOLD_EVERY: usize = 250;
        let found = self.setup.dart_key.as_ref().and_then(|key| {
            let dart = Dart {
                http: &self.http,
                key,
                agent: &agent(""),
            };
            let companies = korean_companies(&dart, &self.cache).ok()?;
            let number = companies.get(&code);
            Some(number.map(|number| dart.owned(number, end)))
        });
        match found {
            Some(Some(Ok(owned))) => {
                self.owned.insert(code, owned);
            }
            // It isn't in the list.
            Some(None) => {}
            // A key that is used up, or no internet. The next time goes on from here.
            _ => self.unowned.clear(),
        }
        if self.unowned.len().is_multiple_of(TOLD_EVERY) {
            self.cache.put(OWNED, &self.owned);
            self.tell(self.state());
        }
    }
}

enum Found {
    American(HashMap<u32, Measured>),
    Korean(HashMap<String, Measured>),
}

enum Progress {
    Part(f32),
    Done(Result<Found, String>),
}

/// Ends when nobody can ask any more.
pub fn run(setup: Setup, inbox: &Receiver<Input>, emit: &Emit) {
    /// How long a result lies there at most.
    const LOOK_EVERY: Duration = Duration::from_millis(200);
    let (results, progress) = channel();
    let mut census = Census::new(setup, emit, results);
    census.newer = census.cache.get(NEWER, Duration::MAX).unwrap_or_default();
    // What another page has found is no reason to ask for anything.
    let is_wish = |input: &Input| !matches!(input, Input::Measured(..));
    let mut is_open = true;
    while is_open || !census.parts.is_empty() || !census.unowned.is_empty() {
        let is_busy = !census.parts.is_empty() || !census.unowned.is_empty();
        let wait = match (census.unowned.is_empty(), is_busy) {
            (false, _) => Duration::ZERO,
            (true, true) => LOOK_EVERY,
            (true, false) => Duration::MAX,
        };
        let mut has_asked = false;
        match (is_open, is_busy) {
            (false, _) => std::thread::sleep(wait),
            (true, _) => match next(inbox, wait) {
                Ok(input) => {
                    has_asked = is_wish(&input);
                    census.take(input);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => is_open = false,
            },
        }
        // Only the newest prices count.
        while let Ok(input) = inbox.try_recv() {
            has_asked |= is_wish(&input);
            census.take(input);
        }
        if has_asked {
            census.renew();
        }
        while let Ok((country, progress)) = progress.try_recv() {
            census.learn(country, progress);
        }
        if let Some((code, end)) = census.unowned.pop() {
            census.find_owner(code, end);
        }
    }
}

fn next(inbox: &Receiver<Input>, wait: Duration) -> Result<Input, RecvTimeoutError> {
    match wait {
        Duration::MAX => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
        wait => inbox.recv_timeout(wait),
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;

    fn stock(symbol: &str, price: Decimal, shares: Decimal) -> Listed {
        Listed {
            symbol: Symbol::new(symbol),
            name: symbol.into(),
            market: "NASDAQ".into(),
            price,
            shares: Some(shares),
            is_depositary: false,
        }
    }

    fn company() -> Measured {
        Measured {
            revenue: Some(1000.0),
            revenue_before: Some(800.0),
            income: Some(100.0),
            income_before: Some(-10.0),
            operating: Some(150.0),
            ebitda: Some(200.0),
            free_cash: Some(50.0),
            dividends: Some(20.0),
            equity: Some(500.0),
            liabilities: Some(250.0),
            net_debt: Some(-400.0),
            shares: Some(100.0),
            ..Measured::new("2026-09-30".parse().unwrap())
        }
    }

    #[test]
    fn figures_get_a_price() {
        let row = row(
            &stock("ABC", dec!(10), dec!(101)),
            &company(),
            None,
            Some(1000.0),
        );
        let value = |metric| row.values.get(metric);
        assert_eq!(value(Metric::MarketCap), Some(1_010_000.0));
        assert_eq!(value(Metric::Per), Some(10.1));
        assert_eq!(value(Metric::EvEbitda), Some(3.05));
        assert_eq!(value(Metric::RevenueGrowth), Some(0.25));
        // It grew from a loss, so there is no rate.
        assert_eq!(value(Metric::IncomeGrowth), None);
        assert!(row.is_turned);
        assert_eq!(value(Metric::CurrentRatio), None);
    }

    #[test]
    fn what_cant_be_right_is_unknown() {
        let value = |stock: &Listed, company: &Measured, metric| {
            row(stock, company, None, Some(1.0)).values.get(metric)
        };
        // A hundred times the shares.
        let odd = stock("ABC", dec!(10), dec!(1));
        assert_eq!(value(&odd, &company(), Metric::Per), None);
        assert_eq!(value(&odd, &company(), Metric::Roe), Some(0.2));
        // A whole company for a tenth of its yearly profit.
        let cheap = stock("ABC", dec!(0.1), dec!(100));
        assert_eq!(value(&cheap, &company(), Metric::Pbr), None);
        // Nobody knows what the receipt stands for.
        let receipt = Listed {
            is_depositary: true,
            ..stock("ABC", dec!(10), dec!(100))
        };
        assert_eq!(value(&receipt, &company(), Metric::MarketCap), None);
        // All classes count if the company doesn't tell how many shares there are.
        let silent = Measured {
            shares: None,
            ..company()
        };
        let one = stock("ABC.B", dec!(10), dec!(100));
        assert_eq!(market_cap(&one, &silent, Some(3000.0)), Some(3000.0));
        assert_eq!(market_cap(&one, &company(), Some(3000.0)), Some(1000.0));
        // A loss has no multiple.
        let loss = Measured {
            income: Some(-5.0),
            ..company()
        };
        let plain = stock("ABC", dec!(10), dec!(100));
        assert_eq!(value(&plain, &loss, Metric::Per), None);
        assert_eq!(value(&plain, &loss, Metric::Pbr), Some(2.0));
    }

    #[test]
    fn a_company_that_was_looked_at_is_compared_by_what_is_newer() {
        let quarter = |income: i64| Figures {
            revenue: Some(dec!(100)),
            net_income: Some(income.into()),
            ..Figures::default()
        };
        let statements = Statements {
            currency: vs_core::Currency::Usd,
            latest: Figures {
                revenue: Some(dec!(440)),
                net_income: Some(dec!(40)),
                ..Figures::default()
            },
            years: Vec::new(),
            quarters: [5; 4].into_iter().chain([10; 4]).map(quarter).collect(),
            history: Vec::new(),
            equity: Some(dec!(200)),
            assets: None,
            liabilities: None,
            current_assets: None,
            current_liabilities: None,
            debt: None,
            cash: None,
            dividend_per_share: None,
            splits: Vec::new(),
            shares: Some(dec!(10)),
            source: "SEC EDGAR".into(),
            as_of: Some("2026-09-30".parse().unwrap()),
            notes: Vec::new(),
            is_behind: false,
            is_depositary: false,
        };
        let citi = Symbol::new("C");
        let new = Measured::of(&statements, &citi).unwrap();
        assert_eq!(new.revenue_before, Some(400.0));
        assert_eq!(new.income_before, Some(20.0));

        let told = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let heard = told.clone();
        let emit: Emit = std::sync::Arc::new(move |event| heard.lock().unwrap().push(event));
        let dir = std::env::temp_dir().join(format!("vs-census-newer-{}", std::process::id()));
        let setup = Setup {
            dir: dir.clone(),
            contact: String::new(),
            dart_key: None,
        };
        let mut census = Census::new(setup, &emit, channel().0);
        census.stocks = vec![stock("C", dec!(50), dec!(10))];
        let cik = census.cik(&citi).unwrap();
        let old = Measured {
            end: "2025-12-31".parse().unwrap(),
            ..company()
        };
        census.american.insert(cik, old);
        let end = |census: &Census| census.company(&citi).unwrap().end.to_string();
        assert_eq!(end(&census), "2025-12-31");
        census.take(Input::Measured(citi.clone(), new.clone()));
        census.take(Input::Measured(citi.clone(), new));
        assert_eq!(end(&census), "2026-09-30");
        // It is told at once, and only once.
        let told = told.lock().unwrap();
        let [Event::Screening(screening)] = told.as_slice() else {
            panic!("{}", told.len());
        };
        assert_eq!(screening.rows[0].values.get(Metric::Per), Some(12.5));
        // As soon as everybody has the same quarter, all are made in the same way again.
        census.american.get_mut(&cik).unwrap().end = "2026-09-26".parse().unwrap();
        assert_eq!(end(&census), "2026-09-26");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Everything without the broker, for stocks with made-up prices and numbers of shares:
    /// `VS_SEC_CONTACT=… VS_DART_KEY=… VS_STOCKS="KO=70:4300000000,AAPL=250"
    /// cargo test -p vs-data real_census -- --ignored --nocapture`. `VS_STOCKS` can also be a file.
    #[test]
    #[ignore = "needs a key and the internet"]
    fn real_census() {
        let var = |name| std::env::var(name).unwrap();
        let dir = std::env::temp_dir().join("value-scope-census");
        let stocks = var("VS_STOCKS");
        let stocks = std::fs::read_to_string(&stocks).unwrap_or(stocks);
        let stocks = stocks.trim().split(',').map(|text| {
            let (symbol, price) = text.split_once('=').unwrap();
            let (price, shares) = price.split_once(':').unwrap_or((price, ""));
            Listed {
                shares: shares.parse().ok(),
                ..stock(symbol, price.parse().unwrap(), Decimal::ONE)
            }
        });
        let started = std::time::Instant::now();
        let (sender, inbox) = channel();
        let listed = Event::Listed(stocks.collect(), Some(dec!(1400)));
        sender.send(Input::Seen(listed)).unwrap();
        drop(sender);
        let setup = Setup {
            dir,
            contact: var("VS_SEC_CONTACT"),
            dart_key: Some(Secret(var("VS_DART_KEY").trim().into())),
        };
        let emit: Emit = std::sync::Arc::new(move |event| {
            let Event::Screening(found) = event else {
                return;
            };
            println!(
                "{:?} {:?} {:?}",
                started.elapsed(),
                found.state,
                found.notes
            );
            if matches!(found.state, ScreenState::Loading(_)) {
                return;
            }
            println!("{} rows", found.rows.len());
            for preset in vs_core::Preset::ALL {
                let (by, is_rising) = preset.order();
                let chosen = preset.filter().choose(&found.rows, by, is_rising);
                println!("-- {} {}", preset.name(), chosen.len());
                for row in chosen.iter().take(12) {
                    let values = Metric::ALL.iter().filter_map(|metric| {
                        let value = row.values.get(*metric)?;
                        Some(format!("{metric:?} {value:.3}"))
                    });
                    println!("{} {}", row.symbol, values.collect::<Vec<_>>().join(" "));
                }
            }
            for row in found.rows.iter().take(12) {
                println!("== {} {:?} turned {}", row.symbol, row.as_of, row.is_turned);
                for metric in Metric::ALL {
                    print!("{metric:?} {:.3?} ", row.values.get(metric));
                }
                println!();
            }
        });
        run(setup, &inbox, &emit);
    }
}
