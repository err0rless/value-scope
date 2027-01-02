//! The page of what has come into the account: the ways there and back, what it asks for, and
//! that nothing unknown is ever taken for nothing.

use vs_core::{Currency, Decimal, Event as Told, sample};

use super::world::{KEYLESS, OFFLINE};
use super::*;
use crate::format;

const WAY: &str = "배당 화면 열기";
const BACK: &str = "계좌 화면으로 돌아가기";

/// Everything that the samples hold, in the order of its symbols.
fn owned() -> Vec<Symbol> {
    let portfolio = sample::portfolio(&std::collections::HashMap::new());
    let mut owned: Vec<Symbol> = portfolio.holdings.into_iter().map(|h| h.symbol).collect();
    owned.sort();
    owned
}

#[test]
fn many_ways_lead_there_and_back() {
    type Way = &'static dyn Fn(&mut Hand);
    let ways: [(&str, Way); 7] = [
        ("the button", &|hand| hand.click(BACK)),
        ("the button with the keyboard", &|hand| {
            hand.play(&format!("enter {BACK}"));
        }),
        ("Escape", &|hand| hand.key(Modifiers::NONE, Key::Escape)),
        ("the tab", &|hand| hand.click("계좌")),
        ("the key of the tab", &|hand| {
            hand.key(Modifiers::COMMAND, Key::Num2);
        }),
        ("the way back", &|hand| {
            hand.key(Modifiers::ALT, Key::ArrowLeft)
        }),
        ("the button of the mouse", &|hand| {
            hand.side_button(PointerButton::Extra1)
        }),
    ];
    let mut hand = Hand::new(World::Sample);
    for (what, way) in ways {
        hand.play(&format!("page 시장; page 계좌; click {WAY}; rest"));
        assert_eq!(hand.app().page, Page::Income, "{what}");
        // It belongs to the page above it.
        let tab = hand.harness.get_by_label("계좌").accesskit_node();
        let is_on = Some(eframe::egui::accesskit::Toggled::True);
        assert_eq!(tab.toggled(), is_on, "{what}");
        assert_eq!(hand.looks(), [Command::LoadIncome(Some(owned()))], "{what}");
        assert!(!hand.app().store.yearly.is_empty(), "{what}");
        way(&mut hand);
        hand.steps(2);
        assert_eq!(hand.app().page, Page::Account, "{what}");
        // What the stocks pay goes together with who looks at it.
        assert_eq!(hand.looks(), [Command::LoadIncome(None)], "{what}");
        assert!(hand.app().store.yearly.is_empty(), "{what}");
        for (key, page) in [
            (Key::ArrowRight, Page::Income),
            (Key::ArrowLeft, Page::Account),
            (Key::ArrowLeft, Page::Market),
        ] {
            hand.key(Modifiers::ALT, key);
            hand.steps(2);
            assert_eq!(hand.app().page, page, "{what}");
        }
        hand.looks();
    }
}

#[test]
fn every_other_page_ends_it_as_well() {
    for page in ["홈", "종목", "매매", "시장", "뉴스", "설정"] {
        let mut hand = Hand::new(World::Sample);
        hand.play(&format!("income; page {page}"));
        let asked = [
            Command::LoadIncome(Some(owned())),
            Command::LoadIncome(None),
        ];
        assert_eq!(hand.looks(), asked, "{page}");
    }
}

#[test]
fn a_stock_opens_and_the_way_back_leads_here() {
    for way in ["click", "enter"] {
        let mut hand = Hand::with(World::Sample, [1360.0, 1100.0], 1.0, None);
        hand.play("page 계좌; income; click 연도별로 보기; rest");
        hand.play(&format!("{way} 애플 종목 보기, ; rest"));
        assert_eq!(hand.app().page, Page::Stock, "{way}");
        assert_eq!(hand.app().symbol, Some(Symbol::new("AAPL")), "{way}");
        hand.key(Modifiers::ALT, Key::ArrowLeft);
        hand.rest();
        assert_eq!(hand.app().page, Page::Income, "{way}");
        // As it was left.
        assert!(hand.has("연도별 받은 배당, "), "{way}");
        hand.key(Modifiers::NONE, Key::Escape);
        assert_eq!(hand.app().page, Page::Account, "{way}");
    }
    // So does one that has been sold, and the payment of a stock.
    let last = format::short_day(sample::received()[0].day);
    for (row, symbol) in [
        ("JP모건 종목 보기, ".to_owned(), "JPM"),
        (format!("{last} 애플 "), "AAPL"),
    ] {
        let mut hand = Hand::new(World::Sample);
        hand.play(&format!("income; enter {row}; rest"));
        assert_eq!(hand.app().symbol, Some(Symbol::new(symbol)), "{row}");
    }
}

