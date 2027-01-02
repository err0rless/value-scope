//! Keys, the connection, the account and the files, as the user meets them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rust_decimal::dec;
use serde_json::json;
use vs_core::{Command, Event, Link, OrderState, Origin, Secret, Source, TradeMode, Trigger};

use super::screen::{Screen, Seen, buy, rule, symbol};
use super::server::{ACCOUNT, Act, ID, NUMBER, OTHER, SECRET, keys, refusal};
use crate::{disk, vault};

fn save(screen: &Screen, id: &str, secret: &str) {
    screen.send(Command::SaveTossKeys {
        id: Secret(id.into()),
        secret: Secret(secret.into()),
    });
}

fn link(seen: &super::screen::Seen) -> &Link {
    seen.store.link(Source::Toss)
}

#[track_caller]
fn wait_link(screen: &Screen, text: &str) {
    screen.wait(
        text,
        |s| matches!(link(s), Link::Failed(why) if why.contains(text)),
    );
}

/// Nothing at the server answers any more, until it is calm again.
fn go_dark(screen: &Screen) {
    let mut world = screen.server.world();
    world.trouble("GET", "/", Act::HangUp, usize::MAX);
    world.trouble("POST", "/", Act::HangUp, usize::MAX);
}

#[test]
fn keys_are_stored_once_they_have_worked() {
    let screen = Screen::samples();
    save(&screen, ID, SECRET);
    screen.wait("the account", |s| s.store.account_portfolio.is_some());
    assert_eq!(vault::get(&screen.vault), Some(keys().joined()));
    let seen = screen.seen();
    assert_eq!(link(&seen), &Link::Connected);
    let (accounts, chosen) = (&seen.store.accounts, seen.store.account);
    assert_eq!(
        (accounts[0].label.as_str(), chosen),
        ("···· 1234", Some(ACCOUNT))
    );
    let real = seen.store.portfolio().unwrap();
    assert_eq!((real.mode, real.origin), (TradeMode::Live, Origin::Live));
    // The one on paper starts anew with real prices, without the made-up holdings.
    drop(seen);
    screen.wait("money on paper", |s| {
        s.store
            .paper_portfolio
            .as_ref()
            .is_some_and(|p| p.origin == Origin::Live)
    });
    assert!(
        screen
            .seen()
            .store
            .paper_portfolio
            .as_ref()
            .unwrap()
            .holdings
            .is_empty()
    );
}

#[test]
fn the_holdings_of_the_samples_end_with_them_while_trading_is_off() {
    let mut screen = Screen::off();
    screen.trades = false;
    screen.start();
    screen.wait("the samples", |s| s.store.portfolio().is_some());
    let odd = Act::Say(400, refusal("odd"));
    let mut world = screen.server.world();
    world.trouble("GET", "/api/v1/holdings", odd, usize::MAX);
    drop(world);
    save(&screen, ID, SECRET);
    screen.wait("the connection", |s| link(s) == &Link::Connected);
    screen.rest();
    assert!(screen.seen().store.portfolio().is_none());
}

#[test]
fn who_buys_a_stock_in_the_samples_isnt_told_of_the_real_one() {
    let screen = Screen::samples();
    let stock = symbol("005930");
    screen.send(Command::Open(stock.clone()));
    let has_flows = |s: &Seen| s.store.flows.get(&stock).is_some_and(|f| !f.is_empty());
    screen.wait("made-up investors", has_flows);
    let path = "/api/v1/stocks/005930/investor-trading";
    let mut world = screen.server.world();
    world.trouble("GET", path, Act::Page(502), usize::MAX);
    drop(world);
    save(&screen, ID, SECRET);
    screen.wait("the connection", |s| link(s) == &Link::Connected);
    assert!(!has_flows(&screen.seen()));
}

