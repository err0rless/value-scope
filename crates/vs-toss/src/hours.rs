//! When the markets trade, and which day it is for them.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use serde_json::Value;
use vs_core::{Country, MarketHours, Session, Time, tr, trf};

use crate::wire::{Fields, clock, seoul};

/// Strategies of the broker run one to two hours before the close.
const DAILY_RULES: Duration = Duration::minutes(90);
/// Amounts and parts of a share can't be ordered in the last hour.
const LAST_PARTS: Duration = Duration::hours(1);

/// The time on a clock in New York.
pub fn new_york(at: Time) -> NaiveDateTime {
    let utc = at.naive_utc();
    let sunday = |month: u32, nth: u32, hour: u32| {
        let first = NaiveDate::from_ymd_opt(utc.year(), month, 1)?;
        let days = (7 - first.weekday().num_days_from_sunday()) % 7 + 7 * (nth - 1);
        (first + Duration::days(days.into())).and_hms_opt(hour, 0, 0)
    };
    // From the second Sunday of March to the first one of November, always at 2:00.
    let is_summer = match (sunday(3, 2, 7), sunday(11, 1, 6)) {
        (Some(start), Some(end)) => start <= utc && utc < end,
        _ => false,
    };
    utc - Duration::hours(if is_summer { 4 } else { 5 })
}

/// The trading day a moment belongs to. An American one lasts from 20:00 to 20:00 in New
/// York and carries the date on which it ends, so it runs past midnight in Korea.
pub fn trading_date(country: Country, at: Time) -> NaiveDate {
    match country {
        Country::Kr => at.with_timezone(&seoul()).date_naive(),
        Country::Us => (new_york(at) + Duration::hours(4)).date(),
    }
}

/// The day that the limits count for. It changes at 8:00 in Korea, after the American
/// trading day and before the Korean one. At midnight the amount of a day could be spent
/// twice in one American session.
pub fn limit_day(at: Time) -> NaiveDate {
    (at.with_timezone(&seoul()) - Duration::hours(8)).date_naive()
}

pub fn name(session: Session) -> &'static str {
    match session {
        Session::Day => tr!("데이마켓", "Day market"),
        Session::Pre => tr!("프리마켓", "Pre-market"),
        Session::Regular => tr!("정규장", "Regular session"),
        Session::After => tr!("애프터마켓", "After-hours"),
        Session::Closed => tr!("휴장", "Closed"),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The trading day.
    pub date: NaiveDate,
    pub session: Session,
    pub start: Time,
    pub end: Time,
}

impl Part {
    fn has(&self, at: Time) -> bool {
        self.start <= at && at < self.end
    }
}

/// The sessions of the last, this and the next trading day, oldest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Calendar {
    parts: Vec<Part>,
    /// All trading days that it knows, oldest first.
    days: Vec<NaiveDate>,
}

impl Calendar {
    pub fn read(result: &Value, country: Country) -> Option<Self> {
        let (mut parts, mut days) = (Vec::new(), Vec::new());
        for key in ["previousBusinessDay", "today", "nextBusinessDay"] {
            let Some(day) = result.field(key) else {
                continue;
            };
            let Some(date) = day.date("date") else {
                continue;
            };
            let sessions = match country {
                Country::Kr => day.field("integrated"),
                Country::Us => Some(day),
            };
            let before = parts.len();
            for (key, session) in [
                ("dayMarket", Session::Day),
                ("preMarket", Session::Pre),
                ("regularMarket", Session::Regular),
                ("afterMarket", Session::After),
            ] {
                let part = sessions.and_then(|s| s.field(key));
                if let Some(part) = part
                    && let (Some(start), Some(end)) = (part.time("startTime"), part.time("endTime"))
                {
                    parts.push(Part {
                        date,
                        session,
                        start,
                        end,
                    });
                }
            }
            if parts.len() > before {
                days.push(date);
            }
        }
        parts.sort_by_key(|p| p.start);
        days.sort();
        // Without any session it tells nothing, not even that the market is closed.
        (!parts.is_empty()).then_some(Self { parts, days })
    }

    /// Whether it says anything about this moment. An old one doesn't.
    pub fn covers(&self, at: Time) -> bool {
        let (first, last) = (self.parts.first(), self.parts.last());
        first.is_some_and(|p| p.start <= at) && last.is_some_and(|p| at < p.end)
    }

    pub fn part(&self, at: Time) -> Option<&Part> {
        self.parts.iter().find(|p| p.has(at))
    }

    pub fn next(&self, at: Time) -> Option<&Part> {
        self.parts.iter().find(|p| at < p.start)
    }

    fn regular(&self, at: Time) -> Option<&Part> {
        self.part(at).filter(|p| p.session == Session::Regular)
    }

    pub fn is_regular(&self, at: Time) -> bool {
        self.regular(at).is_some()
    }

