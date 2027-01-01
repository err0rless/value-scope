//! Financial statements in one shape, whoever published them, and the ratios from them.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use vs_core::{Basis, Currency, Figures, Fundamentals, Origin, Symbol};

/// What a company published. Prices come later, as they change all the time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Statements {
    pub currency: Currency,
    pub latest: Figures,
    pub years: Vec<Figures>,
    pub quarters: Vec<Figures>,
    /// What earlier prices were measured against, oldest first.
    pub history: Vec<Basis>,
    pub equity: Option<Decimal>,
    pub assets: Option<Decimal>,
    pub liabilities: Option<Decimal>,
    pub current_assets: Option<Decimal>,
    pub current_liabilities: Option<Decimal>,
    pub debt: Option<Decimal>,
    pub cash: Option<Decimal>,
    pub dividend_per_share: Option<Decimal>,
    /// Of all classes together, as far as the company says.
    pub shares: Option<Decimal>,
    pub source: String,
    pub as_of: Option<NaiveDate>,
    pub notes: Vec<String>,
    /// A newer report is out, but could not be read.
    #[serde(default)]
    pub is_behind: bool,
}

pub const UNKNOWN_EBITDA: &str = "감가상각비를 공시에서 찾지 못해 EBITDA를 계산하지 않았습니다.";

/// Fills in what follows from the other figures.
pub fn derive(figures: &mut Figures) {
    figures.ebitda = add(figures.operating_income, figures.depreciation);
    figures.free_cash_flow = subtract(figures.operating_cash_flow, figures.capital_expenditure);
}

pub fn add(a: Option<Decimal>, b: Option<Decimal>) -> Option<Decimal> {
    a?.checked_add(b?)
}

pub fn subtract(a: Option<Decimal>, b: Option<Decimal>) -> Option<Decimal> {
    a?.checked_sub(b?)
}

fn divide(a: Option<Decimal>, b: Option<Decimal>) -> Option<Decimal> {
    Some(a?.checked_div(b?)?.round_dp(6))
}

/// A multiple of something negative says nothing.
fn multiple(a: Option<Decimal>, b: Option<Decimal>) -> Option<Decimal> {
    divide(a, b.filter(|b| *b > Decimal::ZERO)).map(|v| v.round_dp(2))
}

/// Which number of shares stands for the whole company.
///
/// The broker knows the shares of one class, today. The company reports all classes, as of
/// its last report. So more at the broker means a split since then, and fewer means that
/// there are other classes.
fn shares(broker: Option<Decimal>, company: Option<Decimal>) -> Option<Decimal> {
    let broker = broker.filter(|v| *v > Decimal::ZERO);
    let company = company.filter(|v| *v > Decimal::ZERO);
    match (broker, company) {
        (Some(broker), Some(company)) => {
            let ratio = broker.checked_div(company)?;
            let is_same = ratio > Decimal::new(95, 2);
            Some(if is_same { broker } else { company })
        }
        (one, other) => one.or(other),
    }
}

