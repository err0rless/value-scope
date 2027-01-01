//! Prices, books and changes of orders as they happen. What is missed without a connection
//! has to be asked for again, so nothing may depend on this alone.

use std::io::{self, ErrorKind};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rust_decimal::Decimal;
use serde_json::{Value, json};
use tungstenite::client::{ClientRequestBuilder, client_with_config};
use tungstenite::http::Uri;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Error, HandshakeError, Message, WebSocket, client_tls_with_config};
use vs_core::{Country, OrderBook, Symbol, Time};

use crate::client::{AGENT, Client, random};
use crate::wire::{self, Fields};

/// How long a read waits, and so how late anything else is noticed.
const LOOK: Duration = Duration::from_millis(100);
/// A busy stock trades hundreds of times a second. Nobody can see that.
const CALM: Duration = Duration::from_millis(50);
/// The server hangs up after 180 seconds without a word from this side.
const PING: Duration = Duration::from_secs(60);
const SILENCE: Duration = Duration::from_secs(90);
/// The server takes five lists of subscriptions in a second.
const DECLARE: Duration = Duration::from_millis(250);

/// What to follow.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Topics {
    pub symbol: Option<Symbol>,
    pub account: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// From now on nothing about these topics is missed.
    Up(Topics),
    Down,
    Price(Symbol, Decimal, Option<Time>),
    Book(OrderBook),
    /// Something has happened to an order.
    Order,
    /// Something has happened to a conditional order.
    Rule,
}

struct Shared {
    wanted: Mutex<Topics>,
    is_over: AtomicBool,
}

impl Shared {
    fn wanted(&self) -> MutexGuard<'_, Topics> {
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Keeps one connection until it is dropped or the client is closed.
pub struct Socket {
    shared: Arc<Shared>,
}

impl Socket {
    pub fn open(client: Arc<Client>, tell: impl Fn(News) + Send + 'static) -> Self {
        let shared = Arc::new(Shared {
            wanted: Mutex::default(),
            is_over: AtomicBool::new(false),
        });
        let line = Line {
            client,
            shared: shared.clone(),
            tell: Box::new(tell),
        };
        let thread = std::thread::Builder::new().name("toss-socket".into());
        // Without the thread the app asks for prices instead.
        let _ = thread.spawn(move || line.keep());
        Self { shared }
    }

    pub fn follow(&self, topics: Topics) {
        *self.shared.wanted() = topics;
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.shared.is_over.store(true, Ordering::Relaxed);
    }
}

type Wire = WebSocket<MaybeTlsStream<TcpStream>>;

/// Why there is no connection.
enum Trouble {
    /// The token isn't valid any more.
    Token(u64),
    Other,
}

struct Line {
    client: Arc<Client>,
    shared: Arc<Shared>,
    tell: Box<dyn Fn(News) + Send>,
}

impl Line {
    fn is_over(&self) -> bool {
        self.shared.is_over.load(Ordering::Relaxed) || self.client.is_closed()
    }

    fn keep(&self) {
        let second = self.client.pace.second;
        let mut wait = second;
        while !self.is_over() {
            let start = Instant::now();
            // The library panics on some errors of the system below it.
            let talk = catch_unwind(AssertUnwindSafe(|| self.talk()));
            (self.tell)(News::Down);
            if let Ok(Err(Trouble::Token(serial))) = talk {
                self.client.refuse(serial);
            }
            if start.elapsed() > second * 60 {
                wait = second;
            }
            let jitter = second * (random() % 1000) as u32 / 1000;
            self.rest(wait + jitter);
            wait = (wait * 2).min(second * 60);
        }
    }

    fn rest(&self, time: Duration) {
        let end = Instant::now() + time;
        while !self.is_over() {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || self.client.rest(left.min(LOOK)).is_err() {
                return;
            }
        }
    }

