//! What the figures of a company are: how they are called, what they are right now and what
//! they mean.

use vs_core::maths::growth;
use vs_core::{
    Basis, Currency, Decimal, Figures, Fundamentals, Part, Phrase, a_year_apart, is_english,
    phrase, tr, trf,
};
use vs_data::statements::{
    INCOMPLETE, NO_OPERATING_INCOME, NO_SALES, PREFERRED, TWO_CLASSES, UNKNOWN_EBITDA,
    UNKNOWN_RATIO, UNKNOWN_SHARES,
};

use crate::format;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Per,
    Pbr,
    Psr,
    EvEbitda,
    Peg,
    CashYield,
    GrossMargin,
    OperatingMargin,
    NetMargin,
    CashMargin,
    Roe,
    Roa,
    Roic,
    DebtRatio,
    CurrentRatio,
    NetDebt,
    InterestCover,
    Dividend,
    Payout,
    Buyback,
    ShareholderYield,
    ShareChange,
    MarketCap,
    EnterpriseValue,
    Ebitda,
    CashFlow,
    Eps,
    Bps,
}

use Kind::*;

/// Those that are known for every day of the past.
pub const MULTIPLES: [Kind; 4] = [Per, Pbr, EvEbitda, Dividend];

/// The others that say how high the market values the company.
pub const PRICE: &[Kind] = &[Psr, Peg, CashYield];
/// What it earns with what it sells and with what it has.
pub const EARNINGS: &[Kind] = &[
    GrossMargin,
    OperatingMargin,
    NetMargin,
    CashMargin,
    Roe,
    Roa,
    Roic,
];
pub const HEALTH: &[Kind] = &[DebtRatio, CurrentRatio, NetDebt, InterestCover];
pub const OWNERS: &[Kind] = &[Payout, Buyback, ShareholderYield, ShareChange];
pub const SIZE: &[Kind] = &[MarketCap, EnterpriseValue, Ebitda, CashFlow, Eps, Bps];

pub enum Value {
    Known(Decimal),
    /// A word that says more than a number could, and why there is none.
    Word(&'static str, String),
    Unknown,
}

/// Something that a figure is made from.
type Source = (&'static str, Option<Decimal>);

/// What a figure is, how it is computed and how to read it.
pub struct About {
    pub what: &'static str,
    /// The formula with the numbers of this company.
    pub from: String,
    pub how: &'static str,
    /// What the formula needs.
    sources: Vec<Source>,
}

fn is_negative(v: Option<Decimal>) -> bool {
    v.is_some_and(|v| v < Decimal::ZERO)
}

/// `최근 4분기`, or the last business year if nothing newer can be added up. In English it is a
/// part of a sentence: `last 4 quarters`, `FY2025`.
fn time(period: &str) -> String {
    match period.split_once('.') {
        Some((year, _)) => trf!("{year}년" as fiscal),
        None if is_english() => with_first(period, char::to_ascii_lowercase),
        None => period.into(),
    }
}

/// `in the last 4 quarters`, `in FY2025`.
fn within(time: &str) -> String {
    match time.starts_with("FY") {
        true => format!("in {time}"),
        false => format!("in the {time}"),
    }
}

fn with_first(text: &str, change: fn(&char) -> char) -> String {
    let mut all = text.chars();
    let first = all.next().iter().map(change).collect::<String>();
    first + all.as_str()
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Per => tr!("PER"),
            Pbr => tr!("PBR"),
            Psr => tr!("PSR"),
            EvEbitda => "EV/EBITDA",
            Peg => "PEG",
            CashYield => tr!("FCF 수익률"),
            GrossMargin => tr!("매출총이익률"),
            OperatingMargin => tr!("영업이익률"),
            NetMargin => tr!("순이익률"),
            CashMargin => tr!("FCF 마진"),
            Roe => "ROE",
            Roa => "ROA",
            Roic => "ROIC",
            DebtRatio => tr!("부채비율"),
            CurrentRatio => tr!("유동비율"),
            NetDebt => tr!("순차입금/EBITDA"),
            InterestCover => tr!("이자보상배율"),
            Dividend => tr!("배당수익률"),
            Payout => tr!("배당성향"),
            Buyback => tr!("자사주 매입 수익률"),
            ShareholderYield => tr!("주주환원 수익률"),
            ShareChange => tr!("주식 수 변화"),
            MarketCap => tr!("시가총액"),
            EnterpriseValue => tr!("기업가치(EV)"),
            Ebitda => "EBITDA",
            CashFlow => tr!("잉여현금흐름(FCF)"),
            Eps => "EPS",
            Bps => "BPS",
        }
    }

