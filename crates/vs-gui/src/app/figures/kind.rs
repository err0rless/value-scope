//! What the figures of a company are: how they are called, what they are right now and what
//! they mean.

use vs_core::{Basis, Currency, Decimal, Figures, Fundamentals, Part};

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
    /// Words of notes that explain why it is missing.
    words: &'static [&'static str],
}

fn is_negative(v: Option<Decimal>) -> bool {
    v.is_some_and(|v| v < Decimal::ZERO)
}

/// `최근 4분기`, or the last business year if nothing newer can be added up.
fn time(period: &str) -> String {
    match period.split_once('.') {
        Some((year, _)) => format!("{year}년"),
        None => period.into(),
    }
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Per => "PER",
            Pbr => "PBR",
            Psr => "PSR",
            EvEbitda => "EV/EBITDA",
            Peg => "PEG",
            CashYield => "FCF 수익률",
            GrossMargin => "매출총이익률",
            OperatingMargin => "영업이익률",
            NetMargin => "순이익률",
            CashMargin => "FCF 마진",
            Roe => "ROE",
            Roa => "ROA",
            Roic => "ROIC",
            DebtRatio => "부채비율",
            CurrentRatio => "유동비율",
            NetDebt => "순차입금/EBITDA",
            InterestCover => "이자보상배율",
            Dividend => "배당수익률",
            Payout => "배당성향",
            Buyback => "자사주 매입 수익률",
            ShareholderYield => "주주환원 수익률",
            ShareChange => "주식 수 변화",
            MarketCap => "시가총액",
            EnterpriseValue => "기업가치(EV)",
            Ebitda => "EBITDA",
            CashFlow => "잉여현금흐름(FCF)",
            Eps => "EPS",
            Bps => "BPS",
        }
    }

    pub fn value(self, f: &Fundamentals) -> Value {
        let latest = &f.latest;
        let time = time(&latest.period);
        let loss = |is_loss: bool, what: &str| {
            let subject = format::particle(what, "이", "가");
            let why = format!("{time} {what}{subject} 0보다 작아서 계산하지 않습니다.");
            is_loss.then_some(Value::Word("적자", why))
        };
        let net_loss = || loss(f.is_loss(), "순이익");
        let no_ebitda = || loss(is_negative(latest.ebitda), "EBITDA");
        let no_equity = || {
            let why = "부채가 자산보다 많아 자본이 0보다 작습니다. 그래서 계산하지 않습니다.";
            let is_gone = f.equity.is_some_and(|v| v <= Decimal::ZERO);
            is_gone.then(|| Value::Word("자본잠식", why.into()))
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
            InterestCover => match loss(is_negative(latest.operating_income), "영업이익") {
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
        // Right after a year has ended it is the same.
        let is_over = f.years.last().is_some_and(|last| {
            (last.revenue, last.net_income) == (f.latest.revenue, f.latest.net_income)
        });
        if !is_over {
            let now = match self.value(f) {
                Value::Known(now) => Some(now),
                Value::Word(..) | Value::Unknown => None,
            };
            all.push(("최근".into(), now));
        }
        all
    }

    pub fn about(self, f: &Fundamentals) -> About {
        let sum = |value: Option<Decimal>| {
            value.map_or("알 수 없음".into(), |v| format::amount(f.currency, v))
        };
        let say = |(name, value): Source| format!("{name} {}", sum(value));
        let price = format::money(f.currency, f.price);
        let latest = &f.latest;
        let time = time(&latest.period);

        let cap: Source = ("시가총액", f.market_cap);
        let revenue: Source = ("매출", latest.revenue);
        let gross: Source = ("매출총이익", latest.gross_profit);
        let operating: Source = ("영업이익", latest.operating_income);
        let income: Source = ("순이익", latest.net_income);
        let depreciation: Source = ("감가상각비", latest.depreciation);
        let ebitda: Source = ("EBITDA", latest.ebitda);
        let cash_flow: Source = ("잉여현금흐름", latest.free_cash_flow);
        let equity: Source = ("자본", f.equity);
        let debt: Source = ("차입금", f.debt);
        let cash: Source = ("현금", f.cash);

        /// A word about a number of shares.
        const SHARES: &str = "주식 수";
        type Words = &'static [&'static str];
        let (what, from, how, sources, words): (_, _, _, Vec<Source>, Words) = match self {
            Per => (
                "주가가 한 해 순이익의 몇 배인지 나타냅니다.",
                format!("{} ÷ {time} {}", say(cap), say(income)),
                "이익이 지금 그대로라면 그만큼의 햇수를 벌어야 시가총액과 같아집니다. 업종마다 보통 수준이 다릅니다.",
                vec![cap, income],
                &["순이익", "PER", "주당", "시가총액", SHARES],
            ),
            Pbr => (
                "주가가 회사 순자산의 몇 배인지 나타냅니다.",
                format!("{} ÷ {}", say(cap), say(equity)),
                "1배면 시가총액과 장부에 적힌 순자산이 같습니다.",
                vec![cap, equity],
                &["자본", "PBR", "시가총액", SHARES],
            ),
            Psr => (
                "주가가 한 해 매출의 몇 배인지 나타냅니다.",
                format!("{} ÷ {time} {}", say(cap), say(revenue)),
                "이익이 아직 적거나 없는 회사를 견줄 때 씁니다.",
                vec![cap, revenue],
                &["매출", "PSR", "시가총액", SHARES],
            ),
            EvEbitda => (
                "빚까지 더한 회사 값이 EBITDA의 몇 배인지 나타냅니다.",
                format!(
                    "기업가치 {} ÷ {time} {}",
                    sum(f.enterprise_value),
                    say(ebitda)
                ),
                "빚이나 감가상각 방식이 다른 회사끼리 견주기 좋습니다.",
                vec![cap, debt, cash, ebitda],
                &["EBITDA", "감가상각", "차입금", "EV"],
            ),
            Peg => (
                "PER를 순이익이 늘어난 속도와 견준 값입니다.",
                "PER ÷ 지난 사업연도 순이익 증가율(%)".into(),
                "순이익이 줄었거나 직전 해가 적자이면 계산하지 않습니다.",
                vec![cap, income],
                &["PEG"],
            ),
            CashYield => (
                "지금 시가총액에 견준 한 해 잉여현금흐름(FCF)의 비율입니다.",
                format!("{time} {} ÷ {}", say(cash_flow), say(cap)),
                "영업으로 번 현금에서 설비투자를 뺀 돈으로 계산합니다. 투자가 몰린 해에는 낮거나 0보다 작습니다.",
                vec![cash_flow, cap],
                &["현금흐름", "설비", "시가총액", SHARES],
            ),
            GrossMargin => (
                "매출에서 제품을 만들거나 사 온 비용만 뺀 이익의 비율입니다.",
                format!("{time} {} ÷ {}", say(gross), say(revenue)),
                "연구개발비와 판매비, 관리비는 아직 빼지 않았습니다. 이 이익을 따로 공시하지 않는 회사도 있습니다.",
                vec![gross, revenue],
                &["매출총이익", "매출액"],
            ),
            OperatingMargin => (
                "매출에서 본업으로 남긴 이익의 비율입니다.",
                format!("{time} {} ÷ {}", say(operating), say(revenue)),
                "100원어치를 팔아 몇 원을 남겼는지와 같습니다.",
                vec![operating, revenue],
                &["영업이익", "매출액"],
            ),
            NetMargin => (
                "모든 비용과 세금을 뺀 뒤 매출에서 남은 비율입니다.",
                format!("{time} {} ÷ {}", say(income), say(revenue)),
                "자산을 판 돈처럼 한 번뿐인 이익도 들어갑니다.",
                vec![income, revenue],
                &["순이익", "매출액"],
            ),
            CashMargin => (
                "매출에서 잉여현금흐름(FCF)으로 남은 비율입니다.",
                format!("{time} {} ÷ {}", say(cash_flow), say(revenue)),
                "장부의 이익이 아니라 실제로 남은 현금을 봅니다. 설비투자가 몰린 해에는 낮아집니다.",
                vec![cash_flow, revenue],
                &["현금흐름", "설비", "매출액"],
            ),
            Roe => (
                "주주의 몫인 자본으로 한 해에 얼마를 벌었는지 나타냅니다.",
                format!("{time} {} ÷ {}", say(income), say(equity)),
                "빚이 많아 자본이 작으면 높게 나올 수 있습니다.",
                vec![income, equity],
                &["순이익", "자본"],
            ),
            Roa => {
                let assets = ("자산", f.assets);
                (
                    "빚으로 산 것까지 포함한 모든 자산으로 얼마를 벌었는지 나타냅니다.",
                    format!("{time} {} ÷ {}", say(income), say(assets)),
                    "공장처럼 자산이 많이 드는 업종은 낮은 편입니다.",
                    vec![income, assets],
                    &["순이익", "자산"],
                )
            }
            Roic => {
                let taxes = ("법인세", latest.taxes);
                (
                    "주주와 채권자가 넣은 돈으로 본업이 세금을 내고 얼마를 벌었는지 나타냅니다.",
                    format!(
                        "{time} ({} − {}) ÷ ({} + {} − {})",
                        say(operating),
                        say(taxes),
                        say(equity),
                        say(debt),
                        say(cash)
                    ),
                    "ROE와 달리 빚이 많다고 높아지지 않습니다. 현금에는 단기금융상품도 들어갑니다.",
                    vec![operating, taxes, equity, debt, cash],
                    &["영업이익", "법인세", "차입금"],
                )
            }
            DebtRatio => {
                let liabilities = ("부채", f.liabilities);
                (
                    "자본에 견준 부채의 크기입니다.",
                    format!("{} ÷ {}", say(liabilities), say(equity)),
                    "100%면 남의 돈과 자기 돈이 같습니다. 은행이나 보험은 원래 높습니다.",
                    vec![liabilities, equity],
                    &["부채", "자본"],
                )
            }
            CurrentRatio => {
                let assets = ("유동자산", f.current_assets);
                let liabilities = ("유동부채", f.current_liabilities);
                (
                    "1년 안에 갚을 빚에 견준, 1년 안에 현금이 될 자산의 비율입니다.",
                    format!("{} ÷ {}", say(assets), say(liabilities)),
                    "100%보다 낮으면 1년 안에 갚을 돈이 더 많습니다.",
                    vec![assets, liabilities],
                    &["유동"],
                )
            }
            NetDebt => (
                "현금으로 갚고 남는 빚이 EBITDA의 몇 배인지 나타냅니다.",
                format!("({} − {}) ÷ {time} {}", say(debt), say(cash), say(ebitda)),
                "EBITDA를 모두 빚 갚는 데 쓴다면 걸리는 햇수와 같습니다. 현금에는 단기금융상품도 들어갑니다.",
                vec![debt, cash, ebitda],
                &["차입금", "EBITDA", "감가상각"],
            ),
            InterestCover => {
                let interest = ("이자비용", latest.interest);
                (
                    "본업으로 번 이익이 이자의 몇 배인지 나타냅니다.",
                    format!("{time} {} ÷ {}", say(operating), say(interest)),
                    "1배보다 작으면 본업의 이익만으로는 이자를 다 낼 수 없습니다.",
                    vec![operating, interest],
                    &["이자", "영업이익"],
                )
            }
            Dividend => (
                "지금 주가에 견준 한 해 배당의 비율입니다.",
                format!("한 해 배당 ÷ 주가 {price}"),
                "지난 배당으로 계산하며, 앞으로도 그만큼 준다는 뜻은 아닙니다.",
                vec![("배당", latest.dividends)],
                &["배당"],
            ),
            Payout => {
                let dividends = ("배당", latest.dividends);
                (
                    "순이익 가운데 배당으로 준 비율입니다.",
                    format!("{time} {} ÷ {}", say(dividends), say(income)),
                    "100%를 넘으면 그 기간에 번 돈보다 많이 나눠 준 것입니다.",
                    vec![dividends, income],
                    &["배당", "순이익"],
                )
            }
            Buyback => {
                let buybacks = ("자사주 매입", latest.buybacks);
                (
                    "지금 시가총액에 견준, 한 해 동안 사들인 자기 주식의 비율입니다.",
                    format!("{time} {} ÷ {}", say(buybacks), say(cap)),
                    "임직원에게 준 새 주식이 있으면 사들인 만큼 주식 수가 줄지는 않습니다.",
                    vec![buybacks, cap],
                    &["자사주", "자기주식", "시가총액", SHARES],
                )
            }
            ShareholderYield => {
                let dividends = ("배당", latest.dividends);
                let buybacks = ("자사주 매입", latest.buybacks);
                (
                    "지금 시가총액에 견준, 한 해 배당과 자사주 매입의 비율입니다.",
                    format!(
                        "{time} ({} + {}) ÷ {}",
                        say(dividends),
                        say(buybacks),
                        say(cap)
                    ),
                    "순이익에 견준 총주주환원율과는 다른 값입니다.",
                    vec![dividends, buybacks, cap],
                    &["배당", "자사주", "자기주식", "시가총액", SHARES],
                )
            }
            ShareChange => (
                "발행 주식 수가 1년 전보다 얼마나 늘거나 줄었는지 나타냅니다.",
                shares_of(f),
                "줄면 한 주의 몫이 커지고, 늘면 작아집니다. 액면분할은 빼고 견줍니다.",
                Vec::new(),
                &[],
            ),
            MarketCap => (
                "모든 주식을 지금 주가로 친 값입니다.",
                format!("주가 {price} × 발행 주식 수"),
                "회사의 크기를 견줄 때 씁니다.",
                vec![cap],
                &[SHARES, "시가총액", "우선주", "종류별"],
            ),
            EnterpriseValue => (
                "회사를 통째로 산다고 할 때의 값입니다. 빚은 떠안고 현금은 얻으니 시가총액과 다릅니다.",
                format!("{} + {} − {}", say(cap), say(debt), say(cash)),
                "현금이 빚보다 많으면 시가총액보다 작습니다. 현금에는 단기금융상품도 들어갑니다.",
                vec![cap, debt, cash],
                &["차입금", "EV"],
            ),
            Ebitda => (
                "이자, 세금, 감가상각비를 빼기 전의 영업 이익입니다.",
                format!("{time} {} + {}", say(operating), say(depreciation)),
                "본업이 현금을 얼마나 버는지 어림잡을 때 씁니다.",
                vec![operating, depreciation],
                &["EBITDA", "감가상각"],
            ),
            CashFlow => {
                let inflow = ("영업활동 현금흐름", latest.operating_cash_flow);
                let invested = ("설비투자", latest.capital_expenditure);
                (
                    "영업으로 번 현금에서 설비투자를 빼고 남은 돈입니다.",
                    format!("{time} {} − {}", say(inflow), say(invested)),
                    "배당을 주거나 자사주를 사고, 빚을 갚는 데 쓸 수 있는 돈입니다.",
                    vec![inflow, invested],
                    &["현금흐름", "설비"],
                )
            }
            Eps => (
                "주식 한 주가 벌어들인 순이익입니다.",
                format!("{time} {} ÷ 발행 주식 수", say(income)),
                "주가를 이 값으로 나누면 PER입니다.",
                vec![income],
                &["순이익", "주당", SHARES],
            ),
            Bps => (
                "주식 한 주에 해당하는 순자산입니다.",
                format!("{} ÷ 발행 주식 수", say(equity)),
                "주가를 이 값으로 나누면 PBR입니다.",
                vec![equity],
                &["자본", "주당", SHARES],
            ),
        };
        About {
            what,
            from,
            how,
            sources,
            words,
        }
    }

    /// Why there is no value: what the notes say about it, or what its formula lacks.
    pub fn why_unknown(self, f: &Fundamentals) -> String {
        let about = self.about(f);
        let is_about = |note: &&String| about.words.iter().any(|word| note.contains(word));
        let notes: Vec<&str> = f.notes.iter().filter(is_about).map(|n| &**n).collect();
        if !notes.is_empty() {
            return notes.join(" ");
        }
        let is_missing = |(_, value): &&Source| value.is_none();
        let missing: Vec<&str> = about
            .sources
            .iter()
            .filter(is_missing)
            .map(|s| s.0)
            .collect();
        match missing.as_slice() {
            // It isn't published, but made from the price.
            [.., "시가총액"] | ["시가총액", ..] => {
                "발행 주식 수를 알 수 없어 시가총액을 계산하지 못했습니다.".into()
            }
            [.., last] => {
                let object = format::particle(last, "을", "를");
                let all = missing.join(", ");
                format!("{all}{object} 공시에서 찾지 못해 계산하지 못했습니다.")
            }
            [] if self == Peg => "지난 사업연도의 순이익이 그 앞 해보다 늘지 않았습니다.".into(),
            [] if self == ShareChange => {
                "1년 전의 발행 주식 수를 알 수 없어 계산하지 못했습니다.".into()
            }
            [] => "공시된 재무제표에서 이 값을 찾지 못했습니다.".into(),
        }
    }
}

