//! What is taken back at the broker: by the user, or all of it when everything is stopped.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rust_decimal::{Decimal, dec};
use serde_json::{Value, json};
use vs_core::{Command, OrderPrice, OrderState, RuleDraft, RuleState, Side, Trigger};

use super::screen::{Screen, Seen, buy, rule};
use super::server::{ACCOUNT, Act, OTHER, World, refusal};

const ORDERS: &str = "/api/v1/orders";
const CONDITIONALS: &str = "/api/v1/conditional-orders";
const STRATEGIES: &str = "/api/v1/strategies";

/// Buys two shares of Apple for 188 dollars at most once they cost 190.
fn dip(name: &str) -> RuleDraft {
    let mut draft = rule(name, "AAPL", Trigger::PriceAtMost(dec!(190)), Side::Buy, 2);
    draft.price = OrderPrice::Limit(dec!(188));
    draft
}

fn cross(name: &str) -> RuleDraft {
    let golden = Trigger::GoldenCross { short: 2, long: 3 };
    rule(name, "AAPL", golden, Side::Buy, 2)
}

#[track_caller]
fn create(screen: &Screen, draft: RuleDraft) -> String {
    let name = draft.name.clone();
    screen.send(Command::CreateRule(draft));
    screen.hear(&format!("규칙 등록: '{name}'"));
    screen.wait_rule(&name, RuleState::Watching).id
}

/// What is left of a rule at the broker.
fn is_gone(world: &World) -> bool {
    let is_active = |s: &Value| s["status"] != "DELETED";
    world.conditionals.is_empty() && !world.strategies.iter().any(is_active)
}

#[track_caller]
fn wait_canceled(screen: &Screen, id: &str) {
    screen.server.wait("the cancellation", |w| {
        w.orders
            .iter()
            .any(|o| o.id == id && o.status == "CANCELED")
    });
}

fn id_of(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap().into()
}

fn count(screen: &Screen, text: &str) -> usize {
    let all = screen.seen().messages();
    all.iter().filter(|m| m.contains(text)).count()
}

/// What a strategy has done on the evening of the tests.
fn run(status: &str, orders: Value) -> Value {
    json!({"runDate": "2026-07-02", "status": status, "reason": null, "orders": orders})
}

fn made(id: Option<&str>, status: &str) -> Value {
    json!([{"orderId": id, "symbol": "AAPL", "orderSide": "BUY", "status": status,
        "reason": null}])
}

fn at_market() -> Value {
    json!({"symbol": "AAPL", "side": "BUY", "orderType": "MARKET", "quantity": "2"})
}

fn at_limit() -> Value {
    json!({"symbol": "AAPL", "side": "BUY", "orderType": "LIMIT", "price": "188",
        "quantity": "2"})
}

/// Right after the app has looked at the rules, so that the next look is some time away.
fn after_a_look(screen: &Screen, path: &str) {
    let before = screen.server.world().calls("GET", path).len();
    screen
        .server
        .wait("a look", |w| w.calls("GET", path).len() > before);
    screen.rest();
}

/// The strategy has ordered, and the app doesn't know it yet.
fn order_unseen(screen: &Screen, orders: Value) {
    let id = id_of(&screen.server.world().strategies[0], "strategyId");
    after_a_look(screen, &format!("{STRATEGIES}/{id}/runs"));
    let mut world = screen.server.world();
    world.place("by-rule", at_market());
    world.runs.insert(id, vec![run("TRIGGERED", orders)]);
}

/// The same for a conditional order.
fn trigger_unseen(screen: &Screen) {
    after_a_look(screen, CONDITIONALS);
    trigger(&mut screen.server.world());
}

/// The price reaches the one of the conditional order.
fn trigger(world: &mut World) {
    world.place("by-rule", at_limit());
    world.conditionals[0]["status"] = json!("ORDERED");
    world.conditionals[0]["first"]["triggeredOrderId"] = json!("by-rule");
}

#[track_caller]
fn wait_known(screen: &Screen, name: &str) {
    screen.wait("the order of the rule", |s| {
        s.order("by-rule")
            .is_some_and(|o| o.rule.as_deref() == Some(name))
    });
}

// --- A stop goes on until nothing is left -------------------------------------

#[test]
fn an_order_on_its_way_at_a_stop_is_canceled_even_after_a_restart() {
    let mut screen = Screen::live();
    let gate = Arc::new(AtomicBool::new(false));
    let late = Act::Late(gate.clone());
    screen.server.world().trouble("POST", ORDERS, late, 1);
    screen.order(buy("AAPL", dec!(190), 2));
    screen.server.wait("the order", |w| w.orders.len() == 1);
    screen.send(Command::StopAll);
    screen.hear("보내는 중이던 주문 1건은 접수되면 바로 취소합니다");
    screen.stop();
    gate.store(true, Ordering::Relaxed);
    screen.connect();
    screen.hear("전체 중지를 이어서 진행함: 지난번 전체 중지 때 취소가 확인되지 않은 주문 1건이");
    let id = screen.server.world().orders[0].id.clone();
    wait_canceled(&screen, &id);
    screen.hear("주문 취소: 종목 AAPL 매수 2주");
}

