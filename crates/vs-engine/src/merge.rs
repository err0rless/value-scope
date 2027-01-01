//! What both sides know a part of.

use std::collections::HashMap;

use vs_core::{Event, Filing, News, Notable, Reason, ReasonKind, Symbol};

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
            // The research knows better.
            Event::News(_) | Event::Fundamentals(_) | Event::NoFundamentals(..) => Vec::new(),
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
            other => vec![other],
        }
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
                let text = format!("{} ({})", filing.title, filing.date.format("%m.%d"));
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
    use vs_core::{Origin, sample};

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
    fn prices_pass_unchanged_and_made_up_news_of_the_broker_dont() {
        let mut merge = Merge::default();
        let quote = sample::quote(&sample::stocks()[0].symbol).unwrap();
        assert_eq!(merge.broker(Event::Quote(quote)).len(), 1);
        assert!(merge.broker(Event::News(sample::news())).is_empty());
    }
}
