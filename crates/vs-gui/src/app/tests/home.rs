//! The first page: nothing on it tells what the user owns, and everything on it leads to where
//! there is more.

use std::cmp::Reverse;

use vs_core::{News, sample};

use super::hidden::telling;
use super::tour::TOUR;
use super::*;

const INDICATORS: [&str; 6] = [
    "S&P 500",
    "나스닥 100",
    "반도체",
    "코스피",
    "달러/원",
    "미국 국채 10년",
];

impl Hand {
    /// The whole name of a control that begins with that.
    fn named(&self, start: &str) -> String {
        let names = self.names().into_iter();
        let mut names = names.filter(|name| name.starts_with(start));
        let name = names.next();
        name.unwrap_or_else(|| panic!("nothing has a name that begins with {start}"))
    }

    /// Where that text stands.
    pub(super) fn stands(&self, wanted: &str) -> Pos2 {
        let words = self.words();
        let word = words.iter().find(|(text, _)| text == wanted);
        word.unwrap_or_else(|| panic!("{wanted} isn't there")).1
    }
}

/// The user has exactly those stocks that are on the page anyway.
fn own_what_is_watched(hand: &mut Hand) {
    let store = &hand.app().store;
    let both = [&store.account_portfolio, &store.paper_portfolio];
    let mut events = Vec::new();
    for mut portfolio in both.into_iter().flatten().cloned() {
        let watched = store.watched.iter().cycle();
        for (holding, symbol) in portfolio.holdings.iter_mut().zip(watched) {
            holding.symbol = symbol.clone();
            holding.name = store.name(symbol).to_owned();
        }
        events.push(vs_core::Event::Portfolio(portfolio));
    }
    events.into_iter().for_each(|e| hand.engine.push(e));
}

fn own_nothing(hand: &mut Hand) {
    let store = &mut hand.app().store;
    (store.account_portfolio, store.paper_portfolio) = (None, None);
    store.orders.clear();
    store.rules.clear();
}

/// Whoever looks over the shoulder of the user learns nothing: the page is the same for
/// everybody, also with the strangest numbers.
#[test]
fn nothing_tells_what_the_user_owns() {
    let changes = [
        ("much more", Hand::enrich as fn(&mut Hand)),
        ("what is watched", own_what_is_watched),
        ("hidden amounts", Hand::switch),
        ("nothing", own_nothing),
    ];
    for world in [World::Sample, World::Live, World::Extreme] {
        let mut hand = Hand::new(world);
        hand.play("page 홈; gone; rest");
        let amounts = hand.amounts();
        assert!(amounts.len() > 20, "{world:?}: {amounts:?}");
        assert_eq!(telling(hand.texts(), &amounts), [""; 0], "{world:?}");
        assert_eq!(telling(hand.heard(), &amounts), [""; 0], "{world:?}");
        let (painted, heard) = (hand.painted(), hand.heard());
        for (what, change) in changes {
            change(&mut hand);
            hand.rest();
            assert_eq!(hand.heard(), heard, "{world:?}, {what}");
            assert!(hand.painted() == painted, "{world:?}, {what}");
        }
    }
}

/// Nor do the words, whatever is known. The page of the news may say why one of them matters to
/// the user, and here the same ones are for everybody.
#[test]
fn no_word_is_about_the_account() {
    const WORDS: [&str; 9] = [
        "보유",
        "자산",
        "평가금액",
        "손익",
        "수익",
        "단가",
        "주문 가능",
        "예수금",
        "잔고",
    ];
    let stops = TOUR.iter().filter(|(name, ..)| name.contains("home"));
    let stops: Vec<_> = stops.collect();
    assert!(stops.len() > 7, "{}", stops.len());
    for (name, world, script) in stops {
        let mut hand = Hand::new(*world);
        hand.play(script);
        assert_eq!(hand.app().page, Page::Home);
        for text in hand.texts().into_iter().chain(hand.heard()) {
            let found = WORDS.iter().find(|word| text.contains(*word));
            assert_eq!(found, None, "{name}: {text}");
        }
    }
    let mut hand = Hand::new(World::Sample);
    hand.play("page 뉴스; click 종목별; rest");
    assert!(hand.texts().iter().any(|text| text.contains("보유")));
}

/// At the top of that page, where it is large, also if the page has been left at its end.
#[test]
fn an_indicator_opens_on_the_page_of_the_markets() {
    let mut hand = Hand::new(World::Sample);
    for (i, name) in INDICATORS.into_iter().enumerate() {
        hand.play("page 시장; scroll -99; page 홈");
        let label = hand.named(&format!("{name} "));
        let value = label.strip_prefix(name).unwrap().trim();
        assert!(hand.texts().iter().any(|text| text == value), "{label}");
        // With the keyboard as well.
        match i % 2 {
            0 => hand.click(&label),
            _ => hand.play(&format!("enter {label}")),
        }
        assert_eq!(hand.app().page, Page::Market, "{name}");
        hand.rest();
        // Right below the words for both parts of the page.
        let at = hand.stands(name);
        assert!(at.x < 50.0 && at.y < 80.0, "{name} is at {at:?}");
    }
}

