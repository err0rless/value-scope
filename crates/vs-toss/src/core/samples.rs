//! The world without keys: stocks that exist at prices that don't. Orders and rules on paper
//! work here as they do with real prices, so that everything can be tried out first.

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, dec};
use vs_core::{Country, Event, Interval, Origin, Quote, Symbol, sample};

use super::Core;
use super::market::is_ours;
use crate::client::random;
use crate::wire::{Listing, Rate};

const RATE: Decimal = dec!(1_384.20);

/// From 0 to 1.
fn chance() -> f64 {
    (random() >> 11) as f64 / (1_u64 << 53) as f64
}

impl Core {
    pub(super) fn show_samples(&mut self) {
        self.learn_rate(Rate {
            buying: RATE,
            middle: RATE,
            at: None,
        });
        let stocks = sample::stocks();
        self.set_directory(&stocks);
        let listing = |stock| Listing {
            stock,
            english: None,
            is_halted: false,
            is_delisted: false,
        };
        self.learn_listings(stocks.iter().cloned().map(listing).collect());
        for symbol in stocks.iter().map(|s| &s.symbol) {
            if let Some(quote) = sample::quote(symbol) {
                let price = quote.price.to_f64().unwrap_or_default();
                self.market.samples.push((symbol.clone(), price));
                self.market.set_sample(quote);
            }
            self.show_sample_chart(symbol, Interval::Day);
            // Warnings of a real stock would look like real ones.
            self.tell(Event::Filings(symbol.clone(), Vec::new()));
        }
        let mut indicators = sample::indicators();
        indicators.retain(|i| is_ours(&i.id));
        self.tell(Event::Indicators(indicators));
        let mut notable = sample::notable();
        notable.sort_by_key(|n| n.symbol.country() == Country::Kr);
        self.tell(Event::Notable(notable));
        let watched = self.settings.watched.clone();
        self.market.watched = watched.unwrap_or_else(sample::watched);
        self.tell(Event::Watched(self.market.watched.clone()));
        if let Some(open) = self.market.open.clone() {
            self.show_sample(&open);
        }
    }

    pub(super) fn show_sample(&mut self, symbol: &Symbol) {
        for interval in [Interval::Day, Interval::Minute] {
            self.show_sample_chart(symbol, interval);
        }
        self.tell(Event::Flows(symbol.clone(), sample::flows(symbol)));
        self.show_sample_book(symbol);
    }

    fn show_sample_book(&mut self, symbol: &Symbol) {
        if let Some(quote) = self.market.quotes.get(symbol) {
            let book = sample::book(symbol, quote.price);
            self.see_book(book, None);
        }
    }

    pub(super) fn show_sample_chart(&mut self, symbol: &Symbol, interval: Interval) {
        let candles = self.market.sample_chart(symbol, interval);
        let origin = Origin::Sample;
        self.tell(Event::Candles(symbol.clone(), interval, candles, origin));
    }

    /// Lets the prices move a little, but never far from where they started.
    pub(super) fn drift(&mut self) {
        let now = sample::now();
        let mut moved = Vec::new();
        for (symbol, middle) in &self.market.samples {
            if chance() < 0.5 {
                continue;
            }
            let Some(quote) = self.market.quotes.get(symbol) else {
                continue;
            };
            let price = quote.price.to_f64().unwrap_or(*middle);
            let back = (price / middle - 1.0) * 0.03;
            let next = price * (1.0 + (chance() - 0.5) * 0.004 - back);
            let next = next.clamp(middle * 0.97, middle * 1.03);
            let price = sample::on_tick(symbol, next);
            let traded = Decimal::from(random() % 400);
            moved.push(Quote {
                price,
                at: Some(now),
                volume: quote.volume.map(|v| v + traded),
                turnover: quote.turnover.map(|t| (t + traded * price).round()),
                ..quote.clone()
            });
        }
        for quote in moved {
            let symbol = quote.symbol.clone();
            self.market.set_sample(quote);
            self.on_price(&symbol);
            if self.market.open.as_ref() == Some(&symbol) {
                self.show_sample_book(&symbol);
            }
        }
        if let Some(open) = self.market.open.clone()
            && self.market.is_old_chart(&open, self.setup.pace.second * 20)
        {
            self.show_sample_chart(&open, Interval::Minute);
        }
    }
}
