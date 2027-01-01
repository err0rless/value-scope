//! The page of the news: what belongs together stands together, what the user has comes first,
//! and everything can be reached from there.

use std::collections::HashSet;

use eframe::egui::accesskit::Toggled;
use vs_core::{News, Scope, Theme, sample};

use super::*;

/// High enough for a whole page.
const TALL: [f32; 2] = [1360.0, 3400.0];

const LARGEST: &str = "[예시] 한국은행, 기준금리 동결… 물가 흐름 지켜보기로";

/// After that script, in a window with room for all of the page.
fn tall(script: &str) -> Hand {
    let mut hand = Hand::with(World::Sample, TALL, 1.0, None);
    hand.play(script);
    hand
}

impl Hand {
    /// The headlines on the page with where they stand, from top to bottom.
    pub(super) fn headlines(&mut self) -> Vec<(String, Pos2)> {
        let news = self.app().store.news.clone();
        let mut words = self.words();
        words.retain(|(text, _)| news.iter().any(|news| news.title == *text));
        words.sort_by(|(_, a), (_, b)| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        words
    }

    fn titles(&mut self) -> Vec<String> {
        let words = self.headlines().into_iter();
        words.map(|(title, _)| title).collect()
    }

    /// Everything that is chosen, as screen readers say it.
    pub(super) fn marked(&self) -> Vec<String> {
        let nodes = self.harness.query_all_by(|node| {
            let is_choice = node.role() == Role::RadioButton;
            is_choice && node.toggled() == Some(Toggled::True)
        });
        nodes
            .filter_map(|node| node.accesskit_node().label())
            .collect()
    }

    fn sees_all(&self, wanted: &[&str]) {
        let texts = self.texts();
        for wanted in wanted {
            let is_there = texts.iter().any(|text| text == wanted);
            assert!(is_there, "{wanted} isn't among {texts:?}");
        }
    }
}

/// The titles of all articles like that, in no order.
fn titles_of(is_wanted: impl Fn(&News) -> bool) -> HashSet<String> {
    let news = sample::news().into_iter().filter(is_wanted);
    news.map(|news| news.title).collect()
}

fn names(news: &News, symbol: &str) -> bool {
    news.symbols.contains(&Symbol::new(symbol))
}

/// The most important one is large, and no other one is there twice, also if it is about two
/// fields or names several stocks.
#[test]
fn every_headline_is_there_once() {
    for (part, first, groups) in [
        ("시장 전체", LARGEST, 8),
        ("분야별", "[예시] 반도체 수출 석 달 연속 증가", 6),
        ("종목별", "[예시] 반도체 수출 석 달 연속 증가", 12),
    ] {
        let mut hand = tall(&format!("page 뉴스; click {part}; rest"));
        let titles = hand.titles();
        assert_eq!(titles[0], first, "{part}");
        let different: HashSet<&String> = titles.iter().collect();
        assert_eq!(different.len(), titles.len(), "{part}: {titles:?}");
        assert!(titles.len() > groups, "{part}: {titles:?}");
        // No group has more than three of them.
        assert!(titles.len() <= 1 + 3 * groups, "{part}: {titles:?}");
    }
}

#[test]
fn the_group_with_the_most_important_article_comes_first() {
    let mut hand = tall("page 뉴스");
    // Each label ends with how many articles there are.
    let groups = |hand: &Hand, names: &[&str]| -> Vec<(f32, f32)> {
        let places = names.iter().map(|name| hand.place(name));
        places.map(|place| (place.top(), place.left())).collect()
    };
    let important = ["금리 뉴스 3건", "물가·경기 뉴스 1건", "무역 뉴스 8건"];
    assert!(groups(&hand, &important).is_sorted());
    hand.play("click 최신순; rest");
    let new = ["미국 증시 뉴스 4건", "금리 뉴스 3건", "무역 뉴스 8건"];
    assert!(groups(&hand, &new).is_sorted());
    assert_eq!(
        hand.titles()[0],
        "[예시] 뉴욕증시 혼조 마감… 기술주는 나흘 만에 반등"
    );
    assert_eq!(
        hand.marked(),
        ["시장 전체", "최신순", "모든 주제, 기사 21건"]
    );
}

#[test]
fn all_of_a_group_is_a_click_away_and_so_is_the_way_back() {
    let mut hand = tall("page 뉴스");
    let before = hand.headlines();
    let trade = titles_of(|news| news.theme == Some(Theme::Trade));
    for (way, back) in [
        ("무역 뉴스 모두 보기", "모든 주제 보기"),
        ("무역, 기사 8건", "모든 주제, 기사 21건"),
        // Who clicks on the part that is there wants all of it.
        ("무역, 기사 8건", "시장 전체"),
    ] {
        hand.play(&format!("click {way}; rest"));
        let titles = hand.titles();
        assert_eq!(titles.len(), trade.len(), "{way}: {titles:?}");
        assert_eq!(titles.into_iter().collect::<HashSet<_>>(), trade, "{way}");
        assert!(hand.marked().contains(&"무역, 기사 8건".into()), "{way}");
        assert!(!hand.has("금리 뉴스 3건"), "{way}");
        hand.play(&format!("click {back}; rest"));
        assert_eq!(hand.headlines(), before, "{back}");
    }
}

/// What is there is all there is, so nothing promises more.
#[test]
fn a_group_that_is_there_has_no_way_to_all_of_it() {
    let mut hand = tall("page 뉴스");
    assert!(hand.has("금리 뉴스 3건") && hand.has("무역 뉴스 모두 보기"));
    assert!(!hand.has("금리 뉴스 모두 보기"));
    // It can be looked at alone nevertheless.
    hand.play("click 환율, 기사 1건; rest");
    assert_eq!(hand.titles().len(), 1);
    hand.sees_all(&["환율", "다른 기사가 없습니다."]);
}

#[test]
fn the_part_is_remembered() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 뉴스; click 분야별; rest; click 최신순; rest; page 홈; page 뉴스");
    let chosen = ["분야별", "최신순", "모든 분야, 기사 17건"];
    assert_eq!(hand.marked(), chosen);
    hand.sees_all(&[
        "분야별 기사 수",
        "최근 기사 없음: 금융, 소비·유통, 건설·부동산",
    ]);
}