    pub fn value(self, f: &Fundamentals) -> Value {
        let latest = &f.latest;
        let time = time(&latest.period);
        let loss = |is_loss: bool, what: Phrase| {
            let why = match is_english() {
                true => format!(
                    "Not calculated, because {what} was below zero {}.",
                    within(&time)
                ),
                false => {
                    let subject = format::particle(&what, "이", "가");
                    format!("{time} {what}{subject} 0보다 작아서 계산하지 않습니다.")
                }
            };
            is_loss.then_some(Value::Word(tr!("적자"), why))
        };
        let net_loss = || loss(f.is_loss(), phrase!("순이익" as inline));
        let no_ebitda = || loss(is_negative(latest.ebitda), phrase!("EBITDA"));
        let no_equity = || {
            let why = tr!("주주의 몫인 자본이 남지 않아 계산하지 않습니다.");
            let is_gone = f.equity.is_some_and(|v| v <= Decimal::ZERO);
            is_gone.then(|| Value::Word(tr!("자본잠식"), why.into()))
        };
        let (value, word) = match self {
            Per => (f.per, net_loss()),
            Pbr => (f.pbr, no_equity()),
            Psr => (f.psr, None),
            EvEbitda => (f.ev_ebitda, no_ebitda()),
            Peg => (f.peg, net_loss()),
            CashYield => (f.cash_yield(), None),
            GrossMargin => (latest.margin(|f| f.gross_profit), None),
            OperatingMargin => (f.operating_margin, None),
            NetMargin => (f.net_margin, None),
            CashMargin => (latest.margin(|f| f.free_cash_flow), None),
            Roe => (f.roe, no_equity()),
            Roa => (f.roa, None),
            Roic => (f.roic(), None),
            DebtRatio => (f.debt_ratio, no_equity()),
            CurrentRatio => (f.current_ratio, None),
            // More cash than debt is no multiple of anything.
            NetDebt if is_negative(f.net_debt()) => (None, Some(net_cash(f))),
            NetDebt => (f.net_debt_to_ebitda(), no_ebitda()),
            InterestCover => match loss(
                is_negative(latest.operating_income),
                phrase!("영업이익" as inline),
            ) {
                Some(word) => (None, Some(word)),
                None => (f.interest_cover(), no_interest(f)),
            },
            Dividend => (f.dividend_yield, None),
            Payout => (f.payout(), net_loss()),
            Buyback => (f.buyback_yield(), None),
            ShareholderYield => (f.shareholder_yield(), None),
            ShareChange => (f.share_change(), None),
            MarketCap => (f.market_cap, None),
            EnterpriseValue => (f.enterprise_value, None),
            Ebitda => (latest.ebitda, None),
            CashFlow => (latest.free_cash_flow, None),
            Eps => (f.eps, None),
            Bps => (f.bps, None),
        };
        match (value, word) {
            (Some(value), _) => Value::Known(value),
            (None, Some(word)) => word,
            (None, None) => Value::Unknown,
        }
    }

    pub fn text(self, currency: Currency, value: Decimal) -> String {
        match self {
            // Nothing at all is no small amount.
            _ if self.is_percent() && value.is_zero() => "0%".into(),
            Per | Pbr | Psr | EvEbitda | NetDebt | InterestCover => format::times(value),
            Peg => format::number(value, 2),
            ShareChange => format::signed_percent(value),
            CashYield | Dividend | Buyback | ShareholderYield => format::percent_fine(value),
            GrossMargin | OperatingMargin | NetMargin | CashMargin | Roe | Roa | Roic
            | DebtRatio | CurrentRatio | Payout => format::percent(value),
            MarketCap | EnterpriseValue | Ebitda | CashFlow => format::amount(currency, value),
            Eps | Bps => format::money(currency, value),
        }
    }

    /// What one of it is in a picture, where a share is told in percent.
    pub fn unit(self) -> f64 {
        if self.is_percent() { 100.0 } else { 1.0 }
    }

    pub fn is_percent(self) -> bool {
        self.scale().is_some()
            && !matches!(
                self,
                Per | Pbr | Psr | EvEbitda | Peg | NetDebt | InterestCover
            )
    }

    /// The ends of a scale that is the same for all stocks. Sums have none.
    pub fn scale(self) -> Option<[i64; 2]> {
        Some(match self {
            Per => [0, 40],
            Pbr | Psr => [0, 10],
            EvEbitda => [0, 30],
            Peg => [0, 3],
            NetDebt => [0, 6],
            InterestCover => [0, 20],
            // In percent.
            CashYield => [0, 10],
            GrossMargin | Payout => [0, 100],
            OperatingMargin | NetMargin | CashMargin | Roe | Roic => [0, 40],
            Roa => [0, 20],
            DebtRatio | CurrentRatio => [0, 300],
            Dividend | Buyback | ShareholderYield => [0, 8],
            ShareChange => [-10, 10],
            MarketCap | EnterpriseValue | Ebitda | CashFlow | Eps | Bps => return None,
        })
    }