#[test]
fn wrong_keys_say_so_and_arent_stored() {
    let screen = Screen::samples();
    save(&screen, "  ", SECRET);
    screen.hear("키를 저장하지 않음: client_id와 client_secret을 빠짐없이");
    save(&screen, ID, "another-secret");
    screen.hear("키를 저장하지 않음: 키가 올바르지 않습니다. 토스증권 웹 > 설정 > Open API");
    wait_link(&screen, "키가 올바르지 않습니다");
    assert_eq!(vault::get(&screen.vault), None);
    // Asking again and again wouldn't help.
    let issued = || screen.server.world().calls("POST", "/oauth2/token").len();
    let before = issued();
    screen.rest();
    assert_eq!(issued(), before);
    // The samples go on.
    let count = screen.seen().log.len();
    screen.wait("prices that move", |s| {
        s.log[count..]
            .iter()
            .any(|e| matches!(e, Event::Quote(q) if q.origin == Origin::Sample))
    });
}

#[test]
fn old_keys_stay_if_the_new_ones_are_wrong() {
    let screen = Screen::connected();
    save(&screen, ID, "another-secret");
    screen.hear("키를 저장하지 않음");
    screen.wait("the old connection", |s| link(s) == &Link::Connected);
    assert_eq!(vault::get(&screen.vault), Some(keys().joined()));
}

#[test]
fn an_address_that_isnt_allowed_is_explained_and_the_keys_wait() {
    let screen = Screen::samples();
    let denied = json!({"error": "access_denied", "error_description": "IP not allowed"});
    screen
        .server
        .world()
        .trouble("POST", "/oauth2/token", Act::Say(403, denied), 1);
    save(&screen, ID, SECRET);
    wait_link(&screen, "허용 IP 관리에 이 컴퓨터의 현재 공인 IP를 추가");
    screen.hear("연결되면 키를 저장합니다");
    assert_eq!(vault::get(&screen.vault), None);
    // The user has allowed it and doesn't have to enter the keys again.
    screen.send(Command::Reconnect);
    screen.wait("the connection", |s| link(s) == &Link::Connected);
    assert!(vault::get(&screen.vault).is_some());
}

#[test]
fn without_a_network_new_keys_are_tried_again() {
    let screen = Screen::samples();
    go_dark(&screen);
    save(&screen, ID, SECRET);
    wait_link(&screen, "");
    screen.hear("연결되면 키를 저장합니다");
    assert_eq!(vault::get(&screen.vault), None);
    screen.server.world().calm();
    screen.wait("the connection", |s| link(s) == &Link::Connected);
    assert!(vault::get(&screen.vault).is_some());
}

#[test]
fn stored_keys_connect_by_themselves_even_if_the_start_goes_wrong() {
    let mut screen = Screen::off();
    let busy = json!({"error": {"requestId": "x", "code": "maintenance", "message": "",
        "data": {"retryAfterSeconds": 600}}});
    screen
        .server
        .world()
        .trouble("GET", "/api/v1/accounts", Act::Say(503, busy), 3);
    screen.store_keys();
    screen.start();
    wait_link(&screen, "점검 중입니다. 약 10분 뒤");
    // Made-up prices would only confuse someone who has an account.
    assert!(
        screen
            .seen()
            .store
            .quotes
            .values()
            .all(|q| q.origin == Origin::Live)
    );
    screen.wait("the account", |s| s.store.account_portfolio.is_some());
}

#[test]
fn without_keys_the_samples_come_back_and_paper_money_is_kept_apart() {
    let screen = Screen::connected();
    screen.order(buy("AAPL", dec!(200.01), 3));
    let held = |s: &super::screen::Seen| {
        let paper = s.store.paper_portfolio.as_ref()?;
        let holding = paper.holdings.iter().find(|h| h.symbol == symbol("AAPL"))?;
        Some((holding.quantity, paper.origin))
    };
    screen.wait("three shares", |s| held(s) == Some((dec!(3), Origin::Live)));
    screen.send(Command::DeleteTossKeys);
    screen.wait("samples", |s| {
        link(s) == &Link::Missing
            && s.store
                .portfolio()
                .is_some_and(|p| p.origin == Origin::Sample)
    });
    assert_eq!(vault::get(&screen.vault), None);
    assert!(screen.seen().store.accounts.is_empty());
    let samples = held(&screen.seen());
    assert_ne!(samples.map(|h| h.0), Some(dec!(3)));
    save(&screen, ID, SECRET);
    screen.wait("three shares again", |s| {
        held(s) == Some((dec!(3), Origin::Live))
    });
}

