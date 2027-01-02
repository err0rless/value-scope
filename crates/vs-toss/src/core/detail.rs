//! For the deeper page of a stock: companies in the same business, short sales and credit.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use vs_core::chrono::NaiveDate;
use vs_core::{Business, Country, DayPart, Decimal, Event, Pressure, Symbol, sample};

use super::market::{is_askable, or_none, read_listings};
use super::{Core, Phase};
use crate::client::{Call, Client, encoded};
use crate::failure::Failure;
use crate::limiter::Group;
use crate::sectors;
use crate::wire::{self, Branch, country_code};

const FILE: &str = "sectors.json";
/// Days after which everything about the sectors is asked for again.
const WEEK: i64 = 7;
/// Seconds in which the same stock isn't asked for again.
const PAUSE: u32 = 600;

/// What is known of the sectors. The broker tells the stocks of a sector, and not the sectors
/// of a stock, so they are searched from the widest down.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Tree {
    day: Option<NaiveDate>,
    branches: Vec<Branch>,
    /// By [`Tree::key`].
    members: HashMap<String, Vec<Symbol>>,
}

impl Tree {
    fn key(country: Country, id: &str) -> String {
        format!("{}:{id}", country_code(country))
    }

    /// All sectors with this stock, the narrowest first. Asks for what isn't known.
    fn find(&mut self, client: &Client, symbol: &Symbol) -> Result<Vec<Business>, Failure> {
        if self.branches.is_empty() {
            let result = client.read(&Call::get(Group::Sector, "/api/v1/sectors"))?;
            self.branches = wire::branches(&result);
        }
        let country = symbol.country();
        let mut found: Vec<Business> = Vec::new();
        let mut inside: HashSet<Option<String>> = HashSet::from([None]);
        // They come from the widest to the narrowest.
        for branch in self.branches.clone() {
            if !inside.contains(&branch.parent) {
                continue;
            }
            let key = Self::key(country, &branch.id);
            if !self.members.contains_key(&key) {
                let path = format!("/api/v1/sectors/{}/stocks", encoded(&branch.id));
                let call = Call::get(Group::Sector, path);
                let call = call.with("marketCountry", country_code(country));
                let result = or_none(client.read(&call))?.unwrap_or_default();
                self.members.insert(key.clone(), wire::members(&result));
            }
            let members = &self.members[&key];
            if members.contains(symbol) {
                found.push(Business {
                    name: sectors::shown(&branch.name).into(),
                    depth: branch.depth,
                    members: members.clone(),
                });
                inside.insert(Some(branch.id));
            }
        }
        found.sort_by_key(|s| (std::cmp::Reverse(s.depth), s.members.len()));
        Ok(found)
    }
}

#[derive(Default)]
pub struct Details {
    tree: Option<Tree>,
    asked: HashMap<Symbol, Instant>,
}

impl Details {
    /// No answer comes any more to what was asked for.
    pub fn forget_questions(&mut self) {
        self.asked.clear();
    }
}

/// What is borrowed of a stock, and short sales. `shares` is how many there are, as far as that
/// is known already.
fn pressure(
    client: &Client,
    symbol: &Symbol,
    shares: Option<Decimal>,
) -> Result<Pressure, Failure> {
    let shares = match shares {
        Some(_) => shares,
        None => {
            let listings = or_none(read_listings(client, std::slice::from_ref(symbol)))?;
            let listing = listings.into_iter().flatten().next();
            listing.and_then(|l| l.stock.shares_outstanding)
        }
    };
    let read = |what: &str| {
        let path = format!("/api/v1/stocks/{}/{what}", encoded(symbol.as_str()));
        let call = Call::get(Group::TradingTrend, path).with("count", "100");
        Ok(or_none(client.read(&call))?.unwrap_or_default())
    };
    let old_first = |mut parts: Vec<DayPart>| {
        parts.reverse();
        parts
    };
    Ok(Pressure {
        sold_short: old_first(wire::sold_short(&read("short-selling")?)),
        on_credit: old_first(wire::on_credit(&read("credit-trades")?)),
        lent: old_first(wire::lent(&read("securities-lending")?, shares)),
        origin: vs_core::Origin::Live,
    })
}

impl Core {
    pub(super) fn load_detail(&mut self, symbol: Symbol) {
        if self.is_sample {
            self.tell(Event::Sectors(symbol.clone(), sample::sectors(&symbol)));
            if let Some(pressure) = sample::pressure(&symbol) {
                self.tell(Event::Pressure(symbol, Box::new(pressure)));
            }
            return;
        }
        let pause = self.setup.pace.second * PAUSE;
        let is_known = self.details.asked.get(&symbol);
        if is_known.is_some_and(|at| at.elapsed() < pause) {
            return;
        }
        if self.phase != Phase::Up || !is_askable(&symbol) {
            return self.tell(Event::Sectors(symbol, Vec::new()));
        }
        self.details.asked.insert(symbol.clone(), Instant::now());
        if symbol.country() == Country::Kr {
            let shares = self.market.listings.get(&symbol);
            let shares = shares.and_then(|l| l.stock.shares_outstanding);
            let wanted = symbol.clone();
            self.work(move |client| pressure(client, &wanted, shares), {
                let symbol = symbol.clone();
                move |core, result| {
                    if result.is_err() {
                        core.details.asked.remove(&symbol);
                    }
                    let found = result.unwrap_or_default();
                    core.tell(Event::Pressure(symbol, Box::new(found)));
                }
            });
        }
        let today = self.now().date_naive();
        let is_new = |tree: &Tree| {
            let day = tree
                .day
                .filter(|day| (today - *day).num_days().abs() < WEEK);
            day.is_some()
        };
        let known = self.details.tree.take();
        let known = known.or_else(|| self.folder.load(FILE).value());
        let mut tree = known.filter(is_new).unwrap_or_default();
        self.details.tree = Some(tree.clone());
        let wanted = symbol.clone();
        self.work(
            move |client| {
                let found = tree.find(client, &wanted);
                Ok((tree, found))
            },
            move |core, result: Result<(Tree, _), Failure>| {
                let found = result.and_then(|(mut tree, found)| {
                    tree.day = tree.day.or(Some(today));
                    // Another stock may have been looked for at the same time.
                    if let Some(known) = core.details.tree.take() {
                        tree.members.extend(known.members);
                    }
                    core.save(FILE, &tree);
                    core.details.tree = Some(tree);
                    found
                });
                if found.is_err() {
                    core.details.asked.remove(&symbol);
                }
                core.tell(Event::Sectors(symbol, found.unwrap_or_default()));
            },
        );
    }
}
