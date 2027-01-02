//! Orders from the first look to their end, judged by what the server has received.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rust_decimal::dec;
use serde_json::{Value, json};
use vs_core::{
    Command, Event, Limits, OrderPrice, OrderSize, OrderState, RuleState, Side, Symbol, TradeMode,
    Trigger,
};

use super::screen::{Screen, buy, draft, sell, symbol, won};
use super::server::{ACCOUNT, Act, MORNING, Seen, refusal};
use crate::disk::Folder;
use crate::hours::tests::at;
use crate::journal::{Entry, Fate, Journal, What};

const ORDERS: &str = "/api/v1/orders";

fn sent(screen: &Screen) -> Vec<Seen> {
    screen.server.world().calls("POST", ORDERS)
}

fn key(seen: &Seen) -> String {
    seen.body["clientOrderId"].as_str().unwrap().to_owned()
}

/// One share of Apple for at most 190 dollars.
fn one_apple() -> Value {
    json!({"symbol": "AAPL", "side": "BUY", "orderType": "LIMIT", "price": "190",
        "quantity": "1"})
}

#[test]
fn an_american_order_is_checked_sent_and_followed_to_its_end() {
    let screen = Screen::live();
    let ticket = screen.check(buy("AAPL", dec!(199.5), 2));
    assert_eq!((ticket.mode, ticket.amount), (TradeMode::Live, dec!(399)));
    assert_eq!(ticket.fee, Some(dec!(0.4)));
    assert_eq!(ticket.available, Some(dec!(3_000)));
    assert_eq!(
        (ticket.blocks.len(), ticket.name.as_str()),
        (0, "종목 AAPL")
    );
    // Nothing has left before the second step.
    assert!(sent(&screen).is_empty());
    screen.send(Command::ConfirmOrder(ticket.id));
    screen.hear("주문 접수: 종목 AAPL 매수 2주, 지정가 $199.50");
    let all = sent(&screen);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].account, Some(ACCOUNT.to_string()));
    let id = key(&all[0]);
    assert!(id.len() <= 36 && id.starts_with("vs-"));
    let expected = json!({"clientOrderId": id, "symbol": "AAPL", "side": "BUY",
        "orderType": "LIMIT", "price": "199.5", "quantity": "2", "confirmHighValueOrder": false});
    assert_eq!(all[0].body, expected);
    let order = screen.wait_live(OrderState::Pending);
    assert_eq!(order.price, OrderPrice::Limit(dec!(199.5)));
    let id = screen.server.world().orders[0].id.clone();
    screen.wait("the id of the broker", |s| s.order(&id).is_some());
    screen.server.world().fill(&id, dec!(199.4));
    screen.hear("체결: 종목 AAPL 매수 2주, 지정가 $199.50: 2주, 평균 $199.40");
    let order = screen.wait_live(OrderState::Filled);
    assert_eq!(
        (order.filled, order.average_fill),
        (dec!(2), Some(dec!(199.4)))
    );
    // Made-up money stays out of it.
    let seen = screen.seen();
    let paper = seen.store.paper_portfolio.as_ref().unwrap();
    assert!(paper.holdings.is_empty() && paper.cash.unwrap().usd == dec!(10_000));
}

#[test]
fn a_ticket_is_good_for_one_order() {
    let screen = Screen::live();
    let ticket = screen.order(buy("AAPL", dec!(190), 1));
    screen.send(Command::ConfirmOrder(ticket.id));
    screen.hear("이미 보냈거나 지난 주문 확인");
    screen.hear("주문 접수");
    screen.send(Command::ConfirmOrder(ticket.id));
    screen.rest();
    assert_eq!(sent(&screen).len(), 1);
}

#[test]
fn a_ticket_runs_out() {
    let mut screen = Screen::off();
    screen.pace.ticket = Duration::from_millis(40);
    screen.connect();
    screen.go_live(50_000_000, 50_000_000, 9);
    let ticket = screen.check(buy("AAPL", dec!(190), 1));
    assert!(ticket.blocks.is_empty());
    std::thread::sleep(Duration::from_millis(50));
    screen.send(Command::ConfirmOrder(ticket.id));
    screen.hear("확인 시간이 지났습니다");
    assert!(sent(&screen).is_empty());
}

/// The holdings are worth showing without it, but it mustn't look as if there were none.
#[test]
fn cash_that_the_broker_doesnt_tell_is_unknown() {
    let mut screen = Screen::off();
    let why = Act::Say(400, refusal("invalid-request"));
    let mut world = screen.server.world();
    world.trouble("GET", "/api/v1/buying-power", why, 1000);
    drop(world);
    screen.connect();
    let cash = |s: &super::screen::Seen| s.store.account_portfolio.as_ref().unwrap().cash;
    assert_eq!(cash(&screen.seen()), None);
    assert!(screen.seen().has_told("주문 가능 금액을 불러오지 못함"));
    assert!(!screen.seen().has_told("0으로"));
    screen.server.world().calm();
    screen.send(Command::Refresh);
    screen.wait("the cash", |s| {
        cash(s).is_some_and(|c| c.usd == dec!(3_000))
    });
    // An answer without the number doesn't say that there is none.
    let odd = Act::Say(200, json!({"result": {"currency": "USD"}}));
    let mut world = screen.server.world();
    world.trouble("GET", "/api/v1/buying-power", odd, 1000);
    drop(world);
    screen.send(Command::Refresh);
    screen.wait("no cash", |s| cash(s).is_none());
}

#[test]
fn a_change_of_mode_ends_all_tickets() {
    let screen = Screen::live();
    let real = screen.check(buy("AAPL", dec!(190), 1));
    screen.send(Command::SetMode(TradeMode::Paper));
    screen.send(Command::ConfirmOrder(real.id));
    screen.hear("거래 모드나 계좌, 연결이 바뀌었습니다");
    // Also if the mode is the same again.
    let paper = screen.check(buy("AAPL", dec!(190), 1));
    assert_eq!(paper.mode, TradeMode::Paper);
    screen.send(Command::SetMode(TradeMode::Live));
    screen.send(Command::SetMode(TradeMode::Paper));
    screen.send(Command::ConfirmOrder(paper.id));
    screen.rest();
    assert!(sent(&screen).is_empty());
    let seen = screen.seen();
    assert!(seen.store.orders.is_empty(), "{:?}", seen.store.orders);
}

