//! What both sides know a part of.

use std::collections::HashMap;

use vs_core::{Event, Filing, Indicator, News, Notable, Origin, Reason, ReasonKind, Symbol, tr};

/// News below this don't make a stock notable.
const IMPORTANT: u8 = 45;

#[derive(Default)]
pub struct Merge {
    /// Of the broker, such as a suspended stock.
    notices: HashMap<Symbol, Vec<Filing>>,
    filings: HashMap<Symbol, Vec<Filing>>,
    /// Of the broker, without the news.
    notable: Vec<Notable>,
    news: Vec<News>,
    /// Live prices of the broker, and what offices publish once a day or month.
    traded: Vec<Indicator>,
    published: Vec<Indicator>,
}

impl Merge {
    pub fn broker(&mut self, event: Event) -> Vec<Event> {
        match event {
            Event::Filings(symbol, notices) => {
                self.notices.insert(symbol.clone(), notices);
                // Otherwise it would look as if there were no other filings.
                if self.filings.contains_key(&symbol) {
                    vec![self.all_filings(symbol)]
                } else {
                    Vec::new()
                }
            }
            Event::Notable(notable) => {
                self.notable = notable;
                vec![self.all_notable()]
            }
            Event::Indicators(indicators) => {
                self.traded = indicators;
                vec![self.all_indicators()]
            }
            // The research knows better.
            Event::News(_)
            | Event::Fundamentals(_)
            | Event::Fund(_)
            | Event::Payouts(_)
            | Event::Yearly(_)
            | Event::NoFundamentals(..) => Vec::new(),
            other => vec![other],
        }
    }

    pub fn research(&mut self, event: Event) -> Vec<Event> {
        match event {
            Event::Filings(symbol, filings) => {
                self.filings.insert(symbol.clone(), filings);
                let mut events = vec![self.all_filings(symbol.clone())];
                if self.notable.iter().any(|n| n.symbol == symbol) {
                    events.push(self.all_notable());
                }
                events
            }
            Event::News(news) => {
                self.news = news.clone();
                let mut events = vec![Event::News(news)];
                if !self.notable.is_empty() {
                    events.push(self.all_notable());
                }
                events
            }
            Event::Indicators(indicators) => {
                self.published = indicators;
                vec![self.all_indicators()]
            }
            other => vec![other],
        }
    }

    /// Of two that are both real the one of the broker is newer, but it knows fewer days.
    fn all_indicators(&self) -> Event {
        let mut all = self.published.clone();
        for traded in &self.traded {
            let Some(known) = all.iter_mut().find(|i| i.id == traded.id) else {
                all.push(traded.clone());
                continue;
            };
            if traded.origin == Origin::Live {
                let published = std::mem::replace(known, traded.clone());
                known.extend(&published);
            }
        }
        all.sort_by_key(Indicator::rank);
        Event::Indicators(all)
    }

    fn all_filings(&self, symbol: Symbol) -> Event {
        let parts = [self.notices.get(&symbol), self.filings.get(&symbol)];
        let mut all: Vec<Filing> = parts.into_iter().flatten().flatten().cloned().collect();
        // The sort keeps the order of equals, so notices come first on a day.
        all.sort_by_key(|f| std::cmp::Reverse(f.date));
        Event::Filings(symbol, all)
    }

    fn all_notable(&self) -> Event {
        let mut notable = self.notable.clone();
        for stock in &mut notable {
            let has = |stock: &Notable, kind| stock.reasons.iter().any(|r| r.kind == kind);
            let about = |n: &&News| n.symbols.contains(&stock.symbol) && n.importance >= IMPORTANT;
            // Sorted by importance.
            if !has(stock, ReasonKind::News)
                && let Some(news) = self.news.iter().find(about)
            {
                let text = news.title.clone();
                stock.reasons.push(Reason {
                    kind: ReasonKind::News,
                    text,
                });
            }
            let newest = self.filings.get(&stock.symbol).into_iter().flatten();
            let critical = newest.filter(|f| f.is_critical).max_by_key(|f| f.date);
            if !has(stock, ReasonKind::Filing)
                && let Some(filing) = critical
            {
                let day = filing.date.format(tr!("%m.%d"));
                let text = format!("{} ({day})", filing.title);
                stock.reasons.push(Reason {
                    kind: ReasonKind::Filing,
                    text,
                });
            }
        }
        Event::Notable(notable)
    }
}

#[cfg(test)]
mod tests {
    use vs_core::{Language, Origin, sample, speak_here};

    use super::*;

