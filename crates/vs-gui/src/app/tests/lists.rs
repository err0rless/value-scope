//! The order of what the user has and watches. They make it by pulling stocks and countries, or
//! with the keyboard, and nothing else changes it.

use eframe::egui::{TouchDeviceId, TouchId, TouchPhase, pos2, vec2};
use vs_core::rust_decimal::dec;
use vs_core::{Currency, Decimal, Holding, Portfolio, sample};

use super::*;
use crate::choices::tests::Folder;

/// One of the two lists, as it is as long as nobody has moved anything.
struct Known {
    page: &'static str,
    /// What the names of its rows end with.
    end: &'static str,
    /// Of a row.
    height: f32,
    us: &'static [&'static str],
    kr: &'static [&'static str],
}

const OWNED: Known = Known {
    page: "계좌",
    end: " 상세 보기",
    height: 46.0,
    us: &["애플", "마이크로소프트", "코카콜라"],
    kr: &["삼성전자", "현대차", "SK하이닉스"],
};
const WATCHED: Known = Known {
    page: "홈",
    end: " 관심 종목",
    height: 62.0,
    us: &["엔비디아", "테슬라"],
    kr: &["NAVER", "알테오젠"],
};
const BOTH: [Known; 2] = [OWNED, WATCHED];

const US: &str = "미국 순서 바꾸기";
const KR: &str = "국내 순서 바꾸기";
const BY_VALUE: &str = "평가금액순으로 정렬";
/// What the name of a country says about itself.
const EXPLAINED: &str = "끌어서 순서 바꾸기 · Alt+↑, Alt+↓";

impl Known {
    fn open(&self) -> Hand {
        let mut hand = Hand::new(World::Sample);
        self.show(&mut hand);
        hand
    }

    /// Goes to where all of it can be seen in the least window.
    fn show(&self, hand: &mut Hand) {
        hand.play(&format!("page {}; move 1 300; wheel -99; rest", self.page));
    }

    fn row(&self, stock: &str) -> String {
        format!("{stock}{}", self.end)
    }

    /// The same list with its first stock one place further down.
    fn swapped(&self) -> Vec<&'static str> {
        let mut all = [self.us, self.kr].concat();
        all.swap(0, 1);
        all
    }
}

/// What the broker says of some shares that cost as much as they are worth.
fn holding(symbol: &str, quantity: Decimal) -> Holding {
    let symbol = Symbol::new(symbol);
    let quote = sample::quote(&symbol).unwrap();
    let stock = sample::stock(&symbol).unwrap();
    sample::holding(&stock, &quote, quantity, quote.price)
}

impl Hand {
    /// The stocks of the list on this page, from top to bottom.
    fn listed(&self) -> Vec<String> {
        let stock = |node: &AccessKitNode| {
            let name = name_of(node)?;
            let end = BOTH.iter().find(|list| name.ends_with(list.end))?.end;
            Some(name.trim_end_matches(end).to_owned())
        };
        let nodes = self.harness.query_all_by(|node| stock(node).is_some());
        let nodes = nodes.map(|node| (node.rect().top(), stock(&node.accesskit_node())));
        let mut all: Vec<_> = nodes.collect();
        all.sort_by(|(a, _), (b, _)| a.total_cmp(b));
        all.into_iter().filter_map(|(_, name)| name).collect()
    }

    /// Pulls something down that far, lets it go, and waits until it is there.
    fn put(&mut self, name: &str, way: f32) {
        self.play(&format!("pull {way} {name}; drop; rest"));
    }

    fn owned(&mut self) -> Portfolio {
        let portfolio = self.app().store.paper_portfolio.clone();
        portfolio.expect("a portfolio")
    }

    /// What has come from the broker.
    fn own(&mut self, portfolio: Portfolio) {
        self.engine.push(vs_core::Event::Portfolio(portfolio));
        self.steps(2);
    }