#[test]
fn a_rule_on_its_way_at_a_stop_is_deleted_even_after_a_restart() {
    for (draft, path) in [
        (dip("가는 중"), CONDITIONALS),
        (cross("가는 중"), STRATEGIES),
    ] {
        let mut screen = Screen::live();
        let gate = Arc::new(AtomicBool::new(false));
        let late = Act::Late(gate.clone());
        screen.server.world().trouble("POST", path, late, 1);
        screen.send(Command::CreateRule(draft));
        screen.server.wait("the rule", |w| !is_gone(w));
        screen.send(Command::StopAll);
        screen.hear("규칙 '가는 중'은(는) 등록된 것으로 확인되면 바로 해제합니다");
        screen.stop();
        gate.store(true, Ordering::Relaxed);
        screen.connect();
        screen.server.wait("the deletion", is_gone);
        screen.wait_rule("가는 중", RuleState::Paused);
    }
}

#[test]
fn a_cancellation_that_was_cut_off_goes_on_after_a_restart() {
    let mut screen = Screen::live();
    screen.order(buy("AAPL", dec!(190), 2));
    screen.hear("주문 접수");
    screen.wait_live(OrderState::Pending);
    let id = screen.server.world().orders[0].id.clone();
    let path = format!("{ORDERS}/{id}/cancel");
    let mut world = screen.server.world();
    world.trouble("POST", &path, Act::HangUp, usize::MAX);
    drop(world);
    screen.send(Command::StopAll);
    screen.stop();
    screen.server.world().calm();
    screen.connect();
    screen.hear("전체 중지를 이어서 진행함");
    wait_canceled(&screen, &id);
    screen.hear("주문 취소: 종목 AAPL 매수 2주");
    // And then the stop is over.
    screen.stop();
    screen.connect();
    screen.rest();
    assert_eq!(count(&screen, "이어서 진행함"), 0);
}

#[test]
fn a_deletion_that_was_cut_off_goes_on_after_a_restart() {
    for (draft, path) in [(dip("싸게"), CONDITIONALS), (cross("싸게"), STRATEGIES)] {
        let mut screen = Screen::live();
        create(&screen, draft);
        let mut world = screen.server.world();
        world.trouble("DELETE", path, Act::HangUp, usize::MAX);
        drop(world);
        screen.send(Command::StopAll);
        screen.stop();
        screen.server.world().calm();
        screen.connect();
        screen.hear("전체 중지를 이어서 진행함");
        screen.server.wait("the deletion", is_gone);
        screen.wait_rule("싸게", RuleState::Paused);
        screen.hear("규칙 해제: '싸게'");
        screen.stop();
        screen.connect();
        screen.rest();
        assert_eq!(count(&screen, "이어서 진행함"), 0);
    }
}

#[test]
fn a_stop_tries_again_until_a_rule_is_deleted() {
    for (draft, path) in [
        (dip("남은 손절"), CONDITIONALS),
        (cross("남은 손절"), STRATEGIES),
    ] {
        let screen = Screen::live();
        create(&screen, draft);
        let mut world = screen.server.world();
        world.trouble("DELETE", path, Act::HangUp, usize::MAX);
        drop(world);
        screen.send(Command::StopAll);
        screen.hear("일부를 중지하지 못함");
        screen.hear("아직 중지하지 못해 계속 시도합니다");
        // What is still there isn't shown as stopped, and it is told once.
        for _ in 0..5 {
            screen.rest();
        }
        screen.wait_rule("남은 손절", RuleState::Watching);
        assert_eq!(
            count(&screen, "'남은 손절'"),
            2,
            "{:#?}",
            screen.seen().messages()
        );
        screen.server.world().calm();
        screen.server.wait("the deletion", is_gone);
        screen.hear("규칙 해제: '남은 손절': 전체 중지 때 해제하지 못한 규칙을 해제했습니다");
        screen.wait_rule("남은 손절", RuleState::Paused);
    }
}

#[test]
fn a_deletion_at_a_stop_whose_answer_was_lost_is_confirmed_by_the_lists() {
    for (draft, path) in [
        (dip("응답 없음"), CONDITIONALS),
        (cross("응답 없음"), STRATEGIES),
    ] {
        let screen = Screen::live();
        create(&screen, draft);
        let mut world = screen.server.world();
        world.trouble("DELETE", path, Act::DoAndHangUp, usize::MAX);
        drop(world);
        screen.send(Command::StopAll);
        screen.hear("일부를 중지하지 못함");
        screen.hear("규칙 해제: '응답 없음': 전체 중지 때 해제하지 못한 규칙이 없어진 것을");
        screen.wait_rule("응답 없음", RuleState::Paused);
        // It isn't told as if somebody else had done it.
        assert_eq!(count(&screen, "규칙이 멈춤"), 0);
    }
}

#[test]
fn a_stop_tries_again_until_an_order_is_canceled() {
    let screen = Screen::live();
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수");
    let mut world = screen.server.world();
    let id = world.orders[0].id.clone();
    let path = format!("{ORDERS}/{id}/cancel");
    // The request is taken, but the exchange refuses it.
    let taken = json!({"result": {"orderId": "cancel-9"}});
    world.trouble("POST", &path, Act::Say(200, taken), 2);
    drop(world);
    screen.send(Command::StopAll);
    screen.hear("실거래 주문 1건의 취소를 요청했습니다");
    screen.hear("거래소가 취소를 받아들이지 않아 계속 시도합니다");
    wait_canceled(&screen, &id);
    screen.hear("주문 취소: 종목 AAPL 매수 1주");
    assert_eq!(count(&screen, "받아들이지 않아"), 1);
    assert_eq!(screen.server.world().calls("POST", &path).len(), 3);
    // Nothing is left to do.
    for _ in 0..4 {
        screen.rest();
    }
    assert_eq!(screen.server.world().calls("POST", &path).len(), 3);
}