    /// What it was in each business year, and what it is now at the end. Only for what every
    /// year tells by itself.
    pub fn years(self, f: &Fundamentals) -> Vec<(String, Option<Decimal>)> {
        let of: fn(&Figures) -> Option<Decimal> = match self {
            GrossMargin => |f| f.margin(|f| f.gross_profit),
            OperatingMargin => |f| f.margin(|f| f.operating_income),
            NetMargin => |f| f.margin(|f| f.net_income),
            CashMargin => |f| f.margin(|f| f.free_cash_flow),
            Roe => Figures::roe,
            _ => return Vec::new(),
        };
        let year = |year: &Figures| {
            let name = year.period.split('.').next().unwrap_or_default();
            (name.to_owned(), of(year))
        };
        let mut all: Vec<_> = f.years.iter().map(year).collect();
        if all.iter().filter(|(_, value)| value.is_some()).count() < 2 {
            return Vec::new();
        }
        if !f.is_year_over() {
            let now = match self.value(f) {
                Value::Known(now) => Some(now),
                Value::Word(..) | Value::Unknown => None,
            };
            all.push((tr!("최근").into(), now));
        }
        all
    }

    pub fn about(self, f: &Fundamentals) -> About {
        let sum = |value: Option<Decimal>| {
            value.map_or(tr!("알 수 없음" as inline).into(), |v| {
                format::amount(f.currency, v)
            })
        };
        let say = |(name, value): Source| format!("{name} {}", sum(value));
        let price = format::money(f.currency, f.price);
        let latest = &f.latest;
        let time = time(&latest.period);

        let cap: Source = (cap_name(), f.market_cap);
        let revenue: Source = (tr!("매출" as inline), latest.revenue);
        let gross: Source = (tr!("매출총이익" as inline), latest.gross_profit);
        let operating: Source = (tr!("영업이익" as inline), latest.operating_income);
        let income: Source = (tr!("순이익" as inline), latest.net_income);
        let depreciation: Source = (tr!("감가상각비" as inline), latest.depreciation);
        let ebitda: Source = ("EBITDA", latest.ebitda);
        let cash_flow: Source = (tr!("잉여현금흐름" as inline), latest.free_cash_flow);
        let equity: Source = (tr!("자본" as inline), f.equity);
        let debt: Source = (tr!("차입금" as inline), f.debt);
        let cash: Source = (tr!("현금" as inline), f.cash);

        let (what, from, how, sources): (_, _, _, Vec<Source>) = match self {
            Per => (
                tr!("주가가 한 해 순이익의 몇 배인지 나타냅니다."),
                trf!("{} ÷ {time} {}", say(cap), say(income)),
                tr!(
                    "이익이 지금 그대로라면 그만큼의 햇수를 벌어야 시가총액과 같아집니다. 업종마다 보통 수준이 다릅니다."
                ),
                vec![cap, income],
            ),
            Pbr => (
                tr!("주가가 회사 순자산의 몇 배인지 나타냅니다."),
                format!("{} ÷ {}", say(cap), say(equity)),
                tr!("1배면 시가총액과 장부에 적힌 순자산이 같습니다."),
                vec![cap, equity],
            ),
            Psr => (
                tr!("주가가 한 해 매출의 몇 배인지 나타냅니다."),
                trf!("{} ÷ {time} {}", say(cap), say(revenue)),
                tr!("이익이 아직 적거나 없는 회사를 견줄 때 씁니다."),
                vec![cap, revenue],
            ),
            EvEbitda => (
                tr!("빚까지 더한 회사 값이 EBITDA의 몇 배인지 나타냅니다."),
                trf!(
                    "기업가치 {} ÷ {time} {}",
                    sum(f.enterprise_value),
                    say(ebitda)
                ),
                tr!("빚이나 감가상각 방식이 다른 회사끼리 견주기 좋습니다."),
                vec![cap, debt, cash, ebitda],
            ),
            Peg => (
                tr!("PER를 순이익이 늘어난 속도와 견준 값입니다."),
                tr!("PER ÷ 지난 사업연도 순이익 증가율(%)").into(),
                tr!("순이익이 줄었거나 직전 해가 적자이면 계산하지 않습니다."),
                vec![cap, income],
            ),
            CashYield => (
                tr!("지금 시가총액에 견준 한 해 잉여현금흐름(FCF)의 비율입니다."),
                trf!("{time} {} ÷ {}", say(cash_flow), say(cap)),
                tr!(
                    "영업으로 번 현금에서 설비투자를 뺀 돈으로 계산합니다. 투자가 몰린 해에는 낮거나 0보다 작습니다."
                ),
                vec![cash_flow, cap],
            ),
            GrossMargin => (
                tr!("매출에서 제품을 만들거나 사 온 비용만 뺀 이익의 비율입니다."),
                trf!("{time} {} ÷ {}", say(gross), say(revenue)),
                tr!(
                    "연구개발비와 판매비, 관리비는 아직 빼지 않았습니다. 이 이익을 따로 공시하지 않는 회사도 있습니다."
                ),
                vec![gross, revenue],
            ),
            OperatingMargin => (
                tr!("매출에서 본업으로 남긴 이익의 비율입니다."),
                trf!("{time} {} ÷ {}", say(operating), say(revenue)),
                tr!("100원어치를 팔아 몇 원을 남겼는지와 같습니다."),
                vec![operating, revenue],
            ),
            NetMargin => (
                tr!("모든 비용과 세금을 뺀 뒤 매출에서 남은 비율입니다."),
                trf!("{time} {} ÷ {}", say(income), say(revenue)),
                tr!("자산을 판 돈처럼 한 번뿐인 이익도 들어갑니다."),
                vec![income, revenue],
            ),
            CashMargin => (
                tr!("매출에서 잉여현금흐름(FCF)으로 남은 비율입니다."),
                trf!("{time} {} ÷ {}", say(cash_flow), say(revenue)),
                tr!(
                    "장부의 이익이 아니라 실제로 남은 현금을 봅니다. 설비투자가 몰린 해에는 낮아집니다."
                ),
                vec![cash_flow, revenue],
            ),
            Roe => (
                tr!("주주의 몫인 자본으로 한 해에 얼마를 벌었는지 나타냅니다."),
                trf!("{time} {} ÷ {}", say(income), say(equity)),
                tr!("빚이 많아 자본이 작으면 높게 나올 수 있습니다."),
                vec![income, equity],
            ),
            Roa => {
                let assets = (tr!("자산" as inline), f.assets);
                (
                    tr!("빚으로 산 것까지 포함한 모든 자산으로 얼마를 벌었는지 나타냅니다."),
                    trf!("{time} {} ÷ {}", say(income), say(assets)),
                    tr!("공장처럼 자산이 많이 드는 업종은 낮은 편입니다."),
                    vec![income, assets],
                )
            }
            Roic => {
                let taxes = (tr!("법인세" as inline), latest.taxes);
                (
                    tr!(
                        "주주와 채권자가 넣은 돈으로 본업이 세금을 내고 얼마를 벌었는지 나타냅니다."
                    ),
                    trf!(
                        "{time} ({} − {}) ÷ ({} + {} − {})",
                        say(operating),
                        say(taxes),
                        say(equity),
                        say(debt),
                        say(cash)
                    ),
                    tr!(
                        "ROE와 달리 빚이 많다고 높아지지 않습니다. 현금에는 단기금융상품도 들어갑니다."
                    ),
                    vec![operating, taxes, equity, debt, cash],
                )
            }
            DebtRatio => {
                let liabilities = (tr!("부채" as inline), f.liabilities);
                (
                    tr!("자본에 견준 부채의 크기입니다."),
                    format!("{} ÷ {}", say(liabilities), say(equity)),
                    tr!("100%면 남의 돈과 자기 돈이 같습니다. 은행이나 보험은 원래 높습니다."),
                    vec![liabilities, equity],
                )
            }
            CurrentRatio => {
                let assets = (tr!("유동자산" as inline), f.current_assets);
                let liabilities = (tr!("유동부채" as inline), f.current_liabilities);
                (
                    tr!("1년 안에 갚을 빚에 견준, 1년 안에 현금이 될 자산의 비율입니다."),
                    format!("{} ÷ {}", say(assets), say(liabilities)),
                    tr!("100%보다 낮으면 1년 안에 갚을 돈이 더 많습니다."),
                    vec![assets, liabilities],
                )
            }
            NetDebt => (
                tr!("현금으로 갚고 남는 빚이 EBITDA의 몇 배인지 나타냅니다."),
                trf!("({} − {}) ÷ {time} {}", say(debt), say(cash), say(ebitda)),
                tr!(
                    "EBITDA를 모두 빚 갚는 데 쓴다면 걸리는 햇수와 같습니다. 현금에는 단기금융상품도 들어갑니다."
                ),
                vec![debt, cash, ebitda],
            ),
            InterestCover => {
                let interest = (tr!("이자비용" as inline), latest.interest);
                (
                    tr!("본업으로 번 이익이 이자의 몇 배인지 나타냅니다."),
                    trf!("{time} {} ÷ {}", say(operating), say(interest)),
                    tr!("1배보다 작으면 본업의 이익만으로는 이자를 다 낼 수 없습니다."),
                    vec![operating, interest],
                )
            }
            Dividend => (
                tr!("지금 주가에 견준 한 해 배당의 비율입니다."),
                trf!("한 해 배당 ÷ 주가 {price}"),
                tr!("지난 배당으로 계산하며, 앞으로도 그만큼 준다는 뜻은 아닙니다."),
                vec![(tr!("배당" as inline), latest.dividends), cap],
            ),
            Payout => {
                let dividends = (tr!("배당" as inline), latest.dividends);
                (
                    tr!("순이익 가운데 배당으로 준 비율입니다."),
                    trf!("{time} {} ÷ {}", say(dividends), say(income)),
                    tr!("100%를 넘으면 그 기간에 번 돈보다 많이 나눠 준 것입니다."),
                    vec![dividends, income],
                )
            }
            Buyback => {
                let buybacks = (tr!("자사주 매입" as inline), latest.buybacks);
                (
                    tr!("지금 시가총액에 견준, 한 해 동안 사들인 자기 주식의 비율입니다."),
                    trf!("{time} {} ÷ {}", say(buybacks), say(cap)),
                    tr!("임직원에게 준 새 주식이 있으면 사들인 만큼 주식 수가 줄지는 않습니다."),
                    vec![buybacks, cap],
                )
            }
            ShareholderYield => {
                let dividends = (tr!("배당" as inline), latest.dividends);
                let buybacks = (tr!("자사주 매입" as inline), latest.buybacks);
                (
                    tr!("지금 시가총액에 견준, 한 해 배당과 자사주 매입의 비율입니다."),
                    trf!(
                        "{time} ({} + {}) ÷ {}",
                        say(dividends),
                        say(buybacks),
                        say(cap)
                    ),
                    tr!("순이익에 견준 총주주환원율과는 다른 값입니다."),
                    vec![dividends, buybacks, cap],
                )
            }
            ShareChange => (
                tr!("발행 주식 수가 1년 전보다 얼마나 늘거나 줄었는지 나타냅니다."),
                shares_of(f),
                tr!("줄면 한 주의 몫이 커지고, 늘면 작아집니다. 액면분할은 빼고 견줍니다."),
                Vec::new(),
            ),
            MarketCap => (
                tr!("모든 주식을 지금 주가로 친 값입니다."),
                trf!("주가 {price} × 발행 주식 수"),
                tr!("회사의 크기를 견줄 때 씁니다."),
                vec![cap],
            ),
            EnterpriseValue => (
                tr!(
                    "회사를 통째로 산다고 할 때의 값입니다. 빚은 떠안고 현금은 얻으니 시가총액과 다릅니다."
                ),
                format!("{} + {} − {}", say(cap), say(debt), say(cash)),
                tr!(
                    "현금이 빚보다 많으면 시가총액보다 작습니다. 현금에는 단기금융상품도 들어갑니다."
                ),
                vec![cap, debt, cash],
            ),
            Ebitda => (
                tr!("이자, 세금, 감가상각비를 빼기 전의 영업 이익입니다."),
                trf!("{time} {} + {}", say(operating), say(depreciation)),
                tr!("본업이 현금을 얼마나 버는지 어림잡을 때 씁니다."),
                vec![operating, depreciation],
            ),
            CashFlow => {
                let inflow = (
                    tr!("영업활동 현금흐름" as inline),
                    latest.operating_cash_flow,
                );
                let invested = (tr!("설비투자" as inline), latest.capital_expenditure);
                (
                    tr!("영업으로 번 현금에서 설비투자를 빼고 남은 돈입니다."),
                    trf!("{time} {} − {}", say(inflow), say(invested)),
                    tr!("배당을 주거나 자사주를 사고, 빚을 갚는 데 쓸 수 있는 돈입니다."),
                    vec![inflow, invested],
                )
            }
            Eps => (
                tr!("주식 한 주가 벌어들인 순이익입니다."),
                trf!("{time} {} ÷ 발행 주식 수", say(income)),
                tr!("주가를 이 값으로 나누면 PER입니다."),
                vec![income, cap],
            ),
            Bps => (
                tr!("주식 한 주에 해당하는 순자산입니다."),
                trf!("{} ÷ 발행 주식 수", say(equity)),
                tr!("주가를 이 값으로 나누면 PBR입니다."),
                vec![equity, cap],
            ),
        };
        About {
            what,
            from: match is_english() {
                true => with_first(&from, char::to_ascii_uppercase),
                false => from,
            },
            how,
            sources,
        }
    }