    /// What a finger does. The system tells the pointer of it as well.
    fn swipe(&mut self, from: Pos2, way: Vec2) {
        let touch = |phase, pos| Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(1),
            phase,
            pos,
            force: None,
        };
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut frame = |events: &[Event]| {
            for event in events {
                self.harness.event(event.clone());
            }
            self.harness.step();
        };
        frame(&[
            touch(TouchPhase::Start, from),
            Event::PointerMoved(from),
            press(from, true),
        ]);
        for i in 1..=12 {
            let at = from + way * (i as f32 / 12.0);
            frame(&[touch(TouchPhase::Move, at), Event::PointerMoved(at)]);
        }
        let end = from + way;
        let end = [touch(TouchPhase::End, end), press(end, false)];
        frame(&[&end[..], &[Event::PointerGone]].concat());
    }
}

#[test]
fn a_stock_goes_to_another_place_within_its_country() {
    for list in BOTH {
        let mut hand = list.open();
        assert_eq!(hand.listed(), [list.us, list.kr].concat());
        // A little more than half of a row is enough.
        hand.put(&list.row(list.us[0]), 0.7 * list.height);
        assert_eq!(hand.listed(), list.swapped());
        // Nothing leaves its country, however far it is pulled.
        hand.put(&list.row(list.us[1]), 4.5 * list.height);
        let mut us = list.us.to_vec();
        us.swap(0, 1);
        us.rotate_left(1);
        assert_eq!(hand.listed(), [&us, list.kr].concat());
        let mut kr = list.kr.to_vec();
        hand.put(&list.row(kr[kr.len() - 1]), -4.5 * list.height);
        kr.rotate_right(1);
        assert_eq!(hand.listed(), [us, kr].concat());
    }
}

#[test]
fn a_country_goes_above_or_below_the_other_one() {
    for list in BOTH {
        let mut hand = list.open();
        let at_first = [list.us, list.kr].concat();
        let turned = [list.kr, list.us].concat();
        let far = 2.5 * list.height;
        for (name, way, listed) in [
            (US, 0.5 * list.height, &at_first),
            (US, far, &turned),
            (US, -far, &at_first),
            (KR, -far, &turned),
            (KR, far, &at_first),
            // There is nothing above the first one, and nothing below the last one.
            (US, -far, &at_first),
            (KR, 1.5 * list.height, &at_first),
        ] {
            hand.put(name, way);
            assert_eq!(hand.listed(), *listed, "{name} by {way}");
        }
    }
}

/// The engine hears in which order the stocks are watched, and nothing else.
#[test]
fn nothing_is_ordered_by_it() {
    let mut hand = Hand::new(World::Live);
    let mut sent = |script: &str| {
        hand.play(script);
        hand.engine.forget();
        hand.play("drop; rest");
        hand.sent()
    };
    for script in [
        "page 계좌; scroll -99; pull 46 애플 상세 보기",
        "pull 130 미국 순서 바꾸기",
        "page 홈; scroll -99; pull 150 미국 순서 바꾸기",
    ] {
        assert_eq!(sent(script), [], "{script}");
    }
    let order = ["196170", "035420", "NVDA", "TSLA"].map(Symbol::new);
    let wanted = [Command::SortWatched(order.into())];
    assert_eq!(sent("pull 62 NAVER 관심 종목"), wanted);
}

#[test]
fn a_click_still_opens_a_stock_and_the_wheel_still_scrolls() {
    for list in BOTH {
        let mut hand = list.open();
        let (stock, page) = (list.us[1], hand.app().page);
        let at = hand.place(&list.row(stock)).center();
        assert!(hand.turns(at, 2.0));
        // A hand that shakes a little doesn't pull.
        for way in [Vec2::ZERO, vec2(3.0, -3.0)] {
            list.show(&mut hand);
            hand.point(at);
            hand.button(at, true);
            hand.point(at + way);
            hand.button(at + way, false);
            hand.rest();
            assert_eq!(hand.app().page, Page::Stock, "{way:?}");
            let app = hand.app();
            assert_eq!(app.store.name(app.symbol.as_ref().unwrap()), stock);
        }
        // What is pulled isn't opened, also if it comes back to where it was.
        list.show(&mut hand);
        hand.take(at, vec2(0.0, list.height));
        hand.point(at);
        hand.button(at, false);
        hand.rest();
        assert_eq!(hand.app().page, page);
        assert_eq!(hand.listed(), [list.us, list.kr].concat());
    }
}