#[test]
fn what_goes_on_without_keys_is_mentioned() {
    let screen = Screen::live();
    let trigger = Trigger::PriceAtMost(dec!(190));
    let draft = rule("남는 규칙", "AAPL", trigger, vs_core::Side::Buy, 1);
    screen.send(Command::CreateRule(draft));
    screen.hear("규칙 등록");
    screen.order(buy("NVDA", dec!(140), 1));
    screen.hear("주문 접수");
    screen.send(Command::DeleteTossKeys);
    screen.hear(
        "실거래가 남아 있음: 미체결 주문 1건, 규칙 1개. 키를 삭제해도 토스증권에서 계속 \
         작동합니다",
    );
    assert_eq!(screen.seen().store.mode, TradeMode::Paper);
    assert_eq!(screen.server.world().conditionals.len(), 1);
}

#[test]
fn a_lost_connection_comes_back_by_itself() {
    let screen = Screen::live();
    go_dark(&screen);
    screen.server.cut();
    screen.wait("no connection", |s| matches!(link(s), Link::Failed(_)));
    // Nothing can be ordered meanwhile, but the mode is still what the user has chosen.
    let ticket = screen.check(buy("AAPL", dec!(190), 1));
    assert_eq!((ticket.mode, ticket.blocks.len()), (TradeMode::Live, 1));
    // What was known is still there.
    assert!(screen.seen().store.account_portfolio.is_some());
    screen.server.world().calm();
    screen.wait("the connection", |s| link(s) == &Link::Connected);
    assert_eq!(screen.seen().store.mode, TradeMode::Live);
    let ticket = screen.check(buy("AAPL", dec!(190), 1));
    assert_eq!(ticket.blocks, [""; 0]);
}

#[test]
fn a_key_that_is_taken_away_ends_live_mode() {
    let screen = Screen::live();
    let mut world = screen.server.world();
    let gone = json!({"error": "invalid_client", "error_description": "gone"});
    world.trouble("POST", "/oauth2/token", Act::Say(401, gone), 99);
    world.token = None;
    drop(world);
    wait_link(&screen, "키가 올바르지 않습니다");
    screen.hear("실거래 모드 꺼짐");
    assert_eq!(screen.seen().store.mode, TradeMode::Paper);
}

#[test]
fn a_new_token_for_somebody_else_isnt_noticed() {
    let screen = Screen::connected();
    screen.server.world().token = Some("someone-elses".into());
    screen
        .server
        .world()
        .prices
        .insert("AAPL".into(), dec!(210));
    screen.wait("the next price", |s| {
        s.store.quotes[&symbol("AAPL")].price == dec!(210)
    });
    let changes = screen.seen();
    let links = changes
        .log
        .iter()
        .filter(|e| matches!(e, Event::Link(..)))
        .count();
    // Connecting and connected.
    assert_eq!(links, 2);
    drop(changes);
    assert_eq!(screen.server.world().issued, 2);
}

#[test]
fn a_second_window_leaves_the_account_alone() {
    let mut screen = Screen::off();
    let _first = disk::lock(&screen.dir).unwrap();
    screen.store_keys();
    screen.start();
    wait_link(&screen, "이미 실행 중입니다");
    screen.wait("samples", |s| s.store.portfolio().is_some());
    save(&screen, ID, SECRET);
    screen.hear("키를 저장하지 않음: ValueScope가 이미 실행 중입니다");
    screen.send(Command::Watch(symbol("NVDA"), true));
    screen.send(Command::Reconnect);
    screen.rest();
    screen.stop();
    assert!(screen.server.world().seen.is_empty());
    let files: Vec<_> = std::fs::read_dir(&*screen.dir).unwrap().collect();
    assert_eq!(files.len(), 1, "{files:?}");
}

