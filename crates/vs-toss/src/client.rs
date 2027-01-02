//! Requests to the API: one token for everything, rate limits, and what may be repeated.
//!
//! [`Client::read`] repeats by itself, because reading changes nothing. [`Client::send`]
//! never does: whether an order is sent again is decided in `deliver`.

use std::collections::VecDeque;
use std::fmt::Write;
use std::hash::{BuildHasher, RandomState};
use std::path::Path;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;
use ureq::Agent;
use ureq::http::{HeaderMap, Response, Uri};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{
    ConnectionDetails, Connector, DefaultConnector, NextTimeout, Transport,
};
use vs_core::{Secret, Time};

use crate::failure::{Failure, Refusal};
use crate::limiter::{Group, Limiter};
use crate::wire::{Fields, seoul};

pub const AGENT: &str = concat!("ValueScope/", env!("CARGO_PKG_VERSION"));
/// The list of all stocks of a market is about a megabyte.
const LARGEST: u64 = 20 << 20;
/// A new token is asked for this long before the old one ends.
const MARGIN: Duration = Duration::from_secs(120);
/// Tokens that someone else may replace within [`CONTEST`] before this app gives up.
const PATIENCE: usize = 4;
const CONTEST: Duration = Duration::from_secs(600);

/// Where the API is. Tests have their own server, so that none of them can send a real
/// order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Addresses {
    /// Such as `http://127.0.0.1:4000`, without a slash at the end.
    pub api: String,
    /// Such as `ws://127.0.0.1:4000/ws/v1`.
    pub socket: String,
}

/// Not in test builds of this crate, which therefore can't even name it.
#[cfg(not(test))]
const REAL: (&str, &str) = (
    "https://openapi.tossinvest.com",
    "wss://openapi-ws.tossinvest.com/ws/v1",
);
#[cfg(test)]
const REAL: (&str, &str) = ("", "");

impl Addresses {
    /// The real one, or `None` in any program that cargo built for a test.
    pub fn real() -> Option<Self> {
        let program = std::env::current_exe().ok()?;
        if cfg!(test) || is_for_tests(&program) {
            return None;
        }
        Some(Self {
            api: REAL.0.into(),
            socket: REAL.1.into(),
        })
    }

    /// Keys go to the real address or to this computer, never anywhere else.
    fn is_allowed(&self) -> bool {
        let is_local = |address: &str, scheme: &str| {
            let host = address.strip_prefix(scheme);
            let host = host.and_then(|h| h.split(['/', '?', '#']).next());
            let host = host.and_then(|h| h.rsplit_once(':')).map(|(host, _)| host);
            matches!(host, Some("127.0.0.1" | "localhost" | "[::1]"))
        };
        Self::real().is_some_and(|real| real == *self)
            || (is_local(&self.api, "http://") && is_local(&self.socket, "ws://"))
    }

    fn is_local(&self) -> bool {
        self.api.starts_with("http://")
    }
}

/// By the folder in which cargo builds tests and examples. Right below the root of a drive a
/// program has none.
fn is_for_tests(program: &Path) -> bool {
    let folder = program.parent().and_then(Path::file_name);
    folder.is_some_and(|folder| folder == "deps" || folder == "examples")
}

/// What the user got from the broker to use the API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    pub id: Secret,
    pub secret: Secret,
}

impl Keys {
    /// Without what is easily copied along.
    pub fn new(id: &Secret, secret: &Secret) -> Self {
        let clean = |s: &Secret| Secret(s.0.trim().trim_matches(['"', '\'']).trim().into());
        Self {
            id: clean(id),
            secret: clean(secret),
        }
    }

    /// Both in one entry of the credential store, so that they always belong together.
    pub fn joined(&self) -> Secret {
        Secret(format!("{}\n{}", self.id.0, self.secret.0))
    }