#[test]
fn what_is_not_let_go_within_the_window_goes_back() {
    type End = fn(&mut Hand);
    /// What can end it, apart from letting it go.
    const ENDS: [(&str, End); 6] = [
        ("Escape", |hand| hand.play("key Escape")),
        ("another window", |hand| {
            hand.event(Event::WindowFocused(false));
            hand.event(Event::WindowFocused(true));
        }),
        ("no pointer", |hand| hand.event(Event::PointerGone)),
        ("outside", |hand| hand.point(pos2(300.0, -20.0))),
        ("a sheet", |hand| hand.play("key ctrl+K")),
        ("another page", |hand| hand.app().go(Page::News)),
    ];
    for list in BOTH {
        let mut hand = list.open();
        hand.play("gone; rest");
        let (listed, painted) = (hand.listed(), hand.stands(list.us[1]));
        for (what, end) in ENDS {
            for name in [&list.row(list.us[0]), US] {
                hand.play(&format!("pull {} {name}; run 10", 2.2 * list.height));
                assert!(hand.listed() != listed, "{what}, {name}");
                end(&mut hand);
                hand.rest();
                // The button is still down.
                hand.button(pos2(300.0, -20.0), false);
                hand.play("key Escape; rest");
                list.show(&mut hand);
                hand.play("gone; rest");
                assert_eq!(hand.listed(), listed, "{what}, {name}");
                assert_eq!(hand.stands(list.us[1]), painted, "{what}, {name}");
            }
        }
        assert_eq!(hand.app().choices, Choices::default());
    }
}

#[test]
fn it_goes_on_when_the_pointer_comes_back() {
    for list in BOTH {
        let mut hand = list.open();
        let listed = hand.listed();
        let from = hand.place(&list.row(list.us[0])).center();
        let at = from + vec2(0.0, list.height);
        hand.take(from, at - from);
        hand.point(pos2(-20.0, at.y));
        hand.rest();
        assert_eq!(hand.listed(), listed);
        hand.point(at);
        hand.button(at, false);
        hand.rest();
        assert_eq!(hand.listed(), list.swapped());
    }
}

#[test]
fn alt_and_an_arrow_move_what_has_the_focus() {
    for list in BOTH {
        let mut hand = list.open();
        let (at_first, row) = (hand.listed(), list.row(list.us[0]));
        hand.play(&format!("focus {row}; key alt+ArrowDown; rest"));
        assert_eq!(hand.listed(), list.swapped());
        assert_eq!(hand.focused(), row);
        // It stops at the end of its country, and the focus doesn't go on without it.
        hand.play("key alt+ArrowDown; key alt+ArrowDown; key alt+ArrowDown; rest");
        let last = list.us.len() - 1;
        assert_eq!(hand.listed()[last], list.us[0]);
        assert_eq!(hand.focused(), row);
        hand.play("key alt+ArrowUp; key alt+ArrowUp; key alt+ArrowUp; rest");
        assert_eq!(hand.listed(), at_first);
        assert_eq!(hand.focused(), row);
        // The same for a country.
        hand.play(&format!("focus {KR}"));
        for (key, all) in [
            ("ArrowUp", [list.kr, list.us]),
            ("ArrowUp", [list.kr, list.us]),
            ("ArrowDown", [list.us, list.kr]),
            ("ArrowDown", [list.us, list.kr]),
        ] {
            hand.play(&format!("key alt+{key}; rest"));
            assert_eq!(hand.listed(), all.concat());
            assert_eq!(hand.focused(), KR);
        }
        // Alone it only moves the focus.
        hand.play("key ArrowDown; rest");
        assert!(hand.focused().ends_with(list.end));
        assert_eq!(hand.listed(), at_first);
    }
}

