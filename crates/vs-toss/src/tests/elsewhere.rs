//! Accounts that aren't on screen: what this app has left open there is followed all the same.

use rust_decimal::dec;
use serde_json::{Value, json};
use vs_core::{Command, Elsewhere, OrderPrice, OrderState, RuleDraft, RuleState, Side, Trigger};

use super::screen::{Screen, buy, rule};
use super::server::{ACCOUNT, Act, OTHER, World};

const ORDERS: &str = "/api/v1/orders";
const CONDITIONALS: &str = "/api/v1/conditional-orders";
const STRATEGIES: &str = "/api/v1/strategies";
/// The account with the orders and rules of these tests.
const LABEL: &str = "···· 1234";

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

/// Until the screen says that so much is left in an account that isn't on it.
#[track_caller]
fn wait_left(screen: &Screen, account: &str, orders: usize, rules: usize) {
    let left = Elsewhere {
        account: Some(account.into()),
        orders,
        rules,
    };
    let left: Vec<Elsewhere> = Some(left)
        .filter(|e| e.orders + e.rules > 0)
        .into_iter()
        .collect();
    screen.wait(&format!("{left:?}"), |s| s.store.elsewhere == left);
    // Whatever is left can be stopped, and nothing else here can.
    assert_eq!(screen.seen().store.has_live(), !left.is_empty());
}

#[track_caller]
fn wait_canceled(screen: &Screen, id: &str) {
    screen.server.wait("the cancellation", |w| {
        w.orders
            .iter()
            .any(|o| o.id == id && o.status == "CANCELED")
    });
}

/// How often a list of the account with the orders and rules was asked for.
fn looks(screen: &Screen, path: &str) -> usize {
    let all = screen.server.world().calls("GET", path);
    let is_there = |account: &Option<String>| account.as_deref() == Some("3");
    all.iter().filter(|s| is_there(&s.account)).count()
}

fn first_order(screen: &Screen) -> String {
    screen.server.world().orders[0].id.clone()
}

/// The price reaches the one of the conditional order, and nobody has told the app.
fn trigger(world: &mut World) {
    let body = json!({"symbol": "AAPL", "side": "BUY", "orderType": "LIMIT", "price": "188",
        "quantity": "2"});
    world.place("by-rule", body);
    world.conditionals[0]["status"] = json!("ORDERED");
    world.conditionals[0]["first"]["triggeredOrderId"] = json!("by-rule");
}

/// The strategy does its work on the evening of the tests.
fn run(world: &mut World) {
    let body = json!({"symbol": "AAPL", "side": "BUY", "orderType": "MARKET", "quantity": "2"});
    world.place("by-rule", body);
    let id = world.strategies[0]["strategyId"].as_str().unwrap().into();
    let orders = json!([{"orderId": "by-rule", "symbol": "AAPL", "orderSide": "BUY",
        "status": "ORDERED", "reason": null}]);
    let run = json!({"runDate": "2026-07-02", "status": "TRIGGERED", "reason": null,
        "orders": orders});
    world.runs.insert(id, vec![run]);
}

fn is_deleted(world: &World) -> bool {
    let is_active = |s: &Value| s["status"] != "DELETED";
    world.conditionals.is_empty() && !world.strategies.iter().any(is_active)
}

fn rest_long(screen: &Screen) {
    for _ in 0..8 {
        screen.rest();
    }
}

#[test]
fn what_goes_on_in_another_account_is_counted_and_can_be_stopped() {
    let mut screen = Screen::with_two_accounts();
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수");
    create(&screen, dip("싸게"));
    create(&screen, cross("골든"));
    assert!(screen.seen().store.elsewhere.is_empty());
    screen.turn_to(OTHER);
    wait_left(&screen, LABEL, 1, 2);
    let seen = screen.seen();
    assert!(seen.store.orders.is_empty() && seen.store.rules.is_empty());
    drop(seen);
    // Also after a start, which is where the user would have to look for it.
    screen.stop();
    screen.start();
    screen.wait("the other account", |s| s.store.account == Some(OTHER));
    wait_left(&screen, LABEL, 1, 2);
    // Something in the account on screen isn't left elsewhere, and the other way round.
    screen.turn_to(ACCOUNT);
    screen.wait("nothing elsewhere", |s| s.store.elsewhere.is_empty());
    screen.wait_rule("싸게", RuleState::Watching);
    screen.wait_live(OrderState::Pending);
    screen.turn_to(OTHER);
    wait_left(&screen, LABEL, 1, 2);
    screen.send(Command::StopAll);
    screen.hear("화면에 없는 계좌도 함께 중지합니다");
    wait_canceled(&screen, &first_order(&screen));
    screen.server.wait("the deletions", is_deleted);
    wait_left(&screen, LABEL, 0, 0);
    screen.hear(&format!(
        "주문 취소: 종목 AAPL 매수 1주, 지정가 $190.00 ({LABEL} 계좌)"
    ));
}