/// The tab leads to where the user has been. A link to all news doesn't end there, and that of a
/// stock leads to all about it.
#[test]
fn links_of_other_pages_lead_to_what_they_promise() {
    const ONLY: &str = "다른 기사가 없습니다.";
    let mut hand = Hand::new(World::Sample);
    hand.play("page 뉴스; click 환율, 기사 1건; rest; page 홈; page 뉴스; rest");
    hand.sees_all(&["환율", ONLY]);
    hand.play("page 홈; rest; click 뉴스 모두 보기");
    for _ in 0..SECOND / 2 {
        assert!(!hand.has(ONLY), "what was there before is there again");
        hand.steps(1);
    }
    assert_eq!(hand.marked()[2], "모든 주제, 기사 21건");
    hand.play("open 005930; rest; enter 삼성전자 뉴스 모두 보기; rest");
    assert!(hand.marked()[2].starts_with("삼성전자, 보유, "));
    let wanted = titles_of(|news| names(news, "005930"));
    assert_eq!(hand.titles().into_iter().collect::<HashSet<_>>(), wanted);
    hand.key(Modifiers::ALT, Key::ArrowLeft);
    hand.rest();
    assert_eq!(hand.app().page, Page::Stock);
    // Its own page has all about this one already.
    hand.play("open KO; rest; enter 전체 뉴스 보기; rest");
    assert_eq!(hand.marked()[2], "모든 종목, 기사 30건");
}

/// Those that the user has, those that they watch, and all others.
#[test]
fn stocks_of_the_user_come_first() {
    let mut hand = tall("page 뉴스; click 종목별; rest");
    let height = |hand: &Hand, name: &str| hand.place(name).center().y;
    let sections = ["보유 종목", "관심 종목", "그 밖의 종목"];
    let sections = sections.map(|name| height(&hand, name));
    assert!(sections.is_sorted(), "{sections:?}");
    let store = &hand.app().store;
    let held = &store.portfolio().unwrap().holdings;
    let held: Vec<Symbol> = held.iter().map(|h| h.symbol.clone()).collect();
    let (watched, named) = (store.watched.clone(), sample::news());
    let named: HashSet<Symbol> = named.into_iter().flat_map(|news| news.symbols).collect();
    for symbol in named {
        let name = hand.app().store.name(&symbol).to_owned();
        let y = height(&hand, &format!("{name} 종목 보기#1"));
        let at = sections.iter().filter(|top| **top < y).count();
        let wanted = match () {
            () if held.contains(&symbol) => 1,
            () if watched.contains(&symbol) => 2,
            () => 3,
        };
        // The one that the large article names is above all of them as well.
        let is_large = ["005930", "000660"].contains(&symbol.as_str());
        assert!(at == wanted || (is_large && at == 0), "{name}: {at}");
    }
}

