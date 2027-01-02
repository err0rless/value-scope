//! The figures and filings of Korean companies, from OpenDART of the Financial
//! Supervisory Service.

pub(crate) mod all;
mod payouts;
mod titles;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;

use chrono::{Datelike, Duration, NaiveDate};
use quick_xml::events::Event;
use rust_decimal::Decimal;
use serde::Deserialize;
use vs_core::maths::{add, subtract};
use vs_core::{
    Balance, Basis, Country, Currency, Figures, Filing, FilingKind, Origin, Secret, Symbol,
    is_english, tr, trf,
};

use crate::document;
use crate::http::{Failure, Http};
use crate::statements::{NO_SALES, PREFERRED, Statements, UNKNOWN_EBITDA, derive};
use crate::xbrl::{Notes, Span};

const BASE: &str = "https://opendart.fss.or.kr/api";

/// What went wrong, for the user.
#[derive(Debug, PartialEq)]
pub enum Trouble {
    /// There is nothing to find, which is an answer, too.
    Empty,
    Key(String),
    Other(String),
}

impl Trouble {
    fn of(status: &str) -> Self {
        match status {
            "013" | "014" => Self::Empty,
            "010" | "011" | "901" => Self::Key(
                tr!("OpenDART 인증키가 올바르지 않습니다. 키를 다시 확인해 주세요.").into(),
            ),
            "012" => Self::Key(
                tr!("OpenDART에 등록된 IP 주소가 아닙니다. 인증키 설정을 확인해 주세요.").into(),
            ),
            "020" => Self::Other(
                tr!("오늘 쓸 수 있는 OpenDART 요청을 모두 사용했습니다. 내일 다시 시도해 주세요.")
                    .into(),
            ),
            "800" => Self::Other(tr!("OpenDART가 점검 중입니다.").into()),
            other => Self::Other(trf!("OpenDART가 오류로 응답했습니다 ({other}).")),
        }
    }
}

impl From<Failure> for Trouble {
    fn from(failure: Failure) -> Self {
        Self::Other(match failure {
            Failure::Offline => {
                tr!("OpenDART에 연결하지 못했습니다. 인터넷 연결을 확인해 주세요.").into()
            }
            Failure::Status(code) => trf!("OpenDART가 응답하지 않습니다 ({code})."),
            Failure::Malformed => tr!("OpenDART의 응답을 읽지 못했습니다.").into(),
        })
    }
}

/// What only adds detail, so nothing fails without it. What could not be had this time is worth
/// another try.
fn detail<T: Default>(found: Result<T, Trouble>, is_behind: &mut bool) -> T {
    *is_behind |= matches!(found, Err(Trouble::Key(_) | Trouble::Other(_)));
    found.unwrap_or_default()
}

pub struct Dart<'a> {
    pub http: &'a Http,
    pub key: &'a Secret,
    pub agent: &'a str,
}

/// The key goes into an address, so nothing else may be in it.
pub fn is_plausible(key: &Secret) -> bool {
    key.0.len() == 40 && key.0.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// A Korean company has one code for each kind of its shares. That of the ordinary ones ends
/// with 0.
pub fn is_preferred(symbol: &Symbol) -> bool {
    symbol.country() == Country::Kr && !symbol.as_str().ends_with('0')
}

/// Reports of a year, from the last to the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Report {
    Annual,
    Third,
    Half,
    First,
}

impl Report {
    fn code(self) -> &'static str {
        match self {
            Self::Annual => "11011",
            Self::Third => "11014",
            Self::Half => "11012",
            Self::First => "11013",
        }
    }

    fn month(self) -> u32 {
        match self {
            Self::Annual => 12,
            Self::Third => 9,
            Self::Half => 6,
            Self::First => 3,
        }
    }
}

#[derive(Deserialize)]
struct Answer<T> {
    status: String,
    #[serde(default = "Vec::new")]
    list: Vec<T>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Row {
    /// Of the report.
    rcept_no: String,
    /// `BS`, `IS`, `CIS`, `CF` or `SCE`.
    sj_div: String,
    account_id: String,
    account_nm: String,
    /// Three months in the income statement of a quarter, otherwise since new year.
    thstrm_amount: String,
    /// Since new year. Only in reports of a quarter.
    thstrm_add_amount: String,
    frmtrm_amount: String,
    bfefrmtrm_amount: String,
    currency: String,
}

#[derive(Deserialize)]
struct Item {
    rcept_no: String,
    rcept_dt: String,
    report_nm: String,
    #[serde(default)]
    flr_nm: String,
}

#[derive(Deserialize)]
struct Dividend {
    #[serde(default)]
    se: String,
    #[serde(default)]
    stock_knd: String,
    #[serde(default)]
    thstrm: String,
    /// The year before, and the one before that.
    #[serde(default)]
    frmtrm: String,
    #[serde(default)]
    lwfr: String,
}

impl Dart<'_> {
    fn url(&self, call: &str, query: &str) -> String {
        format!("{BASE}/{call}?crtfc_key={}{query}", self.key.0)
    }

    fn list<T: serde::de::DeserializeOwned>(
        &self,
        call: &str,
        query: &str,
    ) -> Result<Vec<T>, Trouble> {
        let bytes = self.http.get(&self.url(call, query), self.agent)?;
        parsed(&bytes)
    }

    /// Something packed.
    fn archive(&self, call: &str, query: &str) -> Result<Vec<u8>, Trouble> {
        let bytes = self.http.get(&self.url(call, query), self.agent)?;
        match bytes.starts_with(b"PK") {
            true => Ok(bytes),
            false => Err(refusal(&bytes)),
        }
    }

    /// Whether the key works. Asks for as little as possible.
    pub fn check(&self) -> Result<(), Trouble> {
        match self.list::<Item>("list.json", "&page_count=1") {
            Ok(_) | Err(Trouble::Empty) => Ok(()),
            Err(trouble) => Err(trouble),
        }
    }

    /// The numbers under which DART keeps listed companies, by the code of the stock.
    pub fn companies(&self) -> Result<HashMap<String, String>, Trouble> {
        let bytes = self.archive("corpCode.xml", "")?;
        companies(&bytes).ok_or(Failure::Malformed.into())
    }

    pub fn filings(
        &self,
        company: &str,
        symbol: &Symbol,
        today: NaiveDate,
    ) -> Result<Vec<Filing>, Trouble> {
        let from = (today - Duration::days(365)).format("%Y%m%d");
        let to = today.format("%Y%m%d");
        let query = format!("&corp_code={company}&bgn_de={from}&end_de={to}&page_count=100");
        let mut all: Vec<Item> = Vec::new();
        // Insiders of large companies fill the whole list, so reports, important events and
        // announcements of the exchange are also asked for by themselves.
        for kind in ["", "&pblntf_ty=A", "&pblntf_ty=B", "&pblntf_ty=I"] {
            match self.list::<Item>("list.json", &format!("{query}{kind}")) {
                Ok(items) => {
                    let known: HashSet<String> = all.iter().map(|i| i.rcept_no.clone()).collect();
                    all.extend(items.into_iter().filter(|i| !known.contains(&i.rcept_no)));
                }
                Err(Trouble::Empty) => {}
                Err(trouble) => return Err(trouble),
            }
        }
        // Numbers start with the date.
        all.sort_by(|a, b| b.rcept_no.cmp(&a.rcept_no));
        Ok(filings(all, symbol))
    }