#[test]
fn a_stop_goes_on_in_an_account_that_isnt_on_screen() {
    let screen = Screen::with_two_accounts();
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수");
    create(&screen, dip("다른 계좌"));
    screen.turn_to(OTHER);
    let mut world = screen.server.world();
    let id = world.orders[0].id.clone();
    let path = format!("{ORDERS}/{id}/cancel");
    world.trouble("POST", &path, Act::HangUp, 3);
    world.trouble("DELETE", CONDITIONALS, Act::HangUp, 3);
    drop(world);
    screen.send(Command::StopAll);
    screen.hear("일부를 중지하지 못함");
    wait_canceled(&screen, &id);
    screen.server.wait("the deletion", is_gone);
    // Its list says that it is gone, so nobody asks again.
    for _ in 0..8 {
        screen.rest();
    }
    assert_eq!(screen.server.world().calls("POST", &path).len(), 4);
}

/// Nobody sees anything of that then.
#[test]
fn a_stop_doesnt_speak_of_paper_while_trading_is_off() {
    let mut screen = Screen::off();
    screen.trades = false;
    screen.connect();
    screen.send(Command::StopAll);
    screen.hear("전체 중지: 토스증권에 중지할 주문이나 규칙이 없습니다");
    screen.server.world().place("by-hand", at_limit());
    screen.wait("the order", |s| s.order("by-hand").is_some());
    screen.send(Command::StopAll);
    screen.hear("전체 중지: 이 앱에서 내지 않은 미체결 주문 1건은 그대로 두었습니다");
    assert!(!screen.seen().has_told("모의"));
}

// --- What a rule has ordered just before it goes ------------------------------

/// The app has sent a rule whose answer got lost. Another one of the user has other prices.
#[test]
fn a_rule_made_elsewhere_isnt_deleted_for_a_lost_one() {
    let screen = Screen::live();
    let mut world = screen.server.world();
    let made = world.now() - chrono::Duration::seconds(20);
    world.conditionals.push(json!({
        "key": null, "conditionalOrderId": "by-hand", "account": ACCOUNT, "type": "SINGLE",
        "status": "WATCHING", "symbol": "AAPL", "market": "US", "quantity": "2",
        "orderType": "LIMIT", "expireDate": "2026-12-31",
        "first": {"type": "STOP", "status": "WATCHING", "orderSide": "BUY",
            "triggerPrice": "150", "orderPrice": "149", "targetProfitRate": null,
            "triggeredOrderId": null},
        "second": null, "createdAt": made.to_rfc3339(),
    }));
    world.trouble("POST", CONDITIONALS, Act::HangUp, usize::MAX);
    drop(world);
    screen.send(Command::CreateRule(dip("유실")));
    screen.hear("규칙 등록을 확인하지 못함");
    screen.server.world().calm();
    screen.send(Command::StopAll);
    screen.hear("모의투자로 전환하고");
    for _ in 0..14 {
        screen.rest();
    }
    let world = screen.server.world();
    assert_eq!(world.conditionals.len(), 1);
    assert_eq!(deletions(&world), 0);
}

#[test]
fn what_a_rule_has_just_ordered_goes_with_a_stop() {
    let screen = Screen::live();
    create(&screen, cross("골든"));
    order_unseen(&screen, made(Some("by-rule"), "ORDERED"));
    screen.send(Command::StopAll);
    wait_canceled(&screen, "by-rule");
    wait_known(&screen, "골든");
    screen.wait_rule("골든", RuleState::Done);
    assert!(is_gone(&screen.server.world()));
    // The documents don't say what the broker does with a conditional order that has ordered.
    for is_lenient in [false, true] {
        let screen = Screen::live();
        create(&screen, dip("조건"));
        trigger_unseen(&screen);
        screen.server.world().is_lenient = is_lenient;
        screen.send(Command::StopAll);
        wait_canceled(&screen, "by-rule");
        wait_known(&screen, "조건");
        screen.wait_rule("조건", RuleState::Done);
    }
}

#[test]
fn what_a_rule_has_just_ordered_stays_known_when_it_is_paused_or_deleted() {
    for is_daily in [true, false] {
        for is_pause in [true, false] {
            let screen = Screen::live();
            let id = match is_daily {
                true => create(&screen, cross("방금")),
                false => create(&screen, dip("방금")),
            };
            match is_daily {
                true => order_unseen(&screen, made(Some("by-rule"), "ORDERED")),
                false => trigger_unseen(&screen),
            }
            screen.server.world().is_lenient = true;
            screen.send(match is_pause {
                true => Command::SetRuleActive(id, false),
                false => Command::DeleteRule(id),
            });
            screen.hear("규칙 실행: '방금': 매수 2주 주문을 보냈습니다");
            wait_known(&screen, "방금");
            screen.wait_rule("방금", RuleState::Done);
            assert_eq!(count(&screen, "멈췄습니다"), 0);
            // The order itself isn't touched.
            screen.rest();
            assert_eq!(screen.server.world().orders[0].status, "PENDING");
        }
    }
}

enum Way {
    Pause,
    Delete,
    Stop,
}