#[test]
fn an_order_whose_answer_is_lost_is_asked_for_with_the_same_id() {
    for act in [Act::DoAndHangUp, Act::DoAndPage(504), Act::Page(502)] {
        let screen = Screen::live();
        screen
            .server
            .world()
            .trouble("POST", ORDERS, act.clone(), 1);
        screen.order(buy("AAPL", dec!(190), 1));
        screen.hear("주문 접수");
        let all = sent(&screen);
        assert_eq!(all.len(), 2, "{act:?}");
        assert_eq!(all[0].body, all[1].body);
        assert_eq!(screen.server.world().orders.len(), 1, "{act:?}");
    }
}

#[test]
fn an_order_that_may_exist_isnt_sent_again_but_looked_for() {
    let screen = Screen::live();
    let times = 1 + screen.pace.resend.len();
    let act = Act::DoAndHangUp;
    // Until the list can be read, nobody knows.
    let blocked = Act::Say(500, refusal("internal-error"));
    let mut world = screen.server.world();
    world.trouble("POST", ORDERS, act, times);
    world.trouble("GET", ORDERS, blocked, usize::MAX);
    drop(world);
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("같은 주문을 다시 내지 말고");
    let unknown = screen.wait_live(OrderState::Unknown);
    assert!(unknown.note.is_some());
    // Nothing else for this stock meanwhile, and it can't be canceled without its id.
    let ticket = screen.check(buy("AAPL", dec!(190), 1));
    assert!(
        ticket.blocks.iter().any(|b| b.contains("접수 여부")),
        "{ticket:?}"
    );
    screen.send(Command::CancelOrder(unknown.id));
    screen.hear("확인되면 취소할 수 있습니다");
    screen.server.world().calm();
    screen.hear("접수된 것을 확인했습니다");
    let id = screen.server.world().orders[0].id.clone();
    screen.wait("the order", |s| {
        s.order(&id).is_some_and(|o| o.state == OrderState::Pending)
    });
    assert_eq!(sent(&screen).len(), times);
    assert_eq!(screen.server.world().orders.len(), 1);
}

/// The same request is repeated for minutes before its answer counts as lost.
#[test]
fn nothing_else_is_ordered_for_a_stock_while_an_order_has_no_answer_yet() {
    let screen = Screen::live();
    let gate = Arc::new(AtomicBool::new(false));
    let late = Act::Late(gate.clone());
    screen.server.world().trouble("POST", ORDERS, late, 1);
    let before = screen.check(buy("AAPL", dec!(190), 1));
    screen.order(buy("AAPL", dec!(190), 1));
    screen.send(Command::ConfirmOrder(before.id));
    screen.hear("주문을 보내지 않음: 이 종목에 접수 여부를 확인하지 못한 주문이 있습니다");
    let why = |order| screen.check(order).blocks.join(" ");
    assert!(why(buy("AAPL", dec!(190), 1)).contains("접수 여부"));
    assert_eq!(why(buy("NVDA", dec!(140), 1)), "");
    gate.store(true, Ordering::Relaxed);
    screen.hear("주문 접수");
    assert_eq!(why(buy("AAPL", dec!(190), 1)), "");
    assert_eq!(sent(&screen).len(), 1);
}

#[test]
fn the_first_of_several_equal_orders_is_the_lost_one() {
    let screen = Screen::live();
    let times = 1 + screen.pace.resend.len();
    let mut world = screen.server.world();
    world.trouble("POST", ORDERS, Act::DoAndHangUp, times);
    // Somebody does the same again elsewhere before that is clear.
    let later = world.now() + chrono::Duration::seconds(20);
    world.place("again", one_apple()).at = later;
    drop(world);
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear(
        "같은 주문이 여러 건 있음: 종목 AAPL 매수 1주, 지정가 $190.00: 접수된 것을 확인했습니다. \
         그런데 내용이 같은 주문이 모두 2건입니다",
    );
    // It is clear, so there can be others for this stock again.
    let ticket = screen.check(buy("AAPL", dec!(190), 1));
    assert_eq!(ticket.blocks, [""; 0]);
    // Only the one of this app is its business.
    screen.send(Command::StopAll);
    screen
        .server
        .wait("the cancellation", |w| w.orders[1].status == "CANCELED");
    screen.rest();
    let world = screen.server.world();
    assert_eq!(
        (world.orders.len(), world.orders[0].id.as_str()),
        (2, "again")
    );
    assert_eq!(world.orders[0].status, "PENDING");
}

#[test]
fn an_order_that_surely_never_arrived_is_given_up() {
    let screen = Screen::live();
    let times = 1 + screen.pace.resend.len();
    // The same from an hour ago is another one, and so is one that has arrived.
    let mut world = screen.server.world();
    let earlier = world.now() - chrono::Duration::hours(1);
    world.place("earlier", one_apple()).at = earlier;
    drop(world);
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수:");
    screen
        .server
        .world()
        .trouble("POST", ORDERS, Act::HangUp, times);
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수를 확인하지 못함");
    screen.hear("토스증권에 접수되지 않은 것을 확인했습니다");
    screen.wait("the end of it", |s| {
        let mut all = s.store.orders.iter();
        all.any(|o| o.state == OrderState::Rejected)
    });
    assert_eq!(sent(&screen).len(), 1 + times);
    // The same order is possible again, as a new one.
    screen.order(buy("AAPL", dec!(190), 1));
    screen.server.wait("the new order", |w| w.orders.len() == 3);
    let all = sent(&screen);
    assert_ne!(key(&all[1]), key(&all[1 + times]));
}

#[test]
fn the_same_order_made_elsewhere_after_a_stop_stays() {
    let screen = Screen::live();
    let times = 1 + screen.pace.resend.len();
    let mut world = screen.server.world();
    world.trouble("POST", ORDERS, Act::HangUp, times);
    world.trouble("GET", ORDERS, Act::Page(502), usize::MAX);
    drop(world);
    screen.order(buy("AAPL", dec!(190), 1));
    screen.wait_live(OrderState::Unknown);
    screen.send(Command::StopAll);
    screen.hear("확인하지 못한 주문 1건은 접수된 것으로 확인되면 바로 취소합니다");
    // The user wants it after all, but makes it in another app.
    let mut world = screen.server.world();
    let later = world.now() + chrono::Duration::seconds(45);
    world.place("by-hand", one_apple()).at = later;
    world.calm();
    drop(world);
    screen.hear(
        "주문 확인: 종목 AAPL 매수 1주, 지정가 $190.00: 토스증권에 접수되지 않은 것을 \
         확인했습니다. 내용이 같은 주문이 그 뒤에 다른 곳에서 접수되어 그대로 두었습니다",
    );
    screen.rest();
    assert_eq!(screen.server.world().orders[0].status, "PENDING");
}

