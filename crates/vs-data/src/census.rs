//! The figures of all companies, to find some by conditions.
//!
//! Starts when the broker tells all stocks with their prices, which it does once somebody
//! wants to search. What was collected is good for a day, and prices are put on it anew.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use vs_core::{
    Command, Country, Event, Listed, Metric, Origin, ScreenState, Screening, Secret, Symbol,
    Values, screen,
};

use crate::company::{Cache, american_companies, korean_companies, plain, sec_contact, trouble};
use crate::dart::all::Owned;
use crate::dart::{Dart, Trouble};
use crate::http::{Http, agent};
use crate::newsroom::now;
use crate::{Emit, Input, Settings, ciks, sec, statements};

const DAY: Duration = Duration::from_secs(20 * 3600);
/// Old figures are better than none while new ones are on the way.
const MONTH: Duration = Duration::from_secs(30 * 24 * 3600);
/// Go up when more is made of the reports, as what was kept lacks it.
const AMERICAN: &str = "census-us-2";
const KOREAN: &str = "census-kr-1";

const NO_KEY: &str = "국내 종목의 재무 지표를 보려면 설정에서 OpenDART 인증키를 입력해 주세요.";
const NO_CONTACT: &str =
    "설정에서 SEC 연락처를 입력하면 미국 중소형주까지 모두 찾습니다. 지금은 일부가 빠져 있습니다.";
const NO_RATE: &str = "환율을 받지 못해 미국 종목의 시가총액을 원화로 바꾸지 못했습니다.";
const MINORITIES: &str = "시가총액 3,000억 원 미만인 국내 종목의 순이익과 자본에는 자회사의 다른 주주 몫도 들어 있어, 지주회사는 PER와 PBR이 실제보다 낮을 수 있습니다.";
const OWNED: &str = "census-owned-1";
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
    korean: HashMap<String, Measured>,
    /// By the code of the stock.
    owned: HashMap<String, Owned>,
    /// The whole list of the SEC, and the one that comes with the app.
    ciks: HashMap<String, u32>,
    known: HashMap<&'static str, u32>,
    /// Why something is missing, by country.
    troubles: HashMap<Country, String>,
}