    fn connect(&self) -> Result<(Wire, TcpStream, u64), Trouble> {
        let (token, serial) = self.client.token().map_err(|_| Trouble::Other)?;
        let address = &self.client.addresses.socket;
        let uri: Uri = address.parse().map_err(|_| Trouble::Other)?;
        let is_secure = uri.scheme_str() == Some("wss");
        let port = uri.port_u16().unwrap_or(if is_secure { 443 } else { 80 });
        let host = uri.host().unwrap_or_default().trim_matches(['[', ']']);
        let (pace, mut stream) = (&self.client.pace, None);
        for address in (host, port).to_socket_addrs().map_err(|_| Trouble::Other)? {
            stream = TcpStream::connect_timeout(&address, pace.connect).ok();
            if stream.is_some() {
                break;
            }
        }
        let stream = stream.ok_or(Trouble::Other)?;
        let handle = set_up(&stream, pace.connect).map_err(|_| Trouble::Other)?;
        let request = ClientRequestBuilder::new(uri)
            .with_header("Authorization", format!("Bearer {}", token.0))
            .with_header("User-Agent", AGENT);
        let refused = |error: Error| match error {
            Error::Http(response) if response.status() == 401 => Trouble::Token(serial),
            _ => Trouble::Other,
        };
        let socket = if is_secure {
            match client_tls_with_config(request, stream, None, None) {
                Ok((socket, _)) => socket,
                Err(HandshakeError::Failure(error)) => return Err(refused(error)),
                Err(HandshakeError::Interrupted(_)) => return Err(Trouble::Other),
            }
        } else {
            match client_with_config(request, MaybeTlsStream::Plain(stream), None) {
                Ok((socket, _)) => socket,
                Err(HandshakeError::Failure(error)) => return Err(refused(error)),
                Err(HandshakeError::Interrupted(_)) => return Err(Trouble::Other),
            }
        };
        let is_set = handle.set_read_timeout(Some(LOOK));
        is_set.map_err(|_| Trouble::Other)?;
        Ok((socket, handle, serial))
    }

    /// Until the connection breaks or isn't needed any more.
    fn talk(&self) -> Result<(), Trouble> {
        let (mut socket, handle, serial) = self.connect()?;
        let result = self.listen(&mut socket, serial);
        let _ = socket.close(None);
        let _ = handle.shutdown(Shutdown::Both);
        result
    }

    fn listen(&self, socket: &mut Wire, serial: u64) -> Result<(), Trouble> {
        let mut told = None;
        let mut number = 0_u32;
        let (mut declared, mut pinged, mut heard) = (None::<Instant>, Instant::now(), None);
        let (mut price, mut book, mut calm) = (None, None, Instant::now());
        while !self.is_over() {
            let wanted = self.shared.wanted().clone();
            let is_due = declared.is_none_or(|at| at.elapsed() >= DECLARE);
            if told.as_ref() != Some(&wanted) && is_due {
                number += 1;
                say(socket, &subscriptions(&wanted, number))?;
                declared = Some(Instant::now());
                told = Some(wanted);
                (price, book) = (None, None);
            }
            if pinged.elapsed() >= PING {
                pinged = Instant::now();
                say(socket, "PING")?;
            }
            if heard.is_some_and(|at: Instant| at.elapsed() > SILENCE) {
                return Err(Trouble::Other);
            }
            match socket.read() {
                Ok(Message::Text(text)) => {
                    heard = Some(Instant::now());
                    let frame = serde_json::from_str(&text).unwrap_or_default();
                    match read(&frame, number) {
                        Frame::Ready(is_whole) if is_whole => {
                            (self.tell)(News::Up(told.clone().unwrap_or_default()));
                        }
                        // What was refused has to be asked for.
                        Frame::Ready(_) => (self.tell)(News::Down),
                        Frame::News(news @ News::Price(..)) => price = Some(news),
                        Frame::News(news @ News::Book(_)) => book = Some(news),
                        Frame::News(news) => (self.tell)(news),
                        Frame::Revoked => return Err(Trouble::Token(serial)),
                        // The same list again, a little later.
                        Frame::Busy => {
                            told = None;
                            declared = Some(Instant::now() + Duration::from_secs(1));
                        }
                        Frame::Over => return Err(Trouble::Other),
                        Frame::Nothing => {}
                    }
                }
                Ok(Message::Close(_)) => return Err(Trouble::Other),
                Ok(_) => heard = Some(Instant::now()),
                Err(Error::Io(e))
                    if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => return Err(Trouble::Other),
            }
            if calm.elapsed() >= CALM && (price.is_some() || book.is_some()) {
                calm = Instant::now();
                for news in [price.take(), book.take()].into_iter().flatten() {
                    (self.tell)(news);
                }
            }
        }
        Ok(())
    }
}

/// A second handle to the connection, for its time limits.
fn set_up(stream: &TcpStream, limit: Duration) -> io::Result<TcpStream> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(limit))?;
    stream.set_write_timeout(Some(limit))?;
    stream.try_clone()
}

fn say(socket: &mut Wire, text: &str) -> Result<(), Trouble> {
    let sent = socket.send(Message::text(text));
    sent.map_err(|_| Trouble::Other)
}

/// A list replaces the one before.
fn subscriptions(topics: &Topics, number: u32) -> String {
    let mut list = vec![json!({"id": format!("req-{number}")})];
    if let Some(symbol) = &topics.symbol {
        let market = match symbol.country() {
            Country::Kr => "kr",
            Country::Us => "us",
        };
        for kind in ["trade", "orderbook"] {
            list.push(json!({"type": format!("{kind}:{market}"), "codes": [symbol.as_str()]}));
        }
    }
    if let Some(account) = topics.account {
        for kind in ["personal:order", "personal:conditional-order"] {
            list.push(json!({"type": kind, "codes": [account.to_string()]}));
        }
    }
    Value::from(list).to_string()
}

