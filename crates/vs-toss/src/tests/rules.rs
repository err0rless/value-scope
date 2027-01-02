//! Rules, judged by what the server has registered and by what they do on paper.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rust_decimal::{Decimal, dec};
use serde_json::{Value, json};
use vs_core::{
    Command, Event, Limits, OrderPrice, OrderState, RuleDraft, RuleState, Side, Time, TradeMode,
    Trigger,
};

use super::screen::{Screen, buy, rule, sell, symbol, won};
use super::server::{ACCOUNT, Act, MORNING, Seen, World, refusal};
use crate::wire::number;

const CONDITIONALS: &str = "/api/v1/conditional-orders";
const STRATEGIES: &str = "/api/v1/strategies";
const GOLDEN: Trigger = Trigger::GoldenCross { short: 2, long: 3 };

/// Buys two shares of Apple once they cost this.
fn dip(name: &str, price: Decimal) -> RuleDraft {
    rule(name, "AAPL", Trigger::PriceAtMost(price), Side::Buy, 2)
}

/// A purchase at the market price as it is registered if the limits leave enough room.
fn limited(draft: RuleDraft, price: Decimal) -> RuleDraft {
    RuleDraft {
        price: OrderPrice::Limit(price),
        ..draft
    }
}

fn cross(name: &str) -> RuleDraft {
    rule(name, "AAPL", GOLDEN, Side::Buy, 2)
}

/// Makes a real rule and waits until the screen shows it as registered.
#[track_caller]
fn create(screen: &Screen, draft: RuleDraft) -> String {
    let name = draft.name.clone();
    screen.send(Command::CreateRule(draft));
    screen.hear(&format!("규칙 등록: '{name}'"));
    screen.wait("the registered rule", |s| {
        s.rule(&name).is_some_and(|r| !r.history.is_empty())
    });
    screen.wait_rule(&name, RuleState::Watching).id
}

/// Until so many shares of the only holding are there.
#[track_caller]
fn wait_shares(screen: &Screen, count: Decimal) {
    screen.wait("shares", |s| {
        let paper = s.store.paper_portfolio.as_ref();
        paper.is_some_and(|p| p.holdings.first().is_some_and(|h| h.quantity == count))
    });
}

fn sent(screen: &Screen, path: &str) -> Vec<Seen> {
    screen.server.world().calls("POST", path)
}

fn deleted(screen: &Screen, path: &str) -> usize {
    let world = screen.server.world();
    let all = world.seen.iter();
    all.filter(|s| s.method == "DELETE" && s.path.starts_with(path))
        .count()
}

/// What `cross` orders.
fn two_apples() -> Value {
    json!({"symbol": "AAPL", "side": "BUY", "orderType": "MARKET", "quantity": "2"})
}

/// What `dip` at 190 dollars orders.
fn two_at_most() -> Value {
    json!({"symbol": "AAPL", "side": "BUY", "orderType": "LIMIT", "price": "199.5",
        "quantity": "2"})
}

/// The same as `dip` at 190 dollars, but made elsewhere.
fn twin(id: &str, created: Time) -> Value {
    json!({"conditionalOrderId": id, "type": "SINGLE", "status": "WATCHING", "symbol": "AAPL",
        "market": "US", "quantity": "2", "orderType": "LIMIT", "expireDate": "2026-09-10",
        "first": {"type": "STOP", "status": "WATCHING", "orderSide": "BUY",
            "triggerPrice": "190", "orderPrice": "199.5", "triggeredOrderId": null},
        "second": null, "createdAt": created.to_rfc3339()})
}

/// What a stock is like when the broker looks at a strategy.
#[derive(Clone, Copy)]
struct Moment {
    price: Decimal,
    held: Decimal,
    strength: Decimal,
    is_crossed: bool,
}

/// A day on which everything speaks for an order, apart from what is changed here.
const DUE: Moment = Moment {
    price: dec!(200),
    held: dec!(10.5),
    strength: dec!(50),
    is_crossed: true,
};

impl Moment {
    fn value(&self, node: &Value) -> Decimal {
        match node["type"].as_str().unwrap() {
            "CONST" => number(&node["value"]).unwrap(),
            "POSITION_QUANTITY" => self.held,
            "CLOSE_PRICE" => self.price,
            "RSI" => self.strength,
            other => panic!("{other}"),
        }
    }

    fn holds(&self, node: &Value) -> bool {
        let value = |side: &str| self.value(&node[side]);
        match (node["type"].as_str().unwrap(), node["op"].as_str()) {
            ("AND", _) => node["children"]
                .as_array()
                .unwrap()
                .iter()
                .all(|n| self.holds(n)),
            ("CROSS", _) => self.is_crossed,
            ("COMPARE", Some("GT")) => value("left") > value("right"),
            ("COMPARE", Some("GTE")) => value("left") >= value("right"),
            ("COMPARE", Some("LT")) => value("left") < value("right"),
            ("COMPARE", Some("LTE")) => value("left") <= value("right"),
            other => panic!("{other:?}"),
        }
    }

    /// How many shares a strategy buys then, as the documents say, or sells.
    fn order(&self, body: &Value) -> Option<Decimal> {
        let rule = &body["tradingRules"]["rules"][0];
        let order = &rule["then"][0];
        let count = self.value(&order["quantity"]);
        let count = if order["side"] == "BUY" {
            count
        } else {
            -count
        };
        self.holds(&rule["condition"]).then_some(count)
    }
}

fn has_history(screen: &Screen, name: &str, text: &str) -> bool {
    let seen = screen.seen();
    let rule = seen.rule(name);
    rule.is_some_and(|r| r.history.iter().any(|e| e.text.contains(text)))
}

#[test]
fn a_rule_is_explained_before_it_is_made() {
    let screen = Screen::live();
    let notice = json!([{"warningType": "INVESTMENT_WARNING", "exchange": null,
        "startDate": null, "endDate": null}]);
    let mut world = screen.server.world();
    world.warnings.insert("AAPL".into(), notice);
    drop(world);
    let draft = dip("싸게 사기", dec!(190));
    let ticket = screen.check_rule(draft.clone());
    assert_eq!((ticket.mode, &ticket.draft), (TradeMode::Live, &draft));
    // At the limit that the order gets.
    assert_eq!(ticket.price, OrderPrice::Limit(dec!(199.5)));
    assert_eq!(
        (ticket.amount, ticket.profit_amount),
        (Some(dec!(399)), None)
    );
    assert_eq!(ticket.blocks, [""; 0]);
    let says = |text: &str| ticket.warnings.iter().any(|w| w.contains(text));
    assert!(says("투자 유의 사항: 투자경고"), "{ticket:?}");
    assert!(!says("시장가 주문은"), "{ticket:?}");
    let ticket = screen.check_rule(bracket("지키기"));
    let amounts = (ticket.amount, ticket.profit_amount);
    assert_eq!(amounts, (Some(dec!(1_780)), Some(dec!(2_290))));
    assert!(ticket.warnings.iter().any(|w| w.contains("다른 쪽은 취소")));
    let rise = Trigger::PriceAtLeast(dec!(230));
    let ticket = screen.check_rule(rule("팔기", "AAPL", rise, Side::Sell, 1));
    assert_eq!(
        (ticket.price, ticket.amount),
        (OrderPrice::Market, Some(dec!(230)))
    );
    assert!(ticket.warnings.iter().any(|w| w.contains("시장가 주문은")));
    // Nobody may take what couldn't be asked for as nothing.
    let why = Act::Say(400, refusal("invalid-request"));
    let mut world = screen.server.world();
    world.trouble("GET", "/api/v1/stocks/AAPL/warnings", why, 1);
    drop(world);
    let ticket = screen.check_rule(draft.clone());
    assert!(ticket.warnings[0].contains("유의 사항을 확인하지 못했습니다"));
    // What speaks against it is told before anybody confirms it.
    let ticket = screen.check_rule(dip("벌써", dec!(200)));
    assert!(
        ticket.blocks[0].contains("이미 조건을 충족합니다"),
        "{ticket:?}"
    );
    screen.send(Command::SetLimits(vs_core::Limits {
        per_order: won(100_000),
        per_day: won(100_000),
        orders_per_day: 9,
    }));
    let ticket = screen.check_rule(draft);
    assert!(ticket.blocks[0].contains("한도"), "{ticket:?}");
    let world = screen.server.world();
    let changed = world
        .seen
        .iter()
        .filter(|s| s.method != "GET" && s.path != "/oauth2/token");
    assert_eq!(changed.count(), 0);
    drop(world);
    assert!(screen.seen().store.rules.is_empty());
}

#[test]
fn a_rule_about_the_price_is_a_conditional_order() {
    let screen = Screen::live();
    let rise = Trigger::PriceAtLeast(dec!(230));
    let sale = rule("비싸게 팔기", "AAPL", rise, Side::Sell, 1);
    let id = create(&screen, dip("싸게 사기", dec!(190.50)));
    // They go on without this app, and the user is told.
    assert!(
        screen
            .seen()
            .has_told("앱을 꺼도 토스증권에서 계속 작동합니다")
    );
    assert!(!screen.seen().has_told("정규장이 아닐 때"));
    let all = sent(&screen, CONDITIONALS);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].account, Some(ACCOUNT.to_string()));
    let key = all[0].body["clientOrderId"].clone();
    // "At the market price" is a little more than the price that starts it at most.
    let expected = json!({"clientOrderId": key, "symbol": "AAPL", "type": "SINGLE",
        "quantity": "2", "orderType": "LIMIT", "expireDate": "2026-09-10",
        "confirmHighValueOrder": false,
        "first": {"orderSide": "BUY", "triggerPrice": "190.5", "orderPrice": "200.02"}});
    assert_eq!(all[0].body, expected);
    let seen = screen.seen();
    let rule = seen.rule("싸게 사기").unwrap();
    assert_eq!(
        (rule.mode, rule.id.as_str()),
        (TradeMode::Live, id.as_str())
    );
    assert_eq!(rule.history[0].text, "토스증권에 등록했습니다.");
    assert!(rule.is_registered);
    // It is shown once, not also as one from elsewhere.
    drop(seen);
    screen.rest();
    assert_eq!(screen.seen().store.rules.len(), 1);
    // A sale has no limit, and the broker doesn't take it at any time.
    create(&screen, sale);
    screen.hear("정규장이 아닐 때 조건을 충족하면 시장가 주문이 거부될 수 있습니다");
    let body = &sent(&screen, CONDITIONALS)[1].body;
    assert_eq!(body["orderType"], "MARKET");
    assert_eq!(
        body["first"],
        json!({"orderSide": "SELL", "triggerPrice": "230"})
    );
}

/// A price can jump far above the one that starts a rule, and nobody asks the app then.
#[test]
fn a_purchase_at_the_market_price_gets_a_limit_that_fits_the_limits() {
    let screen = Screen::connected();
    screen.go_live(600_000, 2_000_000, 50);
    let rise = |quantity| {
        let trigger = Trigger::PriceAtLeast(dec!(205));
        rule("돌파", "AAPL", trigger, Side::Buy, quantity)
    };
    for (quantity, limit) in [(1, dec!(215.25)), (2, dec!(211.40))] {
        let ticket = screen.check_rule(rise(quantity));
        assert_eq!(ticket.price, OrderPrice::Limit(limit));
        assert_eq!(ticket.amount, Some(limit * Decimal::from(quantity)));
        let text = format!(
            "금액이 한도를 넘지 않도록, 시장가 대신 ${limit:.2}의 지정가로 주문합니다. 가격이 \
             그보다 높으면 체결되지 않을 수 있고"
        );
        assert!(
            ticket.warnings.iter().any(|w| w.contains(&text)),
            "{ticket:?}"
        );
        assert_eq!(ticket.blocks, [""; 0]);
    }
    create(&screen, rise(2));
    let body = sent(&screen, CONDITIONALS).remove(0).body;
    assert_eq!(body["orderType"], "LIMIT");
    assert_eq!(
        body["first"],
        json!({"orderSide": "BUY", "triggerPrice": "205", "orderPrice": "211.4"})
    );
    // It is shown as what it is, and all of it is kept free.
    let rule = screen.wait_rule("돌파", RuleState::Watching);
    assert_eq!(rule.draft, limited(rise(2), dec!(211.40)));
    let ticket = screen.check(buy("NVDA", dec!(150), 9));
    assert!(
        ticket.blocks[1].contains("켜 둔 규칙 몫 약 594,034원"),
        "{ticket:?}"
    );
}