/// What arrives after that is dropped, so nobody may go on waiting for it.
#[test]
fn what_was_on_its_way_before_a_change_can_be_asked_for_again() {
    let apple = symbol("AAPL");
    let questions = [
        ("/api/v1/sectors", Command::LoadDetail(apple.clone())),
        (
            "/api/v1/transactions",
            Command::LoadIncome(Some(Vec::new())),
        ),
        ("/api/v1/stocks", Command::LoadScreening),
    ];
    for change in [Command::Reconnect, Command::SelectAccount(OTHER)] {
        let screen = Screen::with_two_accounts();
        screen.rest();
        let gate = Arc::new(AtomicBool::new(false));
        for (path, question) in &questions {
            let late = Act::Late(gate.clone());
            let mut world = screen.server.world();
            world.trouble("GET", path, late, usize::MAX);
            let before = world.calls("GET", path).len();
            drop(world);
            screen.send(question.clone());
            screen
                .server
                .wait(path, |w| w.calls("GET", path).len() > before);
        }
        let answers = |s: &Seen| {
            let is_listed = s.log.iter().any(|e| matches!(e, Event::Listed(..)));
            let has_sectors = s.store.sectors.contains_key(&apple);
            [has_sectors, s.store.received.is_some(), is_listed]
        };
        screen.rest();
        assert_eq!(answers(&screen.seen()), [false; 3]);
        let count = screen.seen().log.len();
        screen.send(change);
        screen.wait("the change", |s| {
            let is_over = |e: &Event| match e {
                Event::Link(_, link) => *link == Link::Connected,
                Event::Accounts(_, chosen) => *chosen == Some(OTHER),
                _ => false,
            };
            s.log[count..].iter().any(is_over)
        });
        screen.server.world().calm();
        gate.store(true, Ordering::Relaxed);
        screen.rest();
        assert_eq!(answers(&screen.seen()), [false; 3]);
        for (_, question) in &questions {
            screen.send(question.clone());
        }
        screen.wait("the answers", |s| answers(s) == [true; 3]);
    }
}

#[test]
fn an_account_of_somebody_else_isnt_taken_for_the_one_before() {
    let screen = Screen::connected();
    screen.send(Command::LoadIncome(Some(Vec::new())));
    screen.wait("the dividends", |s| s.store.received.is_some());
    // Other keys may lead to an account with the same id.
    screen.server.world().accounts = json!([
        {"accountNo": "00000009999", "accountSeq": ACCOUNT, "accountType": "BROKERAGE"}
    ]);
    save(&screen, ID, SECRET);
    screen.wait("the other account", |s| {
        let accounts = &s.store.accounts;
        accounts.iter().any(|a| a.label == "···· 9999")
    });
    assert!(screen.seen().store.received.is_none());
}

