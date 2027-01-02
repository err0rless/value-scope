//! An order takes two steps, and one for real money has to be pulled. Nothing here can reach
//! a broker.

use vs_core::rust_decimal::dec;
use vs_core::{Decimal, OrderPrice, OrderSize, RuleState, RuleTicket, Trigger};

use super::tour::tour;
use super::*;

const CHECK: &str = "주문 확인";
const SEND: &str = "모의 매수 주문 넣기";
const PULL: &str = "밀어서 실제 매수";

impl Hand {
    /// Fills in the form and asks for the ticket, the first step.
    fn with_ticket(world: World) -> Self {
        let mut hand = Self::new(world);
        hand.play("trade NVDA; click 주문 가능 금액의 10%; rest; click 주문 확인; rest");
        hand
    }

    /// The orders that have been sent.
    fn confirmed(&self) -> usize {
        let sent = self.sent().into_iter();
        sent.filter(|c| matches!(c, Command::ConfirmOrder(_)))
            .count()
    }

    fn drafts(&self) -> Vec<OrderDraft> {
        let sent = self.sent().into_iter();
        sent.filter_map(|command| match command {
            Command::CheckOrder(draft) => Some(draft),
            _ => None,
        })
        .collect()
    }

    /// Whether something was sent that trades, now or later.
    fn has_traded(&self) -> bool {
        let trades = |command: &Command| {
            matches!(
                command,
                Command::ConfirmOrder(_)
                    | Command::CreateRule(_)
                    | Command::SetRuleActive(_, true)
                    | Command::SetMode(TradeMode::Live)
            )
        };
        self.sent().iter().any(trades)
    }

    /// Takes the knob of a slide and pulls it along a share of its way.
    fn pull(&mut self, label: &str, share: f32) {
        let track = self.place(label);
        let knob = track.left_center() + Vec2::new(30.0, 0.0);
        self.drag(knob, Vec2::new((track.width() - 62.0) * share, 0.0));
    }

    /// Everything that somebody might do with a slide, except for pulling it.
    fn try_everything_but_pulling(&mut self, label: &str) {
        let track = self.place(label);
        for at in [
            track.center(),
            track.left_center() + Vec2::new(30.0, 0.0),
            track.right_center() - Vec2::new(20.0, 0.0),
        ] {
            self.click_at(at);
            self.click_at(at);
            self.steps(SECOND);
        }
        self.harness.get_by_label(label).focus();
        self.steps(2);
        for key in [Key::Enter, Key::Space, Key::Enter] {
            self.key(Modifiers::NONE, key);
        }
        // One press of an arrow is a mistake, too, however long it is held down. It slides back
        // when the focus leaves it.
        for _ in 0..SECOND {
            self.event(Event::Key {
                key: Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: true,
                modifiers: Modifiers::NONE,
            });
        }
        self.key(Modifiers::NONE, Key::ArrowRight);
        self.key(Modifiers::NONE, Key::Tab);
        self.rest();
        self.pull(label, 0.8);
        // Further on than the knob there is nothing to take.
        self.drag(track.center(), Vec2::new(track.width(), 0.0));
        self.rest();
    }
}

#[test]
fn an_order_takes_two_steps() {
    let mut hand = Hand::new(World::Sample);
    hand.play("trade NVDA; focus 주문 수량; text 3; rest; click 주문 확인; rest");
    let draft = OrderDraft {
        symbol: Symbol::new("NVDA"),
        side: Side::Buy,
        price: OrderPrice::Limit(dec!(172.35)),
        size: OrderSize::Shares(dec!(3)),
    };
    assert_eq!(hand.drafts(), [draft]);
    assert_eq!(hand.confirmed(), 0);
    for text in ["모의 매수 주문", "3주", "지정가 $172.35", "$517.05"] {
        assert!(hand.texts().iter().any(|t| t == text), "{text} is missing");
    }
    hand.click(SEND);
    assert_eq!(hand.confirmed(), 1);
    // It is on its way. The form does not hold the same order again.
    hand.rest();
    assert!(!hand.has(SEND));
    assert!(hand.texts().iter().any(|t| t == "수량을 입력해 주세요"));
}

#[test]
fn a_double_click_confirms_nothing() {
    for world in [World::Sample, World::Live] {
        let mut hand = Hand::new(world);
        hand.play("trade NVDA; click 주문 가능 금액의 10%; rest");
        let at = hand.place(CHECK).center();
        for _ in 0..4 {
            hand.click_at(at);
            hand.steps(3);
        }
        hand.rest();
        assert_eq!(hand.confirmed(), 0, "{world:?}");
        assert_eq!(hand.drafts().len(), 1, "{world:?}");
        // What sends the order is somewhere else.
        let name = if world == World::Live { PULL } else { SEND };
        assert!(!hand.place(name).expand(20.0).contains(at), "{world:?}");
    }
}

