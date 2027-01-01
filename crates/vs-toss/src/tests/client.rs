//! The token, repeated reads and what is never repeated.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use vs_core::Secret;

use super::hurry;
use super::server::{Act, SECRET, Server, keys, refusal};
use crate::client::{Addresses, Call, Client, Keys};
use crate::failure::Failure;
use crate::limiter::Group;

fn client(server: &Server) -> Arc<Client> {
    Arc::new(Client::new(server.addresses.clone(), keys(), hurry()).unwrap())
}

fn prices() -> Call {
    Call::get(Group::MarketData, "/api/v1/prices").with("symbols", "AAPL")
}

fn order(key: &str) -> Call {
    let body = json!({"clientOrderId": key, "symbol": "AAPL", "side": "BUY",
        "orderType": "LIMIT", "price": "100", "quantity": "1"});
    Call::post(Group::Order, "/api/v1/orders", &body).of(super::server::ACCOUNT)
}

#[test]
fn threads_that_need_a_token_at_once_share_one() {
    let server = Server::start();
    server.world().trouble(
        "POST",
        "/oauth2/token",
        Act::Wait(Duration::from_millis(50)),
        1,
    );
    let client = client(&server);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| client.read(&prices()).unwrap());
        }
    });
    let world = server.world();
    assert_eq!(world.issued, 1);
    assert_eq!(world.calls("GET", "/api/v1/prices").len(), 8);
}

#[test]
fn a_token_that_is_revoked_on_the_way_is_replaced_once() {
    let server = Server::start();
    let client = client(&server);
    client.read(&prices()).unwrap();
    server
        .world()
        .trouble("GET", "/api/v1/prices", Act::Revoke, 1);
    client.read(&prices()).unwrap();
    let world = server.world();
    assert_eq!(world.issued, 2);
    assert_eq!(world.calls("GET", "/api/v1/prices").len(), 3);
}

#[test]
fn many_requests_with_a_revoked_token_get_one_new_token() {
    let server = Server::start();
    let client = client(&server);
    client.read(&prices()).unwrap();
    server.world().token = Some("someone-elses".into());
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| client.read(&prices()).unwrap());
        }
    });
    assert_eq!(server.world().issued, 2);
}

#[test]
fn two_programs_with_the_same_key_dont_fight_forever() {
    let server = Server::start();
    let client = client(&server);
    let mut failures = Vec::new();
    for _ in 0..8 {
        server.world().token = Some("someone-elses".into());
        failures.extend(client.read(&prices()).err());
    }
    assert!(failures.contains(&Failure::Contested), "{failures:?}");
    assert!(server.world().issued <= 5);
    assert!(Failure::Contested.text().contains("다른 프로그램"));
}

#[test]
fn a_wrong_key_is_asked_about_once() {
    let server = Server::start();
    let wrong = Keys {
        id: Secret("wrong-id".into()),
        secret: Secret(SECRET.into()),
    };
    let client = Client::new(server.addresses.clone(), wrong, hurry()).unwrap();
    let failure = client.read(&prices()).unwrap_err();
    assert!(failure.is("invalid_client"), "{failure:?}");
    assert!(failure.text().contains("키가 올바르지 않습니다"));
    assert_eq!(server.world().calls("POST", "/oauth2/token").len(), 1);
}

#[test]
fn reading_waits_as_long_as_the_server_asks() {
    let server = Server::start();
    let client = client(&server);
    client.read(&prices()).unwrap();
    server
        .world()
        .trouble("GET", "/api/v1/prices", Act::Busy("0.2"), 1);
    let start = Instant::now();
    client.read(&prices()).unwrap();
    assert!(start.elapsed() >= Duration::from_millis(200));
    assert_eq!(server.world().calls("GET", "/api/v1/prices").len(), 3);
}

#[test]
fn reading_survives_a_lost_answer_and_an_error_page() {
    let server = Server::start();
    let client = client(&server);
    server
        .world()
        .trouble("GET", "/api/v1/prices", Act::HangUp, 1);
    server
        .world()
        .trouble("GET", "/api/v1/prices", Act::Page(502), 1);
    client.read(&prices()).unwrap();
    assert_eq!(server.world().calls("GET", "/api/v1/prices").len(), 3);
    // It gives up at some point, and doesn't repeat what can't get better.
    server
        .world()
        .trouble("GET", "/api/v1/prices", Act::Page(502), 9);
    assert_eq!(client.read(&prices()), Err(Failure::Strange(502)));
    let server = Server::start();
    let client = self::client(&server);
    let unknown = Call::get(Group::MarketData, "/api/v1/prices").with("symbols", "NOPE");
    assert!(client.read(&unknown).unwrap_err().is("stock-not-found"));
    assert_eq!(server.world().calls("GET", "/api/v1/prices").len(), 1);
}

