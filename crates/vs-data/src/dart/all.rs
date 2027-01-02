//! The figures of all Korean companies at once: the main lines of a hundred companies with
//! every request.

use std::collections::HashMap;

use serde::Serialize;

use super::*;
use crate::census::{Measured, float};

/// Companies in one request.
const MOST: usize = 100;

/// How much of a company with its subsidiaries belongs to its own shareholders. The rest is
/// for the other shareholders of the subsidiaries.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Owned {
    /// The report that tells it.
    pub end: NaiveDate,
    pub income: f64,
    pub equity: f64,
}

impl Owned {
    /// Without anything that tells otherwise.
    fn whole(end: NaiveDate) -> Self {
        Self {
            end,
            income: 1.0,
            equity: 1.0,
        }
    }

    fn of(rows: &[Row], end: NaiveDate) -> Self {
        let amount = |account| float(find(rows, account).and_then(Row::so_far));
        let part = |owned, all| {
            let part = amount(owned)? / amount(all)?;
            // With a loss on one side a part says nothing.
            (part > 0.0 && part < 3.0).then_some(part)
        };
        Self {
            end,
            income: part(&OWNERS_INCOME, &INCOME).unwrap_or(1.0),
            equity: part(&OWNERS_EQUITY, &EQUITY).unwrap_or(1.0),
        }
    }

    pub fn apply(&self, company: &mut Measured) {
        let times = |value: &mut Option<f64>, by: f64| *value = value.map(|v| v * by);
        times(&mut company.income, self.income);
        times(&mut company.income_before, self.income);
        // What is owed stays, so it weighs more.
        times(&mut company.equity, self.equity);
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Line {
    stock_code: String,
    /// `CFS` with the subsidiaries, `OFS` without.
    fs_div: String,
    account_nm: String,
    /// `2026.09.30 현재` or `2026.01.01 ~ 2026.09.30`
    thstrm_dt: String,
    thstrm_amount: String,
    thstrm_add_amount: String,
    frmtrm_amount: String,
    frmtrm_add_amount: String,
    currency: String,
}

/// The lines of one company in one report.
#[derive(Clone, Debug, Default, PartialEq)]
struct Sheet {
    whole: bool,
    end: Option<NaiveDate>,
    /// Since the start of the business year, and the same of the year before.
    revenue: [Option<f64>; 2],
    operating: [Option<f64>; 2],
    income: [Option<f64>; 2],
    equity: Option<f64>,
    liabilities: Option<f64>,
    current_assets: Option<f64>,
    current_liabilities: Option<f64>,
}

impl Sheet {
    fn take(&mut self, line: &Line) {
        let value = |text: &str| float(number(text));
        let so_far = [
            value(&line.thstrm_add_amount).or_else(|| value(&line.thstrm_amount)),
            value(&line.frmtrm_add_amount).or_else(|| value(&line.frmtrm_amount)),
        ];
        let name = bare(&line.account_nm);
        let flow = match name.as_str() {
            "매출액" | "영업수익" | "매출액(영업수익)" => &mut self.revenue,
            "영업이익" | "영업이익(손실)" => &mut self.operating,
            "당기순이익" | "당기순이익(손실)" => &mut self.income,
            _ => {
                let level = match name.as_str() {
                    "자본총계" => &mut self.equity,
                    "부채총계" => &mut self.liabilities,
                    "유동자산" => &mut self.current_assets,
                    "유동부채" => &mut self.current_liabilities,
                    _ => return,
                };
                *level = level.or(so_far[0]);
                return;
            }
        };
        if flow[0].is_none() {
            *flow = so_far;
        }
    }
}

/// By the code of the stock. Companies with subsidiaries count together with them.
fn sheets(lines: &[Line]) -> HashMap<String, Sheet> {
    let mut all: HashMap<String, Sheet> = HashMap::new();
    for line in lines {
        // Some from abroad report in yuan or dollars.
        if !matches!(line.currency.as_str(), "" | "KRW") {
            continue;
        }
        let whole = line.fs_div == "CFS";
        let sheet = all.entry(line.stock_code.trim().to_owned()).or_default();
        if sheet.whole && !whole {
            continue;
        }
        if whole && !sheet.whole {
            *sheet = Sheet {
                whole,
                ..Sheet::default()
            };
        }
        let day = line.thstrm_dt.rsplit('~').next().unwrap_or_default();
        let day = day.trim().get(..10);
        let day = day.and_then(|day| NaiveDate::parse_from_str(day, "%Y.%m.%d").ok());
        sheet.end = sheet.end.max(day);
        sheet.take(line);
    }
    all
}

/// The reports of one company.
#[derive(Clone, Copy)]
struct Reports<'a> {
    annual: &'a Sheet,
    /// The newest one since then, and the same one of the year before.
    current: Option<&'a Sheet>,
    before: Option<&'a Sheet>,
    /// Three years before the annual one.
    old: Option<&'a Sheet>,
}

/// The last twelve months: the last whole year and this one so far, without what was so far
/// the year before. The twelve months before that in the same way.
fn measured(reports: Reports) -> Option<Measured> {
    let Reports {
        annual,
        current,
        before,
        old,
    } = reports;
    let fitting = current.filter(|c| {
        let is_later = c.end.zip(annual.end).is_some_and(|(c, a)| {
            let after = (c - a).num_days();
            (60..350).contains(&after)
        });
        is_later && c.whole == annual.whole
    });
    let latest = fitting.unwrap_or(annual);
    let before = before.filter(|b| b.whole == annual.whole);
    let of = |part: fn(&Sheet) -> [Option<f64>; 2]| {
        let [year, year_before] = part(annual);
        let Some(current) = fitting else {
            return [year, year_before];
        };
        let [now, then] = part(current);
        let earlier = before.and_then(|before| part(before)[1]);
        let joined =
            |year: Option<f64>, now: Option<f64>, then: Option<f64>| Some(year? + now? - then?);
        [joined(year, now, then), joined(year_before, then, earlier)]
    };
    let [revenue, revenue_before] = of(|s| s.revenue);
    let [operating, _] = of(|s| s.operating);
    let [income, income_before] = of(|s| s.income);
    let then = old.filter(|old| old.whole == annual.whole);
    let long_growth = || {
        let (now, then) = (annual.revenue[0]?, then?.revenue[0]?);
        (now > 0.0 && then > 0.0).then(|| (now / then).cbrt() - 1.0)
    };
    Some(Measured {
        end: latest.end?,
        revenue,
        revenue_before,
        income,
        income_before,
        operating,
        equity: latest.equity,
        liabilities: latest.liabilities,
        current_assets: latest.current_assets,
        current_liabilities: latest.current_liabilities,
        long_growth: long_growth(),
        ..Measured::new(latest.end?)
    })
}

impl Dart<'_> {
    /// The sheets of a report for those of the companies that have it.
    fn sheets(
        &self,
        codes: &[&String],
        year: i32,
        report: Report,
        step: &mut dyn FnMut(),
    ) -> Result<HashMap<String, Sheet>, Trouble> {
        let mut all = HashMap::new();
        for part in codes.chunks(MOST) {
            let codes: Vec<&str> = part.iter().map(|code| code.as_str()).collect();
            let (codes, report) = (codes.join(","), report.code());
            let query = format!("&corp_code={codes}&bsns_year={year}&reprt_code={report}");
            match self.list::<Line>("fnlttMultiAcnt.json", &query) {
                Ok(lines) => all.extend(sheets(&lines)),
                Err(Trouble::Empty) => {}
                Err(trouble) => return Err(trouble),
            }
            step();
        }
        Ok(all)
    }