/// The price passes while the app deletes a conditional order that it has just seen waiting.
/// The documents say that the deletion is taken nevertheless, and that the order stays.
fn race(way: &Way, slowly: Act) -> Screen {
    let screen = Screen::live();
    let id = create(&screen, dip("경합"));
    after_a_look(&screen, CONDITIONALS);
    let mut world = screen.server.world();
    world.is_lenient = true;
    world.trouble("DELETE", CONDITIONALS, slowly, 1);
    drop(world);
    screen.send(match way {
        Way::Pause => Command::SetRuleActive(id, false),
        Way::Delete => Command::DeleteRule(id),
        Way::Stop => Command::StopAll,
    });
    screen.server.wait("the deletion", |w| deletions(w) > 0);
    trigger(&mut screen.server.world());
    screen
}

fn deletions(world: &World) -> usize {
    world.seen.iter().filter(|s| s.method == "DELETE").count()
}

#[test]
fn what_a_rule_orders_while_it_is_being_deleted_is_found() {
    for way in [Way::Pause, Way::Delete, Way::Stop] {
        // Either the deletion is on its way, or the broker has no time for it yet.
        for slowly in [Act::Wait(Duration::from_millis(100)), Act::Busy("0.1")] {
            let screen = race(&way, slowly);
            wait_known(&screen, "경합");
            screen.wait_rule("경합", RuleState::Done);
            screen.hear("규칙 실행: '경합': 매수 2주 주문을 보냈습니다");
            assert_eq!(count(&screen, "규칙이 멈춤"), 0);
            if let Way::Stop = way {
                wait_canceled(&screen, "by-rule");
            } else {
                screen.rest();
                assert_eq!(screen.server.world().orders[0].status, "PENDING");
            }
        }
    }
}

#[test]
fn a_rule_that_orders_right_after_its_registration_isnt_told_as_missed() {
    let screen = Screen::live();
    let gate = Arc::new(AtomicBool::new(false));
    let mut world = screen.server.world();
    world.trouble("POST", CONDITIONALS, Act::Late(gate.clone()), 1);
    let slowly = Act::Wait(Duration::from_millis(100));
    world.trouble("DELETE", CONDITIONALS, slowly, 1);
    world.is_lenient = true;
    drop(world);
    screen.send(Command::CreateRule(dip("바로")));
    screen
        .server
        .wait("the rule", |w| w.conditionals.len() == 1);
    // The app finds that the price has passed the one of the rule on the way, and takes the rule
    // back. But the broker has seen the same price.
    screen
        .server
        .world()
        .prices
        .insert("AAPL".into(), dec!(189));
    gate.store(true, Ordering::Relaxed);
    screen.server.wait("the deletion", |w| deletions(w) > 0);
    trigger(&mut screen.server.world());
    wait_known(&screen, "바로");
    screen.wait_rule("바로", RuleState::Done);
    // Whoever reads that would buy twice.
    assert_eq!(count(&screen, "직접 주문해 주세요"), 0);
}

#[test]
fn the_search_for_a_last_order_goes_on_after_a_restart() {
    for way in [Way::Pause, Way::Stop] {
        let mut screen = race(&way, Act::Wait(Duration::from_millis(100)));
        // Nobody can look at the orders before the app ends.
        screen
            .server
            .world()
            .trouble("GET", ORDERS, Act::HangUp, usize::MAX);
        screen.server.wait("the deletion", is_gone);
        screen.wait("the end of the deletion", |s| {
            !s.rule("경합").unwrap().is_registered
        });
        screen.stop();
        screen.server.world().calm();
        screen.connect();
        wait_known(&screen, "경합");
        screen.wait_rule("경합", RuleState::Done);
        if let Way::Stop = way {
            wait_canceled(&screen, "by-rule");
        }
    }
}

#[test]
fn a_last_order_that_the_lists_show_too_late_still_belongs_to_its_rule() {
    let hidden = |way: &Way| {
        let screen = race(way, Act::Wait(Duration::from_millis(100)));
        screen.server.world().hidden.insert("by-rule".into());
        screen
    };
    let late = "'경합': 해제하기 직전에 낸 주문을 뒤늦게 확인했습니다";
    let screen = hidden(&Way::Stop);
    screen.hear("해제하기 직전에 주문했는지 몇 초 동안 확인하고, 주문했다면 취소합니다");
    screen.wait_rule("경합", RuleState::Paused);
    screen.rest();
    screen.server.world().hidden.clear();
    screen.hear(late);
    wait_known(&screen, "경합");
    wait_canceled(&screen, "by-rule");
    screen.wait_rule("경합", RuleState::Done);

    // It is waiting again, and would order the same twice.
    let screen = hidden(&Way::Pause);
    screen.wait("the pause", |s| {
        let rule = s.rule("경합").unwrap();
        rule.history[0].text.contains("등록을 해제해 멈췄습니다")
    });
    let id = screen.seen().rule("경합").unwrap().id.clone();
    screen.send(Command::SetRuleActive(id, true));
    screen.wait_rule("경합", RuleState::Watching);
    screen
        .server
        .wait("the rule", |w| w.conditionals.len() == 1);
    screen.server.world().hidden.clear();
    screen.hear(late);
    wait_known(&screen, "경합");
    screen.server.wait("the deletion", is_gone);
    screen.hear("규칙이 멈춤: '경합': 해제하기 직전에 낸 주문을 뒤늦게 확인했습니다. 두 번");
    assert_eq!(screen.server.world().orders[0].status, "PENDING");
}