#[test]
fn another_account_has_its_own_money_and_orders() {
    let mut screen = Screen::with_two_accounts();
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수");
    let ticket = screen.check(buy("NVDA", dec!(140), 1));
    screen.send(Command::SelectAccount(7));
    screen.hear("계좌가 바뀌어 모의투자로 전환했습니다");
    screen.wait("the other account", |s| {
        let real = s.store.account_portfolio.as_ref();
        s.store.account == Some(7) && real.is_some_and(|p| p.holdings.is_empty())
    });
    assert!(screen.seen().store.orders.is_empty());
    screen.send(Command::ConfirmOrder(ticket.id));
    screen.hear("거래 모드나 계좌, 연결이 바뀌었습니다");
    // What was sent counts for both, as the limits are about the user.
    screen.go_live(300_000, 300_000, 9);
    let ticket = screen.check(buy("AAPL", dec!(190), 1));
    assert!(ticket.blocks[0].contains("하루 매수 한도"), "{ticket:?}");
    screen.go_live(50_000_000, 50_000_000, 9);
    screen.order(buy("NVDA", dec!(140), 1));
    screen.hear("주문 접수: 종목 NVDA");
    let accounts: Vec<Option<String>> = {
        let sent = screen.server.world().calls("POST", "/api/v1/orders");
        sent.into_iter().map(|s| s.account).collect()
    };
    assert_eq!(accounts, [Some("3".into()), Some("7".into())]);
    // Stopping reaches the orders of both.
    screen.send(Command::StopAll);
    screen.hear("실거래 주문 2건의 취소를 요청했습니다");
    // The choice is kept.
    screen.stop();
    screen.start();
    screen.wait("the other account", |s| s.store.account == Some(7));
}

#[test]
fn without_an_account_only_paper_is_left() {
    let mut screen = Screen::off();
    screen.server.world().accounts = json!([]);
    screen.store_keys();
    screen.start();
    screen.hear("계좌 없음");
    screen.wait("money on paper", |s| s.store.portfolio().is_some());
    screen.wait("prices", |s| {
        !s.store.quotes.is_empty() && !s.store.hours.is_empty()
    });
    screen.send(Command::SetMode(TradeMode::Live));
    screen.hear("실거래를 켤 수 없음: 주문할 수 있는 계좌가 없습니다");
    screen.order(buy("AAPL", dec!(201), 1));
    screen.hear("모의 체결");
}

#[test]
fn closing_the_app_doesnt_wait_for_prices() {
    let mut screen = Screen::connected();
    let slow = Act::Wait(Duration::from_secs(4));
    screen.server.world().trouble("GET", "/api/v1/", slow, 50);
    screen.rest();
    let start = Instant::now();
    screen.stop();
    assert!(
        start.elapsed() < Duration::from_millis(700),
        "{:?}",
        start.elapsed()
    );
    let count = screen.seen().log.len();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(screen.seen().log.len(), count);
}

#[test]
fn closing_the_app_waits_for_the_answer_to_an_order() {
    let mut screen = Screen::live();
    let slow = Act::Wait(Duration::from_millis(300));
    screen
        .server
        .world()
        .trouble("POST", "/api/v1/orders", slow, 1);
    screen.order(buy("AAPL", dec!(190), 1));
    screen.server.wait("the order", |w| {
        !w.calls("POST", "/api/v1/orders").is_empty()
    });
    // Meanwhile the keys can't be changed.
    save(&screen, ID, SECRET);
    screen.hear("키를 저장하지 않음: 토스증권으로 보낸 주문을 아직 처리하고 있습니다");
    screen.stop();
    assert_eq!(screen.server.world().orders.len(), 1);
    screen.start();
    screen.wait("the order", |s| {
        s.newest(TradeMode::Live)
            .is_some_and(|o| o.state == OrderState::Pending)
    });
    screen.rest();
    // Nobody had to look for it, and it wasn't taken back.
    assert!(!screen.seen().has_told("확인했습니다"));
    let world = screen.server.world();
    assert_eq!(world.calls("POST", "/api/v1/orders").len(), 1);
    assert_eq!(world.orders[0].status, "PENDING");
}

