//! Tests of the whole crate against a server on this computer.

mod client;
mod deliver;
mod elsewhere;
mod income;
mod link;
mod market;
mod recall;
mod rules;
mod samples;
mod schema;
mod screen;
mod server;
mod socket;
mod trade;

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use crate::client::Pace;

/// A folder of its own that goes away with the test.
pub struct Scratch(PathBuf);

impl Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn scratch() -> Scratch {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("vs-toss-{}-{next}", std::process::id());
    let dir = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}

/// Everything that waits is a hundred times as fast.
pub fn hurry() -> Pace {
    Pace {
        connect: Duration::from_secs(2),
        answer: Duration::from_secs(5),
        retry: Duration::from_millis(10),
        resend: [10, 30, 70].map(Duration::from_millis).into(),
        memory: Duration::from_secs(8 * 60),
        ticket: Duration::from_secs(30),
        second: Duration::from_millis(10),
    }
}
