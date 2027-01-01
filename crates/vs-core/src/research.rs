//! News, filings and the figures of a company.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::{Currency, Origin, Symbol, Time};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Topic {
    /// Interest rates, prices, currencies, policy: what moves everything.
    Economy,
    Holding,
    Watched,
    /// About a stock that [`Notable`] lists.
    Notable,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct News {
    /// The address. Two articles with the same one are the same article.
    pub id: String,
    pub title: String,
    pub publisher: String,
    pub url: String,
    pub summary: Option<String>,
    pub at: Option<Time>,
    pub topics: Vec<Topic>,
    pub symbols: Vec<Symbol>,
    /// 0 to 100, by fixed rules (words, number of publishers, age).
    pub importance: u8,
    /// Why it counts as important, such as `기준금리` or `3개 매체 보도`.
    pub reasons: Vec<String>,
    pub origin: Origin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FilingKind {
    /// Annual and quarterly reports.
    Periodic,
    /// Earnings announced before the report.
    Earnings,
    /// Large contracts, mergers, lawsuits.
    Material,
    /// New shares, convertible bonds, splits, buybacks.
    Capital,
    Dividend,
    /// Large holders and insiders.
    Ownership,
    /// Announcements of the exchange or the broker: suspension, warning, overheating.
    Notice,
    Other,
}

/// A filing of the company, or an announcement about its stock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filing {
    pub id: String,
    pub symbol: Symbol,
    pub title: String,
    pub kind: FilingKind,
    pub date: NaiveDate,
    /// `DART`, `SEC` or `토스증권`.
    pub source: String,
    pub submitter: Option<String>,
    /// The form of the SEC, such as `10-Q`.
    pub form: Option<String>,
    pub url: Option<String>,
    /// Worth a look first: dilution, suspension, a correction of figures.
    pub is_critical: bool,
    pub origin: Origin,
}

/// Figures of one business year or of the last four quarters.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Figures {
    /// `2025`, `2026.09` or `최근 4분기`.
    pub period: String,
    pub revenue: Option<Decimal>,
    pub operating_income: Option<Decimal>,
    pub net_income: Option<Decimal>,
    pub depreciation: Option<Decimal>,
    /// Operating income and depreciation. `None` if either is unknown, never a guess.
    pub ebitda: Option<Decimal>,
    pub operating_cash_flow: Option<Decimal>,
    pub capital_expenditure: Option<Decimal>,
    pub free_cash_flow: Option<Decimal>,
}

/// What a company earns, owns and costs. A missing number stays `None` and
/// [`Self::notes`] says why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fundamentals {
    pub symbol: Symbol,
    pub currency: Currency,
    /// The price all ratios use.
    pub price: Decimal,
    pub market_cap: Option<Decimal>,
    /// What the ratios with earnings are based on.
    pub latest: Figures,
    /// Business years, oldest first.
    pub years: Vec<Figures>,
    pub quarters: Vec<Figures>,

    pub equity: Option<Decimal>,
    pub assets: Option<Decimal>,
    pub liabilities: Option<Decimal>,
    pub current_assets: Option<Decimal>,
    pub current_liabilities: Option<Decimal>,
    pub debt: Option<Decimal>,
    pub cash: Option<Decimal>,

    pub eps: Option<Decimal>,
    pub bps: Option<Decimal>,
    /// `None` for a loss as well. [`Self::is_loss`] tells the two apart.
    pub per: Option<Decimal>,
    pub pbr: Option<Decimal>,
    pub psr: Option<Decimal>,
    pub enterprise_value: Option<Decimal>,
    pub ev_ebitda: Option<Decimal>,
    pub peg: Option<Decimal>,
    /// Ratios: 0.12 is 12 %.
    pub roe: Option<Decimal>,
    pub roa: Option<Decimal>,
    pub operating_margin: Option<Decimal>,
    pub net_margin: Option<Decimal>,
    pub debt_ratio: Option<Decimal>,
    pub current_ratio: Option<Decimal>,
    pub dividend_yield: Option<Decimal>,
    pub revenue_growth: Option<Decimal>,

    /// `OpenDART 연결재무제표` or `SEC EDGAR`.
    pub source: String,
    /// The last day the figures cover.
    pub as_of: Option<NaiveDate>,
    pub notes: Vec<String>,
    pub origin: Origin,
}

impl Fundamentals {
    pub fn is_loss(&self) -> bool {
        self.latest.net_income.is_some_and(|v| v.is_sign_negative())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReasonKind {
    Turnover,
    Gain,
    Loss,
    ForeignBuying,
    InstitutionBuying,
    Filing,
    News,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reason {
    pub kind: ReasonKind,
    /// A fact, such as `외국인 순매수 3위`. Never advice to buy or sell.
    pub text: String,
}

/// A stock where more happens than usual.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notable {
    pub symbol: Symbol,
    pub name: String,
    pub price: Option<Decimal>,
    pub change_rate: Option<Decimal>,
    pub reasons: Vec<Reason>,
    pub origin: Origin,
}
