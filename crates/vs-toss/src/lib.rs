//! The Toss Securities Open API: account, prices, orders and rules, for real and on paper.
//!
//! [`Broker`] takes commands and tells what happens as events. One thread owns all state (the
//! module `core`); requests run on others, so nothing ever waits for the network.
//!
//! - Without keys it shows samples. Their prices move by themselves, and orders and rules on
//!   paper work with them.
//! - Warnings of the broker about a stock come as [`Event::Filings`] of the kind `Notice`:
//!   all there are, or an empty list. They have to be merged with the filings of other
//!   sources.
//! - There are two ledgers on paper, one for real prices and one for samples. Each only ever
//!   sees its own prices, so changing between the two worlds can't spoil a position. The
//!   screen shows the one that belongs to the prices of now.
//! - Everything that may have reached the broker is in the journal before it is sent, see
//!   `docs/trading-safety.md`.

mod auto;
mod check;
mod client;
mod core;
mod deliver;
mod directory;
mod disk;
mod failure;
mod hours;
mod journal;
mod limiter;
mod names;
mod paper;
mod sectors;
mod signals;
mod socket;
mod ticks;
pub mod vault;
mod wire;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use vs_core::{Command, Event};

use crate::client::{Addresses, Pace};
use crate::core::{Core, Input, Setup};

/// The name of the keys in the credential store.
const KEYS: &str = "toss";
/// A little more than what orders on their way get.
const LAST_WAIT: Duration = Duration::from_secs(2);

/// Runs until it is dropped.
pub struct Broker {
    inbox: Sender<Input>,
    is_open: Arc<RwLock<bool>>,
    /// Ends with the thread that owns everything.
    end: Receiver<()>,
}

impl Broker {
    /// `dir` holds state: orders, rules, the ledgers on paper and settings, but no keys.
    /// `emit` is called from the threads of the broker, one event after the other, and must
    /// not drop it. Unless it `trades`, it takes no orders and no rules.
    pub fn start(dir: PathBuf, trades: bool, emit: Arc<dyn Fn(Event) + Send + Sync>) -> Self {
        let setup = Setup {
            dir,
            addresses: Addresses::real(),
            pace: Pace::default(),
            vault: KEYS.into(),
            trades,
        };
        Self::launch(setup, emit)
    }

    fn launch(setup: Setup, emit: Arc<dyn Fn(Event) + Send + Sync>) -> Self {
        let (inbox, messages) = channel();
        let is_open = Arc::new(RwLock::new(true));
        let gate = is_open.clone();
        let emit = Arc::new(move |event| {
            if *gate.read().unwrap_or_else(PoisonError::into_inner) {
                emit(event);
            }
        });
        let (running, end) = channel();
        let sender = inbox.clone();
        let thread = std::thread::Builder::new().name("toss-core".into());
        let started = thread.spawn(move || {
            let _running: Sender<()> = running;
            Core::new(setup, emit, sender).run(&messages);
        });
        if let Err(e) = started {
            panic!("a thread can't be started: {e}");
        }
        Self {
            inbox,
            is_open,
            end,
        }
    }

    /// Returns at once. Commands for others are ignored.
    pub fn send(&self, command: Command) {
        let _ = self.inbox.send(Input::Command(command));
    }
}

impl Drop for Broker {
    /// There are no events after this. Orders on their way get a moment for their answer;
    /// if it doesn't come, the next start looks for them.
    fn drop(&mut self) {
        *self.is_open.write().unwrap_or_else(PoisonError::into_inner) = false;
        let _ = self.inbox.send(Input::Stop);
        let _ = self.end.recv_timeout(LAST_WAIT);
    }
}