#[derive(Debug, PartialEq)]
enum Frame {
    News(News),
    /// Whether everything in the last list is followed now.
    Ready(bool),
    Revoked,
    Busy,
    Over,
    Nothing,
}

fn read(frame: &Value, number: u32) -> Frame {
    match frame.text("type") {
        Some("message") => {
            let (Some(topic), Some(data)) = (frame.text("topic"), frame.field("data")) else {
                return Frame::Nothing;
            };
            news(topic, data).map_or(Frame::Nothing, Frame::News)
        }
        // An answer to an older list says nothing about this one.
        Some("subscriptions") if frame.text("id") == Some(&format!("req-{number}")) => {
            Frame::Ready(frame.list("rejected").is_empty())
        }
        Some("error") => {
            let error = frame.field("error");
            match error.and_then(|e| e.text("code")).unwrap_or_default() {
                "auth-revoked" => Frame::Revoked,
                "rate-limit-exceeded" => Frame::Busy,
                _ => Frame::Over,
            }
        }
        _ => Frame::Nothing,
    }
}

fn news(topic: &str, data: &Value) -> Option<News> {
    if topic.starts_with("personal:order") {
        return Some(News::Order);
    }
    if topic.starts_with("personal:conditional-order") {
        return Some(News::Rule);
    }
    let (kind, rest) = topic.split_once(':')?;
    let (_, symbol) = rest.split_once(':')?;
    let symbol = Symbol::new(symbol);
    match kind {
        "trade" => {
            let price = data.number("price").filter(|p| *p > Decimal::ZERO)?;
            Some(News::Price(symbol, price, data.time("timestamp")))
        }
        "orderbook" => Some(News::Book(wire::book(data, &symbol))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;

    #[test]
    fn one_list_holds_everything_that_is_followed() {
        let topics = Topics {
            symbol: Some(Symbol::new("AAPL")),
            account: Some(3),
        };
        let list: Value = serde_json::from_str(&subscriptions(&topics, 7)).unwrap();
        let expected = json!([{"id": "req-7"},
            {"type": "trade:us", "codes": ["AAPL"]},
            {"type": "orderbook:us", "codes": ["AAPL"]},
            {"type": "personal:order", "codes": ["3"]},
            {"type": "personal:conditional-order", "codes": ["3"]}]);
        assert_eq!(list, expected);
        let korean = Topics {
            symbol: Some(Symbol::new("005930")),
            account: None,
        };
        assert!(subscriptions(&korean, 1).contains("trade:kr"));
    }

    #[test]
    fn frames_are_read_and_the_unknown_is_ignored() {
        let trade = json!({"type": "message", "topic": "trade:us:AAPL", "data": {
            "price": "185.5", "volume": "3", "currency": "USD",
            "timestamp": "2026-07-02T23:00:00+09:00"}});
        let Frame::News(News::Price(symbol, price, at)) = read(&trade, 1) else {
            panic!();
        };
        assert_eq!((symbol.as_str(), price), ("AAPL", dec!(185.5)));
        assert!(at.is_some());
        let about = |topic: &str| read(&json!({"type": "message", "topic": topic, "data": {}}), 1);
        assert_eq!(about("personal:order:3"), Frame::News(News::Order));
        assert_eq!(
            about("personal:conditional-order:3"),
            Frame::News(News::Rule)
        );
        for topic in ["trade:us:AAPL", "something:new:1", "nothing", ""] {
            assert_eq!(about(topic), Frame::Nothing, "{topic}");
        }
        let ready = |id: &str, rejected: Value| {
            let frame = json!({"type": "subscriptions", "id": id, "rejected": rejected});
            read(&frame, 2)
        };
        assert_eq!(ready("req-2", json!([])), Frame::Ready(true));
        assert_eq!(
            ready("req-2", json!([{"target": "x"}])),
            Frame::Ready(false)
        );
        assert_eq!(ready("req-1", json!([])), Frame::Nothing);
        let error = |code: &str| read(&json!({"type": "error", "error": {"code": code}}), 1);
        assert_eq!(error("auth-revoked"), Frame::Revoked);
        assert_eq!(error("rate-limit-exceeded"), Frame::Busy);
        assert_eq!(error("server-shutdown"), Frame::Over);
        for frame in [Value::Null, json!([]), json!({"type": "pong"}), json!("x")] {
            assert_eq!(read(&frame, 1), Frame::Nothing);
        }
    }
}