#[test]
fn a_lost_order_isnt_declared_missing_beside_one_that_looks_like_it() {
    let screen = Screen::live();
    let times = 1 + screen.pace.resend.len();
    let mut world = screen.server.world();
    world.trouble("POST", ORDERS, Act::DoAndHangUp, times);
    world.trouble("GET", ORDERS, Act::Page(502), usize::MAX);
    drop(world);
    screen.order(buy("AAPL", dec!(190), 1));
    screen.wait_live(OrderState::Unknown);
    let mut world = screen.server.world();
    world.orders[0].body["price"] = json!("189.99");
    world.calm();
    drop(world);
    screen.hear(
        "토스증권에 내용이 같은 주문이 없습니다. 비슷한 시각에 접수된 같은 종목의 다른 주문이 \
         있으니, 다시 주문하기 전에 토스증권 앱에서 확인해 주세요",
    );
    assert!(!screen.seen().has_told("접수되지 않은 것을 확인"));
    // Until the day is over it goes on counting for the limits.
    screen.send(Command::SetLimits(Limits {
        per_order: won(50_000_000),
        per_day: won(50_000_000),
        orders_per_day: 1,
    }));
    let ticket = screen.check(buy("NVDA", dec!(140), 1));
    assert!(
        ticket.blocks.iter().any(|b| b.contains("하루 주문")),
        "{ticket:?}"
    );
}

#[test]
fn a_refused_order_isnt_sent_again() {
    let screen = Screen::live();
    let why = refusal("insufficient-buying-power");
    screen
        .server
        .world()
        .trouble("POST", ORDERS, Act::Say(422, why), 1);
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문이 거부됨");
    let order = screen.wait_live(OrderState::Rejected);
    assert!(order.note.unwrap().contains("부족"));
    screen.rest();
    assert_eq!(sent(&screen).len(), 1);
}

#[test]
fn limits_hold_when_several_orders_are_confirmed_at_once() {
    let screen = Screen::connected();
    // Two of 281,000 won fit, but not three.
    screen.go_live(300_000, 600_000, 9);
    screen
        .server
        .world()
        .trouble("POST", ORDERS, Act::Wait(Duration::from_millis(60)), 9);
    let orders = [
        buy("AAPL", dec!(200), 1),
        buy("NVDA", dec!(200), 1),
        buy("TSLA", dec!(200), 1),
    ];
    let tickets = orders.map(|order| screen.check(order));
    assert!(tickets.iter().all(|t| t.blocks.is_empty()));
    for ticket in &tickets {
        screen.send(Command::ConfirmOrder(ticket.id));
    }
    screen.hear("600,000원을 넘습니다. 이 주문 약 281,000원, 오늘 쓴 금액 약 562,000원입니다.");
    screen.wait("two orders", |s| {
        s.messages()
            .iter()
            .filter(|m| m.starts_with("주문 접수"))
            .count()
            == 2
    });
    let symbols: Vec<Value> = sent(&screen)
        .iter()
        .map(|s| s.body["symbol"].clone())
        .collect();
    assert_eq!(symbols.len(), 2);
    assert!(!symbols.contains(&json!("TSLA")));
    // A sale doesn't count toward the amount.
    let ticket = screen.check(sell("005930", dec!(70_000), 1));
    assert!(
        !ticket.blocks.iter().any(|b| b.contains("한도")),
        "{ticket:?}"
    );
}

#[test]
fn limits_are_told_on_the_ticket() {
    let screen = Screen::connected();
    screen.go_live(100_000, 300_000, 1);
    let ticket = screen.check(buy("AAPL", dec!(200), 1));
    assert!(
        ticket.blocks[0].contains("1회 한도 100,000원"),
        "{ticket:?}"
    );
    screen.send(Command::ConfirmOrder(ticket.id));
    screen.hear("주문을 보내지 않음: 1회 한도");
    assert!(sent(&screen).is_empty());
    let half = draft(
        "AAPL",
        Side::Sell,
        OrderPrice::Market,
        OrderSize::Shares(dec!(0.3)),
    );
    screen.order(half);
    screen.hear("주문 접수");
    let ticket = screen.check(buy("PENY", dec!(0.5), 1));
    assert!(
        ticket.blocks[0].contains("하루 주문 횟수 1회"),
        "{ticket:?}"
    );
}

#[test]
fn the_day_of_the_limits_goes_on_through_the_american_night() {
    let screen = Screen::connected();
    screen.server.world().set_clock("2026-07-01T23:30:00+09:00");
    screen.go_live(300_000, 300_000, 9);
    screen.rest();
    screen.order(buy("AAPL", dec!(200), 1));
    screen.hear("주문 접수");
    let id = screen.server.world().orders[0].id.clone();
    screen.server.world().fill(&id, dec!(200));
    screen.hear("체결:");
    // Past midnight in Korea, still the same session.
    for clock in ["2026-07-02T00:30:00+09:00", "2026-07-02T06:30:00+09:00"] {
        screen.server.world().set_clock(clock);
        screen.rest();
        let ticket = screen.check(buy("NVDA", dec!(150), 1));
        assert!(
            ticket.blocks[0].contains("하루 매수 한도"),
            "{clock}: {ticket:?}"
        );
    }
    screen.server.world().set_clock("2026-07-02T09:30:00+09:00");
    screen.rest();
    let ticket = screen.check(buy("NVDA", dec!(150), 1));
    assert_eq!(ticket.blocks, [""; 0]);
}

#[test]
fn an_order_in_dollars_needs_a_fresh_rate() {
    let mut screen = Screen::off();
    screen.pace.second = Duration::from_millis(2);
    screen.connect();
    screen.go_live(50_000_000, 50_000_000, 9);
    let ticket = screen.check(buy("AAPL", dec!(190), 1));
    assert_eq!(ticket.blocks, [""; 0]);
    screen.server.world().rate = None;
    // Five minutes at this pace.
    std::thread::sleep(Duration::from_millis(620));
    screen.send(Command::ConfirmOrder(ticket.id));
    screen.hear("환율을 확인하지 못해");
    let ticket = screen.check(buy("AAPL", dec!(190), 1));
    assert!(ticket.blocks[0].contains("환율"), "{ticket:?}");
    // Won need none.
    screen.server.world().set_clock(MORNING);
    screen.rest();
    let ticket = screen.check(buy("005930", dec!(70_000), 1));
    assert_eq!(ticket.blocks, [""; 0]);
    assert!(sent(&screen).is_empty());
}

