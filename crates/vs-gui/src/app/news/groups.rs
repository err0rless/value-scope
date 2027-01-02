//! Which articles belong together: those about the whole market by their theme, those about a
//! field of business by that field, and those that name a stock by that stock.

use std::cmp::Reverse;
use std::collections::HashSet;

use vs_core::{Country, News, Scope, Sector, Store, Symbol, Theme, tr};

/// The page is about one of these at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Part {
    #[default]
    Market,
    Fields,
    Stocks,
}

/// What comes first, among the groups as well as in them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    Importance,
    Time,
}

/// What all articles of a group are about.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum About {
    /// Not every article about the whole market has one.
    Theme(Option<Theme>),
    Field(Sector),
    Stock(Symbol),
}

impl About {
    pub fn name<'a>(&'a self, store: &'a Store) -> &'a str {
        match self {
            Self::Theme(Some(theme)) => theme.name(),
            Self::Theme(None) => tr!("그 밖", "Other"),
            Self::Field(sector) => sector.name(),
            Self::Stock(symbol) => store.name(symbol),
        }
    }

    fn tie(&self, store: &Store) -> Option<Tie> {
        let Self::Stock(symbol) = self else {
            return None;
        };
        let mut held = store.portfolio().into_iter().flat_map(|p| &p.holdings);
        Some(match held.any(|holding| holding.symbol == *symbol) {
            true => Tie::Held,
            false if store.is_watched(symbol) => Tie::Watched,
            false => Tie::Other,
        })
    }
}

/// What a stock is to the user, the nearest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tie {
    Held,
    Watched,
    Other,
}

impl Tie {
    pub fn name(self) -> &'static str {
        match self {
            Self::Held => tr!("보유", "Held"),
            Self::Watched => tr!("관심", "Watched"),
            Self::Other => tr!("그 밖", "Other"),
        }
    }

    /// What several of them are called.
    pub fn title(self) -> &'static str {
        match self {
            Self::Held => tr!("보유 종목", "Holdings"),
            Self::Watched => tr!("관심 종목", "Watchlist"),
            Self::Other => tr!("그 밖의 종목", "Other stocks"),
        }
    }
}

/// Articles that belong together. The first one is the one to read if there is time for only
/// one.
#[derive(Clone, Debug)]
pub struct Group<'a> {
    pub about: About,
    /// If it is about a stock.
    pub tie: Option<Tie>,
    pub news: Vec<&'a News>,
}

impl Group<'_> {
    pub fn empty(store: &Store, about: About) -> Self {
        Self {
            tie: about.tie(store),
            about,
            news: Vec::new(),
        }
    }

    /// Whether the user has the stock, or watches it.
    pub fn is_own(&self) -> bool {
        matches!(self.tie, Some(Tie::Held | Tie::Watched))
    }

    /// That of its most important article.
    pub fn importance(&self) -> u8 {
        let all = self.news.iter().map(|news| news.importance);
        all.max().unwrap_or(0)
    }
}

/// What comes first has less.
fn rank(news: &News, order: Order) -> [i64; 2] {
    let importance = -i64::from(news.importance);
    // Nobody knows how new it is, so it isn't the newest one.
    let age = news.at.map_or(i64::MAX, |at| -at.timestamp());
    match order {
        Order::Importance => [importance, age],
        Order::Time => [age, importance],
    }
}

/// All there is, whatever it is about.
pub fn ranked(store: &Store, order: Order) -> Vec<&News> {
    let mut list: Vec<&News> = store.news.iter().collect();
    list.sort_by_key(|news| rank(news, order));
    list
}

/// The groups of a part, without those that nobody writes about. The one with the article that
/// comes first is the first one. Stocks of the user come before others, and American ones
/// before Korean ones.
pub fn of(store: &Store, part: Part, order: Order) -> Vec<Group<'_>> {
    let mut groups: Vec<Group> = Vec::new();
    for news in ranked(store, order) {
        let about: Vec<About> = match part {
            Part::Market if news.scope == Scope::Market => vec![About::Theme(news.theme)],
            Part::Fields if news.scope == Scope::Sector => {
                news.sectors.iter().copied().map(About::Field).collect()
            }
            // Whatever an article is about, it may name a stock as well.
            Part::Stocks => news.symbols.iter().cloned().map(About::Stock).collect(),
            Part::Market | Part::Fields => Vec::new(),
        };
        for about in about {
            let known = groups.iter().position(|group| group.about == about);
            let at = known.unwrap_or_else(|| {
                groups.push(Group::empty(store, about));
                groups.len() - 1
            });
            // An article may name the same one twice.
            let list = &mut groups[at].news;
            if list.last().is_none_or(|last| last.id != news.id) {
                list.push(news);
            }
        }
    }
    groups.sort_by_cached_key(|group| {
        let is_korean = match &group.about {
            About::Stock(symbol) => symbol.country() == Country::Kr,
            _ => false,
        };
        let is_rest = group.about == About::Theme(None);
        let first = rank(group.news[0], order);
        let count = Reverse(group.news.len());
        (group.tie, is_rest, is_korean, first, count)
    });
    groups
}

