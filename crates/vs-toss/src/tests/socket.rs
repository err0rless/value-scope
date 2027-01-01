//! The connection for prices comes back by itself and follows what is asked for.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use rust_decimal::dec;
use serde_json::json;
use vs_core::Symbol;

use super::hurry;
use super::server::{ACCOUNT, Server, keys};
use crate::client::Client;
use crate::socket::{News, Socket, Topics};

fn client(server: &Server) -> Arc<Client> {
    Arc::new(Client::new(server.addresses.clone(), keys(), hurry()).unwrap())
}

fn open(client: Arc<Client>) -> (Socket, Receiver<News>) {
    let (sender, news) = channel();
    let socket = Socket::open(client, move |n| {
        let _ = sender.send(n);
    });
    (socket, news)
}

fn topics(symbol: &str) -> Topics {
    Topics {
        symbol: Some(Symbol::new(symbol)),
        account: Some(ACCOUNT),
    }
}

#[track_caller]
fn wait(news: &Receiver<News>, is_it: impl Fn(&News) -> bool) -> News {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if let Ok(news) = news.recv_timeout(Duration::from_millis(50))
            && is_it(&news)
        {
            return news;
        }
    }
    panic!("nothing like that has come");
}

fn trade(price: &str) -> serde_json::Value {
    json!({"price": price, "volume": "1", "timestamp": "2026-07-02T23:00:00+09:00"})
}

#[test]
fn prices_come_as_they_change() {
    let server = Server::start();
    let (socket, news) = open(client(&server));
    socket.follow(topics("AAPL"));
    wait(&news, |n| *n == News::Up(topics("AAPL")));
    server.publish("trade:us:AAPL", trade("201.5"));
    let is_it =
        |n: &News| matches!(n, News::Price(s, p, _) if s.as_str() == "AAPL" && *p == dec!(201.5));
    wait(&news, is_it);
    server.publish(&format!("personal:order:{ACCOUNT}"), json!({}));
    wait(&news, |n| *n == News::Order);
    // Another stock replaces the first one.
    socket.follow(topics("005930"));
    wait(&news, |n| *n == News::Up(topics("005930")));
    assert!(!server.is_heard("trade:us:AAPL") && server.is_heard("trade:kr:005930"));
}

#[test]
fn a_lost_connection_comes_back_with_the_same_topics() {
    let server = Server::start();
    let (socket, news) = open(client(&server));
    socket.follow(topics("AAPL"));
    wait(&news, |n| *n == News::Up(topics("AAPL")));
    server.cut();
    wait(&news, |n| *n == News::Down);
    wait(&news, |n| *n == News::Up(topics("AAPL")));
    server.publish("trade:us:AAPL", trade("202"));
    wait(&news, |n| matches!(n, News::Price(..)));
}

#[test]
fn a_revoked_token_is_replaced_for_the_connection_too() {
    let server = Server::start();
    let client = client(&server);
    client.token().unwrap();
    server.world().token = Some("someone-elses".into());
    let (socket, news) = open(client);
    socket.follow(topics("AAPL"));
    wait(&news, |n| *n == News::Up(topics("AAPL")));
    assert_eq!(server.world().issued, 2);
}

#[test]
fn nothing_goes_on_after_the_end() {
    let server = Server::start();
    let (socket, news) = open(client(&server));
    socket.follow(topics("AAPL"));
    wait(&news, |n| matches!(n, News::Up(_)));
    drop(socket);
    let start = Instant::now();
    // The thread ends and with it the other end of the channel.
    while news.recv().is_ok() {}
    assert!(start.elapsed() < Duration::from_secs(2));
}