#[test]
fn a_purchase_starts_with_the_limit_that_its_confirmation_has_named() {
    let screen = Screen::connected();
    screen.go_live(600_000, 2_000_000, 50);
    let rise = Trigger::PriceAtLeast(dec!(205));
    let draft = rule("돌파", "AAPL", rise, Side::Buy, 2);
    let ticket = screen.check_rule(draft.clone());
    assert_eq!(ticket.price, OrderPrice::Limit(dec!(211.40)));
    // More would be allowed by now.
    screen.send(Command::SetLimits(Limits {
        per_order: won(50_000_000),
        per_day: won(50_000_000),
        orders_per_day: 50,
    }));
    create(&screen, draft);
    let body = sent(&screen, CONDITIONALS).remove(0).body;
    assert_eq!(body["first"]["orderPrice"], "211.4");
}

#[test]
fn a_purchase_of_an_older_version_gets_a_limit_with_its_next_registration() {
    const WHY: &str = "규칙 확인: '옛 규칙': 시장가로 등록되어 있어 한도보다 많은 금액으로 살 수 \
                       있습니다. 멈췄다가 다시 켜면 상한이 있는 지정가로 바뀝니다";
    let mut screen = Screen::live();
    let id = create(&screen, dip("옛 규칙", dec!(190)));
    create(&screen, dip("새 규칙", dec!(180)));
    screen.stop();
    let file = screen.dir.join("rules.json");
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    kept[0]["rule"]["draft"]["price"] = json!("Market");
    std::fs::write(&file, kept.to_string()).unwrap();
    let mut world = screen.server.world();
    world.conditionals[0]["orderType"] = json!("MARKET");
    world.conditionals[0]["first"]["orderPrice"] = Value::Null;
    drop(world);
    // The user hears of it once, and it goes on.
    screen.connect();
    screen.hear(WHY);
    assert!(has_history(&screen, "옛 규칙", "시장가로 등록되어 있어"));
    screen.stop();
    screen.connect();
    screen.wait_rule("옛 규칙", RuleState::Watching);
    screen.rest();
    assert!(!screen.seen().has_told("시장가로 등록되어"));
    screen.go_live(50_000_000, 50_000_000, 9);
    screen.send(Command::SetRuleActive(id.clone(), false));
    screen.wait_rule("옛 규칙", RuleState::Paused);
    screen.send(Command::SetRuleActive(id, true));
    screen.hear("규칙 등록: '옛 규칙'");
    let body = sent(&screen, CONDITIONALS).remove(2).body;
    assert_eq!(body["first"]["orderPrice"], "199.5");
    let rule = screen.wait_rule("옛 규칙", RuleState::Watching);
    assert_eq!(rule.draft, limited(dip("옛 규칙", dec!(190)), dec!(199.5)));
}

/// What is sold has no highest price, and the limits are in won.
#[test]
fn a_rule_that_may_still_go_beyond_the_limits_says_so() {
    let screen = Screen::connected();
    // Ten shares for 230 dollars are 3,231,500 won.
    let dead = Trigger::DeadCross { short: 2, long: 3 };
    let sale = |trigger| rule("매도", "AAPL", trigger, Side::Sell, 10);
    let rise = rule(
        "매수",
        "AAPL",
        Trigger::PriceAtLeast(dec!(205)),
        Side::Buy,
        10,
    );
    let fixed = |draft: RuleDraft| limited(draft, dec!(230));
    let sales = "가격이나 환율이 오르면 매도 금액이 한도를 넘을 수 있습니다";
    let purchases = "환율이 오르면 매수 금액이 한도를 넘을 수 있습니다";
    for (per_order, has_warning) in [(3_300_000, true), (5_000_000, false)] {
        screen.go_live(per_order, 50_000_000, 50);
        for (draft, text) in [
            (sale(Trigger::PriceAtLeast(dec!(230))), sales),
            (fixed(sale(Trigger::PriceAtLeast(dec!(230)))), sales),
            (bracket("양쪽"), sales),
            (sale(dead), sales),
            (fixed(sale(dead)), sales),
            (rise.clone(), purchases),
            (fixed(rise.clone()), purchases),
            (
                fixed(rule("매수", "AAPL", GOLDEN, Side::Buy, 10)),
                purchases,
            ),
        ] {
            let ticket = screen.check_rule(draft.clone());
            assert_eq!(ticket.blocks, [""; 0], "{draft:?}");
            let told = ticket.warnings.iter().any(|w| w.contains(text));
            assert_eq!(told, has_warning, "{draft:?}: {:?}", ticket.warnings);
        }
    }
}

/// Such an order would be refused, and then nothing stops the loss.
#[test]
fn a_limit_below_what_the_exchange_takes_is_told_before_the_rule_starts() {
    let screen = Screen::connected_at(MORNING);
    screen.go_live(50_000_000, 50_000_000, 50);
    let trigger = Trigger::Bracket {
        stop_loss: dec!(65_000),
        take_profit: dec!(80_000),
    };
    let told = |price: i64| {
        let draft = RuleDraft {
            price: OrderPrice::Limit(price.into()),
            profit_limit: Some(dec!(80_000)),
            ..rule("지키기", "005930", trigger, Side::Sell, 20)
        };
        let ticket = screen.check_rule(draft);
        assert_eq!(ticket.blocks, [""; 0]);
        let text = "손절 주문 가격 48,900원이 오늘 하한가 49,000원보다 낮습니다";
        ticket.warnings.iter().any(|w| w.contains(text))
    };
    assert!(told(48_900) && !told(49_000));
}

/// Sells ten shares of Apple below 180 or above 230 dollars, each at a price of its own.
fn bracket(name: &str) -> RuleDraft {
    let trigger = Trigger::Bracket {
        stop_loss: dec!(180),
        take_profit: dec!(230),
    };
    RuleDraft {
        price: OrderPrice::Limit(dec!(178)),
        profit_limit: Some(dec!(229)),
        ..rule(name, "AAPL", trigger, Side::Sell, 10)
    }
}

#[test]
fn cutting_a_loss_and_taking_a_profit_are_one_rule() {
    let screen = Screen::live();
    let mut draft = bracket("지키기");
    for (price, profit_limit, why) in [
        (OrderPrice::Market, None, "지정가로만 받습니다"),
        (draft.price, None, "익절 주문 가격을 입력해 주세요"),
        (draft.price, Some(dec!(231)), "익절 가격과 같거나 낮아야"),
        (
            draft.price,
            Some(dec!(229.001)),
            "익절 주문 가격: 호가 단위",
        ),
        (
            OrderPrice::Limit(dec!(181)),
            draft.profit_limit,
            "손절 가격과 같거나 낮아야",
        ),
    ] {
        let wrong = RuleDraft {
            price,
            profit_limit,
            ..draft.clone()
        };
        screen.send(Command::CreateRule(wrong));
        screen.hear(why);
    }
    create(&screen, draft.clone());
    let all = sent(&screen, CONDITIONALS);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].body["type"], "OCO");
    assert_eq!(all[0].body["orderType"], "LIMIT");
    // A profit isn't sold off at the price for a loss.
    let leg = |at: &str, price: &str| json!({"orderSide": "SELL", "triggerPrice": at, "orderPrice": price});
    assert_eq!(
        (&all[0].body["first"], &all[0].body["second"]),
        (&leg("230", "229"), &leg("180", "178"))
    );
    // More than there is can't be sold.
    draft.name = "너무 많이".into();
    draft.quantity = dec!(11);
    screen.send(Command::CreateRule(draft));
    screen.hear("보유 수량 10.5주보다 많이 팔 수 없습니다");
    assert_eq!(sent(&screen, CONDITIONALS).len(), 1);
}

/// Until the lists have it, only the rule says what was ordered.
#[test]
fn an_order_of_a_bracket_is_shown_with_its_own_price_at_once() {
    for (leg, price) in [("first", dec!(229)), ("second", dec!(178))] {
        let screen = Screen::live();
        create(&screen, bracket("양쪽"));
        let mut world = screen.server.world();
        world.trouble("GET", "/api/v1/orders/by-rule", Act::HangUp, usize::MAX);
        world.hidden.insert("by-rule".into());
        let body = json!({"symbol": "AAPL", "side": "SELL", "orderType": "LIMIT",
            "price": price.to_string(), "quantity": "10"});
        world.place("by-rule", body);
        world.conditionals[0]["status"] = json!("COMPLETED");
        world.conditionals[0][leg]["triggeredOrderId"] = json!("by-rule");
        drop(world);
        screen.wait("the order", |s| s.order("by-rule").is_some());
        let seen = screen.seen();
        let order = seen.order("by-rule").unwrap();
        assert_eq!(order.price, OrderPrice::Limit(price), "{leg}");
    }
}

/// Both of its orders had the price for the loss. What the broker has is shown as it is.
#[test]
fn a_bracket_of_an_older_version_gets_a_price_for_the_profit_with_its_next_registration() {
    let mut screen = Screen::live();
    let id = create(&screen, bracket("지키기"));
    screen.stop();
    let file = screen.dir.join("rules.json");
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let draft = kept[0]["rule"]["draft"].as_object_mut().unwrap();
    assert!(draft.remove("profit_limit").is_some());
    std::fs::write(&file, kept.to_string()).unwrap();
    for rule in &mut screen.server.world().conditionals {
        rule["first"]["orderPrice"] = json!("178");
    }
    screen.connect();
    let old = screen.wait_rule("지키기", RuleState::Watching).draft;
    assert_eq!(old.profit_price(), OrderPrice::Limit(dec!(178)));
    screen.send(Command::SetRuleActive(id.clone(), false));
    let paused = screen.wait_rule("지키기", RuleState::Paused).draft;
    assert_eq!(paused.profit_price(), OrderPrice::Limit(dec!(230)));
    screen.go_live(50_000_000, 50_000_000, 9);
    screen.send(Command::SetRuleActive(id, true));
    screen.wait_rule("지키기", RuleState::Watching);
    screen.hear("규칙 등록: '지키기'");
    let all = sent(&screen, CONDITIONALS);
    assert_eq!(all[1].body["first"]["orderPrice"], "230");
    assert_eq!(all[1].body["second"]["orderPrice"], "178");
}

#[test]
fn a_cross_is_a_strategy_that_orders_once() {
    let screen = Screen::live();
    create(&screen, cross("골든크로스"));
    let all = sent(&screen, STRATEGIES);
    assert_eq!(all.len(), 1);
    let average = |n: u8| json!({"type": "SMA", "symbol": "AAPL", "period": n});
    let of = |kind: &str| json!({"type": kind, "symbol": "AAPL"});
    let expected = json!({
        "clientStrategyId": all[0].body["clientStrategyId"], "name": "골든크로스",
        "baseMarket": "US", "endDate": "2026-09-10", "confirmHighValueOrder": false,
        "tradingRules": {"rules": [{
            "type": "IF",
            "condition": {"type": "AND", "children": [
                {"type": "CROSS", "direction": "UP", "left": average(2), "right": average(3)},
                // After its order there are more shares.
                {"type": "COMPARE", "op": "GTE", "left": of("POSITION_QUANTITY"),
                    "right": {"type": "CONST", "value": 10}},
                {"type": "COMPARE", "op": "LT", "left": of("POSITION_QUANTITY"),
                    "right": {"type": "CONST", "value": 11}},
                {"type": "COMPARE", "op": "LTE", "left": of("CLOSE_PRICE"),
                    "right": {"type": "CONST", "value": 260}}]},
            "then": [{"type": "ORDER", "side": "BUY", "symbol": "AAPL", "orderType": "MARKET",
                "quantity": {"type": "CONST", "value": 2}}]}]}});
    assert_eq!(all[0].body, expected);
    assert!(!screen.seen().has_told("정규장이 아닐 때"));
}

/// The broker looks at each of them once on every trading day, and nobody deletes one after its
/// order.
#[test]
fn daily_rules_order_once_while_the_app_is_off() {
    let screen = Screen::live();
    let (period, symbol) = (14, "005930");
    let low = Trigger::RsiAtMost {
        period,
        value: dec!(30),
    };
    let high = Trigger::RsiAtLeast {
        period,
        value: dec!(70),
    };
    create(&screen, rule("저점", symbol, low, Side::Buy, 10));
    create(&screen, rule("고점", symbol, high, Side::Sell, 10));
    let bodies = sent(&screen, STRATEGIES);
    let (mut held, mut orders) = (dec!(20), [0, 0]);
    for strength in [45, 29, 28, 41, 71, 74, 73, 52, 29, 27, 71, 26] {
        for (order, body) in orders.iter_mut().zip(&bodies) {
            let moment = Moment {
                price: dec!(70_000),
                held,
                strength: strength.into(),
                is_crossed: false,
            };
            if let Some(count) = moment.order(&body.body) {
                held += count;
                *order += 1;
            }
        }
    }
    // The other one waits, as the number of shares isn't the one of its start any more.
    assert_eq!((orders, held), ([1, 0], dec!(30)));
}