#[test]
fn what_an_american_session_doesnt_take_is_blocked_with_the_reason() {
    let screen = Screen::live();
    let amount = draft(
        "AAPL",
        Side::Buy,
        OrderPrice::Market,
        OrderSize::Amount(dec!(50)),
    );
    let market = draft(
        "AAPL",
        Side::Buy,
        OrderPrice::Market,
        OrderSize::Shares(dec!(1)),
    );
    let limited = buy("AAPL", dec!(200), 1);
    let why = |order| screen.check(order).blocks.join(" ");
    for (clock, session, takes) in [
        ("2026-07-02T23:30:00+09:00", "", [true, true, true]),
        (
            "2026-07-02T10:00:00+09:00",
            "데이마켓",
            [false, false, true],
        ),
        (
            "2026-07-02T18:00:00+09:00",
            "프리마켓",
            [false, false, true],
        ),
        // The last hour of the regular session.
        (
            "2026-07-03T04:30:00+09:00",
            "지났습니다",
            [false, true, true],
        ),
        (
            "2026-07-03T05:30:00+09:00",
            "애프터마켓",
            [false, false, true],
        ),
        // The fourth of July is on a Saturday, so the Friday is free.
        (
            "2026-07-03T23:30:00+09:00",
            "7월 6일 09:00에 데이마켓이",
            [false, false, false],
        ),
    ] {
        screen.server.world().set_clock(clock);
        screen.rest();
        for (order, takes) in [&amount, &market, &limited].into_iter().zip(takes) {
            let why = why(order.clone());
            assert_eq!(why.is_empty(), takes, "{clock} {order:?}: {why}");
            assert!(takes || why.contains(session), "{clock}: {why}");
        }
    }
    assert!(sent(&screen).is_empty());
}

#[test]
fn amounts_and_parts_of_shares_arrive_as_the_broker_wants_them() {
    let screen = Screen::live();
    let amount = OrderSize::Amount(dec!(50.50));
    let ticket = screen.order(draft("AAPL", Side::Buy, OrderPrice::Market, amount));
    assert_eq!((ticket.amount, ticket.fee), (dec!(50.5), Some(dec!(0.06))));
    screen.hear("주문 접수: 종목 AAPL 매수 $50.50어치, 시장가");
    let part = OrderSize::Shares(dec!(0.123456));
    let id = screen.server.world().orders[0].id.clone();
    screen.server.world().fill(&id, dec!(200));
    screen.hear("체결:");
    screen.order(draft("AAPL", Side::Sell, OrderPrice::Market, part));
    screen.hear("주문 접수: 종목 AAPL 매도 0.123456주, 시장가");
    let all = sent(&screen);
    let first = json!({"clientOrderId": key(&all[0]), "symbol": "AAPL", "side": "BUY",
        "orderType": "MARKET", "orderAmount": "50.5", "confirmHighValueOrder": false});
    assert_eq!(all[0].body, first);
    assert_eq!(all[1].body["quantity"], "0.123456");
    assert!(all[1].body.get("price").is_none());
    // Steps below a dollar are smaller.
    for (price, is_good) in [(dec!(0.5001), true), (dec!(1.0001), false)] {
        let ticket = screen.check(buy("PENY", price, 10));
        let is_blocked = ticket.blocks.iter().any(|b| b.contains("호가 단위"));
        assert_eq!(!is_blocked, is_good, "{ticket:?}");
    }
}

#[test]
fn only_an_amount_that_was_warned_of_is_confirmed_as_large() {
    let screen = Screen::live();
    screen.server.world().cash.1 = dec!(1_000_000);
    let ticket = screen.check(buy("AAPL", dec!(200), 400));
    assert!(
        ticket.warnings.iter().any(|w| w.contains("1억 원 이상")),
        "{ticket:?}"
    );
    screen.send(Command::ConfirmOrder(ticket.id));
    screen.hear("1회 한도");
    assert!(sent(&screen).is_empty());
    screen.go_live(200_000_000, 500_000_000, 50);
    screen.order(buy("AAPL", dec!(200), 400));
    screen.hear("주문 접수");
    screen.order(buy("NVDA", dec!(150), 1));
    screen.server.wait("both orders", |w| w.orders.len() == 2);
    let all = sent(&screen);
    assert_eq!(all[0].body["confirmHighValueOrder"], true);
    assert_eq!(all[1].body["confirmHighValueOrder"], false);
}

#[test]
fn an_order_that_has_become_large_since_needs_a_new_ticket() {
    let screen = Screen::connected();
    screen.server.world().cash.1 = dec!(1_000_000);
    screen.go_live(200_000_000, 500_000_000, 50);
    let ticket = screen.check(buy("AAPL", dec!(200), 355));
    assert_eq!(ticket.blocks, [""; 0]);
    let is_large = |w: &String| w.contains("1억 원 이상");
    assert!(!ticket.warnings.iter().any(is_large), "{ticket:?}");
    screen.server.world().rate = Some(dec!(1_450));
    screen.send(Command::Refresh);
    screen.wait("the dearer dollar", |s| {
        let real = s.store.account_portfolio.as_ref();
        real.is_some_and(|p| p.usd_krw == Some(dec!(1_450)))
    });
    screen.send(Command::ConfirmOrder(ticket.id));
    screen.hear("그사이 주문 금액이 1억 원을 넘었습니다");
    assert!(sent(&screen).is_empty());
}

#[test]
fn an_order_that_cant_be_written_down_isnt_sent() {
    let screen = Screen::live();
    // A folder in place of the file, as a full disk is hard to have.
    std::fs::create_dir_all(screen.dir.join("orders.json.new")).unwrap();
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문을 보내지 않음: 주문 기록을 저장하지 못해 보내지 않았습니다");
    screen.rest();
    assert!(sent(&screen).is_empty());
    assert!(screen.seen().newest(TradeMode::Live).is_none());
}