/// Also those that are about the market or about a field and only name it.
#[test]
fn an_article_that_names_a_stock_is_found_there() {
    for symbol in ["005930", "AAPL", "NVDA"] {
        let mut hand = tall("page 뉴스; click 종목별; rest");
        let name = hand.app().store.name(&Symbol::new(symbol)).to_owned();
        hand.play(&format!("click {name}, ; rest"));
        let wanted = titles_of(|news| names(news, symbol));
        assert_eq!(hand.titles().into_iter().collect::<HashSet<_>>(), wanted);
        for scope in [Scope::Market, Scope::Company] {
            let titles = titles_of(|news| names(news, symbol) && news.scope == scope);
            assert!(!titles.is_empty(), "{symbol} has none about {scope:?}");
        }
    }
}

#[test]
fn a_stock_says_how_it_has_changed_and_opens() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 뉴스; click 종목별; rest");
    let rate = hand.app().store.quotes[&Symbol::new("AAPL")].change_rate();
    let rate = crate::format::signed_percent(rate.unwrap());
    let row = format!("애플, 보유, {rate}, 기사 3건");
    assert!(hand.has(&row), "{row}");
    hand.play(&format!("click {row}; rest"));
    hand.sees_all(&["애플", "보유"]);
    hand.click("애플 종목 보기");
    assert_eq!(hand.app().page, Page::Stock);
    assert_eq!(hand.app().symbol, Some(Symbol::new("AAPL")));
}

/// The index has a line for a few stocks, and a menu for the others. The one that is chosen
/// there gets a line as well.
#[test]
fn a_stock_without_a_line_is_in_the_menu() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 뉴스; click 종목별; rest");
    assert!(!hand.has("알테오젠, 관심"));
    hand.play("click 다른 종목 4개 보기; rest");
    assert!(hand.has("관심 종목") && hand.has("그 밖의 종목"));
    hand.play("click 알테오젠; rest");
    let chosen = hand.marked();
    assert!(chosen[2].starts_with("알테오젠, 관심, "), "{chosen:?}");
    let wanted = titles_of(|news| names(news, "196170"));
    assert_eq!(hand.titles().into_iter().collect::<HashSet<_>>(), wanted);
    // The keyboard gets there and back to where it was.
    hand.play("click 모든 종목 보기; rest; enter 다른 종목 4개 보기; rest; key Tab");
    assert_eq!(hand.focused(), "NAVER");
    hand.play("key Escape; rest");
    assert_eq!(hand.focused(), "다른 종목 4개 보기");
}

/// Somebody who neither has a stock nor watches one.
#[test]
fn without_stocks_of_their_own_the_others_are_there() {
    let mut hand = tall("page 뉴스; click 종목별; without stocks");
    for name in ["보유 종목", "그 밖의 종목"] {
        assert!(!hand.texts().iter().any(|text| text == name), "{name}");
    }
    hand.sees_all(&["보유 종목과 관심 종목의 뉴스가 있으면 맨 위에 표시합니다."]);
    assert!(hand.titles().len() > 20);
    // American ones come first.
    let (us, kr) = (
        hand.place("코카콜라 종목 보기"),
        hand.place("현대차 종목 보기"),
    );
    assert!((us.top(), us.left()) < (kr.top(), kr.left()));
}

#[test]
fn where_there_is_nothing_it_says_why() {
    const LOST: &str = "새 뉴스를 받지 못했습니다. ";
    for (world, script, wanted) in [
        (World::Empty, "page 뉴스", "아직 받은 뉴스가 없습니다"),
        (World::Broken, "page 뉴스", "뉴스를 받지 못했습니다"),
        (
            World::Broken,
            "page 뉴스; click 종목별",
            "뉴스를 받지 못했습니다",
        ),
        (
            World::Sample,
            "news market; page 뉴스; click 분야별",
            "분야별 뉴스가 아직 없습니다",
        ),
        (
            World::Sample,
            "news market; page 뉴스; click 종목별",
            "종목을 다룬 뉴스가 아직 없습니다",
        ),
        // Those from before are still there, and it says that they are old.
        (World::Sample, "page 뉴스; news lost", LARGEST),
        (World::Sample, "page 뉴스; news lost", LOST),
        (
            World::Sample,
            "news market; page 뉴스; click 분야별; news lost",
            LOST,
        ),
    ] {
        let mut hand = Hand::new(world);
        hand.play(&format!("{script}; rest"));
        let texts = hand.texts();
        let count = texts.iter().filter(|text| text.contains(wanted)).count();
        assert_eq!(count, 1, "{world:?}, {script}: {texts:?}");
        // All parts are there in any case.
        assert!(hand.has("시장 전체") && hand.has("분야별") && hand.has("종목별"));
    }
}