/// Otherwise a rule that buys would do so until there are as many again.
#[test]
fn a_daily_rule_doesnt_order_after_the_shares_were_sold_elsewhere() {
    let screen = Screen::live();
    let low = Trigger::RsiAtMost {
        period: 14,
        value: dec!(30),
    };
    create(&screen, rule("저점 매수", "005930", low, Side::Buy, 10));
    let body = sent(&screen, STRATEGIES).remove(0).body;
    let due = Moment {
        price: dec!(70_000),
        held: dec!(20),
        strength: dec!(25),
        is_crossed: false,
    };
    assert_eq!(due.order(&body), Some(dec!(10)));
    for held in [0, 10, 19, 21, 30].map(Decimal::from) {
        assert_eq!(Moment { held, ..due }.order(&body), None, "with {held}");
    }
    screen.server.world().holdings.remove("005930");
    screen.hear("규칙이 멈춤: '저점 매수': 이 종목의 보유 수량이 20주에서 0주로 바뀌어");
    screen.wait_rule("저점 매수", RuleState::Paused);
    assert_eq!(deleted(&screen, STRATEGIES), 1);
}

/// Whether the broker counts parts of a share isn't known, so both have to come to the same.
#[test]
fn parts_of_a_share_dont_matter_to_a_daily_rule() {
    let screen = Screen::live();
    create(&screen, cross("골든크로스"));
    let body = sent(&screen, STRATEGIES).remove(0).body;
    for (held, is_due) in [
        (dec!(10.5), true),
        (dec!(10), true),
        (dec!(12.5), false),
        (dec!(12), false),
        (dec!(8.5), false),
        (dec!(8), false),
    ] {
        let order = Moment { held, ..DUE }.order(&body);
        assert_eq!(order.is_some(), is_due, "with {held}");
    }
}

/// A rule of an older version, as it is found at the next start.
fn age(screen: &mut Screen, name: &str) {
    screen.stop();
    let file = screen.dir.join("rules.json");
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for rule in kept.as_array_mut().unwrap() {
        if rule["rule"]["draft"]["name"] == name {
            rule.as_object_mut().unwrap().remove("guard");
        }
    }
    std::fs::write(&file, kept.to_string()).unwrap();
}

#[test]
fn a_daily_rule_of_an_older_version_that_could_order_again_is_taken_back() {
    let mut screen = Screen::live();
    create(&screen, cross("옛 규칙"));
    create(&screen, rule("새 규칙", "NVDA", GOLDEN, Side::Buy, 1));
    age(&mut screen, "옛 규칙");
    for strategy in &mut screen.server.world().strategies {
        if strategy["name"] == "옛 규칙" {
            let condition = &mut strategy["tradingRules"]["rules"][0]["condition"];
            let cross = condition["children"][0].take();
            let guard = json!({"type": "COMPARE", "op": "LTE",
                "left": {"type": "POSITION_QUANTITY", "symbol": "AAPL"},
                "right": {"type": "CONST", "value": 10.5}});
            condition["children"] = json!([cross, guard]);
        }
    }
    screen.connect();
    screen.hear("규칙이 멈춤: '옛 규칙': 토스증권에 등록된 조건으로는 여러 번 주문할 수 있어");
    screen.wait_rule("옛 규칙", RuleState::Paused);
    screen.wait_rule("새 규칙", RuleState::Watching);
    assert_eq!(deleted(&screen, STRATEGIES), 1);
    // The next registration is right.
    screen.go_live(50_000_000, 50_000_000, 9);
    let id = screen.seen().rule("옛 규칙").unwrap().id.clone();
    screen.send(Command::SetRuleActive(id, true));
    screen.hear("규칙 등록: '옛 규칙'");
    let body = sent(&screen, STRATEGIES).remove(2).body;
    assert_eq!(DUE.order(&body), Some(dec!(2)));
    let fewer = Moment {
        held: dec!(8.5),
        ..DUE
    };
    assert_eq!(fewer.order(&body), None);
}

/// The broker still knows what its strategies check.
#[test]
fn a_daily_rule_whose_file_was_lost_still_follows_the_shares() {
    let mut screen = Screen::live();
    create(&screen, cross("기억"));
    screen.stop();
    for file in ["rules.json", "rules.json.bak"] {
        let _ = std::fs::remove_file(screen.dir.join(file));
    }
    screen.connect();
    screen.wait_rule("기억", RuleState::Watching);
    std::thread::sleep(Duration::from_millis(1_500));
    screen.wait_rule("기억", RuleState::Watching);
    let fewer = (dec!(8.5), dec!(150));
    screen.server.world().holdings.insert("AAPL".into(), fewer);
    screen.hear("규칙이 멈춤: '기억': 이 종목의 보유 수량이 10주에서 8.5주로 바뀌어");
    screen.wait_rule("기억", RuleState::Paused);
}

#[test]
fn what_keeps_a_daily_rule_from_its_order_is_told_before_it_starts() {
    let screen = Screen::live();
    let has = |draft: RuleDraft, text: &str| {
        let ticket = screen.check_rule(draft);
        assert_eq!(ticket.blocks, [""; 0]);
        ticket.warnings.iter().any(|w| w.contains(text))
    };
    let shares = "보유 수량이 지금(10.5주)과 달라지면 이 규칙은 주문하지 않습니다";
    let others = "같은 종목의 다른 지표 규칙 1개가 멈춥니다";
    let again = "앱이 꺼져 있으면, 주문이 체결되지 않거나 보유 수량이 다시 지금과 같아졌을 때 또 \
                 주문할 수 있습니다";
    assert!(has(cross("하나"), shares));
    assert!(!has(cross("하나"), others));
    assert!(has(cross("하나"), again));
    assert!(has(limited(cross("하나"), dec!(199)), again));
    for text in [shares, again] {
        assert!(!has(dip("가격", dec!(190)), text));
    }
    create(&screen, cross("하나"));
    assert!(has(cross("둘"), others));
    assert!(has(dip("가격", dec!(190)), others));
    let elsewhere = rule("엔비디아", "NVDA", GOLDEN, Side::Buy, 1);
    assert!(!has(elsewhere, others));
}

/// The signal of a daily rule may come weeks later and at another price.
#[test]
fn a_daily_rule_buys_at_the_market_price_within_the_limits() {
    let screen = Screen::connected_at(MORNING);
    screen.go_live(1_000_000, 1_000_000, 9);
    let draft = rule("골든", "005930", GOLDEN, Side::Buy, 14);
    let ticket = screen.check_rule(draft.clone());
    let text = "실행할 때 현재가가 70,700원 이하일 때만 주문합니다. 금액은 최대 약 989,800원입니다";
    assert!(
        ticket.warnings.iter().any(|w| w.contains(text)),
        "{ticket:?}"
    );
    create(&screen, draft);
    assert!(
        screen
            .seen()
            .has_told("현재가가 70,700원보다 높으면 주문하지 않습니다")
    );
    assert!(has_history(&screen, "골든", "현재가가 70,700원보다 높으면"));
    let body = sent(&screen, STRATEGIES).remove(0).body;
    let now = Moment {
        price: dec!(70_700),
        held: dec!(20),
        ..DUE
    };
    assert_eq!(now.order(&body), Some(dec!(14)));
    for price in [70_800, 95_000].map(Decimal::from) {
        assert_eq!(Moment { price, ..now }.order(&body), None, "at {price}");
    }
    // All of it is kept free, not only what it would cost now.
    let ticket = screen.check(buy("005930", dec!(70_000), 1));
    assert!(
        ticket.blocks[0].contains("켜 둔 규칙 몫 약 999,698원"),
        "{ticket:?}"
    );
}

#[test]
fn a_daily_rule_doesnt_buy_far_above_the_price_of_its_start() {
    let screen = Screen::live();
    create(&screen, cross("골든크로스"));
    let body = sent(&screen, STRATEGIES).remove(0).body;
    let at = |price| Moment { price, ..DUE }.order(&body);
    assert_eq!(at(dec!(260)), Some(dec!(2)));
    assert_eq!(at(dec!(260.01)), None);
    // A limit is enough by itself, and a sale isn't held back by a good price.
    let dead = Trigger::DeadCross { short: 2, long: 3 };
    let limited = RuleDraft {
        price: OrderPrice::Limit(dec!(201)),
        ..rule("지정가", "NVDA", GOLDEN, Side::Buy, 1)
    };
    create(&screen, limited);
    create(&screen, rule("매도", "005930", dead, Side::Sell, 5));
    let all = sent(&screen, STRATEGIES);
    for (body, held) in [(&all[1].body, dec!(0)), (&all[2].body, dec!(20))] {
        let price = dec!(900_000);
        assert!(Moment { price, held, ..DUE }.order(body).is_some());
    }
}

/// What was confirmed is what the broker gets, also if something has moved in between.
#[test]
fn a_daily_rule_starts_with_what_its_confirmation_has_named() {
    let screen = Screen::live();
    let ticket = screen.check_rule(cross("상한"));
    assert!(ticket.warnings.iter().any(|w| w.contains("$260.00 이하")));
    // The answer to another question may come after the one that the user sees.
    screen.check_rule(cross("수량"));
    let higher = ("AAPL".to_owned(), dec!(210));
    screen.server.world().prices.extend([higher]);
    screen.wait("the new price", |s| {
        s.store.quotes[&symbol("AAPL")].price == dec!(210)
    });
    create(&screen, cross("상한"));
    assert!(has_history(&screen, "상한", "현재가가 $260.00보다 높으면"));
    let body = sent(&screen, STRATEGIES).remove(0).body;
    let at = |price| Moment { price, ..DUE }.order(&body).is_some();
    assert!(at(dec!(260)) && !at(dec!(260.01)));
    // Another number of shares isn't what was confirmed.
    screen.check_rule(cross("수량"));
    let more = (dec!(11.5), dec!(150));
    screen.server.world().holdings.insert("AAPL".into(), more);
    screen.send(Command::CreateRule(cross("수량")));
    screen.hear("규칙을 만들지 않음: 확인하는 사이에 보유 수량이 10.5주에서 11.5주로 바뀌었습니다");
    assert_eq!(sent(&screen, STRATEGIES).len(), 1);
    screen.check_rule(cross("수량"));
    create(&screen, cross("수량"));
}

#[test]
fn rules_that_are_larger_than_new_limits_are_named() {
    let screen = Screen::connected();
    screen.go_live(600_000, 1_000_000, 9);
    create(&screen, dip("큰 규칙", dec!(190)));
    create(
        &screen,
        rule(
            "작은 규칙",
            "PENY",
            Trigger::PriceAtMost(dec!(0.4)),
            Side::Buy,
            1,
        ),
    );
    let set = |per_order: i64, per_day: i64, orders_per_day| {
        screen.send(Command::SetLimits(Limits {
            per_order: per_order.into(),
            per_day: per_day.into(),
            orders_per_day,
        }));
    };
    const TITLE: &str = "켜 둔 규칙에는 새 한도가 적용되지 않음";
    let count = || {
        let told = screen.seen().messages();
        told.iter().filter(|m| m.starts_with(TITLE)).count()
    };
    // Higher ones, and lower ones that everything fits into.
    set(700_000, 1_000_000, 9);
    set(570_000, 600_000, 2);
    screen.rest();
    assert_eq!(count(), 0);
    set(100_000, 600_000, 2);
    screen.hear("'큰 규칙'(약 560,595원)은 1회 한도보다 많이 주문할 수 있습니다");
    assert!(!screen.seen().has_told("작은 규칙'(약"));
    set(570_000, 500_000, 2);
    screen.hear("켜 둔 규칙이 모두 주문하면 약 561,186원으로 하루 매수 한도를 넘습니다");
    set(570_000, 600_000, 1);
    screen.hear("켜 둔 규칙 2개가 모두 주문하면 하루 주문 횟수를 넘습니다");
    assert_eq!(count(), 3);
    screen.wait_rule("큰 규칙", RuleState::Watching);
}