#[test]
fn a_partly_filled_order_that_the_lists_dont_have_yet_is_still_open() {
    let screen = Screen::connected();
    screen.go_live(3_000_000, 3_000_000, 9);
    let gate = Arc::new(AtomicBool::new(false));
    let late = Act::Late(gate.clone());
    screen.server.world().trouble("POST", ORDERS, late, 1);
    screen.order(buy("AAPL", dec!(190), 10));
    screen.server.wait("the order", |w| w.orders.len() == 1);
    let id = {
        let mut world = screen.server.world();
        let order = &mut world.orders[0];
        order.status = "PARTIAL_FILLED".into();
        order.filled = dec!(3);
        order.average = Some(dec!(190));
        let id = order.id.clone();
        world.hidden.insert(id.clone());
        id
    };
    gate.store(true, Ordering::Relaxed);
    screen.hear("주문 접수");
    screen.wait("its state", |s| {
        let order = s.order(&id);
        order.is_some_and(|o| o.state == OrderState::Partial && o.filled == dec!(3))
    });
    screen.rest();
    assert!(!screen.seen().has_told("일부 체결"));
    // So the rest still counts for the day.
    let ticket = screen.check(buy("NVDA", dec!(140), 3));
    let is_over = |b: &String| b.starts_with("하루 매수 한도");
    assert!(ticket.blocks.iter().any(is_over), "{ticket:?}");
    // And a stop finds it.
    screen.server.world().hidden.clear();
    screen.send(Command::StopAll);
    screen.hear("실거래 주문 1건의 취소를 요청했습니다");
    screen
        .server
        .wait("the cancellation", |w| w.orders[0].status == "CANCELED");
    screen.hear("3주, 평균 $190.00만 체결되고 나머지는 취소되었습니다");
}

#[test]
fn one_order_that_cant_be_read_doesnt_hide_the_others() {
    let screen = Screen::live();
    for (i, order) in [buy("AAPL", dec!(190), 1), buy("NVDA", dec!(140), 2)]
        .into_iter()
        .enumerate()
    {
        screen.order(order);
        screen.server.wait("the order", |w| w.orders.len() == i + 1);
    }
    screen.wait("both orders", |s| s.store.orders.len() == 2);
    let mut world = screen.server.world();
    let of = |w: &super::server::World, symbol: &str| {
        let mut all = w.orders.iter();
        all.find(|o| o.body["symbol"] == symbol).unwrap().id.clone()
    };
    let (lost, other) = (of(&world, "AAPL"), of(&world, "NVDA"));
    let broken = Act::Say(500, refusal("internal-error"));
    world.trouble("GET", &format!("{ORDERS}/{lost}"), broken, usize::MAX);
    world.hidden.insert(lost.clone());
    world.fill(&other, dec!(139));
    drop(world);
    screen.hear("체결: 종목 NVDA 매수 2주");
    // Nothing is known of this one, so it counts as open.
    let state = screen.seen().order(&lost).map(|o| o.state);
    assert_eq!(state, Some(OrderState::Pending));
}

#[test]
fn what_wasnt_bought_doesnt_count_for_the_day() {
    let screen = Screen::connected();
    screen.go_live(300_000, 300_000, 9);
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수");
    let id = screen.server.world().orders[0].id.clone();
    screen.wait("the id of the broker", |s| s.order(&id).is_some());
    let ticket = screen.check(buy("NVDA", dec!(140), 1));
    assert!(ticket.blocks[0].contains("하루 매수 한도"), "{ticket:?}");
    screen.send(Command::CancelOrder(id));
    screen.wait_live(OrderState::Canceled);
    let ticket = screen.check(buy("NVDA", dec!(140), 1));
    assert_eq!(ticket.blocks, [""; 0]);
}

#[test]
fn an_open_order_of_the_other_side_has_to_go_first() {
    let screen = Screen::live();
    screen.order(buy("AAPL", dec!(190), 1));
    let order = screen.wait_live(OrderState::Pending);
    let ticket = screen.check(sell("AAPL", dec!(210), 1));
    assert!(ticket.blocks[0].contains("반대 방향"), "{ticket:?}");
    screen.wait("the id of the broker", |s| {
        s.newest(TradeMode::Live).unwrap().id != order.id || order.id.starts_with("order")
    });
    let id = screen.seen().newest(TradeMode::Live).unwrap().id.clone();
    screen.send(Command::CancelOrder(id.clone()));
    screen.hear("주문 취소: 종목 AAPL 매수 1주");
    let path = format!("{ORDERS}/{id}/cancel");
    assert_eq!(screen.server.world().calls("POST", &path).len(), 1);
    screen.wait_live(OrderState::Canceled);
    let ticket = screen.check(sell("AAPL", dec!(210), 1));
    assert_eq!(ticket.blocks, [""; 0]);
}

#[test]
fn a_cancellation_that_comes_too_late_says_so() {
    let screen = Screen::live();
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수");
    let id = screen.server.world().orders[0].id.clone();
    screen.wait("the id of the broker", |s| s.order(&id).is_some());
    let filled = refusal("already-filled");
    let path = format!("{ORDERS}/{id}/cancel");
    screen
        .server
        .world()
        .trouble("POST", &path, Act::Say(409, filled), 1);
    screen.send(Command::CancelOrder(id));
    screen.hear("주문을 취소하지 못함: 이미 체결된 주문");
    screen.send(Command::CancelOrder("nothing".into()));
    screen.hear("없거나 이미 끝난 주문");
}

/// An open order whose next cancellation is taken, but nothing comes of it at first.
fn stubborn(screen: &Screen) -> String {
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수");
    let mut world = screen.server.world();
    let id = world.orders[0].id.clone();
    let path = format!("{ORDERS}/{id}/cancel");
    let taken = json!({"result": {"orderId": "cancel-9"}});
    world.trouble("POST", &path, Act::Say(200, taken), 1);
    drop(world);
    screen.wait("the id of the broker", |s| s.order(&id).is_some());
    id
}

#[test]
fn a_cancellation_that_the_exchange_refuses_later_is_told() {
    let screen = Screen::live();
    let id = stubborn(&screen);
    let state = |s: &super::screen::Seen| s.order(&id).unwrap().state;
    screen.send(Command::StopAll);
    screen.hear("실거래 주문 1건의 취소를 요청했습니다");
    screen.wait("the request", |s| state(s) == OrderState::Canceling);
    // The refusal is a record of its own, and the order is as it was.
    let mut world = screen.server.world();
    let mut record = world.orders[0].clone();
    record.id = "cancel-9".into();
    record.client = None;
    record.status = "CANCEL_REJECTED".into();
    world.orders.push(record);
    drop(world);
    screen.hear(
        "주문을 취소하지 못함: 종목 AAPL 매수 1주, 지정가 $190.00: 거래소가 취소를 받아들이지 \
         않아",
    );
    screen.wait("the open order", |s| state(s) == OrderState::Pending);
    assert!(screen.seen().order("cancel-9").is_none());
    // It is told once, and can be tried again.
    screen.rest();
    let told = screen.seen().messages();
    let told = told.iter().filter(|m| m.contains("받아들이지 않아"));
    assert_eq!(told.count(), 1);
    screen.send(Command::CancelOrder(id.clone()));
    screen.hear("주문 취소: 종목 AAPL 매수 1주");
    screen.wait("the end", |s| state(s) == OrderState::Canceled);
}