#[test]
fn an_order_is_sent_once_whatever_the_answer_is() {
    for (act, expected) in [
        (Act::HangUp, Failure::Lost),
        (Act::Page(503), Failure::Strange(503)),
    ] {
        let server = Server::start();
        let client = client(&server);
        server.world().trouble("POST", "/api/v1/orders", act, 1);
        assert_eq!(client.send(&order("a"), &|| true), Err(expected));
        assert_eq!(server.world().calls("POST", "/api/v1/orders").len(), 1);
    }
    for (act, code) in [
        (Act::Busy("0"), "rate-limit-exceeded"),
        (Act::Revoke, "token-revoked"),
        (Act::Say(500, refusal("internal-error")), "internal-error"),
    ] {
        let server = Server::start();
        let client = client(&server);
        server.world().trouble("POST", "/api/v1/orders", act, 1);
        let failure = client.send(&order("a"), &|| true).unwrap_err();
        assert!(failure.is(code), "{failure:?}");
        assert_eq!(server.world().calls("POST", "/api/v1/orders").len(), 1);
    }
}

#[test]
fn an_order_isnt_sent_once_everything_is_stopped() {
    let server = Server::start();
    let client = client(&server);
    assert_eq!(client.send(&order("a"), &|| false), Err(Failure::Stopped));
    assert!(server.world().calls("POST", "/api/v1/orders").is_empty());
}

#[test]
fn a_new_token_waits_for_the_order_on_its_way() {
    let server = Server::start();
    let client = client(&server);
    client.read(&prices()).unwrap();
    server.world().trouble(
        "POST",
        "/api/v1/orders",
        Act::Wait(Duration::from_millis(150)),
        1,
    );
    std::thread::scope(|scope| {
        let sent = scope.spawn(|| client.send(&order("a"), &|| true));
        server.wait("the order arrives", |w| {
            !w.calls("POST", "/api/v1/orders").is_empty()
        });
        // Somebody finds the token refused while the order is on its way.
        let (_, serial) = client.token().unwrap();
        client.refuse(serial);
        client.read(&prices()).unwrap();
        sent.join().unwrap().unwrap();
    });
    assert_eq!(server.world().issued, 2);
}

#[test]
fn nobody_listens_is_known_before_anything_is_sent() {
    // Not the port of a server that has ended: another test could get the same one.
    let addresses = Addresses {
        api: "http://127.0.0.1:1".into(),
        socket: "ws://127.0.0.1:1/ws/v1".into(),
    };
    let client = Client::new(addresses, keys(), hurry()).unwrap();
    assert_eq!(client.send(&order("a"), &|| true), Err(Failure::Offline));
    assert!(Failure::Offline.text().contains("인터넷"));
}

#[test]
fn closing_ends_a_request_in_the_middle() {
    let server = Server::start();
    let client = client(&server);
    client.read(&prices()).unwrap();
    server.world().trouble(
        "GET",
        "/api/v1/prices",
        Act::Wait(Duration::from_secs(3)),
        1,
    );
    let start = Instant::now();
    std::thread::scope(|scope| {
        let reading = scope.spawn(|| client.read(&prices()));
        server.wait("the request arrives", |w| {
            w.calls("GET", "/api/v1/prices").len() == 2
        });
        client.close();
        assert_eq!(reading.join().unwrap(), Err(Failure::Stopped));
    });
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(client.read(&prices()), Err(Failure::Stopped));
}

#[test]
fn secrets_dont_show_in_anything_that_is_printed() {
    let server = Server::start();
    let client = client(&server);
    client.read(&prices()).unwrap();
    let (token, _) = client.token().unwrap();
    server.world().trouble(
        "GET",
        "/api/v1/prices",
        Act::Say(403, refusal("forbidden")),
        1,
    );
    let failure = client.read(&prices()).unwrap_err();
    let printed = format!("{client:?} {:?} {failure:?} {}", keys(), failure.text());
    for secret in [SECRET, token.0.as_str(), super::server::ID] {
        assert!(!printed.contains(secret), "{printed}");
    }
}