    pub fn split(joined: &Secret) -> Option<Self> {
        let (id, secret) = joined.0.split_once('\n')?;
        let keys = Self {
            id: Secret(id.into()),
            secret: Secret(secret.into()),
        };
        keys.is_plausible().then_some(keys)
    }

    pub fn is_plausible(&self) -> bool {
        let is_word = |s: &Secret| {
            (4..=512).contains(&s.0.len()) && s.0.bytes().all(|b| b.is_ascii_graphic())
        };
        is_word(&self.id) && is_word(&self.secret)
    }

    /// The words of the server are shown on screen, and it may repeat what it was sent: the
    /// keys, a token or the number of an account.
    fn masked(&self, text: &str) -> String {
        const MASK: &str = "···";
        let mut text = text.to_owned();
        for key in [&self.id.0, &self.secret.0] {
            if !key.is_empty() {
                text = text.replace(key.as_str(), MASK);
            }
        }
        let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '=');
        let is_secret = |word: &str| {
            let digits = word.bytes().filter(u8::is_ascii_digit).count();
            let is_number = word.bytes().all(|b| b.is_ascii_digit() || b == b'-');
            word.len() >= 40 || (is_number && digits >= 11)
        };
        let pieces = text.split_inclusive(|c| !is_part(c));
        let pieces = pieces.map(|piece| {
            let word = piece.trim_end_matches(|c| !is_part(c));
            match is_secret(word) {
                true => format!("{MASK}{}", &piece[word.len()..]),
                false => piece.into(),
            }
        });
        pieces.collect()
    }
}

/// How long to wait. Tests are in more of a hurry.
#[derive(Clone, Debug)]
pub struct Pace {
    pub connect: Duration,
    pub answer: Duration,
    /// Before reading again. Doubles every time.
    pub retry: Duration,
    /// Before each time that a request without an answer is sent again.
    pub resend: Vec<Duration>,
    /// The API knows the id of a request for ten minutes. Later the same one would be a second
    /// order.
    pub memory: Duration,
    /// How long the user may think, and then how long the order may take to leave.
    pub ticket: Duration,
    /// What counts as a second between two looks at anything.
    pub second: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(6),
            answer: Duration::from_secs(20),
            retry: Duration::from_secs(1),
            resend: [1, 3, 7, 15, 30].map(Duration::from_secs).into(),
            memory: Duration::from_secs(8 * 60),
            ticket: Duration::from_secs(30),
            second: Duration::from_secs(1),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Delete,
}

#[derive(Clone, Debug)]
pub struct Call {
    method: Method,
    group: Group,
    path: String,
    account: Option<i64>,
    body: Option<String>,
}

impl Call {
    fn new(method: Method, group: Group, path: impl Into<String>) -> Self {
        Self {
            method,
            group,
            path: path.into(),
            account: None,
            body: None,
        }
    }

    pub fn get(group: Group, path: impl Into<String>) -> Self {
        Self::new(Method::Get, group, path)
    }

    pub fn delete(group: Group, path: impl Into<String>) -> Self {
        Self::new(Method::Delete, group, path)
    }

    pub fn post(group: Group, path: impl Into<String>, body: &Value) -> Self {
        let mut call = Self::new(Method::Post, group, path);
        call.body = Some(body.to_string());
        call
    }

    pub fn of(mut self, account: i64) -> Self {
        self.account = Some(account);
        self
    }

    pub fn with(mut self, key: &str, value: impl AsRef<str>) -> Self {
        let mark = if self.path.contains('?') { '&' } else { '?' };
        let value = encoded(value.as_ref());
        let _ = write!(self.path, "{mark}{key}={value}");
        self
    }
}