/// Somebody who double clicks everything also does that where the button is about to be.
#[test]
fn a_ticket_is_read_before_it_can_be_sent() {
    let mut hand = Hand::with_ticket(World::Sample);
    let send = hand.place(SEND).center();
    // The shorter list of stocks leaves that place of the page free.
    hand.play("key Escape; rest; click 관심 종목에서 고르기; rest");
    hand.click_at(send);
    hand.harness.get_by_label(CHECK).focus();
    hand.steps(1);
    hand.key(Modifiers::NONE, Key::Enter);
    hand.click_at(send);
    hand.rest();
    assert!(hand.has(SEND));
    assert_eq!(hand.confirmed(), 0);
}

#[test]
fn enter_only_goes_as_far_as_the_ticket() {
    for world in [World::Sample, World::Live] {
        let mut hand = Hand::new(world);
        hand.play("trade NVDA; focus 주문 수량; text 2; key Enter; key Enter; key Enter; rest");
        hand.play("key Enter; key Space; rest");
        assert!(matches!(hand.app().dialog, Some(Dialog::Ticket(_))));
        assert_eq!(hand.confirmed(), 0, "{world:?}");
    }
}

#[test]
fn real_money_has_to_be_pulled() {
    let mut hand = Hand::with_ticket(World::Live);
    assert!(hand.has("실제 매수 주문"));
    hand.try_everything_but_pulling(PULL);
    assert_eq!(hand.confirmed(), 0);
    hand.pull(PULL, 1.0);
    assert_eq!(hand.confirmed(), 1);
    hand.rest();
    assert!(!hand.has(PULL));
    assert_eq!(hand.confirmed(), 1);
}

#[test]
fn the_keyboard_can_pull_as_well() {
    let mut hand = Hand::with_ticket(World::Live);
    hand.harness.get_by_label(PULL).focus();
    hand.steps(2);
    for press in 1..=5 {
        assert_eq!(hand.confirmed(), 0, "after {press} presses");
        hand.key(Modifiers::NONE, Key::ArrowRight);
    }
    assert_eq!(hand.confirmed(), 1);
}

#[test]
fn leaving_a_ticket_sends_nothing() {
    for way in [
        "key Escape",
        "click 취소",
        "click 닫기",
        "press 20 300; release 20 300",
    ] {
        let mut hand = Hand::with_ticket(World::Sample);
        hand.play(way);
        hand.rest();
        assert!(hand.app().dialog.is_none(), "{way} leaves it open");
        assert_eq!(hand.confirmed(), 0, "{way}");
    }
}

#[test]
fn what_is_blocked_can_not_be_sent() {
    for world in [World::Sample, World::Live] {
        let mut hand = Hand::new(world);
        hand.play("trade NVDA; tickets blocked; click 주문 가능 금액의 10%; rest");
        hand.play("click 주문 확인; rest");
        assert!(hand.has("주문 가능 금액이 부족합니다."));
        assert!(!hand.has(SEND) && !hand.has(PULL));
        hand.click("돌아가기");
        assert!(hand.app().dialog.is_none());
        assert_eq!(hand.confirmed(), 0);
    }
}

#[test]
fn what_is_over_has_to_be_checked_again() {
    let mut hand = Hand::new(World::Live);
    hand.play("trade NVDA; tickets over; click 주문 가능 금액의 10%; rest");
    hand.play("click 주문 확인; rest");
    assert!(!hand.has(PULL));
    hand.engine.change_tickets(|_| {});
    hand.click("다시 확인하기");
    hand.rest();
    let drafts = hand.drafts();
    assert_eq!(drafts.len(), 2);
    assert_eq!(drafts[0], drafts[1]);
    assert_eq!(hand.confirmed(), 0);
    assert!(hand.has(PULL));
}

/// A ticket belongs to the kind of money that it was checked for.
#[test]
fn a_ticket_never_outlives_its_kind_of_money() {
    let mut hand = Hand::with_ticket(World::Live);
    hand.engine.push(vs_core::Event::Mode(TradeMode::Paper));
    hand.rest();
    assert!(hand.app().dialog.is_none());
    // One that comes too late isn't shown either.
    hand.play("click 주문 가능 금액의 10%; rest");
    let ticket = hand.engine.live_ticket(&hand.drafts()[0]);
    assert_eq!(ticket.mode, TradeMode::Live);
    hand.engine.push(vs_core::Event::Ticket(Box::new(ticket)));
    hand.rest();
    assert!(hand.app().dialog.is_none());
    assert_eq!(hand.confirmed(), 0);
}