#[test]
fn a_list_from_before_doesnt_end_a_cancellation() {
    let screen = Screen::live();
    let mut world = screen.server.world();
    let before = world.calls("GET", ORDERS).len();
    let gate = Arc::new(AtomicBool::new(false));
    world.trouble("GET", ORDERS, Act::Late(gate.clone()), 1);
    drop(world);
    screen.send(Command::Refresh);
    screen.server.wait("a list without the order", |w| {
        w.calls("GET", ORDERS).len() > before
    });
    stubborn(&screen);
    screen.send(Command::StopAll);
    screen.hear("실거래 주문 1건의 취소를 요청했습니다");
    gate.store(true, Ordering::Relaxed);
    screen.hear("거래소가 취소를 받아들이지 않아");
}

#[test]
fn a_cancellation_may_take_its_time() {
    let screen = Screen::live();
    let id = stubborn(&screen);
    screen.send(Command::CancelOrder(id.clone()));
    screen.server.world().orders[0].status = "PENDING_CANCEL".into();
    for _ in 0..3 {
        screen.rest();
    }
    let seen = screen.seen();
    assert_eq!(seen.order(&id).unwrap().state, OrderState::Canceling);
    assert!(!seen.has_told("취소하지 못함"));
    drop(seen);
    screen.server.world().orders[0].status = "CANCELED".into();
    screen.hear("주문 취소: 종목 AAPL 매수 1주");
}

#[test]
fn stopping_everything_cancels_what_it_can_and_tells_the_rest() {
    let screen = Screen::live();
    for (i, order) in [buy("AAPL", dec!(190), 1), buy("NVDA", dec!(140), 2)]
        .into_iter()
        .enumerate()
    {
        screen.order(order);
        screen.server.wait("the order", |w| w.orders.len() == i + 1);
    }
    screen.wait("both orders", |s| {
        s.messages()
            .iter()
            .filter(|m| m.starts_with("주문 접수"))
            .count()
            == 2
    });
    // One that the user has made in the app of the broker.
    let mut world = screen.server.world();
    let mut other = world.orders[0].clone();
    other.id = "elsewhere".into();
    other.client = None;
    other.body["symbol"] = json!("TSLA");
    world.orders.push(other);
    let first = world.orders[0].id.clone();
    let stuck = refusal("cancel-restricted");
    let path = format!("{ORDERS}/{first}/cancel");
    world.trouble("POST", &path, Act::Say(422, stuck), 1);
    drop(world);
    screen.wait("the other order", |s| s.order("elsewhere").is_some());
    let ticket = screen.check(buy("TSLA", dec!(290), 1));
    screen.send(Command::StopAll);
    screen.hear("일부를 중지하지 못함");
    let seen = screen.seen();
    let text = seen
        .messages()
        .into_iter()
        .find(|m| m.contains("일부를 중지하지 못함"))
        .unwrap();
    assert!(text.contains("실거래 주문 1건의 취소를 요청"), "{text}");
    assert!(
        text.contains("종목 AAPL 매수 1주, 지정가 $190.00"),
        "{text}"
    );
    assert!(text.contains("미체결 주문 1건은 그대로"), "{text}");
    assert_eq!(seen.store.mode, TradeMode::Paper);
    drop(seen);
    let is = |order: &super::server::Order, status: &str| order.status == status;
    screen
        .server
        .wait("the cancellation", |w| is(&w.orders[1], "CANCELED"));
    let world = screen.server.world();
    assert!(is(&world.orders[0], "PENDING"));
    assert!(is(&world.orders[2], "PENDING"));
    drop(world);
    screen.send(Command::ConfirmOrder(ticket.id));
    screen.hear("거래 모드나 계좌, 연결이 바뀌었습니다");
    assert_eq!(sent(&screen).len(), 2);
}

#[test]
fn an_order_on_its_way_is_taken_back_when_everything_stops() {
    let screen = Screen::live();
    let slow = Act::Wait(Duration::from_millis(150));
    screen.server.world().trouble("POST", ORDERS, slow, 1);
    screen.order(buy("AAPL", dec!(190), 1));
    screen
        .server
        .wait("the order", |w| !w.calls("POST", ORDERS).is_empty());
    screen.send(Command::StopAll);
    screen.hear("전체 중지 전에 보낸 주문의 취소를 요청했습니다");
    screen
        .server
        .wait("the cancellation", |w| w.orders[0].status == "CANCELED");
    assert_eq!(screen.server.world().orders.len(), 1);
}

#[test]
fn a_stop_ends_the_wait_for_a_lost_answer_as_well() {
    let mut screen = Screen::off();
    screen.pace.resend = vec![Duration::from_millis(400)];
    screen.connect();
    screen.go_live(50_000_000, 50_000_000, 9);
    let lost = Act::DoAndHangUp;
    screen.server.world().trouble("POST", ORDERS, lost, 1);
    screen.order(buy("AAPL", dec!(190), 1));
    screen.server.wait("the order", |w| w.orders.len() == 1);
    screen.send(Command::StopAll);
    screen
        .server
        .wait("the cancellation", |w| w.orders[0].status == "CANCELED");
    std::thread::sleep(Duration::from_millis(500));
    // Not even the same request leaves after that.
    assert_eq!(sent(&screen).len(), 1);
}

#[test]
fn an_unknown_order_is_canceled_as_soon_as_it_turns_up_after_a_stop() {
    let screen = Screen::live();
    let times = 1 + screen.pace.resend.len();
    let mut world = screen.server.world();
    world.trouble("POST", ORDERS, Act::DoAndHangUp, times);
    let blocked = Act::Say(500, refusal("internal-error"));
    world.trouble("GET", ORDERS, blocked, usize::MAX);
    drop(world);
    screen.order(buy("AAPL", dec!(190), 1));
    screen.wait_live(OrderState::Unknown);
    screen.send(Command::StopAll);
    screen.hear("확인하지 못한 주문 1건은 접수된 것으로 확인되면 바로 취소합니다");
    screen.server.world().calm();
    screen
        .server
        .wait("the cancellation", |w| w.orders[0].status == "CANCELED");
    assert_eq!(sent(&screen).len(), times);
}