#[test]
fn what_rules_may_buy_is_kept_free_in_the_limits() {
    let screen = Screen::connected();
    // Two shares at 190 dollars and one percent more are 539,239 won, and at the limit that they
    // get 560,595.
    screen.go_live(600_000, 1_000_000, 3);
    create(&screen, dip("하나", dec!(190)));
    screen.send(Command::CreateRule(dip("둘", dec!(190))));
    screen.hear("규칙을 만들지 않음: 하루 매수 한도 1,000,000원을 넘습니다");
    assert!(
        screen
            .seen()
            .has_told("이 주문 약 539,239원, 켜 둔 규칙 몫 약 560,595원입니다")
    );
    let ticket = screen.check(buy("NVDA", dec!(120), 3));
    assert!(
        ticket.blocks[0].contains("켜 둔 규칙 몫 약 560,595원"),
        "{ticket:?}"
    );
    // One more order of each kind fits into the number for a day.
    create(
        &screen,
        rule(
            "셋",
            "AAPL",
            Trigger::PriceAtLeast(dec!(250)),
            Side::Sell,
            1,
        ),
    );
    screen.order(buy("NVDA", dec!(150), 1));
    screen.hear("주문 접수");
    let ticket = screen.check(sell("005930", dec!(70_000), 1));
    assert!(
        ticket
            .blocks
            .iter()
            .any(|b| b.contains("하루 주문 횟수 3회")),
        "{ticket:?}"
    );
    // Without the rule there is room again.
    let id = screen.seen().rule("셋").unwrap().id.clone();
    screen.send(Command::DeleteRule(id));
    screen.wait("one rule less", |s| s.rule("셋").is_none());
    let ticket = screen.check(buy("NVDA", dec!(150), 1));
    assert_eq!(ticket.blocks, [""; 0]);
    assert_eq!(sent(&screen, CONDITIONALS).len(), 2);
}

#[test]
fn rules_that_are_too_large_arent_made() {
    let screen = Screen::connected();
    screen.go_live(500_000_000, 500_000_000, 9);
    let draft = rule(
        "크게",
        "AAPL",
        Trigger::PriceAtMost(dec!(190)),
        Side::Buy,
        400,
    );
    screen.send(Command::CreateRule(draft));
    screen.hear("1억 원 이상을 거래하는 규칙은 만들 수 없습니다");
    screen.go_live(100_000, 500_000_000, 9);
    screen.send(Command::CreateRule(dip("작은 한도", dec!(190))));
    screen.hear("규칙을 만들지 않음: 1회 한도 100,000원을 넘습니다");
    assert!(screen.server.world().conditionals.is_empty());
    assert!(screen.seen().store.rules.is_empty());
}

#[test]
fn a_refused_registration_leaves_nothing_behind() {
    let mut screen = Screen::live();
    let why = refusal("insufficient-buying-power");
    screen
        .server
        .world()
        .trouble("POST", CONDITIONALS, Act::Say(422, why), 1);
    screen.send(Command::CreateRule(dip("거부", dec!(190))));
    screen.hear("규칙을 등록하지 못함: '거부'");
    screen.wait("no rule", |s| s.store.rules.is_empty());
    assert_eq!(sent(&screen, CONDITIONALS).len(), 1);
    screen.stop();
    screen.connect();
    screen.rest();
    assert!(screen.seen().store.rules.is_empty());
}

#[test]
fn a_rule_that_cant_be_written_down_isnt_registered() {
    let screen = Screen::live();
    std::fs::create_dir_all(screen.dir.join("orders.json.new")).unwrap();
    screen.send(Command::CreateRule(dip("기록 없음", dec!(190))));
    screen.hear("규칙을 만들지 않음: 주문 기록을 저장하지 못해 보내지 않았습니다");
    screen.rest();
    assert!(sent(&screen, CONDITIONALS).is_empty());
    assert!(screen.seen().store.rules.is_empty());
}

#[test]
fn a_message_comes_after_what_it_speaks_of() {
    let screen = Screen::live();
    create(&screen, dip("순서", dec!(190)));
    screen.order(buy("NVDA", dec!(140), 1));
    screen.hear("주문 접수");
    let id = screen.server.world().orders[0].id.clone();
    let seen = screen.seen();
    let place = |is_it: &dyn Fn(&Event) -> bool| seen.log.iter().position(is_it).unwrap();
    let told = |text: &str| place(&|e| matches!(e, Event::Message { title, .. } if title == text));
    let is_there =
        |e: &Event| matches!(e, Event::Rules(all) if all.iter().any(|r| r.is_registered));
    assert!(place(&is_there) < told("규칙 등록"));
    let is_there = |e: &Event| matches!(e, Event::Orders(all) if all.iter().any(|o| o.id == id));
    assert!(place(&is_there) < told("주문 접수"));
}

#[test]
fn a_lost_answer_doesnt_make_two_rules() {
    for (draft, path) in [
        (dip("하나", dec!(190)), CONDITIONALS),
        (cross("하나"), STRATEGIES),
    ] {
        let screen = Screen::live();
        screen
            .server
            .world()
            .trouble("POST", path, Act::DoAndHangUp, 2);
        create(&screen, draft);
        let all = sent(&screen, path);
        assert_eq!(all.len(), 3);
        assert!(all.iter().all(|s| s.body == all[0].body));
        let world = screen.server.world();
        assert_eq!(world.conditionals.len() + world.strategies.len(), 1);
    }
}

#[test]
fn a_rule_without_an_answer_is_found_in_the_list() {
    for (draft, path) in [
        (dip("어디", dec!(190)), CONDITIONALS),
        (cross("어디"), STRATEGIES),
    ] {
        let screen = Screen::live();
        let times = 1 + screen.pace.resend.len();
        screen
            .server
            .world()
            .trouble("POST", path, Act::DoAndHangUp, times);
        // The list can't be read at first.
        let blocked = Act::Page(502);
        screen
            .server
            .world()
            .trouble("GET", path, blocked, usize::MAX);
        screen.send(Command::CreateRule(draft));
        screen.hear("다시 만들지 말고");
        let id = screen.wait_rule("어디", RuleState::Watching).id;
        // As long as nobody knows, it can't be taken back either.
        screen.send(Command::SetRuleActive(id.clone(), false));
        screen.hear("규칙을 바꾸지 않음: 등록되었는지 아직 확인하지 못한");
        // And no second one in its place.
        screen.send(Command::CreateRule(dip("또", dec!(180))));
        screen.hear("규칙을 만들지 않음: 이 종목에 등록 여부를 확인하지 못한 규칙이 있습니다");
        screen.server.world().calm();
        screen.hear("규칙 확인: '어디': 등록된 것을 확인했습니다");
        assert_eq!(sent(&screen, path).len(), times);
        screen.rest();
        assert_eq!(screen.seen().store.rules.len(), 1);
        screen.send(Command::DeleteRule(id));
        screen.wait("no rule", |s| s.store.rules.is_empty());
        assert_eq!(deleted(&screen, path), 1);
    }
}

/// The same request is repeated for minutes before its answer counts as lost.
#[test]
fn no_second_rule_is_made_for_a_stock_while_the_first_has_no_answer_yet() {
    let screen = Screen::live();
    let gate = Arc::new(AtomicBool::new(false));
    let late = Act::Late(gate.clone());
    screen.server.world().trouble("POST", CONDITIONALS, late, 1);
    screen.send(Command::CreateRule(dip("하나", dec!(190))));
    screen
        .server
        .wait("the rule", |w| w.conditionals.len() == 1);
    let why = |draft| screen.check_rule(draft).blocks.join(" ");
    assert!(why(dip("둘", dec!(180))).contains("등록 여부를 확인하지 못한 규칙"));
    let other = Trigger::PriceAtMost(dec!(140));
    assert_eq!(why(rule("셋", "NVDA", other, Side::Buy, 1)), "");
    gate.store(true, Ordering::Relaxed);
    screen.hear("규칙 등록: '하나'");
    assert_eq!(why(dip("둘", dec!(180))), "");
}

/// A strategy whose registration got no answer and whose rules look different from those that
/// were sent: an IF in an IF instead of an AND.
fn lost_and_odd(name: &str, change: impl Fn(&mut Value)) -> Screen {
    let screen = Screen::live();
    let times = 1 + screen.pace.resend.len();
    let mut world = screen.server.world();
    world.trouble("POST", STRATEGIES, Act::DoAndHangUp, times);
    drop(world);
    screen.send(Command::CreateRule(cross(name)));
    screen
        .server
        .wait("the strategy", |w| w.strategies.len() == 1);
    let mut world = screen.server.world();
    let rule = world.strategies[0]["tradingRules"]["rules"][0].clone();
    let checks = &rule["condition"]["children"];
    let inner = json!({"type": "IF", "condition": checks[0], "then": rule["then"]});
    world.strategies[0]["tradingRules"] =
        json!({"rules": [{"type": "IF", "condition": checks[1], "then": [inner]}]});
    change(&mut world.strategies[0]);
    drop(world);
    screen.hear("규칙 등록을 확인하지 못함");
    screen
}

#[test]
fn a_lost_strategy_is_found_by_its_name_if_its_rules_cant_be_read() {
    let screen = lost_and_odd("유실", |_| {});
    screen.hear("규칙 확인: '유실': 이름과 등록 시각이 같은 전략이 토스증권에 있어");
    let rule = screen.seen().rule("유실").cloned().unwrap();
    assert!(rule.is_registered && rule.state == RuleState::Watching);
    for _ in 0..3 {
        screen.rest();
    }
    assert!(!screen.seen().has_told("등록되지 않은 것을 확인했습니다"));
    // So it can be taken back.
    screen.send(Command::StopAll);
    screen.wait_rule("유실", RuleState::Paused);
    assert_eq!(screen.server.world().strategies[0]["status"], "DELETED");
}

#[test]
fn a_strategy_with_another_name_isnt_taken_for_a_lost_one() {
    let screen = lost_and_odd("유실", |strategy| strategy["name"] = json!("다른 것"));
    // But nobody can say that it isn't the one.
    screen.hear(
        "규칙을 등록하지 못함: '유실': 토스증권에 내용이 같은 규칙이 없습니다. 비슷한 시각에 \
         등록된 다른 규칙이 있으니, 다시 만들기 전에 토스증권 앱에서 확인해 주세요",
    );
    assert!(!screen.seen().has_told("등록되지 않은 것을 확인했습니다"));
    assert_eq!(screen.server.world().strategies[0]["status"], "ACTIVE");
}

/// A rule whose registration got no answer and that is a little different at the broker.
fn lost_and_changed(draft: RuleDraft, change: impl Fn(&mut World)) -> Screen {
    let screen = Screen::live();
    let times = 1 + screen.pace.resend.len();
    let path = match draft.trigger.is_daily() {
        true => STRATEGIES,
        false => CONDITIONALS,
    };
    let mut world = screen.server.world();
    world.trouble("POST", path, Act::DoAndHangUp, times);
    world.trouble("GET", path, Act::Page(502), usize::MAX);
    drop(world);
    screen.send(Command::CreateRule(draft));
    screen.hear("규칙 등록을 확인하지 못함");
    let mut world = screen.server.world();
    change(&mut world);
    world.calm();
    drop(world);
    screen
}

#[test]
fn a_lost_rule_that_comes_back_a_little_different_has_to_be_checked() {
    let day = json!("2026-09-09");
    for draft in [dip("달라짐", dec!(190)), cross("달라짐")] {
        let screen = lost_and_changed(draft.clone(), |world| {
            for rule in &mut world.conditionals {
                rule["expireDate"] = day.clone();
                rule["first"]["triggerPrice"] = json!("189.5");
            }
            for rule in &mut world.strategies {
                rule["endDate"] = day.clone();
            }
        });
        screen.hear("규칙 확인: '달라짐': 종목과 방향, 수량, 등록 시각이 같은");
        screen.hear("나머지는 요청한 것과 달라 등록된 대로 표시하니 토스증권 앱에서 확인해 주세요");
        // It is shown as it is there, not as it was wanted.
        let rule = screen.wait_rule("달라짐", RuleState::Watching);
        let (trigger, price) = match draft.trigger {
            Trigger::PriceAtMost(_) => {
                let limit = OrderPrice::Limit(dec!(199.5));
                (Trigger::PriceAtMost(dec!(189.5)), limit)
            }
            other => (other, OrderPrice::Market),
        };
        let until = "2026-09-09".parse().unwrap();
        let there = RuleDraft {
            trigger,
            price,
            until,
            ..draft
        };
        assert!(rule.is_registered, "{rule:?}");
        assert_eq!(rule.draft, there);
        assert!(has_history(
            &screen,
            "달라짐",
            "토스증권 앱에서 확인해 주세요"
        ));
        assert!(!screen.seen().has_told("등록되지 않은 것을 확인"));
        // And it goes with everything else.
        screen.send(Command::StopAll);
        screen.wait_rule("달라짐", RuleState::Paused);
        let world = screen.server.world();
        let is_over = |s: &Value| s["status"] == "DELETED";
        assert!(world.conditionals.is_empty() && world.strategies.iter().all(is_over));
    }
}

#[test]
fn a_lost_rule_isnt_declared_missing_beside_another_one_for_its_stock() {
    let screen = lost_and_changed(dip("어느 것", dec!(190)), |world| {
        world.conditionals[0]["quantity"] = json!("1");
    });
    screen.hear("규칙을 등록하지 못함: '어느 것': 토스증권에 내용이 같은 규칙이 없습니다");
    assert!(!screen.seen().has_told("등록되지 않은 것을 확인"));
    assert_eq!(screen.server.world().conditionals.len(), 1);
}

