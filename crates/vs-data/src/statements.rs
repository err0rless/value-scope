//! Financial statements in one shape, whoever published them, and the ratios from them.

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use vs_core::maths::{above_zero, add, growth, share, subtract};
use vs_core::{
    Balance, Basis, Currency, Figures, Fundamentals, Origin, Part, Phrase, Symbol, a_year_apart,
    is_english, phrase, tr, trf,
};

use crate::economy::Worth;
use crate::sec;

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
    /// By how much a Korean share of each year has been divided since then.
    pub splits: Vec<(i32, Decimal)>,
    /// Of all classes together, as far as the company says.
    pub shares: Option<Decimal>,
    pub source: String,
    pub as_of: Option<NaiveDate>,
    pub notes: Vec<String>,
    /// Something could not be read this time, such as a newer report.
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
        "EUR" => tr!("유로"),
        "JPY" => tr!("엔"),
        "CNY" => tr!("위안"),
        "GBP" => tr!("파운드"),
        "TWD" => tr!("대만 달러"),
        "DKK" => tr!("덴마크 크로네"),
        "SEK" => tr!("스웨덴 크로나"),
        "CHF" => tr!("스위스 프랑"),
        "CAD" => tr!("캐나다 달러"),
        "BRL" => tr!("브라질 헤알"),
        "INR" => tr!("인도 루피"),
        "HKD" => tr!("홍콩 달러"),
        "AUD" => tr!("호주 달러"),
        "MXN" => tr!("멕시코 페소"),
        code => code,
    }
}

/// So that nobody takes what is missing for something that the company doesn't tell.
pub const INCOMPLETE: Phrase =
    phrase!("일부 자료를 받지 못해 빠진 값이 있습니다. 잠시 뒤에 다시 받습니다.",);

impl Statements {
    fn periods(&mut self) -> impl Iterator<Item = &mut Figures> {
        let all = self.years.iter_mut().chain(&mut self.quarters);
        all.chain([&mut self.latest])
    }

    /// Something could not be had this time, but may be the next time.
    pub fn lack(&mut self) {
        if !std::mem::replace(&mut self.is_behind, true) {
            self.notes.push(INCOMPLETE.into());
        }
    }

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
        for f in self.periods() {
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
        ] {
            now(value);
        }
        let name = currency_name(code);
        if worth.is_behind {
            self.lack();
        } else if worth.past.is_empty() && !self.history.is_empty() {
            self.notes.push(trf!(
                "{name} 환율의 과거 자료가 없어 지난 PER과 PBR 등은 계산하지 않았습니다."
            ));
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
        self.recount(|n| share(n, shares), |each| times(each, shares));
        match shares {
            Some(shares) => self.notes.push(trf!(
                "ADR 1주는 본주 {}주에 해당해 주식 수를 ADR 기준으로 바꿨습니다.",
                shares.normalize()
            )),
            None => {
                self.history.clear();
                self.notes.push(UNKNOWN_RATIO.into());
            }
        }
        self
    }

    /// As if something else had been counted all the time.
    fn recount(
        &mut self,
        count: impl Fn(Option<Decimal>) -> Option<Decimal>,
        each: impl Fn(Option<Decimal>) -> Option<Decimal>,
    ) {
        for f in self.periods() {
            f.shares = count(f.shares);
            f.dividend_per_share = each(f.dividend_per_share);
        }
        for basis in &mut self.history {
            basis.shares = count(basis.shares);
        }
        self.shares = count(self.shares);
    }

    /// How many shares one of the last report has become since then. More of them without a
    /// split are new ones, which divide nothing.
    fn split_since(&self, broker: Option<Decimal>) -> Decimal {
        let now = above_zero(broker).filter(|_| !self.is_depositary);
        let by = above_zero(self.shares).zip(now);
        let by = by.and_then(|(then, now)| sec::split(then, now));
        by.unwrap_or_default().max(Decimal::ONE)
    }
}

// Notes that tell why something is missing. Who shows such a figure looks for them.
pub const UNKNOWN_EBITDA: Phrase =
    phrase!("감가상각비를 공시에서 찾지 못해 EBITDA를 계산하지 않았습니다.",);
pub const UNKNOWN_RATIO: Phrase =
    phrase!("ADR 1주가 본주 몇 주인지 확인하지 못해 시가총액과 PER 등은 계산하지 않았습니다.",);
