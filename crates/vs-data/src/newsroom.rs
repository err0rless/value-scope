//! Collects news all the time, without asking anyone too often.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

pub use vs_core::now;
use vs_core::{
    Command, Event, Link, Origin, Sector, Source, Stock, Symbol, Theme, Topic, TradeMode, tr,
};

use crate::http::{Failure, Http, agent};
use crate::news::{
    Article, Interest, company, feeds, rank, read, search, search_sector, search_theme,
};
use crate::{Emit, Input};

const FEEDS_EVERY: Duration = Duration::from_secs(5 * 60);
const BETWEEN_SEARCHES: Duration = Duration::from_millis(1500);
/// Every field is searched for that often.
const SECTORS_EVERY: Duration = Duration::from_secs(30 * 60);
/// Every part of the economy, where that is searched for.
const THEMES_EVERY: Duration = Duration::from_secs(15 * 60);
/// After Google refuses.
const REST: Duration = Duration::from_secs(30 * 60);
/// Without an answer there may be no internet, which comes back soon.
const SHORT_REST: Duration = Duration::from_secs(60);
/// So that a busy market doesn't become a flood of requests.
const MOST_PER_TOPIC: usize = 30;

#[derive(Default)]
struct Room {
    stocks: HashMap<Symbol, Stock>,
    real: Vec<(Symbol, String)>,
    paper: Vec<(Symbol, String)>,
    /// What is held on paper belongs to the samples.
    is_sample: bool,
    watched: Vec<Symbol>,
    notable: Vec<(Symbol, String)>,
    open: Option<Symbol>,
    /// What each place had last.
    articles: HashMap<String, Vec<Article>>,
    /// When each company was searched for.
    searched: HashMap<String, Instant>,
    /// Since when nothing is searched for, and for how long.
    resting: Option<(Instant, Duration)>,
    has_changed: bool,
}

impl Room {
    fn take(&mut self, input: Input) {
        match input {
            Input::Command(Command::Open(symbol)) => self.open = Some(symbol),
            Input::Command(Command::Refresh) => {
                // Not the searches of the last minute.
                self.searched
                    .retain(|_, at| at.elapsed() < Duration::from_secs(60));
            }
            Input::Seen(Event::Stock(stock)) => {
                let is_new = self.stocks.insert(stock.symbol.clone(), stock).is_none();
                self.has_changed |= is_new;
            }
            Input::Seen(Event::Portfolio(portfolio)) => {
                if portfolio.mode == TradeMode::Paper {
                    self.is_sample = portfolio.origin == Origin::Sample;
                }
                let held = portfolio
                    .holdings
                    .into_iter()
                    .map(|h| (h.symbol, h.name))
                    .collect();
                let list = match portfolio.mode {
                    TradeMode::Live => &mut self.real,
                    TradeMode::Paper => &mut self.paper,
                };
                // Prices change all the time, the stocks seldom.
                if *list != held {
                    *list = held;
                    self.has_changed = true;
                }
            }
            Input::Seen(Event::NoAccount) => {
                self.real.clear();
                if self.is_sample {
                    self.paper.clear();
                }
                self.has_changed = true;
            }
            Input::Seen(Event::Watched(watched)) => {
                self.watched = watched;
                self.has_changed = true;
            }
            Input::Seen(Event::Notable(notable)) => {
                let notable = notable.into_iter().map(|n| (n.symbol, n.name)).collect();
                if self.notable != notable {
                    self.notable = notable;
                    self.has_changed = true;
                }
            }
            _ => {}
        }
    }

    /// Without duplicates. The first topic counts.
    fn interests(&self) -> Vec<Interest> {
        let held = if self.real.is_empty() {
            &self.paper
        } else {
            &self.real
        };
        let name = |symbol: &Symbol| self.stocks.get(symbol).map(|s| s.name.clone());
        let watched = self
            .watched
            .iter()
            .filter_map(|s| Some((s.clone(), name(s)?)));
        let open = self.open.iter().filter_map(|s| Some((s.clone(), name(s)?)));
        let all = (held.iter().cloned().map(|s| (s, Some(Topic::Holding))))
            .chain(watched.map(|s| (s, Some(Topic::Watched))))
            .chain(
                self.notable
                    .iter()
                    .cloned()
                    .map(|s| (s, Some(Topic::Notable))),
            )
            .chain(open.map(|s| (s, None)));
        let mut interests: Vec<Interest> = Vec::new();
        for ((symbol, name), topic) in all {
            let is_known = interests.iter().any(|i| i.symbol == symbol);
            let count = interests.iter().filter(|i| i.topic == topic).count();
            if !is_known && count < MOST_PER_TOPIC {
                let name = company(&symbol, &name);
                interests.push(Interest {
                    symbol,
                    name,
                    topic,
                });
            }
        }
        interests
    }