    /// Why there is no value: what its formula lacks, or what the notes tell about that.
    pub fn why_unknown(self, f: &Fundamentals) -> String {
        /// The others tell how something was computed, which is no reason.
        const REASONS: [Phrase; 7] = [
            UNKNOWN_EBITDA,
            NO_OPERATING_INCOME,
            NO_SALES,
            UNKNOWN_RATIO,
            UNKNOWN_SHARES,
            TWO_CLASSES,
            PREFERRED,
        ];
        let sources = self.about(f).sources.into_iter();
        let missing = sources.filter(|(_, value)| value.is_none());
        let missing: Vec<&str> = missing.map(|(name, _)| name).collect();
        let is_told = |reason: &&str| {
            let names = |name: &&str| reason.to_lowercase().contains(&name.to_lowercase());
            f.notes.iter().any(|note| note == reason) && missing.iter().any(names)
        };
        let told: Vec<&str> = REASONS.iter().map(|r| r.get()).filter(is_told).collect();
        if !told.is_empty() {
            return told.join(" ");
        }
        match missing.as_slice() {
            // It isn't published, but made from the price.
            all if all.contains(&cap_name()) => {
                tr!("발행 주식 수를 알 수 없어 계산하지 못했습니다.").into()
            }
            // The company may well have told it.
            [_, ..] if f.notes.iter().any(|note| *note == *INCOMPLETE) => INCOMPLETE.into(),
            [_, ..] if is_english() => {
                let all = missing.join(", ");
                format!("Can't be calculated. Not found in the filings: {all}.")
            }
            [.., last] => {
                let object = format::particle(last, "을", "를");
                let all = missing.join(", ");
                format!("{all}{object} 공시에서 찾지 못해 계산하지 못했습니다.")
            }
            [] if self == Peg => {
                tr!("지난 사업연도의 순이익이 그 앞 해의 흑자보다 늘었을 때만 계산합니다.").into()
            }
            [] if self == ShareChange => {
                tr!("1년 전의 발행 주식 수를 알 수 없어 계산하지 못했습니다.").into()
            }
            // All of it is known, so only the division can fail.
            [] => tr!("나누는 값이 0보다 크지 않아 계산하지 않습니다.").into(),
        }
    }
}

