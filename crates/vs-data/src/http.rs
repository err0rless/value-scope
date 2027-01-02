//! Requests that only read. They name the app and never the user.

use std::io::Read;
use std::time::Duration;

use ureq::Agent;

/// The facts of a large company are about 5 MB, and the report of a bank is up to 80 MB.
const LARGEST: u64 = 120 << 20;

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
        let mut response = self
            .agent
            .get(url)
            .header("User-Agent", agent)
            .call()
            .map_err(|_| Failure::Offline)?;
        read(&mut response)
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
    fn requests_name_the_user_only_if_asked_to() {
        assert!(!agent("").contains('('));
        assert!(agent(" me@example.com\r\n").ends_with("(me@example.com)"));
    }

    #[test]
    fn korean_is_encoded_as_utf8() {
        assert_eq!(encoded("삼성 A"), "%EC%82%BC%EC%84%B1%20A");
    }
}