    /// The part of the economy to search for now, with what to ask. None where feeds tell enough.
    fn due_theme(&self) -> Option<(String, String)> {
        let is_due = |theme: &Theme| {
            let at = self.searched.get(theme.name());
            at.is_none_or(|at| at.elapsed() > THEMES_EVERY)
        };
        let theme = Theme::ALL.into_iter().find(is_due)?;
        Some((search_theme(theme)?, theme.name().to_owned()))
    }

    /// The field to search for when no company is waiting: the longest overdue.
    fn due_sector(&self) -> Option<Sector> {
        let overdue = Sector::ALL.into_iter().filter_map(|sector| {
            let late = match self.searched.get(sector.name()) {
                Some(at) => at.elapsed().checked_sub(SECTORS_EVERY)?,
                None => Duration::MAX,
            };
            Some((late, sector))
        });
        // The first of equals.
        let next = overdue.rev().max_by_key(|(late, _)| *late);
        next.map(|(_, sector)| sector)
    }

    /// The company to search for now: the one on screen first, then the longest overdue.
    fn due(&self, interests: &[Interest]) -> Option<String> {
        let waits = |interest: &Interest| {
            let minutes = match interest.topic {
                _ if Some(&interest.symbol) == self.open.as_ref() => 5,
                Some(Topic::Holding) => 10,
                Some(Topic::Watched) => 15,
                _ => 30,
            };
            let every = Duration::from_secs(minutes * 60);
            match self.searched.get(&interest.name) {
                Some(at) => at.elapsed().checked_sub(every),
                None => Some(Duration::MAX),
            }
        };
        let overdue = interests.iter().filter_map(|i| Some((waits(i)?, i)));
        // The first of equals, so holdings come before the rest.
        let next = overdue
            .rev()
            .max_by_key(|(late, i)| (Some(&i.symbol) == self.open.as_ref(), *late));
        next.map(|(_, i)| i.name.clone())
    }

    fn may_search(&self) -> bool {
        self.resting
            .is_none_or(|(since, rest)| since.elapsed() > rest)
    }

    /// Takes what came of a search.
    fn learn(&mut self, name: String, found: Result<Vec<Article>, Failure>) {
        let now = Instant::now();
        let rest = match &found {
            Ok(_) | Err(Failure::Malformed) => None,
            Err(Failure::Status(_)) => Some(REST),
            Err(Failure::Offline) => Some(SHORT_REST),
        };
        self.resting = rest.map(|rest| (now, rest));
        // Who got no answer has to ask again.
        if !matches!(found, Err(Failure::Offline)) {
            self.searched.insert(name.clone(), now);
        }
        if let Ok(articles) = found {
            self.articles.insert(name, articles);
            self.has_changed = true;
        }
    }

    /// Lets go of what nobody is interested in any more. It is searched for again once
    /// somebody is.
    fn tidy(&mut self, interests: &[Interest]) {
        let is_wanted = |place: &str| {
            place.starts_with("https://")
                || Sector::ALL.iter().any(|sector| sector.name() == place)
                || Theme::ALL.iter().any(|theme| theme.name() == place)
                || interests.iter().any(|i| i.name == *place)
        };
        self.articles.retain(|place, _| is_wanted(place));
        self.searched.retain(|place, _| is_wanted(place));
    }
}

