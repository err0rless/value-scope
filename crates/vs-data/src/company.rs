//! Figures and filings of the stock on screen.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use vs_core::{
    Command, Country, Event, Filing, Link, Origin, Payouts, Phrase, Quote, Secret, Source, Stock,
    Symbol, Tone, Yearly, is_english, phrase, sample, tr, trf,
};

use crate::census::Measured;
use crate::ciks::known;
use crate::dart::{Dart, Trouble};
use crate::document;
use crate::http::{Failure, Http, agent};
use crate::newsroom::now;
use crate::quarterly::{self, Told, What};
use crate::statements::{self, Statements, assess};
use crate::{Emit, Input, Settings, economy, fund, sec};

const HOUR: Duration = Duration::from_secs(3600);
const STATEMENTS_LAST: Duration = Duration::from_secs(12 * 3600);
const LISTS_LAST: Duration = Duration::from_secs(7 * 24 * 3600);
/// Goes up when more is made of the reports, as what was kept lacks it.
const REPORTS: u32 = 5;
const FOREVER: Duration = Duration::MAX;
const FILINGS_LAST: Duration = Duration::from_secs(10 * 60);
/// Ratios follow the price, but nobody reads them every tick.
const RATIOS_EVERY: Duration = Duration::from_secs(5);

const NO_KEY: Phrase = phrase(
    "국내 기업의 재무제표와 공시를 보려면 설정에서 OpenDART 인증키를 입력해 주세요. 인증키는 opendart.fss.or.kr에서 무료로 발급됩니다.",
    "To see financials and filings of Korean companies, enter an OpenDART key in Settings. Keys are free at opendart.fss.or.kr.",
);
const NO_CIK: Phrase = phrase(
    "이 종목의 SEC 등록번호를 아직 모릅니다. 설정에서 SEC 연락처를 입력하면 전체 종목 목록을 받을 수 있습니다.",
    "The SEC number of this stock is not known yet. Enter an SEC contact in Settings to load the full list of stocks.",
);
const NO_CONTACT: Phrase = phrase(
    "SEC는 공시 원문을 요청할 때 연락처를 요구합니다. 설정에서 SEC 연락처(이메일)를 입력해 주세요. SEC에만 전송됩니다.",
    "The SEC asks for a contact when documents are requested. Enter an SEC contact (email) in Settings. It is sent only to the SEC.",
);
const ETF: Phrase = phrase(
    "ETF는 기업이 아니라서 재무제표가 없습니다.",
    "An ETF is not a company, so it has no financial statements.",
);
const NO_FUND_KEY: Phrase = phrase(
    "ETF는 기업이 아니라서 재무제표가 없습니다. 분배율을 보려면 설정에서 Tiingo 토큰을 입력해 주세요. 토큰은 tiingo.com에서 무료로 발급됩니다.",
    "An ETF is not a company, so it has no financial statements. To see its distribution yield, enter a Tiingo token in Settings. Tokens are free at tiingo.com.",
);
const NO_FUND: Phrase = phrase(
    "ETF는 기업이 아니라서 재무제표가 없고, Tiingo에는 이 ETF의 분배금 자료가 없습니다.",
    "An ETF is not a company, so it has no financial statements, and Tiingo has no distributions for this one.",
);
const NO_PAY_KEY: Phrase = phrase(
    "배당락일과 지난 배당금을 보려면 설정에서 Tiingo 토큰을 입력해 주세요. 토큰은 tiingo.com에서 무료로 발급됩니다.",
    "To see ex-dates and past dividends, enter a Tiingo token in Settings. Tokens are free at tiingo.com.",
);
const NO_PAY: Phrase = phrase(
    "Tiingo에 이 종목의 배당 기록이 없습니다.",
    "Tiingo has no dividend record for this stock.",
);
const OFFLINE: Phrase = phrase("인터넷에 연결할 수 없습니다.", "No internet connection.");

/// Files that can be thrown away at any time.
#[derive(Clone)]
pub struct Cache(PathBuf);

impl Cache {
    /// In the folder of the app.
    pub fn new(dir: &Path) -> Self {
        Self(dir.join("cache"))
    }