pub const UNKNOWN_SHARES: Phrase = phrase!(
    "공시한 주식 수가 지금 주식 수보다 훨씬 많아 시가총액과 PER 등은 계산하지 않았습니다. 공시 뒤에 주식을 병합했을 수 있습니다.",
);
/// Of Berkshire Hathaway.
pub const TWO_CLASSES: Phrase = phrase!(
    "A주 1주를 B주 1,500주로 쳐서 두 종류의 주식을 합산합니다. 한쪽의 주식 수를 모르는 동안에는 시가총액과 PER 등을 계산하지 않습니다.",
);
pub const PREFERRED: Phrase = phrase!(
    "우선주라서 시가총액과 PER 등은 계산하지 않습니다. 회사 전체의 값은 보통주 종목에서 볼 수 있습니다.",
);
pub const NO_SALES: Phrase = phrase!(
    "매출액을 공시하지 않는 기업입니다. 은행·보험 등 금융업은 EBITDA와 EV가 큰 의미가 없습니다.",
);
pub const NO_OPERATING_INCOME: Phrase =
    phrase!("영업이익을 공시하지 않습니다. 은행과 보험사는 EBITDA를 쓰지 않는 것이 일반적입니다.",);

/// Fills in what follows from the other figures.
pub fn derive(figures: &mut Figures) {
    figures.ebitda = add(figures.operating_income, figures.depreciation);
    figures.free_cash_flow = subtract(figures.operating_cash_flow, figures.capital_expenditure);
}

fn times(a: Option<Decimal>, b: Option<Decimal>) -> Option<Decimal> {
    a?.checked_mul(b?)
}

fn multiple(a: Option<Decimal>, b: Option<Decimal>) -> Option<Decimal> {
    share(a, b).map(|v| v.round_dp(2))
}

/// Which number of shares stands for the whole company.
///
/// The broker knows the shares of one class, today. The company reports all classes, as of
/// its last report. So more at the broker means new ones or a split since then, and fewer
/// means that there are other classes. Far fewer may as well mean that several have been made
/// one since then, or that the company has made a slip, and then nobody knows.
pub fn shares(broker: Option<Decimal>, company: Option<Decimal>) -> Option<Decimal> {
    const MOST: Decimal = Decimal::from_parts(6, 0, 0, false, 0);
    match (above_zero(broker), above_zero(company)) {
        (Some(broker), Some(company)) => {
            let ratio = broker.checked_div(company)?;
            let is_same = ratio > Decimal::new(95, 2);
            let is_known = company <= broker.saturating_mul(MOST);
            is_known.then_some(if is_same { broker } else { company })
        }
        (one, other) => one.or(other),
    }
}