pub fn run(inbox: &Receiver<Input>, emit: &Emit) {
    let http = Http::new();
    let agent = agent("");
    let mut room = Room::default();
    let mut feeds_at: Option<Instant> = None;
    let mut is_connected = None;
    emit(Event::Link(Source::News, Link::Connecting));
    loop {
        match inbox.recv_timeout(BETWEEN_SEARCHES) {
            Ok(input) => {
                if matches!(input, Input::Command(Command::Refresh)) {
                    feeds_at = None;
                }
                room.take(input);
                while let Ok(input) = inbox.try_recv() {
                    room.take(input);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }

        if feeds_at.is_none_or(|at| at.elapsed() > FEEDS_EVERY) {
            feeds_at = Some(Instant::now());
            let mut answered = 0;
            for feed in feeds() {
                // One that fails keeps its old articles.
                if let Ok(bytes) = http.get(feed.url, &agent) {
                    answered += 1;
                    let articles = read(&bytes, &feed.publisher, feed.is_official);
                    room.articles.insert(feed.url.into(), articles);
                    room.has_changed = true;
                }
            }
            if is_connected != Some(answered > 0) {
                is_connected = Some(answered > 0);
                let link = if answered > 0 {
                    Link::Connected
                } else {
                    // The screen says itself that there are no news.
                    Link::Failed(tr!("인터넷 연결을 확인해 주세요.").into())
                };
                emit(Event::Link(Source::News, link));
            }
        }

        let interests = room.interests();
        let company = room.due(&interests).map(|name| (search(&name), name));
        let sector = || {
            let sector = room.due_sector()?;
            Some((search_sector(sector), sector.name().to_owned()))
        };
        let wanted = || room.due_theme().or(company).or_else(sector);
        if room.may_search()
            && let Some((url, name)) = wanted()
        {
            let found = http.get(&url, &agent);
            let found = found.map(|bytes| read(&bytes, tr!("Google 뉴스"), false));
            room.learn(name, found);
        }

        if room.has_changed {
            room.has_changed = false;
            room.tidy(&interests);
            let articles: Vec<Article> = room.articles.values().flatten().cloned().collect();
            if !articles.is_empty() {
                emit(Event::News(rank(&articles, &interests, now())));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use vs_core::{Currency, Portfolio, sample};

    use super::*;

    fn stock(symbol: &str, name: &str) -> Input {
        Input::Seen(Event::Stock(Stock {
            symbol: Symbol::new(symbol),
            name: name.into(),
            market: "KOSPI".into(),
            currency: Currency::Krw,
            shares_outstanding: None,
            is_etf: false,
        }))
    }

    #[test]
    fn the_stock_on_screen_is_searched_first_and_each_one_only_once() {
        let mut room = Room::default();
        room.take(stock("000010", "가나"));
        room.take(stock("000020", "다라"));
        let both = ["000010", "000020"].map(Symbol::new).to_vec();
        room.take(Input::Seen(Event::Watched(both)));
        assert_eq!(room.due(&room.interests()).as_deref(), Some("가나"));
        room.take(Input::Command(Command::Open(Symbol::new("000020"))));
        assert_eq!(room.due(&room.interests()).as_deref(), Some("다라"));
        for name in ["가나", "다라"] {
            room.searched.insert(name.into(), Instant::now());
        }
        assert_eq!(room.due(&room.interests()), None);
    }

    #[test]
    fn a_stock_that_is_opened_again_is_searched_for_again() {
        let mut room = Room::default();
        room.take(stock("000010", "가나"));
        room.take(stock("000020", "다라"));
        let open = |room: &mut Room, code: &str| {
            room.take(Input::Command(Command::Open(Symbol::new(code))));
        };
        open(&mut room, "000010");
        room.learn("가나".into(), Ok(Vec::new()));
        assert_eq!(room.due(&room.interests()), None);
        // Its articles go with it.
        open(&mut room, "000020");
        room.tidy(&room.interests());
        assert!(room.articles.is_empty());
        open(&mut room, "000010");
        assert_eq!(room.due(&room.interests()).as_deref(), Some("가나"));
    }

    #[test]
    fn a_search_without_an_answer_is_made_again() {
        let mut room = Room::default();
        room.take(stock("000010", "가나"));
        room.take(Input::Command(Command::Open(Symbol::new("000010"))));
        room.learn("가나".into(), Err(Failure::Offline));
        assert_eq!(room.due(&room.interests()).as_deref(), Some("가나"));
        assert!(!room.may_search());
        let rest = |room: &Room| room.resting.map(|(_, rest)| rest);
        assert_eq!(rest(&room), Some(SHORT_REST));
        // Who refuses gets more time, and then others have their turn.
        room.learn("가나".into(), Err(Failure::Status(429)));
        assert_eq!(room.due(&room.interests()), None);
        assert_eq!(rest(&room), Some(REST));
        room.learn("가나".into(), Ok(Vec::new()));
        assert!(room.may_search());
    }

    #[test]
    fn nobody_reads_about_the_samples_once_they_are_over() {
        let paper = |origin| {
            let held = Portfolio {
                mode: TradeMode::Paper,
                origin,
                ..sample::portfolio(&HashMap::new())
            };
            Input::Seen(Event::Portfolio(held))
        };
        let mut room = Room::default();
        room.take(paper(Origin::Sample));
        assert!(!room.interests().is_empty());
        room.take(Input::Seen(Event::NoAccount));
        assert!(room.interests().is_empty());
        // What is traded on paper at real prices stays when the account changes.
        room.take(paper(Origin::Live));
        room.take(Input::Seen(Event::NoAccount));
        assert!(!room.interests().is_empty());
    }

    #[test]
    fn new_prices_alone_change_nothing() {
        let quotes = HashMap::new();
        let mut room = Room::default();
        room.take(Input::Seen(Event::Portfolio(sample::portfolio(&quotes))));
        room.has_changed = false;
        room.take(Input::Seen(Event::Portfolio(sample::portfolio(&quotes))));
        assert!(!room.has_changed);
    }
}
