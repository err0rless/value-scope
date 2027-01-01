//! Sends an order or a rule. If its answer is lost, exactly the same request goes out again:
//! the API knows the id in it and returns the first result instead of making another one.

use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use crate::client::{Call, Client};
use crate::failure::{Failure, Refusal};
use crate::wire::Fields;

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// With the id that the broker gave it.
    Accepted(String),
    Refused(Failure),
    /// It surely never arrived.
    Unsent(Failure),
    /// It may exist.
    Unknown,
}

/// When something was asked for, by both clocks, as one of them may stand still while the
/// computer sleeps.
#[derive(Clone, Copy, Debug)]
pub struct Start(Instant, SystemTime);

impl Start {
    pub fn now() -> Self {
        Self(Instant::now(), SystemTime::now())
    }

    fn age(self) -> Duration {
        let wall = match self.1.elapsed() {
            Ok(age) => age,
            // The clock is corrected a little all the time.
            Err(e) if e.duration() < Duration::from_secs(1) => Duration::ZERO,
            // It was set back, so nobody knows how long ago that was.
            Err(_) => Duration::MAX,
        };
        wall.max(self.0.elapsed())
    }
}

/// `id` is the field of the answer with the id of what was made. Nothing leaves any more
/// once `still` is false, or if it is too long since the start. That is looked at right before a
/// request leaves, as it may have to wait for a token, and the computer may sleep meanwhile.
pub fn deliver(
    client: &Client,
    call: &Call,
    id: &str,
    start: Start,
    still: &dyn Fn() -> bool,
) -> Outcome {
    let made = |value: Value| value.text(id).map(|id| Outcome::Accepted(id.into()));
    let (fresh, memory) = (client.pace.ticket, client.pace.memory);
    match client.send(call, &|| still() && start.age() < fresh) {
        Ok(value) => {
            if let Some(outcome) = made(value) {
                return outcome;
            }
        }
        Err(Failure::Lost | Failure::Strange(_)) => {}
        Err(Failure::Refused(r)) if leaves_doubt(&r) => return Outcome::Unknown,
        Err(failure @ Failure::Refused(_)) => return Outcome::Refused(failure),
        Err(Failure::Stopped) if still() && start.age() >= fresh => {
            return Outcome::Unsent(Failure::Late);
        }
        Err(failure) => return Outcome::Unsent(failure),
    }
    for wait in &client.pace.resend {
        if !rest(client, *wait, still) || start.age() >= memory {
            break;
        }
        match client.send(call, &|| still() && start.age() < memory) {
            Ok(value) => {
                if let Some(outcome) = made(value) {
                    return outcome;
                }
            }
            // That is an answer to this request, but it doesn't rule out that the first one
            // went through. Whoever calls looks into the list of orders.
            Err(Failure::Refused(r)) if !is_passing(&r) => break,
            Err(_) => {}
        }
    }
    Outcome::Unknown
}

/// Errors after which the documents don't rule out that an order was made.
fn leaves_doubt(r: &Refusal) -> bool {
    (r.status >= 500 && r.code != "maintenance")
        || matches!(
            r.code.as_str(),
            "request-in-progress" | "idempotency-key-conflict"
        )
}

/// Says nothing about the order, only that the server can't answer now.
fn is_passing(r: &Refusal) -> bool {
    matches!(r.status, 401 | 429 | 500..) || r.code == "request-in-progress"
}

/// Whether the whole time has passed without a reason to stop.
fn rest(client: &Client, time: Duration, still: &dyn Fn() -> bool) -> bool {
    let end = Instant::now() + time;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if !still() {
            return false;
        }
        if left.is_zero() {
            return true;
        }
        if client.rest(left.min(Duration::from_millis(50))).is_err() {
            return false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_age_of_a_request_survives_sleep_and_changes_of_the_clock() {
        let (now, clock) = (Instant::now(), SystemTime::now());
        let hour = Duration::from_secs(3600);
        // The computer has slept.
        assert!(Start(now, clock - hour).age() >= hour);
        assert_eq!(Start(now, clock + hour).age(), Duration::MAX);
        let little = Duration::from_millis(500);
        assert!(Start(now, clock + little).age() < hour);
    }
}