#[test]
fn a_single_article_stands_alone() {
    let mut hand = Hand::new(World::Sample);
    hand.play("news one; page 뉴스");
    assert_eq!(hand.titles(), [LARGEST]);
    // There is nothing to put in order, and no name without anything below it.
    assert!(!hand.has("최신순") && !hand.has("금리 뉴스 1건"));
    assert!(hand.has("금리, 기사 1건"));
}

/// The list changes every few minutes.
#[test]
fn what_was_chosen_stays_when_there_are_other_news() {
    let mut hand = tall("page 뉴스; click 분야별; rest; click 반도체, 기사 7건; rest");
    let mut news = sample::news();
    let chips = news.iter().find(|n| n.scope == Scope::Sector).unwrap();
    news.push(News {
        id: "another".into(),
        title: "[예시] 또 하나".into(),
        ..chips.clone()
    });
    hand.engine.push(vs_core::Event::News(news));
    hand.rest();
    assert!(hand.marked().contains(&"반도체, 기사 8건".into()));
    assert_eq!(hand.titles().len(), 8);
    // Nobody is taken away from where they are when the last article goes.
    hand.play("news market");
    hand.sees_all(&["이 분야의 최근 기사가 없습니다", "반도체"]);
    assert_eq!(hand.titles(), [""; 0]);
    hand.play("click 모든 분야 보기; rest");
    hand.sees_all(&["분야별 뉴스가 아직 없습니다"]);
}

/// Something else that is chosen is there to be seen, and so the answer goes.
#[test]
fn a_briefing_gives_way_to_what_is_chosen() {
    const SHOWS: &str = "브리핑 닫기";
    for choice in [
        "분야별",
        "시장 전체",
        "무역, 기사 8건",
        "모든 주제, 기사 21건",
    ] {
        let mut hand = Hand::new(World::Sample);
        hand.play("page 뉴스; answer 9 briefing; read briefing; run 400");
        assert!(hand.has(SHOWS) && !hand.has("AI로 내 종목 브리핑"));
        // It stands where the large article was, which is among the others now.
        hand.play(&format!("click {choice}; rest"));
        assert!(!hand.has(SHOWS), "{choice}");
        assert!(hand.has("AI로 내 종목 브리핑"), "{choice}");
    }
    let mut hand = Hand::new(World::Sample);
    hand.play("page 뉴스; answer 9 briefing; read briefing; run 400; page 홈; page 뉴스");
    assert!(hand.has(SHOWS), "it is gone after another page");
    hand.play("click 최신순; rest");
    assert!(hand.has(SHOWS), "it is gone because of another order");
}

/// Hundreds of articles cost no more than what one sees of them.
#[test]
fn only_what_is_near_is_laid_out() {
    for script in [
        "page 뉴스",
        "page 뉴스; click 분야별",
        "page 뉴스; click 종목별",
        "page 뉴스; click 종목별; rest; scroll -30",
        "page 뉴스; click 국내 증시, 기사 13건",
    ] {
        let mut hand = Hand::new(World::Extreme);
        hand.play(&format!("{script}; rest"));
        assert_eq!(hand.app().store.news.len(), 300);
        let count = hand.controls().len();
        assert!((20..150).contains(&count), "{script}: {count}");
    }
}

/// Rows that are far away aren't there yet, but the focus gets to all of them.
#[test]
fn the_keyboard_gets_to_the_last_article() {
    let wanted = tall("page 뉴스; click 종목별; rest").titles();
    let mut missing: HashSet<String> = wanted.into_iter().collect();
    let mut hand = Hand::new(World::Sample);
    hand.play("page 뉴스; click 종목별; rest; focus 다른 종목 4개 보기");
    for _ in 0..100 {
        missing.remove(&hand.focused());
        hand.key(Modifiers::NONE, Key::Tab);
        hand.steps(3);
    }
    assert!(missing.is_empty(), "{missing:?}");
}