#[test]
fn a_paused_rule_can_be_started_again_within_seconds() {
    let screen = Screen::live();
    let id = create(&screen, dip("다시"));
    screen.send(Command::SetRuleActive(id.clone(), false));
    screen.wait("the pause", |s| {
        let rule = s.rule("다시").unwrap();
        rule.state == RuleState::Paused && rule.history[0].text.contains("멈췄습니다")
    });
    // The same that the search for a lost request would take, and a fifth of it.
    let (search, start) = (screen.pace.second * 120, Instant::now());
    screen.send(Command::SetRuleActive(id, true));
    screen.wait_rule("다시", RuleState::Watching);
    assert!(start.elapsed() < search / 5);
    assert_eq!(count(&screen, "규칙을 바꾸지 않음"), 0);
}

#[test]
fn a_stop_holds_for_a_rule_that_is_being_registered_again() {
    for (draft, path) in [(dip("다시"), CONDITIONALS), (cross("다시"), STRATEGIES)] {
        let screen = Screen::live();
        let id = create(&screen, draft);
        let mut world = screen.server.world();
        // The broker has paused it, so the old registration goes first.
        for rule in [world.conditionals.first_mut()].into_iter().flatten() {
            rule["status"] = json!("PAUSED");
        }
        for rule in [world.strategies.first_mut()].into_iter().flatten() {
            rule["status"] = json!("PAUSED");
        }
        drop(world);
        screen.wait_rule("다시", RuleState::Paused);
        let gate = Arc::new(AtomicBool::new(false));
        let late = Act::Late(gate.clone());
        screen.server.world().trouble("DELETE", path, late, 1);
        screen.send(Command::SetRuleActive(id, true));
        screen.server.wait("the deletion", is_gone);
        screen.send(Command::StopAll);
        screen.hear("전체 중지");
        // Not even if the user trades for real again when the answer comes.
        screen.go_live(50_000_000, 200_000_000, 50);
        gate.store(true, Ordering::Relaxed);
        screen.hear("규칙을 바꾸지 않음: '다시': 다시 등록하려고 해제했지만");
        screen.rest();
        screen.wait_rule("다시", RuleState::Paused);
        let world = screen.server.world();
        assert!(is_gone(&world));
        assert_eq!(world.calls("POST", path).len(), 1);
    }
}

/// With five deletions a second, as documented. Without another look the last one of many would
/// be seconds old.
#[test]
fn a_rule_is_looked_at_right_before_its_deletion_even_if_there_are_many() {
    let screen = Screen::live();
    for i in 0..12 {
        let mut draft = dip(&format!("규칙 {i}"));
        draft.trigger = Trigger::PriceAtMost(dec!(190) - Decimal::from(i));
        draft.price = OrderPrice::Limit(dec!(170));
        create(&screen, draft);
    }
    screen.server.world().deletions = 5;
    screen.send(Command::StopAll);
    screen.server.wait("the deletions", is_gone);
    let world = screen.server.world();
    for (i, last) in world.seen.iter().enumerate() {
        if last.method != "DELETE" {
            continue;
        }
        let mut before = world.seen[..i].iter().rev();
        let look = before.find(|s| s.method == "GET" && s.path == last.path);
        let age = last.at - look.unwrap().at;
        assert!(age < Duration::from_millis(150), "{}: {age:?}", last.path);
    }
}

#[test]
fn a_rule_that_has_just_ordered_isnt_registered_again() {
    let screen = Screen::live();
    let id = create(&screen, cross("다시"));
    screen.server.world().strategies[0]["status"] = json!("PAUSED");
    screen.wait_rule("다시", RuleState::Paused);
    order_unseen(&screen, made(Some("by-rule"), "ORDERED"));
    screen.send(Command::SetRuleActive(id, true));
    wait_known(&screen, "다시");
    screen.wait_rule("다시", RuleState::Done);
    for _ in 0..3 {
        screen.rest();
    }
    assert_eq!(screen.server.world().calls("POST", STRATEGIES).len(), 1);
}

#[test]
fn an_order_that_a_deleted_strategy_doesnt_name_is_looked_for() {
    // The documents: if a strategy is deleted right after its order, its run has none.
    let screen = Screen::live();
    create(&screen, cross("이름 없음"));
    order_unseen(&screen, json!([]));
    screen.server.world().hidden.insert("by-rule".into());
    screen.send(Command::StopAll);
    screen.hear("직전에 주문했는지 확인하고 있습니다");
    for _ in 0..2 {
        screen.rest();
    }
    // Until that is clear, nothing else is started for the stock.
    screen.go_live(50_000_000, 200_000_000, 50);
    screen.send(Command::CreateRule(dip("다음")));
    screen.hear("규칙을 만들지 않음: 이 종목에 주문했는지 확인하지 못한 규칙이 있습니다");
    screen.server.world().hidden.clear();
    wait_canceled(&screen, "by-rule");
    wait_known(&screen, "이름 없음");
    screen.wait_rule("이름 없음", RuleState::Done);
}