/// An answer may come after the user has gone on to something else.
#[test]
fn only_the_ticket_that_was_asked_for_last_is_shown() {
    const ASK: &str = "click 주문 가능 금액의 50%; rest; click 주문 확인; rest";
    let answer = |hand: &mut Hand, draft: &vs_core::OrderDraft| {
        let ticket = hand.engine.live_ticket(draft);
        hand.engine.push(vs_core::Event::Ticket(Box::new(ticket)));
        hand.rest();
    };
    let mut hand = Hand::new(World::Live);
    hand.engine.think();
    hand.play(&format!("trade NVDA; {ASK}"));
    hand.play("trade AAPL");
    let nvidia = hand.drafts()[0].clone();
    answer(&mut hand, &nvidia);
    assert!(hand.app().dialog.is_none());
    hand.play(ASK);
    let apple = hand.drafts()[1].clone();
    let other = vs_core::OrderDraft {
        size: OrderSize::Shares(dec!(77)),
        ..apple.clone()
    };
    answer(&mut hand, &other);
    assert!(hand.app().dialog.is_none());
    answer(&mut hand, &apple);
    assert!(hand.has(PULL));
    // It would change what is about to be confirmed.
    answer(&mut hand, &other);
    assert!(hand.has(PULL) && !hand.texts().iter().any(|t| t.contains("77주")));
    // Nobody waits for another one once the sheet is closed.
    hand.play("key Escape; rest");
    answer(&mut hand, &apple);
    assert!(hand.app().dialog.is_none());
    hand.play("tickets over; click 주문 확인; rest");
    answer(&mut hand, &apple);
    hand.play("click 다시 확인하기; key Escape; rest");
    answer(&mut hand, &apple);
    assert!(hand.app().dialog.is_none());
}

#[test]
fn a_price_of_the_book_is_taken_over() {
    let mut hand = Hand::new(World::Sample);
    hand.play("trade NVDA; click 시장가; rest; click 매수 호가 172.33; rest");
    hand.play("focus 주문 수량; text 1; click 주문 확인; rest");
    assert_eq!(hand.drafts()[0].price, OrderPrice::Limit(dec!(172.33)));
}

#[test]
fn american_stocks_are_bought_for_an_amount_of_dollars() {
    let mut hand = Hand::new(World::Sample);
    hand.play("trade NVDA; click 금액으로 주문; rest; focus 주문 금액; text 50.5; rest");
    hand.play("click 주문 확인; rest");
    let drafts = hand.drafts();
    assert_eq!(drafts[0].size, OrderSize::Amount(dec!(50.5)));
    assert_eq!(drafts[0].price, OrderPrice::Market);
    assert!(hand.texts().iter().any(|t| t.contains("$50.50")));
    // There is no such thing in Korea.
    hand.play("key Escape; rest; trade 005930");
    assert!(!hand.has("금액으로 주문"));
}

#[test]
fn whatever_can_order_says_whose_money_it_is() {
    tour(Choices::default(), crate::LEAST, false, |_, hand, _| {
        let is_live = hand.app().store.mode == TradeMode::Live;
        let line = match is_live {
            true => "실거래 · 실제 돈으로 주문합니다",
            false => "모의투자 · 실제 주문이 아닙니다",
        };
        let mut wrong = Vec::new();
        if hand.has_control(CHECK) && !hand.has(line) {
            wrong.push(format!("nothing says '{line}'"));
        }
        for name in hand.names() {
            let is_slider = name.starts_with("밀어서");
            if is_slider && !["실제", "실거래"].iter().any(|w| name.contains(w)) {
                wrong.push(format!("'{name}' moves real money and doesn't say so"));
            }
            // A click is never enough for it.
            if is_live && name.contains("주문 넣기") {
                wrong.push(format!("'{name}' is there while real money is used"));
            }
        }
        wrong
    });
}

/// An order can say more than its state does, whether a rule has made it or not.
/// Its order is done, or it is paused, but nobody knows that the broker has forgotten it.
#[test]
fn a_rule_that_the_broker_still_has_says_so() {
    let mut hand = Hand::new(World::Live);
    let mut rules = hand.app().store.rules.clone();
    let rule = rules.iter_mut().find(|r| r.draft.name == "애플 손절·익절");
    let rule = rule.expect("the rule");
    (rule.state, rule.is_registered) = (RuleState::Done, true);
    let texts = |hand: &mut Hand| {
        hand.play("page 매매; scroll -99; rest");
        hand.texts().join("\n")
    };
    hand.engine.push(vs_core::Event::Rules(rules.clone()));
    let shown = texts(&mut hand);
    assert!(shown.contains("토스증권에 아직 등록돼 있습니다"), "{shown}");
    hand.engine.push(vs_core::Event::Orders(Vec::new()));
    hand.engine.push(vs_core::Event::Mode(TradeMode::Paper));
    hand.play("page 매매; rest");
    assert!(hand.has("실거래 규칙 1개가 토스증권에 등록돼 있습니다."));
    for rule in &mut rules {
        rule.is_registered = false;
    }
    hand.engine.push(vs_core::Event::Rules(rules));
    let shown = texts(&mut hand);
    assert!(!shown.contains("등록돼 있습니다"), "{shown}");
}