/// The same as on their own page, in the same order.
#[test]
fn the_most_important_news_open_in_the_browser() {
    let mut news = sample::news();
    for (i, news) in news.iter_mut().enumerate() {
        news.url = format!("https://example.com/{i}");
    }
    let mut hand = Hand::new(World::Sample);
    hand.engine.push(vs_core::Event::News(news.clone()));
    hand.rest();
    news.sort_by_key(|n| (Reverse(n.importance), Reverse(n.at)));
    let names = hand.names();
    let shown: Vec<&News> = news.iter().filter(|n| names.contains(&n.title)).collect();
    assert_eq!(shown, news[..6].iter().collect::<Vec<_>>());
    let places = shown.iter().map(|news| hand.place(&news.title));
    let places: Vec<(f32, f32)> = places.map(|place| (place.top(), place.left())).collect();
    assert!(places.is_sorted(), "{places:?}");
    for news in shown {
        hand.click(&news.title);
        assert_eq!(hand.opened(), [news.url.as_str()]);
        assert_eq!(hand.app().page, Page::Home);
    }
    hand.click("뉴스 모두 보기");
    assert_eq!(hand.app().page, Page::News);
}

#[test]
fn a_watched_stock_opens_and_an_empty_list_says_how_to_fill_it() {
    const EMPTY: &str = "관심 있는 종목의 별을 누르면 여기에 모입니다.";
    let mut hand = Hand::new(World::Sample);
    hand.click("테슬라 관심 종목");
    assert_eq!(hand.app().page, Page::Stock);
    assert_eq!(hand.app().symbol, Some(Symbol::new("TSLA")));
    hand.play("page 홈");
    assert!(!hand.has(EMPTY));
    hand.click("관심 종목 찾기");
    assert!(hand.app().search.is_some());
    hand.play("key Escape; rest");
    hand.engine.push(vs_core::Event::Watched(Vec::new()));
    hand.rest();
    assert!(hand.has(EMPTY));
    hand.click("종목 찾기");
    assert!(hand.app().search.is_some());
}

/// Names stand where they will be from the first frame on, and the values come to them one
/// after the other.
#[test]
fn nothing_moves_when_the_prices_arrive() {
    const WAITS: &str = "시세를 받고 있습니다.";
    for size in [crate::LEAST, [1360.0, 860.0], [1920.0, 1200.0]] {
        let mut hand = Hand::with(World::Empty, size, 1.0, None);
        hand.play("markets awaited");
        let places = |hand: &Hand| {
            let names = ["증시", "주요 뉴스", "관심 종목"].into_iter();
            let names = names.chain(INDICATORS);
            names.map(|name| hand.stands(name)).collect::<Vec<_>>()
        };
        let before = places(&hand);
        assert!(hand.has(WAITS));
        // What offices publish doesn't wait for the broker.
        let mut yields = sample::indicators();
        yields.retain(|indicator| indicator.id == "US_10Y");
        hand.engine.push(vs_core::Event::Indicators(yields));
        hand.rest();
        assert!(hand.has("미국 국채 10년 4.14%") && hand.has("S&P 500 알 수 없음"));
        assert!(hand.has(WAITS));
        assert_eq!(places(&hand), before, "{size:?}");
        hand.play("markets closed");
        assert!(hand.has("S&P 500과 코스피가 모두 올랐습니다"));
        assert!(!hand.has(WAITS));
        assert_eq!(places(&hand), before, "{size:?}");
    }
}

/// Without an answer nothing waits for one.
#[test]
fn a_lost_connection_is_said_once_and_leads_to_the_settings() {
    for (world, title, button) in [
        (
            World::Broken,
            "토스증권에 연결하지 못했습니다",
            "연결 설정 보기",
        ),
        (World::Empty, "내 토스증권을 연결해 주세요", "토스증권 연결"),
    ] {
        let mut hand = Hand::new(world);
        let texts = hand.texts();
        let titles = texts.iter().filter(|text| *text == title);
        assert_eq!(titles.count(), 1, "{world:?}: {texts:?}");
        // There is nothing to say about any of them.
        assert!(!hand.has(INDICATORS[0]), "{world:?}");
        hand.click(button);
        assert_eq!(hand.app().page, Page::Settings);
    }
}

/// Once for the whole page, or at each part that isn't real.
#[test]
fn samples_are_marked_where_they_are() {
    let marks = |hand: &Hand| hand.texts().iter().filter(|t| *t == "예시").count();
    assert_eq!(marks(&Hand::new(World::Sample)), 1);
    // The prices of the stocks are real there.
    let mut hand = Hand::new(World::Live);
    assert_eq!(marks(&hand), 2);
    let mut indicators = sample::indicators();
    indicators.iter_mut().for_each(|i| i.origin = Origin::Live);
    hand.engine.push(vs_core::Event::Indicators(indicators));
    hand.rest();
    assert_eq!(marks(&hand), 1);
    let mut news = sample::news();
    news.iter_mut().for_each(|n| n.origin = Origin::Live);
    hand.engine.push(vs_core::Event::News(news));
    hand.rest();
    assert_eq!(marks(&hand), 0);
}