#[test]
fn the_same_rule_made_elsewhere_after_a_stop_stays() {
    for (draft, path) in [
        (dip("둘", dec!(190)), CONDITIONALS),
        (cross("둘"), STRATEGIES),
    ] {
        let screen = Screen::live();
        let times = 1 + screen.pace.resend.len();
        let mut world = screen.server.world();
        world.trouble("POST", path, Act::HangUp, times);
        world.trouble("GET", path, Act::Page(502), usize::MAX);
        drop(world);
        screen.send(Command::CreateRule(draft));
        screen.hear("규칙 등록을 확인하지 못함");
        screen.send(Command::StopAll);
        screen.hear("규칙 '둘'은(는) 등록된 것으로 확인되면 바로 해제합니다");
        // The user wants it after all, but makes it in another app.
        let body = sent(&screen, path)[0].body.clone();
        let mut world = screen.server.world();
        let later = world.now() + chrono::Duration::seconds(45);
        match path {
            CONDITIONALS => world.conditionals.push(twin("by-hand", later)),
            _ => world
                .strategies
                .push(json!({"strategyId": "by-hand", "status": "ACTIVE",
                "name": body["name"], "baseMarket": body["baseMarket"],
                "endDate": body["endDate"], "tradingRules": body["tradingRules"],
                "createdAt": later.to_rfc3339()})),
        }
        world.calm();
        drop(world);
        screen.hear(
            "규칙을 등록하지 못함: '둘': 토스증권에 등록되지 않은 것을 확인했습니다. 내용이 같은 \
             규칙이 그 뒤에 다른 곳에서 등록되어 그대로 두었습니다",
        );
        screen.rest();
        assert_eq!(deleted(&screen, path), 0);
    }
}

#[test]
fn the_first_of_several_equal_rules_is_the_lost_one() {
    let screen = Screen::live();
    let times = 1 + screen.pace.resend.len();
    let mut world = screen.server.world();
    world.trouble("POST", CONDITIONALS, Act::DoAndHangUp, times);
    let later = world.now() + chrono::Duration::seconds(20);
    world.conditionals.push(twin("again", later));
    drop(world);
    screen.send(Command::CreateRule(dip("첫째", dec!(190))));
    screen.hear(
        "같은 규칙이 여러 건 있음: '첫째': 등록된 것을 확인했습니다. 그런데 내용이 같은 규칙이 \
         모두 2건입니다",
    );
    let id = screen.wait_rule("첫째", RuleState::Watching).id;
    screen.send(Command::SetRuleActive(id, false));
    screen.wait_rule("첫째", RuleState::Paused);
    let world = screen.server.world();
    let left = world.conditionals.iter().map(|c| &c["conditionalOrderId"]);
    assert!(left.eq([&json!("again")]), "{:?}", world.conditionals);
}

#[test]
fn a_rule_that_surely_never_arrived_is_given_up() {
    let screen = Screen::live();
    let times = 1 + screen.pace.resend.len();
    // The same from an hour ago is another one, and so is one that has arrived.
    create(&screen, dip("도착", dec!(190)));
    let mut world = screen.server.world();
    world.trouble("POST", CONDITIONALS, Act::HangUp, times);
    let earlier = world.now() - chrono::Duration::hours(1);
    world.conditionals.push(twin("earlier", earlier));
    drop(world);
    screen.send(Command::CreateRule(dip("유실", dec!(190))));
    screen.hear("규칙 등록을 확인하지 못함");
    // Until then it takes its part of the limits.
    screen.wait_rule("유실", RuleState::Watching);
    screen.hear("규칙을 등록하지 못함: '유실': 토스증권에 등록되지 않은 것을 확인했습니다");
    screen.wait("only the other rules", |s| {
        s.rule("유실").is_none() && s.store.rules.len() == 2
    });
    assert_eq!(sent(&screen, CONDITIONALS).len(), 1 + times);
}

#[test]
fn a_new_rule_may_be_missing_in_a_list_for_a_moment() {
    let mut screen = Screen::off();
    // So that the moment is longer than this test.
    screen.pace.second = Duration::from_secs(1);
    screen.connect();
    screen.go_live(50_000_000, 50_000_000, 9);
    create(&screen, dip("새것", dec!(190)));
    let mut world = screen.server.world();
    let id = world.conditionals[0]["conditionalOrderId"].clone();
    let id = id.as_str().unwrap().to_owned();
    let page = format!("{CONDITIONALS}/{id}");
    let before = world.calls("GET", &page).len();
    let unknown = refusal("conditional-order-not-found");
    world.trouble("GET", &page, Act::Say(404, unknown), 1);
    world.hidden.insert(id);
    drop(world);
    screen.send(Command::Refresh);
    screen
        .server
        .wait("its page", |w| w.calls("GET", &page).len() > before);
    screen.rest();
    screen.wait_rule("새것", RuleState::Watching);
    assert!(!has_history(&screen, "새것", "삭제되어"));
}

#[test]
fn a_rule_that_the_lists_dont_have_yet_goes_on() {
    for (draft, key) in [
        (dip("느린 목록", dec!(190)), "conditionalOrderId"),
        (cross("느린 목록"), "strategyId"),
    ] {
        let screen = Screen::live();
        create(&screen, draft);
        let mut world = screen.server.world();
        let mut all = world.conditionals.iter().chain(&world.strategies);
        let id = all.next().unwrap()[key].as_str().unwrap().to_owned();
        world.hidden.insert(id);
        drop(world);
        // Long after it should be there.
        for _ in 0..8 {
            screen.rest();
        }
        screen.wait_rule("느린 목록", RuleState::Watching);
        assert!(!has_history(&screen, "느린 목록", "삭제되어"));
        // And its end isn't missed.
        let mut world = screen.server.world();
        world.conditionals.clear();
        for strategy in &mut world.strategies {
            strategy["status"] = json!("DELETED");
        }
        drop(world);
        screen.hear("규칙이 멈춤: '느린 목록': 토스증권에서 삭제되어 멈췄습니다");
        screen.wait_rule("느린 목록", RuleState::Paused);
    }
}

#[test]
fn a_paused_rule_isnt_at_the_broker_any_more() {
    let mut screen = Screen::live();
    let id = create(&screen, dip("잠시", dec!(190)));
    screen.send(Command::SetRuleActive(id.clone(), false));
    let rule = screen.wait_rule("잠시", RuleState::Paused);
    assert!(!rule.is_registered);
    assert!(screen.server.world().conditionals.is_empty());
    assert!(has_history(&screen, "잠시", "등록을 해제해 멈췄습니다"));
    // It stays, and doesn't take any of the limits.
    screen.stop();
    screen.connect();
    screen.wait_rule("잠시", RuleState::Paused);
    // Only in live mode it can go on.
    screen.send(Command::SetRuleActive(id.clone(), true));
    screen.hear("실거래 규칙은 실거래 모드에서만 다시 켤 수 있습니다");
    screen.go_live(50_000_000, 50_000_000, 9);
    screen.send(Command::SetRuleActive(id.clone(), true));
    let rule = screen.wait_rule("잠시", RuleState::Watching);
    assert_eq!(rule.id, id);
    screen
        .server
        .wait("the rule", |w| w.conditionals.len() == 1);
    let keys: Vec<Value> = sent(&screen, CONDITIONALS)
        .iter()
        .map(|s| s.body["clientOrderId"].clone())
        .collect();
    assert_eq!(keys.len(), 2);
    assert_ne!(keys[0], keys[1]);
    screen.hear("규칙 등록: '잠시'");
    screen.send(Command::DeleteRule(id));
    screen.wait("no rule", |s| s.store.rules.is_empty());
    assert!(screen.server.world().conditionals.is_empty());
}

#[test]
fn a_paused_rule_that_cant_go_on_is_kept() {
    let screen = Screen::live();
    let id = create(&screen, dip("다시", dec!(190)));
    screen.send(Command::SetRuleActive(id.clone(), false));
    screen.wait_rule("다시", RuleState::Paused);
    let why = refusal("insufficient-buying-power");
    screen
        .server
        .world()
        .trouble("POST", CONDITIONALS, Act::Say(422, why), 1);
    screen.send(Command::SetRuleActive(id.clone(), true));
    screen.hear("규칙을 등록하지 못함: '다시'");
    assert_eq!(screen.wait_rule("다시", RuleState::Paused).id, id);
    // The next time it works.
    screen.send(Command::SetRuleActive(id, true));
    screen
        .server
        .wait("the rule", |w| w.conditionals.len() == 1);
    screen.wait_rule("다시", RuleState::Watching);
}

#[test]
fn a_rule_that_the_broker_has_paused_is_registered_anew() {
    let screen = Screen::live();
    let id = create(&screen, dip("정지", dec!(190)));
    screen.server.world().conditionals[0]["status"] = json!("PAUSED");
    screen.hear("규칙이 멈춤: '정지': 토스증권에서 일시 정지되었습니다");
    screen.wait_rule("정지", RuleState::Paused);
    screen.send(Command::SetRuleActive(id, true));
    screen.wait_rule("정지", RuleState::Watching);
    screen.server.wait("a new one", |w| {
        w.conditionals.len() == 1 && w.conditionals[0]["status"] == "WATCHING"
    });
    // The old one went first, as two of them would order twice.
    let world = screen.server.world();
    let all = world.seen.iter().filter(|s| s.method != "GET");
    let all: Vec<&str> = all
        .filter(|s| s.path.starts_with(CONDITIONALS))
        .map(|s| s.method.as_str())
        .collect();
    assert_eq!(all, ["POST", "DELETE", "POST"]);
}

#[test]
fn a_rule_that_was_deleted_elsewhere_is_paused() {
    let screen = Screen::live();
    create(&screen, dip("조건", dec!(190)));
    create(&screen, cross("전략"));
    let mut world = screen.server.world();
    world.conditionals.clear();
    world.strategies[0]["status"] = json!("DELETED");
    drop(world);
    for name in ["조건", "전략"] {
        screen.wait_rule(name, RuleState::Paused);
        assert!(has_history(&screen, name, "토스증권에서 삭제되어"));
        screen.hear(&format!("규칙이 멈춤: '{name}': 토스증권에서 삭제되어"));
    }
}

#[test]
fn one_rule_that_cant_be_read_doesnt_hide_the_others() {
    let broken = || Act::Say(500, refusal("internal-error"));
    let screen = Screen::live();
    create(&screen, dip("막힌 것", dec!(185)));
    create(&screen, dip("다른 것", dec!(190)));
    let mut world = screen.server.world();
    let gone = world.conditionals.remove(0);
    let id = gone["conditionalOrderId"].as_str().unwrap();
    let page = format!("{CONDITIONALS}/{id}");
    world.trouble("GET", &page, broken(), usize::MAX);
    world.place("by-rule", two_at_most());
    world.conditionals[0]["status"] = json!("COMPLETED");
    world.conditionals[0]["first"]["triggeredOrderId"] = json!("by-rule");
    drop(world);
    screen.wait_rule("다른 것", RuleState::Done);
    // Nothing is known of this one.
    screen.wait_rule("막힌 것", RuleState::Watching);
    screen.server.world().calm();
    screen.hear("규칙이 멈춤: '막힌 것'");

    let screen = Screen::live();
    create(&screen, cross("막힌 것"));
    create(&screen, cross("다른 것"));
    let mut world = screen.server.world();
    let id = |v: &Value| v["strategyId"].as_str().unwrap().to_owned();
    let (first, second) = (id(&world.strategies[0]), id(&world.strategies[1]));
    let runs = format!("{STRATEGIES}/{first}/runs");
    world.trouble("GET", &runs, broken(), usize::MAX);
    world.place("by-rule", two_apples());
    let run = json!({"runDate": "2026-07-02", "status": "TRIGGERED", "reason": null,
        "orders": [{"orderId": "by-rule", "symbol": "AAPL", "orderSide": "BUY",
            "status": "ORDERED", "reason": null}]});
    world.runs.insert(second, vec![run]);
    drop(world);
    screen.wait_rule("다른 것", RuleState::Done);
}

