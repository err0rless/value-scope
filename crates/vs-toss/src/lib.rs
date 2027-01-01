//! The Toss Securities Open API: account, prices, orders and rules, for real and on paper.

// Until the broker itself uses it all.
#![allow(dead_code)]

mod auto;
mod check;
mod client;
mod deliver;
mod disk;
mod failure;
mod hours;
mod journal;
mod limiter;
mod paper;
mod signals;
mod socket;
mod ticks;
pub mod vault;
mod wire;

#[cfg(test)]
mod tests;