    /// The filing itself, with at most about so many letters. `number` is the one it was
    /// received under.
    pub fn document(&self, number: &str, most: usize) -> Result<String, Trouble> {
        let bytes = self.archive("document.xml", &format!("&rcept_no={number}"))?;
        document::read_archive(&bytes, most).ok_or(Trouble::Empty)
    }

    fn notes(&self, rows: &[Row], report: Report, whole: bool) -> Result<Notes, Trouble> {
        let row = rows.first().ok_or(Trouble::Empty)?;
        let query = format!("&rcept_no={}&reprt_code={}", row.rcept_no, report.code());
        let archive = self.archive("fnlttXbrl.xml", &query)?;
        Notes::read(&archive, whole).ok_or(Trouble::Empty)
    }

    /// What each share got by the report of a year, or by the one of a part of it.
    fn paid(&self, company: &str, year: i32, report: Report) -> Result<Vec<Dividend>, Trouble> {
        let code = report.code();
        let query = format!("&corp_code={company}&bsns_year={year}&reprt_code={code}");
        self.list("alotMatter.json", &query)
    }

    fn rows(
        &self,
        company: &str,
        year: i32,
        report: Report,
        whole: bool,
    ) -> Result<Vec<Row>, Trouble> {
        let of = if whole { "CFS" } else { "OFS" };
        let code = report.code();
        let query = format!("&corp_code={company}&bsns_year={year}&reprt_code={code}&fs_div={of}");
        match self.list("fnlttSinglAcntAll.json", &query) {
            Err(Trouble::Empty) => Ok(Vec::new()),
            other => other,
        }
    }

    /// Takes about nine requests, so keep the result.
    pub fn statements(
        &self,
        company: &str,
        symbol: &Symbol,
        today: NaiveDate,
    ) -> Result<Statements, Trouble> {
        // The last annual report comes out in March.
        let mut found = None;
        'search: for year in [today.year() - 1, today.year() - 2] {
            // Companies without subsidiaries only report for themselves.
            for whole in [true, false] {
                let rows = self.rows(company, year, Report::Annual, whole)?;
                if !rows.is_empty() {
                    found = Some((year, whole, rows));
                    break 'search;
                }
            }
        }
        let Some((year, whole, annual)) = found else {
            return Err(Trouble::Other(
                tr!("공시된 재무제표를 찾지 못했습니다. ETF이거나 새로 상장한 종목일 수 있습니다.")
                    .into(),
            ));
        };
        in_won(&annual)?;
        let mut reports = Reports {
            year,
            whole,
            older: self.rows(company, year - 3, Report::Annual, whole)?,
            annual,
            ..Reports::default()
        };
        if in_won(&reports.older).is_err() {
            reports.older.clear();
        }
        for report in [Report::First, Report::Half, Report::Third] {
            let rows = self.rows(company, year + 1, report, whole)?;
            if rows.is_empty() {
                break;
            }
            in_won(&rows)?;
            reports.current.push((report, rows));
        }
        let last = reports.current.last().map(|(report, _)| *report);
        if let Some(report) = last {
            reports.before = self.rows(company, year, report, whole)?;
            in_won(&reports.before)?;
        }
        let is_behind = &mut false;
        reports.annual_notes = detail(
            self.notes(&reports.annual, Report::Annual, whole),
            is_behind,
        );
        if let Some((report, rows)) = reports.current.last() {
            reports.current_notes = detail(self.notes(rows, *report, whole), is_behind);
        }
        let mut shares = Shares::of(symbol);
        // Each one tells three years.
        for year in [year, year - 3] {
            let paid = self.paid(company, year, Report::Annual);
            shares.add(year, &detail(paid, is_behind));
        }
        if let Some(report) = last {
            // What a year has paid so far, and what the one before had paid by then.
            let [now, before] = [year + 1, year].map(|year| {
                let mut shares = Shares::of(symbol);
                shares.add(year, &detail(self.paid(company, year, report), is_behind));
                shares
            });
            shares.go_on(year + 1, &now, &before);
        }
        reports.is_behind = *is_behind;
        Ok(reports.statements(&shares))
    }
}

/// Amounts in another currency can't be set against a price in won.
fn in_won(rows: &[Row]) -> Result<(), Trouble> {
    let mut currencies = rows.iter().map(|row| row.currency.trim());
    let other = currencies.find(|currency| !matches!(*currency, "" | "KRW"));
    match other {
        None => Ok(()),
        Some(currency) => Err(Trouble::Other(trf!(
            "원화가 아닌 통화({currency})로 공시하는 기업이라 지표를 계산하지 못합니다. 공시는 볼 수 있습니다."
        ))),
    }
}

/// What comes as plain XML instead of an archive.
fn refusal(bytes: &[u8]) -> Trouble {
    let text = String::from_utf8_lossy(bytes);
    let status = text.split_once("<status>");
    match status.and_then(|(_, rest)| rest.split_once("</status>")) {
        Some((status, _)) => Trouble::of(status.trim()),
        None => Failure::Malformed.into(),
    }
}

fn parsed<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<Vec<T>, Trouble> {
    let answer: Answer<T> =
        serde_json::from_slice(bytes).map_err(|_| Trouble::from(Failure::Malformed))?;
    match answer.status.as_str() {
        "000" => Ok(answer.list),
        status => Err(Trouble::of(status)),
    }
}