/// Prices change all the time, and have nothing to do with what is paid.
#[test]
fn it_is_asked_for_again_only_when_something_else_is_owned() {
    let mut hand = Hand::new(World::Sample);
    hand.play("income");
    hand.looks();
    let mut portfolio = hand.app().store.portfolio().unwrap().clone();
    portfolio.value.usd += Decimal::ONE_HUNDRED;
    portfolio.holdings.reverse();
    for holding in &mut portfolio.holdings {
        holding.value += Decimal::ONE;
        holding.quantity += Decimal::ONE;
    }
    hand.engine.push(Told::Portfolio(portfolio.clone()));
    hand.rest();
    assert_eq!(hand.looks(), []);
    let sold = portfolio.holdings.pop().unwrap().symbol;
    // Of this one there is nothing left.
    portfolio.holdings[0].quantity = Decimal::ZERO;
    let gone = portfolio.holdings[0].symbol.clone();
    hand.engine.push(Told::Portfolio(portfolio));
    hand.rest();
    let mut left = owned();
    left.retain(|symbol| ![&sold, &gone].contains(&symbol));
    assert_eq!(hand.looks(), [Command::LoadIncome(Some(left.clone()))]);
    hand.play("key F5; rest");
    assert_eq!(hand.looks(), [Command::LoadIncome(Some(left.clone()))]);
    // The broker can only tell what has come as soon as it is there.
    hand.engine.push(Told::Link(Source::Toss, Link::Connected));
    hand.rest();
    assert_eq!(hand.looks(), [Command::LoadIncome(Some(left))]);
}

/// Won of the day on which it came, and only what has arrived.
#[test]
fn the_large_number_is_what_came_in_a_year() {
    let mut hand = Hand::new(World::Sample);
    hand.play("income");
    let today = sample::now().date_naive();
    let year = today - vs_core::chrono::Months::new(12);
    let received = sample::received().into_iter();
    let sum: Decimal = received
        .filter(|r| r.day > year)
        .map(|r| match r.currency {
            Currency::Krw => r.net,
            Currency::Usd => r.net * r.usd_krw.unwrap(),
        })
        .sum();
    assert!(hand.has(&own::sum(Currency::Krw, sum)), "{sum}");
    hand.play("click 달러로 보기; rest");
    assert!(!hand.has(&own::sum(Currency::Krw, sum)));
    // What was paid in won stays like that in the list, as on the page of the account.
    let korean = hand.said("삼성전자 종목 보기, ");
    assert!(
        korean.contains("1년 예상 ") && korean.ends_with('원'),
        "{korean}"
    );
    assert!(
        hand.said("코카콜라 종목 보기, ")
            .contains("지금까지 받음 $")
    );
    // The choice is the same on both pages.
    hand.play("key Escape; rest");
    assert!(hand.app().account.in_dollars);
}

#[test]
fn what_nobody_knows_is_named_and_never_nothing() {
    let mut hand = Hand::new(World::Sample);
    hand.play("income; receives partly");
    assert!(hand.has("1년 예상 배당, 6개 중 3개 종목 82,980원"));
    for name in ["마이크로소프트", "코카콜라", "SK하이닉스"] {
        let row = hand.said(&format!("{name} 종목 보기, "));
        for column in ["주당 배당", "주가 대비", "1년 예상", "산 가격 대비"] {
            assert!(row.contains(&format!("{column} 알 수 없음")), "{row}");
        }
    }
    // That one pays nothing is known, and it isn't counted among those.
    let row = hand.said("애플 종목 보기, ");
    assert!(
        row.contains("주당 배당 없음") && !row.contains("알 수 없음"),
        "{row}"
    );
    assert!(hand.has(&format!(
        "예상에서 뺀 종목: 마이크로소프트, 코카콜라. {KEYLESS}"
    )));
    assert!(hand.has("예상에서 뺀 종목: SK하이닉스. 공시에서 배당을 찾지 못했습니다."));
    hand.play("enter 설정 열기; rest");
    assert_eq!(hand.app().page, Page::Settings);
    // Those on their way are neither.
    hand.play("income; receives coming");
    assert!(hand.said("1년 예상 배당, 6개 중 4개 확인 ").ends_with('원'));
    assert!(hand.said("애플 종목 보기, ").contains("주당 배당 확인 중"));
    assert!(!hand.has("예상에서 뺀 종목") && !hand.has("설정 열기"));
}