/// The group with the article to read first. If some are about stocks of the user, it is one of
/// those.
pub fn leading<'a, 'b>(groups: &'b [Group<'a>], order: Order) -> Option<&'b Group<'a>> {
    let has_own = groups.iter().any(Group::is_own);
    let groups = groups.iter().filter(|group| group.is_own() == has_own);
    let ranked = groups.filter_map(|group| Some((rank(group.news.first()?, order), group)));
    let first = ranked.min_by_key(|(rank, _)| *rank);
    first.map(|(_, group)| group)
}

/// How many articles they have, each counted once.
pub fn count(groups: &[Group]) -> usize {
    let all = groups.iter().flat_map(|group| &group.news);
    let ids: HashSet<&str> = all.map(|news| &*news.id).collect();
    ids.len()
}

/// What is shown of a group as long as it isn't opened.
pub struct Extract<'a, 'b> {
    pub group: &'b Group<'a>,
    pub news: Vec<&'a News>,
    /// The page doesn't have all of it.
    pub has_more: bool,
}

/// The first articles of each group. None is there twice: neither `first`, which is on the page
/// already, nor one that belongs to several groups. A group with nothing else isn't there.
pub fn extracts<'a, 'b>(groups: &'b [Group<'a>], first: Option<&News>) -> Vec<Extract<'a, 'b>> {
    const MOST: usize = 3;
    let mut shown: HashSet<&str> = first.map(|news| &*news.id).into_iter().collect();
    let mut extracts: Vec<Extract> = Vec::new();
    for group in groups {
        let others = group.news.iter().filter(|news| !shown.contains(&*news.id));
        let news: Vec<&News> = others.take(MOST).copied().collect();
        if !news.is_empty() {
            shown.extend(news.iter().map(|news| &*news.id));
            extracts.push(Extract {
                group,
                news,
                has_more: false,
            });
        }
    }
    for extract in &mut extracts {
        let mut all = extract.group.news.iter();
        extract.has_more = all.any(|news| !shown.contains(&*news.id));
    }
    extracts
}

#[cfg(test)]
mod tests {
    use vs_core::chrono::Duration;
    use vs_core::sample::{self, SampleService};
    use vs_core::{Event, Service};

    use super::*;

    /// An article that is so many minutes old.
    fn article(id: &str, importance: u8, minutes: i64, scope: Scope) -> News {
        News {
            id: id.into(),
            at: Some(sample::now() - Duration::minutes(minutes)),
            importance,
            scope,
            theme: None,
            sectors: Vec::new(),
            symbols: Vec::new(),
            ..sample::news().remove(0)
        }
    }

    fn market(id: &str, importance: u8, minutes: i64, theme: Option<Theme>) -> News {
        let news = article(id, importance, minutes, Scope::Market);
        News { theme, ..news }
    }

    fn naming(id: &str, importance: u8, scope: Scope, symbols: &[&str]) -> News {
        News {
            symbols: symbols.iter().map(|s| Symbol::new(*s)).collect(),
            ..article(id, importance, 10, scope)
        }
    }

    /// The user of the samples has AAPL and 005930 among others, and watches NVDA and 035420.
    fn store(news: Vec<News>) -> Store {
        let mut store = Store::default();
        for event in SampleService::new().poll() {
            store.apply(event);
        }
        store.apply(Event::News(news));
        store
    }

    fn names(groups: &[Group], store: &Store) -> Vec<String> {
        let of = |group: &Group| {
            let ids: Vec<&str> = group.news.iter().map(|n| &*n.id).collect();
            format!("{}: {}", group.about.name(store), ids.join(" "))
        };
        groups.iter().map(of).collect()
    }