#[test]
fn an_order_that_is_nowhere_isnt_claimed() {
    let screen = Screen::live();
    let id = create(&screen, cross("어디에도"));
    order_unseen(&screen, json!([]));
    let mut world = screen.server.world();
    world.orders.clear();
    // The same order, but hours before.
    world.place("before", at_market()).at -= chrono::Duration::hours(3);
    drop(world);
    screen.send(Command::SetRuleActive(id.clone(), false));
    screen.hear("규칙 확인 중: '어디에도'");
    // It can't be started again or forgotten meanwhile.
    screen.send(Command::SetRuleActive(id.clone(), true));
    screen.hear("규칙을 바꾸지 않음: 직전에 주문했는지 확인하고 있습니다");
    screen.send(Command::DeleteRule(id));
    screen.hear("규칙을 삭제하지 못함: 직전에 주문했는지 확인하고 있습니다");
    screen.hear("규칙 실행 실패: '어디에도': 조건을 충족했지만 주문을 찾지 못했습니다");
    screen.wait_rule("어디에도", RuleState::Failed);
    assert_eq!(screen.seen().order("before").unwrap().rule, None);
}

#[test]
fn a_rule_that_went_without_a_last_look_is_followed_in_the_orders() {
    for has_ordered in [true, false] {
        let screen = Screen::live();
        let id = create(&screen, dip("못 봄"));
        let one = {
            let world = screen.server.world();
            let id = id_of(&world.conditionals[0], "conditionalOrderId");
            format!("{CONDITIONALS}/{id}")
        };
        match has_ordered {
            true => trigger_unseen(&screen),
            false => after_a_look(&screen, CONDITIONALS),
        }
        let mut world = screen.server.world();
        world.is_lenient = true;
        world.trouble("GET", &one, Act::HangUp, usize::MAX);
        drop(world);
        screen.send(Command::SetRuleActive(id, false));
        if has_ordered {
            wait_known(&screen, "못 봄");
            screen.wait_rule("못 봄", RuleState::Done);
        } else {
            let rule = screen.wait_rule("못 봄", RuleState::Paused);
            let text = &rule.history[0].text;
            assert!(text.contains("등록을 해제해 멈췄습니다"), "{text}");
        }
    }
}

/// The user deletes the rule in the app of the broker and orders the same by hand.
#[test]
fn an_order_by_hand_instead_of_a_deleted_rule_isnt_taken_for_its_own() {
    for is_off in [false, true] {
        let mut screen = Screen::live();
        create(&screen, dip("대신"));
        after_a_look(&screen, CONDITIONALS);
        if is_off {
            screen.stop();
        }
        let mut world = screen.server.world();
        world.conditionals.clear();
        world.place("by-hand", at_limit());
        drop(world);
        if is_off {
            screen.start();
        }
        screen.hear("비슷한 때에 같은 내용의 주문이 1건 있었습니다");
        screen.wait_rule("대신", RuleState::Paused);
        screen.send(Command::StopAll);
        screen.hear("모의투자로 전환하고");
        for _ in 0..6 {
            screen.rest();
        }
        assert_eq!(screen.seen().order("by-hand").unwrap().rule, None);
        assert_eq!(count(&screen, "규칙 실행"), 0);
        assert_eq!(screen.server.world().orders[0].status, "PENDING");
    }
}

/// Both start at the same price, so they order together.
#[test]
fn what_two_equal_rules_have_just_ordered_goes_with_a_stop() {
    let screen = Screen::live();
    create(&screen, dip("하나"));
    create(&screen, dip("둘"));
    after_a_look(&screen, CONDITIONALS);
    let mut world = screen.server.world();
    world.is_lenient = true;
    for (i, id) in ["by-rule-1", "by-rule-2"].into_iter().enumerate() {
        let one = id_of(&world.conditionals[i], "conditionalOrderId");
        let one = format!("{CONDITIONALS}/{one}");
        world.trouble("GET", &one, Act::Page(502), usize::MAX);
        world.place(id, at_limit());
    }
    drop(world);
    screen.send(Command::StopAll);
    wait_canceled(&screen, "by-rule-1");
    wait_canceled(&screen, "by-rule-2");
    assert_eq!(count(&screen, "알 수 없습니다"), 0);
}

#[test]
fn a_conditional_order_that_ends_between_two_requests_is_followed_in_the_orders() {
    let screen = Screen::live();
    let id = create(&screen, dip("그 사이"));
    let mut world = screen.server.world();
    let mut before = world.conditionals[0].clone();
    let one = format!("{CONDITIONALS}/{}", id_of(&before, "conditionalOrderId"));
    before
        .as_object_mut()
        .unwrap()
        .retain(|k, v| k != "key" && !v.is_null());
    drop(world);
    trigger_unseen(&screen);
    world = screen.server.world();
    // It waits at the first look and is over at the deletion.
    let waits = Act::Say(200, json!({"result": before}));
    world.trouble("GET", &one, waits, 1);
    let over = Act::Say(404, refusal("conditional-order-not-found"));
    world.trouble("DELETE", CONDITIONALS, over, usize::MAX);
    drop(world);
    screen.send(Command::SetRuleActive(id, false));
    wait_known(&screen, "그 사이");
    screen.wait_rule("그 사이", RuleState::Done);
    // Its own page has told, so nobody had to search.
    assert_eq!(count(&screen, "규칙 확인"), 0);
}

#[test]
fn a_deletion_that_is_repeated_after_a_lost_answer_is_done() {
    for (draft, path) in [
        (dip("두 번째"), CONDITIONALS),
        (cross("두 번째"), STRATEGIES),
    ] {
        let screen = Screen::live();
        let id = create(&screen, draft);
        // Until it has to be known everywhere.
        for _ in 0..3 {
            screen.rest();
        }
        let lost = Act::DoAndHangUp;
        screen.server.world().trouble("DELETE", path, lost, 1);
        screen.send(Command::SetRuleActive(id, false));
        let rule = screen.wait_rule("두 번째", RuleState::Paused);
        assert!(
            rule.history[0].text.contains("등록을 해제해 멈췄습니다"),
            "{rule:?}"
        );
        assert_eq!(count(&screen, "규칙 확인"), 0);
    }
}