fn net_cash(f: &Fundamentals) -> Value {
    let more = f.net_debt().unwrap_or_default().abs();
    let more = format::amount(f.currency, more);
    Value::Word("순현금", format!("현금이 차입금보다 {more} 많습니다."))
}

fn no_interest(f: &Fundamentals) -> Option<Value> {
    let time = time(&f.latest.period);
    let is_none = f.latest.interest.is_some_and(|v| v.is_zero());
    is_none.then(|| Value::Word("이자 없음", format!("{time}에 낸 이자가 없습니다.")))
}

/// The numbers of shares that are compared, in the same way as the change between them.
fn shares_of(f: &Fundamentals) -> String {
    let count = |basis: &Basis| {
        let count = basis.shares.map(|v| format::count(v) + "주");
        let when = basis.end.format("%Y.%m");
        format!("{when} {}", count.unwrap_or("알 수 없음".into()))
    };
    let pair = f.history.last().and_then(|last| {
        let days = |basis: &&Basis| ((last.end - basis.end).num_days() - 365).abs() <= 20;
        Some((f.history.iter().find(days)?, last))
    });
    match pair {
        Some((before, last)) => format!("{} → {}", count(before), count(last)),
        None => "1년 전과 지금의 발행 주식 수".into(),
    }
}

/// What a company sells or earns, and how that grows.
#[derive(Clone, Copy)]
pub struct Growth {
    pub name: &'static str,
    part: Part,
}