fn companies(archive: &[u8]) -> Option<HashMap<String, String>> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(archive)).ok()?;
    let mut text = String::new();
    // About 20 MB unpacked.
    let file = archive.by_index(0).ok()?;
    file.take(200 << 20).read_to_string(&mut text).ok()?;
    let mut reader = quick_xml::Reader::from_str(&text);
    let (mut companies, mut tag) = (HashMap::new(), Vec::new());
    let (mut corp, mut stock) = (String::new(), String::new());
    loop {
        match reader.read_event().ok()? {
            Event::Start(start) => tag = start.name().as_ref().to_vec(),
            Event::Text(text) => {
                let text = text.decode().ok()?;
                match tag.as_slice() {
                    b"corp_code" => corp = text.trim().into(),
                    b"stock_code" => stock = text.trim().into(),
                    _ => {}
                }
            }
            Event::End(end) => {
                if end.name().as_ref() == b"list" {
                    let (corp, stock) = (std::mem::take(&mut corp), std::mem::take(&mut stock));
                    if !corp.is_empty() && !stock.is_empty() {
                        companies.insert(stock, corp);
                    }
                }
                tag.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    (!companies.is_empty()).then_some(companies)
}

/// `1,234`, `-1,234` or `(1,234)`. A dash stands for nothing.
fn number(text: &str) -> Option<Decimal> {
    let text = text.trim().replace(',', "");
    let (text, is_negative) = match text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        Some(inner) => (inner.to_owned(), true),
        None => (text, false),
    };
    let value: Decimal = text.parse().ok()?;
    Some(if is_negative { -value } else { value })
}

/// What the annual reports say about one share in each year.
#[derive(Default)]
struct Shares {
    is_preferred: bool,
    /// As told then. Zero for a dash.
    paid: BTreeMap<i32, Decimal>,
    /// The face value, which a split divides.
    faces: BTreeMap<i32, Decimal>,
    /// In the year after the last annual report, and in the same part of the one before.
    so_far: Option<(Decimal, Decimal)>,
}

impl Shares {
    fn of(symbol: &Symbol) -> Self {
        Self {
            is_preferred: is_preferred(symbol),
            ..Self::default()
        }
    }

    fn add(&mut self, year: i32, rows: &[Dividend]) {
        let is_preferred = self.is_preferred;
        let plain = |text: &str| text.split_whitespace().collect::<String>();
        let years = |row: &Dividend| {
            let all = [&row.thstrm, &row.frmtrm, &row.lwfr].map(|text| text.trim().to_owned());
            (0..).zip(all).map(move |(ago, text)| (year - ago, text))
        };
        let paid = |row: &&Dividend| plain(&row.se).starts_with("주당현금배당금");
        let kind = if is_preferred { "우선" } else { "보통" };
        let own = rows
            .iter()
            .filter(paid)
            .find(|r| r.stock_knd.contains(kind));
        let only = || {
            let mut all = rows.iter().filter(paid);
            all.find(|r| !is_preferred && !r.stock_knd.contains("우선"))
        };
        for (year, text) in own.or_else(only).into_iter().flat_map(years) {
            let amount = match text.as_str() {
                "-" => Some(Decimal::ZERO),
                text => number(text),
            };
            if let Some(amount) = amount {
                self.paid.entry(year).or_insert(amount);
            }
        }
        let face = rows
            .iter()
            .find(|r| plain(&r.se).starts_with("주당액면가액"));
        for (year, text) in face.into_iter().flat_map(years) {
            if let Some(face) = number(&text).filter(|v| *v > Decimal::ZERO) {
                self.faces.entry(year).or_insert(face);
            }
        }
    }

    /// Takes what the last report since tells of this year, and the one of a year before of
    /// the same part. A share may have been divided since the annual report.
    fn go_on(&mut self, year: i32, now: &Self, before: &Self) {
        let paid = now.paid.get(&year).copied();
        self.so_far = paid.zip(before.paid.get(&(year - 1)).copied());
        self.faces.extend(now.faces.get_key_value(&year));
    }

    /// By how much a share of each year has been divided since then.
    fn splits(&self) -> Vec<(i32, Decimal)> {
        let Some((_, now)) = self.faces.last_key_value() else {
            return Vec::new();
        };
        let by = self.faces.iter();
        by.filter_map(|(year, face)| Some((*year, face.checked_div(*now)?)))
            .collect()
    }

    /// Of the last four quarters that are known, or of the last year.
    fn latest(&self, year: i32) -> Option<Decimal> {
        let whole = self.in_year(year)?;
        let (now, before) = self.so_far.unwrap_or_default();
        whole
            .checked_add(now.checked_sub(self.anew(year, before)?)?)
            .filter(|sum| !sum.is_sign_negative())
    }

    fn in_year(&self, year: i32) -> Option<Decimal> {
        self.anew(year, *self.paid.get(&year)?)
    }

    /// What was told in a year, as after the splits since then.
    fn anew(&self, year: i32, paid: Decimal) -> Option<Decimal> {
        let by = self.splits().into_iter().find(|(of, _)| *of == year);
        let paid = paid.checked_div(by.map_or(Decimal::ONE, |(_, by)| by))?;
        Some(paid.round_dp(2).normalize())
    }
}

/// The standard name of a figure, and the Korean ones for companies with names of their own.
struct Account {
    statements: &'static [&'static str],
    ids: &'static [&'static str],
    names: &'static [&'static str],
}

const INCOME_STATEMENTS: &[&str] = &["IS", "CIS"];
const BALANCE: &[&str] = &["BS"];
const CASH: &[&str] = &["CF"];

const REVENUE: Account = Account {
    statements: INCOME_STATEMENTS,
    ids: &["ifrs-full_Revenue", "ifrs_Revenue"],
    names: &["매출액", "영업수익", "매출", "수익(매출액)"],
};
const OPERATING: Account = Account {
    statements: INCOME_STATEMENTS,
    ids: &["dart_OperatingIncomeLoss"],
    names: &["영업이익", "영업이익(손실)", "영업손실"],
};
const OWNERS_INCOME: Account = Account {
    statements: INCOME_STATEMENTS,
    ids: &[
        "ifrs-full_ProfitLossAttributableToOwnersOfParent",
        "ifrs_ProfitLossAttributableToOwnersOfParent",
    ],
    names: &[],
};
const INCOME: Account = Account {
    statements: INCOME_STATEMENTS,
    ids: &["ifrs-full_ProfitLoss", "ifrs_ProfitLoss"],
    names: &["당기순이익", "당기순이익(손실)", "분기순이익", "반기순이익"],
};
const OPERATING_CASH: Account = Account {
    statements: CASH,
    ids: &[
        "ifrs-full_CashFlowsFromUsedInOperatingActivities",
        "ifrs_CashFlowsFromUsedInOperatingActivities",
    ],
    names: &["영업활동현금흐름", "영업활동으로인한현금흐름"],
};
const INVESTED: Account = Account {
    statements: CASH,
    ids: &[
        "ifrs-full_PurchaseOfPropertyPlantAndEquipmentClassifiedAsInvestingActivities",
        "ifrs_PurchaseOfPropertyPlantAndEquipmentClassifiedAsInvestingActivities",
    ],
    names: &["유형자산의취득", "유형자산취득"],
};
const GROSS: Account = Account {
    statements: INCOME_STATEMENTS,
    ids: &["ifrs-full_GrossProfit", "ifrs_GrossProfit"],
    names: &["매출총이익", "매출총이익(손실)"],
};
const RESEARCH: Account = Account {
    statements: INCOME_STATEMENTS,
    ids: &["ifrs-full_ResearchAndDevelopmentExpense"],
    names: &["연구개발비", "경상연구개발비", "경상개발비"],
};
const INTEREST: Account = Account {
    statements: INCOME_STATEMENTS,
    ids: &[
        "ifrs-full_InterestExpense",
        "dart_InterestExpenseFinanceExpense",
    ],
    names: &["이자비용"],
};
/// Comes close if the expense isn't told.
const INTEREST_PAID: Account = Account {
    statements: CASH,
    ids: &[
        "ifrs-full_InterestPaidClassifiedAsOperatingActivities",
        "ifrs-full_InterestPaidClassifiedAsFinancingActivities",
    ],
    names: &["이자의지급", "이자지급", "이자지급액"],
};
const TAXES: Account = Account {
    statements: INCOME_STATEMENTS,
    ids: &[
        "ifrs-full_IncomeTaxExpenseContinuingOperations",
        "ifrs_IncomeTaxExpenseContinuingOperations",
    ],
    names: &["법인세비용", "법인세비용(수익)", "법인세비용(혜택)"],
};
const DIVIDENDS: Account = Account {
    statements: CASH,
    ids: &[
        "ifrs-full_DividendsPaidClassifiedAsFinancingActivities",
        "ifrs_DividendsPaidClassifiedAsFinancingActivities",
    ],
    names: &["배당금의지급", "배당금지급", "배당금지급액"],
};
const BUYBACKS: Account = Account {
    statements: CASH,
    ids: &[
        "ifrs-full_PaymentsToAcquireOrRedeemEntitysShares",
        "ifrs_PaymentsToAcquireOrRedeemEntitysShares",
    ],
    names: &["자기주식의취득", "자기주식취득"],
};
const OWNERS_EQUITY: Account = Account {
    statements: BALANCE,
    ids: &[
        "ifrs-full_EquityAttributableToOwnersOfParent",
        "ifrs_EquityAttributableToOwnersOfParent",
    ],
    names: &[],
};
const EQUITY: Account = balance(&["ifrs-full_Equity", "ifrs_Equity"], &["자본총계"]);
const ASSETS: Account = balance(&["ifrs-full_Assets", "ifrs_Assets"], &["자산총계"]);
const LIABILITIES: Account = balance(
    &["ifrs-full_Liabilities", "ifrs_Liabilities"],
    &["부채총계"],
);
const CURRENT_ASSETS: Account = balance(
    &["ifrs-full_CurrentAssets", "ifrs_CurrentAssets"],
    &["유동자산"],
);
const CURRENT_LIABILITIES: Account = balance(
    &["ifrs-full_CurrentLiabilities", "ifrs_CurrentLiabilities"],
    &["유동부채"],
);
const CASH_HELD: Account = balance(
    &[
        "ifrs-full_CashAndCashEquivalents",
        "ifrs_CashAndCashEquivalents",
    ],
    &["현금및현금성자산"],
);