#[test]
fn an_order_of_another_account_is_followed_until_it_is_over() {
    let screen = Screen::with_two_accounts();
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수");
    screen.turn_to(OTHER);
    wait_left(&screen, LABEL, 1, 0);
    let id = first_order(&screen);
    screen.server.world().fill(&id, dec!(189));
    screen.hear(&format!("({LABEL} 계좌): 1주, 평균 $189.00"));
    wait_left(&screen, LABEL, 0, 0);
    // Then nobody asks for it any more.
    let before = looks(&screen, ORDERS);
    rest_long(&screen);
    assert_eq!(looks(&screen, ORDERS), before);
}

#[test]
fn a_lost_order_of_another_account_is_looked_for() {
    for is_there in [true, false] {
        let screen = Screen::with_two_accounts();
        let mut world = screen.server.world();
        let act = match is_there {
            true => Act::DoAndHangUp,
            false => Act::HangUp,
        };
        world.trouble("POST", ORDERS, act, usize::MAX);
        world.trouble("GET", ORDERS, Act::Page(502), usize::MAX);
        drop(world);
        screen.order(buy("AAPL", dec!(190), 2));
        screen.wait_live(OrderState::Unknown);
        screen.turn_to(OTHER);
        wait_left(&screen, LABEL, 1, 0);
        screen.server.world().calm();
        let text = format!("주문 확인: 종목 AAPL 매수 2주, 지정가 $190.00 ({LABEL} 계좌): ");
        if is_there {
            screen.hear(&format!("{text}접수된 것을 확인했습니다"));
            wait_left(&screen, LABEL, 1, 0);
        } else {
            screen.hear(&format!("{text}토스증권에 접수되지 않은 것을 확인했습니다"));
            wait_left(&screen, LABEL, 0, 0);
        }
    }
}

#[test]
fn a_lost_order_of_another_account_is_canceled_after_a_stop() {
    let screen = Screen::with_two_accounts();
    let mut world = screen.server.world();
    world.trouble("POST", ORDERS, Act::DoAndHangUp, usize::MAX);
    world.trouble("GET", ORDERS, Act::Page(502), usize::MAX);
    drop(world);
    screen.order(buy("AAPL", dec!(190), 2));
    screen.wait_live(OrderState::Unknown);
    screen.turn_to(OTHER);
    screen.send(Command::StopAll);
    screen.hear("접수되었는지 확인하지 못한 주문 1건은");
    screen.server.world().calm();
    wait_canceled(&screen, &first_order(&screen));
    wait_left(&screen, LABEL, 0, 0);
}

#[test]
fn a_lost_rule_of_another_account_is_deleted_after_a_stop() {
    for (draft, path) in [(dip("싸게"), CONDITIONALS), (cross("싸게"), STRATEGIES)] {
        let screen = Screen::with_two_accounts();
        let mut world = screen.server.world();
        world.trouble("POST", path, Act::DoAndHangUp, usize::MAX);
        world.trouble("GET", path, Act::Page(502), usize::MAX);
        drop(world);
        screen.send(Command::CreateRule(draft));
        screen.hear("규칙 등록을 확인하지 못함");
        screen.turn_to(OTHER);
        wait_left(&screen, LABEL, 0, 1);
        screen.send(Command::StopAll);
        screen.hear(&format!("규칙 '싸게' ({LABEL} 계좌)은(는) 등록된 것으로"));
        screen.server.world().calm();
        screen.server.wait("the deletion", is_deleted);
        wait_left(&screen, LABEL, 0, 0);
    }
}