pub const GROWTH: [Growth; 3] = [
    Growth {
        name: "매출",
        part: |f| f.revenue,
    },
    Growth {
        name: "영업이익",
        part: |f| f.operating_income,
    },
    Growth {
        name: "순이익",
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
}

impl Step {
    fn of(before: &Figures, now: &Figures, part: Part) -> Self {
        let (from, to) = (part(before), part(now));
        let base = from.filter(|v| *v > Decimal::ZERO);
        let rate = base.zip(to).and_then(|(from, to)| {
            let more = to.checked_sub(from)?;
            Some(more.checked_div(from)?.round_dp(6))
        });
        Self {
            time: format!("{} → {}", before.period, now.period),
            before: from,
            now: to,
            rate,
        }
    }

    /// A rate says nothing where a profit turns into a loss or the other way around.
    pub fn text(&self) -> Option<String> {
        let is_loss = |v: Decimal| v < Decimal::ZERO;
        let word = match (is_loss(self.before?), is_loss(self.now?)) {
            (true, true) => Some("적자 지속"),
            (true, false) => Some("흑자 전환"),
            (false, true) => Some("적자 전환"),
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
        // Whether the quarters fit together.
        f.quarter_growth(|_| Some(Decimal::ONE))?;
        let [.., before, _, _, _, last] = f.quarters.as_slice() else {
            return None;
        };
        Some(Step::of(before, last, self.part))
    }

    /// The last business year against the one before.
    pub fn year(self, f: &Fundamentals) -> Option<Step> {
        let [.., before, last] = f.years.as_slice() else {
            return None;
        };
        Some(Step::of(before, last, self.part))
    }

    /// A year on average over all business years that are known, and how many that are.
    pub fn years(self, f: &Fundamentals) -> Option<(Step, usize)> {
        let steps = f.years.len().checked_sub(1).filter(|steps| *steps >= 2)?;
        let (first, last) = (f.years.first()?, f.years.last()?);
        let mut step = Step::of(first, last, self.part);
        step.rate = f.yearly_growth(self.part).map(|(rate, _)| rate);
        Some((step, steps))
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
        f.latest.ebitda = None;
        f.notes = vec![
            "시가총액은 보통주만 계산합니다.".into(),
            "감가상각비를 찾지 못했습니다.".into(),
        ];
        assert_eq!(Ebitda.why_unknown(&f), "감가상각비를 찾지 못했습니다.");
        // Without a note it is what the formula lacks.
        f.latest.interest = None;
        let why = InterestCover.why_unknown(&f);
        assert!(why.starts_with("이자비용을 공시에서"), "{why}");
        f.latest.taxes = None;
        f.debt = None;
        let why = Roic.why_unknown(&f);
        assert!(why.starts_with("법인세, 차입금을 공시에서"), "{why}");
        assert!(ShareChange.why_unknown(&f).contains("1년 전"));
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
            Step::of(&figures(before), &figures(now), |f| f.net_income).text()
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