const DEPOSITS: Account = balance(
    &["dart_ShortTermDepositsNotClassifiedAsCashEquivalents"],
    &["단기금융상품"],
);

const fn balance(ids: &'static [&'static str], names: &'static [&'static str]) -> Account {
    Account {
        statements: BALANCE,
        ids,
        names,
    }
}

fn bare(name: &str) -> String {
    name.split_whitespace().collect()
}

impl Row {
    /// Since new year.
    fn so_far(&self) -> Option<Decimal> {
        number(&self.thstrm_add_amount).or_else(|| number(&self.thstrm_amount))
    }
}

fn find<'a>(rows: &'a [Row], account: &Account) -> Option<&'a Row> {
    let on = |row: &&Row| account.statements.contains(&row.sj_div.as_str());
    let by_id = account
        .ids
        .iter()
        .find_map(|id| rows.iter().filter(on).find(|row| row.account_id == *id));
    by_id.or_else(|| {
        let has_name = |row: &&Row| account.names.contains(&bare(&row.account_nm).as_str());
        rows.iter().filter(on).find(has_name)
    })
}

/// Depreciation as the cash flow statement adds it back. Many large companies only show one
/// sum for all such corrections there, and then it is unknown.
fn depreciation(rows: &[Row], amount: impl Fn(&Row) -> Option<Decimal>) -> Option<Decimal> {
    let cash = || rows.iter().filter(|row| row.sj_div == "CF");
    let whole = cash().find(|row| {
        row.account_id
            .ends_with("AdjustmentsForDepreciationAndAmortisationExpense")
    });
    if let Some(value) = whole.and_then(&amount) {
        return Some(value);
    }
    let mut seen = Vec::new();
    let mut sum = None;
    for row in cash() {
        let name = bare(&row.account_nm);
        // `대손상각비` are bad debts, and a bond discount isn't an asset.
        let counts = name.contains("상각비")
            && !["대손", "사채", "할인", "손상", "채권", "이자"]
                .iter()
                .any(|no| name.contains(no));
        if !counts || seen.contains(&name) {
            continue;
        }
        if let Some(value) = amount(row) {
            sum = Some(sum.unwrap_or(Decimal::ZERO) + value.abs());
            seen.push(name);
        }
    }
    sum
}

/// Loans, bonds and leases.
fn debt_of(rows: &[Row], amount: impl Fn(&Row) -> Option<Decimal>) -> Option<Decimal> {
    let owed = rows.iter().filter(|row| {
        let name = bare(&row.account_nm);
        row.sj_div == "BS"
            && (name.contains("차입금") || name.contains("사채") || name.contains("리스부채"))
            && !["할인", "상환할증", "전환권", "신주인수권대가"]
                .iter()
                .any(|no| name.contains(no))
    });
    let amounts: Vec<Decimal> = owed.filter_map(amount).collect();
    (!amounts.is_empty()).then(|| amounts.into_iter().sum())
}

/// With short-term deposits.
fn cash_of(rows: &[Row], amount: impl Fn(&Row) -> Option<Decimal>) -> Option<Decimal> {
    let level = |account: &Account| find(rows, account).and_then(&amount);
    level(&CASH_HELD).map(|v| v + level(&DEPOSITS).unwrap_or_default())
}

#[derive(Default)]
struct Reports {
    /// Of the last annual report.
    year: i32,
    whole: bool,
    annual: Vec<Row>,
    /// Three years earlier. Each report also holds the two years before it.
    older: Vec<Row>,
    /// The quarters since, oldest first.
    current: Vec<(Report, Vec<Row>)>,
    /// A year before the last one of them.
    before: Vec<Row>,
    annual_notes: Notes,
    current_notes: Notes,
    /// Something that adds detail could not be had.
    is_behind: bool,
}

fn figures(
    period: String,
    rows: &[Row],
    amount: impl Fn(&Row) -> Option<Decimal> + Copy,
) -> Figures {
    let get = |account: &Account| find(rows, account).and_then(amount);
    // A statement of cash flows without such a line means that there was nothing.
    let paid = |account: &Account, words: [&str; 2]| {
        let is_it = |row: &Row| {
            let name = bare(&row.account_nm);
            row.sj_div == "CF" && words.iter().all(|word| name.contains(word))
        };
        let is_sure = get(&OPERATING_CASH).is_some() && !rows.iter().any(is_it);
        let value = get(account).map(|v| v.abs());
        value.or_else(|| is_sure.then_some(Decimal::ZERO))
    };
    let mut figures = Figures {
        period,
        revenue: get(&REVENUE),
        operating_income: get(&OPERATING),
        net_income: get(&OWNERS_INCOME).or_else(|| get(&INCOME)),
        depreciation: depreciation(rows, amount),
        operating_cash_flow: get(&OPERATING_CASH),
        // Money spent is negative in some statements and positive in others.
        capital_expenditure: get(&INVESTED).map(|v| v.abs()),
        gross_profit: get(&GROSS),
        research: get(&RESEARCH),
        interest: get(&INTEREST)
            .or_else(|| get(&INTEREST_PAID))
            .map(|v| v.abs()),
        taxes: get(&TAXES),
        dividends: paid(&DIVIDENDS, ["배당", "지급"]),
        buybacks: paid(&BUYBACKS, ["자기주식", "취득"]),
        equity: get(&OWNERS_EQUITY).or_else(|| get(&EQUITY)),
        balance: Balance {
            assets: get(&ASSETS),
            liabilities: get(&LIABILITIES),
            current_assets: get(&CURRENT_ASSETS),
            current_liabilities: get(&CURRENT_LIABILITIES),
            debt: debt_of(rows, amount),
            cash: cash_of(rows, amount),
        },
        ..Figures::default()
    };
    derive(&mut figures);
    figures
}

