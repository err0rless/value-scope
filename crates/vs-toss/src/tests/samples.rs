//! Without keys: everything works, and everything says that it is made up.

use chrono::Days;
use rust_decimal::dec;
use vs_core::{
    Command, Country, Event, Interval, Link, OrderPrice, OrderSize, OrderState, Origin, RuleDraft,
    RuleState, Side, Source, TradeMode, Trigger, sample,
};

use super::screen::{self, Screen, buy, draft, symbol};

/// Samples live in the real time.
fn rule(name: &str, text: &str, trigger: Trigger, side: Side, quantity: i64) -> RuleDraft {
    RuleDraft {
        until: sample::now().date_naive() + Days::new(30),
        ..screen::rule(name, text, trigger, side, quantity)
    }
}

#[test]
fn samples_fill_the_screen_and_say_what_they_are() {
    let screen = Screen::samples();
    screen.wait("everything", |s| {
        let store = &s.store;
        store.quotes.len() == sample::stocks().len()
            && store.candles.len() >= 16
            && !store.orders.is_empty()
            && !store.rules.is_empty()
            && !store.notable.is_empty()
            && !store.watched.is_empty()
    });
    let seen = screen.seen();
    let store = &seen.store;
    assert_eq!(store.link(Source::Toss), &Link::Missing);
    assert_eq!(store.mode, TradeMode::Paper);
    assert!(store.account_portfolio.is_none());
    let portfolio = store.portfolio().unwrap();
    assert_eq!(portfolio.origin, Origin::Sample);
    assert_eq!(portfolio.cash.usd, dec!(1_840.55));
    assert!(store.quotes.values().all(|q| q.origin == Origin::Sample));
    assert!(store.candles.values().all(|(_, o)| *o == Origin::Sample));
    assert!(store.indicators.iter().all(|i| i.origin == Origin::Sample));
    assert!(store.notable.iter().all(|n| n.origin == Origin::Sample));
    // American ones first.
    let ids: Vec<&str> = store.indicators.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids[..4], ["SPY", "QQQ", "USDKRW", "KOSPI"]);
    assert_eq!(store.notable[0].symbol.country(), Country::Us);
    // Nobody knows when a market of samples closes.
    assert!(store.hours.is_empty());
    // Nothing was asked from anyone.
    assert!(screen.server.world().seen.is_empty());
}

#[test]
fn prices_drift_but_stay_close() {
    let screen = Screen::samples();
    let start = sample::quote(&symbol("AAPL")).unwrap().price;
    screen.wait("many prices", |s| {
        let prices = s.log.iter().filter(|e| match e {
            Event::Quote(q) => q.symbol.as_str() == "AAPL",
            _ => false,
        });
        prices.count() > 10
    });
    let seen = screen.seen();
    let prices = seen.log.iter().filter_map(|e| match e {
        Event::Quote(q) if q.symbol.as_str() == "AAPL" => Some(q.price),
        _ => None,
    });
    let prices: Vec<_> = prices.collect();
    assert!(prices.iter().any(|p| *p != start));
    assert!(
        prices
            .iter()
            .all(|p| (p / start - dec!(1)).abs() <= dec!(0.031))
    );
}

#[test]
fn a_stock_that_is_opened_has_everything() {
    let screen = Screen::samples();
    screen.send(Command::Open(symbol("005930")));
    screen.wait("the stock", |s| {
        s.store.books.contains_key(&symbol("005930"))
            && s.store.flows.contains_key(&symbol("005930"))
            && s.store
                .candles
                .contains_key(&(symbol("005930"), Interval::Minute))
    });
    let seen = screen.seen();
    let (candles, _) = &seen.store.candles[&(symbol("005930"), Interval::Minute)];
    assert!(candles.windows(2).all(|c| c[0].at < c[1].at));
    drop(seen);
    screen.send(Command::Search("애플".into()));
    screen.wait("the search", |s| {
        let found = s.store.found.as_ref();
        found.is_some_and(|(text, all)| text == "애플" && all[0].symbol == symbol("AAPL"))
    });
}

