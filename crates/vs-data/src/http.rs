//! Requests that only read. They name the app and never the user.

use std::io::{Read, Write};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use ureq::Agent;

/// The facts of a large company are about 5 MB, and the report of a bank is up to 80 MB.
const LARGEST: u64 = 120 << 20;
/// For a large file over a slow line.
const LONGEST: Duration = Duration::from_secs(20 * 60);

/// Lets requests start one after another.
struct Pace {
    every: Duration,
    next: Option<Instant>,
}

impl Pace {
    /// How long to wait for a turn of one's own.
    fn turn(&mut self, now: Instant) -> Duration {
        let at = self.next.map_or(now, |next| next.max(now));
        self.next = Some(at + self.every);
        at.saturating_duration_since(now)
    }
}

/// The SEC wants to be asked ten times a second at most, by everybody here together.
static SEC: Mutex<Pace> = Mutex::new(Pace {
    every: Duration::from_millis(110),
    next: None,
});

fn is_sec(url: &str) -> bool {
    let host = url.split('/').nth(2);
    host.is_some_and(|host| host.ends_with(".sec.gov"))
}

#[derive(Debug, PartialEq)]
pub enum Failure {
    /// No answer at all.
    Offline,
    Status(u16),
    /// An answer that makes no sense.
    Malformed,
}

#[derive(Clone)]
pub struct Http {
    agent: Agent,
}

impl Http {
    pub fn new() -> Self {
        let config = Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .timeout_connect(Some(Duration::from_secs(8)))
            .http_status_as_error(false)
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            );
        Self {
            agent: config.build().into(),
        }
    }

    pub fn get(&self, url: &str, agent: &str) -> Result<Vec<u8>, Failure> {
        if is_sec(url) {
            let mut pace = SEC.lock().unwrap_or_else(PoisonError::into_inner);
            let wait = pace.turn(Instant::now());
            drop(pace);
            std::thread::sleep(wait);
        }
        let mut response = self
            .agent
            .get(url)
            .header("User-Agent", agent)
            .call()
            .map_err(|_| Failure::Offline)?;
        read(&mut response)
    }

    /// Writes a large file to `out`, but nothing beyond the size it should have and one byte,
    /// which shows that it is another one.
    pub fn load(
        &self,
        url: &str,
        agent: &str,
        size: u64,
        out: &mut dyn Write,
    ) -> Result<(), Failure> {
        let request = self.agent.get(url).header("User-Agent", agent);
        let config = request.config().https_only(true);
        let request = config.timeout_global(Some(LONGEST)).build();
        let mut response = request.call().map_err(|_| Failure::Offline)?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(Failure::Status(status));
        }
        let body = response.body_mut().with_config().limit(size + 2).reader();
        let copied = std::io::copy(&mut body.take(size + 1), out);
        copied.map(|_| ()).map_err(|_| Failure::Offline)
    }

    /// For who has a key that doesn't belong into an address.
    pub fn get_as(&self, url: &str, agent: &str, key: &str) -> Result<Vec<u8>, Failure> {
        let request = self.agent.get(url).header("User-Agent", agent);
        let mut response = request
            .header("Authorization", key)
            .call()
            .map_err(|_| Failure::Offline)?;
        read(&mut response)
    }

    /// Asks a question that is too long for an address.
    pub fn ask(&self, url: &str, agent: &str, question: &str) -> Result<Vec<u8>, Failure> {
        let mut response = self
            .agent
            .post(url)
            .header("User-Agent", agent)
            .header("Content-Type", "application/json")
            .send(question)
            .map_err(|_| Failure::Offline)?;
        read(&mut response)
    }
}

fn read(response: &mut ureq::http::Response<ureq::Body>) -> Result<Vec<u8>, Failure> {
    let status = response.status().as_u16();
    if status != 200 {
        return Err(Failure::Status(status));
    }
    let mut bytes = Vec::new();
    let reader = response.body_mut().with_config().limit(LARGEST).reader();
    reader
        .take(LARGEST)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::Offline)?;
    Ok(bytes)
}

/// The name of the app, with a contact address only if the user gave one.
pub fn agent(contact: &str) -> String {
    let name = concat!("ValueScope/", env!("CARGO_PKG_VERSION"));
    // Anything else could break the header.
    let contact: String = contact.chars().filter(char::is_ascii_graphic).collect();
    if contact.is_empty() {
        name.into()
    } else {
        format!("{name} ({contact})")
    }
}

/// For a part of a query.
pub fn encoded(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sec_is_asked_by_one_after_another() {
        assert!(is_sec("https://www.sec.gov/files/company_tickers.json"));
        assert!(is_sec(
            "https://data.sec.gov/submissions/CIK0000320193.json"
        ));
        assert!(!is_sec(
            "https://opendart.fss.or.kr/api/list.json?x=.sec.gov"
        ));
        let every = Duration::from_millis(110);
        let mut pace = Pace { every, next: None };
        let start = Instant::now();
        let waits = [0, 50, 60, 2000].map(|after| {
            let now = start + Duration::from_millis(after);
            pace.turn(now).as_millis()
        });
        assert_eq!(waits, [0, 60, 160, 0]);
    }

    #[test]
    fn requests_name_the_user_only_if_asked_to() {
        assert!(!agent("").contains('('));
        assert!(agent(" me@example.com\r\n").ends_with("(me@example.com)"));
    }

    #[test]
    fn korean_is_encoded_as_utf8() {
        assert_eq!(encoded("삼성 A"), "%EC%82%BC%EC%84%B1%20A");
    }
}