/// It may have ordered on its last day.
#[test]
fn a_strategy_that_is_over_hasnt_expired_until_its_runs_say_so() {
    let screen = Screen::live();
    create(&screen, cross("마지막 날"));
    let mut world = screen.server.world();
    let id = world.strategies[0]["strategyId"].as_str().unwrap();
    let (id, runs) = (id.to_owned(), format!("{STRATEGIES}/{id}/runs"));
    let broken = Act::Say(500, refusal("internal-error"));
    world.trouble("GET", &runs, broken, usize::MAX);
    world.strategies[0]["status"] = json!("FINISHED");
    world.place("at-last", two_apples());
    let run = json!({"runDate": "2026-07-02", "status": "TRIGGERED", "reason": null,
        "orders": [{"orderId": "at-last", "symbol": "AAPL", "orderSide": "BUY",
            "status": "ORDERED", "reason": null}]});
    world.runs.insert(id, vec![run]);
    let before = world.calls("GET", &runs).len();
    drop(world);
    screen
        .server
        .wait("some looks", |w| w.calls("GET", &runs).len() > before + 10);
    screen.wait_rule("마지막 날", RuleState::Watching);
    screen.server.world().calm();
    screen.wait_rule("마지막 날", RuleState::Done);
    assert!(!has_history(&screen, "마지막 날", "기한이 지났습니다"));
    screen.wait("the order", |s| {
        s.order("at-last")
            .is_some_and(|o| o.rule.as_deref() == Some("마지막 날"))
    });
}

#[test]
fn a_strategy_that_was_deleted_elsewhere_and_cant_be_read_is_looked_for_in_the_orders() {
    for has_ordered in [true, false] {
        let screen = Screen::live();
        create(&screen, cross("지워진 것"));
        let mut world = screen.server.world();
        let id = world.strategies[0]["strategyId"].as_str().unwrap();
        let runs = format!("{STRATEGIES}/{id}/runs");
        let unknown = Act::Say(404, refusal("strategy-not-found"));
        world.trouble("GET", &runs, unknown, usize::MAX);
        world.strategies[0]["status"] = json!("DELETED");
        if has_ordered {
            world.place("by-rule", two_apples());
        }
        drop(world);
        screen.hear(
            "규칙이 멈춤: '지워진 것': 토스증권에서 삭제되어 멈췄습니다. 직전에 주문했는지 \
             확인하고 있습니다",
        );
        if has_ordered {
            screen.hear("규칙 실행: '지워진 것': 매수 2주 주문을 보냈습니다");
            screen.wait_rule("지워진 것", RuleState::Done);
        } else {
            screen.hear("규칙 확인: '지워진 것': 직전에 낸 주문이 없는 것을 확인했습니다");
            screen.wait_rule("지워진 것", RuleState::Paused);
        }
    }
}

#[test]
fn an_order_of_a_rule_is_followed_and_counted() {
    let screen = Screen::connected();
    screen.go_live(600_000, 600_000, 9);
    create(&screen, dip("실행", dec!(190)));
    let mut world = screen.server.world();
    world.place("by-rule", two_at_most());
    world.conditionals[0]["status"] = json!("COMPLETED");
    world.conditionals[0]["first"]["triggeredOrderId"] = json!("by-rule");
    drop(world);
    screen.hear("규칙 실행: '실행': 매수 2주 주문을 보냈습니다");
    screen.wait_rule("실행", RuleState::Done);
    screen.wait("the order", |s| {
        s.order("by-rule")
            .is_some_and(|o| o.rule.as_deref() == Some("실행"))
    });
    // It counts as if it had been sent from here.
    let ticket = screen.check(buy("NVDA", dec!(150), 1));
    assert!(ticket.blocks[0].contains("하루 매수 한도"), "{ticket:?}");
    assert!(!ticket.blocks[0].contains("켜 둔 규칙"), "{ticket:?}");
    screen.server.world().fill("by-rule", dec!(189.5));
    screen.hear("체결: 종목 AAPL 매수 2주, 지정가 $199.50: 2주, 평균 $189.50");
    let id = screen.seen().rule("실행").unwrap().id.clone();
    screen.send(Command::SetRuleActive(id.clone(), true));
    screen.hear("이미 끝난 규칙입니다");
    screen.send(Command::DeleteRule(id));
    screen.wait("no rule", |s| s.store.rules.is_empty());
    // There was nothing to delete at the broker.
    assert_eq!(deleted(&screen, CONDITIONALS), 0);
}

/// `dip` at 190 dollars has ordered, and two shares were bought for 199 dollars each.
fn buy_two(world: &mut World) {
    world.place("by-rule", two_at_most());
    world.fill("by-rule", dec!(199));
    world.conditionals[0]["status"] = json!("COMPLETED");
    world.conditionals[0]["first"]["triggeredOrderId"] = json!("by-rule");
}

#[track_caller]
fn set_rate(screen: &Screen, rate: Decimal) {
    screen.server.world().rate = Some(rate);
    screen.send(Command::Refresh);
    screen.wait("the rate", |s| {
        let real = s.store.account_portfolio.as_ref();
        real.is_some_and(|p| p.usd_krw == Some(rate))
    });
}

/// Why an order is too large beside what was bought today.
#[track_caller]
fn too_much(screen: &Screen) -> String {
    screen.go_live(1_000_000, 1_000_000, 50);
    let ticket = screen.check(buy("NVDA", dec!(150), 3));
    ticket.blocks.join(" ")
}

/// A rule can wait for a year, and a dollar may cost more by then.
#[test]
fn what_a_rule_has_bought_counts_with_the_rate_of_that_time() {
    let screen = Screen::live();
    create(&screen, dip("환율", dec!(190)));
    set_rate(&screen, dec!(1_600));
    buy_two(&mut screen.server.world());
    screen.hear("체결: 종목 AAPL 매수 2주");
    let why = too_much(&screen);
    assert!(why.contains("오늘 쓴 금액 약 638,790원"), "{why}");
}

#[test]
fn what_a_rule_has_bought_counts_as_it_was_kept_free_if_nobody_knows_the_rate() {
    let mut screen = Screen::live();
    create(&screen, dip("환율 없음", dec!(190)));
    screen.stop();
    let mut world = screen.server.world();
    // So late that the journal doesn't have the one of the registration any more.
    world.set_clock("2026-08-12T23:30:00+09:00");
    world.rate = None;
    buy_two(&mut world);
    drop(world);
    screen.connect();
    screen.hear("체결: 종목 AAPL 매수 2주");
    set_rate(&screen, dec!(1_400));
    let why = too_much(&screen);
    assert!(why.contains("오늘 쓴 금액 약 560,595원"), "{why}");
}

#[test]
fn a_strategy_is_deleted_after_its_order() {
    let screen = Screen::live();
    create(&screen, cross("한 번만"));
    let mut world = screen.server.world();
    let id = world.strategies[0]["strategyId"]
        .as_str()
        .unwrap()
        .to_owned();
    let trouble = json!({"code": "INSUFFICIENT_DATA", "message": "일봉이 부족합니다."});
    let first = json!({"runDate": "2026-06-30", "status": "FAILED", "reason": trouble,
        "orders": []});
    world.runs.insert(id.clone(), vec![first.clone()]);
    drop(world);
    screen.wait("the first day", |s| {
        let rule = s.rule("한 번만").unwrap();
        rule.history[0].text == "6월 30일 확인 실패: 일봉이 부족합니다."
    });
    let mut world = screen.server.world();
    world.place("by-strategy", two_apples());
    let second = json!({"runDate": "2026-07-01", "status": "TRIGGERED", "reason": null,
        "orders": [{"orderId": "by-strategy", "symbol": "AAPL", "orderSide": "BUY",
            "status": "ORDERED", "reason": null}]});
    world.runs.insert(id, vec![second, first]);
    drop(world);
    screen.wait_rule("한 번만", RuleState::Done);
    screen
        .server
        .wait("the end", |w| w.strategies[0]["status"] == "DELETED");
    screen.wait("the order", |s| {
        s.order("by-strategy")
            .is_some_and(|o| o.rule.as_deref() == Some("한 번만"))
    });
    screen.rest();
    // The trouble of the first day is told once, and the rule is deleted once.
    let seen = screen.seen();
    let history = &seen.rule("한 번만").unwrap().history;
    assert_eq!(
        history
            .iter()
            .filter(|e| e.text.contains("확인 실패"))
            .count(),
        1
    );
    drop(seen);
    assert_eq!(deleted(&screen, STRATEGIES), 1);
}

/// An order that nobody takes leaves the shares as they are, so there may be another one on the
/// next day as long as the app is off.
#[test]
fn every_order_of_a_strategy_is_known_as_one_of_its_rule() {
    let mut screen = Screen::live();
    let price = OrderPrice::Limit(dec!(188));
    create(
        &screen,
        RuleDraft {
            price,
            ..cross("이틀째")
        },
    );
    screen.stop();
    let body = json!({"symbol": "AAPL", "side": "BUY", "orderType": "LIMIT", "price": "188",
        "quantity": "2"});
    let mut world = screen.server.world();
    let id = world.strategies[0]["strategyId"]
        .as_str()
        .unwrap()
        .to_owned();
    let yesterday = world.now() - chrono::Duration::days(1);
    let first = world.place("first", body.clone());
    (first.at, first.status) = (yesterday, "CANCELED".into());
    world.place("second", body);
    let run = |day: &str, order: &str| {
        json!({"runDate": day, "status": "TRIGGERED", "reason": null,
            "orders": [{"orderId": order, "symbol": "AAPL", "orderSide": "BUY",
                "status": "ORDERED", "reason": null}]})
    };
    let runs = [run("2026-07-02", "second"), run("2026-07-01", "first")];
    world.runs.insert(id, runs.into());
    drop(world);
    screen.connect();
    screen.wait_rule("이틀째", RuleState::Done);
    screen.wait("both orders", |s| {
        let is_known = |id| {
            s.order(id)
                .is_some_and(|o| o.rule.as_deref() == Some("이틀째") && o.note.is_none())
        };
        is_known("first") && is_known("second")
    });
    screen.hear("규칙 실행: '이틀째': 매수 2주 주문을 2건 보냈습니다");
    for day in ["7월 1일", "7월 2일"] {
        let text = format!("{day}에 조건을 충족해 주문을 보냈습니다");
        assert!(has_history(&screen, "이틀째", &text), "{day}");
    }
}

#[test]
fn a_strategy_that_is_still_ordering_isnt_over() {
    let mut screen = Screen::off();
    // Two minutes are over after 600 milliseconds.
    screen.pace.second = Duration::from_millis(5);
    screen.connect();
    screen.go_live(50_000_000, 50_000_000, 9);
    create(&screen, cross("접수 중"));
    let run = |orders: Value| {
        json!({"runDate": "2026-07-02", "status": "TRIGGERED", "reason": null,
            "orders": orders})
    };
    let of = |id: Value, status: &str| {
        json!([{"orderId": id, "symbol": "AAPL", "orderSide": "BUY", "status": status,
            "reason": null}])
    };
    let id = screen.server.world().strategies[0]["strategyId"].clone();
    let id = id.as_str().unwrap().to_owned();
    let path = format!("{STRATEGIES}/{id}/runs");
    // What it has bought already is no reason to give it up.
    let shares = (dec!(12.5), dec!(150));
    screen.server.world().holdings.insert("AAPL".into(), shares);
    let start = Instant::now();
    for orders in [json!([]), of(Value::Null, "ORDERING")] {
        let mut world = screen.server.world();
        world.runs.insert(id.clone(), vec![run(orders)]);
        let before = world.calls("GET", &path).len();
        drop(world);
        screen.server.wait("two more looks", |w| {
            w.calls("GET", &path).len() > before + 2
        });
        screen.wait_rule("접수 중", RuleState::Watching);
    }
    std::thread::sleep(Duration::from_millis(1_400).saturating_sub(start.elapsed()));
    screen.wait_rule("접수 중", RuleState::Watching);
    // Without the strategy the order might never have been made.
    assert_eq!(deleted(&screen, STRATEGIES), 0);
    let mut world = screen.server.world();
    world.place("at-last", two_apples());
    let orders = of(json!("at-last"), "ORDERED");
    world.runs.insert(id, vec![run(orders)]);
    drop(world);
    screen.wait_rule("접수 중", RuleState::Done);
    screen.wait("the order", |s| {
        s.order("at-last")
            .is_some_and(|o| o.rule.as_deref() == Some("접수 중"))
    });
    screen
        .server
        .wait("the end", |w| w.strategies[0]["status"] == "DELETED");
}

#[test]
fn a_conditional_order_that_ends_without_an_order_has_failed() {
    let screen = Screen::live();
    create(&screen, dip("빈손", dec!(190)));
    // The id of its order comes a moment later.
    screen.server.world().conditionals[0]["status"] = json!("ORDERED");
    for _ in 0..3 {
        screen.rest();
    }
    screen.wait_rule("빈손", RuleState::Watching);
    screen.server.world().conditionals[0]["status"] = json!("COMPLETED");
    screen.hear("규칙 실행 실패: '빈손': 조건주문이 끝났지만 만들어진 주문이 없습니다");
    screen.wait_rule("빈손", RuleState::Failed);
    assert!(!screen.seen().has_told("주문을 보냈습니다"));
}