#[test]
fn orders_on_paper_work_without_keys() {
    let mut screen = Screen::samples();
    let market = draft(
        "KO",
        Side::Buy,
        OrderPrice::Market,
        OrderSize::Shares(dec!(2)),
    );
    let ticket = screen.order(market);
    assert_eq!(ticket.mode, TradeMode::Paper);
    assert!(ticket.fee.is_some_and(|fee| fee > dec!(0)));
    screen.hear("모의 체결: 코카콜라 매수 2주");
    let held = |s: &screen::Seen| {
        let holding = s.store.holding(&symbol("KO"), TradeMode::Paper);
        holding.map(|h| h.quantity)
    };
    screen.wait("more shares", |s| held(s) == Some(dec!(32)));
    // Far below the price, so it waits and can be taken back.
    screen.order(buy("KO", dec!(50), 1));
    screen.wait("an open order", |s| {
        let order = s.newest(TradeMode::Paper).unwrap();
        order.state == OrderState::Pending && order.symbol == symbol("KO")
    });
    let id = screen.seen().newest(TradeMode::Paper).unwrap().id.clone();
    screen.send(Command::CancelOrder(id.clone()));
    screen.wait("no order", |s| {
        s.order(&id).unwrap().state == OrderState::Canceled
    });
    // All of that is still there the next time.
    screen.stop();
    screen.start();
    screen.wait("the same shares", |s| held(s) == Some(dec!(32)));
    assert!(screen.seen().order(&id).is_some());
    screen.send(Command::ResetPaper);
    screen.wait("a new start", |s| held(s).is_none());
    screen.wait("no orders", |s| s.store.orders.is_empty());
}

#[test]
fn rules_on_paper_work_without_keys() {
    let screen = Screen::samples();
    let price = sample::quote(&symbol("NVDA")).unwrap().price;
    // The price drifts up and down by about a percent, so it gets there soon.
    let near = (price * dec!(1.001)).round_dp(2);
    let trigger = Trigger::PriceAtLeast(near);
    let price = || {
        let seen = screen.seen();
        seen.store.quotes[&symbol("NVDA")].price
    };
    for i in 0.. {
        if price() < near {
            screen.send(Command::CreateRule(rule(
                &format!("rule {i}"),
                "NVDA",
                trigger,
                Side::Buy,
                3,
            )));
            screen.rest();
            if screen.seen().rule(&format!("rule {i}")).is_some() {
                break;
            }
        }
        assert!(i < 100, "the price never was below");
        screen.rest();
    }
    screen.hear("모의 규칙 실행");
    screen.wait("the order of the rule", |s| {
        let order = s.newest(TradeMode::Paper).unwrap();
        order.symbol == symbol("NVDA") && order.rule.is_some()
    });
    let seen = screen.seen();
    let rule = seen
        .store
        .rules
        .iter()
        .find(|r| r.draft.name.starts_with("rule"));
    let rule = rule.unwrap();
    assert_eq!(rule.state, RuleState::Done);
    assert!(
        rule.history[0].text.contains("모의 매수 3주 체결"),
        "{rule:?}"
    );
}

#[test]
fn a_daily_rule_is_looked_at_once_a_day() {
    let screen = Screen::samples();
    // It is always below 99.
    let trigger = Trigger::RsiAtMost {
        period: 14,
        value: dec!(99),
    };
    screen.send(Command::CreateRule(rule(
        "rsi",
        "KO",
        trigger,
        Side::Buy,
        1,
    )));
    let done = screen.wait_rule("rsi", RuleState::Done);
    assert!(done.history[0].text.contains("RSI(14)"), "{done:?}");
    let trigger = Trigger::RsiAtLeast {
        period: 14,
        value: dec!(99),
    };
    screen.send(Command::CreateRule(rule(
        "high",
        "KO",
        trigger,
        Side::Buy,
        1,
    )));
    screen.wait("a look", |s| {
        let rule = s.rule("high");
        rule.is_some_and(|r| r.history[0].text.contains("조건 미충족"))
    });
    screen.rest();
    // One entry for its start and one for the look.
    assert_eq!(screen.seen().rule("high").unwrap().history.len(), 2);
}

#[test]
fn a_daily_rule_doesnt_order_against_an_open_order() {
    let screen = Screen::samples();
    screen.order(buy("KO", dec!(50), 1));
    screen.hear("모의 주문 접수");
    let trigger = Trigger::RsiAtMost {
        period: 14,
        value: dec!(99),
    };
    screen.send(Command::CreateRule(rule(
        "rsi",
        "KO",
        trigger,
        Side::Sell,
        1,
    )));
    screen.hear("반대 방향의 미체결 주문이 있습니다");
    screen.wait_rule("rsi", RuleState::Failed);
}

#[test]
fn live_mode_needs_a_connection() {
    let screen = Screen::samples();
    screen.send(Command::SetMode(TradeMode::Live));
    screen.hear("실거래를 켤 수 없음");
    assert_eq!(screen.seen().store.mode, TradeMode::Paper);
    assert!(
        matches!(
            screen.seen().log.last(),
            Some(Event::Mode(TradeMode::Paper))
        ) || screen
            .seen()
            .log
            .iter()
            .rev()
            .take(20)
            .any(|e| matches!(e, Event::Mode(_)))
    );
}

#[test]
fn an_unknown_stock_gets_a_ticket_that_cant_be_sent() {
    let screen = Screen::samples();
    let ticket = screen.check(buy("XYZ", dec!(1), 1));
    assert!(ticket.blocks[0].contains("종목 정보"));
    screen.send(Command::ConfirmOrder(ticket.id));
    screen.hear("주문을 보내지 않음");
}
