//! What a stock pays: for how long it is asked for, and what the page says when there is none of
//! it, when it has ended, and when nobody can tell.

use vs_core::chrono::Datelike;
use vs_core::{Event as Told, sample};

use super::world::KEYLESS;
use super::*;

/// Only on the page of somebody who pays something.
const PARTS: [&str; 5] = [
    "연도별 주당 배당",
    "늘어난 속도",
    "배당 여력",
    "지난 배당",
    "주당 배당 $",
];

impl Hand {
    /// What the engine has heard about what somebody looks at, since the last time.
    pub(super) fn looks(&self) -> Vec<Command> {
        let sent = self.sent().into_iter();
        self.engine.forget();
        let is_it = |c: &Command| matches!(c, Command::LoadPayouts(_) | Command::LoadIncome(_));
        sent.filter(is_it).collect()
    }
}

fn paying(symbol: &str) -> Command {
    Command::LoadPayouts(Some(Symbol::new(symbol)))
}

fn this_year() -> i32 {
    sample::now().year()
}

/// The terms of Tiingo let nobody keep what it tells, so every way out of the page counts.
#[test]
fn what_is_paid_is_only_there_while_somebody_looks() {
    type Way = &'static dyn Fn(&mut Hand);
    let ways: [(&str, Way); 11] = [
        ("the button", &|hand| {
            hand.click("코카콜라 종목 화면으로 돌아가기")
        }),
        ("Escape", &|hand| hand.key(Modifiers::NONE, Key::Escape)),
        ("the tab", &|hand| hand.click("종목")),
        ("another tab", &|hand| hand.click("뉴스")),
        ("the key of a tab", &|hand| {
            hand.key(Modifiers::COMMAND, Key::Num2)
        }),
        ("the next tab", &|hand| {
            hand.key(Modifiers::COMMAND, Key::Tab)
        }),
        ("the settings", &|hand| {
            hand.key(Modifiers::COMMAND, Key::Comma)
        }),
        ("the way back", &|hand| {
            hand.key(Modifiers::ALT, Key::ArrowLeft)
        }),
        ("the button of the mouse", &|hand| {
            hand.side_button(PointerButton::Extra1)
        }),
        ("a stock that was searched for", &|hand| {
            hand.play("key ctrl+K; rest; text AAPL; rest; key Enter; rest; page 종목");
        }),
        ("a rival", &|hand| {
            hand.play("enter 애플 −4.6%, 종목 화면 열기");
        }),
    ];
    for (what, way) in ways {
        let mut hand = Hand::new(World::Sample);
        hand.play("page 시장; detail KO");
        assert_eq!(hand.looks(), [paying("KO")], "{what}");
        assert!(hand.app().store.payouts.is_some(), "{what}");
        way(&mut hand);
        hand.steps(2);
        assert_ne!(hand.app().page, Page::Detail, "{what}");
        let last = hand.looks().pop();
        assert_eq!(last, Some(Command::LoadPayouts(None)), "{what}");
        assert!(hand.app().store.payouts.is_none(), "{what}");
    }
}

#[test]
fn another_stock_takes_the_place_of_the_last_one() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open KO; rest");
    assert_eq!(hand.looks(), [], "nobody has looked yet");
    hand.play("detail KO; rest; choose AAPL; rest; rest");
    assert_eq!(hand.looks(), [paying("KO"), paying("AAPL")]);
    let (symbol, _) = hand.app().store.payouts.clone().unwrap();
    assert_eq!(symbol, Symbol::new("AAPL"));
    // Of a fund there is nothing on this page.
    hand.play("pays AAPL 5 3; rest");
    assert_eq!(hand.looks(), [Command::LoadPayouts(None)]);
}

/// Tiingo only answers some times an hour, and payments come once in months.
#[test]
fn only_what_has_failed_is_asked_for_again() {
    let mut hand = Hand::new(World::Sample);
    hand.play("detail KO; key F5; rest");
    assert_eq!(hand.looks(), [paying("KO")]);
    hand.play("dividends keyless KO; key F5; rest");
    assert_eq!(hand.looks(), [paying("KO")]);
    assert!(hand.has("연도별 주당 배당"));
}

#[test]
fn without_a_key_the_reports_tell_the_years() {
    let mut hand = Hand::new(World::Sample);
    hand.play("detail KO; dividends keyless KO");
    let years = hand.said("사업연도별 주당 배당, ");
    assert!(
        years.contains("2021 $") && years.contains("2025 $"),
        "{years}"
    );
    let headline = hand.said("2025년까지 ");
    assert!(headline.ends_with("순이익의 28%를 줍니다."), "{headline}");
    // What they can't tell is missing, and why.
    assert!(hand.has(&KEYLESS));
    assert!(!hand.has("주기 ") && !hand.has("지난 배당 모두 보기"));
    assert!(hand.has("주당 배당 $0.6137"));
    hand.play("enter 설정 열기; rest");
    assert_eq!(hand.app().page, Page::Settings);
    // The button helps against nothing else.
    hand.play("detail KO; linked Tiingo; dividends keyless KO");
    assert!(hand.has(&KEYLESS) && !hand.has("설정 열기"));
    hand.play("detail AAPL; dividends never AAPL");
    assert!(hand.has("이 회사의 배당 기록을 찾지 못했습니다."));
    assert!(!hand.has("설정 열기"));
}