#[test]
fn a_strategy_that_couldnt_order_says_why() {
    let screen = Screen::live();
    create(&screen, cross("돈 없음"));
    let mut world = screen.server.world();
    let id = world.strategies[0]["strategyId"]
        .as_str()
        .unwrap()
        .to_owned();
    let why = json!({"code": "INSUFFICIENT_BUYING_POWER", "message": "금액이 부족합니다."});
    world.runs.insert(
        id,
        vec![
            json!({"runDate": "2026-07-01", "status": "TRIGGERED", "reason": null,
            "orders": [{"orderId": null, "symbol": "AAPL", "orderSide": "BUY",
                "status": "FAILED", "reason": why}]}),
        ],
    );
    // Deleting it works at the second try only.
    world.trouble(
        "DELETE",
        STRATEGIES,
        Act::Say(500, refusal("internal-error")),
        3,
    );
    drop(world);
    screen
        .hear("규칙 실행 실패: '돈 없음': 7월 1일에 조건을 충족했지만 주문하지 못했습니다: 금액이");
    screen.wait_rule("돈 없음", RuleState::Failed);
    screen
        .server
        .wait("the end", |w| w.strategies[0]["status"] == "DELETED");
}

#[test]
fn rules_from_elsewhere_are_shown_and_can_be_deleted() {
    let mut screen = Screen::off();
    let mut world = screen.server.world();
    let leg = |price: &str| {
        json!({"type": "STOP", "status": "WATCHING", "orderSide": "SELL", "triggerPrice": price,
            "orderPrice": null, "triggeredOrderId": null})
    };
    let created = world.now().to_rfc3339();
    world
        .conditionals
        .push(json!({"conditionalOrderId": "theirs", "type": "SINGLE",
        "status": "WATCHING", "symbol": "AAPL", "market": "US", "quantity": "1",
        "orderType": "MARKET", "expireDate": "2026-08-01", "first": leg("250"), "second": null,
        "createdAt": created}));
    world.strategies.push(
        json!({"strategyId": "odd", "name": "이상한 전략", "status": "ACTIVE",
        "baseMarket": "US", "endDate": "2026-08-01", "createdAt": created,
        "tradingRules": {"rules": [{"type": "SOMETHING_NEW"}]}}),
    );
    drop(world);
    screen.connect();
    screen.wait("the rule", |s| s.store.rules.len() == 1);
    screen.hear("이 앱이 표시할 수 없는 조건주문이나 전략이 1개 있습니다");
    let theirs = screen.seen().store.rules[0].clone();
    assert_eq!(
        (theirs.id.as_str(), theirs.mode),
        ("c-theirs", TradeMode::Live)
    );
    assert_eq!(theirs.draft.trigger, Trigger::PriceAtLeast(dec!(250)));
    screen.send(Command::SetRuleActive(theirs.id.clone(), false));
    screen.hear("이 앱에서 만들지 않은 규칙은 삭제만 할 수 있습니다");
    screen.send(Command::DeleteRule(theirs.id));
    screen.wait("no rule", |s| s.store.rules.is_empty());
    assert!(screen.server.world().conditionals.is_empty());
    // It is told once.
    screen.rest();
    let told = screen.seen().messages();
    assert_eq!(
        told.iter().filter(|m| m.contains("표시할 수 없는")).count(),
        1
    );
}

#[test]
fn a_rule_is_registered_once_however_often_it_is_started() {
    for draft in [dip("다시", dec!(190)), cross("다시")] {
        let screen = Screen::live();
        create(&screen, draft);
        let id = screen.wait_rule("다시", RuleState::Watching).id;
        screen.send(Command::SetRuleActive(id.clone(), false));
        screen.wait_rule("다시", RuleState::Paused);
        let before = screen.seen().messages().len();
        screen.send(Command::SetRuleActive(id.clone(), true));
        screen.send(Command::SetRuleActive(id.clone(), true));
        screen.wait_rule("다시", RuleState::Watching);
        screen.rest();
        screen.rest();
        let world = screen.server.world();
        let is_there = |s: &&Value| s["status"] != "DELETED";
        let strategies = world.strategies.iter().filter(is_there).count();
        assert_eq!(world.conditionals.len() + strategies, 1);
        drop(world);
        let all = screen.seen().messages();
        assert_eq!(all.len(), before + 1, "{all:#?}");
    }
}

#[test]
fn a_rule_that_is_deleted_while_it_starts_stays_deleted() {
    let screen = Screen::live();
    create(&screen, dip("지운 것", dec!(190)));
    let id = screen.wait_rule("지운 것", RuleState::Watching).id;
    screen.send(Command::SetRuleActive(id.clone(), false));
    screen.wait_rule("지운 것", RuleState::Paused);
    screen.send(Command::SetRuleActive(id.clone(), true));
    screen.send(Command::DeleteRule(id));
    for _ in 0..3 {
        screen.rest();
    }
    assert!(screen.seen().store.rules.is_empty());
    assert!(screen.server.world().conditionals.is_empty());
}