#[test]
fn what_a_rule_of_another_account_orders_is_known() {
    type Work = fn(&mut World);
    let all: [(RuleDraft, Work); 2] = [(dip("규칙"), trigger), (cross("규칙"), run)];
    for (draft, work) in all {
        let screen = Screen::with_two_accounts();
        create(&screen, draft);
        screen.turn_to(OTHER);
        wait_left(&screen, LABEL, 0, 1);
        work(&mut screen.server.world());
        screen.hear(&format!("규칙 실행: '규칙' ({LABEL} 계좌)"));
        // The strategy would go on, so it has to be gone as well.
        wait_left(&screen, LABEL, 1, 0);
        assert!(
            screen
                .server
                .world()
                .strategies
                .iter()
                .all(|s| s["status"] == "DELETED")
        );
        screen.send(Command::StopAll);
        wait_canceled(&screen, "by-rule");
        wait_left(&screen, LABEL, 0, 0);
    }
}

/// Between the last look at it and its deletion.
#[test]
fn what_a_rule_of_another_account_has_just_ordered_goes_with_a_stop() {
    let screen = Screen::with_two_accounts();
    create(&screen, dip("싸게"));
    screen.turn_to(OTHER);
    wait_left(&screen, LABEL, 0, 1);
    let mut world = screen.server.world();
    let id = world.conditionals[0]["conditionalOrderId"].as_str();
    let path = format!("{CONDITIONALS}/{}", id.unwrap());
    // The look at it fails, and the broker deletes it although it has ordered.
    world.trouble("GET", &path, Act::Page(502), usize::MAX);
    world.is_lenient = true;
    trigger(&mut world);
    world.conditionals[0]["status"] = json!("WATCHING");
    world.conditionals[0]["first"]["triggeredOrderId"] = Value::Null;
    drop(world);
    screen.send(Command::StopAll);
    wait_canceled(&screen, "by-rule");
    screen.hear(&format!("규칙 실행: '싸게' ({LABEL} 계좌)"));
    wait_left(&screen, LABEL, 0, 0);
}

/// The exchange takes its time, and the account on screen doesn't know the order.
#[test]
fn a_cancellation_in_another_account_isnt_taken_for_done_or_asked_for_twice() {
    let screen = Screen::with_two_accounts();
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수");
    screen.turn_to(OTHER);
    wait_left(&screen, LABEL, 1, 0);
    screen.server.world().cancels_in = std::time::Duration::from_secs(2);
    screen.send(Command::StopAll);
    screen.hear("실거래 주문 1건의 취소를 요청했습니다");
    rest_long(&screen);
    wait_left(&screen, LABEL, 1, 0);
    let id = first_order(&screen);
    let path = format!("{ORDERS}/{id}/cancel");
    assert_eq!(screen.server.world().calls("POST", &path).len(), 1);
    wait_canceled(&screen, &id);
    wait_left(&screen, LABEL, 0, 0);
}

/// Each account has its own, and the strategy compares them with those of its own.
#[test]
fn the_shares_on_screen_say_nothing_about_a_rule_of_another_account() {
    let screen = Screen::with_two_accounts();
    create(&screen, cross("골든"));
    screen.turn_to(OTHER);
    wait_left(&screen, LABEL, 0, 1);
    screen.wait("no shares", |s| {
        let real = s.store.account_portfolio.as_ref();
        real.is_some_and(|p| p.holdings.is_empty())
    });
    for _ in 0..3 {
        rest_long(&screen);
    }
    wait_left(&screen, LABEL, 0, 1);
    assert!(!is_deleted(&screen.server.world()));
}

/// Starts the app with keys that only know the account without orders and rules. Returns the
/// accounts from before.
fn start_with_other_keys(screen: &mut Screen) -> Value {
    screen.stop();
    let mut world = screen.server.world();
    let accounts = world.accounts.clone();
    world.accounts.as_array_mut().unwrap().remove(0);
    drop(world);
    screen.start();
    screen.wait("the other account", |s| s.store.account == Some(OTHER));
    accounts
}

const UNREACHED: &str =
    "지금 키로 중지할 수 없으니 토스증권 앱에서 직접 취소해 주세요: 규칙 '싸게'";