/// For a part of an address. A plus sign would otherwise arrive as a space.
pub fn encoded(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b',' => {
                out.push(byte as char);
            }
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// A number that nobody can guess, from the random keys of the standard library.
pub fn random() -> u64 {
    RandomState::new().hash_one(Instant::now())
}

/// Says so if an error came before there was a connection. Only then an order surely
/// hasn't arrived. The same kinds of errors also end connections that were fine.
#[derive(Debug)]
struct Dial(DefaultConnector);

impl Connector for Dial {
    type Out = Box<dyn Transport>;

    fn connect(
        &self,
        details: &ConnectionDetails,
        chained: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        let connection = self.0.connect(details, chained);
        connection.map_err(|_| ureq::Error::ConnectionFailed)
    }
}

#[derive(Debug)]
struct Names(DefaultResolver);

impl Resolver for Names {
    fn resolve(
        &self,
        uri: &Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let addresses = self.0.resolve(uri, config, timeout);
        addresses.map_err(|_| ureq::Error::HostNotFound)
    }
}

#[derive(Clone)]
struct Token {
    text: Secret,
    serial: u64,
    /// By both clocks, as one of them stands still while the computer sleeps.
    until: (Instant, SystemTime),
}

impl Token {
    fn is_good(&self) -> bool {
        Instant::now() < self.until.0 && SystemTime::now() < self.until.1
    }
}

enum Slot {
    Empty,
    Ready(Token),
    /// So that not every thread that waits asks with the same wrong key.
    Failed(Instant, Failure),
}

pub struct Client {
    pub addresses: Addresses,
    pub pace: Pace,
    keys: Keys,
    readers: Agent,
    /// Never reuses a connection. An idle one that has died can't be told from a lost answer.
    senders: Agent,
    limiter: Limiter,
    token: RwLock<Slot>,
    serial: AtomicU64,
    /// When tokens that should have lasted were revoked.
    revoked: Mutex<VecDeque<Instant>>,
    closed: Mutex<bool>,
    closing: Condvar,
    /// How far the clock of the server is ahead, in milliseconds.
    skew: AtomicI64,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Client")
    }
}