#[test]
fn who_has_never_paid_gets_one_line() {
    let mut hand = Hand::new(World::Sample);
    hand.play("detail NVDA");
    for part in PARTS {
        assert!(hand.has(part), "{part}");
    }
    hand.play("loses NVDA");
    assert!(hand.has("1997년 이후 배당한 기록이 없습니다."));
    for part in PARTS {
        assert!(!hand.has(part), "{part}");
    }
}

#[test]
fn an_end_is_told_as_one() {
    let mut hand = Hand::new(World::Sample);
    hand.play("detail KO; dividends stopped KO");
    let last = this_year() - 3;
    assert!(hand.has(&format!("{last}년 12월을 끝으로 배당이 멈췄습니다.")));
    assert!(hand.has(&format!("마지막으로 줄어든 해 {}년에 중단", last + 1)));
    // Nothing is a part of nothing, and nobody expects more of it.
    assert!(hand.has("주당 배당 없음"));
    for text in [
        "주가 대비 ",
        "내 보유",
        "연평균",
        "100%",
        "배당락일이었습니다.",
    ] {
        let is_there = hand.texts().iter().any(|other| other.contains(text));
        assert!(!is_there, "{text}");
    }
}

/// A much larger one would make all others look like nothing, or as if they had been cut since.
#[test]
fn what_came_once_is_told_apart() {
    let mut hand = Hand::in_a_high_window(World::Sample);
    hand.play("detail KO; dividends once KO");
    let now = this_year();
    let count = (now - 2010) as f32;
    let chart = hand.place("연도별 주당 배당, ");
    let of = |year: i32| {
        let slot = chart.width() / count;
        Pos2::new(
            chart.left() + ((year - 2010) as f32 + 0.5) * slot,
            chart.center().y,
        )
    };
    let said = |hand: &mut Hand, year: i32| {
        hand.point(of(year));
        hand.rest();
        hand.texts()
    };
    let words = "평소보다 크게 많은 배당 $15.00 포함".to_owned();
    assert!(said(&mut hand, now - 3).contains(&words));
    let after = said(&mut hand, now - 2);
    assert!(!after.contains(&words) && !after.contains(&"지금까지".to_owned()));
    let count = now - 1 - 2010;
    assert!(
        hand.said(&format!("{count}년 이상 해마다 늘렸고"))
            .ends_with("줍니다.")
    );
    assert!(hand.has("주기 분기마다"));
}

#[test]
fn every_payment_is_there_for_who_wants_it() {
    let mut hand = Hand::new(World::Sample);
    hand.play("detail KO");
    let last = this_year() - 1;
    let of = |year: i32| format!("{year}년 $");
    assert!(!hand.has(&of(last)) && hand.has(&format!("{last}.12.09 $")));
    hand.play("enter 지난 배당 모두 보기; rest");
    // It takes the place of the overview.
    assert!(hand.has("모든 배당") && !hand.has("배당 여력"));
    let year = hand.said(&of(last));
    for day in ["3.14 $", "6.13 $", "9.12 $", "12.09 $"] {
        assert!(year.contains(day), "{year}");
    }
    assert!(hand.has(&of(last - 1)));
    hand.play("enter 모든 배당 접기; rest");
    assert!(hand.has("배당 여력") && !hand.has("모든 배당"));
    // The next stock begins with the overview.
    hand.play("enter 지난 배당 모두 보기; rest; choose AAPL");
    assert!(hand.has("배당 여력"));
}

#[test]
fn the_own_part_is_there_for_who_has_some() {
    let mut hand = Hand::new(World::Sample);
    hand.play("detail KO");
    assert!(hand.has("내 보유 30주"));
    assert!(hand.said("1년 배당 ").starts_with("1년 배당 $"));
    assert!(hand.said("산 가격 대비 ").ends_with('%'));
    hand.play("choose NVDA");
    assert!(!hand.has("내 보유") && !hand.has("1년 배당 "));
    // Shares for play aren't called own ones.
    let mut hand = Hand::new(World::Live);
    hand.play("detail AAPL");
    assert!(hand.has("내 보유 "));
}

/// Korean companies tell the year before they pay, and the reports know more years than the
/// announcements.
#[test]
fn a_korean_company_has_days_of_its_own() {
    let mut hand = Hand::new(World::Sample);
    hand.play("detail 005930");
    let years = hand.said("사업연도별 주당 배당, ");
    assert!(years.ends_with('원'), "{years}");
    assert!(hand.has("지난 배당 기준일"));
    let last = hand.said(&format!("{}.09.30 ", this_year() - 1));
    assert!(last.contains("원, 11.21 지급"), "{last}");
    assert!(hand.has("기준일의 2거래일 전까지 산 주주가 받습니다."));
    hand.play("enter 지난 배당 모두 보기; rest");
    let year = hand.said(&format!("{}년 ", this_year() - 1));
    assert!(year.contains("9.30 기준 · 11.21 지급"), "{year}");
}

/// Nobody asks the sources before the broker tells what it is, which it can't.
#[test]
fn without_the_broker_it_is_not_awaited() {
    let mut hand = Hand::new(World::Live);
    hand.engine.stall();
    let failed = Link::Failed("연결이 끊겼습니다.".into());
    hand.engine.push(Told::Link(Source::Toss, failed));
    hand.play("detail KO");
    assert!(hand.has("토스증권에 연결하지 못해 지난 배당을 알 수 없습니다."));
    assert!(hand.has("사업연도별 주당 배당, "));
}