/// The keyboard hears everything in the order in which it stands there.
#[test]
fn tab_goes_from_a_country_to_its_stocks() {
    for list in BOTH {
        let mut hand = list.open();
        hand.put(US, 2.5 * list.height);
        hand.play(&format!("focus {KR}"));
        let rows = |stocks: &[&str]| stocks.iter().map(|stock| list.row(stock)).collect();
        let [us, kr]: [Vec<String>; 2] = [rows(list.us), rows(list.kr)];
        let all = [vec![KR.into()], kr, vec![US.into()], us].concat();
        for name in all {
            assert_eq!(hand.focused(), name);
            hand.play("key Tab");
        }
    }
}

#[test]
fn nothing_is_explained_while_something_is_pulled() {
    let mut hand = OWNED.open();
    hand.play(&format!("hover {US}; rest"));
    assert!(hand.has(EXPLAINED));
    hand.play(&format!("pull 46 {US}; run 20"));
    assert!(!hand.has(EXPLAINED));
    hand.rest();
    assert!(!hand.has(EXPLAINED));
    // Nobody has asked about what only rests where it was let go.
    hand.play("drop; rest");
    assert!(!hand.has(EXPLAINED));
    let at = hand.place(US).center();
    hand.point(at + vec2(4.0, 0.0));
    hand.rest();
    assert!(hand.has(EXPLAINED));
    // For the keyboard it is the same.
    hand.play(&format!("gone; focus {US}; rest"));
    assert!(hand.has(EXPLAINED));
    hand.play("key alt+ArrowDown; rest");
    assert!(!hand.has(EXPLAINED));
    hand.play(&format!("focus {KR}; rest"));
    assert!(hand.has(EXPLAINED));
}

/// All of it is in the row already.
#[test]
fn a_holding_has_nothing_to_add() {
    let mut hand = OWNED.open();
    let before = hand.count("평균 단가");
    hand.play("hover 애플 상세 보기; rest; run 60");
    assert_eq!(hand.count("평균 단가"), before);
}

/// Only the numbers change, and the order that the user has seen is the one that stays.
#[test]
fn prices_leave_alone_what_is_pulled() {
    let mut hand = OWNED.open();
    hand.play("pull 50 애플 상세 보기; rest");
    let places = |hand: &Hand| {
        let all = OWNED.us.iter().chain(OWNED.kr);
        all.map(|stock| hand.stands(stock)).collect::<Vec<_>>()
    };
    let (listed, painted) = (hand.listed(), places(&hand));
    // What was worth most is worth least from now on.
    let mut portfolio = hand.owned();
    for holding in &mut portfolio.holdings {
        holding.value = (dec!(1_000_000_000_000) / holding.value).round();
    }
    let samsung = portfolio.holdings.iter().find(|h| h.name == OWNED.kr[0]);
    let value = own::sum(Currency::Krw, samsung.unwrap().value);
    hand.own(portfolio);
    hand.rest();
    assert_eq!(hand.count(&value), 1, "{value}");
    assert_eq!(hand.listed(), listed);
    assert_eq!(places(&hand), painted);
    hand.play("drop; rest");
    assert_eq!(hand.listed(), listed);
}

#[test]
fn what_is_let_go_stays_there_from_the_first_frame_on() {
    for list in BOTH {
        let mut hand = list.open();
        let row = list.row(list.us[0]);
        hand.play(&format!("pull {} {row}; rest", list.height));
        let goal = hand.stands(list.us[0]);
        hand.play("drop");
        for frame in 0..SECOND {
            assert_eq!(hand.listed(), list.swapped(), "after {frame} frames");
            let way = hand.stands(list.us[0]).distance(goal);
            assert!(way < 1.0, "{way} points away after {frame} frames");
            hand.steps(1);
        }
    }
}