#[test]
fn stopping_works_without_a_connection() {
    let screen = Screen::live();
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수");
    let mut world = screen.server.world();
    world.trouble("GET", "/", Act::HangUp, 10_000);
    world.trouble("POST", "/", Act::HangUp, 10_000);
    drop(world);
    screen.wait("no connection", |s| {
        matches!(
            s.store.link(vs_core::Source::Toss),
            vs_core::Link::Failed(_)
        )
    });
    screen.send(Command::StopAll);
    screen.hear("토스증권 앱에서 직접 취소해 주세요: 종목 AAPL 매수 1주");
    assert_eq!(screen.seen().store.mode, TradeMode::Paper);
}

/// An entry as an app leaves it that ends before the answer comes.
fn unfinished(screen: &Screen, key: &str, symbol: &str) -> Entry {
    Entry {
        key: key.into(),
        account: ACCOUNT,
        at: screen.server.world().now(),
        what: What::Order(buy(symbol, dec!(190), 1)),
        name: "애플".into(),
        rule: None,
        rate: dec!(1_405),
        counted: won(266_950),
        fate: Fate::Sending,
        is_over: false,
        is_unwanted: false,
        given_up: None,
        note: None,
    }
}

#[test]
fn after_a_crash_orders_are_looked_for_and_not_sent_again() {
    let mut screen = Screen::off();
    let folder = Folder(Some(screen.dir.to_path_buf()));
    let (mut journal, _) = Journal::load(folder, at("2026-07-02T23:30:00+09:00"));
    for (key, symbol) in [("vs-there", "AAPL"), ("vs-lost", "NVDA")] {
        journal.add(unfinished(&screen, key, symbol)).unwrap();
    }
    drop(journal);
    let mut world = screen.server.world();
    world.place("order-9", one_apple()).client = Some("vs-there".into());
    drop(world);
    screen.connect();
    // Both may exist, so both count until it is clear.
    screen.wait("the order that arrived", |s| {
        s.order("order-9")
            .is_some_and(|o| o.state == OrderState::Pending)
    });
    screen.hear("애플 매수 1주, 지정가 $190.00: 접수된 것을 확인했습니다");
    screen.hear("토스증권에 접수되지 않은 것을 확인했습니다");
    screen.wait("the lost one", |s| {
        s.order("vs-lost")
            .is_some_and(|o| o.state == OrderState::Rejected)
    });
    assert!(sent(&screen).is_empty());
    // The next start finds nothing left to clear up.
    screen.stop();
    screen.start();
    screen.wait("the order", |s| s.order("order-9").is_some());
    assert!(!screen.seen().has_told("확인했습니다"));
}

#[test]
fn a_damaged_journal_stops_live_orders_for_the_day() {
    let mut screen = Screen::off();
    for file in ["orders.json", "orders-copy.json"] {
        std::fs::write(screen.dir.join(file), "{\"version\": 3, \"ent").unwrap();
    }
    screen.connect();
    screen.hear("주문 기록이 손상됨");
    screen.send(Command::SetMode(TradeMode::Live));
    screen.hear("실거래를 켤 수 없음: 주문 기록이 손상되어");
    assert_eq!(screen.seen().store.mode, TradeMode::Paper);
    // Until the day of the limits is over.
    screen.server.world().set_clock("2026-07-03T08:01:00+09:00");
    screen.rest();
    screen.send(Command::SetMode(TradeMode::Live));
    screen.wait("live mode", |s| s.store.mode == TradeMode::Live);
}

#[test]
fn paper_orders_use_real_prices_and_never_leave() {
    let mut screen = Screen::connected();
    let order = draft(
        "AAPL",
        Side::Buy,
        OrderPrice::Market,
        OrderSize::Shares(dec!(150)),
    );
    let ticket = screen.check(order.clone());
    assert!(ticket.blocks[0].contains("부족"), "{ticket:?}");
    let order = draft(
        "AAPL",
        Side::Buy,
        OrderPrice::Market,
        OrderSize::Shares(dec!(10)),
    );
    screen.order(order);
    // The best offer is a cent above the last price.
    screen.hear("모의 체결: 종목 AAPL 매수 10주, 평균 $200.01");
    let cash = |s: &super::screen::Seen| {
        let paper = s.store.paper_portfolio.as_ref().unwrap();
        let cash = paper.cash.unwrap();
        (cash.krw, cash.usd)
    };
    // 2,000.10 and a fee of 0.1 %.
    screen.wait("less money", |s| {
        cash(s) == (won(10_000_000), dec!(7_997.89))
    });
    // One that waits for its price.
    screen.order(buy("NVDA", dec!(140), 5));
    screen.wait("an open order", |s| {
        s.store.orders[0].state == OrderState::Pending
    });
    screen
        .server
        .world()
        .prices
        .insert("NVDA".into(), dec!(139.9));
    screen.hear("모의 체결: 종목 NVDA 매수 5주, 평균 $140.00");
    // And one that nobody takes until the day ends.
    screen.order(buy("NVDA", dec!(100), 1));
    screen.wait("an open order", |s| {
        s.store.orders[0].state == OrderState::Pending
    });
    screen.server.world().set_clock("2026-07-06T10:00:00+09:00");
    screen.wait("the end of the day", |s| {
        s.store.orders[0].state == OrderState::Canceled
    });
    assert!(sent(&screen).is_empty());
    let held = |s: &super::screen::Seen| {
        let paper = s.store.paper_portfolio.as_ref();
        paper.map(|p| p.holdings.iter().map(|h| h.quantity).collect::<Vec<_>>())
    };
    assert_eq!(held(&screen.seen()), Some(vec![dec!(10), dec!(5)]));
    // The real account is shown next to it and not mixed up with it.
    let real = screen.seen().store.account_portfolio.clone().unwrap();
    assert_eq!(
        (real.mode, real.holdings[1].quantity),
        (TradeMode::Live, dec!(10.5))
    );
    screen.stop();
    screen.start();
    screen.wait("the same", |s| held(s) == Some(vec![dec!(10), dec!(5)]));
}

#[test]
fn a_korean_order_follows_the_korean_rules() {
    let screen = Screen::live();
    let ticket = screen.check(buy("005930", dec!(70_000), 1));
    assert!(
        ticket.blocks[0].contains("한국 시장이 열려 있지 않습니다"),
        "{ticket:?}"
    );
    screen.server.world().set_clock(MORNING);
    screen.rest();
    for (price, why) in [(dec!(70_050), "호가 단위"), (dec!(95_000), "상한가")] {
        let ticket = screen.check(buy("005930", price, 1));
        assert!(ticket.blocks[0].contains(why), "{ticket:?}");
    }
    let ticket = screen.order(buy("005930", dec!(70_000), 2));
    assert_eq!((ticket.amount, ticket.fee), (won(140_000), Some(dec!(21))));
    screen.hear("주문 접수: 종목 005930 매수 2주, 지정가 70,000원");
    assert_eq!(sent(&screen)[0].body["price"], "70000");
}

