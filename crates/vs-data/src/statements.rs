//! Financial statements in one shape, whoever published them, and the ratios from them.

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use vs_core::{
    Balance, Basis, Currency, Figures, Fundamentals, Origin, Phrase, Symbol, is_english, phrase,
    tr, trf,
};

use crate::economy::Worth;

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
    /// By how much a Korean share of each year has been divided since then.
    pub splits: Vec<(i32, Decimal)>,
    /// Of all classes together, as far as the company says.
    pub shares: Option<Decimal>,
    pub source: String,
    pub as_of: Option<NaiveDate>,
    pub notes: Vec<String>,
    /// A newer report is out, but could not be read.
    #[serde(default)]
    pub is_behind: bool,
    /// What is traded is a receipt for shares. All numbers of shares here are of receipts,
    /// while the broker may count something else.
    #[serde(default)]
    pub is_depositary: bool,
}

/// What companies outside America report in.
fn currency_name(code: &str) -> &str {
    match code {
        "EUR" => tr!("유로", "euros"),
        "JPY" => tr!("엔", "yen"),
        "CNY" => tr!("위안", "yuan"),
        "GBP" => tr!("파운드", "pounds"),
        "TWD" => tr!("대만 달러", "Taiwan dollars"),
        "DKK" => tr!("덴마크 크로네", "Danish kroner"),
        "SEK" => tr!("스웨덴 크로나", "Swedish kronor"),
        "CHF" => tr!("스위스 프랑", "Swiss francs"),
        "CAD" => tr!("캐나다 달러", "Canadian dollars"),
        "BRL" => tr!("브라질 헤알", "Brazilian reals"),
        "INR" => tr!("인도 루피", "Indian rupees"),
        "HKD" => tr!("홍콩 달러", "Hong Kong dollars"),
        "AUD" => tr!("호주 달러", "Australian dollars"),
        "MXN" => tr!("멕시코 페소", "Mexican pesos"),
        code => code,
    }
}

impl Statements {
    /// Turns what was reported in another currency into dollars, as the price is in those.
    /// One rate for everything, so that growth stays the one that the company tells. Only
    /// what an earlier price is measured against takes the rate of its time.
    pub fn into_dollars(mut self, code: &str, worth: &Worth) -> Self {
        let by = |rate: Decimal| {
            move |value: &mut Option<Decimal>| {
                *value = value
                    .and_then(|v| v.checked_mul(rate))
                    .map(|v| v.round_dp(2));
            }
        };
        let now = by(worth.now);
        let all = self.years.iter_mut().chain(&mut self.quarters);
        for f in all.chain([&mut self.latest]) {
            let Figures {
                period: _,
                revenue,
                operating_income,
                net_income,
                depreciation,
                ebitda,
                operating_cash_flow,
                capital_expenditure,
                free_cash_flow,
                gross_profit,
                research,
                interest,
                taxes,
                dividends,
                dividend_per_share,
                buybacks,
                equity,
                balance:
                    Balance {
                        assets,
                        liabilities,
                        current_assets,
                        current_liabilities,
                        debt,
                        cash,
                    },
                shares: _,
            } = f;
            for value in [
                revenue,
                operating_income,
                net_income,
                depreciation,
                ebitda,
                operating_cash_flow,
                capital_expenditure,
                free_cash_flow,
                gross_profit,
                research,
                interest,
                taxes,
                dividends,
                buybacks,
                equity,
                assets,
                liabilities,
                current_assets,
                current_liabilities,
                debt,
                cash,
            ] {
                now(value);
            }
            // Two places are too few for what is often only some cents.
            *dividend_per_share = dividend_per_share
                .and_then(|v| v.checked_mul(worth.now))
                .map(|v| v.round_dp(6));
        }
        for value in [
            &mut self.equity,
            &mut self.assets,
            &mut self.liabilities,
            &mut self.current_assets,
            &mut self.current_liabilities,
            &mut self.debt,
            &mut self.cash,
            &mut self.dividend_per_share,
        ] {
            now(value);
        }
        self.history.retain_mut(|basis| {
            let month = basis.end.with_day(1).unwrap_or(basis.end);
            let Some(rate) = worth.past.get(&month) else {
                return false;
            };
            let then = by(*rate);
            then(&mut basis.revenue);
            then(&mut basis.net_income);
            then(&mut basis.equity);
            then(&mut basis.net_debt);
            then(&mut basis.ebitda);
            then(&mut basis.dividends);
            true
        });
        let name = currency_name(code);
        // A yen or a rupee is worth too little to be told alone.
        let units = if worth.now < Decimal::new(5, 2) {
            100
        } else {
            1
        };
        let rate = (worth.now * Decimal::from(units)).round_dp(3).normalize();
        // `유로로`, `헤알로` and `엔으로`.
        let last = name.chars().next_back().map_or(0, u32::from);
        let particle = match last.checked_sub(0xac00).map(|at| at % 28) {
            None | Some(0 | 8) => "로",
            Some(_) => "으로",
        };
        self.notes.push(match is_english() {
            true => format!(
                "Amounts reported in {name} are converted at the current rate ({units} {code} = ${rate})."
            ),
            false => format!(
                "{name}{particle} 공시한 금액을 지금 환율({units}{name} = ${rate})로 바꿔 계산했습니다."
            ),
        });
        self
    }