    fn path(&self, name: &str) -> PathBuf {
        let safe = |c: char| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        };
        let name: String = name.chars().map(safe).collect();
        self.0.join(format!("{name}.json"))
    }

    pub fn get<T: DeserializeOwned>(&self, name: &str, lasts: Duration) -> Option<T> {
        let is_fresh = self.age(name)? < lasts;
        is_fresh.then(|| read(&self.path(name))).flatten()
    }

    /// How long ago it was written.
    pub fn age(&self, name: &str) -> Option<Duration> {
        let written = std::fs::metadata(self.path(name)).ok()?.modified().ok()?;
        SystemTime::now().duration_since(written).ok()
    }

    pub fn put(&self, name: &str, value: &impl Serialize) {
        write(&self.path(name), value);
    }
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// A lost cache only costs time, so failures don't matter.
fn write(path: &Path, value: &impl Serialize) {
    let Ok(text) = serde_json::to_vec(value) else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let unfinished = path.with_extension("new");
    if std::fs::write(&unfinished, text).is_ok() {
        let _ = std::fs::rename(&unfinished, path);
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    sec_contact: String,
}

/// Earlier versions kept what funds pay, which the free plan of Tiingo doesn't allow.
fn forget_old_funds(dir: &Path) {
    let files = std::fs::read_dir(Cache::new(dir).0).into_iter().flatten();
    for file in files.flatten() {
        if file.file_name().to_string_lossy().starts_with("fund-") {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// `BRK.B` and `BRK-B`
pub fn plain(ticker: &str) -> String {
    ticker.replace(['.', '/'], "-")
}

/// The numbers at the SEC by plain tickers. It only gives the list to those who say how to
/// reach them.
pub fn american_companies(
    http: &Http,
    contact: &str,
    cache: &Cache,
) -> Result<HashMap<String, u32>, String> {
    const NAME: &str = "sec-companies";
    if let Some(list) = cache.get(NAME, LISTS_LAST) {
        return Ok(list);
    }
    if contact.is_empty() {
        return Err(NO_CIK.into());
    }
    let url = "https://www.sec.gov/files/company_tickers.json";
    let bytes = http.get(url, &agent(contact));
    let bytes = bytes.map_err(|f| trouble("SEC", &f))?;
    let list: HashMap<String, Listed> =
        serde_json::from_slice(&bytes).map_err(|_| trouble("SEC", &Failure::Malformed))?;
    let list = list.into_values().map(|c| (plain(&c.ticker), c.cik_str));
    let list: HashMap<String, u32> = list.collect();
    cache.put(NAME, &list);
    Ok(list)
}

/// The numbers at DART by the codes of stocks.
pub fn korean_companies(dart: &Dart, cache: &Cache) -> Result<HashMap<String, String>, Trouble> {
    const NAME: &str = "dart-companies";
    if let Some(list) = cache.get(NAME, LISTS_LAST) {
        return Ok(list);
    }
    let list = dart.companies()?;
    cache.put(NAME, &list);
    Ok(list)
}

/// What the user told about reaching them, for the SEC alone.
pub fn sec_contact(dir: &Path) -> String {
    let kept: Option<Kept> = read(&dir.join("research.json"));
    kept.unwrap_or_default().sec_contact
}

struct Desk<'a> {
    emit: &'a Emit,
    http: Http,
    settings: Settings,
    kept: Kept,
    cache: Cache,
    stocks: HashMap<Symbol, Stock>,
    quotes: HashMap<Symbol, Quote>,
    open: Option<Symbol>,
    /// The codes of OpenDART for Korean stocks.
    companies: Option<HashMap<String, String>>,
    /// Or why there are none.
    statements: HashMap<Symbol, (Instant, Result<Statements, String>)>,
    others: Option<Sender<Input>>,
    /// What funds pay, or why that isn't known.
    funds: HashMap<Symbol, (Instant, Result<Payouts, String>)>,
    /// Of the stock whose deeper page is open, until it is left.
    paying: Option<(Symbol, bool)>,
    /// What an account owns, as long as somebody looks at its dividends.
    owned: Vec<Symbol>,
    yearly: HashMap<Symbol, Result<Yearly, String>>,
    filings: HashMap<Symbol, (Instant, Vec<Filing>)>,
    american: HashMap<Symbol, (Instant, American)>,
    /// The stock and price on screen.
    shown: Option<(Symbol, Option<Decimal>, Instant)>,
}

/// A company at the SEC.
#[derive(Clone)]
struct American {
    cik: u32,
    /// The number of the company that this one goes on from.
    before: Option<u32>,
    filings: Vec<Filing>,
    reports: Vec<sec::Report>,
    releases: Vec<sec::Release>,
}

#[derive(Deserialize)]
struct Listed {
    cik_str: u32,
    ticker: String,
}

/// Whether there is nothing newer to get.
fn is_whole(found: &Result<Statements, String>) -> bool {
    found.as_ref().is_ok_and(|s| !s.is_behind)
}

pub fn trouble(source: &str, failure: &Failure) -> String {
    match failure {
        Failure::Offline => OFFLINE.into(),
        Failure::Status(429 | 403) => {
            trf!(
                "{source}가 요청을 거절했습니다. 잠시 뒤에 다시 시도해 주세요.",
                "{source} refused the request. Try again in a moment."
            )
        }
        Failure::Status(404) => trf!(
            "{source}에 이 기업의 자료가 없습니다.",
            "{source} has no data on this company."
        ),
        Failure::Status(code) => trf!(
            "{source}가 응답하지 않습니다 ({code}).",
            "{source} is not responding ({code})."
        ),
        Failure::Malformed => trf!(
            "{source}의 응답을 읽지 못했습니다.",
            "Could not read the answer from {source}."
        ),
    }
}

impl<'a> Desk<'a> {
    fn new(settings: Settings, emit: &'a Emit) -> Self {
        let dir = settings.dir.clone();
        forget_old_funds(&dir);
        Self {
            emit,
            http: Http::new(),
            kept: read(&dir.join("research.json")).unwrap_or_default(),
            cache: Cache::new(&dir),
            settings,
            stocks: HashMap::new(),
            quotes: HashMap::new(),
            open: None,
            companies: None,
            statements: HashMap::new(),
            funds: HashMap::new(),
            paying: None,
            owned: Vec::new(),
            yearly: HashMap::new(),
            filings: HashMap::new(),
            american: HashMap::new(),
            shown: None,
            others: None,
        }
    }
}

impl Desk<'_> {
    fn tell(&self, event: Event) {
        (self.emit)(event);
    }

    fn link(&self, source: Source, link: Link) {
        self.tell(Event::Link(source, link));
    }

    fn is_sample(&self, symbol: &Symbol) -> bool {
        self.quotes
            .get(symbol)
            .is_none_or(|q| q.origin == Origin::Sample)
    }

    fn take(&mut self, input: Input) {
        match input {
            Input::Command(Command::Open(symbol)) => {
                self.open = Some(symbol);
                self.shown = None;
            }
            Input::Command(Command::Refresh) => {
                // What has just been loaded is fresh enough.
                let is_fresh = |at: &Instant| at.elapsed() < Duration::from_secs(60);
                self.filings.retain(|_, (at, _)| is_fresh(at));
                self.american.retain(|_, (at, _)| is_fresh(at));
                self.statements
                    .retain(|_, (at, found)| is_whole(found) || is_fresh(at));
                self.funds
                    .retain(|_, (at, found)| found.is_ok() || is_fresh(at));
                self.shown = None;
                self.pay_again();
            }
            Input::Command(Command::LoadPayouts(symbol)) => {
                if symbol.is_none() {
                    self.tell(Event::Payouts(None));
                }
                self.paying = symbol.map(|symbol| (symbol, false));
            }
            Input::Command(Command::LoadIncome(owned)) => {
                let owned = owned.unwrap_or_default();
                // Nothing of Tiingo stays when nobody looks at it any more.
                self.yearly.retain(|symbol, _| owned.contains(symbol));
                self.owned = owned;
                self.tell(Event::Yearly(self.yearly.clone()));
            }
            Input::Command(Command::SaveDartKey(key)) => self.save_key(key),
            Input::Command(Command::DeleteDartKey) => {
                match (self.settings.keep_key)(Source::Dart, None) {
                    Ok(()) => {
                        self.settings.dart_key = None;
                        self.link(Source::Dart, Link::Missing);
                        self.forget_korean();
                    }
                    Err(detail) => self.tell(Event::Message {
                        tone: Tone::Problem,
                        title: tr!(
                            "OpenDART 인증키를 삭제하지 못함",
                            "Could not delete the OpenDART key"
                        )
                        .into(),
                        detail,
                    }),
                }
            }
            Input::Command(Command::SaveFundKey(key)) => self.save_fund_key(key),
            Input::Command(Command::DeleteFundKey) => {
                match (self.settings.keep_key)(Source::Tiingo, None) {
                    Ok(()) => {
                        self.settings.fund_key = None;
                        self.link(Source::Tiingo, Link::Missing);
                        self.forget_funds();
                    }
                    Err(detail) => self.tell(Event::Message {
                        tone: Tone::Problem,
                        title: tr!(
                            "Tiingo 토큰을 삭제하지 못함",
                            "Could not delete the Tiingo token"
                        )
                        .into(),
                        detail,
                    }),
                }
            }
            Input::Command(Command::SetSecContact(contact)) => {
                self.kept.sec_contact = contact.trim().to_owned();
                write(&self.settings.dir.join("research.json"), &self.kept);
                self.statements.retain(|_, (_, found)| is_whole(found));
                self.shown = None;
            }
            Input::Read(filing, most, answer) => {
                // The one who asked may have given up.
                let _ = answer.send(self.read_filing(&filing, most));
            }
            Input::Seen(Event::Stock(stock)) => {
                self.stocks.insert(stock.symbol.clone(), stock);
            }
            Input::Seen(Event::Quote(quote)) => {
                let (symbol, origin) = (quote.symbol.clone(), quote.origin);
                let before = self.quotes.insert(symbol.clone(), quote);
                // Samples give way to real figures at once.
                if before.is_none_or(|b| b.origin != origin) {
                    let is_real = |f: &Filing| f.origin == Origin::Live;
                    if self
                        .filings
                        .get(&symbol)
                        .is_some_and(|(_, f)| !f.iter().any(is_real))
                    {
                        self.filings.remove(&symbol);
                    }
                    self.shown = None;
                }
            }
            _ => {}
        }
    }

    fn forget_korean(&mut self) {
        self.statements.retain(|s, _| s.country() != Country::Kr);
        self.filings.retain(|s, _| s.country() != Country::Kr);
        self.shown = None;
    }

    fn forget_funds(&mut self) {
        self.funds.clear();
        self.shown = None;
        self.pay_again();
    }

    /// What failed before may work now.
    fn pay_again(&mut self) {
        self.yearly.retain(|_, found| found.is_ok());
        if let Some((_, is_told)) = &mut self.paying {
            *is_told = false;
        }
    }

    fn save_fund_key(&mut self, key: Secret) {
        let key = Secret(key.0.trim().to_owned());
        if !fund::is_plausible(&key) {
            let why = tr!(
                "Tiingo 토큰은 영문과 숫자로만 되어 있습니다.",
                "A Tiingo token has only letters and digits."
            );
            return self.link(Source::Tiingo, Link::Failed(why.into()));
        }
        self.link(Source::Tiingo, Link::Connecting);
        if let Err(fund::Trouble::Key(why) | fund::Trouble::Other(why)) =
            fund::check(&self.http, &key)
        {
            return self.link(Source::Tiingo, Link::Failed(why));
        }
        if let Err(detail) = (self.settings.keep_key)(Source::Tiingo, Some(&key)) {
            // It works until the app closes.
            self.tell(Event::Message {
                tone: Tone::Problem,
                title: tr!(
                    "Tiingo 토큰을 저장하지 못함",
                    "Could not save the Tiingo token"
                )
                .into(),
                detail,
            });
        }
        self.settings.fund_key = Some(key);
        self.link(Source::Tiingo, Link::Connected);
        self.forget_funds();
    }

    fn load_fund(&self, symbol: &Symbol) -> Result<Payouts, String> {
        // Tiingo knows none from Korea.
        if symbol.country() != Country::Us {
            return Err(ETF.into());
        }
        self.ask_tiingo(symbol, &NO_FUND_KEY, &NO_FUND)
    }

    /// `missing` says what to do without a token, and `none` that there is nothing.
    fn ask_tiingo(&self, symbol: &Symbol, missing: &str, none: &str) -> Result<Payouts, String> {
        let key = self.settings.fund_key.as_ref().ok_or(missing)?;
        match fund::load(&self.http, key, symbol, now().date_naive()) {
            Ok(fund) => {
                self.link(Source::Tiingo, Link::Connected);
                Ok(fund)
            }
            Err(fund::Trouble::Empty) => Err(none.into()),
            Err(fund::Trouble::Key(why)) => {
                self.link(Source::Tiingo, Link::Failed(why.clone()));
                Err(why)
            }
            Err(fund::Trouble::Other(why)) => Err(why),
        }
    }

    fn show_fund(&mut self, symbol: &Symbol) {
        let is_fresh = |(at, found): &(Instant, Result<Payouts, String>)| {
            at.elapsed()
                < if found.is_ok() {
                    STATEMENTS_LAST
                } else {
                    HOUR / 6
                }
        };
        // The free plan of Tiingo allows no file of it, and no memory of what isn't looked at.
        self.funds
            .retain(|known, (_, found)| known == symbol || found.is_err());
        if !self.funds.get(symbol).is_some_and(is_fresh) {
            let found = self.load_fund(symbol);
            self.funds.insert(symbol.clone(), (Instant::now(), found));
        }
        self.tell(match &self.funds[symbol].1 {
            Ok(fund) => Event::Fund(Box::new(fund.clone())),
            Err(why) => Event::NoFundamentals(symbol.clone(), why.clone()),
        });
    }

    fn save_key(&mut self, key: Secret) {
        let key = Secret(key.0.trim().to_owned());
        // The key goes into an address, so nothing else may be in it.
        let is_plausible = key.0.len() == 40 && key.0.bytes().all(|b| b.is_ascii_alphanumeric());
        if !is_plausible {
            let why = tr!(
                "OpenDART 인증키는 영문과 숫자 40자리입니다.",
                "An OpenDART key is 40 letters and digits."
            );
            return self.link(Source::Dart, Link::Failed(why.into()));
        }
        self.link(Source::Dart, Link::Connecting);
        let dart = Dart {
            http: &self.http,
            key: &key,
            agent: &agent(""),
        };
        if let Err(Trouble::Key(why) | Trouble::Other(why)) = dart.check() {
            return self.link(Source::Dart, Link::Failed(why));
        }
        if let Err(why) = (self.settings.keep_key)(Source::Dart, Some(&key)) {
            // It works until the app closes.
            self.tell(Event::Message {
                tone: Tone::Problem,
                title: tr!(
                    "OpenDART 인증키를 저장하지 못함",
                    "Could not save the OpenDART key"
                )
                .into(),
                detail: why,
            });
        }
        self.settings.dart_key = Some(key);
        self.link(Source::Dart, Link::Connected);
        self.forget_korean();
    }

    /// What DART does with the stock. A problem with the key shows in the settings.
    fn with_dart<T>(
        &mut self,
        symbol: &Symbol,
        ask: impl FnOnce(&Dart, &str) -> Result<T, Trouble>,
    ) -> Result<T, String> {
        let key = self.settings.dart_key.clone().ok_or(NO_KEY)?;
        let dart = Dart {
            http: &self.http.clone(),
            key: &key,
            agent: &agent(""),
        };
        let found = self
            .dart_code(&dart, symbol)
            .and_then(|code| ask(&dart, &code));
        if matches!(found, Ok(_) | Err(Trouble::Empty)) {
            self.link(Source::Dart, Link::Connected);
        }
        found.map_err(|trouble| match trouble {
            Trouble::Empty => tr!(
                "OpenDART에 이 종목의 자료가 없습니다.",
                "OpenDART has no data on this stock."
            )
            .into(),
            Trouble::Key(why) => {
                self.link(Source::Dart, Link::Failed(why.clone()));
                why
            }
            Trouble::Other(why) => why,
        })
    }

    fn dart_code(&mut self, dart: &Dart, symbol: &Symbol) -> Result<String, Trouble> {
        if self.companies.is_none() {
            self.companies = Some(korean_companies(dart, &self.cache)?);
        }
        let companies = self.companies.iter().flatten();
        let code = |wanted: &str| companies.clone().find(|(stock, _)| *stock == wanted);
        // Preferred shares belong to the company of the ordinary ones, which end with 0.
        let ordinary = symbol.as_str().get(..5).map(|start| format!("{start}0"));
        let found = code(symbol.as_str()).or_else(|| code(&ordinary?));
        found.map(|(_, code)| code.clone()).ok_or(Trouble::Empty)
    }

    /// The number of a company, and another one that the ticker had before. The list of the SEC
    /// is newer than the one that comes with the app, but it takes an address to get it.
    fn cik(&self, symbol: &Symbol) -> Result<(u32, Option<u32>), String> {
        let wanted = plain(symbol.as_str());
        let known = known(&wanted);
        let listed = american_companies(&self.http, &self.kept.sec_contact, &self.cache);
        let why = tr!(
            "SEC 목록에 없는 종목입니다. ETF이거나 해외 기업일 수 있습니다.",
            "This stock is not on the SEC list. It may be an ETF or a foreign company."
        );
        match (listed.map(|list| list.get(&wanted).copied()), known) {
            (Ok(Some(new)), known) => Ok((new, known.filter(|old| *old != new))),
            (_, Some(known)) => Ok((known, None)),
            (Ok(None), None) => Err(why.into()),
            (Err(why), None) => Err(why),
        }
    }

    fn ask_sec<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let url = format!("https://data.sec.gov/{path}");
        let found = self.http.get(&url, &agent(&self.kept.sec_contact));
        let found = found.and_then(|b| serde_json::from_slice(&b).map_err(|_| Failure::Malformed));
        match &found {
            Ok(_) => self.link(Source::Sec, Link::Connected),
            // Only this company is missing.
            Err(Failure::Status(404)) => {}
            Err(failure) => self.link(Source::Sec, Link::Failed(trouble("SEC", failure))),
        }
        found.map_err(|f| trouble("SEC", &f))
    }

    /// The number of a company, and what it filed lately.
    fn american(&mut self, symbol: &Symbol) -> Result<American, String> {
        if let Some((at, company)) = self.american.get(symbol)
            && at.elapsed() < FILINGS_LAST
        {
            return Ok(company.clone());
        }
        let today = now().date_naive();
        let ask = |cik: u32| -> Result<sec::Submissions, String> {
            self.ask_sec(&format!("submissions/CIK{cik:010}.json"))
        };
        let (cik, old) = self.cik(symbol)?;
        let found = ask(cik)?;
        if !found.is_of(symbol) {
            return Err(NO_CIK.into());
        }
        let before = old.and_then(|old| Some((old, ask(old).ok()?)));
        let before = before.filter(|(_, before)| found.follows(before, today));
        let mut company = American {
            cik,
            before: before.as_ref().map(|(old, _)| *old),
            reports: found.reports(cik),
            releases: found.releases(cik, today),
            filings: sec::filings(found, symbol, cik),
        };
        if let Some((old, before)) = before {
            let is_new = |r: &sec::Report| company.reports.iter().all(|other| other.end != r.end);
            let reports: Vec<_> = before.reports(old).into_iter().filter(is_new).collect();
            company.reports.extend(reports);
            let is_new = |f: &Filing| company.filings.iter().all(|other| other.id != f.id);
            let filings = sec::filings(before, symbol, old).into_iter();
            let filings: Vec<_> = filings.filter(is_new).collect();
            company.filings.extend(filings);
            company.filings.sort_by_key(|f| Reverse(f.date));
        }
        self.american
            .insert(symbol.clone(), (Instant::now(), company.clone()));
        Ok(company)
    }

    /// What the SEC has collected, and what only the reports themselves say.
    fn american_statements(&mut self, symbol: &Symbol) -> Result<Statements, String> {
        let American {
            cik,
            before,
            reports,
            releases,
            ..
        } = self.american(symbol)?;
        let ask = |cik: u32| -> Result<sec::Facts, String> {
            self.ask_sec(&format!("api/xbrl/companyfacts/CIK{cik:010}.json"))
        };
        let facts = ask(cik);
        let mut facts = match before.map(ask) {
            // A new company may not have told any figures yet.
            Some(before) if facts.is_err() => before?,
            Some(before) => {
                let mut facts = facts?;
                facts.follow(before?);
                facts
            }
            None => facts?,
        };
        let mut unread = None;
        for report in facts.missing(&reports) {
            let file = self.sec_document(&report.url);
            let file = file.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            if !file.is_ok_and(|file| facts.add(&report, &file)) {
                unread.get_or_insert(report.end);
            }
        }
        let told = facts.receipt();
        let annual = reports.iter().find(|r| r.form != "10-Q");
        let (mut statements, currency) = sec::statements(facts.clone(), symbol, &[])?;
        // Those from abroad tell the SEC the numbers of a year only. Their quarters stand in
        // what they publish.
        let is_abroad = annual.is_some_and(|r| r.form != "10-K");
        let is_old = |end: NaiveDate| (now().date_naive() - end).num_days() > 110;
        if is_abroad && statements.as_of.is_none_or(is_old) && !self.kept.sec_contact.is_empty() {
            let pages = self.pages(releases, &currency);
            statements = sec::statements(facts, symbol, &pages)?.0;
        }
        // Only those from abroad file this form, and only their stocks may be receipts.
        if let Some(report) = annual.filter(|r| r.form == "20-F") {
            let told = told.or_else(|| sec::known_receipt(symbol));
            let told = told.or_else(|| {
                let file = self.sec_document(&report.url).ok()?;
                sec::receipt(&String::from_utf8_lossy(&file))
            });
            statements = statements.per_receipt(told);
        }
        if currency != "USD" {
            let worth = economy::worth(&self.http, &currency, now().date_naive());
            let why = trf!(
                "{currency} 환율을 받지 못해 지표를 계산하지 못했습니다.",
                "No exchange rate for {currency}, so the figures could not be calculated."
            );
            statements = statements.into_dollars(&currency, &worth.map_err(|_| why)?);
        }
        if let Some(end) = unread {
            let day = end.format(tr!("%Y년 %-m월", "%b %Y"));
            let help = if self.kept.sec_contact.is_empty() {
                tr!(
                    " 설정에서 SEC 연락처를 입력하면 보고서에서 직접 읽습니다.",
                    " Enter an SEC contact in Settings to read them from the report itself."
                )
            } else {
                ""
            };
            let note = trf!(
                "{day}까지의 보고서가 나왔지만 수치를 읽지 못했습니다.{help}",
                "A report up to {day} is out, but its figures could not be read.{help}"
            );
            statements.notes.insert(0, note);
            statements.is_behind = true;
        }
        Ok(statements)
    }

    /// What the releases of a company tell of its quarters, newest first.
    fn pages(&self, releases: Vec<sec::Release>, currency: &str) -> Vec<Vec<Told>> {
        /// Two years of quarters, as each release sets them against the year before.
        const ENOUGH: usize = 8;
        /// Most companies publish much else. What has been read once is kept.
        const MOST: usize = 40;
        let mut all: Vec<(NaiveDate, Vec<Told>)> = Vec::new();
        let mut quarters = HashSet::new();
        let mut asked = 0;
        for release in releases {
            let name = format!("sec-told-{}-{}", quarterly::VERSION, release.number);
            let told = self.cache.get::<Vec<Told>>(&name, FOREVER).or_else(|| {
                asked += 1;
                let told = (asked <= MOST).then(|| self.release(&release, currency))??;
                self.cache.put(&name, &told);
                Some(told)
            });
            let Some(told) = told.filter(|told| !told.is_empty()) else {
                continue;
            };
            let sales = told.iter().filter(|t| t.what == What::Revenue);
            quarters.extend(sales.filter(|t| t.months == Some(3)).map(|t| t.end));
            all.push((release.filed, told));
            if quarters.len() >= ENOUGH {
                break;
            }
        }
        all.sort_by_key(|(filed, _)| Reverse(*filed));
        all.into_iter().map(|(_, told)| told).collect()
    }

    /// None if it could not be asked for.
    fn release(&self, release: &sec::Release, currency: &str) -> Option<Vec<Told>> {
        /// A release has an appendix or two.
        const MOST: usize = 4;
        let get = |file: &str| {
            // The SEC wants to be asked ten times a second at most.
            std::thread::sleep(Duration::from_millis(60));
            self.sec_document(&format!("{}/{file}", release.folder))
                .ok()
        };
        let mut all = Vec::new();
        for name in document::pages(&get("index.json")?).iter().take(MOST) {
            all.extend(quarterly::read(&get(name)?, currency, release.filed));
        }
        Some(all)
    }

    /// Unlike the figures, documents are only for those who say how to reach them.
    fn sec_document(&self, url: &str) -> Result<Vec<u8>, String> {
        if self.kept.sec_contact.is_empty() {
            return Err(NO_CONTACT.into());
        }
        let found = self.http.get(url, &agent(&self.kept.sec_contact));
        found.map_err(|f| trouble("SEC", &f))
    }

    fn load_statements(&mut self, symbol: &Symbol) -> Result<Statements, String> {
        if symbol.country() == Country::Kr && self.settings.dart_key.is_none() {
            return Err(NO_KEY.into());
        }
        // Notes and names of periods are in the language that they were made in.
        let language = if is_english() { "-en" } else { "" };
        let name = format!("reports-{REPORTS}-{symbol}{language}");
        if let Some(statements) = self.cache.get(&name, STATEMENTS_LAST) {
            return Ok(statements);
        }
        let statements = match symbol.country() {
            Country::Kr => {
                let today = now().date_naive();
                self.with_dart(symbol, |dart, code| dart.statements(code, symbol, today))?
            }
            Country::Us => self.american_statements(symbol)?,
        };
        if !statements.is_behind {
            self.cache.put(&name, &statements);
        }
        Ok(statements)
    }

    fn load_filings(&mut self, symbol: &Symbol) -> Result<Vec<Filing>, String> {
        match symbol.country() {
            Country::Kr => {
                let today = now().date_naive();
                self.with_dart(symbol, |dart, code| dart.filings(code, symbol, today))
            }
            Country::Us => self.american(symbol).map(|company| company.filings),
        }
    }

    fn read_filing(&mut self, filing: &Filing, most: usize) -> Result<String, String> {
        if filing.origin == Origin::Sample {
            return Err(tr!(
                "예시 공시라서 원문이 없습니다.",
                "This is a sample filing without a document."
            )
            .into());
        }
        match filing.source.as_str() {
            "DART" if filing.id.bytes().all(|b| b.is_ascii_digit()) => {
                self.with_dart(&filing.symbol, |dart, _| dart.document(&filing.id, most))
            }
            "SEC" => self.read_american_filing(filing, most),
            _ => Err(tr!(
                "원문을 제공하지 않는 공지입니다.",
                "This notice has no document."
            )
            .into()),
        }
    }

    fn read_american_filing(&self, filing: &Filing, most: usize) -> Result<String, String> {
        let url = filing
            .url
            .as_deref()
            .filter(|url| url.starts_with("https://www.sec.gov/"));
        let url = url.ok_or(tr!(
            "공시 원문의 주소를 알 수 없습니다.",
            "The address of the filing is unknown."
        ))?;
        let get = |url: &str| self.sec_document(url);
        let unreadable = tr!(
            "공시 원문에서 글을 찾지 못했습니다.",
            "No text found in the filing."
        );
        let mut text = document::read_page(&get(url)?, most).ok_or(unreadable)?;
        if matches!(filing.form.as_deref(), Some("8-K" | "8-K/A" | "6-K"))
            && let Some((folder, _)) = url.rsplit_once('/')
        {
            let release = get(&format!("{folder}/index.json")).ok();
            let release = release.and_then(|index| document::press_release(&index));
            let release = release.and_then(|name| get(&format!("{folder}/{name}")).ok());
            if let Some(release) = release.and_then(|page| document::read_page(&page, most)) {
                text = trf!(
                    "{text}\n\n[첨부 보도자료]\n{release}",
                    "{text}\n\n[Attached press release]\n{release}"
                );
            }
        }
        Ok(text)
    }

    fn show_filings(&mut self, symbol: &Symbol) {
        let is_fresh = |(at, _): &(Instant, Vec<Filing>)| at.elapsed() < FILINGS_LAST;
        if !self.filings.get(symbol).is_some_and(is_fresh) {
            let found = self.load_filings(symbol);
            let filings = match found {
                Ok(filings) => filings,
                // Old ones are better than none.
                Err(_) if self.filings.contains_key(symbol) => self.filings[symbol].1.clone(),
                Err(_) if self.is_sample(symbol) => sample::filings(symbol),
                Err(_) => Vec::new(),
            };
            self.filings
                .insert(symbol.clone(), (Instant::now(), filings));
        }
        self.tell(Event::Filings(
            symbol.clone(),
            self.filings[symbol].1.clone(),
        ));
    }

    fn renew_statements(&mut self, symbol: &Symbol) {
        let is_fresh = |(at, found): &(Instant, Result<Statements, String>)| {
            let lasts = if is_whole(found) {
                STATEMENTS_LAST
            } else {
                HOUR / 6
            };
            at.elapsed() < lasts
        };
        if !self.statements.get(symbol).is_some_and(is_fresh) {
            let found = self.load_statements(symbol);
            // DART gives the same figures for one company as for all.
            if let (Ok(statements), Country::Us, Some(others)) =
                (&found, symbol.country(), &self.others)
                && let Some(measured) = Measured::of(statements, symbol)
            {
                let _ = others.send(Input::Measured(symbol.clone(), measured));
            }
            self.statements
                .insert(symbol.clone(), (Instant::now(), found));
        }
    }

    fn statements_of(&mut self, symbol: &Symbol) -> Result<Statements, String> {
        self.renew_statements(symbol);
        self.statements[symbol].1.clone()
    }

    fn show_figures(&mut self, symbol: &Symbol) {
        let quote = self.quotes.get(symbol).cloned();
        let price = quote.as_ref().map(|q| q.price);
        self.shown = Some((symbol.clone(), price, Instant::now()));
        // A made-up price on real earnings would look real and be wrong.
        if self.is_sample(symbol)
            && let Some(sample) = sample::fundamentals(symbol)
        {
            return self.tell(Event::Fundamentals(Box::new(sample)));
        }
        if self.stocks.get(symbol).is_some_and(|s| s.is_etf) {
            return self.show_fund(symbol);
        }
        self.renew_statements(symbol);
        let shares = self.stocks.get(symbol).and_then(|s| s.shares_outstanding);
        match (&self.statements[symbol].1, quote) {
            (Ok(statements), Some(quote)) => {
                let f = assess(statements, symbol, quote.price, shares);
                self.tell(Event::Fundamentals(Box::new(f)));
            }
            (Err(why), _) => self.tell(Event::NoFundamentals(symbol.clone(), why.clone())),
            // The price is on its way.
            (Ok(_), None) => self.shown = None,
        }
    }

    /// What the announcements of a Korean company say, or the prices of Tiingo.
    fn load_payouts(&mut self, symbol: &Symbol) -> Result<Payouts, String> {
        if self.is_sample(symbol)
            && let Some(sample) = sample::payouts(symbol)
        {
            return Ok(sample);
        }
        if symbol.country() == Country::Us {
            return self.ask_tiingo(symbol, &NO_PAY_KEY, &NO_PAY);
        }
        if self.stocks.get(symbol).is_some_and(|s| s.is_etf) {
            return Err(ETF.into());
        }
        let name = format!("payouts-{symbol}");
        if let Some(found) = self.cache.get(&name, STATEMENTS_LAST) {
            return Ok(found);
        }
        // Without the figures nobody knows of a split, and there is no other trouble.
        let splits = self.statements_of(symbol).map_or(Vec::new(), |s| s.splits);
        let (cache, today) = (self.cache.clone(), now().date_naive());
        let found = self.with_dart(symbol, |dart, code| {
            dart.payouts(code, symbol, today, &splits, |number, ask| {
                let name = format!("dart-decision-{number}");
                cache.get(&name, FOREVER).or_else(|| {
                    let decision = ask()?;
                    cache.put(&name, &decision);
                    Some(decision)
                })
            })
        })?;
        self.cache.put(&name, &found);
        Ok(found)
    }

    /// What a share gets in a year: of companies from their reports, and only of funds from
    /// Tiingo, as its free plan doesn't answer often.
    fn load_yearly(&mut self, symbol: &Symbol) -> Result<Yearly, String> {
        if self.is_sample(symbol)
            && let Some(sample) = sample::yearly(symbol)
        {
            return Ok(sample);
        }
        let today = now().date_naive();
        let of_payouts = |found: &Payouts| {
            let paid = found.year(today)?;
            Some(Yearly {
                per_share: paid.iter().map(|p| p.amount).sum(),
                until: today,
                source: found.source.clone(),
                origin: found.origin,
            })
        };
        if self.stocks.get(symbol).is_some_and(|s| s.is_etf) {
            if symbol.country() != Country::Us {
                return Err(tr!(
                    "국내 ETF의 분배금은 아직 받을 곳이 없습니다.",
                    "There is no source yet for distributions of Korean ETFs."
                )
                .into());
            }
            let found = self.ask_tiingo(symbol, &NO_FUND_KEY, &NO_FUND)?;
            return of_payouts(&found).ok_or(
                tr!(
                    "기록이 1년이 안 됩니다.",
                    "The record is shorter than a year."
                )
                .into(),
            );
        }
        if symbol.country() == Country::Kr
            && let Some(yearly) = self.load_payouts(symbol).ok().as_ref().and_then(of_payouts)
        {
            return Ok(yearly);
        }
        let shares = self.stocks.get(symbol).and_then(|s| s.shares_outstanding);
        let statements = self.statements_of(symbol)?;
        let per_share = match yearly_of(&statements, shares) {
            Some((per_share, true)) => Some(per_share),
            // The sum that was paid is less exact, and some don't tell even that.
            other => {
                let found = self.ask_tiingo(symbol, &NO_PAY_KEY, &NO_PAY);
                if let Some(yearly) = found.ok().as_ref().and_then(of_payouts) {
                    return Ok(yearly);
                }
                other.map(|(per_share, _)| per_share)
            }
        };
        Ok(Yearly {
            per_share: per_share.ok_or(tr!(
                "공시에서 배당을 찾지 못했습니다.",
                "No dividends found in the filings."
            ))?,
            until: statements.as_of.unwrap_or(today),
            source: statements.source,
            origin: Origin::Live,
        })
    }

    /// What somebody waits for. One at a time, as they may open another stock meanwhile.
    fn work_on_payouts(&mut self) {
        if let Some((symbol, false)) = self.paying.clone()
            && self.is_known(&symbol)
        {
            let found = self.load_payouts(&symbol).map(Box::new);
            self.tell(Event::Payouts(Some((symbol.clone(), found))));
            self.paying = Some((symbol, true));
            return;
        }
        let missing = self.owned.iter().find(|s| !self.yearly.contains_key(*s));
        if let Some(symbol) = missing.cloned()
            && self.is_known(&symbol)
        {
            let found = self.load_yearly(&symbol);
            self.yearly.insert(symbol, found);
            self.tell(Event::Yearly(self.yearly.clone()));
        }
    }

    /// Whether it is a fund, and whether its price is a sample, is only known from the broker.
    fn is_known(&self, symbol: &Symbol) -> bool {
        self.stocks.contains_key(symbol) && self.quotes.contains_key(symbol)
    }

    fn is_waited_for(&self) -> bool {
        let is_paying = self.paying.as_ref();
        is_paying.is_some_and(|(symbol, is_told)| !is_told && self.is_known(symbol))
            || self
                .owned
                .iter()
                .any(|s| !self.yearly.contains_key(s) && self.is_known(s))
    }

    /// Shows what is missing or out of date.
    fn work(&mut self) {
        let Some(symbol) = self.open.clone() else {
            return;
        };
        let price = self.quotes.get(&symbol).map(|q| q.price);
        let shown = self.shown.as_ref().filter(|(shown, ..)| *shown == symbol);
        let is_out_of_date = match shown {
            Some((_, at, since)) => *at != price && since.elapsed() >= RATIOS_EVERY,
            // The price of a stock just opened needs a moment.
            None => price.is_some(),
        };
        let has_figures = shown.is_some();
        if is_out_of_date {
            self.show_figures(&symbol);
        }
        let filings = self.filings.get(&symbol);
        let is_fresh = filings.is_some_and(|(at, _)| at.elapsed() < FILINGS_LAST);
        if !is_fresh || (!has_figures && is_out_of_date) {
            self.show_filings(&symbol);
        }
    }
}

/// `others` gets to know what is newer than what it compares companies by.
pub fn run(settings: Settings, inbox: &Receiver<Input>, others: &Sender<Input>, emit: &Emit) {
    let mut desk = Desk::new(settings, emit);
    desk.others = Some(others.clone());
    match desk.settings.dart_key.clone() {
        Some(key) => {
            desk.link(Source::Dart, Link::Connecting);
            let dart = Dart {
                http: &desk.http,
                key: &key,
                agent: &agent(""),
            };
            desk.link(
                Source::Dart,
                match dart.check() {
                    Err(Trouble::Key(why) | Trouble::Other(why)) => Link::Failed(why),
                    _ => Link::Connected,
                },
            );
        }
        None => desk.link(Source::Dart, Link::Missing),
    }
    match desk.settings.fund_key.clone() {
        Some(key) => {
            desk.link(Source::Tiingo, Link::Connecting);
            let found = fund::check(&desk.http, &key);
            desk.link(
                Source::Tiingo,
                match found {
                    Err(fund::Trouble::Key(why) | fund::Trouble::Other(why)) => Link::Failed(why),
                    _ => Link::Connected,
                },
            );
        }
        None => desk.link(Source::Tiingo, Link::Missing),
    }
    // Any small answer shows that it can be reached.
    desk.link(Source::Sec, Link::Connecting);
    let _ = desk.ask_sec::<serde::de::IgnoredAny>("submissions/CIK0000320193.json");
    loop {
        let wait = match desk.is_waited_for() {
            true => Duration::ZERO,
            false => Duration::from_secs(1),
        };
        match inbox.recv_timeout(wait) {
            Ok(input) => desk.take(input),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Only the last stock opened counts.
        while let Ok(input) = inbox.try_recv() {
            desk.take(input);
        }
        desk.work();
        desk.work_on_payouts();
    }
}

/// What a share got in the last four quarters, by the reports, and whether they tell it or only
/// the sum for all shares.
fn yearly_of(s: &Statements, broker_shares: Option<Decimal>) -> Option<(Decimal, bool)> {
    if let Some(paid) = statements::dividend_now(s, broker_shares) {
        return Some((paid.round_dp(4).normalize(), true));
    }
    let paid = s.latest.dividends?;
    if paid.is_zero() {
        return Some((paid, true));
    }
    // Of a receipt only the reports know how many there are.
    let shares = match s.is_depositary {
        true => s.shares,
        false => statements::shares(broker_shares, s.shares),
    };
    let each = paid.checked_div(shares?)?;
    Some((each.round_dp(4).normalize(), false))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::Research;

    #[test]
    fn what_funds_pay_does_not_stay_on_the_disk() {
        let dir = std::env::temp_dir().join(format!("value-scope-funds-{}", std::process::id()));
        let cache = Cache::new(&dir);
        cache.put("fund-SCHD", &1);
        cache.put("filings-KO", &2);
        forget_old_funds(&dir);
        assert!(cache.age("fund-SCHD").is_none());
        assert!(cache.age("filings-KO").is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_stocks_pay_is_gone_once_nobody_looks_at_it() {
        let dir = std::env::temp_dir().join(format!("value-scope-look-{}", std::process::id()));
        let told = Arc::new(Mutex::new(vs_core::Store::default()));
        let heard = told.clone();
        let emit: Emit = Arc::new(move |event| {
            heard.lock().unwrap().apply(event);
        });
        let settings = Settings {
            dir: dir.clone(),
            dart_key: None,
            fund_key: None,
            keep_key: Box::new(|_, _| Ok(())),
        };
        let mut desk = Desk::new(settings, &emit);
        let (ko, korean) = (Symbol::new("KO"), Symbol::new("005930"));
        let do_it = |desk: &mut Desk, command| desk.take(Input::Command(command));
        do_it(&mut desk, Command::LoadPayouts(Some(ko.clone())));
        do_it(
            &mut desk,
            Command::LoadIncome(Some(vec![ko.clone(), korean.clone()])),
        );
        // Nobody knows yet whether it is a fund.
        desk.work_on_payouts();
        assert!(!desk.is_waited_for() && told.lock().unwrap().payouts.is_none());
        for symbol in [&ko, &korean] {
            desk.take(Input::Seen(Event::Stock(sample::stock(symbol).unwrap())));
            desk.take(Input::Seen(Event::Quote(sample::quote(symbol).unwrap())));
        }
        while desk.is_waited_for() {
            desk.work_on_payouts();
        }
        {
            let store = told.lock().unwrap();
            let (of, found) = store.payouts.as_ref().unwrap();
            assert!(*of == ko && found.is_ok());
            assert!(store.yearly.len() == 2 && store.yearly.values().all(Result::is_ok));
        }
        do_it(&mut desk, Command::LoadPayouts(None));
        do_it(&mut desk, Command::LoadIncome(None));
        desk.work_on_payouts();
        let store = told.lock().unwrap();
        assert!(store.payouts.is_none() && store.yearly.is_empty() && desk.yearly.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_share_of_a_company_gets_its_part_of_what_was_paid() {
        let mut s = Statements {
            latest: vs_core::Figures {
                dividends: Some(Decimal::from(300)),
                ..Default::default()
            },
            shares: Some(Decimal::from(100)),
            ..crate::statements::empty()
        };
        let of =
            |s: &Statements, shares: i64| yearly_of(s, Some(shares.into())).map(|(each, _)| each);
        assert_eq!(of(&s, 100), Some(Decimal::from(3)));
        // The broker knows one of two classes.
        assert_eq!(of(&s, 50), Some(Decimal::from(3)));
        s.dividend_per_share = Some(Decimal::from(4));
        assert_eq!(of(&s, 100), Some(Decimal::from(4)));
        s = Statements {
            dividend_per_share: None,
            latest: Default::default(),
            ..s
        };
        assert_eq!(of(&s, 100), None);
        s.latest.dividends = Some(Decimal::ZERO);
        assert_eq!(of(&s, 100), Some(Decimal::ZERO));
    }

    /// `VS_SEC_CONTACT=… VS_DART_KEY=… VS_FUND_KEY=… VS_STOCKS="KO SCHD 005930" cargo test -p vs-data real_payouts -- --ignored --nocapture`
    #[test]
    #[ignore = "uses the internet"]
    fn real_payouts_look_right() {
        let var = |name| std::env::var(name).unwrap();
        let key = |name| std::env::var(name).ok().map(|k| Secret(k.trim().into()));
        let dir = std::env::temp_dir().join(format!("value-scope-pay-{}", std::process::id()));
        let emit: Emit = Arc::new(|_| {});
        let mut desk = Desk::new(
            Settings {
                dir: dir.clone(),
                dart_key: key("VS_DART_KEY"),
                fund_key: key("VS_FUND_KEY"),
                keep_key: Box::new(|_, _| Ok(())),
            },
            &emit,
        );
        desk.kept.sec_contact = var("VS_SEC_CONTACT");
        let funds = ["SCHD", "TFLO", "JEPI", "QQQ"];
        let today = now().date_naive();
        for symbol in var("VS_STOCKS").split(' ').map(Symbol::new) {
            let started = Instant::now();
            let stock = Stock {
                symbol: symbol.clone(),
                name: symbol.to_string(),
                market: String::new(),
                currency: symbol.country().currency(),
                shares_outstanding: None,
                is_etf: funds.contains(&symbol.as_str()),
            };
            desk.stocks.insert(symbol.clone(), stock);
            let quote = sample::quote(&Symbol::new("KO")).unwrap();
            let origin = Origin::Live;
            desk.quotes
                .insert(symbol.clone(), Quote { origin, ..quote });
            println!("\n{symbol} yearly {:?}", desk.load_yearly(&symbol));
            if let Ok(s) = desk.statements_of(&symbol) {
                let each = |f: &vs_core::Figures| (f.period.clone(), f.dividend_per_share);
                println!("  years {:?}", s.years.iter().map(each).collect::<Vec<_>>());
                println!(
                    "  quarters {:?}",
                    s.quarters.iter().map(each).collect::<Vec<_>>()
                );
                println!(
                    "  latest {:?} splits {:?}",
                    s.latest.dividend_per_share, s.splits
                );
            }
            match desk.load_payouts(&symbol) {
                Ok(all) => {
                    println!("  since {} {} payments", all.since, all.paid.len());
                    for year in all.years(today) {
                        print!(
                            " {}:{}/{}x{}{}",
                            year.year,
                            year.total,
                            year.usual,
                            year.count,
                            if year.is_whole { "" } else { "?" }
                        );
                    }
                    println!("\n  {:?}", all.record(today));
                    println!("  coming {:?}", all.announced(today));
                    println!("  a year ago {:?}", all.last_time(today));
                    let single = (0..all.paid.len()).filter(|i| all.is_single(*i));
                    let single: Vec<_> = single
                        .map(|i| (all.paid[i].day, all.paid[i].amount))
                        .collect();
                    println!("  single {single:?}");
                }
                Err(why) => println!("  {why}"),
            }
            println!("  {:?}", started.elapsed());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `cargo test -p vs-data live -- --ignored --nocapture`
    #[test]
    #[ignore = "uses the internet"]
    fn live_research_of_an_american_company() {
        let dir = std::env::temp_dir().join(format!("value-scope-test-{}", std::process::id()));
        let events = Arc::new(Mutex::new(Vec::new()));
        let heard = events.clone();
        let settings = Settings {
            dir: dir.clone(),
            dart_key: None,
            fund_key: None,
            keep_key: Box::new(|_, _| Ok(())),
        };
        let research = Research::start(settings, Arc::new(move |e| heard.lock().unwrap().push(e)));
        let symbol = Symbol::new("AAPL");
        let mut quote = sample::quote(&symbol).unwrap();
        quote.origin = Origin::Live;
        research.observe(&Event::Stock(sample::stock(&symbol).unwrap()));
        research.observe(&Event::Quote(quote));
        research.observe(&Event::Watched(vec![symbol.clone()]));
        research.send(&Command::Open(symbol));
        std::thread::sleep(Duration::from_secs(25));
        for event in events.lock().unwrap().iter() {
            match event {
                Event::Fundamentals(f) => println!(
                    "PER {:?} PBR {:?} EBITDA {:?} EV/EBITDA {:?} ROE {:?} {} {:?} {:?}",
                    f.per, f.pbr, f.latest.ebitda, f.ev_ebitda, f.roe, f.source, f.as_of, f.notes
                ),
                Event::Filings(_, filings) => {
                    println!("{} filings", filings.len());
                    for f in filings.iter().take(8) {
                        println!("  {} {:?} {} {}", f.date, f.kind, f.title, f.is_critical);
                    }
                }
                Event::News(news) => {
                    println!("{} news", news.len());
                    for n in news.iter().filter(|n| !n.symbols.is_empty()).take(4) {
                        println!("  {} {} {:?}", n.importance, n.title, n.reasons);
                    }
                }
                other => println!("{other:?}"),
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// What is known of companies, and whether that is up to date:
    /// `VS_SEC_CONTACT=… VS_STOCKS="C AAPL" cargo test -p vs-data real_figures -- --ignored --nocapture`
    #[test]
    #[ignore = "uses the internet"]
    fn real_figures_are_up_to_date() {
        let var = |name| std::env::var(name).unwrap();
        let dir = std::env::temp_dir().join(format!("value-scope-new-{}", std::process::id()));
        let emit: Emit = Arc::new(|_| {});
        let mut desk = Desk::new(
            Settings {
                dir: dir.clone(),
                dart_key: None,
                fund_key: None,
                keep_key: Box::new(|_, _| Ok(())),
            },
            &emit,
        );
        desk.kept.sec_contact = var("VS_SEC_CONTACT");
        for symbol in var("VS_STOCKS").split(' ').map(Symbol::new) {
            let started = Instant::now();
            let s = desk.load_statements(&symbol).unwrap();
            let company = desk.american(&symbol).unwrap();
            let forms = company.filings.iter().filter_map(|f| f.form.as_deref());
            println!(
                "{symbol} {:?} as of {:?}, reports to {:?}, {} filings {:?}\n  {:?}\n  {:?}\n  {:?}",
                started.elapsed(),
                s.as_of,
                company.reports.first().map(|r| r.end),
                company.filings.len(),
                forms.take(12).collect::<Vec<_>>(),
                s.latest,
                s.quarters
                    .iter()
                    .map(|q| (&q.period, q.revenue, q.net_income))
                    .collect::<Vec<_>>(),
                s.notes,
            );
            println!("  shares {:?} cash {:?}", s.shares, s.cash);
            for b in &s.history {
                println!("  {b:?}");
            }
            assert!(!s.is_behind);
            let newest = company.reports.first().unwrap().end;
            assert!((newest - s.as_of.unwrap()).num_days().abs() <= 8);
            for form in ["10-K", "10-Q"] {
                let filing = company
                    .filings
                    .iter()
                    .find(|f| f.form.as_deref() == Some(form));
                let Some(filing) = filing else { continue };
                let text = desk.read_filing(filing, 50_000).unwrap();
                let heart = text.split_once("[중략]\n").map_or("-", |(_, heart)| heart);
                let start = |text: &str| text.chars().take(300).collect::<String>();
                println!(
                    "  {form} {} letters\n    {}",
                    text.chars().count(),
                    start(heart)
                );
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The ratios of some companies at made-up prices, such as of those from abroad:
    /// `VS_SEC_CONTACT=… VS_STOCKS="ASML=1354 TSM=300" cargo test -p vs-data real_ratios -- --ignored --nocapture`
    #[test]
    #[ignore = "uses the internet"]
    fn real_ratios() {
        let var = |name| std::env::var(name).unwrap();
        // With `VS_KEPT=…` what has been read stays there.
        let kept = std::env::var_os("VS_KEPT").map(PathBuf::from);
        let dir = std::env::temp_dir().join(format!("value-scope-far-{}", std::process::id()));
        let dir = kept.clone().unwrap_or(dir);
        let emit: Emit = Arc::new(|_| {});
        let settings = Settings {
            dir: dir.clone(),
            dart_key: std::env::var("VS_DART_KEY").ok().map(Secret),
            fund_key: None,
            keep_key: Box::new(|_, _| Ok(())),
        };
        let mut desk = Desk::new(settings, &emit);
        desk.kept.sec_contact = var("VS_SEC_CONTACT");
        for stock in var("VS_STOCKS").split(' ') {
            let (symbol, price) = stock.split_once('=').unwrap();
            let symbol = Symbol::new(symbol);
            let s = match desk.load_statements(&symbol) {
                Ok(s) => s,
                Err(why) => {
                    println!("{symbol}: {why}");
                    continue;
                }
            };
            for q in s.years.iter().rev().take(1).chain(&s.quarters) {
                println!(
                    "  {} {:?} {:?} {:?}",
                    q.period, q.revenue, q.operating_income, q.net_income
                );
            }
            for q in s.years.iter().chain(&s.quarters) {
                println!("  on {} equity {:?} {:?}", q.period, q.equity, q.balance);
            }
            for b in &s.history {
                println!(
                    "  then {} ebitda {:?} net debt {:?} dividends {:?}",
                    b.end, b.ebitda, b.net_debt, b.dividends
                );
            }
            let f = assess(&s, &symbol, price.parse().unwrap(), None);
            println!(
                "{symbol} {} to {:?}: cap {:?} eps {:?} per {:?} pbr {:?} psr {:?} ev/ebitda {:?} \
                 roe {:?} margin {:?} yield {:?} growth {:?}\n  {:?}\n  debt {:?} cash {:?} \
                 shares {:?}, {} years, {} quarters, {} before\n  {:?}",
                f.latest.period,
                f.as_of,
                f.market_cap,
                f.eps,
                f.per,
                f.pbr,
                f.psr,
                f.ev_ebitda,
                f.roe,
                f.operating_margin,
                f.dividend_yield,
                f.revenue_growth,
                f.latest,
                f.debt,
                f.cash,
                s.shares,
                f.years.len(),
                f.quarters.len(),
                f.history.len(),
                f.notes
            );
        }
        if kept.is_none() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Keeps the latest annual and quarterly reports in a directory for `reports_look`:
    /// `VS_SEC_CONTACT=… VS_PAGES=dir VS_STOCKS="AAPL KO" cargo test -p vs-data real_reports -- --ignored`
    #[test]
    #[ignore = "uses the internet"]
    fn real_reports() {
        let var = |name| std::env::var(name).unwrap();
        let (http, agent) = (Http::new(), agent(&var("VS_SEC_CONTACT")));
        for symbol in var("VS_STOCKS").split(' ').map(Symbol::new) {
            let cik = known(symbol.as_str()).unwrap();
            let url = format!("https://data.sec.gov/submissions/CIK{cik:010}.json");
            let found = http.get(&url, &agent).unwrap();
            let found = sec::filings(serde_json::from_slice(&found).unwrap(), &symbol, cik);
            for form in ["10-K", "10-Q", "20-F"] {
                let of_form = |f: &&Filing| f.form.as_deref() == Some(form);
                if let Some(url) = found.iter().find(of_form).and_then(|f| f.url.as_deref()) {
                    let page = http.get(url, &agent).unwrap();
                    let path = Path::new(&var("VS_PAGES")).join(format!("{symbol}-{form}.htm"));
                    std::fs::write(path, page).unwrap();
                }
            }
        }
    }

    #[test]
    fn names_of_cached_files_stay_inside_their_directory() {
        let cache = Cache(PathBuf::from("c"));
        assert_eq!(
            cache.path("statements-../../x"),
            PathBuf::from("c/statements-______x.json")
        );
    }
}