#[test]
fn stopping_everything_takes_the_rules_back() {
    let screen = Screen::live();
    create(&screen, dip("하나", dec!(190)));
    create(&screen, dip("둘", dec!(185)));
    create(&screen, cross("셋"));
    let mut world = screen.server.world();
    let mut theirs = world.conditionals[0].clone();
    theirs["conditionalOrderId"] = json!("theirs");
    theirs["symbol"] = json!("TSLA");
    world.conditionals.push(theirs);
    let stuck = world.conditionals[1]["conditionalOrderId"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = format!("{CONDITIONALS}/{stuck}");
    world.trouble(
        "DELETE",
        &path,
        Act::Say(500, refusal("internal-error")),
        99,
    );
    drop(world);
    screen.wait("the other rule", |s| s.store.rules.len() == 4);
    screen.send(Command::StopAll);
    screen.hear("일부를 중지하지 못함");
    let text = {
        let all = screen.seen().messages();
        all.into_iter()
            .find(|m| m.contains("일부를 중지하지 못함"))
            .unwrap()
    };
    assert!(
        text.contains("토스증권에 등록한 규칙 2개를 해제했습니다"),
        "{text}"
    );
    assert!(text.contains("규칙 '둘'"), "{text}");
    assert!(text.contains("조건주문과 전략 1개는 그대로"), "{text}");
    screen.wait_rule("하나", RuleState::Paused);
    screen.wait_rule("셋", RuleState::Paused);
    // What is still there isn't shown as stopped.
    screen.wait_rule("둘", RuleState::Watching);
    let world = screen.server.world();
    let left: Vec<&Value> = world
        .conditionals
        .iter()
        .map(|c| &c["conditionalOrderId"])
        .collect();
    assert_eq!(left, [&json!(stuck), &json!("theirs")]);
    assert_eq!(world.strategies[0]["status"], "DELETED");
}

#[test]
fn a_rule_on_its_way_is_taken_back_when_everything_stops() {
    let screen = Screen::live();
    let slow = Act::Wait(Duration::from_millis(150));
    screen.server.world().trouble("POST", CONDITIONALS, slow, 1);
    screen.send(Command::CreateRule(dip("가는 중", dec!(190))));
    screen
        .server
        .wait("the rule", |w| !w.calls("POST", CONDITIONALS).is_empty());
    screen.send(Command::StopAll);
    screen.hear("규칙 '가는 중'은(는) 등록된 것으로 확인되면 바로 해제합니다");
    screen.wait_rule("가는 중", RuleState::Paused);
    assert!(screen.server.world().conditionals.is_empty());
    assert_eq!(deleted(&screen, CONDITIONALS), 1);
}

#[test]
fn an_unknown_rule_is_deleted_as_soon_as_it_turns_up_after_a_stop() {
    let screen = Screen::live();
    let times = 1 + screen.pace.resend.len();
    let mut world = screen.server.world();
    world.trouble("POST", CONDITIONALS, Act::DoAndHangUp, times);
    world.trouble("GET", CONDITIONALS, Act::Page(502), usize::MAX);
    drop(world);
    screen.send(Command::CreateRule(dip("모름", dec!(190))));
    screen.hear("규칙 등록을 확인하지 못함");
    screen.send(Command::StopAll);
    screen.hear("규칙 '모름'은(는) 등록된 것으로 확인되면 바로 해제합니다");
    screen.server.world().calm();
    screen.wait_rule("모름", RuleState::Paused);
    assert!(screen.server.world().conditionals.is_empty());
}

#[test]
fn a_rule_that_the_broker_has_paused_goes_as_well_when_everything_stops() {
    let screen = Screen::live();
    create(&screen, dip("정지", dec!(190)));
    screen.server.world().conditionals[0]["status"] = json!("PAUSED");
    screen.wait_rule("정지", RuleState::Paused);
    screen.send(Command::StopAll);
    screen.hear("토스증권에 등록한 규칙 1개를 해제했습니다");
    assert!(screen.server.world().conditionals.is_empty());
    screen.wait("the end", |s| {
        let rule = s.rule("정지").unwrap();
        rule.history[0].text == "전체 중지로 등록을 해제했습니다."
    });
}

#[test]
fn an_order_of_a_rule_that_was_just_too_fast_is_canceled() {
    let screen = Screen::live();
    create(&screen, dip("찰나", dec!(190)));
    let mut world = screen.server.world();
    world.place("too-fast", two_at_most());
    world.conditionals[0]["status"] = json!("COMPLETED");
    world.conditionals[0]["first"]["triggeredOrderId"] = json!("too-fast");
    let gone = refusal("conditional-order-not-found");
    world.trouble("DELETE", CONDITIONALS, Act::Say(404, gone), 1);
    drop(world);
    screen.send(Command::StopAll);
    screen
        .server
        .wait("the cancellation", |w| w.orders[0].status == "CANCELED");
    screen.wait_rule("찰나", RuleState::Done);
}

#[test]
fn rules_are_known_after_the_file_of_them_is_lost() {
    let mut screen = Screen::live();
    create(&screen, dip("기억", dec!(190)));
    screen.stop();
    for file in [
        "rules.json",
        "rules.json.bak",
        "rules.bak.json",
        "rules-copy.json",
    ] {
        let _ = std::fs::remove_file(screen.dir.join(file));
    }
    screen.connect();
    let rule = screen.wait_rule("기억", RuleState::Watching);
    assert_eq!(rule.draft, limited(dip("기억", dec!(190)), dec!(199.5)));
    screen.rest();
    // It is still one of this app.
    assert_eq!(screen.seen().store.rules.len(), 1);
    screen.send(Command::SetRuleActive(rule.id, false));
    screen.wait_rule("기억", RuleState::Paused);
    assert!(screen.server.world().conditionals.is_empty());
}

#[test]
fn a_rule_that_the_price_has_passed_on_the_way_is_taken_back() {
    let screen = Screen::live();
    let gate = Arc::new(AtomicBool::new(false));
    let late = Act::Late(gate.clone());
    screen.server.world().trouble("POST", CONDITIONALS, late, 1);
    screen.send(Command::CreateRule(dip("지나침", dec!(190))));
    screen
        .server
        .wait("the rule", |w| w.conditionals.len() == 1);
    // The broker would now wait until the price is back at 190 dollars.
    screen
        .server
        .world()
        .prices
        .insert("AAPL".into(), dec!(189));
    gate.store(true, Ordering::Relaxed);
    screen.hear(
        "규칙이 멈춤: '지나침': 등록하는 사이에 가격이 조건을 지나 해제했습니다 (현재가 $189.00, \
         기준 $190.00 이하)",
    );
    screen.wait_rule("지나침", RuleState::Paused);
    assert!(screen.server.world().conditionals.is_empty());
}

#[test]
fn a_price_that_is_missing_after_a_registration_is_compared_later() {
    for is_restart in [false, true] {
        let mut screen = Screen::live();
        let gate = Arc::new(AtomicBool::new(false));
        let late = Act::Late(gate.clone());
        screen.server.world().trouble("POST", CONDITIONALS, late, 1);
        screen.send(Command::CreateRule(dip("지나침", dec!(190))));
        screen
            .server
            .wait("the rule", |w| w.conditionals.len() == 1);
        let mut world = screen.server.world();
        world.prices.insert("AAPL".into(), dec!(189));
        let broken = Act::Say(500, refusal("internal-error"));
        world.trouble("GET", "/api/v1/prices", broken, usize::MAX);
        drop(world);
        gate.store(true, Ordering::Relaxed);
        screen.hear("규칙 등록: '지나침'");
        for _ in 0..3 {
            screen.rest();
        }
        screen.wait_rule("지나침", RuleState::Watching);
        if is_restart {
            screen.stop();
        }
        screen.server.world().calm();
        if is_restart {
            screen.start();
        }
        screen.hear("규칙이 멈춤: '지나침': 등록하는 사이에 가격이 조건을 지나 해제했습니다");
        screen.wait_rule("지나침", RuleState::Paused);
        assert!(screen.server.world().conditionals.is_empty());
    }
}

#[test]
fn a_price_that_meets_a_rule_later_is_left_to_the_broker() {
    let screen = Screen::live();
    create(&screen, dip("감시", dec!(190)));
    screen.rest();
    let mut world = screen.server.world();
    world.prices.insert("AAPL".into(), dec!(189));
    drop(world);
    screen.wait("the price", |s| {
        let quote = s.store.quotes.get(&symbol("AAPL"));
        quote.is_some_and(|q| q.price == dec!(189))
    });
    for _ in 0..3 {
        screen.rest();
    }
    screen.wait_rule("감시", RuleState::Watching);
    assert_eq!(screen.server.world().conditionals.len(), 1);
}

#[test]
fn a_daily_rule_stops_if_other_trades_have_changed_the_shares() {
    let screen = Screen::live();
    let dead = Trigger::DeadCross { short: 2, long: 3 };
    create(&screen, cross("줄어듦"));
    create(&screen, rule("조금 줄어듦", "AAPL", dead, Side::Sell, 1));
    screen.hear("보유 수량이 10.5주에서 바뀌면 주문하지 않습니다");
    create(&screen, rule("늘어남", "NVDA", GOLDEN, Side::Buy, 1));
    create(&screen, rule("그대로", "005930", dead, Side::Sell, 5));
    let mut world = screen.server.world();
    for (symbol, shares) in [("AAPL", dec!(10.2)), ("NVDA", dec!(1))] {
        world.holdings.insert(symbol.into(), (shares, dec!(100)));
    }
    drop(world);
    for (name, change) in [
        ("줄어듦", "10.5주에서 10.2주로"),
        ("조금 줄어듦", "10.5주에서 10.2주로"),
        ("늘어남", "0주에서 1주로"),
    ] {
        screen.hear(&format!(
            "규칙이 멈춤: '{name}': 이 종목의 보유 수량이 {change} 바뀌어"
        ));
        screen.wait_rule(name, RuleState::Paused);
    }
    screen.wait_rule("그대로", RuleState::Watching);
    assert_eq!(deleted(&screen, STRATEGIES), 3);
}

#[test]
fn a_rule_that_cant_be_taken_back_is_told_once_and_tried_again() {
    let mut screen = Screen::off();
    // Two minutes are over after 600 milliseconds.
    screen.pace.second = Duration::from_millis(5);
    screen.connect();
    screen.go_live(50_000_000, 200_000_000, 50);
    create(&screen, cross("막힘"));
    let mut world = screen.server.world();
    world.trouble("DELETE", STRATEGIES, Act::HangUp, usize::MAX);
    world.holdings.insert("AAPL".into(), (dec!(3), dec!(150)));
    drop(world);
    let told = "규칙을 해제하지 못함: '막힘'";
    screen.hear(told);
    let before = deleted(&screen, STRATEGIES);
    screen.server.wait("more tries", |w| {
        w.seen.iter().filter(|s| s.method == "DELETE").count() > before + 6
    });
    let messages = screen.seen().messages();
    assert_eq!(messages.iter().filter(|m| m.contains(told)).count(), 1);
    screen.server.world().calm();
    screen.hear("규칙이 멈춤: '막힘': 이 종목의 보유 수량이 10.5주에서 3주로 바뀌어");
    screen.wait_rule("막힘", RuleState::Paused);
}

#[test]
fn a_change_of_the_shares_may_be_the_order_of_the_rule_itself() {
    let mut screen = Screen::off();
    // So that the time for its order to be listed is longer than this test.
    screen.pace.second = Duration::from_millis(200);
    screen.connect();
    screen.go_live(50_000_000, 50_000_000, 9);
    create(&screen, cross("먼저 체결"));
    let mut world = screen.server.world();
    let shares = (dec!(12.5), dec!(150));
    world.holdings.insert("AAPL".into(), shares);
    drop(world);
    screen.send(Command::Refresh);
    screen.wait("the shares", |s| {
        let real = s.store.account_portfolio.as_ref().unwrap();
        real.holdings.iter().any(|h| h.quantity == dec!(12.5))
    });
    for _ in 0..2 {
        let before = screen.server.world().calls("GET", STRATEGIES).len();
        screen.send(Command::Refresh);
        screen
            .server
            .wait("the list", |w| w.calls("GET", STRATEGIES).len() > before);
        screen.rest();
    }
    screen.wait_rule("먼저 체결", RuleState::Watching);
    assert_eq!(deleted(&screen, STRATEGIES), 0);
}

#[test]
fn a_change_of_mode_ends_a_rule_that_is_being_checked() {
    let screen = Screen::live();
    let slow = Act::Wait(Duration::from_millis(80));
    screen
        .server
        .world()
        .trouble("GET", "/api/v1/stocks/AAPL/warnings", slow, 1);
    screen.send(Command::CreateRule(dip("늦음", dec!(190))));
    screen.send(Command::SetMode(TradeMode::Paper));
    // Coming back doesn't make it valid again.
    screen.send(Command::SetMode(TradeMode::Live));
    screen.hear("규칙을 만들지 않음: 그사이 거래 모드나 계좌, 연결이 바뀌었습니다");
    assert!(screen.server.world().conditionals.is_empty());
    assert!(screen.seen().store.rules.is_empty());
}

#[test]
fn a_rule_on_paper_stays_here_and_waits_for_the_regular_session() {
    let screen = Screen::connected_at("2026-07-02T18:00:00+09:00");
    screen.send(Command::CreateRule(dip("시장가", dec!(190))));
    let limited = RuleDraft {
        price: OrderPrice::Limit(dec!(188)),
        ..dip("지정가", dec!(190))
    };
    screen.send(Command::CreateRule(limited));
    screen.wait("both rules", |s| s.store.rules.len() == 2);
    // Before the regular session only orders with a price are taken.
    screen
        .server
        .world()
        .prices
        .insert("AAPL".into(), dec!(187));
    screen.hear("모의 규칙 실행: '지정가': 현재가 $187.00, 기준 $190.00 이하. 모의 매수 2주");
    screen.wait_rule("지정가", RuleState::Done);
    screen.rest();
    screen.wait_rule("시장가", RuleState::Watching);
    screen.server.world().set_clock("2026-07-02T22:31:00+09:00");
    screen.wait_rule("시장가", RuleState::Done);
    let seen = screen.seen();
    let order = seen.newest(TradeMode::Paper).unwrap();
    assert_eq!(
        (order.state, order.rule.as_deref()),
        (OrderState::Filled, Some("시장가"))
    );
    drop(seen);
    wait_shares(&screen, dec!(4));
    let world = screen.server.world();
    assert!(
        world
            .seen
            .iter()
            .all(|s| s.method == "GET" || s.path == "/oauth2/token")
    );
}

#[test]
fn a_price_rule_on_paper_goes_off_beside_an_order_of_the_other_side() {
    let screen = Screen::connected();
    screen.order(buy("AAPL", dec!(201), 3));
    wait_shares(&screen, dec!(3));
    screen.order(buy("AAPL", dec!(150), 1));
    screen.hear("모의 주문 접수");
    let trigger = Trigger::PriceAtLeast(dec!(210));
    let draft = rule("비싸게 팔기", "AAPL", trigger, Side::Sell, 2);
    screen.send(Command::CreateRule(draft));
    screen.wait_rule("비싸게 팔기", RuleState::Watching);
    let higher = ("AAPL".to_owned(), dec!(215));
    screen.server.world().prices.extend([higher]);
    screen.wait_rule("비싸게 팔기", RuleState::Done);
    wait_shares(&screen, dec!(1));
}

#[test]
fn a_bracket_on_paper_sells_at_the_price_of_the_end_that_was_reached() {
    for (price, sold_at) in [(dec!(231), dec!(229)), (dec!(179), dec!(178))] {
        let screen = Screen::connected();
        screen.order(buy("AAPL", dec!(201), 10));
        wait_shares(&screen, dec!(10));
        screen.send(Command::CreateRule(bracket("지키기")));
        screen.wait_rule("지키기", RuleState::Watching);
        let now = ("AAPL".to_owned(), price);
        screen.server.world().prices.extend([now]);
        screen.wait_rule("지키기", RuleState::Done);
        let seen = screen.seen();
        let order = seen.newest(TradeMode::Paper).unwrap();
        assert_eq!(order.price, OrderPrice::Limit(sold_at), "at {price}");
    }
}

#[test]
fn a_korean_rule_on_paper_follows_the_korean_session() {
    let screen = Screen::connected_at("2026-07-01T23:30:00+09:00");
    let draft = rule(
        "삼성",
        "005930",
        Trigger::PriceAtLeast(dec!(75_000)),
        Side::Buy,
        3,
    );
    screen.send(Command::CreateRule(draft));
    screen.wait_rule("삼성", RuleState::Watching);
    // In the evening its market is closed.
    screen
        .server
        .world()
        .prices
        .insert("005930".into(), dec!(76_000));
    screen.rest();
    screen.wait_rule("삼성", RuleState::Watching);
    screen.server.world().set_clock(MORNING);
    screen.wait_rule("삼성", RuleState::Done);
    wait_shares(&screen, dec!(3));
    let paper = screen.seen().store.paper_portfolio.clone().unwrap();
    assert!(paper.cash.unwrap().krw < won(10_000_000) - won(3 * 76_000));
}

#[test]
fn a_daily_rule_on_paper_is_looked_at_past_midnight_in_korea() {
    let screen = Screen::connected_at("2026-07-03T02:00:00+09:00");
    // The average of two days was below the one of three, and with today's price it isn't.
    let closes = [200, 195, 190, 185, 200].map(won);
    screen
        .server
        .world()
        .daily
        .insert("AAPL".into(), closes.into());
    let dead = Trigger::DeadCross { short: 2, long: 3 };
    screen.send(Command::CreateRule(cross("상향")));
    screen.send(Command::CreateRule(rule(
        "하향",
        "AAPL",
        dead,
        Side::Buy,
        2,
    )));
    screen.wait("both rules", |s| s.store.rules.len() == 2);
    screen.rest();
    assert_eq!(screen.seen().rule("상향").unwrap().history.len(), 1);
    // In the last ninety minutes in New York, and once in them.
    screen.server.world().set_clock("2026-07-03T03:40:00+09:00");
    screen.hear("모의 규칙 실행: '상향': 2일선의 3일선 상향 돌파. 모의 매수 2주 체결");
    screen.wait_rule("상향", RuleState::Done);
    let looked = |screen: &Screen| {
        let seen = screen.seen();
        let history = &seen.rule("하향").unwrap().history;
        let all = history
            .iter()
            .filter(|e| e.text.contains("조건 미충족: 2일선의 3일선 하향"));
        all.count()
    };
    screen.wait("the other one", |s| {
        s.rule("하향").unwrap().history.len() == 2
    });
    screen.server.world().set_clock("2026-07-03T04:40:00+09:00");
    screen.rest();
    assert_eq!(looked(&screen), 1);
    // The next day is a holiday, so it goes on after the weekend.
    screen.server.world().set_clock("2026-07-04T04:00:00+09:00");
    screen.rest();
    assert_eq!(looked(&screen), 1);
    screen.server.world().set_clock("2026-07-07T04:00:00+09:00");
    screen.wait("the next day", |s| {
        s.rule("하향").unwrap().history.len() == 3
    });
}

#[test]
fn a_rule_on_paper_ends_with_its_last_american_day() {
    let screen = Screen::connected();
    let until = "2026-07-02".parse().unwrap();
    screen.send(Command::CreateRule(RuleDraft {
        until,
        ..dip("오늘만", dec!(190))
    }));
    screen.wait_rule("오늘만", RuleState::Watching);
    // In Korea it is the next day, but not in New York.
    for clock in ["2026-07-03T00:30:00+09:00", "2026-07-03T08:50:00+09:00"] {
        screen.server.world().set_clock(clock);
        screen.rest();
        screen.wait_rule("오늘만", RuleState::Watching);
    }
    screen.server.world().set_clock("2026-07-03T09:01:00+09:00");
    screen.wait_rule("오늘만", RuleState::Expired);
}

#[test]
fn a_rule_that_waited_too_long_at_the_broker_is_over() {
    let screen = Screen::live();
    create(&screen, dip("기한", dec!(190)));
    screen.server.world().conditionals[0]["status"] = json!("EXPIRED");
    screen.wait_rule("기한", RuleState::Expired);
    let ticket = screen.check(buy("NVDA", dec!(150), 1));
    assert_eq!(ticket.blocks, [""; 0]);
}