#[test]
fn nothing_secret_is_shown_or_written() {
    let mut screen = Screen::live();
    screen.order(buy("AAPL", dec!(190), 1));
    screen.hear("주문 접수");
    let trigger = Trigger::PriceAtMost(dec!(190));
    let draft = rule("규칙", "AAPL", trigger, vs_core::Side::Buy, 1);
    screen.send(Command::CreateRule(draft));
    screen.hear("규칙 등록");
    save(&screen, ID, "another-secret");
    screen.hear("키를 저장하지 않음");
    let echo = json!({"error": {"requestId": "x", "code": "something-new",
        "message": format!("not allowed for {ID}"), "data": null}});
    screen.wait("the connection", |s| link(s) == &Link::Connected);
    screen.go_live(50_000_000, 50_000_000, 9);
    screen
        .server
        .world()
        .trouble("POST", "/api/v1/orders", Act::Say(422, echo), 1);
    screen.order(buy("NVDA", dec!(140), 1));
    screen.hear("주문이 거부됨");
    screen.stop();
    let mut all = format!("{:?}", screen.seen().log);
    for file in std::fs::read_dir(&*screen.dir).unwrap() {
        all += &String::from_utf8_lossy(&std::fs::read(file.unwrap().path()).unwrap());
    }
    let token = screen.server.world().token.clone().unwrap();
    for secret in [SECRET, "another-secret", NUMBER, "000001234", &token] {
        assert!(!all.contains(secret), "{secret}");
    }
    assert!(all.contains("AAPL"));
    assert!(!all.contains(ID), "the client id");
}

#[test]
fn a_damaged_file_costs_at_most_the_last_change() {
    let mut screen = Screen::connected();
    for price in [dec!(200.01), dec!(200.02)] {
        screen.order(buy("AAPL", price, 1));
    }
    let held = |s: &super::screen::Seen| {
        let paper = s.store.paper_portfolio.as_ref();
        paper.and_then(|p| Some(p.holdings.first()?.quantity))
    };
    screen.wait("two shares", |s| held(s) == Some(dec!(2)));
    screen.stop();
    std::fs::write(screen.dir.join("paper-live.json"), "{\"cash\": {\"krw").unwrap();
    std::fs::write(screen.dir.join("settings.json"), [0, 159]).unwrap();
    std::fs::write(screen.dir.join("stocks.json"), "[]").unwrap();
    screen.start();
    screen.hear("모의투자 파일이 손상됨: 바로 전 상태로 되돌렸습니다");
    screen.hear("설정 파일이 손상됨");
    screen.wait("shares", |s| held(s).is_some_and(|q| q >= dec!(1)));
    screen.wait("the connection", |s| link(s) == &Link::Connected);
}

#[test]
fn an_answer_that_makes_no_sense_breaks_nothing() {
    let screen = Screen::connected();
    let mut world = screen.server.world();
    for (path, body) in [
        (
            "/api/v1/prices",
            json!({"result": [{"symbol": "AAPL", "lastPrice": "a lot"}, 7]}),
        ),
        (
            "/api/v1/holdings",
            json!({"result": {"items": [{"symbol": null}], "marketValue": 3}}),
        ),
        (
            "/api/v1/orders",
            json!({"result": {"orders": [{"orderId": 5}], "nextCursor": {}}}),
        ),
        ("/api/v1/buying-power", json!([])),
        (
            "/api/v1/market-calendar/US",
            json!({"result": {"today": {"date": "soon"}}}),
        ),
        ("/api/v1/rankings", json!({"result": null})),
        (
            "/api/v1/conditional-orders",
            json!({"result": {"conditionalOrders": "none"}}),
        ),
        (
            "/api/v1/stocks",
            json!({"result": [{"symbol": "AAPL", "status": "SOMETHING_NEW"}]}),
        ),
    ] {
        world.trouble("GET", path, Act::Say(200, body), 2);
    }
    world.trouble(
        "GET",
        "/api/v1/exchange-rate",
        Act::Say(200, refusal("odd")),
        1,
    );
    drop(world);
    screen.send(Command::Refresh);
    screen.rest();
    screen
        .server
        .world()
        .prices
        .insert("AAPL".into(), dec!(222));
    screen.wait("the next price", |s| {
        s.store.quotes[&symbol("AAPL")].price == dec!(222)
    });
    assert!(!screen.seen().has_told("내부 오류"));
}