#[test]
fn it_says_why_there_is_nothing() {
    const NOTHING: &str = "아직 받은 배당이 없습니다.";
    const UNKNOWN: &str = "받은 배당을 알 수 없습니다.";
    let mut hand = Hand::new(World::Sample);
    hand.play("income; receives none");
    assert!(hand.has(NOTHING) && !hand.all_said("0원").is_empty());
    assert!(!hand.has("월별로 보기") && !hand.has("받은 내역"));
    assert!(
        hand.said("애플 종목 보기, ")
            .ends_with("지금까지 받음 없음")
    );
    hand.play("receives failed");
    assert!(hand.has(UNKNOWN) && hand.has(&OFFLINE));
    assert!(!hand.has(NOTHING) && hand.all_said("0원").is_empty());
    assert!(
        hand.said("애플 종목 보기, ")
            .ends_with("지금까지 받음 알 수 없음")
    );
    // What the stocks pay is known nevertheless.
    assert!(hand.has("1년 예상 배당, 보유 종목 6개 "));
    // Who has sold everything has still received some.
    let mut hand = Hand::new(World::Sample);
    hand.play("without stocks; income");
    assert_eq!(hand.looks(), [Command::LoadIncome(Some(Vec::new()))]);
    assert!(hand.has("받은 내역") && !hand.has(UNKNOWN) && !hand.has(NOTHING));
    assert!(hand.has("가진 주식이 없습니다."));
}

/// That page says how to connect one.
#[test]
fn without_an_account_it_is_the_page_of_the_account() {
    for world in [World::Empty, World::Broken] {
        let mut hand = Hand::new(world);
        hand.play("income");
        assert_eq!(hand.app().page, Page::Account, "{world:?}");
    }
    // While one is on its way it waits here.
    let mut hand = Hand::new(World::Empty);
    hand.play("markets awaited; income");
    assert_eq!(hand.app().page, Page::Income);
    assert!(hand.has(BACK));
}

/// The broker may not tell any, and nobody works them out.
#[test]
fn taxes_are_told_only_where_they_are_known() {
    let mut hand = Hand::new(World::Sample);
    hand.play("income; enter 받은 내역 모두 보기; rest");
    let first = &sample::received()[0];
    let row = format!("{} 애플, ", format::full_day(first.day));
    let said = hand.said(&row);
    for part in ["환율 1,384.20", "세전 ", "세금 ", "받은 금액 "] {
        assert!(said.contains(part), "{said}");
    }
    let mut some = sample::received();
    some[0].tax = Decimal::ZERO;
    hand.engine.push(Told::Received(Ok(some)));
    hand.rest();
    assert!(hand.said(&row).contains("세금 알 수 없음"));
    hand.play("receives untaxed");
    let said = hand.said(&row);
    assert!(!said.contains("세금") && !said.contains("세전"), "{said}");
    // Nor have they a column.
    assert_eq!([hand.count("세금"), hand.count("세전")], [0; 2]);
    // What the broker doesn't know any more has come nevertheless, and leads nowhere.
    let unknown = format!("{} 알 수 없는 종목, ", format::full_day(first.day));
    assert!(hand.has(&unknown) && !hand.has_control(&unknown));
    hand.play("enter 모든 내역 접기; rest");
    assert!(hand.has("종목별") && !hand.has("모든 내역"));
}

/// Each bar says whose dividends it is made of.
#[test]
fn it_is_told_by_month_and_by_year() {
    let mut hand = Hand::new(World::Sample);
    hand.play("income");
    let months = hand.said("월별 받은 배당, ");
    assert_eq!(months.matches('원').count(), 24 - 1, "{months}");
    let last = sample::received()[0].day;
    let period = last.format("%Y.%m").to_string();
    assert!(months.contains(&period), "{months}");
    let is_there = hand.texts().iter().any(|text| text.ends_with("애플 외 1"));
    assert!(is_there, "{:?}", hand.texts());
    hand.play("click 연도별로 보기; rest");
    assert!(!hand.has("월별 받은 배당, "));
    assert!(hand.has("연도별 받은 배당, "));
}

#[test]
fn whoever_brings_the_most_comes_first() {
    let mut hand = Hand::new(World::Sample);
    hand.play("income");
    let order = |hand: &Hand| -> Vec<String> {
        let rows = hand.names().into_iter();
        let rows = rows.filter_map(|name| Some(name.split_once(" 종목 보기")?.0.to_owned()));
        rows.collect()
    };
    let all = [
        "마이크로소프트",
        "애플",
        "코카콜라",
        "삼성전자",
        "SK하이닉스",
        "현대차",
        "JP모건",
    ];
    assert_eq!(order(&hand), all);
    // Who pays nothing stands behind who may pay something.
    hand.play("receives partly");
    assert_eq!(order(&hand)[..3], ["마이크로소프트", "코카콜라", "애플"]);
    // Whose own country comes first on the page of the account comes first here as well.
    let choices = Choices {
        holds_korea_first: true,
        ..Choices::default()
    };
    hand.arrange(choices);
    assert_eq!(order(&hand)[0], "삼성전자");
}