/// As a part of a formula.
fn cap_name() -> &'static str {
    tr!("시가총액" as inline)
}

fn net_cash(f: &Fundamentals) -> Value {
    let more = f.net_debt().unwrap_or_default().abs();
    let more = format::amount(f.currency, more);
    Value::Word(tr!("순현금"), trf!("현금이 차입금보다 {more} 많습니다."))
}

fn no_interest(f: &Fundamentals) -> Option<Value> {
    let time = time(&f.latest.period);
    let is_none = f.latest.interest.is_some_and(|v| v.is_zero());
    is_none.then(|| {
        Value::Word(
            tr!("이자 없음"),
            match is_english() {
                true => format!("No interest was paid {}.", within(&time)),
                false => format!("{time}에 낸 이자가 없습니다."),
            },
        )
    })
}

/// The numbers of shares that are compared, in the same way as the change between them.
fn shares_of(f: &Fundamentals) -> String {
    let count = |basis: &Basis| {
        let count = basis.shares.map(|v| trf!("{}주", format::count(v)));
        let when = basis.end.format("%Y.%m").to_string();
        format!(
            "{} {}",
            format::period_name(&when),
            count.unwrap_or(tr!("알 수 없음" as inline).into())
        )
    };
    let pair = f.history.last().and_then(|last| {
        let days = |basis: &&Basis| ((last.end - basis.end).num_days() - 365).abs() <= 20;
        Some((f.history.iter().find(days)?, last))
    });
    match pair {
        Some((before, last)) => format!("{} → {}", count(before), count(last)),
        None => tr!("1년 전과 지금의 발행 주식 수").into(),
    }
}