    /// Amounts of money and parts of a share are only taken for a part of the session.
    pub fn takes_parts(&self, at: Time) -> bool {
        self.regular(at).is_some_and(|p| at < p.end - LAST_PARTS)
    }

    /// The trading day whose daily rules are due now.
    pub fn daily_rules(&self, at: Time) -> Option<NaiveDate> {
        let part = self.regular(at)?;
        (at >= part.end - DAILY_RULES).then_some(part.date)
    }

    /// The regular session of the last trading day before this one.
    pub fn regular_before(&self, date: NaiveDate) -> Option<&Part> {
        let parts = self.parts.iter().rev();
        parts
            .filter(|p| p.session == Session::Regular)
            .find(|p| p.date < date)
    }

    /// Whether the trading day before this one is known.
    pub fn knows_before(&self, date: NaiveDate) -> bool {
        self.days.iter().any(|d| *d < date) && self.days.iter().any(|d| *d >= date)
    }

    pub fn state(&self, country: Country, at: Time) -> MarketHours {
        let (session, until) = match self.part(at) {
            Some(part) => (part.session, Some(part.end)),
            None => (Session::Closed, self.next(at).map(|p| p.start)),
        };
        MarketHours {
            country,
            session,
            until,
        }
    }

    /// Why nothing can be ordered now.
    pub fn closed(&self, country: Country, at: Time) -> Option<String> {
        if self.part(at).is_some() {
            return None;
        }
        let market = match country {
            Country::Us => tr!("미국", "US"),
            Country::Kr => tr!("한국", "Korean"),
        };
        let next = self.next(at).map(|p| {
            let (name, start) = (name(p.session), clock(p.start));
            trf!(" {start}에 {name}이 열립니다.", " Next: {name}, {start}.")
        });
        let next = next.unwrap_or_default();
        Some(trf!(
            "지금은 {market} 시장이 열려 있지 않습니다.{next}",
            "The {market} market isn't open now.{next}"
        ))
    }
}

#[cfg(test)]
pub mod tests {
    use chrono::DateTime;
    use serde_json::json;

    use super::*;

    pub fn at(text: &str) -> Time {
        DateTime::parse_from_rfc3339(text)
            .unwrap()
            .with_timezone(&seoul())
    }