#[test]
fn what_is_known_about_an_order_is_shown() {
    const ELSEWHERE: &str = "다른 곳에서 낸 주문";
    const ENDED: &str = "당일 주문이어서 장이 끝나며 취소되었습니다.";
    let mut hand = Hand::new(World::Live);
    let mut orders = hand.app().store.orders.clone();
    orders[0].note = Some(ELSEWHERE.into());
    orders[1].state = vs_core::OrderState::Canceled;
    orders[1].note = Some(ENDED.into());
    hand.engine.push(vs_core::Event::Orders(orders));
    hand.play("page 매매");
    let says = |hand: &Hand, what: &str| hand.texts().iter().any(|t| t.contains(what));
    assert!(says(&hand, ELSEWHERE));
    // What is over has its reason where there is room for it.
    assert!(!says(&hand, ENDED));
    hand.play("scroll -99; hover 테슬라 매도 주문; rest; run 60");
    assert!(says(&hand, ENDED));
}

/// The screen looks again by itself whether there is still no answer.
#[test]
fn an_order_that_nobody_could_check_can_be_asked_for_again() {
    const WAITING: &str = "확인하는 중";
    const PATIENCE: Duration = Duration::from_secs(11);
    let mut hand = Hand::new(World::Live);
    hand.engine.think();
    hand.play("trade NVDA; click 주문 가능 금액의 10%; rest");
    assert!(!hand.sees(WAITING) && hand.pause() > PATIENCE);
    hand.play("click 주문 확인; rest");
    assert!(hand.sees(WAITING) && hand.pause() < PATIENCE);
    hand.wait(10.0);
    assert!(!hand.sees(WAITING));
    hand.play("click 주문 확인; rest");
    assert_eq!(hand.drafts().len(), 2);
    assert!(!hand.has_traded());
}

/// Nobody orders that much, but it can be typed.
#[test]
fn the_largest_numbers_do_no_harm() {
    let most = Decimal::MAX;
    let mut hand = Hand::new(World::Sample);
    for (symbol, kind, field) in [
        ("005930", "지정가", "주문 가격"),
        ("NVDA", "지정가", "주문 수량"),
        ("NVDA", "금액", "주문 금액"),
    ] {
        hand.play(&format!("trade {symbol}; click {kind}; rest"));
        hand.play(&format!("focus {field}; key ctrl+A; text {most}; rest"));
        hand.play("key ArrowUp; rest; key Tab; rest");
    }
    assert!(!hand.has_traded());
}

// --- Real money ---------------------------------------------------------------

/// What was the other kind of money before is the one in use now.
#[test]
fn the_lists_are_about_the_new_mode() {
    const OTHER: &str = "다른 거래 방식의 주문과 규칙 보기";
    let mut hand = Hand::new(World::Live);
    hand.play(&format!("page 매매; click {OTHER}; rest"));
    assert!(!hand.has(OTHER));
    hand.engine.push(vs_core::Event::Mode(TradeMode::Paper));
    hand.rest();
    assert!(hand.has(OTHER));
}

#[test]
fn switching_to_real_money_takes_a_pull() {
    let mut hand = Hand::new(World::Live);
    hand.play("click 거래 방식: 실거래; rest; click 모의투자로 돌아가기; rest");
    assert_eq!(hand.app().store.mode, TradeMode::Paper);
    hand.engine.forget();
    hand.play("click 거래 방식: 모의투자; rest");
    hand.try_everything_but_pulling("밀어서 실거래 켜기");
    assert!(!hand.has_traded());
    hand.pull("밀어서 실거래 켜기", 1.0);
    hand.rest();
    assert!(hand.sent().contains(&Command::SetMode(TradeMode::Live)));
    assert!(hand.has("거래 방식: 실거래"));
}

#[test]
fn without_an_account_there_is_no_real_money() {
    let mut hand = Hand::new(World::Sample);
    hand.play("click 거래 방식: 모의투자; rest");
    assert!(!hand.has("밀어서 실거래 켜기"));
    hand.play("click 설정에서 연결하기; rest");
    assert_eq!(hand.app().page, Page::Settings);
    assert!(!hand.has_traded());
}