/// Nobody can do anything about it here, but it goes on.
#[test]
fn what_is_left_in_an_account_of_other_keys_isnt_kept_quiet() {
    let mut screen = Screen::with_two_accounts();
    create(&screen, dip("싸게"));
    let accounts = start_with_other_keys(&mut screen);
    let before = looks(&screen, CONDITIONALS);
    let left = Elsewhere {
        account: None,
        orders: 0,
        rules: 1,
    };
    screen.wait("what is left", |s| s.store.elsewhere == [left.clone()]);
    screen.send(Command::StopAll);
    screen.hear(UNREACHED);
    for promise in ["계속 시도합니다", "화면에 없는 계좌도 함께 중지합니다"] {
        assert!(!screen.seen().has_told(promise), "{promise}");
    }
    // Nobody tries in vain, and with the right keys it goes on.
    rest_long(&screen);
    assert_eq!(looks(&screen, CONDITIONALS), before);
    assert!(!is_deleted(&screen.server.world()));
    screen.stop();
    screen.server.world().accounts = accounts;
    screen.start();
    screen.server.wait("the deletion", is_deleted);
}

/// Nobody can read there that it is over.
#[test]
fn a_rule_in_an_account_of_other_keys_is_forgotten_after_its_last_day() {
    let mut screen = Screen::with_two_accounts();
    create(&screen, dip("싸게"));
    start_with_other_keys(&mut screen);
    screen.go_live(600_000, 1_000_000, 50);
    let why = || screen.check(buy("NVDA", dec!(140), 3)).blocks.join(" ");
    assert!(why().contains("켜 둔 규칙 몫 약 528,280원"));
    screen.server.world().set_clock("2026-09-11T23:30:00+09:00");
    screen.wait("nothing elsewhere", |s| s.store.elsewhere.is_empty());
    assert_eq!(why(), "");
    screen.send(Command::StopAll);
    screen.hear("전체 중지: 모의투자로 전환하고 모의 규칙을 멈췄습니다");
    assert!(!screen.seen().has_told("싸게"));
}

#[test]
fn nobody_claims_to_look_for_the_last_order_of_a_rule_in_an_account_of_other_keys() {
    let mut screen = Screen::with_two_accounts();
    let id = create(&screen, dip("싸게"));
    let mut world = screen.server.world();
    world.trouble("GET", ORDERS, Act::Page(502), usize::MAX);
    drop(world);
    screen.send(Command::SetRuleActive(id, false));
    screen.server.wait("the deletion", is_deleted);
    screen.rest();
    start_with_other_keys(&mut screen);
    screen.send(Command::StopAll);
    screen.hear(UNREACHED);
    assert!(!screen.seen().has_told("주문했다면 취소합니다"));
}

/// Until then nobody knows which account will be on screen.
#[test]
fn what_is_open_is_shown_before_there_is_a_connection() {
    let mut screen = Screen::live();
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수");
    screen.stop();
    let mut world = screen.server.world();
    world.trouble("GET", "/api/v1/accounts", Act::Page(502), usize::MAX);
    let before = world.calls("GET", "/api/v1/accounts").len();
    drop(world);
    screen.start();
    screen.wait("the order", |s| !s.store.orders.is_empty());
    // By the clock of this computer, which the tests don't set, the order is from another day.
    screen.server.wait("the time of the broker", |w| {
        w.calls("GET", "/api/v1/accounts").len() > before
    });
    let order = screen.wait_live(OrderState::Pending);
    assert_eq!(
        order.note.as_deref(),
        Some("연결되면 지금 상태를 확인합니다.")
    );
    assert!(screen.seen().store.has_live());
    screen.send(Command::StopAll);
    screen.hear("토스증권에 연결되지 않음");
    screen.server.world().calm();
    wait_canceled(&screen, &order.id);
}

/// The screen doesn't show it there, so this only happens if something asks for it all the same.
#[test]
fn a_rule_only_starts_again_in_its_own_account() {
    let screen = Screen::with_two_accounts();
    let id = create(&screen, dip("가격"));
    screen.send(Command::SetRuleActive(id.clone(), false));
    screen.wait_rule("가격", RuleState::Paused);
    screen.turn_to(OTHER);
    screen.go_live(50_000_000, 200_000_000, 50);
    screen.send(Command::SetRuleActive(id, true));
    screen.hear("다른 계좌의 규칙입니다");
    assert!(screen.server.world().conditionals.is_empty());
}