    /// Counts receipts instead of the shares behind them. `None` if nobody tells how many
    /// shares one of them stands for.
    pub fn per_receipt(mut self, shares: Option<Decimal>) -> Self {
        if shares == Some(Decimal::ONE) {
            return self;
        }
        self.is_depositary = true;
        self.dividend_per_share = self
            .dividend_per_share
            .zip(shares)
            .and_then(|(each, shares)| each.checked_mul(shares));
        for f in self
            .years
            .iter_mut()
            .chain(&mut self.quarters)
            .chain([&mut self.latest])
        {
            f.dividend_per_share = f
                .dividend_per_share
                .zip(shares)
                .and_then(|(each, shares)| each.checked_mul(shares));
        }
        let all = self.years.iter_mut().chain(&mut self.quarters);
        let all = all.chain([&mut self.latest]).map(|f| &mut f.shares);
        let all = all.chain(self.history.iter_mut().map(|basis| &mut basis.shares));
        for count in all.chain([&mut self.shares]) {
            *count = divide(*count, shares);
        }
        match shares {
            Some(shares) => self.notes.push(trf!(
                "ADR 1주는 본주 {}주에 해당해 주식 수를 ADR 기준으로 바꿨습니다.",
                "Share counts are in ADRs, each of which stands for {} ordinary shares.",
                shares.normalize()
            )),
            None => {
                self.history.clear();
                self.notes.push(
                    tr!("ADR 1주가 본주 몇 주인지 확인하지 못해 시가총액과 PER 등은 계산하지 않았습니다.", "Market cap, P/E and the like are not calculated, as it is unknown how many ordinary shares one ADR stands for.")
                        .into(),
                );
            }
        }
        self
    }
}