/// The engine may not have heard of the last step yet when it answers to the one before.
#[test]
fn a_late_answer_moves_nothing_back() {
    let mut hand = WATCHED.open();
    hand.engine.forget();
    hand.engine.think();
    hand.put("엔비디아 관심 종목", 62.0);
    hand.put("NAVER 관심 종목", 62.0);
    let sent = hand.sent();
    let [Command::SortWatched(first), Command::SortWatched(last)] = &sent[..] else {
        panic!("{sent:?}");
    };
    let moved = ["테슬라", "엔비디아", "알테오젠", "NAVER"];
    for (answer, listed) in [
        (first, moved),
        (last, moved),
        // Once it knows all of them it has the last word again.
        (first, ["테슬라", "엔비디아", "NAVER", "알테오젠"]),
    ] {
        hand.engine.push(vs_core::Event::Watched(answer.clone()));
        hand.steps(2);
        assert_eq!(hand.listed(), listed);
    }
}

#[test]
fn the_order_outlives_the_app() {
    let folder = Folder::new("order");
    let start = || {
        let mut hand = Hand::new(World::Sample);
        hand.app().dir = Some(folder.0.clone());
        hand.arrange(Choices::read(&folder.0));
        hand
    };
    let mut hand = start();
    for list in BOTH {
        list.show(&mut hand);
        hand.put(&list.row(list.us[0]), list.height);
        hand.put(US, 2.5 * list.height);
    }
    let mut hand = start();
    OWNED.show(&mut hand);
    let owned = ["마이크로소프트", "애플", "코카콜라"];
    assert_eq!(hand.listed(), [OWNED.kr, &owned].concat());
    // The engine has the list of what is watched, and keeps its order itself.
    WATCHED.show(&mut hand);
    assert_eq!(hand.listed(), [WATCHED.kr, WATCHED.us].concat());
}

#[test]
fn new_stocks_come_last_and_sold_ones_come_back_to_their_place() {
    let mut hand = OWNED.open();
    hand.put("애플 상세 보기", 46.0);
    let at_first = hand.owned();
    let with = |more: &[&str]| {
        let mut portfolio = at_first.clone();
        // Worth more than anything else.
        let more = more.iter().map(|symbol| holding(symbol, dec!(9000)));
        portfolio.holdings.extend(more);
        portfolio
    };
    hand.own(with(&["NVDA"]));
    let us = ["마이크로소프트", "애플", "코카콜라", "엔비디아"];
    assert_eq!(hand.listed(), [&us, OWNED.kr].concat());
    // Apple is sold.
    let mut sold = with(&["NVDA", "TSLA"]);
    sold.holdings.retain(|h| h.symbol != Symbol::new("AAPL"));
    hand.own(sold);
    let us = ["마이크로소프트", "코카콜라", "테슬라", "엔비디아"];
    assert_eq!(hand.listed(), [&us, OWNED.kr].concat());
    // What is moved meanwhile doesn't make it forget where that was.
    hand.rest();
    hand.put("코카콜라 상세 보기", 46.0);
    hand.own(with(&["NVDA", "TSLA"]));
    let us = ["마이크로소프트", "애플", "테슬라", "코카콜라", "엔비디아"];
    assert_eq!(hand.listed(), [&us, OWNED.kr].concat());
}

/// One has other stocks than the other, and there is only one order of all of them.
#[test]
fn each_account_finds_its_order_again() {
    let mut hand = OWNED.open();
    hand.put("애플 상세 보기", 46.0);
    let first = hand.owned();
    let mut other = first.clone();
    other.holdings = vec![holding("TSLA", dec!(1)), holding("NVDA", dec!(1))];
    hand.own(other.clone());
    hand.rest();
    assert_eq!(hand.listed(), ["테슬라", "엔비디아"]);
    hand.put("테슬라 상세 보기", 46.0);
    assert_eq!(hand.listed(), ["엔비디아", "테슬라"]);
    hand.own(first);
    assert_eq!(hand.listed(), OWNED.swapped());
    hand.own(other);
    assert_eq!(hand.listed(), ["엔비디아", "테슬라"]);
}