fn stop_with_the_mouse(hand: &mut Hand) {
    // The one above a sheet is the last one.
    let place = *hand.places("모두 중지").last().expect("a button");
    hand.click_at(place.center());
}

fn stop_with_keys(hand: &mut Hand) {
    hand.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::X);
}

#[test]
fn everything_can_be_stopped_from_everywhere() {
    for script in [
        "page 홈",
        "page 계좌",
        "open NVDA",
        "page 매매",
        "page 뉴스",
        "page 설정",
        "page 홈; key ctrl+K; rest",
        "page 홈; key ctrl+J; rest",
        "page 홈; click 거래 방식: 실거래; rest",
        "trade NVDA; click 주문 가능 금액의 10%; rest; click 주문 확인; rest",
        "page 매매; enter 규칙 만들기; rest",
        "page 매매; enter 애플 손절·익절 삭제; rest",
    ] {
        for stop in [stop_with_the_mouse, stop_with_keys] {
            let mut hand = Hand::new(World::Live);
            hand.play(script);
            stop(&mut hand);
            let sent = hand.sent();
            let stops = sent.iter().filter(|c| **c == Command::StopAll);
            assert_eq!(stops.count(), 1, "{script}");
            hand.rest();
            assert!(!hand.app().is_covered(), "{script}");
            assert_eq!(hand.app().store.mode, TradeMode::Paper, "{script}");
            assert!(hand.app().stop_place.is_none(), "{script}");
        }
    }
}

/// The app starts in paper mode every time, and what was made with real money goes on.
#[test]
fn what_is_live_can_be_stopped_in_paper_mode_as_well() {
    let on_paper = |[has_rules, has_orders, is_elsewhere]: [bool; 3], script: &str| {
        let mut hand = Hand::new(World::Live);
        let store = &hand.app().store;
        let (mut rules, mut orders) = (store.rules.clone(), store.orders.clone());
        rules.retain(|r| has_rules || r.mode == TradeMode::Paper);
        orders.retain(|o| has_orders || o.mode == TradeMode::Paper);
        hand.engine.push(vs_core::Event::Rules(rules));
        hand.engine.push(vs_core::Event::Orders(orders));
        hand.engine.push(vs_core::Event::Mode(TradeMode::Paper));
        if is_elsewhere {
            hand.engine.push(elsewhere(Some("···· 5678"), 1, 0));
        }
        hand.rest();
        hand.play(script);
        hand
    };
    let all = [
        [true, false, false],
        [false, true, false],
        [false, false, true],
    ];
    for script in [
        "page 홈",
        "page 계좌",
        "page 매매",
        "page 홈; key ctrl+K; rest",
        "page 홈; click 거래 방식: 모의투자; rest",
    ] {
        for what in all {
            for stop in [stop_with_the_mouse, stop_with_keys] {
                let mut hand = on_paper(what, script);
                stop(&mut hand);
                assert!(hand.sent().contains(&Command::StopAll), "{script}");
                // It goes as soon as there is nothing left.
                hand.rest();
                assert!(!hand.has_control("모두 중지"), "{script}");
            }
        }
        let mut hand = on_paper([false; 3], script);
        assert!(!hand.has_control("모두 중지"), "{script}");
        stop_with_keys(&mut hand);
        assert!(!hand.sent().contains(&Command::StopAll), "{script}");
    }
}

/// What is left in one account that isn't on screen.
fn elsewhere(account: Option<&str>, orders: usize, rules: usize) -> vs_core::Event {
    let account = account.map(Into::into);
    vs_core::Event::Elsewhere(vec![vs_core::Elsewhere {
        account,
        orders,
        rules,
    }])
}