    /// What belongs to the shareholders of a company by the report of this day.
    pub fn owned(&self, company: &str, end: NaiveDate) -> Result<Owned, Trouble> {
        let all = [Report::Annual, Report::Third, Report::Half, Report::First];
        // Few have business years that don't end in December.
        let Some(report) = all.into_iter().find(|r| r.month() == end.month()) else {
            return Ok(Owned::whole(end));
        };
        let rows = self.rows(company, end.year(), report, true)?;
        Ok(Owned::of(&rows, end))
    }

    /// The companies with these stocks. `companies` are their numbers by the codes of stocks.
    pub fn everybody(
        &self,
        companies: &HashMap<String, String>,
        today: NaiveDate,
        progress: &mut dyn FnMut(f32),
    ) -> Result<HashMap<String, Measured>, Trouble> {
        let numbers = |stocks: &[String]| -> Vec<&String> {
            stocks.iter().filter_map(|s| companies.get(s)).collect()
        };
        // Nobody knows before how many have which report. It was about this many requests.
        let whole = (companies.len() as f32 / MOST as f32 * 7.6).max(1.0);
        let mut done = 0.0;
        let mut step = || {
            done += 1.0;
            progress(done / whole);
        };
        let mut all = HashMap::new();
        let mut left: Vec<String> = companies.keys().cloned().collect();
        left.sort();
        // The last annual report comes out in March.
        for year in [today.year() - 1, today.year() - 2] {
            let annual = self.sheets(&numbers(&left), year, Report::Annual, &mut step)?;
            left.retain(|stock| !annual.contains_key(stock));
            if annual.is_empty() {
                continue;
            }
            let mut stocks: Vec<String> = annual.keys().cloned().collect();
            stocks.sort();
            let old = self.sheets(&numbers(&stocks), year - 3, Report::Annual, &mut step)?;
            let (mut current, mut before) = (HashMap::new(), HashMap::new());
            for report in [Report::Third, Report::Half, Report::First] {
                let found = self.sheets(&numbers(&stocks), year + 1, report, &mut step)?;
                let (with, rest): (Vec<_>, Vec<_>) =
                    stocks.into_iter().partition(|s| found.contains_key(s));
                before.extend(self.sheets(&numbers(&with), year, report, &mut step)?);
                current.extend(found);
                stocks = rest;
            }
            for (stock, sheet) in &annual {
                let reports = Reports {
                    annual: sheet,
                    current: current.get(stock),
                    before: before.get(stock),
                    old: old.get(stock),
                };
                all.extend(measured(reports).map(|found| (stock.clone(), found)));
            }
        }
        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(stock: &str, of: &str, name: &str, when: &str, amounts: [&str; 4]) -> Line {
        let [
            thstrm_amount,
            thstrm_add_amount,
            frmtrm_amount,
            frmtrm_add_amount,
        ] = amounts.map(str::to_owned);
        Line {
            stock_code: stock.into(),
            fs_div: of.into(),
            account_nm: name.into(),
            thstrm_dt: when.into(),
            thstrm_amount,
            thstrm_add_amount,
            frmtrm_amount,
            frmtrm_add_amount,
            currency: "KRW".into(),
        }
    }

    #[test]
    fn a_company_counts_with_its_subsidiaries() {
        let year = "2026.01.01 ~ 2026.09.30";
        let day = "2026.09.30 현재";
        let found = sheets(&[
            line("000010", "OFS", "매출액", year, ["1", "3", "1", "2"]),
            line("000010", "CFS", "매출액", year, ["10", "1,030", "9", "20"]),
            line("000010", "CFS", "자본총계", day, ["500", "", "400", ""]),
            line("000010", "OFS", "자본총계", day, ["5", "", "4", ""]),
            line(
                "000020",
                "OFS",
                "당기순이익(손실)",
                year,
                ["-7", "-9", "1", "2"],
            ),
        ]);
        let whole = &found["000010"];
        assert_eq!(whole.revenue, [Some(1030.0), Some(20.0)]);
        assert_eq!(whole.equity, Some(500.0));
        assert_eq!(whole.end, NaiveDate::from_ymd_opt(2026, 9, 30));
        assert_eq!(found["000020"].income, [Some(-9.0), Some(2.0)]);
    }

    #[test]
    fn other_shareholders_of_subsidiaries_dont_count() {
        let row = |statement: &str, id: &str, name: &str, amount: &str| Row {
            sj_div: statement.into(),
            account_id: id.into(),
            account_nm: name.into(),
            thstrm_amount: amount.into(),
            ..Row::default()
        };
        let end = NaiveDate::from_ymd_opt(2026, 9, 30).unwrap();
        let owners = "ifrs-full_ProfitLossAttributableToOwnersOfParent";
        let mut rows = vec![
            row("IS", "ifrs-full_ProfitLoss", "당기순이익", "100"),
            row("IS", owners, "지배기업 소유주지분", "40"),
            row("BS", "ifrs-full_Equity", "자본총계", "1,000"),
        ];
        let owned = Owned::of(&rows, end);
        assert_eq!((owned.income, owned.equity), (0.4, 1.0));
        let mut company = Measured {
            income: Some(200.0),
            ..Measured::new(end)
        };
        owned.apply(&mut company);
        assert_eq!(company.income, Some(80.0));
        // They lose and the others gain.
        rows[1].thstrm_amount = "-40".into();
        assert_eq!(Owned::of(&rows, end), Owned::whole(end));
    }

    #[test]
    fn twelve_months_are_joined_from_reports() {
        let sheet = |end: &str, now: f64, then: f64| Sheet {
            end: end.parse().ok(),
            income: [Some(now), Some(then)],
            revenue: [Some(now * 10.0), Some(then * 10.0)],
            ..Sheet::default()
        };
        let annual = sheet("2025-12-31", 100.0, 80.0);
        let current = sheet("2026-09-30", 90.0, 70.0);
        let before = sheet("2025-09-30", 70.0, 50.0);
        let old = sheet("2022-12-31", 12.5, 1.0);
        let mut reports = Reports {
            annual: &annual,
            current: Some(&current),
            before: Some(&before),
            old: Some(&old),
        };
        let found = measured(reports).unwrap();
        assert_eq!(found.income, Some(120.0));
        assert_eq!(found.income_before, Some(100.0));
        assert_eq!(found.long_growth, Some(1.0));
        assert_eq!(Some(found.end), current.end);
        // A report from before the last year tells nothing new.
        reports.current = Some(&before);
        assert_eq!(measured(reports).unwrap().income, Some(100.0));
    }
}