#[test]
fn there_is_a_way_back_to_the_order_by_value() {
    let mut hand = OWNED.open();
    assert!(!hand.has(BY_VALUE));
    // The stocks themselves are still sorted by value.
    hand.put(US, 130.0);
    assert!(!hand.has(BY_VALUE));
    hand.put("애플 상세 보기", 46.0);
    assert!(hand.has(BY_VALUE));
    hand.play(&format!("click {BY_VALUE}; rest"));
    assert!(!hand.has(BY_VALUE));
    // Where the countries stand is another question.
    assert_eq!(hand.listed(), [OWNED.kr, OWNED.us].concat());
    // From now on values decide again.
    let mut portfolio = hand.owned();
    let apple = portfolio.holdings.iter_mut();
    for holding in apple.filter(|h| h.symbol == Symbol::new("AAPL")) {
        holding.value = dec!(1);
    }
    hand.own(portfolio);
    let us = ["마이크로소프트", "코카콜라", "애플"];
    assert_eq!(hand.listed(), [OWNED.kr, &us].concat());
}

/// It goes on for as long as there is more of the list, and rests anywhere else.
#[test]
fn the_page_goes_on_when_something_is_pulled_to_its_edge() {
    const TITLE: &str = "내 종목";
    let mut hand = Hand::new(World::Extreme);
    hand.play("page 계좌; rest");
    let name = hand.listed()[3].clone();
    let row = format!("{name} 상세 보기");
    let from = hand.place(&row).center();
    hand.take(from, vec2(0.0, 60.0));
    hand.rest();
    let pause = hand.pause();
    assert!(pause > Duration::from_millis(30), "{pause:?}");
    assert_eq!(hand.count(TITLE), 1);
    for (y, seconds, is_first) in [(crate::LEAST[1] - 90.0, 2, false), (4.0, 5, true)] {
        let edge = pos2(from.x, y);
        hand.point(edge);
        hand.steps(seconds * SECOND);
        hand.button(edge, false);
        hand.rest();
        assert_eq!(hand.count(TITLE), 0);
        assert_eq!(hand.listed()[0] == name, is_first);
        let at = hand.place(&row).center();
        assert!((at.y - y).abs() < 60.0, "{at:?}");
        hand.take(at, vec2(0.0, 10.0));
    }
}

#[test]
fn the_wheel_scrolls_while_something_is_held() {
    let mut hand = Hand::new(World::Extreme);
    hand.play("page 계좌; rest");
    let row = format!("{} 상세 보기", hand.listed()[3]);
    hand.play(&format!("pull 20 {row}; rest"));
    let at = hand.stands("내 종목");
    hand.wheel(-1.0);
    hand.rest();
    let way = at.y - hand.stands("내 종목").y;
    assert!(way > 20.0, "{way}");
}

/// A finger on a row scrolls the page, as it has no wheel. It pulls by the sign.
#[test]
fn a_finger_pulls_only_by_the_sign() {
    let mut hand = OWNED.open();
    let listed = hand.listed();
    // The system shows that there is a screen to touch.
    hand.swipe(pos2(crate::LEAST[0] - 8.0, 300.0), Vec2::ZERO);
    hand.rest();
    let at = hand.stands("애플");
    let from = hand.place("애플 상세 보기").center();
    hand.swipe(from, vec2(0.0, 80.0));
    hand.rest();
    assert!(hand.stands("애플").y > at.y + 40.0);
    assert_eq!(hand.listed(), listed);
    assert_eq!(hand.app().page, Page::Account);
    OWNED.show(&mut hand);
    let row = hand.place("애플 상세 보기");
    hand.swipe(row.left_center() + vec2(8.0, 0.0), vec2(0.0, 46.0));
    hand.rest();
    assert_eq!(hand.listed(), OWNED.swapped());
}

#[test]
fn a_sign_only_comes_with_the_pointer() {
    for list in BOTH {
        let mut hand = list.open();
        hand.play("gone; rest");
        let calm = hand.painted();
        for name in [&list.row(list.us[0]), US] {
            hand.play(&format!("hover {name}; run 20"));
            assert!(hand.painted().len() > calm.len(), "{name}");
            hand.play("gone; rest");
            assert!(hand.painted() == calm, "{name}");
        }
    }
}