#[test]
fn what_goes_on_in_another_account_is_told_with_its_name() {
    const OTHER: &str = "화면에 없는 계좌 ···· 5678에 실거래 ";
    const UNREACHED: &str = "지금 키로 볼 수 없는 계좌에 실거래 ";
    const GO: &str = "설정에서 계좌 바꾸기";
    let says = |hand: &Hand, what: &str| hand.texts().iter().any(|t| t.contains(what));
    for mode in [TradeMode::Paper, TradeMode::Live] {
        for (orders, rules, text) in [
            (1, 2, "미체결 주문 1건과 규칙 2개가 있습니다."),
            (3, 0, "미체결 주문 3건이 있습니다."),
            (0, 1, "규칙 1개가 있습니다."),
        ] {
            let mut hand = Hand::new(World::Live);
            hand.engine.push(vs_core::Event::Mode(mode));
            hand.play("page 매매; rest");
            assert!(!says(&hand, OTHER) && !hand.has_control(GO));
            hand.engine
                .push(elsewhere(Some("···· 5678"), orders, rules));
            hand.rest();
            assert!(says(&hand, &format!("{OTHER}{text}")), "{text}");
            // The mode of trading is about all of them.
            hand.click(&format!(
                "거래 방식: {}",
                crate::ui::chrome::mode_name(mode == TradeMode::Live)
            ));
            hand.rest();
            let told = hand.texts();
            let told = told
                .iter()
                .filter(|t| t.contains(&format!("{OTHER}{text}")));
            assert_eq!(told.count(), 2, "{text}");
            hand.key(Modifiers::NONE, Key::Escape);
            hand.rest();
            hand.click(GO);
            hand.rest();
            assert_eq!(hand.app().page, Page::Settings);
            // Another one is chosen here, but not if these keys don't know it.
            hand.play("page 매매; rest");
            hand.engine.push(elsewhere(None, orders, rules));
            hand.rest();
            assert!(says(&hand, &format!("{UNREACHED}{text}")), "{text}");
            assert!(
                says(&hand, "토스증권 앱에서만 취소할 수 있습니다."),
                "{text}"
            );
            assert!(!hand.has_control(GO));
        }
    }
}

// --- Rules ----------------------------------------------------------------------

#[test]
fn a_rule_for_real_money_is_explained_and_pulled() {
    let mut hand = Hand::new(World::Live);
    hand.play("open NVDA; page 매매; enter 규칙 만들기; rest");
    hand.click("다음: 실거래 규칙 확인");
    hand.rest();
    assert!(hand.has("앱을 닫거나 컴퓨터를 꺼도 계속 실행됩니다."));
    assert!(hand.has("조건이 맞으면 다시 묻지 않고 실제 돈으로 주문합니다."));
    let slide = "밀어서 실제 매수 규칙 시작";
    hand.try_everything_but_pulling(slide);
    assert!(!hand.has_traded());
    hand.pull(slide, 1.0);
    hand.rest();
    let sent = hand.sent();
    let rules = sent.iter().filter(|c| matches!(c, Command::CreateRule(_)));
    assert_eq!(rules.count(), 1);
}

/// What the assistant writes about the last one would be of no use.
#[test]
fn nobody_waits_for_a_rule_about_another_stock() {
    let mut hand = Hand::new(World::Sample);
    hand.engine.think();
    hand.play("open NVDA; page 매매; enter 규칙 만들기; rest; focus 규칙을 말로 적기");
    hand.play("text 많이 떨어지면 사 줘; click AI로 양식 채우기; rest");
    let sent = hand.sent();
    let Some(Command::AskAi(id, _)) = sent.last() else {
        panic!("the last command is {:?}", sent.last());
    };
    hand.play("click 규칙의 종목; rest; click 애플; rest");
    assert!(hand.has("규칙의 종목: 애플"));
    assert!(hand.sent().contains(&Command::CancelAi(*id)));
}

/// Like an order: with what it comes to, and with what the broker warns of.
#[test]
fn a_rule_is_checked_before_it_can_be_pulled() {
    const SLIDE: &str = "밀어서 실제 매수 규칙 시작";
    let says = |hand: &Hand, what: &str| hand.texts().iter().any(|t| t.contains(what));
    let answer = |hand: &mut Hand, ticket: RuleTicket| {
        hand.engine
            .push(vs_core::Event::RuleTicket(Box::new(ticket)));
        hand.rest();
    };
    let mut hand = Hand::new(World::Live);
    hand.engine.think();
    hand.play("open NVDA; page 매매; enter 규칙 만들기; rest; click 다음: 실거래 규칙 확인; rest");
    let sent = hand.sent();
    let Some(Command::CheckRule(draft)) = sent.last() else {
        panic!("the last command is {:?}", sent.last());
    };
    // Nothing starts before it is known what it means.
    hand.pull(SLIDE, 1.0);
    hand.rest();
    assert!(!hand.has_traded());
    // Neither with the answer to another question.
    let other = vs_core::RuleDraft {
        quantity: dec!(77),
        ..draft.clone()
    };
    let other = hand.engine.live_rule_ticket(&other);
    answer(&mut hand, other);
    hand.pull(SLIDE, 1.0);
    hand.rest();
    assert!(!hand.has_traded());
    let ticket = RuleTicket {
        amount: Some(dec!(163.68)),
        warnings: vec!["투자 유의 사항: 투자경고 종목 지정".into()],
        ..hand.engine.live_rule_ticket(draft)
    };
    answer(&mut hand, ticket);
    assert!(says(&hand, "투자경고 종목 지정") && says(&hand, "$163.68"));
    hand.pull(SLIDE, 1.0);
    hand.rest();
    assert_eq!(
        hand.sent().last(),
        Some(&Command::CreateRule(draft.clone()))
    );
}