/// Applies `with` to each figure of both.
fn combine(
    period: String,
    a: &Figures,
    b: &Figures,
    with: fn(Option<Decimal>, Option<Decimal>) -> Option<Decimal>,
) -> Figures {
    let mut figures = Figures {
        period,
        revenue: with(a.revenue, b.revenue),
        operating_income: with(a.operating_income, b.operating_income),
        net_income: with(a.net_income, b.net_income),
        depreciation: with(a.depreciation, b.depreciation),
        operating_cash_flow: with(a.operating_cash_flow, b.operating_cash_flow),
        capital_expenditure: with(a.capital_expenditure, b.capital_expenditure),
        gross_profit: with(a.gross_profit, b.gross_profit),
        research: with(a.research, b.research),
        interest: with(a.interest, b.interest),
        taxes: with(a.taxes, b.taxes),
        dividends: with(a.dividends, b.dividends),
        buybacks: with(a.buybacks, b.buybacks),
        // No sum, but what there is on the last day.
        equity: a.equity,
        balance: a.balance.clone(),
        ..Figures::default()
    };
    derive(&mut figures);
    figures
}

/// From the first day of a month to the last one of another.
fn span(year: i32, from: u32, to: u32) -> Option<Span> {
    let first = NaiveDate::from_ymd_opt(year, from, 1)?;
    let last = NaiveDate::from_ymd_opt(year, to, 1)? + chrono::Months::new(1);
    Some((first, last - Duration::days(1)))
}

fn correct(figures: &mut Figures, depreciation: Option<Decimal>) {
    if depreciation.is_some() {
        figures.depreciation = depreciation;
        derive(figures);
    }
}

impl Reports {
    fn statements(self, shares: &Shares) -> Statements {
        let year = |rows, year: i32, amount: fn(&Row) -> Option<Decimal>| {
            figures(format!("{year}.12"), rows, amount)
        };
        let this: fn(&Row) -> Option<Decimal> = |row| number(&row.thstrm_amount);
        let last: fn(&Row) -> Option<Decimal> = |row| number(&row.frmtrm_amount);
        let first: fn(&Row) -> Option<Decimal> = |row| number(&row.bfefrmtrm_amount);
        let mut years: Vec<Figures> = [
            year(&self.older, self.year - 5, first),
            year(&self.older, self.year - 4, last),
            year(&self.older, self.year - 3, this),
            year(&self.annual, self.year - 2, first),
            year(&self.annual, self.year - 1, last),
            year(&self.annual, self.year, this),
        ]
        .into();
        years.retain(|y| y.revenue.is_some() || y.net_income.is_some());
        // The notes know better than the cash flow statement.
        for figures in &mut years {
            let year = figures.period.get(..4).and_then(|y| y.parse().ok());
            let noted = year.and_then(|y| self.annual_notes.depreciation(span(y, 1, 12)?));
            correct(figures, noted);
            figures.dividend_per_share = year.and_then(|y| shares.in_year(y));
        }
        let mut annual = year(&self.annual, self.year, this);
        correct(
            &mut annual,
            span(self.year, 1, 12).and_then(|s| self.annual_notes.depreciation(s)),
        );

        let sums: Vec<(Report, Figures)> = self
            .current
            .iter()
            .map(|(report, rows)| (*report, figures(String::new(), rows, Row::so_far)))
            .collect();
        let before = figures(String::new(), &self.before, Row::so_far);
        let mut notes = Vec::new();
        let mut latest = match sums.last() {
            Some((_, sum)) if !self.before.is_empty() => {
                let rest = combine(String::new(), &annual, &before, subtract);
                combine(tr!("최근 4분기").into(), sum, &rest, add)
            }
            _ => annual.clone(),
        };
        if let Some((report, _)) = sums.last() {
            let month = report.month();
            let whole = || {
                let (now, before) = (span(self.year + 1, 1, month)?, span(self.year, 1, month)?);
                let year = span(self.year, 1, 12)?;
                Notes::last_year(&self.annual_notes, year, &self.current_notes, now, before)
            };
            correct(&mut latest, whole());
        }
        if latest.net_income.is_none() && annual.net_income.is_some() {
            latest = annual.clone();
            notes.push(
                tr!("최근 분기를 합산할 수 없어 마지막 사업연도 기준으로 계산했습니다.").into(),
            );
        }

        let mut quarters = Vec::new();
        let mut so_far: Option<&Figures> = None;
        for (report, sum) in &sums {
            let period = format!("{}.{:02}", self.year + 1, report.month());
            quarters.push(match so_far {
                Some(before) => combine(period, sum, before, subtract),
                None => Figures {
                    period,
                    ..sum.clone()
                },
            });
            so_far = Some(sum);
        }
        if let (Some(last), Some((report, _))) = (quarters.last_mut(), sums.last()) {
            let quarter = span(self.year + 1, report.month() - 2, report.month());
            correct(
                last,
                quarter.and_then(|q| self.current_notes.depreciation(q)),
            );
        }

        let (month, rows) = match self.current.last() {
            Some((report, rows)) => ((self.year + 1, report.month()), rows),
            None => ((self.year, 12), &self.annual),
        };
        let level =
            |account: &Account| find(rows, account).and_then(|row| number(&row.thstrm_amount));
        if latest.operating_income.is_some() && latest.depreciation.is_none() {
            if !self.is_behind {
                notes.push(UNKNOWN_EBITDA.into());
            }
        } else if span(self.year, 1, 12).is_some_and(|y| self.annual_notes.may_lack_leases(y)) {
            notes.push(tr!("EBITDA에 사용권자산(리스) 상각비가 빠져 있을 수 있습니다.").into());
        }
        if latest.revenue.is_none() {
            notes.push(NO_SALES.into());
        }
        let debt = debt_of(rows, this);
        if debt.is_none() {
            notes.push(tr!("차입금 항목을 찾지 못해 EV를 계산하지 않았습니다.").into());
        }
        notes.push(match shares.is_preferred {
            true => PREFERRED.into(),
            false => tr!("시가총액은 보통주만 계산하며 우선주는 포함하지 않습니다.").into(),
        });
        let as_of = span(month.0, 1, month.1).map(|(_, last)| last);
        let net_debt = |rows: &[Row], amount: fn(&Row) -> Option<Decimal>| {
            subtract(debt_of(rows, amount), cash_of(rows, amount))
        };
        let basis = |end: NaiveDate, f: &Figures, net_debt: Option<Decimal>| Basis {
            net_debt,
            ebitda: f.ebitda,
            dividends: f.dividends,
            end,
            revenue: f.revenue,
            net_income: f.net_income,
            equity: f.equity,
            shares: None,
        };
        let of_year = |f: &Figures| {
            let year: i32 = f.period.get(..4)?.parse().ok()?;
            let (rows, amount) = match self.year - year {
                0 => (&self.annual, this),
                1 => (&self.annual, last),
                2 => (&self.annual, first),
                3 => (&self.older, this),
                4 => (&self.older, last),
                _ => (&self.older, first),
            };
            let end = NaiveDate::from_ymd_opt(year, 12, 31)?;
            Some(basis(end, f, net_debt(rows, amount)))
        };
        let mut history: Vec<Basis> = years.iter().filter_map(of_year).collect();
        if let (Some(end), false) = (as_of, self.current.is_empty()) {
            history.push(basis(end, &latest, net_debt(rows, this)));
        }
        let cash = cash_of(rows, this);
        latest.dividend_per_share = shares.latest(self.year);
        let mut statements = Statements {
            currency: Currency::Krw,
            latest,
            years,
            quarters,
            history,
            equity: level(&OWNERS_EQUITY).or_else(|| level(&EQUITY)),
            assets: level(&ASSETS),
            liabilities: level(&LIABILITIES),
            current_assets: level(&CURRENT_ASSETS),
            current_liabilities: level(&CURRENT_LIABILITIES),
            debt,
            cash,
            splits: shares.splits(),
            shares: None,
            source: if self.whole {
                tr!("OpenDART 연결재무제표")
            } else {
                tr!("OpenDART 별도재무제표")
            }
            .into(),
            as_of,
            notes,
            is_behind: false,
            is_depositary: false,
        };
        if self.is_behind {
            statements.lack();
        }
        statements
    }
}