/// What a company sells or earns, and how that grows.
#[derive(Clone, Copy)]
pub struct Growth {
    pub name: Phrase,
    part: Part,
}

pub const GROWTH: [Growth; 3] = [
    Growth {
        name: phrase!("매출"),
        part: |f| f.revenue,
    },
    Growth {
        name: phrase!("영업이익"),
        part: |f| f.operating_income,
    },
    Growth {
        name: phrase!("순이익"),
        part: |f| f.net_income,
    },
];

/// From one period to a later one.
pub struct Step {
    /// What was compared, such as `2025.09 → 2026.09`.
    pub time: String,
    pub before: Option<Decimal>,
    pub now: Option<Decimal>,
    /// The rate of each year, if there are several.
    rate: Option<Decimal>,
    /// Whether a loss in both has gone on all the time, as far as there are others between them.
    has_lasted: bool,
}

impl Step {
    fn of([before, now]: [&Figures; 2], part: Part) -> Self {
        let (from, to) = (part(before), part(now));
        let name = |figures: &Figures| format::period_name(&figures.period).into_owned();
        Self {
            time: format!("{} → {}", name(before), name(now)),
            before: from,
            now: to,
            rate: growth(from, to),
            has_lasted: true,
        }
    }

    /// A rate says nothing where a profit turns into a loss or the other way around.
    pub fn text(&self) -> Option<String> {
        let is_loss = |v: Decimal| v < Decimal::ZERO;
        let word = match (is_loss(self.before?), is_loss(self.now?)) {
            (true, true) if !self.has_lasted => return None,
            (true, true) => Some(tr!("적자 지속")),
            (true, false) => Some(tr!("흑자 전환")),
            (false, true) => Some(tr!("적자 전환")),
            (false, false) => None,
        };
        match word {
            Some(word) => Some(word.into()),
            None => self.rate.map(format::growth),
        }
    }
}

impl Growth {
    /// The last quarter against the same one of the year before.
    pub fn quarter(self, f: &Fundamentals) -> Option<Step> {
        Some(Step::of(a_year_apart(&f.quarters)?, self.part))
    }

    /// The last business year against the one before.
    pub fn year(self, f: &Fundamentals) -> Option<Step> {
        Some(Step::of(a_year_apart(&f.years)?, self.part))
    }

    /// A year on average over all business years that can be compared, and how many that are.
    pub fn years(self, f: &Fundamentals) -> Option<(Step, i32)> {
        let (ends, years) = f.years_apart()?;
        let mut step = Step::of(ends, self.part);
        step.rate = f.yearly_growth(self.part).map(|(rate, _)| rate);
        let is_loss = |year: &&Figures| (self.part)(year).is_some_and(|v| v < Decimal::ZERO);
        let losses = f.years.iter().rev().take_while(is_loss).count();
        step.has_lasted = losses as i32 > years;
        Some((step, years))
    }
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;
    use vs_core::{Symbol, sample};