/// The broker gets a limit for it. That is what the page says, and what starts.
#[test]
fn a_rule_that_buys_at_the_market_price_is_confirmed_with_its_limit() {
    const SLIDE: &str = "밀어서 실제 매수 규칙 시작";
    let mut hand = Hand::new(World::Live);
    hand.engine.think();
    hand.play("open NVDA; page 매매; enter 규칙 만들기; rest; click 다음: 실거래 규칙 확인; rest");
    let sent = hand.sent();
    let Some(Command::CheckRule(draft)) = sent.last() else {
        panic!("the last command is {:?}", sent.last());
    };
    assert_eq!(draft.price, OrderPrice::Market);
    let price = OrderPrice::Limit(dec!(170.25));
    let ticket = RuleTicket {
        price,
        ..hand.engine.live_rule_ticket(draft)
    };
    hand.engine
        .push(vs_core::Event::RuleTicket(Box::new(ticket)));
    hand.rest();
    let text = "$170.25에 지정가로 매수합니다.";
    assert!(hand.texts().iter().any(|t| t.contains(text)));
    hand.pull(SLIDE, 1.0);
    hand.rest();
    let expected = vs_core::RuleDraft {
        price,
        ..draft.clone()
    };
    assert_eq!(hand.sent().last(), Some(&Command::CreateRule(expected)));
}

/// The broker doesn't know that a daily rule is for one order.
#[test]
fn only_a_price_rule_ends_after_one_order_whatever_the_app_does() {
    let mut hand = Hand::new(World::Live);
    let says = |hand: &Hand, what: &str| hand.texts().iter().any(|t| t.contains(what));
    hand.play("open NVDA; page 매매; enter 규칙 만들기; rest; click 다음: 실거래 규칙 확인; rest");
    assert!(says(&hand, "까지 기다리며, 한 번 주문하면 끝납니다."));
    hand.play("click 뒤로; rest; click 골든크로스; rest; click 다음: 실거래 규칙 확인; rest");
    let text = "까지 기다리며, 앱이 켜져 있으면 한 번 주문하고 끝납니다.";
    assert!(says(&hand, text));
}

/// On the page of a new rule as well as on the one on which an old one starts again.
#[test]
fn an_american_rule_says_what_it_does_outside_of_the_regular_session() {
    const FILLS: &str = "정규장이 아닐 때도 조건이 맞으면 주문하고, 그때 체결될 수 있습니다.";
    const WHY: &str = "정규장이 아닐 때 조건이 맞으면 시장가 주문이 거부될 수 있습니다.";
    let mut hand = Hand::new(World::Live);
    hand.play("open AAPL; page 매매; enter 규칙 만들기; rest; click 다음: 실거래 규칙 확인; rest");
    assert!(!hand.has(WHY), "both orders of it have a limit");
    assert!(hand.has(FILLS));
    hand.play("click 뒤로; rest; click 가격이 오르면; rest; click 다음: 실거래 규칙 확인; rest");
    assert!(hand.has("밀어서 실제 매도 규칙 시작") && hand.has(WHY));
    let mut rules = hand.app().store.rules.clone();
    let rule = rules.iter_mut().find(|r| r.id == "l-r").unwrap();
    rule.state = RuleState::Paused;
    rule.is_registered = false;
    rule.draft.trigger = Trigger::PriceAtLeast(dec!(260));
    rule.draft.price = OrderPrice::Market;
    hand.engine.push(vs_core::Event::Rules(rules));
    hand.play("key Escape; rest; page 매매; enter 애플 손절·익절 다시 시작; rest");
    assert!(hand.has("밀어서 실거래 규칙 시작") && hand.has(WHY));
}

#[test]
fn a_rule_that_nobody_could_check_is_asked_about_again() {
    let mut hand = Hand::new(World::Live);
    hand.engine.think();
    hand.play("open NVDA; page 매매; enter 규칙 만들기; rest; click 다음: 실거래 규칙 확인; rest");
    let asked = |hand: &Hand| {
        let sent = hand.sent();
        let asked = sent.iter().filter(|c| matches!(c, Command::CheckRule(_)));
        asked.count()
    };
    assert_eq!((asked(&hand), hand.has("다시 확인하기")), (1, false));
    hand.play("run 700; click 다시 확인하기; rest");
    assert_eq!((asked(&hand), hand.has("다시 확인하기")), (2, false));
    assert!(!hand.has_traded());
}