#[test]
fn what_speaks_against_a_stock_is_on_the_ticket() {
    let screen = Screen::live();
    let mut world = screen.server.world();
    world.set_clock(MORNING);
    world.halted.insert("000660".into());
    let warning = json!([{"warningType": "INVESTMENT_RISK", "exchange": "KRX",
        "startDate": "2026-06-30"}]);
    world.warnings.insert("035420".into(), warning);
    drop(world);
    screen.rest();
    let ticket = screen.check(buy("000660", dec!(200_000), 1));
    assert!(ticket.blocks[0].contains("거래가 정지"), "{ticket:?}");
    let ticket = screen.check(buy("035420", dec!(210_000), 1));
    assert!(
        ticket.warnings.iter().any(|w| w.contains("투자위험 종목")),
        "{ticket:?}"
    );
    let ticket = screen.check(sell("AAPL", dec!(200), 11));
    assert!(ticket.blocks[0].contains("10.5주"), "{ticket:?}");
}

#[test]
fn limits_are_kept_and_shown() {
    let mut screen = Screen::connected();
    let mut limits = screen.seen().store.limits.clone();
    limits.per_order = dec!(-1);
    screen.send(Command::SetLimits(limits.clone()));
    screen.hear("한도를 바꾸지 않음");
    limits.per_order = dec!(77_000);
    screen.send(Command::SetLimits(limits.clone()));
    screen.wait("new limits", |s| s.store.limits == limits);
    screen.send(Command::SetMode(TradeMode::Live));
    screen.wait("live mode", |s| s.store.mode == TradeMode::Live);
    screen.stop();
    screen.start();
    screen.wait("the same limits", |s| s.store.limits == limits);
    // But never the mode.
    let modes = |e: &Event| matches!(e, Event::Mode(TradeMode::Live));
    screen.wait("the connection", |s| s.store.account_portfolio.is_some());
    assert!(!screen.seen().log.iter().any(modes));
}

#[test]
fn orders_from_elsewhere_are_shown_but_not_counted() {
    let mut screen = Screen::off();
    let mut world = screen.server.world();
    world.page = 2;
    for i in 0..5 {
        let body = json!({"symbol": "TSLA", "side": "BUY", "orderType": "LIMIT",
            "price": "300", "quantity": "10"});
        let order = world.place(&format!("other-{i}"), body);
        order.status = if i == 0 { "PENDING" } else { "FILLED" }.into();
    }
    drop(world);
    screen.connect();
    screen.go_live(300_000, 300_000, 1);
    screen.wait("all pages", |s| s.store.orders.len() == 5);
    assert!(
        screen
            .seen()
            .store
            .orders
            .iter()
            .all(|o| o.mode == TradeMode::Live)
    );
    let ticket = screen.check(buy("AAPL", dec!(200), 1));
    assert_eq!(ticket.blocks, [""; 0]);
    // They can be canceled here, though.
    screen.send(Command::CancelOrder("other-0".into()));
    screen
        .server
        .wait("the cancellation", |w| w.orders[0].status == "CANCELED");
    let _ = symbol("TSLA") == Symbol::new("TSLA");
}

/// While trading is off the account is read as always, and nothing leads to an order.
#[test]
fn nothing_is_ordered_while_trading_is_off() {
    let mut screen = Screen::off();
    screen.trades = false;
    screen.connect();
    assert!(screen.seen().store.account_portfolio.is_some());
    assert!(screen.seen().store.paper_portfolio.is_none());
    let trigger = Trigger::PriceAtMost(dec!(1_000));
    let rule = super::screen::rule("off", "AAPL", trigger, Side::Buy, 1);
    let all = [
        Command::SetMode(TradeMode::Live),
        Command::CheckOrder(buy("AAPL", dec!(190), 1)),
        Command::ConfirmOrder(1),
        Command::CheckRule(rule.clone()),
        Command::CreateRule(rule),
        Command::ResetPaper,
    ];
    for command in all {
        let count = |s: &super::screen::Seen| {
            let all = s.messages();
            all.iter()
                .filter(|m| m.contains("매매가 꺼져 있음"))
                .count()
        };
        let before = count(&screen.seen());
        screen.send(command);
        screen.wait("a refusal", |s| count(s) > before);
    }
    screen.rest();
    let seen = screen.seen();
    assert_eq!(seen.store.mode, TradeMode::Paper);
    assert!(seen.store.rules.is_empty());
    let told = |e: &Event| matches!(e, Event::Ticket(_) | Event::RuleTicket(_));
    assert!(!seen.log.iter().any(told));
    drop(seen);
    assert!(sent(&screen).is_empty());
    let world = screen.server.world();
    for path in ["/api/v1/strategies", "/api/v1/conditional-orders"] {
        assert!(world.calls("POST", path).is_empty());
    }
}

/// What was on paper when trading was turned off stays as it was, whatever the price does.
#[test]
fn what_is_on_paper_waits_while_trading_is_off() {
    let mut screen = Screen::connected();
    let trigger = Trigger::PriceAtMost(dec!(190));
    let rule = super::screen::rule("기다리기", "AAPL", trigger, Side::Buy, 2);
    screen.send(Command::CreateRule(rule));
    screen.wait_rule("기다리기", RuleState::Watching);
    screen.order(buy("AAPL", dec!(150), 1));
    screen.hear("모의 주문 접수");
    screen.stop();
    let low = ("AAPL".to_owned(), dec!(140));
    screen.server.world().prices.extend([low]);
    screen.trades = false;
    screen.start();
    let price = |s: &super::screen::Seen| {
        let quote = s.store.quotes.get(&symbol("AAPL"));
        quote.map(|quote| quote.price)
    };
    screen.send(Command::Open(symbol("AAPL")));
    screen.wait("the price", |s| price(s) == Some(dec!(140)));
    screen.rest();
    screen.wait_rule("기다리기", RuleState::Watching);
    let is_open = |s: &super::screen::Seen| {
        let order = s.newest(TradeMode::Paper);
        order.is_some_and(|order| order.state.is_open())
    };
    assert!(is_open(&screen.seen()));
}
