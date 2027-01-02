//! What a Korean company has decided to pay, from its announcements at the exchange.

use std::cell::Cell;

use chrono::{Duration, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use vs_core::{Origin, Payout, Payouts, Symbol};

use super::{Dart, Item, Trouble, is_preferred, number};

/// So far back the announcements are read. Before that there are the sums of the years.
const DAYS: i64 = 3 * 366;
/// Quarterly payments of that time, and some that were corrected.
const MOST: usize = 16;

/// What one announcement says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    /// `결산배당`, `중간배당` or `분기배당`.
    kind: String,
    /// Who owns the share on this day gets it.
    record: Option<NaiveDate>,
    paid_on: Option<NaiveDate>,
    ordinary: Option<Decimal>,
    preferred: Option<Decimal>,
}

/// Of a company, and not of one that it owns.
fn is_decision(title: &str) -> bool {
    let title: String = title.split_whitespace().collect();
    let title = title.rsplit(']').next().unwrap_or_default();
    title.starts_with("현금ㆍ현물배당결정") && !title.contains("회사")
}

/// The page in words. A correction starts with a table of what has changed, so the last of
/// each line counts.
fn read(text: &str) -> Option<Decision> {
    let text = text.replace('|', " ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = &text[text.rfind("1. 배당구분")?..];
    let after = |label: &str| Some(text.split_once(label)?.1.trim_start());
    let word = |label: &str| after(label)?.split(' ').next();
    let date = |label: &str| word(label)?.parse::<NaiveDate>().ok();
    let each = after("3. 1주당 배당금(원)")?;
    let each = each.split("4. 시가배당").next()?;
    let amount = |label: &str| {
        let value = each.split_once(label)?.1.split_whitespace().next()?;
        number(value).filter(|v| *v > Decimal::ZERO)
    };
    Some(Decision {
        kind: word("1. 배당구분")?.to_owned(),
        record: date("6. 배당기준일"),
        paid_on: date("7. 배당금지급 예정일자"),
        ordinary: amount("보통주식"),
        preferred: amount("종류주식"),
    })
}

/// `all` starts with the newest. `splits` says by how much a share of a year has been divided
/// since then.
fn payouts(
    all: &[Decision],
    is_preferred: bool,
    split: impl Fn(NaiveDate) -> Decimal,
) -> Vec<Payout> {
    let mut known: Vec<(&Decision, Payout)> = Vec::new();
    for decision in all {
        let amount = match is_preferred {
            true => decision.preferred,
            false => decision.ordinary,
        };
        let (Some(day), Some(amount)) = (decision.record, amount) else {
            continue;
        };
        // A newer one corrects it.
        let is_old = |(other, newer): &(&Decision, Payout)| {
            newer.day == day
                || other.kind == decision.kind && (newer.day - day).num_days().abs() <= 45
        };
        let Some(amount) = amount.checked_div(split(day)) else {
            continue;
        };
        if !known.iter().any(is_old) {
            let payout = Payout {
                day,
                paid_on: decision.paid_on,
                amount: amount.round_dp(2).normalize(),
            };
            known.push((decision, payout));
        }
    }
    let mut paid: Vec<Payout> = known.into_iter().map(|(_, payout)| payout).collect();
    paid.sort_by_key(|p| p.day);
    paid
}

impl Dart<'_> {
    /// `kept` looks up what an announcement says, or reads and keeps it. Returns whether all
    /// of them could be asked for, too.
    pub fn payouts(
        &self,
        company: &str,
        symbol: &Symbol,
        today: NaiveDate,
        splits: &[(i32, Decimal)],
        kept: impl Fn(&str, &dyn Fn() -> Option<Decision>) -> Option<Decision>,
    ) -> Result<(Payouts, bool), Trouble> {
        use chrono::Datelike;
        const PAGES: usize = 8;
        const SIZE: usize = 100;
        let mut since = today - Duration::days(DAYS);
        let (from, to) = (since.format("%Y%m%d"), today.format("%Y%m%d"));
        let mut found: Vec<Item> = Vec::new();
        for page in 1..=PAGES {
            let query = format!(
                "&corp_code={company}&bgn_de={from}&end_de={to}&pblntf_ty=I&page_count={SIZE}&page_no={page}"
            );
            let items = match self.list::<Item>("list.json", &query) {
                Ok(items) => items,
                Err(Trouble::Empty) => break,
                Err(trouble) => return Err(trouble),
            };
            let is_last = items.len() < SIZE;
            found.extend(items);
            if is_last {
                break;
            }
        }
        found.retain(|item| is_decision(&item.report_nm));
        found.sort_by(|a, b| b.rcept_no.cmp(&a.rcept_no));
        let filed = |item: &Item| NaiveDate::parse_from_str(&item.rcept_dt, "%Y%m%d").ok();
        let mut all = Vec::new();
        let is_whole = Cell::new(true);
        for (i, item) in found.iter().enumerate() {
            let number = &item.rcept_no;
            let ask = || match self.document(number, 20_000) {
                Ok(page) => read(&page),
                Err(trouble) => {
                    is_whole.set(trouble == Trouble::Empty);
                    None
                }
            };
            match (i < MOST).then(|| kept(number, &ask)).flatten() {
                Some(decision) => all.push(decision),
                // Nothing before it is known for sure.
                None => {
                    since = filed(item).unwrap_or(today);
                    break;
                }
            }
        }
        let split = |day: NaiveDate| {
            let of = splits.iter().find(|(year, _)| *year == day.year());
            of.map_or(Decimal::ONE, |(_, by)| *by)
        };
        let mut paid = payouts(&all, is_preferred(symbol), split);
        paid.retain(|p| p.day >= since);
        let found = Payouts {
            symbol: symbol.clone(),
            since,
            paid,
            source: "OpenDART".into(),
            origin: Origin::Live,
        };
        Ok((found, is_whole.get()))
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;

    const PAGE: &str = "현금ㆍ현물배당 결정 1. 배당구분 분기배당 2. 배당종류 현금배당 - 현물자산의 상세내역 - \
        3. 1주당 배당금(원) 보통주식 4,601 종류주식 4,602 - 차등배당 여부 미해당 4. 시가배당률(%) 보통주식 1.7 \
        종류주식 2.2 5. 배당금총액(원) 30,003,024,457,217 6. 배당기준일 2026-09-30 7. 배당금지급 예정일자 \
        2026-11-27 8. 주주총회 개최여부 미개최 【종류주식에 대한 배당 관련 사항】 1주당 배당금(원)";

    #[test]
    fn an_announcement_tells_what_when_and_for_whom() {
        let found = read(PAGE).unwrap();
        assert_eq!(found.kind, "분기배당");
        assert_eq!(
            (found.ordinary, found.preferred),
            (Some(dec!(4601)), Some(dec!(4602)))
        );
        assert_eq!(found.record.unwrap().to_string(), "2026-09-30");
        assert_eq!(found.paid_on.unwrap().to_string(), "2026-11-27");
        // Not every company has preferred shares or knows the day yet.
        let other = PAGE.replace("2026-11-27", "-").replace("4,602", "-");
        let other = read(&other).unwrap();
        assert_eq!((other.preferred, other.paid_on), (None, None));
        // What was wrong stands before what is right.
        let corrected =
            format!("정정전 1. 배당구분 결산배당 3. 1주당 배당금(원) 보통주식 1 정정후 {PAGE}");
        assert_eq!(read(&corrected).unwrap(), found);
        assert_eq!(read("감사보고서"), None);
    }

    #[test]
    fn only_decisions_of_the_company_itself_count() {
        assert!(is_decision("현금ㆍ현물배당결정              "));
        assert!(is_decision("[기재정정]현금ㆍ현물배당결정"));
        for other in [
            "현금ㆍ현물배당을위한주주명부폐쇄(기준일)결정",
            "현금ㆍ현물배당결정              (자회사의 주요경영사항)",
            "주식배당결정",
        ] {
            assert!(!is_decision(other), "{other}");
        }
    }

    #[test]
    fn a_correction_takes_the_place_of_the_first_one() {
        let of = |record: &str, amount: Decimal| Decision {
            kind: "분기배당".into(),
            record: record.parse().ok(),
            paid_on: None,
            ordinary: Some(amount),
            preferred: None,
        };
        let all = [
            of("2026-09-30", dec!(400)),
            of("2026-10-02", dec!(350)),
            of("2026-06-30", dec!(300)),
            of("2025-12-31", dec!(1000)),
        ];
        let by = |day: NaiveDate| {
            if day < "2026-01-01".parse().unwrap() {
                dec!(5)
            } else {
                dec!(1)
            }
        };
        let paid = payouts(&all, false, by);
        let amounts: Vec<Decimal> = paid.iter().map(|p| p.amount).collect();
        assert_eq!(amounts, [dec!(200), dec!(300), dec!(400)]);
        assert!(payouts(&all, true, by).is_empty());
    }
}