/// What a share of today got in the last four quarters. The reports may be about one of before
/// a split.
pub fn dividend_now(s: &Statements, broker_shares: Option<Decimal>) -> Option<Decimal> {
    let by = s.split_since(broker_shares);
    share(s.latest.dividend_per_share, Some(by))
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
    let mut s = s.clone();
    if shares.is_none() && s.shares.is_some() {
        s.notes.push(UNKNOWN_SHARES.into());
    }
    let by = Some(s.split_since(broker_shares));
    s.recount(|n| times(n, by), |each| share(each, by));
    let latest = &s.latest;
    let market_cap = times(shares, Some(price));
    let enterprise_value = add(market_cap, subtract(s.debt, s.cash));
    let per = multiple(market_cap, latest.net_income);
    let dividend_yield = match latest.dividend_per_share {
        Some(paid) => share(Some(paid), Some(price)),
        None => share(latest.dividends, market_cap),
    };
    let yearly = |part: Part| {
        let [before, last] = a_year_apart(&s.years)?;
        growth(part(before), part(last))
    };
    // Earnings that fall, or grow from nothing, make it meaningless.
    let peg = yearly(|f| f.net_income).and_then(|g| multiple(per, Some(g * Decimal::ONE_HUNDRED)));
    Fundamentals {
        symbol: symbol.clone(),
        currency: s.currency,
        price,
        market_cap: market_cap.map(|v| v.round()),
        equity: s.equity,
        assets: s.assets,
        liabilities: s.liabilities,
        current_assets: s.current_assets,
        current_liabilities: s.current_liabilities,
        debt: s.debt,
        cash: s.cash,
        eps: share(latest.net_income, shares),
        bps: share(s.equity, shares),
        per,
        pbr: multiple(market_cap, s.equity),
        psr: multiple(market_cap, latest.revenue),
        enterprise_value: enterprise_value.map(|v| v.round()),
        ev_ebitda: multiple(enterprise_value, latest.ebitda),
        peg,
        roe: share(latest.net_income, s.equity),
        roa: share(latest.net_income, s.assets),
        operating_margin: latest.margin(|f| f.operating_income),
        net_margin: latest.margin(|f| f.net_income),
        debt_ratio: share(s.liabilities, s.equity),
        current_ratio: share(s.current_assets, s.current_liabilities),
        dividend_yield,
        revenue_growth: yearly(|f| f.revenue),
        source: s.source,
        as_of: s.as_of,
        origin: Origin::Live,
        notes: s.notes,
        history: s.history,
        quarters: s.quarters,
        years: s.years,
        latest: s.latest,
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
            latest,
            equity: Some(dec!(600)),
            assets: Some(dec!(1500)),
            liabilities: Some(dec!(900)),
            debt: Some(dec!(300)),
            cash: Some(dec!(100)),
            shares: Some(dec!(100)),
            ..empty()
        }
    }

    fn at(s: &Statements, shares: Option<Decimal>) -> Fundamentals {
        assess(s, &Symbol::new("X"), dec!(30), shares)
    }

    fn basis(end: &str) -> Basis {
        Basis {
            end: end.parse().unwrap(),
            revenue: None,
            net_income: Some(dec!(100)),
            equity: None,
            shares: Some(dec!(50)),
            net_debt: Some(dec!(40)),
            ebitda: Some(dec!(20)),
            dividends: Some(dec!(5)),
        }
    }

    #[test]
    fn figures_from_abroad_become_dollars_and_receipts() {
        let mut statements = company();
        let before = statements.clone();
        statements.history = [basis("2018-12-31"), basis("2025-12-31")].into();
        statements.shares = Some(dec!(1000));
        let worth = Worth {
            now: dec!(0.5),
            past: [("2025-12-01".parse().unwrap(), dec!(0.4))].into(),
            is_behind: false,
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

    #[test]
    fn a_split_since_the_report_divides_what_a_share_got() {
        let told = Figures {
            shares: Some(dec!(100)),
            dividend_per_share: Some(dec!(3)),
            ..Figures::default()
        };
        let mut s = company();
        s.latest.dividend_per_share = Some(dec!(3));
        (s.years, s.quarters) = (vec![told.clone()], vec![told]);
        s.history = vec![basis("2025-12-31")];
        let f = at(&s, Some(dec!(1000)));
        assert_eq!(f.latest.dividend_per_share, Some(dec!(0.3)));
        for told in [&f.years[0], &f.quarters[0]] {
            let now = (told.shares, told.dividend_per_share);
            assert_eq!(now, (Some(dec!(1000)), Some(dec!(0.3))));
        }
        assert_eq!(f.history[0].shares, Some(dec!(500)));
        assert_eq!(f.dividend_yield, Some(dec!(0.01)));
        // New shares for a takeover leave what each one gets as it was.
        let f = at(&s, Some(dec!(167)));
        assert_eq!(f.market_cap, Some(dec!(5010)));
        assert_eq!(f.years[0].shares, Some(dec!(100)));
        assert_eq!(f.dividend_yield, Some(dec!(0.1)));
    }

    #[test]
    fn far_fewer_shares_than_reported_leave_the_value_unknown() {
        let f = at(&company(), Some(dec!(10)));
        assert_eq!((f.market_cap, f.per, f.eps), (None, None, None));
        assert!(f.notes.iter().any(|note| note.contains("병합")));
        assert_eq!(f.roe, Some(dec!(0.25)));
    }

    #[test]
    fn growth_needs_two_years_that_follow_each_other() {
        let year = |period: &str, value| Figures {
            period: period.into(),
            revenue: Some(value),
            net_income: Some(value),
            ..Figures::default()
        };
        let mut s = company();
        s.years = vec![year("2024.12", dec!(100)), year("2025.12", dec!(125))];
        let f = at(&s, None);
        // 20 / 25
        assert_eq!(
            (f.revenue_growth, f.peg),
            (Some(dec!(0.25)), Some(dec!(0.8)))
        );
        s.years[0].period = "2023.12".into();
        let f = at(&s, None);
        assert_eq!((f.revenue_growth, f.peg), (None, None));
    }

    #[test]
    fn small_and_negative_amounts_are_not_misread() {
        let f = at(&company(), Some(dec!(40_000)));
        assert_eq!(f.eps, Some(dec!(0.00375)));
        let mut s = company();
        (s.latest.revenue, s.latest.net_income) = (Some(dec!(-20)), Some(dec!(-50)));
        assert_eq!(at(&s, None).net_margin, None);
    }

    #[test]
    fn why_there_are_no_rates_of_the_past_is_told() {
        let of = |is_behind| {
            let mut s = company();
            s.history = vec![basis("2025-12-31")];
            let worth = Worth {
                now: dec!(0.03),
                past: Default::default(),
                is_behind,
            };
            s.into_dollars("TWD", &worth)
        };
        let (none, later) = (of(false), of(true));
        assert!(none.history.is_empty() && !none.is_behind);
        assert!(none.notes[0].starts_with("대만 달러 환율의 과거 자료가 없어"));
        assert!(later.history.is_empty() && later.is_behind);
        assert_eq!(later.notes[0], INCOMPLETE.get());
    }
}