#[test]
fn a_rule_that_is_ordering_at_a_stop_isnt_deleted_before_its_order_is_known() {
    let screen = Screen::live();
    create(&screen, dip("주문 중"));
    after_a_look(&screen, CONDITIONALS);
    let mut world = screen.server.world();
    world.conditionals[0]["status"] = json!("ORDERING");
    // Whoever deletes it now never learns of the order.
    world.is_lenient = true;
    drop(world);
    screen.send(Command::StopAll);
    screen.hear("규칙 '주문 중'은(는) 지금 실행 중입니다");
    let mut world = screen.server.world();
    assert_eq!(world.conditionals.len(), 1);
    world.place("by-rule", at_limit());
    world.conditionals[0]["status"] = json!("ORDERED");
    world.conditionals[0]["first"]["triggeredOrderId"] = json!("by-rule");
    drop(world);
    wait_canceled(&screen, "by-rule");
    wait_known(&screen, "주문 중");
    screen.wait_rule("주문 중", RuleState::Done);
}

/// Its strategy is being worked out at this moment, and nobody knows what comes of it.
fn running(name: &str) -> (Screen, String, String) {
    let screen = Screen::live();
    let id = create(&screen, cross(name));
    let strategy = id_of(&screen.server.world().strategies[0], "strategyId");
    after_a_look(&screen, &format!("{STRATEGIES}/{strategy}/runs"));
    let mut world = screen.server.world();
    let run = run("RUNNING", json!([]));
    world.runs.insert(strategy.clone(), vec![run]);
    drop(world);
    (screen, id, strategy)
}

#[test]
fn a_rule_that_runs_while_it_is_paused_may_go_on() {
    let (screen, id, strategy) = running("계산 중");
    let busy = Act::Say(409, refusal("already-processing"));
    let mut world = screen.server.world();
    world.trouble("DELETE", STRATEGIES, busy, usize::MAX);
    drop(world);
    screen.send(Command::SetRuleActive(id.clone(), false));
    // Nothing is claimed that isn't known yet.
    screen.hear("규칙을 바꾸지 않음: '계산 중': 지금 실행 중이라 해제하지 못했습니다");
    assert_eq!(count(&screen, "조건을 충족"), 0);
    let mut world = screen.server.world();
    world.calm();
    world
        .runs
        .insert(strategy, vec![run("NOT_TRIGGERED", json!([]))]);
    drop(world);
    for _ in 0..3 {
        screen.rest();
    }
    screen.wait_rule("계산 중", RuleState::Watching);
    screen.send(Command::SetRuleActive(id, false));
    screen.wait_rule("계산 중", RuleState::Paused);
}

#[test]
fn a_rule_that_runs_while_it_is_stopped_goes_in_the_end() {
    let (screen, _, strategy) = running("계산 중");
    let busy = Act::Say(409, refusal("already-processing"));
    let mut world = screen.server.world();
    world.trouble("DELETE", STRATEGIES, busy, usize::MAX);
    drop(world);
    screen.send(Command::StopAll);
    screen.hear("규칙 '계산 중'은(는) 지금 실행 중입니다");
    let mut world = screen.server.world();
    world.calm();
    world
        .runs
        .insert(strategy, vec![run("NOT_TRIGGERED", json!([]))]);
    drop(world);
    screen.server.wait("the deletion", is_gone);
    screen.wait_rule("계산 중", RuleState::Paused);
}

#[test]
fn a_rule_that_is_deleted_while_it_runs_is_followed_to_the_end() {
    let (screen, id, strategy) = running("계산 중");
    screen.send(Command::SetRuleActive(id, false));
    screen.hear("규칙 확인 중: '계산 중': 등록을 해제했습니다");
    let mut stopped = run("FAILED", json!([]));
    stopped["reason"] = json!({"code": "STRATEGY_NOT_ACTIVE", "message": "활성 상태가 아닙니다."});
    screen.server.world().runs.insert(strategy, vec![stopped]);
    screen.hear("규칙 확인: '계산 중': 직전에 낸 주문이 없는 것을 확인했습니다");
    screen.wait_rule("계산 중", RuleState::Paused);
}

#[test]
fn a_strategy_that_nobody_can_read_any_more_isnt_waited_for_forever() {
    for has_ordered in [true, false] {
        let screen = Screen::live();
        let id = create(&screen, cross("못 읽음"));
        let strategy = id_of(&screen.server.world().strategies[0], "strategyId");
        let (one, runs) = (
            format!("{STRATEGIES}/{strategy}"),
            format!("{STRATEGIES}/{strategy}/runs"),
        );
        after_a_look(&screen, &runs);
        let mut world = screen.server.world();
        if has_ordered {
            world.place("by-rule", at_market());
        }
        for path in [&one, &runs] {
            let unknown = Act::Say(404, refusal("strategy-not-found"));
            world.trouble("GET", path, unknown, usize::MAX);
        }
        drop(world);
        screen.send(Command::SetRuleActive(id, false));
        screen.hear("규칙 확인 중: '못 읽음'");
        if has_ordered {
            wait_known(&screen, "못 읽음");
            screen.wait_rule("못 읽음", RuleState::Done);
        } else {
            screen.hear("규칙 확인: '못 읽음': 직전에 낸 주문이 없는 것을 확인했습니다");
            screen.wait_rule("못 읽음", RuleState::Paused);
        }
    }
}