/// Puts a price on the statements.
pub fn assess(
    s: &Statements,
    symbol: &Symbol,
    price: Decimal,
    broker_shares: Option<Decimal>,
) -> Fundamentals {
    let shares = shares(broker_shares, s.shares);
    let market_cap = shares.and_then(|n| n.checked_mul(price));
    let latest = &s.latest;
    let enterprise_value = add(market_cap, subtract(s.debt, s.cash));
    let per = multiple(market_cap, latest.net_income);
    let dividend_yield = match s.dividend_per_share {
        Some(paid) => divide(Some(paid), Some(price)),
        None => divide(latest.dividends, market_cap),
    };
    let growth = |part: fn(&Figures) -> Option<Decimal>| {
        let [.., before, last] = s.years.as_slice() else {
            return None;
        };
        let before = part(before).filter(|v| *v > Decimal::ZERO);
        divide(subtract(part(last), before), before)
    };
    // Earnings that fall, or grow from nothing, make it meaningless.
    let peg = growth(|f| f.net_income)
        .filter(|g| *g > Decimal::ZERO)
        .and_then(|g| multiple(per, Some(g * Decimal::ONE_HUNDRED)));
    Fundamentals {
        symbol: symbol.clone(),
        currency: s.currency,
        price,
        market_cap: market_cap.map(|v| v.round()),
        latest: latest.clone(),
        years: s.years.clone(),
        quarters: s.quarters.clone(),
        history: s.history.clone(),
        equity: s.equity,
        assets: s.assets,
        liabilities: s.liabilities,
        current_assets: s.current_assets,
        current_liabilities: s.current_liabilities,
        debt: s.debt,
        cash: s.cash,
        eps: divide(latest.net_income, shares).map(|v| v.round_dp(2)),
        bps: divide(s.equity, shares).map(|v| v.round_dp(2)),
        per,
        pbr: multiple(market_cap, s.equity),
        psr: multiple(market_cap, latest.revenue),
        enterprise_value: enterprise_value.map(|v| v.round()),
        ev_ebitda: multiple(enterprise_value, latest.ebitda),
        peg,
        roe: divide(latest.net_income, s.equity.filter(|v| *v > Decimal::ZERO)),
        roa: divide(latest.net_income, s.assets),
        operating_margin: divide(latest.operating_income, latest.revenue),
        net_margin: divide(latest.net_income, latest.revenue),
        debt_ratio: divide(s.liabilities, s.equity.filter(|v| *v > Decimal::ZERO)),
        current_ratio: divide(s.current_assets, s.current_liabilities),
        dividend_yield,
        revenue_growth: growth(|f| f.revenue),
        source: s.source.clone(),
        as_of: s.as_of,
        notes: s.notes.clone(),
        origin: Origin::Live,
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;

    fn company() -> Statements {
        let mut latest = Figures {
            revenue: Some(dec!(1000)),
            operating_income: Some(dec!(200)),
            net_income: Some(dec!(150)),
            depreciation: Some(dec!(50)),
            dividends: Some(dec!(30)),
            ..Figures::default()
        };
        derive(&mut latest);
        Statements {
            currency: Currency::Usd,
            latest,
            years: Vec::new(),
            quarters: Vec::new(),
            history: Vec::new(),
            equity: Some(dec!(600)),
            assets: Some(dec!(1500)),
            liabilities: Some(dec!(900)),
            current_assets: None,
            current_liabilities: None,
            debt: Some(dec!(300)),
            cash: Some(dec!(100)),
            dividend_per_share: None,
            shares: Some(dec!(100)),
            source: String::new(),
            as_of: None,
            notes: Vec::new(),
            is_behind: false,
        }
    }

    fn at(s: &Statements, shares: Option<Decimal>) -> Fundamentals {
        assess(s, &Symbol::new("X"), dec!(30), shares)
    }

    #[test]
    fn ratios_follow_their_definitions() {
        let f = at(&company(), Some(dec!(100)));
        assert_eq!(f.market_cap, Some(dec!(3000)));
        assert_eq!(f.per, Some(dec!(20)));
        assert_eq!(f.pbr, Some(dec!(5)));
        assert_eq!(f.psr, Some(dec!(3)));
        assert_eq!(f.enterprise_value, Some(dec!(3200)));
        assert_eq!(f.latest.ebitda, Some(dec!(250)));
        assert_eq!(f.ev_ebitda, Some(dec!(12.8)));
        assert_eq!(f.roe, Some(dec!(0.25)));
        assert_eq!(f.debt_ratio, Some(dec!(1.5)));
        assert_eq!(f.dividend_yield, Some(dec!(0.01)));
        assert_eq!(f.eps, Some(dec!(1.5)));
    }

    #[test]
    fn a_loss_has_no_per() {
        let mut s = company();
        s.latest.net_income = Some(dec!(-10));
        let f = at(&s, None);
        assert_eq!(f.per, None);
        assert!(f.is_loss());
    }

    #[test]
    fn what_is_unknown_stays_unknown() {
        let mut s = company();
        s.latest.depreciation = None;
        derive(&mut s.latest);
        s.debt = None;
        let f = at(&s, None);
        assert_eq!(f.latest.ebitda, None);
        assert_eq!(f.ev_ebitda, None);
        assert_eq!(f.enterprise_value, None);
    }

    #[test]
    fn all_classes_count_and_splits_do_not_mislead() {
        // One of two classes at the broker.
        assert_eq!(at(&company(), Some(dec!(48))).per, Some(dec!(20)));
        // Ten new shares for each old one since the report.
        let split = assess(&company(), &Symbol::new("X"), dec!(3), Some(dec!(1000)));
        assert_eq!(split.per, Some(dec!(20)));
    }
}
