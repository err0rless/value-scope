//! The dividends that have come into the account. They are only read, and never in a file.

use std::collections::BTreeSet;
use std::time::Instant;

use vs_core::{Event, Received, Symbol, sample, tr};

use super::market::{is_askable, or_none};
use super::{Core, Phase};
use crate::client::{Call, Client};
use crate::failure::Failure;
use crate::limiter::Group;
use crate::wire;

/// Seconds in which they aren't asked for again.
const PAUSE: u32 = 600;
/// A list that never ends is broken. Ten thousand dividends are enough for everybody.
const PAGES: usize = 100;

/// When an account was asked about last, and what it said.
#[derive(Default)]
pub struct Income {
    known: Option<(i64, Instant, Option<Vec<Received>>)>,
}

fn read(client: &Client, account: i64) -> Result<Vec<Received>, Failure> {
    let mut all = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..PAGES {
        let call = Call::get(Group::Transaction, "/api/v1/transactions").of(account);
        let call = call.with("transactionTypes", "DIVIDEND");
        let mut call = call.with("limit", "100");
        if let Some(cursor) = &cursor {
            call = call.with("cursor", cursor);
        }
        let result = client.read(&call)?;
        all.extend(wire::received(&result));
        let next = wire::next_page(&result);
        if next.is_none() || next == cursor {
            all.sort_by_key(|r: &Received| std::cmp::Reverse(r.day));
            return Ok(all);
        }
        cursor = next;
    }
    // A part of them would look like all.
    Err(Failure::Strange(0))
}

impl Core {
    /// Everything that has come, no matter whether the stock is still owned.
    pub(super) fn load_income(&mut self) {
        if self.is_sample {
            return self.tell(Event::Received(Ok(sample::received())));
        }
        let why = tr!(
            "토스증권에 연결되면 받은 배당을 불러옵니다.",
            "Received dividends are loaded once Toss Securities is connected."
        );
        let (Some(account), Phase::Up) = (self.account, self.phase) else {
            return self.tell(Event::Received(Err(why.into())));
        };
        let pause = self.setup.pace.second * PAUSE;
        let known = self.income.known.as_ref();
        if let Some((_, _, found)) =
            known.filter(|(of, at, _)| *of == account && at.elapsed() < pause)
        {
            // Without an answer yet, one is on its way.
            if let Some(found) = found.clone() {
                self.tell(Event::Received(Ok(found)));
            }
            return;
        }
        self.income.known = Some((account, Instant::now(), None));
        let listings = &self.market.listings;
        let listed: BTreeSet<Symbol> = listings.keys().cloned().collect();
        self.work(
            move |client| {
                let found = read(client, account)?;
                // What has been sold has a name, too. Without it there is still the symbol.
                let symbols = found.iter().filter_map(|r| r.symbol.as_ref());
                let new = symbols.filter(|s| is_askable(s) && !listed.contains(s));
                let new: BTreeSet<&str> = new.map(Symbol::as_str).collect();
                let new: Vec<&str> = new.into_iter().collect();
                let mut listings = Vec::new();
                for some in new.chunks(100) {
                    let call = Call::get(Group::Stock, "/api/v1/stocks");
                    let call = call.with("symbols", some.join(","));
                    if let Ok(Some(result)) = or_none(client.read(&call)) {
                        listings.extend(wire::listings(&result));
                    }
                }
                Ok((found, listings))
            },
            move |core, result| match result {
                Ok((found, listings)) => {
                    core.learn_listings(listings);
                    core.income.known = Some((account, Instant::now(), Some(found.clone())));
                    core.tell(Event::Received(Ok(found)));
                }
                Err(failure) => {
                    core.income.known = None;
                    core.tell(Event::Received(Err(failure.text())));
                }
            },
        );
    }
}