#[test]
fn a_rule_is_only_taken_back_once_at_a_time() {
    for (draft, path) in [(dip("두 번"), CONDITIONALS), (cross("두 번"), STRATEGIES)] {
        let screen = Screen::live();
        let id = create(&screen, draft);
        let gate = Arc::new(AtomicBool::new(false));
        let late = Act::Late(gate.clone());
        screen.server.world().trouble("DELETE", path, late, 1);
        screen.send(Command::SetRuleActive(id.clone(), false));
        screen.send(Command::SetRuleActive(id.clone(), false));
        screen.send(Command::DeleteRule(id.clone()));
        screen.hear("규칙을 삭제하지 못함: 토스증권에서 등록을 해제하는 중입니다");
        gate.store(true, Ordering::Relaxed);
        let rule = screen.wait_rule("두 번", RuleState::Paused);
        screen.rest();
        let stops = rule
            .history
            .iter()
            .filter(|e| e.text.contains("멈췄습니다"));
        assert_eq!(stops.count(), 1);
        assert_eq!(count(&screen, "규칙을 바꾸지 않음"), 0);
        let world = screen.server.world();
        let deletions = world.seen.iter().filter(|s| s.method == "DELETE");
        assert_eq!(deletions.count(), 1);
    }
}

// --- A strategy that has ordered has to go ------------------------------------

/// It has ordered, and the broker doesn't delete it.
fn stuck(name: &str) -> (Screen, String) {
    let screen = Screen::live();
    let id = create(&screen, cross(name));
    let mut world = screen.server.world();
    world.trouble("DELETE", STRATEGIES, Act::HangUp, usize::MAX);
    world.place("by-rule", at_market());
    let strategy = id_of(&world.strategies[0], "strategyId");
    let run = run("TRIGGERED", made(Some("by-rule"), "ORDERED"));
    world.runs.insert(strategy, vec![run]);
    drop(world);
    screen.wait_rule(name, RuleState::Done);
    (screen, id)
}

#[test]
fn a_strategy_that_cant_be_deleted_after_its_order_is_told_and_tried_again() {
    let (screen, _) = stuck("남은 전략");
    let told = "규칙을 해제하지 못함: '남은 전략': 주문은 끝났지만";
    screen.hear(told);
    for _ in 0..8 {
        screen.rest();
    }
    assert_eq!(count(&screen, told), 1);
    screen.server.world().calm();
    screen.server.wait("the deletion", is_gone);
    screen.hear("규칙 해제: '남은 전략'");
}

/// If nobody has taken the first order, the strategy may make another one until it is gone.
#[test]
fn what_a_strategy_orders_after_its_rule_is_over_is_known_and_stopped() {
    for is_seen in [true, false] {
        let (screen, _) = stuck("남은 전략");
        let strategy = id_of(&screen.server.world().strategies[0], "strategyId");
        after_a_look(&screen, &format!("{STRATEGIES}/{strategy}/runs"));
        let mut world = screen.server.world();
        world.place("again", at_market());
        let runs = ["again", "by-rule"].map(|id| run("TRIGGERED", made(Some(id), "ORDERED")));
        world.runs.insert(strategy, runs.into());
        if !is_seen {
            // It only comes to light when the strategy is deleted.
            world.calm();
        }
        drop(world);
        let is_known = |s: &Seen| {
            let again = s.order("again");
            again.is_some_and(|o| o.rule.as_deref() == Some("남은 전략"))
        };
        if is_seen {
            screen.wait("the second order", is_known);
        }
        screen.send(Command::StopAll);
        wait_canceled(&screen, "again");
        screen.wait("the second order", is_known);
        let told = "'남은 전략': 전략이 삭제되기 전에 다시 주문했습니다";
        screen.hear(told);
        for _ in 0..3 {
            screen.rest();
        }
        assert_eq!(count(&screen, told), 1);
        screen.server.world().calm();
        screen.server.wait("the deletion", is_gone);
        screen.wait_rule("남은 전략", RuleState::Done);
    }
}

#[test]
fn a_rule_isnt_forgotten_while_its_strategy_is_active() {
    let (screen, id) = stuck("남은 전략");
    screen.send(Command::DeleteRule(id.clone()));
    screen.hear("규칙을 삭제하지 못함");
    screen.wait_rule("남은 전략", RuleState::Done);
    screen.server.world().calm();
    screen.server.wait("the deletion", is_gone);
    screen.wait("its end", |s| !s.rule("남은 전략").unwrap().is_registered);
    screen.send(Command::DeleteRule(id));
    screen.wait("no rule", |s| s.store.rules.is_empty());
}

#[test]
fn a_stop_deletes_the_strategy_of_a_rule_that_has_ordered() {
    let (screen, _) = stuck("남은 전략");
    screen.send(Command::StopAll);
    // It may be at it just then.
    screen.wait("a word about it", |s| {
        let all = s.messages();
        let stop = all.iter().find(|m| m.contains("모의투자로 전환하고"));
        stop.is_some_and(|m| m.contains("규칙 '남은 전략'"))
    });
    screen.server.world().calm();
    screen.server.wait("the deletion", is_gone);
    screen.wait_rule("남은 전략", RuleState::Done);
}