    fn date(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    /// As the API describes an American trading day in summer.
    fn american(day: &str, next: &str) -> Value {
        let part = |from: String, to: String| json!({"startTime": from, "endTime": to});
        json!({"date": day,
            "dayMarket": part(format!("{day}T09:00:00+09:00"), format!("{day}T16:50:00+09:00")),
            "preMarket": part(format!("{day}T17:00:00+09:00"), format!("{day}T22:30:00+09:00")),
            "regularMarket": part(format!("{day}T22:30:00+09:00"), format!("{next}T05:00:00+09:00")),
            "afterMarket": part(format!("{next}T05:00:00+09:00"), format!("{next}T07:00:00+09:00"))})
    }

    fn summer() -> Calendar {
        // The third is a holiday, the fourth and fifth are a weekend.
        let result = json!({
            "previousBusinessDay": american("2026-07-02", "2026-07-03"),
            "today": {"date": "2026-07-03", "dayMarket": null, "preMarket": null,
                "regularMarket": null, "afterMarket": null},
            "nextBusinessDay": american("2026-07-06", "2026-07-07"),
        });
        Calendar::read(&result, Country::Us).unwrap()
    }

    #[test]
    fn new_york_changes_its_clock_twice_a_year() {
        for (utc, local) in [
            ("2026-03-08T06:59:59Z", "2026-03-08T01:59:59"),
            ("2026-03-08T07:00:00Z", "2026-03-08T03:00:00"),
            ("2026-11-01T05:59:59Z", "2026-11-01T01:59:59"),
            ("2026-11-01T06:00:00Z", "2026-11-01T01:00:00"),
            ("2027-01-01T05:00:00Z", "2027-01-01T00:00:00"),
            // A March that starts on a Sunday, and a November as well.
            ("2020-03-08T07:00:00Z", "2020-03-08T03:00:00"),
            ("2020-11-01T06:00:00Z", "2020-11-01T01:00:00"),
        ] {
            assert_eq!(new_york(at(utc)), local.parse().unwrap(), "{utc}");
        }
    }

    #[test]
    fn an_american_trading_day_runs_past_midnight_in_korea() {
        let day = |text| trading_date(Country::Us, at(text));
        // In summer it starts at 9:00 in Korea and in winter at 10:00.
        for (moment, expected) in [
            ("2026-07-02T08:59:00+09:00", "2026-07-01"),
            ("2026-07-02T09:00:00+09:00", "2026-07-02"),
            ("2026-07-02T23:59:00+09:00", "2026-07-02"),
            ("2026-07-03T04:59:00+09:00", "2026-07-02"),
            ("2026-12-10T09:59:00+09:00", "2026-12-09"),
            ("2026-12-10T10:00:00+09:00", "2026-12-10"),
            ("2026-12-11T05:59:00+09:00", "2026-12-10"),
        ] {
            assert_eq!(day(moment), date(expected), "{moment}");
        }
        let korean = trading_date(Country::Kr, at("2026-07-03T00:01:00+09:00"));
        assert_eq!(korean, date("2026-07-03"));
    }

    #[test]
    fn no_session_is_split_between_two_days_of_limits() {
        // Summer: regular from 22:30 to 5:00, over at 7:00. Winter: an hour later.
        for (session, expected) in [
            (["2026-07-02T09:00", "2026-07-03T06:59"], "2026-07-02"),
            (["2026-12-10T10:00", "2026-12-11T07:59"], "2026-12-10"),
            // Korean, from the pre-market to the end of the after-market.
            (["2026-07-02T08:00", "2026-07-02T19:59"], "2026-07-02"),
        ] {
            for moment in session {
                let moment = format!("{moment}:00+09:00");
                assert_eq!(limit_day(at(&moment)), date(expected), "{moment}");
            }
        }
        assert_eq!(
            limit_day(at("2026-07-03T08:00:00+09:00")),
            date("2026-07-03")
        );
    }

    #[test]
    fn a_holiday_has_no_session_and_says_when_it_goes_on() {
        let calendar = summer();
        let now = at("2026-07-03T22:30:00+09:00");
        assert!(calendar.covers(now));
        assert_eq!(calendar.part(now), None);
        let why = calendar.closed(Country::Us, now).unwrap();
        assert!(why.contains("7월 6일 09:00에 데이마켓이 열립니다"), "{why}");
        let state = calendar.state(Country::Us, now);
        assert_eq!(state.session, Session::Closed);
        assert_eq!(state.until, Some(at("2026-07-06T09:00:00+09:00")));
    }

    #[test]
    fn sessions_end_on_the_second_and_gaps_are_closed() {
        let calendar = summer();
        let session = |text| calendar.state(Country::Us, at(text)).session;
        assert_eq!(session("2026-07-02T16:49:59+09:00"), Session::Day);
        assert_eq!(session("2026-07-02T16:50:00+09:00"), Session::Closed);
        assert_eq!(session("2026-07-02T17:00:00+09:00"), Session::Pre);
        assert_eq!(session("2026-07-03T00:00:00+09:00"), Session::Regular);
        assert_eq!(session("2026-07-03T05:00:00+09:00"), Session::After);
        assert!(!calendar.covers(at("2026-07-07T07:00:00+09:00")));
        assert!(!calendar.covers(at("2026-07-02T08:59:59+09:00")));
    }

    #[test]
    fn parts_of_a_share_are_taken_until_an_hour_before_the_close() {
        let calendar = summer();
        let takes = |text| calendar.takes_parts(at(text));
        assert!(!takes("2026-07-02T22:29:59+09:00"));
        assert!(takes("2026-07-02T22:30:00+09:00"));
        assert!(takes("2026-07-03T03:59:59+09:00"));
        assert!(!takes("2026-07-03T04:00:00+09:00"));
    }

    #[test]
    fn daily_rules_are_due_before_the_close_on_the_american_date() {
        let calendar = summer();
        let due = |text| calendar.daily_rules(at(text));
        assert_eq!(due("2026-07-03T03:29:00+09:00"), None);
        // Already the third in Korea.
        assert_eq!(due("2026-07-03T03:30:00+09:00"), Some(date("2026-07-02")));
        assert_eq!(due("2026-07-03T05:00:00+09:00"), None);
    }

    #[test]
    fn the_day_before_skips_holidays() {
        let calendar = summer();
        let before = calendar.regular_before(date("2026-07-06")).unwrap();
        assert_eq!(before.date, date("2026-07-02"));
        assert!(calendar.knows_before(date("2026-07-06")));
        assert!(!calendar.knows_before(date("2026-07-02")));
    }

    #[test]
    fn korean_hours_come_from_the_integrated_market() {
        let day = json!({"date": "2026-03-25", "integrated": {
            "preMarket": null,
            "regularMarket": {"startTime": "2026-03-25T09:00:00+09:00",
                "endTime": "2026-03-25T15:30:00+09:00"}}});
        let result = json!({"today": day, "nextBusinessDay": {"date": "2026-03-26",
            "integrated": null}});
        let calendar = Calendar::read(&result, Country::Kr).unwrap();
        assert!(calendar.is_regular(at("2026-03-25T09:00:00+09:00")));
        assert!(calendar.part(at("2026-03-25T08:30:00+09:00")).is_none());
        assert!(Calendar::read(&json!({"today": {"date": "2026-03-25"}}), Country::Kr).is_none());
        assert!(Calendar::read(&json!("<html>"), Country::Us).is_none());
    }
}
