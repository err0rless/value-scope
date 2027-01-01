//! An order exists once, whatever happens to its answer.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::json;

use super::hurry;
use super::server::{ACCOUNT, Act, Server, keys, refusal};
use crate::client::{Call, Client, Pace};
use crate::deliver::{Outcome, Start, deliver};
use crate::failure::Failure;
use crate::limiter::Group;

const ORDERS: &str = "/api/v1/orders";

fn order() -> Call {
    let body = json!({"clientOrderId": "key-1", "symbol": "AAPL", "side": "BUY",
        "orderType": "LIMIT", "price": "100", "quantity": "1"});
    Call::post(Group::Order, ORDERS, &body).of(ACCOUNT)
}

fn send(server: &Server) -> Outcome {
    let client = Client::new(server.addresses.clone(), keys(), hurry()).unwrap();
    deliver(&client, &order(), "orderId", Start::now(), &|| true)
}

#[test]
fn a_lost_answer_is_asked_for_again_with_the_same_id() {
    for act in [Act::DoAndHangUp, Act::DoAndPage(504), Act::HangUp] {
        let server = Server::start();
        server.world().trouble("POST", ORDERS, act, 1);
        let outcome = send(&server);
        let world = server.world();
        let sent = world.calls("POST", ORDERS);
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].body, sent[1].body);
        assert_eq!(sent[0].body["clientOrderId"], "key-1");
        assert_eq!(world.orders.len(), 1);
        assert_eq!(outcome, Outcome::Accepted(world.orders[0].id.clone()));
    }
}

#[test]
fn an_answer_that_never_comes_leaves_it_unknown() {
    let server = Server::start();
    server
        .world()
        .trouble("POST", ORDERS, Act::DoAndHangUp, usize::MAX);
    assert_eq!(send(&server), Outcome::Unknown);
    let world = server.world();
    assert_eq!(world.orders.len(), 1);
    assert_eq!(world.calls("POST", ORDERS).len(), 1 + hurry().resend.len());
}

#[test]
fn an_answered_error_is_never_sent_again() {
    for (status, code, is_known) in [
        (422, "insufficient-buying-power", true),
        (403, "order-blocked", true),
        (429, "rate-limit-exceeded", true),
        (401, "token-revoked", true),
        (500, "maintenance", true),
        // The documents don't rule out that it was made.
        (500, "internal-error", false),
        (409, "request-in-progress", false),
    ] {
        let server = Server::start();
        let act = Act::Say(status, refusal(code));
        server.world().trouble("POST", ORDERS, act, 1);
        match send(&server) {
            Outcome::Refused(failure) => assert!(is_known && failure.is(code), "{code}"),
            other => assert!(!is_known && other == Outcome::Unknown, "{code}: {other:?}"),
        }
        assert_eq!(server.world().calls("POST", ORDERS).len(), 1, "{code}");
    }
}

#[test]
fn a_refusal_after_a_lost_answer_doesnt_prove_anything() {
    let server = Server::start();
    {
        let mut world = server.world();
        world.trouble("POST", ORDERS, Act::DoAndHangUp, 1);
        let act = Act::Say(422, refusal("opposite-pending-order-exists"));
        world.trouble("POST", ORDERS, act, 1);
    }
    assert_eq!(send(&server), Outcome::Unknown);
    assert_eq!(server.world().calls("POST", ORDERS).len(), 2);
}

#[test]
fn passing_trouble_after_a_lost_answer_is_waited_out() {
    let server = Server::start();
    {
        let mut world = server.world();
        world.trouble("POST", ORDERS, Act::DoAndHangUp, 1);
        world.trouble("POST", ORDERS, Act::Revoke, 1);
        let act = Act::Say(409, refusal("request-in-progress"));
        world.trouble("POST", ORDERS, act, 1);
    }
    assert!(matches!(send(&server), Outcome::Accepted(_)));
    assert_eq!(server.world().orders.len(), 1);
    assert_eq!(server.world().issued, 2);
}

#[test]
fn stopping_ends_the_repetition() {
    let server = Server::start();
    server
        .world()
        .trouble("POST", ORDERS, Act::HangUp, usize::MAX);
    let client = Client::new(server.addresses.clone(), keys(), hurry()).unwrap();
    // True for the first request only.
    let asked = AtomicUsize::new(0);
    let still = || asked.fetch_add(1, Ordering::Relaxed) == 0;
    assert_eq!(
        deliver(&client, &order(), "orderId", Start::now(), &still),
        Outcome::Unknown
    );
    assert_eq!(server.world().calls("POST", ORDERS).len(), 1);
}

/// A connection whose next token takes this long.
fn slow_token(server: &Server, pace: Pace, millis: u64) -> Client {
    let client = Client::new(server.addresses.clone(), keys(), pace).unwrap();
    client.token().unwrap();
    let slow = Act::Wait(Duration::from_millis(millis));
    server.world().trouble("POST", "/oauth2/token", slow, 1);
    client
}

#[test]
fn an_order_that_waits_too_long_for_a_token_isnt_sent() {
    let server = Server::start();
    let pace = Pace {
        ticket: Duration::from_millis(60),
        ..hurry()
    };
    let client = slow_token(&server, pace, 150);
    let (_, serial) = client.token().unwrap();
    client.refuse(serial);
    let outcome = deliver(&client, &order(), "orderId", Start::now(), &|| true);
    assert_eq!(outcome, Outcome::Unsent(Failure::Late));
    assert!(server.world().calls("POST", ORDERS).is_empty());
}

#[test]
fn nothing_is_repeated_once_the_broker_may_have_forgotten_the_id() {
    let server = Server::start();
    let pace = Pace {
        memory: Duration::from_millis(700),
        ..hurry()
    };
    let client = slow_token(&server, pace, 900);
    let mut world = server.world();
    world.trouble("POST", ORDERS, Act::DoAndHangUp, 1);
    // So the next one has to wait for a token.
    world.trouble("POST", ORDERS, Act::Revoke, 1);
    drop(world);
    let outcome = deliver(&client, &order(), "orderId", Start::now(), &|| true);
    assert_eq!(outcome, Outcome::Unknown);
    let world = server.world();
    assert_eq!(world.calls("POST", ORDERS).len(), 2);
    assert_eq!(world.issued, 2);
}

#[test]
fn an_order_that_is_on_its_way_when_the_app_closes_may_exist() {
    let server = Server::start();
    let slow = Act::Wait(Duration::from_millis(300));
    server.world().trouble("POST", ORDERS, slow, 1);
    let client = Client::new(server.addresses.clone(), keys(), hurry()).unwrap();
    let outcome = std::thread::scope(|scope| {
        let sent = scope.spawn(|| deliver(&client, &order(), "orderId", Start::now(), &|| true));
        server.wait("the order", |w| !w.calls("POST", ORDERS).is_empty());
        client.close();
        sent.join().unwrap()
    });
    assert_eq!(outcome, Outcome::Unknown);
}

#[test]
fn trouble_with_the_token_means_that_no_order_has_left() {
    let server = Server::start();
    let act = Act::Page(502);
    server
        .world()
        .trouble("POST", "/oauth2/token", act, usize::MAX);
    assert_eq!(send(&server), Outcome::Unsent(Failure::Offline));
    assert!(server.world().calls("POST", ORDERS).is_empty());
}