    #[test]
    fn notices_wait_for_filings_and_stay_with_them() {
        let symbol = sample::stocks()[0].symbol.clone();
        let filings = sample::filings(&symbol);
        let mut notice = filings[0].clone();
        notice.source = "토스증권".into();
        let mut merge = Merge::default();
        assert!(
            merge
                .broker(Event::Filings(symbol.clone(), vec![notice.clone()]))
                .is_empty()
        );
        for _ in 0..2 {
            let events = merge.research(Event::Filings(symbol.clone(), filings.clone()));
            let [Event::Filings(_, all)] = events.as_slice() else {
                panic!("{events:?}");
            };
            assert_eq!(all.len(), filings.len() + 1);
            assert!(all.contains(&notice));
            assert!(all.is_sorted_by_key(|f| std::cmp::Reverse(f.date)));
        }
    }

    #[test]
    fn important_news_become_a_reason_once() {
        let mut merge = Merge::default();
        let mut stock = sample::notable().remove(0);
        stock.reasons.retain(|r| r.kind != ReasonKind::News);
        merge.broker(Event::Notable(vec![stock.clone()]));
        let mut news = sample::news().remove(0);
        news.symbols = vec![stock.symbol.clone()];
        news.importance = 90;
        news.origin = Origin::Live;
        for _ in 0..2 {
            let events = merge.research(Event::News(vec![news.clone()]));
            let Event::Notable(all) = &events[1] else {
                panic!("{events:?}");
            };
            let reasons = all[0].reasons.iter().filter(|r| r.kind == ReasonKind::News);
            assert_eq!(reasons.count(), 1);
        }
    }

    #[test]
    fn a_filing_becomes_a_reason_with_its_day() {
        for (language, day) in [
            (Language::Korean, " (01.02)"),
            (Language::English, " (Jan 2)"),
        ] {
            speak_here(language);
            let mut merge = Merge::default();
            let mut stock = sample::notable().remove(0);
            stock.reasons.clear();
            merge.broker(Event::Notable(vec![stock.clone()]));
            let mut filing = sample::filings(&Symbol::new("AAPL")).remove(0);
            filing.is_critical = true;
            filing.date = "2027-01-02".parse().unwrap();
            let events = merge.research(Event::Filings(stock.symbol, vec![filing]));
            let Event::Notable(all) = &events[1] else {
                panic!("{events:?}");
            };
            let reason = &all[0].reasons[0].text;
            assert!(reason.ends_with(day), "{reason}");
        }
    }

    #[test]
    fn of_two_rates_the_newer_real_one_is_shown() {
        let of = |id: &str, days: std::ops::RangeInclusive<u32>, value: i64, origin| {
            let day = |d| vs_core::chrono::NaiveDate::from_ymd_opt(2026, 7, d).unwrap();
            let values: Vec<_> = days.map(|d| (day(d), value.into())).collect();
            Indicator::of(id, &values, None, "", origin).unwrap()
        };
        let shown = |events: Vec<Event>| match events.as_slice() {
            [Event::Indicators(all)] => all.clone(),
            other => panic!("{other:?}"),
        };
        let mut merge = Merge::default();
        let sample = of("USDKRW", 1..=9, 1, Origin::Sample);
        let fund = of("SPY", 1..=9, 1, Origin::Sample);
        merge.broker(Event::Indicators(vec![fund, sample]));
        let daily = of("USDKRW", 1..=8, 2, Origin::Live);
        let yields = of("US_10Y", 1..=8, 4, Origin::Live);
        let all = shown(merge.research(Event::Indicators(vec![yields, daily.clone()])));
        let ids: Vec<&str> = all.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["SPY", "USDKRW", "US_10Y"]);
        assert_eq!(all[1], daily);

        let live = of("USDKRW", 7..=9, 3, Origin::Live);
        let all = shown(merge.broker(Event::Indicators(vec![live.clone()])));
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].value, all[0].date), (live.value, live.date));
        let values: Vec<f32> = all[0].history.iter().map(|(_, value)| *value).collect();
        assert_eq!(values, [2., 2., 2., 2., 2., 2., 3., 3., 3.]);
        assert_eq!(all[0].trend, values);

        // Without a connection only the daily one is left.
        let all = shown(merge.broker(Event::Indicators(Vec::new())));
        assert_eq!(all[0], daily);
    }

    #[test]
    fn prices_pass_unchanged_and_made_up_news_of_the_broker_dont() {
        let mut merge = Merge::default();
        let quote = sample::quote(&sample::stocks()[0].symbol).unwrap();
        assert_eq!(merge.broker(Event::Quote(quote)).len(), 1);
        assert!(merge.broker(Event::News(sample::news())).is_empty());
    }
}