pub const UNKNOWN_EBITDA: Phrase = phrase(
    "감가상각비를 공시에서 찾지 못해 EBITDA를 계산하지 않았습니다.",
    "EBITDA is not calculated, as no depreciation was found in the filings.",
);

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
pub fn shares(broker: Option<Decimal>, company: Option<Decimal>) -> Option<Decimal> {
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

/// What a share of today got in the last four quarters. The reports may be about one of before
/// a split.
pub fn dividend_now(s: &Statements, broker_shares: Option<Decimal>) -> Option<Decimal> {
    let paid = s.dividend_per_share?;
    let more = match s.is_depositary {
        true => None,
        false => divide(shares(broker_shares, s.shares), s.shares),
    };
    match more.filter(|more| *more > Decimal::new(14, 1)) {
        Some(more) => divide(Some(paid), Some(more)),
        None => Some(paid),
    }
}

/// Puts a price on the statements.
pub fn assess(
    s: &Statements,
    symbol: &Symbol,
    price: Decimal,
    broker_shares: Option<Decimal>,
) -> Fundamentals {
    let shares = match s.is_depositary {
        true => s.shares,
        false => shares(broker_shares, s.shares),
    };
    let market_cap = shares.and_then(|n| n.checked_mul(price));
    let latest = &s.latest;
    let enterprise_value = add(market_cap, subtract(s.debt, s.cash));
    let per = multiple(market_cap, latest.net_income);
    let dividend_yield = match dividend_now(s, broker_shares) {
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

/// Of a company that has told nothing.
#[cfg(test)]
pub fn empty() -> Statements {
    Statements {
        currency: Currency::Usd,
        latest: Figures::default(),
        years: Vec::new(),
        quarters: Vec::new(),
        history: Vec::new(),
        equity: None,
        assets: None,
        liabilities: None,
        current_assets: None,
        current_liabilities: None,
        debt: None,
        cash: None,
        dividend_per_share: None,
        splits: Vec::new(),
        shares: None,
        source: String::new(),
        as_of: None,
        notes: Vec::new(),
        is_behind: false,
        is_depositary: false,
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
            splits: Vec::new(),
            shares: Some(dec!(100)),
            source: String::new(),
            as_of: None,
            notes: Vec::new(),
            is_behind: false,
            is_depositary: false,
        }
    }

    fn at(s: &Statements, shares: Option<Decimal>) -> Fundamentals {
        assess(s, &Symbol::new("X"), dec!(30), shares)
    }

    #[test]
    fn figures_from_abroad_become_dollars_and_receipts() {
        let day = |text: &str| text.parse::<NaiveDate>().unwrap();
        let mut statements = company();
        let before = statements.clone();
        let basis = |end| Basis {
            end: day(end),
            revenue: None,
            net_income: Some(dec!(100)),
            equity: None,
            shares: Some(dec!(50)),
            net_debt: Some(dec!(40)),
            ebitda: Some(dec!(20)),
            dividends: Some(dec!(5)),
        };
        statements.history = [basis("2018-12-31"), basis("2025-12-31")].into();
        statements.shares = Some(dec!(1000));
        let worth = Worth {
            now: dec!(0.5),
            past: [(day("2025-12-01"), dec!(0.4))].into(),
        };
        let s = statements.into_dollars("EUR", &worth);
        let half = |v: Option<Decimal>| v.map(|v| (v / dec!(2)).round_dp(2));
        assert_eq!(s.latest.net_income, half(before.latest.net_income));
        assert_eq!(s.equity, half(before.equity));
        // The rate of 2018 isn't known.
        assert_eq!(s.history.len(), 1);
        assert_eq!(s.history[0].net_income, Some(dec!(40)));
        let then = (
            s.history[0].net_debt,
            s.history[0].ebitda,
            s.history[0].dividends,
        );
        assert_eq!(then, (Some(dec!(16)), Some(dec!(8)), Some(dec!(2))));
        assert!(s.notes.last().unwrap().contains("1유로 = $0.5"));

        let s = s.per_receipt(Some(dec!(5)));
        assert_eq!(s.shares, Some(dec!(200)));
        assert_eq!(s.history[0].shares, Some(dec!(10)));
        // The broker may count the shares behind them.
        let f = assess(&s, &Symbol::new("TSM"), dec!(10), Some(dec!(1000)));
        assert_eq!(f.market_cap, Some(dec!(2000)));
        let s = s.per_receipt(None);
        let f = assess(&s, &Symbol::new("TSM"), dec!(10), Some(dec!(1000)));
        assert_eq!((f.market_cap, f.per), (None, None));
        assert!(f.roe.is_some());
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