fn filings(items: Vec<Item>, symbol: &Symbol) -> Vec<Filing> {
    let filings = items.into_iter().filter_map(|item| {
        let title = item
            .report_nm
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let (kind, is_critical) = describe(&title);
        let told = is_english().then(|| titles::english(&title)).flatten();
        Some(Filing {
            url: Some(format!(
                "https://dart.fss.or.kr/dsaf001/main.do?rcpNo={}",
                item.rcept_no
            )),
            id: item.rcept_no,
            symbol: symbol.clone(),
            title: told.unwrap_or(title),
            kind,
            date: NaiveDate::parse_from_str(&item.rcept_dt, "%Y%m%d").ok()?,
            source: "DART".into(),
            submitter: Some(item.flr_nm).filter(|name| !name.is_empty()),
            form: None,
            is_critical,
            origin: Origin::Live,
        })
    });
    filings.collect()
}

/// By the words of the title. The first match counts.
const KINDS: &[(&str, FilingKind)] = &[
    ("사업보고서", FilingKind::Periodic),
    ("분기보고서", FilingKind::Periodic),
    ("반기보고서", FilingKind::Periodic),
    ("감사보고서", FilingKind::Periodic),
    ("영업(잠정)실적", FilingKind::Earnings),
    ("매출액또는손익구조", FilingKind::Earnings),
    ("영업실적", FilingKind::Earnings),
    ("배당", FilingKind::Dividend),
    ("거래정지", FilingKind::Notice),
    ("상장폐지", FilingKind::Notice),
    ("관리종목", FilingKind::Notice),
    ("투자주의", FilingKind::Notice),
    ("투자경고", FilingKind::Notice),
    ("투자위험", FilingKind::Notice),
    ("불성실공시", FilingKind::Notice),
    ("조회공시", FilingKind::Notice),
    ("기업설명회", FilingKind::Notice),
    ("증자", FilingKind::Capital),
    ("감자", FilingKind::Capital),
    ("전환사채", FilingKind::Capital),
    ("신주인수권", FilingKind::Capital),
    ("교환사채", FilingKind::Capital),
    ("자기주식", FilingKind::Capital),
    ("주식소각", FilingKind::Capital),
    ("주식분할", FilingKind::Capital),
    ("주식병합", FilingKind::Capital),
    ("증권신고서", FilingKind::Capital),
    ("투자설명서", FilingKind::Capital),
    ("증권발행", FilingKind::Capital),
    ("전환가액", FilingKind::Capital),
    ("소유상황보고서", FilingKind::Ownership),
    ("대량보유상황보고서", FilingKind::Ownership),
    ("최대주주", FilingKind::Ownership),
    ("공급계약", FilingKind::Material),
    ("합병", FilingKind::Material),
    ("분할", FilingKind::Material),
    ("양수도", FilingKind::Material),
    ("영업양", FilingKind::Material),
    ("소송", FilingKind::Material),
    ("횡령", FilingKind::Material),
    ("회생절차", FilingKind::Material),
    ("파산", FilingKind::Material),
    ("신규시설투자", FilingKind::Material),
    ("타법인주식", FilingKind::Material),
    ("주요사항보고서", FilingKind::Material),
    ("생산중단", FilingKind::Material),
    ("유형자산취득", FilingKind::Material),
    ("유형자산처분", FilingKind::Material),
];

const CRITICAL: &[&str] = &[
    "유상증자",
    "감자",
    "전환사채",
    "신주인수권부사채",
    "교환사채",
    "거래정지",
    "상장폐지",
    "관리종목",
    "투자경고",
    "투자위험",
    "불성실공시",
    "횡령",
    "배임",
    "회생절차",
    "파산",
    "부도",
    "합병",
    "회사분할",
    "생산중단",
    "최대주주변경",
    "의견거절",
    "계속기업",
];