fn whole<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Client {
    /// `None` if the address is neither the real one nor on this computer.
    pub fn new(addresses: Addresses, keys: Keys, pace: Pace) -> Option<Self> {
        if !addresses.is_allowed() {
            return None;
        }
        let agent = |idle: usize| {
            let config = Agent::config_builder()
                .timeout_global(Some(pace.answer))
                .timeout_resolve(Some(pace.connect))
                .timeout_connect(Some(pace.connect))
                .http_status_as_error(false)
                // Keys and orders don't follow anyone anywhere.
                .max_redirects(0)
                .https_only(!addresses.is_local())
                .max_idle_connections(idle)
                .max_idle_connections_per_host(idle)
                .max_idle_age(Duration::from_secs(20))
                .user_agent(AGENT);
            let config = if addresses.is_local() {
                config.proxy(None)
            } else {
                config
            };
            #[cfg(windows)]
            let config = config.tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            );
            Agent::with_parts(
                config.build(),
                Dial(DefaultConnector::default()),
                Names(DefaultResolver::default()),
            )
        };
        Some(Self {
            readers: agent(8),
            senders: agent(0),
            addresses,
            pace,
            keys,
            limiter: Limiter::default(),
            token: RwLock::new(Slot::Empty),
            serial: AtomicU64::new(0),
            revoked: Mutex::default(),
            closed: Mutex::new(false),
            closing: Condvar::new(),
            skew: AtomicI64::new(0),
        })
    }

    /// Ends all waits and requests at once. Nothing works afterwards.
    pub fn close(&self) {
        *whole(&self.closed) = true;
        self.closing.notify_all();
        self.readers.clone().shutdown();
        self.senders.clone().shutdown();
    }

    pub fn is_closed(&self) -> bool {
        *whole(&self.closed)
    }

    /// Waits, unless the client is closed.
    pub fn rest(&self, time: Duration) -> Result<(), Failure> {
        let closed = whole(&self.closed);
        let (closed, _) = self
            .closing
            .wait_timeout_while(closed, time, |closed| !*closed)
            .unwrap_or_else(PoisonError::into_inner);
        if *closed {
            Err(Failure::Stopped)
        } else {
            Ok(())
        }
    }

    /// Korean time by the clock of the server, because the one of the computer can be wrong.
    pub fn now(&self) -> Time {
        let skew = chrono::Duration::milliseconds(self.skew.load(Ordering::Relaxed));
        chrono::Utc::now().with_timezone(&seoul()) + skew
    }

    /// Asks until there is an answer, a real refusal or no more hope.
    pub fn read(&self, call: &Call) -> Result<Value, Failure> {
        debug_assert_eq!(call.method, Method::Get);
        self.repeat(call, 3)
    }

    /// For what can be done twice without harm: reading, canceling and deleting.
    pub fn repeat(&self, call: &Call, times: u32) -> Result<Value, Failure> {
        self.repeat_while(call, times, &mut || true)
    }

    /// The same. `is_wanted` is asked each time when nothing is left to wait for, right before the
    /// request leaves. If it isn't wanted any more, this ends with [`Failure::Stopped`].
    pub fn repeat_while(
        &self,
        call: &Call,
        times: u32,
        is_wanted: &mut dyn FnMut() -> bool,
    ) -> Result<Value, Failure> {
        let agent = match call.method {
            Method::Get => &self.readers,
            _ => &self.senders,
        };
        let mut wait = self.pace.retry;
        let mut is_renewed = false;
        let mut tries = 0;
        loop {
            let token = self.token()?;
            self.rest(self.limiter.turn(call.group))?;
            if !is_wanted() {
                return Err(Failure::Stopped);
            }
            let failure = match self.exchange(agent, call, &token.0) {
                Ok(value) => return Ok(value),
                Err(failure) => failure,
            };
            let status = match &failure {
                Failure::Refused(r) if r.code == "maintenance" => return Err(failure),
                Failure::Refused(r) => r.status,
                Failure::Offline | Failure::Lost => 0,
                // A page of something on the way, not of the API.
                Failure::Strange(status) => (*status).max(500),
                Failure::Stopped | Failure::Late | Failure::Contested => return Err(failure),
            };
            if status == 401 {
                self.refuse(token.1);
                if is_renewed {
                    return Err(failure);
                }
                is_renewed = true;
                continue;
            }
            if tries >= times || !matches!(status, 0 | 429 | 500..) {
                return Err(failure);
            }
            tries += 1;
            let asked = failure.refusal().and_then(|r| r.retry_after);
            self.rest(asked.unwrap_or(wait).min(Duration::from_secs(60)) + self.jitter())?;
            wait *= 2;
        }
    }

    /// Up to a quarter of the usual wait, so that requests don't come back all at once.
    fn jitter(&self) -> Duration {
        self.pace.retry / 4 * (random() % 1000) as u32 / 1000
    }

    /// Sends once. `still` is asked last, right before the request leaves.
    pub fn send(&self, call: &Call, still: &dyn Fn() -> bool) -> Result<Value, Failure> {
        // The guard stays until the answer: a new token would revoke the one on its way.
        let guard = self.ready().map_err(|failure| match failure {
            // That was the request for a token. The order hasn't left.
            Failure::Lost | Failure::Strange(_) => Failure::Offline,
            Failure::Refused(r) if r.status >= 500 && r.code != "maintenance" => Failure::Offline,
            other => other,
        })?;
        let Slot::Ready(token) = &*guard else {
            return Err(Failure::Stopped);
        };
        self.rest(self.limiter.turn(call.group))?;
        if !still() {
            return Err(Failure::Stopped);
        }
        let mut answer = self.exchange(&self.senders, call, &token.text);
        let serial = token.serial;
        drop(guard);
        // It was on its way already when the client was closed.
        if answer == Err(Failure::Stopped) {
            answer = Err(Failure::Lost);
        }
        if let Err(Failure::Refused(r)) = &answer
            && r.status == 401
        {
            self.refuse(serial);
        }
        answer
    }

    fn slot(&self) -> RwLockReadGuard<'_, Slot> {
        self.token.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Holds a good token. Nobody can replace it meanwhile.
    fn ready(&self) -> Result<RwLockReadGuard<'_, Slot>, Failure> {
        loop {
            let slot = self.slot();
            if matches!(&*slot, Slot::Ready(token) if token.is_good()) {
                return Ok(slot);
            }
            drop(slot);
            self.renew()?;
        }
    }

    /// The token for now and its number, for [`Self::refuse`].
    pub fn token(&self) -> Result<(Secret, u64), Failure> {
        match &*self.ready()? {
            Slot::Ready(token) => Ok((token.text.clone(), token.serial)),
            _ => Err(Failure::Stopped),
        }
    }

    /// The server didn't take this token. If it is still the current one, it is over.
    pub fn refuse(&self, serial: u64) {
        let mut slot = self.token.write().unwrap_or_else(PoisonError::into_inner);
        if let Slot::Ready(token) = &*slot
            && token.serial == serial
        {
            if token.is_good() {
                whole(&self.revoked).push_back(Instant::now());
            }
            *slot = Slot::Empty;
        }
    }

    /// Gets a token if there is none. All others wait for it, as each new one revokes the
    /// one before.
    fn renew(&self) -> Result<(), Failure> {
        let mut slot = self.token.write().unwrap_or_else(PoisonError::into_inner);
        match &*slot {
            Slot::Ready(token) if token.is_good() => return Ok(()),
            Slot::Failed(at, failure) if at.elapsed() < self.pace.retry => {
                return Err(failure.clone());
            }
            _ => {}
        }
        let issued = self.issue();
        *slot = match &issued {
            Ok(token) => Slot::Ready(token.clone()),
            Err(Failure::Stopped) => Slot::Empty,
            Err(failure) => Slot::Failed(Instant::now(), failure.clone()),
        };
        issued.map(|_| ())
    }

    fn issue(&self) -> Result<Token, Failure> {
        {
            let mut revoked = whole(&self.revoked);
            while revoked.front().is_some_and(|at| at.elapsed() > CONTEST) {
                revoked.pop_front();
            }
            if revoked.len() >= PATIENCE {
                return Err(Failure::Contested);
            }
        }
        let url = format!("{}/oauth2/token", self.addresses.api);
        let mut wait = self.pace.retry;
        for tries in 0.. {
            self.rest(self.limiter.turn(Group::Auth))?;
            let asked = (Instant::now(), SystemTime::now());
            let form = [
                ("grant_type", "client_credentials"),
                ("client_id", &self.keys.id.0),
                ("client_secret", &self.keys.secret.0),
            ];
            let response = self.readers.post(&url).send_form(form);
            let failure = match self.answer(Group::Auth, response) {
                Ok((_, body)) => {
                    let Some(text) = body.text("access_token") else {
                        return Err(Failure::Strange(200));
                    };
                    let seconds = body.field("expires_in").and_then(Value::as_u64);
                    let lasts = Duration::from_secs(seconds.unwrap_or(3600).min(7 * 86_400));
                    let lasts = lasts.saturating_sub(MARGIN).max(lasts / 2);
                    return Ok(Token {
                        text: Secret(text.into()),
                        serial: self.serial.fetch_add(1, Ordering::Relaxed),
                        until: (asked.0 + lasts, asked.1 + lasts),
                    });
                }
                Err(failure) => failure,
            };
            let is_passing = match &failure {
                Failure::Offline | Failure::Lost | Failure::Strange(500..) => true,
                Failure::Refused(r) => {
                    r.status == 429 || (r.status >= 500 && r.code != "maintenance")
                }
                _ => false,
            };
            if !is_passing || tries >= 2 {
                return Err(failure);
            }
            self.rest(wait + self.jitter())?;
            wait *= 2;
        }
        unreachable!("the last round returns")
    }

    fn exchange(&self, agent: &Agent, call: &Call, token: &Secret) -> Result<Value, Failure> {
        let url = format!("{}{}", self.addresses.api, call.path);
        let bearer = format!("Bearer {}", token.0);
        let account = call.account.map(|a| a.to_string());
        let response = match call.method {
            Method::Get | Method::Delete => {
                let mut request = match call.method {
                    Method::Get => agent.get(&url),
                    _ => agent.delete(&url),
                };
                request = request.header("Authorization", bearer);
                if let Some(account) = account {
                    request = request.header("X-Tossinvest-Account", account);
                }
                request.call()
            }
            Method::Post => {
                let mut request = agent.post(&url).header("Authorization", bearer);
                if let Some(account) = account {
                    request = request.header("X-Tossinvest-Account", account);
                }
                let body = call.body.as_deref().unwrap_or("{}");
                request.content_type("application/json").send(body)
            }
        };
        let (status, mut body) = self.answer(call.group, response)?;
        if status == 204 {
            return Ok(Value::Null);
        }
        match body.get_mut("result") {
            Some(result) => Ok(result.take()),
            None => Err(Failure::Strange(status)),
        }
    }

    /// The status and the body of a good answer.
    fn answer(
        &self,
        group: Group,
        response: Result<Response<ureq::Body>, ureq::Error>,
    ) -> Result<(u16, Value), Failure> {
        let mut response = response.map_err(|e| self.failure(&e))?;
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        self.learn(group, &headers);
        let text = response
            .body_mut()
            .with_config()
            .limit(LARGEST)
            .lossy_utf8(true)
            .read_to_string();
        // An answer without its end is none.
        let text = text.map_err(|_| match self.is_closed() {
            true => Failure::Stopped,
            false => Failure::Lost,
        })?;
        if status == 204 {
            return Ok((status, Value::Null));
        }
        let body = serde_json::from_str::<Value>(&text).unwrap_or_default();
        if (200..300).contains(&status) {
            return match body {
                Value::Null => Err(Failure::Strange(status)),
                body => Ok((status, body)),
            };
        }
        let retry_after = seconds(&headers, "retry-after");
        if status == 429 {
            let wait = retry_after.unwrap_or(Duration::from_secs(1));
            self.limiter.refused(group, wait);
        }
        let (code, message, data) = match body.get("error") {
            Some(error @ Value::Object(_)) => (
                error.text("code"),
                error.text("message"),
                error.field("data").cloned(),
            ),
            // The token endpoint follows the standard for OAuth instead.
            Some(Value::String(code)) => {
                (Some(code.as_str()), body.text("error_description"), None)
            }
            _ => (None, None, None),
        };
        let Some(code) = code else {
            return Err(Failure::Strange(status));
        };
        Err(Failure::Refused(Refusal {
            status,
            code: self.keys.masked(code),
            message: self.keys.masked(message.unwrap_or_default()),
            data: data.unwrap_or_default(),
            retry_after,
        }))
    }

    /// Whether the request may have arrived. See [`Dial`].
    fn failure(&self, error: &ureq::Error) -> Failure {
        match error {
            _ if self.is_closed() => Failure::Stopped,
            ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => Failure::Offline,
            _ => Failure::Lost,
        }
    }

    fn learn(&self, group: Group, headers: &HeaderMap) {
        let number = |name: &str| headers.get(name)?.to_str().ok()?.trim().parse::<f64>().ok();
        self.limiter.learn(
            group,
            number("x-ratelimit-limit"),
            number("x-ratelimit-remaining"),
        );
        let date = headers.get("date").and_then(|d| d.to_str().ok());
        if let Some(date) = date.and_then(|d| chrono::DateTime::parse_from_rfc2822(d).ok()) {
            let ahead = (date.to_utc() - chrono::Utc::now()).num_milliseconds();
            let ahead = if ahead.abs() <= 3_000 { 0 } else { ahead };
            // The header has whole seconds and took a moment to arrive. Without this the time
            // would jump back and forth.
            if (ahead - self.skew.load(Ordering::Relaxed)).abs() > 1_500 {
                self.skew.store(ahead, Ordering::Relaxed);
            }
        }
    }
}

