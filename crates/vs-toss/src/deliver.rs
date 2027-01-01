//! Sends an order or a rule. If its answer is lost, exactly the same request goes out again:
//! the API knows the id in it and returns the first result instead of making another one.

use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use crate::client::{Call, Client};
use crate::failure::{Failure, Refusal};
use crate::wire::Fields;

/// The API knows an id for ten minutes. Later the same request would be a second order.
const MEMORY: Duration = Duration::from_secs(8 * 60);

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

/// `id` is the field of the answer with the id of what was made. Nothing leaves any more
/// once `still` is false.
pub fn deliver(client: &Client, call: &Call, id: &str, still: &dyn Fn() -> bool) -> Outcome {
    let made = |value: Value| value.text(id).map(|id| Outcome::Accepted(id.into()));
    let start = (Instant::now(), SystemTime::now());
    match client.send(call, still) {
        Ok(value) => {
            if let Some(outcome) = made(value) {
                return outcome;
            }
        }
        Err(Failure::Lost | Failure::Strange(_)) => {}
        Err(Failure::Refused(r)) if leaves_doubt(&r) => return Outcome::Unknown,
        Err(failure @ Failure::Refused(_)) => return Outcome::Refused(failure),
        Err(failure) => return Outcome::Unsent(failure),
    }
    for wait in &client.pace.resend {
        // By both clocks, as one of them stands still while the computer sleeps.
        let age = start.1.elapsed().unwrap_or(MEMORY);
        if !rest(client, *wait, still) || age.max(start.0.elapsed()) + *wait >= MEMORY {
            break;
        }
        match client.send(call, still) {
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