impl Census<'_> {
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
            Country::Us => self.american.get(&self.cik(symbol)?),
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
            notes.push(format!(
                "재무제표를 찾지 못한 {missing}개 종목은 빠져 있습니다. 우선주, 새로 상장한 회사, SEC에 분기 실적을 내지 않는 해외 기업이 많습니다."
            ));
        }
        let state = match state {
            ScreenState::Ready if rows.is_empty() => {
                let why = notes.first().cloned();
                ScreenState::Failed(why.unwrap_or_else(|| "재무 자료를 받지 못했습니다.".into()))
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
            }
            _ => {}
        }
    }

    /// Everything that isn't from today.
    fn renew(&mut self) {
        if self.stocks.is_empty() {
            return;
        }
        if self.american.is_empty() {
            self.american = self.cache.get(AMERICAN, MONTH).unwrap_or_default();
        }
        if self.korean.is_empty() {
            self.korean = self.cache.get(KOREAN, MONTH).unwrap_or_default();
        }
        let is_old = |name| self.cache.age(name).is_none_or(|age| age >= DAY);
        let (is_american_old, is_korean_old) = (
            self.american.is_empty() || is_old(AMERICAN),
            self.setup.dart_key.is_some() && (self.korean.is_empty() || is_old(KOREAN)),
        );
        if self.owned.is_empty() {
            self.owned = self.cache.get(OWNED, Duration::MAX).unwrap_or_default();
        }
        self.troubles.clear();
        if self.setup.dart_key.is_none() && self.korean.is_empty() {
            self.troubles.insert(Country::Kr, NO_KEY.into());
        }
        let list = american_companies(&self.http, &self.setup.contact, &self.cache);
        self.ciks = list.unwrap_or_default();
        if !is_american_old && !is_korean_old {
            self.tell(ScreenState::Ready);
            return self.find_owners();
        }
        // With figures of yesterday nobody has to wait.
        let is_first = self.american.is_empty() || (is_korean_old && self.korean.is_empty());
        let state = |part| match is_first {
            true => ScreenState::Loading(part),
            false => ScreenState::Ready,
        };
        self.tell(state(0.0));
        if is_korean_old {
            match self.count_koreans() {
                Ok(found) => {
                    self.cache.put(KOREAN, &found);
                    self.korean = found;
                }
                Err(why) => {
                    self.troubles.insert(Country::Kr, why);
                }
            }
        }
        if is_american_old {
            let moved = self.ciks.iter().filter_map(|(ticker, new)| {
                let old = self.known.get(ticker.as_str())?;
                (new != old).then_some((*new, *old))
            });
            let moved: Vec<(u32, u32)> = moved.collect();
            let mut told = 0.0;
            self.tell(state(0.05));
            let found = sec::all::everybody(
                &self.http,
                &agent(&self.setup.contact),
                now().date_naive(),
                &moved,
                |part| {
                    // The rows are the same all the time, and there are thousands.
                    if is_first && part - told >= 0.05 {
                        told = part;
                        self.tell(state(0.05 + 0.95 * part));
                    }
                },
            );
            match found {
                Ok(found) => {
                    self.cache.put(AMERICAN, &found);
                    self.american = found;
                }
                Err(failure) => {
                    self.troubles.insert(Country::Us, trouble("SEC", &failure));
                }
            }
        }
        self.tell(ScreenState::Ready);
        self.find_owners();
    }

    /// Asks each large Korean company once for every report. The list is there already, and only
    /// gets better.
    fn find_owners(&mut self) {
        /// A list that changes all the time can't be read.
        const TOLD_EVERY: usize = 250;
        let Some(key) = self.setup.dart_key.clone() else {
            return;
        };
        let dart = Dart {
            http: &self.http.clone(),
            key: &key,
            agent: &agent(""),
        };
        let Ok(companies) = korean_companies(&dart, &self.cache) else {
            return;
        };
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
        large.sort_by(|a, b| b.0.total_cmp(&a.0));
        let all = large.len();
        for (i, (_, code, end)) in large.into_iter().enumerate() {
            let Some(number) = companies.get(&code) else {
                continue;
            };
            // A key that is used up, or no internet. The next time goes on from here.
            let Ok(owned) = dart.owned(number, end) else {
                break;
            };
            self.owned.insert(code, owned);
            if (i + 1) % TOLD_EVERY == 0 || i + 1 == all {
                self.cache.put(OWNED, &self.owned);
                self.tell(ScreenState::Ready);
            }
        }
    }

    fn count_koreans(&self) -> Result<HashMap<String, Measured>, String> {
        let dart = Dart {
            http: &self.http,
            key: self.setup.dart_key.as_ref().ok_or(NO_KEY)?,
            agent: &agent(""),
        };
        let wanted = |stock: &String| self.stocks.iter().any(|s| s.symbol.as_str() == stock);
        let found = korean_companies(&dart, &self.cache).and_then(|mut companies| {
            // Many aren't traded any more.
            companies.retain(|stock, _| wanted(stock));
            dart.everybody(&companies, now().date_naive())
        });
        found.map_err(|trouble| match trouble {
            Trouble::Empty => "OpenDART에 재무 자료가 없습니다.".into(),
            Trouble::Key(why) | Trouble::Other(why) => why,
        })
    }
}

/// Ends when nobody can ask any more.
pub fn run(setup: Setup, inbox: &Receiver<Input>, emit: &Emit) {
    let mut census = Census {
        emit,
        http: Http::new(),
        cache: Cache::new(&setup.dir),
        setup,
        stocks: Vec::new(),
        rate: None,
        american: HashMap::new(),
        korean: HashMap::new(),
        owned: HashMap::new(),
        ciks: HashMap::new(),
        known: ciks::all(),
        troubles: HashMap::new(),
    };
    while let Ok(input) = inbox.recv() {
        census.take(input);
        // Only the newest prices count.
        while let Ok(input) = inbox.try_recv() {
            census.take(input);
        }
        census.renew();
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
        let (sender, inbox) = std::sync::mpsc::channel();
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