    use super::*;

    fn apple() -> Fundamentals {
        sample::fundamentals(&Symbol::new("AAPL")).unwrap()
    }

    fn word(kind: Kind, f: &Fundamentals) -> &'static str {
        match kind.value(f) {
            Value::Word(word, _) => word,
            Value::Known(_) => "a number",
            Value::Unknown => "unknown",
        }
    }

    #[test]
    fn a_loss_is_not_an_unknown_figure() {
        let mut f = apple();
        f.latest.net_income = Some(dec!(-5));
        f.per = None;
        f.psr = None;
        f.equity = Some(dec!(-1));
        f.pbr = None;
        assert_eq!(word(Per, &f), "적자");
        assert_eq!(word(Payout, &f), "적자");
        assert_eq!(word(Pbr, &f), "자본잠식");
        assert_eq!(word(Psr, &f), "unknown");
        f.latest.operating_income = Some(dec!(-5));
        assert_eq!(word(InterestCover, &f), "적자");
    }

    #[test]
    fn a_missing_figure_has_its_own_reason() {
        let mut f = apple();
        // All that is needed is known.
        (f.equity, f.debt, f.cash) = (Some(dec!(1)), Some(dec!(1)), Some(dec!(3)));
        let why = "나누는 값이 0보다 크지 않아 계산하지 않습니다.";
        assert_eq!(Roic.why_unknown(&f), why);
        (f.latest.depreciation, f.latest.ebitda) = (None, None);
        (f.latest.buybacks, f.latest.interest) = (None, None);
        let about_price = "시가총액은 보통주만 계산하며 우선주는 포함하지 않습니다.";
        f.notes = vec![about_price.into(), UNKNOWN_EBITDA.into()];
        for kind in [Ebitda, EvEbitda] {
            assert_eq!(kind.why_unknown(&f), UNKNOWN_EBITDA.get());
        }
        // Without such a note it is what the formula lacks.
        let why = "자사주 매입을 공시에서 찾지 못해 계산하지 못했습니다.";
        assert_eq!(Buyback.why_unknown(&f), why);
        let why = InterestCover.why_unknown(&f);
        assert!(why.starts_with("이자비용을 공시에서"), "{why}");
        f.latest.taxes = None;
        f.debt = None;
        let why = Roic.why_unknown(&f);
        assert!(why.starts_with("법인세, 차입금을 공시에서"), "{why}");
        assert!(ShareChange.why_unknown(&f).contains("1년 전"));
        assert!(Peg.why_unknown(&f).contains("흑자보다 늘었을 때만"));
        // Nothing for a share is known without their number.
        f.market_cap = None;
        for kind in [Per, Eps, Bps, Dividend, MarketCap] {
            let why = "발행 주식 수를 알 수 없어 계산하지 못했습니다.";
            assert_eq!(kind.why_unknown(&f), why);
        }
        for reason in [UNKNOWN_RATIO, UNKNOWN_SHARES, TWO_CLASSES, PREFERRED] {
            f.notes = vec![about_price.into(), reason.into()];
            assert_eq!(Eps.why_unknown(&f), reason.get());
        }
    }

    #[test]
    fn what_has_not_arrived_is_not_called_untold() {
        let mut f = apple();
        f.latest.interest = None;
        f.notes = vec![INCOMPLETE.into()];
        assert_eq!(InterestCover.why_unknown(&f), INCOMPLETE.get());
        // It has nothing to do with what is there.
        assert!(Peg.why_unknown(&f).contains("흑자보다 늘었을 때만"));
    }

    #[test]
    fn a_figure_explains_itself_in_english() {
        vs_core::speak_here(vs_core::Language::English);
        let mut f = apple();
        f.latest.period = "Last 4 quarters".into();
        (f.market_cap, f.latest.net_income) = (Some(dec!(3e12)), Some(dec!(1e11)));
        let from = |kind: Kind, f: &Fundamentals| kind.about(f).from;
        let wanted = "Market cap $3T ÷ net income $100B (last 4 quarters)";
        assert_eq!(from(Per, &f), wanted);
        assert!(from(EvEbitda, &f).starts_with("Enterprise value $"));
        f.latest.net_income = Some(dec!(-5));
        f.per = None;
        let Value::Word("Loss", why) = Per.value(&f) else {
            panic!("it is a loss");
        };
        let wanted = "Not calculated, because net income was below zero in the last 4 quarters.";
        assert_eq!(why, wanted);
        f.latest.period = "2025.12".into();
        let Value::Word(_, why) = Per.value(&f) else {
            panic!("it is a loss");
        };
        assert!(why.ends_with("below zero in FY2025."), "{why}");
        // The same reasons as in Korean.
        f.notes = vec![NO_OPERATING_INCOME.into()];
        (f.latest.operating_income, f.latest.ebitda) = (None, None);
        for kind in [OperatingMargin, Ebitda, NetDebt] {
            assert_eq!(kind.why_unknown(&f), NO_OPERATING_INCOME.english);
        }
        f.latest.operating_income = Some(dec!(10));
        (f.latest.taxes, f.debt, f.notes) = (None, None, Vec::new());
        let wanted = "Can't be calculated. Not found in the filings: income tax, debt.";
        assert_eq!(Roic.why_unknown(&f), wanted);
        f.market_cap = None;
        let why = Psr.why_unknown(&f);
        assert!(why.starts_with("The number of shares is unknown"), "{why}");
    }

    #[test]
    fn more_cash_than_debt_is_said_in_words() {
        let mut f = apple();
        f.debt = Some(dec!(100));
        f.cash = Some(dec!(300_000_000_100));
        f.latest.ebitda = None;
        let Value::Word("순현금", why) = NetDebt.value(&f) else {
            panic!("it has more cash");
        };
        assert_eq!(why, "현금이 차입금보다 $3,000억 많습니다.");
        f.cash = Some(dec!(0));
        assert_eq!(word(NetDebt, &f), "unknown");
        f.latest.ebitda = Some(dec!(50));
        assert_eq!(word(NetDebt, &f), "a number");
    }

    #[test]
    fn nothing_paid_is_zero_and_not_unknown() {
        let mut f = apple();
        f.latest.dividends = Some(dec!(0));
        let Value::Known(value) = Payout.value(&f) else {
            panic!("it is known");
        };
        assert_eq!(Payout.text(f.currency, value), "0%");
        f.latest.dividends = None;
        assert_eq!(word(Payout, &f), "unknown");
        f.latest.interest = Some(dec!(0));
        assert_eq!(word(InterestCover, &f), "이자 없음");
    }

    #[test]
    fn growth_out_of_a_loss_is_a_word() {
        let of = |before: Option<Decimal>, now: Option<Decimal>| {
            let figures = |net_income| Figures {
                net_income,
                ..Figures::default()
            };
            Step::of([&figures(before), &figures(now)], |f| f.net_income).text()
        };
        let (up, down) = (Some(dec!(120)), Some(dec!(-50)));
        assert_eq!(of(Some(dec!(100)), up).as_deref(), Some("+20.0%"));
        assert_eq!(of(up, Some(dec!(90))).as_deref(), Some("−25.0%"));
        assert_eq!(of(up, down).as_deref(), Some("적자 전환"));
        assert_eq!(of(down, up).as_deref(), Some("흑자 전환"));
        assert_eq!(of(down, down).as_deref(), Some("적자 지속"));
        assert_eq!(of(None, up), None);
        assert_eq!(of(Some(dec!(0)), up), None);
    }

    /// Sales are the first of them.
    fn grown(f: &Fundamentals) -> [Option<String>; 2] {
        let years = GROWTH[0].years(f).and_then(|(step, _)| step.text());
        [GROWTH[0].year(f).and_then(|step| step.text()), years]
    }

    #[test]
    fn years_are_only_compared_if_they_end_in_the_same_month() {
        let mut f = apple();
        f.years.truncate(3);
        for (year, sales) in f.years.iter_mut().zip([100, 110, 121]) {
            year.revenue = Some(sales.into());
        }
        let wanted = ["+10.0%", "+10.0%"].map(|rate| Some(rate.to_owned()));
        assert_eq!(grown(&f), wanted);
        // Since then it ends in June, and the last one had to wait for that.
        for (year, end) in f.years.iter_mut().zip(["2023.12", "2024.12", "2026.06"]) {
            year.period = end.into();
        }
        assert_eq!(grown(&f), [None, None]);
    }

    #[test]
    fn a_loss_only_goes_on_if_there_was_no_profit_in_between() {
        let mut f = apple();
        f.years.truncate(3);
        for year in &mut f.years {
            year.revenue = Some(dec!(-5));
        }
        let lasting = Some("적자 지속".to_owned());
        assert_eq!(grown(&f), [lasting.clone(), lasting.clone()]);
        f.years[1].revenue = None;
        assert_eq!(grown(&f)[1], None);
        f.years[1].revenue = Some(dec!(5));
        assert_eq!(grown(&f)[1], None);
        // Nor is anything known of a year that is missing.
        f.years.remove(1);
        assert_eq!(grown(&f), [None, None]);
    }

    #[test]
    fn the_years_end_with_what_it_is_now() {
        let mut f = apple();
        let years = OperatingMargin.years(&f);
        assert_eq!(years.len(), f.years.len() + 1);
        assert_eq!(years.last().unwrap(), &("최근".into(), f.operating_margin));
        // What nobody knows doesn't look like the year before.
        f.operating_margin = None;
        assert_eq!(OperatingMargin.years(&f).last().unwrap().1, None);
        // Not twice after the year has ended.
        f.latest = f.years.last().unwrap().clone();
        assert_eq!(OperatingMargin.years(&f).len(), f.years.len());
        assert!(Roa.years(&f).is_empty());
    }
}
