//! Everything that has to be known about a stock before an order, asked for at the same time
//! so that it is from the same moment.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::Value;
use vs_core::{Country, Filing, OrderBook, Side, Symbol};

use super::{Core, Input, Then};
use crate::client::{Call, Client, encoded};
use crate::hours::Calendar;
use crate::limiter::Group;
use crate::wire::{self, Fields, Listing, Price, Rate, country_code};

/// What an order or a rule of the real account needs beyond the market.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Purpose {
    Paper,
    Order(Side),
    Rule,
}

/// What can't be found out stays empty, and the checks say what is missing.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub listing: Option<Listing>,
    pub price: Option<Price>,
    pub book: Option<OrderBook>,
    /// The highest and the lowest price of the day.
    pub range: (Option<Decimal>, Option<Decimal>),
    pub notices: Option<Vec<Filing>>,
    /// Cash to buy with, or shares to sell.
    pub available: Option<Decimal>,
    /// All shares in the account.
    pub held: Option<Decimal>,
    rate: Option<Rate>,
    calendar: Option<Calendar>,
    /// What is wrong with the connection itself.
    pub trouble: Option<String>,
}

#[derive(Clone, Copy)]
enum Part {
    Listing,
    Price,
    Book,
    Range,
    Notices,
    Available,
    Held,
    Rate,
    Calendar,
}

struct Question {
    symbol: Symbol,
    today: NaiveDate,
    calls: Vec<(Part, Call)>,
}

impl Core {
    /// `then` gets `None` if the connection or the account has changed meanwhile, or if
    /// there is none.
    pub(super) fn look(
        &mut self,
        symbol: &Symbol,
        purpose: Purpose,
        then: impl FnOnce(&mut Self, Option<Look>) + Send + 'static,
    ) {
        let Some(client) = self.connected_client() else {
            return then(self, None);
        };
        let question = Question {
            symbol: symbol.clone(),
            today: self.now().date_naive(),
            calls: self.questions(symbol, purpose),
        };
        let (inbox, epoch, asked) = (self.inbox.clone(), self.epoch, Instant::now());
        self.lookers.run(move || {
            let look = catch_unwind(AssertUnwindSafe(|| question.ask(&client)));
            let look = look.unwrap_or_default();
            let then: Then = Box::new(move |core| {
                if core.epoch != epoch {
                    return then(core, None);
                }
                core.learn(&question.symbol, &look, asked);
                then(core, Some(look));
            });
            let _ = inbox.send(Input::Always(then));
        });
    }

    fn questions(&self, symbol: &Symbol, purpose: Purpose) -> Vec<(Part, Call)> {
        let text = symbol.as_str();
        let of_stock = |group, path: &str, key| Call::get(group, path).with(key, text);
        let (group, country) = (Group::MarketData, symbol.country());
        let mut calls = vec![
            (
                Part::Listing,
                of_stock(Group::Stock, "/api/v1/stocks", "symbols"),
            ),
            (Part::Price, of_stock(group, "/api/v1/prices", "symbols")),
            (Part::Book, of_stock(group, "/api/v1/orderbook", "symbol")),
            (Part::Notices, warnings_call(symbol)),
        ];
        let now = self.now();
        let calendar = self.market.calendars.get(&country);
        if !calendar.is_some_and(|c| c.covers(now)) {
            calls.push((Part::Calendar, calendar_call(country)));
        }
        let currency = match country {
            Country::Kr => {
                let range = of_stock(group, "/api/v1/price-limits", "symbol");
                calls.push((Part::Range, range));
                "KRW"
            }
            Country::Us => {
                let second = self.setup.pace.second;
                let is_new = |age: Duration| age < second * 60;
                if !self.market.rate.as_ref().is_some_and(|r| is_new(r.age())) {
                    calls.push((Part::Rate, rate_call()));
                }
                "USD"
            }
        };
        let of_account = match purpose {
            Purpose::Paper => None,
            Purpose::Order(Side::Buy) => Some((
                Part::Available,
                Call::get(Group::OrderInfo, "/api/v1/buying-power").with("currency", currency),
            )),
            Purpose::Order(Side::Sell) => Some((
                Part::Available,
                of_stock(Group::OrderInfo, "/api/v1/sellable-quantity", "symbol"),
            )),
            Purpose::Rule => Some((Part::Held, Call::get(Group::Asset, "/api/v1/holdings"))),
        };
        if let (Some((part, call)), Some(account)) = (of_account, self.account) {
            calls.push((part, call.of(account)));
        }
        calls
    }

    /// The screen gets to see the same numbers.
    fn learn(&mut self, symbol: &Symbol, look: &Look, asked: Instant) {
        if let Some(rate) = look.rate {
            self.learn_rate(rate);
        }
        if let Some(calendar) = &look.calendar {
            self.learn_calendar(symbol.country(), calendar.clone());
        }
        if let Some(listing) = &look.listing {
            self.learn_listings(vec![listing.clone()]);
        }
        if let Some(book) = &look.book {
            self.see_book(book.clone(), Some(asked));
        }
        if let Some(price) = &look.price {
            self.see(symbol, price.price, price.at);
        }
    }
}

pub fn rate_call() -> Call {
    let call = Call::get(Group::MarketInfo, "/api/v1/exchange-rate");
    call.with("baseCurrency", "USD")
        .with("quoteCurrency", "KRW")
}

pub fn calendar_call(country: Country) -> Call {
    let path = format!("/api/v1/market-calendar/{}", country_code(country));
    Call::get(Group::MarketInfo, path)
}

pub fn warnings_call(symbol: &Symbol) -> Call {
    let path = format!("/api/v1/stocks/{}/warnings", encoded(symbol.as_str()));
    Call::get(Group::Stock, path)
}

impl Question {
    fn ask(&self, client: &Client) -> Look {
        let mut look = Look::default();
        std::thread::scope(|scope| {
            let calls = self.calls.iter();
            let asked: Vec<_> = calls
                .map(|(part, call)| (*part, scope.spawn(move || client.read(call))))
                .collect();
            for (part, answer) in asked {
                match answer.join() {
                    Ok(Ok(value)) => self.read(part, &value, &mut look),
                    Ok(Err(failure)) if failure.is_general() => {
                        look.trouble = Some(failure.text());
                    }
                    _ => {}
                }
            }
        });
        look
    }

    fn read(&self, part: Part, value: &Value, look: &mut Look) {
        let symbol = &self.symbol;
        match part {
            Part::Listing => {
                let mut all = wire::listings(value).into_iter();
                look.listing = all.find(|l| l.stock.symbol == *symbol);
            }
            Part::Price => {
                let mut all = wire::prices(value).into_iter();
                look.price = all.find(|p| p.symbol == *symbol);
            }
            Part::Book => look.book = Some(wire::book(value, symbol)),
            Part::Range => look.range = wire::price_limits(value),
            Part::Notices => look.notices = Some(wire::notices(value, symbol, self.today)),
            Part::Available => {
                let cash = value.number("cashBuyingPower");
                look.available = cash.or_else(|| value.number("sellableQuantity"));
            }
            Part::Held => look.held = Some(held(value, symbol)),
            Part::Rate => look.rate = wire::rate(value),
            Part::Calendar => look.calendar = Calendar::read(value, symbol.country()),
        }
    }
}

/// How many shares of a stock the list of holdings has.
pub fn held(holdings: &Value, symbol: &Symbol) -> Decimal {
    let items = holdings.list("items").iter();
    let items = items.filter(|i| i.text("symbol") == Some(symbol.as_str()));
    items.filter_map(|i| i.number("quantity")).sum()
}