fn seconds(headers: &HeaderMap, name: &str) -> Option<Duration> {
    let seconds: f64 = headers.get(name)?.to_str().ok()?.trim().parse().ok()?;
    Duration::try_from_secs_f64(seconds).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addresses(api: &str, socket: &str) -> Addresses {
        Addresses {
            api: api.into(),
            socket: socket.into(),
        }
    }

    #[test]
    fn a_test_cant_reach_the_real_address() {
        assert_eq!(Addresses::real(), None);
        let keys = Keys {
            id: Secret("test-id".into()),
            secret: Secret("test-secret".into()),
        };
        let client = |a| Client::new(a, keys.clone(), Pace::default());
        let socket = "ws://127.0.0.1:1/ws/v1";
        for api in [
            concat!("https://openapi.", "tossinvest.com"),
            concat!("http://openapi.", "tossinvest.com"),
            "https://127.0.0.1:1",
            "http://127.0.0.1.example.com:1",
            "http://127.0.0.1@example.com:1",
            "http://example.com:1/127.0.0.1:1",
            "",
        ] {
            assert!(client(addresses(api, socket)).is_none(), "{api}");
        }
        assert!(client(addresses("http://127.0.0.1:1", "wss://example.com:1/")).is_none());
        assert!(client(addresses("http://127.0.0.1:1", socket)).is_some());
    }

    #[test]
    fn a_program_is_no_test_wherever_it_lies() {
        for (program, is_test) in [
            ("/x/target/debug/deps/vs_toss-1", true),
            ("/x/target/release/examples/value-scope", true),
            ("/x/target/release/value-scope", false),
            ("/value-scope", false),
            ("value-scope", false),
        ] {
            assert_eq!(is_for_tests(Path::new(program)), is_test, "{program}");
        }
    }

    #[test]
    fn copied_keys_lose_what_surrounds_them() {
        let keys = Keys::new(&Secret(" \"abcd\"\n".into()), &Secret("\tefgh ".into()));
        assert_eq!(
            (keys.id.0.as_str(), keys.secret.0.as_str()),
            ("abcd", "efgh")
        );
        assert_eq!(Keys::split(&keys.joined()), Some(keys.clone()));
        assert!(!format!("{keys:?}").contains("abcd"));
        let broken = Keys::new(&Secret("ab\ncd".into()), &Secret("efgh".into()));
        assert!(!broken.is_plausible());
    }

    #[test]
    fn words_of_the_server_lose_everything_that_is_secret() {
        let keys = Keys::new(&Secret("my-id".into()), &Secret("my-secret".into()));
        let token = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc-_";
        for (said, shown) in [
            ("insufficient-buying-power", "insufficient-buying-power"),
            ("no client my-id (my-secret)", "no client ··· (···)"),
            ("계좌 12345678901은 없습니다.", "계좌 ···은 없습니다."),
            (
                "계좌 123-45-678901, 최대 3000000000원",
                "계좌 ···, 최대 3000000000원",
            ),
            (&format!("bad token {token}!"), "bad token ···!"),
            ("2026-07-02T23:30:00+09:00", "2026-07-02T23:30:00+09:00"),
            ("", ""),
        ] {
            assert_eq!(keys.masked(said), shown);
        }
    }

    #[test]
    fn a_time_keeps_its_plus_sign_in_an_address() {
        let call = Call::get(Group::Chart, "/c")
            .with("before", "2026-03-25T09:00:00+09:00")
            .with("symbols", "BRK.B,005930");
        assert_eq!(
            call.path,
            "/c?before=2026-03-25T09%3A00%3A00%2B09%3A00&symbols=BRK.B,005930"
        );
    }
}