    fn leader<'a>(groups: &[Group<'a>]) -> Option<&'a str> {
        leading(groups, Order::Importance).map(|group| &*group.news[0].id)
    }

    #[test]
    fn the_group_with_the_most_important_article_comes_first() {
        let store = store(vec![
            market("a", 50, 1, Some(Theme::Trade)),
            market("b", 90, 300, None),
            market("c", 80, 200, Some(Theme::Rates)),
            market("d", 70, 30, Some(Theme::Trade)),
            naming("e", 99, Scope::Company, &["AAPL"]),
        ]);
        let groups = of(&store, Part::Market, Order::Importance);
        // What has no theme is the rest, and that comes last.
        assert_eq!(names(&groups, &store), ["금리: c", "무역: d a", "그 밖: b"]);
        assert_eq!(count(&groups), 4);
        assert_eq!(leader(&groups), Some("b"));
        let groups = of(&store, Part::Market, Order::Time);
        assert_eq!(names(&groups, &store), ["무역: a d", "금리: c", "그 밖: b"]);
    }

    #[test]
    fn an_article_about_two_fields_is_in_both_but_counts_once() {
        let mut both = article("a", 80, 5, Scope::Sector);
        both.sectors = vec![Sector::Cars, Sector::Chips, Sector::Cars];
        let mut chips = article("b", 60, 5, Scope::Sector);
        chips.sectors = vec![Sector::Chips];
        let mut company = naming("c", 90, Scope::Company, &["AAPL"]);
        company.sectors = vec![Sector::Software];
        let store = store(vec![both, chips, company]);
        let groups = of(&store, Part::Fields, Order::Importance);
        assert_eq!(names(&groups, &store), ["반도체: a b", "자동차: a"]);
        assert_eq!(count(&groups), 2);
        // On the page it is there once as well.
        let shown = extracts(&groups, None);
        assert_eq!(shown.len(), 1);
        assert!(!shown[0].has_more);
    }

    #[test]
    fn stocks_of_the_user_come_first_wherever_they_are_named() {
        let store = store(vec![
            naming("a", 95, Scope::Company, &["AMZN"]),
            naming("b", 90, Scope::Sector, &["NVDA", "035420"]),
            naming("c", 40, Scope::Market, &["005930", "AAPL"]),
            naming("d", 70, Scope::Company, &["005930", "005930"]),
        ]);
        let groups = of(&store, Part::Stocks, Order::Importance);
        let expected = [
            "애플: c",
            "삼성전자: d c",
            "엔비디아: b",
            "NAVER: b",
            "아마존: a",
        ];
        assert_eq!(names(&groups, &store), expected);
        let ties: Vec<Tie> = groups.iter().filter_map(|group| group.tie).collect();
        let expected = [Tie::Held, Tie::Held, Tie::Watched, Tie::Watched, Tie::Other];
        assert_eq!(ties, expected);
        // The most important one of theirs, whichever stock it is about.
        assert_eq!(leader(&groups), Some("b"));
    }

    #[test]
    fn the_others_lead_if_none_is_of_the_user() {
        let store = store(vec![
            naming("a", 30, Scope::Company, &["AMZN"]),
            naming("b", 50, Scope::Company, &["068270"]),
        ]);
        let groups = of(&store, Part::Stocks, Order::Importance);
        assert_eq!(names(&groups, &store), ["아마존: a", "셀트리온: b"]);
        assert_eq!(leader(&groups), Some("b"));
        assert_eq!(leader(&[]), None);
        let empty = Group::empty(&store, About::Stock(Symbol::new("AAPL")));
        assert_eq!(leader(&[empty]), None);
    }

    #[test]
    fn a_few_of_each_group_are_shown_and_none_twice() {
        let trade = |id: &str, importance| market(id, importance, 5, Some(Theme::Trade));
        let store = store(vec![
            trade("a", 90),
            trade("b", 80),
            trade("c", 70),
            trade("d", 60),
            trade("e", 50),
            market("f", 40, 5, Some(Theme::Rates)),
        ]);
        let groups = of(&store, Part::Market, Order::Importance);
        let ids = |extract: &Extract| -> Vec<String> {
            extract.news.iter().map(|n| n.id.clone()).collect()
        };
        let shown = extracts(&groups, Some(groups[0].news[0]));
        assert_eq!(shown.len(), 2);
        assert_eq!(ids(&shown[0]), ["b", "c", "d"]);
        assert!(shown[0].has_more);
        assert_eq!(ids(&shown[1]), ["f"]);
        assert!(!shown[1].has_more);
        // The only article of a group is the large one already.
        assert_eq!(extracts(&groups, Some(groups[1].news[0])).len(), 1);
    }

    #[test]
    fn what_has_no_time_is_never_the_newest() {
        let mut unknown = market("a", 90, 0, Some(Theme::Rates));
        unknown.at = None;
        let store = store(vec![unknown, market("b", 20, 4000, Some(Theme::Rates))]);
        let ids = |order| -> Vec<&str> {
            let all = ranked(&store, order).into_iter();
            all.map(|news| &*news.id).collect()
        };
        assert_eq!(ids(Order::Time), ["b", "a"]);
        assert_eq!(ids(Order::Importance), ["a", "b"]);
    }
}