fn describe(title: &str) -> (FilingKind, bool) {
    let bare = bare(title);
    let kind = KINDS.iter().find(|(word, _)| bare.contains(word));
    let corrects_figures = bare.contains("기재정정") && bare.contains("보고서(");
    // A court case or an offer that is over isn't news.
    let is_critical = corrects_figures || CRITICAL.iter().any(|word| bare.contains(word));
    (
        kind.map_or(FilingKind::Other, |(_, kind)| *kind),
        is_critical,
    )
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;
    use serde_json::json;

    use super::*;
    use crate::statements::INCOMPLETE;

    #[test]
    fn filings_are_told_in_english_and_sorted_by_their_korean_titles() {
        vs_core::speak_here(vs_core::Language::English);
        let item = |title: &str| Item {
            rcept_no: "1".into(),
            rcept_dt: "20261230".into(),
            report_nm: title.into(),
            flr_nm: String::new(),
        };
        let items = vec![
            item("주요사항보고서(유상증자결정)   "),
            item("분기보고서 (2026.09)"),
            item("상장폐지사유해소"),
        ];
        let all = filings(items, &Symbol::new("005930"));
        assert_eq!(all[0].title, "Decision to issue new shares");
        assert_eq!(
            (all[0].kind, all[0].is_critical),
            (FilingKind::Capital, true)
        );
        assert_eq!(all[1].title, "Quarterly report (Sep 2026)");
        assert_eq!(all[1].kind, FilingKind::Periodic);
        // What isn't known for sure stays as it was written.
        assert_eq!(all[2].title, "상장폐지사유해소");
    }

    fn row(statement: &str, id: &str, name: &str, amounts: [&str; 4]) -> Row {
        let [now, sum, last, first] = amounts.map(String::from);
        Row {
            rcept_no: String::new(),
            sj_div: statement.into(),
            account_id: id.into(),
            account_nm: name.into(),
            thstrm_amount: now,
            thstrm_add_amount: sum,
            frmtrm_amount: last,
            bfefrmtrm_amount: first,
            currency: "KRW".into(),
        }
    }

    fn reports() -> Reports {
        let net = "ifrs-full_ProfitLossAttributableToOwnersOfParent";
        let quarter = |operating: [&str; 2], net_income: [&str; 2], depreciated: &str| {
            vec![
                row(
                    "IS",
                    "dart_OperatingIncomeLoss",
                    "영업이익",
                    [operating[0], operating[1], "", ""],
                ),
                row(
                    "IS",
                    net,
                    "지배기업 소유주지분",
                    [net_income[0], net_income[1], "", ""],
                ),
                row(
                    "CF",
                    "-표준계정코드 미사용-",
                    "감가상각비",
                    [depreciated, "", "", ""],
                ),
                row(
                    "CF",
                    "-표준계정코드 미사용-",
                    "대손상각비",
                    ["999", "", "", ""],
                ),
                row("BS", "ifrs-full_Equity", "자본총계", ["5,000", "", "", ""]),
                row("BS", "-", "단기차입금", ["300", "", "", ""]),
                row("BS", "-", "사채", ["200", "", "", ""]),
            ]
        };
        Reports {
            year: 2025,
            whole: true,
            annual: vec![
                row(
                    "IS",
                    "dart_OperatingIncomeLoss",
                    "영업이익",
                    ["1,000", "", "900", "800"],
                ),
                row("IS", net, "지배기업 소유주지분", ["700", "", "600", "(50)"]),
                row("CF", "-", "감가상각비", ["400", "", "350", "300"]),
                row(
                    "CF",
                    "-",
                    "단기상각후원가금융자산의 순감소",
                    ["77", "", "", ""],
                ),
            ],
            older: Vec::new(),
            current: vec![
                (
                    Report::First,
                    quarter(["250", "250"], ["200", "200"], "110"),
                ),
                (Report::Half, quarter(["350", "600"], ["250", "450"], "230")),
            ],
            before: quarter(["220", "450"], ["150", "330"], "190"),
            ..Reports::default()
        }
    }

    #[test]
    fn the_last_four_quarters_are_joined_from_reports() {
        let s = reports().statements(&Shares::default());
        // 1000 + 600 - 450
        assert_eq!(s.latest.operating_income, Some(dec!(1150)));
        assert_eq!(s.latest.net_income, Some(dec!(820)));
        // 400 + 230 - 190, without bad debts.
        assert_eq!(s.latest.depreciation, Some(dec!(440)));
        assert_eq!(s.latest.ebitda, Some(dec!(1590)));
        assert_eq!(s.debt, Some(dec!(500)));
        assert_eq!(s.latest.balance.debt, s.debt);
        assert_eq!(s.latest.balance.assets, s.assets);
        assert_eq!(s.as_of, NaiveDate::from_ymd_opt(2026, 6, 30));
        assert_eq!(s.years.len(), 3);
        assert_eq!(s.years[0].net_income, Some(dec!(-50)));
        let half = &s.quarters[1];
        assert_eq!(
            (half.period.as_str(), half.operating_income),
            ("2026.06", Some(dec!(350)))
        );
        // The cash flow statement only has sums, so this is a difference.
        assert_eq!(half.depreciation, Some(dec!(120)));
    }

    #[test]
    fn hidden_depreciation_is_not_guessed() {
        let mut reports = reports();
        for rows in [&mut reports.annual, &mut reports.before]
            .into_iter()
            .chain(reports.current.iter_mut().map(|(_, rows)| rows))
        {
            rows.retain(|r| r.account_nm != "감가상각비");
        }
        let s = reports.statements(&Shares::default());
        assert_eq!(s.latest.ebitda, None);
        assert!(s.notes.iter().any(|n| **n == *UNKNOWN_EBITDA));
    }

    #[test]
    fn answers_say_what_is_wrong() {
        let key = br#"{"status":"010","message":"..."}"#;
        assert!(matches!(parsed::<Item>(key), Err(Trouble::Key(_))));
        assert_eq!(
            parsed::<Item>(br#"{"status":"013"}"#).err(),
            Some(Trouble::Empty)
        );
        assert!(matches!(parsed::<Item>(b"<html>"), Err(Trouble::Other(_))));
    }

    #[test]
    fn a_share_of_an_earlier_year_counts_as_after_the_splits() {
        let rows = |text: &str| -> Vec<Dividend> { serde_json::from_str(text).unwrap() };
        let mut shares = Shares::default();
        let newer = r#"[{"se":"주당액면가액(원)","stock_knd":"-","thstrm":"100","frmtrm":"100","lwfr":"500"},
            {"se":"주당 현금배당금(원)","stock_knd":"보통주","thstrm":"1,668","frmtrm":"-","lwfr":"5,000"},
            {"se":"주당 현금배당금(원)","stock_knd":"우선주","thstrm":"1,669","frmtrm":"1","lwfr":"1"}]"#;
        shares.add(2025, &rows(newer));
        assert_eq!(shares.in_year(2025), Some(dec!(1668)));
        assert_eq!(shares.in_year(2024), Some(dec!(0)));
        assert_eq!(shares.in_year(2023), Some(dec!(1000)));
        assert_eq!(shares.in_year(2022), None);
        assert_eq!(shares.splits()[0], (2023, dec!(5)));
        assert_eq!(shares.latest(2025), Some(dec!(1668)));
        shares.so_far = Some((dec!(5347), dec!(1102)));
        assert_eq!(shares.latest(2025), Some(dec!(5913)));
        let mut preferred = Shares::of(&Symbol::new("005935"));
        preferred.add(2025, &rows(newer));
        assert_eq!(preferred.in_year(2025), Some(dec!(1669)));
    }

    #[test]
    fn a_split_since_the_annual_report_counts_at_once() {
        let told = |year: i32, face: &str, paid: &str| {
            let text = format!(
                r#"[{{"se":"주당액면가액(원)","thstrm":"{face}","frmtrm":"500","lwfr":"500"}},
                {{"se":"주당 현금배당금(원)","stock_knd":"보통주","thstrm":"{paid}","frmtrm":"4,000"}}]"#
            );
            let rows: Vec<Dividend> = serde_json::from_str(&text).unwrap();
            let mut shares = Shares::default();
            shares.add(year, &rows);
            shares
        };
        let mut shares = told(2025, "500", "5,000");
        // By September, five of one later.
        shares.go_on(2026, &told(2026, "100", "600"), &told(2025, "500", "2,500"));
        assert_eq!(shares.in_year(2025), Some(dec!(1000)));
        assert_eq!(shares.in_year(2024), Some(dec!(800)));
        assert_eq!(shares.latest(2025), Some(dec!(1100)));
        let splits = [(2023, 5), (2024, 5), (2025, 5), (2026, 1)];
        assert_eq!(shares.splits(), splits.map(|(year, by)| (year, by.into())));
    }

    #[test]
    fn amounts_in_another_currency_are_refused() {
        let in_currency = |code: &str| {
            let mut reports = reports();
            reports.annual[1].currency = code.into();
            in_won(&reports.annual)
        };
        assert_eq!(in_currency("KRW"), Ok(()));
        assert_eq!(in_currency(""), Ok(()));
        let Err(Trouble::Other(why)) = in_currency("USD") else {
            panic!("dollars");
        };
        assert!(why.contains("(USD)"), "{why}");
    }

    #[test]
    fn what_could_not_be_fetched_isnt_called_missing_in_the_report() {
        let mut reports = reports();
        reports.annual.retain(|row| row.account_nm != "감가상각비");
        reports.is_behind = true;
        let s = reports.statements(&Shares::default());
        assert!(s.is_behind && s.latest.ebitda.is_none());
        assert!(s.notes.contains(&INCOMPLETE.into()));
        assert!(!s.notes.contains(&UNKNOWN_EBITDA.into()));

        let of = |text: &str| refusal(text.as_bytes());
        let is_behind = |trouble: Trouble| {
            let mut is_behind = false;
            detail::<Notes>(Err(trouble), &mut is_behind);
            is_behind
        };
        // A report without a file for machines lacks it for good.
        assert!(!is_behind(of("<result><status>014</status></result>")));
        assert!(is_behind(of("<result><status>020</status></result>")));
        assert!(is_behind(of("<html>")));
    }

    #[test]
    fn the_page_of_a_preferred_share_says_where_the_company_is() {
        let notes = |code: &str| {
            let shares = Shares::of(&Symbol::new(code));
            reports().statements(&shares).notes
        };
        assert!(notes("005935").contains(&PREFERRED.into()));
        assert!(notes("00104K").contains(&PREFERRED.into()));
        assert!(!notes("005930").contains(&PREFERRED.into()));
    }

    #[test]
    fn filings_are_sorted_into_kinds() {
        let items: Vec<Item> = serde_json::from_value(json!([
            {"rcept_no":"1","rcept_dt":"20261230","report_nm":"주요사항보고서(유상증자결정)   ","flr_nm":"가"},
            {"rcept_no":"2","rcept_dt":"20261229","report_nm":"분기보고서 (2026.09)"},
            {"rcept_no":"3","rcept_dt":"20261228","report_nm":"임원ㆍ주요주주특정증권등소유상황보고서"},
            {"rcept_no":"4","rcept_dt":"bad","report_nm":"x"},
        ]))
        .unwrap();
        let filings = filings(items, &Symbol::new("005930"));
        let kinds: Vec<_> = filings.iter().map(|f| (f.kind, f.is_critical)).collect();
        assert_eq!(
            kinds,
            [
                (FilingKind::Capital, true),
                (FilingKind::Periodic, false),
                (FilingKind::Ownership, false),
            ]
        );
    }

    #[test]
    fn companies_are_read_from_the_archive() {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file::<_, ()>("CORPCODE.xml", zip::write::FileOptions::default())
            .unwrap();
        zip.write_all("<result><list><corp_code>00126380</corp_code><corp_name>삼성전자</corp_name><stock_code>005930</stock_code></list><list><corp_code>1</corp_code><corp_name>A&amp;B</corp_name><stock_code> </stock_code></list></result>".as_bytes()).unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let companies = companies(&bytes).unwrap();
        assert_eq!(companies.len(), 1);
        assert_eq!(companies["005930"], "00126380");
    }

    #[test]
    fn numbers_come_in_many_forms() {
        assert_eq!(number(" 1,234 "), Some(dec!(1234)));
        assert_eq!(number("(5)"), Some(dec!(-5)));
        assert_eq!(number("-"), None);
        assert_eq!(number(""), None);
    }

    /// Needs a key in `VS_DART_KEY` and prints what it finds for `VS_STOCKS`:
    /// `cargo test -p vs-data real_korean -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a key and the internet"]
    fn real_korean_companies_look_right() {
        let key = Secret(std::env::var("VS_DART_KEY").unwrap().trim().into());
        let (http, agent) = (Http::new(), crate::http::agent(""));
        let dart = Dart {
            http: &http,
            key: &key,
            agent: &agent,
        };
        dart.check().unwrap();
        let companies = dart.companies().unwrap();
        println!("{} companies", companies.len());
        let today = crate::newsroom::now().date_naive();
        for stock in std::env::var("VS_STOCKS").unwrap().split(',') {
            let code = &companies[stock];
            let billions =
                |v: Option<Decimal>| v.map(|v| (v / Decimal::from(1_000_000_000)).round());
            let show = |f: &Figures| {
                println!(
                    "  {} rev {:?} op {:?} net {:?} da {:?} ebitda {:?} fcf {:?}",
                    f.period,
                    billions(f.revenue),
                    billions(f.operating_income),
                    billions(f.net_income),
                    billions(f.depreciation),
                    billions(f.ebitda),
                    billions(f.free_cash_flow),
                );
            };
            match dart.statements(code, &Symbol::new(stock), today) {
                Ok(s) => {
                    println!("== {stock} {} {:?}", s.source, s.as_of);
                    println!(
                        "  equity {:?} assets {:?} liabilities {:?} debt {:?} cash {:?} dividend {:?}",
                        billions(s.equity),
                        billions(s.assets),
                        billions(s.liabilities),
                        billions(s.debt),
                        billions(s.cash),
                        s.latest.dividend_per_share,
                    );
                    show(&s.latest);
                    s.years.iter().chain(&s.quarters).for_each(show);
                    let f = &s.latest;
                    println!(
                        "  gross {:?} research {:?} interest {:?} taxes {:?} paid {:?} bought {:?} equity {:?}",
                        billions(f.gross_profit),
                        billions(f.research),
                        billions(f.interest),
                        billions(f.taxes),
                        billions(f.dividends),
                        billions(f.buybacks),
                        billions(f.equity),
                    );
                    for b in &s.history {
                        println!(
                            "  {} net {:?} equity {:?}",
                            b.end,
                            billions(b.net_income),
                            billions(b.equity)
                        );
                    }
                    println!("  {:?}", s.notes);
                }
                Err(trouble) => println!("== {stock} {trouble:?}"),
            }
            let filings = dart.filings(code, &Symbol::new(stock), today).unwrap();
            println!("  {} filings", filings.len());
            for f in filings.iter().take(6) {
                println!("    {} {:?} {} {}", f.date, f.kind, f.title, f.is_critical);
            }
        }
    }
}