#[test]
fn a_rule_that_cant_start_can_not_be_pulled() {
    let mut hand = Hand::new(World::Live);
    hand.engine.think();
    for (script, slide) in [
        (
            "open NVDA; page 매매; enter 규칙 만들기; rest; click 다음: 실거래 규칙 확인; rest",
            "밀어서 실제 매수 규칙 시작",
        ),
        (
            "key Escape; rest; page 매매; enter 애플 손절·익절 일시 정지; rest; \
             enter 애플 손절·익절 다시 시작; rest",
            "밀어서 실거래 규칙 시작",
        ),
    ] {
        hand.play(script);
        assert!(hand.has(slide), "{script}");
        let sent = hand.sent();
        let Some(Command::CheckRule(draft)) = sent.last() else {
            panic!("the last command is {:?}", sent.last());
        };
        let why = "이미 조건을 충족합니다. 조건을 다시 정해 주세요.";
        let ticket = RuleTicket {
            blocks: vec![why.into()],
            ..hand.engine.live_rule_ticket(draft)
        };
        hand.engine
            .push(vs_core::Event::RuleTicket(Box::new(ticket)));
        hand.rest();
        assert!(hand.has(why) && !hand.has(slide), "{script}");
        assert!(!hand.has_traded(), "{script}");
    }
}

/// The broker takes both orders of a bracket only with a limit, and each has its own.
#[test]
fn a_bracket_for_real_money_names_the_prices_of_both_orders() {
    const SLIDE: &str = "밀어서 실제 매도 규칙 시작";
    let mut hand = Hand::new(World::Live);
    hand.play("open AAPL; page 매매; enter 규칙 만들기; rest; click 다음: 실거래 규칙 확인; rest");
    let says = |hand: &Hand, what: &str| hand.texts().iter().any(|t| t.contains(what));
    assert!(says(
        &hand,
        "손절은 $212.91, 익절은 $266.13에 지정가로 매도합니다."
    ));
    hand.play("click 뒤로; rest; focus 손절 주문 가격; text 210; rest");
    hand.play("focus 익절 주문 가격; text 265.5; rest; click 다음: 실거래 규칙 확인; rest");
    assert!(says(
        &hand,
        "손절은 $210.00, 익절은 $265.50에 지정가로 매도합니다."
    ));
    hand.pull(SLIDE, 1.0);
    hand.rest();
    let sent = hand.sent();
    let Some(Command::CreateRule(draft)) = sent.last() else {
        panic!("no rule but {:?}", sent.last());
    };
    assert_eq!(draft.price, OrderPrice::Limit(dec!(210)));
    assert_eq!(draft.profit_limit, Some(dec!(265.5)));
}

#[test]
fn a_rule_for_real_money_only_goes_on_after_a_pull() {
    let mut hand = Hand::new(World::Live);
    hand.play("page 매매; enter 애플 손절·익절 일시 정지; rest");
    let paused = Command::SetRuleActive("l-r".into(), false);
    assert_eq!(hand.sent().last(), Some(&paused));
    hand.play("enter 애플 손절·익절 다시 시작; rest");
    // Both orders have their own amount.
    for amount in ["$2,508.00", "$3,120.00"] {
        assert!(hand.texts().iter().any(|t| t.contains(amount)), "{amount}");
    }
    hand.try_everything_but_pulling("밀어서 실거래 규칙 시작");
    assert!(!hand.has_traded());
    hand.pull("밀어서 실거래 규칙 시작", 1.0);
    let active = Command::SetRuleActive("l-r".into(), true);
    assert_eq!(hand.sent().last(), Some(&active));
}

#[test]
fn a_rule_on_paper_is_created_from_the_form() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA; page 매매; enter 규칙 만들기; rest; click 모의 규칙 만들기; rest");
    let sent = hand.sent();
    let Some(Command::CreateRule(draft)) = sent.last() else {
        panic!("no rule but {:?}", sent.last());
    };
    assert_eq!(draft.symbol, Symbol::new("NVDA"));
    assert!(matches!(draft.trigger, Trigger::PriceAtMost(_)));
    let rules = &hand.app().store.rules;
    assert!(
        rules
            .iter()
            .any(|r| r.draft == *draft && r.state == RuleState::Watching)
    );
    assert!(hand.app().dialog.is_none());
}

#[test]
fn deleting_asks_first() {
    let mut hand = Hand::new(World::Live);
    hand.play("page 매매; enter 애플 손절·익절 삭제; rest");
    let delete = Command::DeleteRule("l-r".into());
    assert!(!hand.sent().contains(&delete));
    hand.play("click 취소; rest");
    assert!(!hand.sent().contains(&delete));
    hand.play("enter 애플 손절·익절 삭제; rest; click 삭제; rest");
    assert!(hand.sent().contains(&delete));
}
