//! The broker as the screen sees it, with a fake server behind it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rust_decimal::Decimal;
use vs_core::{
    Command, Event, Holding, Limits, Link, Order, OrderDraft, OrderPrice, OrderSize, OrderState,
    Rule, RuleDraft, RuleState, RuleTicket, Side, Source, Store, Symbol, Ticket, TradeMode,
    Trigger,
};

use super::server::{EVENING, Server, keys};
use super::{Scratch, hurry, scratch};
use crate::client::{Pace, random};
use crate::core::Setup;
use crate::{Broker, vault};

/// What the screen knows, and everything that it was told.
#[derive(Default)]
pub struct Seen {
    pub store: Store,
    pub log: Vec<Event>,
}

impl Seen {
    /// Messages as `title: detail`.
    pub fn messages(&self) -> Vec<String> {
        let all = self.log.iter().filter_map(|e| match e {
            Event::Message { title, detail, .. } => Some(format!("{title}: {detail}")),
            _ => None,
        });
        all.collect()
    }

    pub fn has_told(&self, text: &str) -> bool {
        self.messages().iter().any(|m| m.contains(text))
    }

    pub fn order(&self, id: &str) -> Option<&Order> {
        self.store.orders.iter().find(|o| o.id == id)
    }

    /// The newest order of a mode.
    pub fn newest(&self, mode: TradeMode) -> Option<&Order> {
        self.store.orders.iter().find(|o| o.mode == mode)
    }

    pub fn rule(&self, name: &str) -> Option<&Rule> {
        self.store.rules.iter().find(|r| r.draft.name == name)
    }
}

pub struct Screen {
    broker: Option<Broker>,
    seen: Arc<Mutex<Seen>>,
    pub server: Server,
    pub dir: Scratch,
    pub vault: String,
    pub pace: Pace,
    pub trades: bool,
}

impl Screen {
    /// Before the app is started.
    pub fn off() -> Self {
        Self {
            broker: None,
            seen: Arc::default(),
            server: Server::start(),
            dir: scratch(),
            vault: format!("test-{:x}", random()),
            pace: hurry(),
            trades: true,
        }
    }

    /// Without keys.
    pub fn samples() -> Self {
        let mut screen = Self::off();
        screen.start();
        let count = vs_core::sample::stocks().len();
        screen.wait("the samples", |s| {
            s.store.portfolio().is_some() && s.store.quotes.len() == count
        });
        screen
    }

    /// With keys, in paper mode, and with everything that matters loaded.
    pub fn connected() -> Self {
        Self::connected_at(EVENING)
    }

    /// The same at another time. Later in a test the clock can only go on.
    pub fn connected_at(clock: &str) -> Self {
        let mut screen = Self::off();
        screen.server.world().set_clock(clock);
        screen.connect();
        screen
    }

    /// The same in the other mode, with high limits.
    pub fn live() -> Self {
        let screen = Self::connected();
        screen.go_live(50_000_000, 200_000_000, 50);
        screen
    }

    /// The same with a second account that isn't on screen.
    pub fn with_two_accounts() -> Self {
        let mut screen = Self::off();
        screen.server.world().add_account();
        screen.connect();
        screen.go_live(50_000_000, 200_000_000, 50);
        screen
    }

    /// Goes to another account.
    #[track_caller]
    pub fn turn_to(&self, account: i64) {
        self.send(Command::SelectAccount(account));
        self.wait("the other account", |s| {
            s.store.account == Some(account) && s.store.mode == TradeMode::Paper
        });
    }

    pub fn go_live(&self, per_order: i64, per_day: i64, orders_per_day: u32) {
        self.send(Command::SetLimits(Limits {
            per_order: per_order.into(),
            per_day: per_day.into(),
            orders_per_day,
        }));
        self.send(Command::SetMode(TradeMode::Live));
        self.wait("live mode", |s| s.store.mode == TradeMode::Live);
    }

    pub fn store_keys(&self) {
        vault::set(&self.vault, &keys().joined()).unwrap();
    }

    pub fn connect(&mut self) {
        self.store_keys();
        self.start();
        self.wait("the connection", |s| {
            let real = s.store.account_portfolio.as_ref();
            let has_price = |h: &Holding| s.store.quotes.contains_key(&h.symbol);
            s.store.link(Source::Toss) == &Link::Connected
                && real.is_some_and(|p| p.holdings.iter().all(has_price))
                && !s.store.hours.is_empty()
                && s.store.quotes.len() >= 5
        });
    }

    /// The app, with what earlier ones have left.
    pub fn start(&mut self) {
        assert!(self.broker.is_none());
        *self.seen() = Seen::default();
        let setup = Setup {
            dir: self.dir.to_path_buf(),
            addresses: Some(self.server.addresses.clone()),
            pace: self.pace.clone(),
            vault: self.vault.clone(),
            trades: self.trades,
        };
        let seen = self.seen.clone();
        let emit = Arc::new(move |event: Event| {
            let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
            seen.log.push(event.clone());
            seen.store.apply(event);
        });
        self.broker = Some(Broker::launch(setup, emit));
    }

    /// Closes the app.
    pub fn stop(&mut self) {
        self.broker = None;
    }

    pub fn send(&self, command: Command) {
        self.broker.as_ref().unwrap().send(command);
    }

    pub fn seen(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[track_caller]
    pub fn wait(&self, what: &str, is_done: impl Fn(&Seen) -> bool) {
        let start = Instant::now();
        loop {
            {
                let seen = self.seen();
                if is_done(&seen) {
                    return;
                }
                if start.elapsed() > Duration::from_secs(10) {
                    let mut last = seen.messages();
                    last.extend(seen.store.orders.iter().map(|o| format!("{o:?}")));
                    last.extend(seen.store.rules.iter().map(|r| format!("{r:?}")));
                    panic!("still waiting for {what}: {last:#?}");
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Until a message with this text comes.
    #[track_caller]
    pub fn hear(&self, text: &str) {
        self.wait(text, |s| s.has_told(text));
    }

    #[track_caller]
    pub fn check(&self, draft: OrderDraft) -> Ticket {
        let count = |s: &Seen| {
            let tickets = s.log.iter().filter(|e| matches!(e, Event::Ticket(_)));
            tickets.count()
        };
        let before = count(&self.seen());
        self.send(Command::CheckOrder(draft));
        self.wait("a ticket", |s| count(s) > before);
        let seen = self.seen();
        let last = seen.log.iter().rev().find_map(|e| match e {
            Event::Ticket(ticket) => Some((**ticket).clone()),
            _ => None,
        });
        last.unwrap()
    }

    #[track_caller]
    pub fn check_rule(&self, draft: RuleDraft) -> RuleTicket {
        let tickets = |s: &Seen| {
            let all = s.log.iter().filter_map(|e| match e {
                Event::RuleTicket(ticket) => Some((**ticket).clone()),
                _ => None,
            });
            all.collect::<Vec<_>>()
        };
        let before = tickets(&self.seen()).len();
        self.send(Command::CheckRule(draft));
        self.wait("a ticket of a rule", |s| tickets(s).len() > before);
        let mut all = tickets(&self.seen());
        all.pop().unwrap()
    }

    /// Checks an order that nothing speaks against, and confirms it.
    #[track_caller]
    pub fn order(&self, draft: OrderDraft) -> Ticket {
        let ticket = self.check(draft);
        assert_eq!(ticket.blocks, [""; 0]);
        self.send(Command::ConfirmOrder(ticket.id));
        ticket
    }

    /// Until the newest live order is in this state.
    #[track_caller]
    pub fn wait_live(&self, state: OrderState) -> Order {
        self.wait(&format!("{state:?}"), |s| {
            s.newest(TradeMode::Live).is_some_and(|o| o.state == state)
        });
        let seen = self.seen();
        seen.newest(TradeMode::Live).unwrap().clone()
    }

    /// Until a rule is in this state, and until it is known what it has done before.
    #[track_caller]
    pub fn wait_rule(&self, name: &str, state: RuleState) -> Rule {
        let is_sure = |r: &Rule| {
            let last = r.history.first();
            last.is_none_or(|e| !e.text.contains("직전에 주문했는지 확인하고 있습니다"))
        };
        self.wait(&format!("{name} {state:?}"), |s| {
            s.rule(name).is_some_and(|r| r.state == state && is_sure(r))
        });
        self.seen().rule(name).unwrap().clone()
    }

    /// Everything that the broker has done because of the last command or time has passed.
    pub fn rest(&self) {
        std::thread::sleep(Duration::from_millis(150));
    }
}

pub fn symbol(text: &str) -> Symbol {
    Symbol::new(text)
}

pub fn draft(text: &str, side: Side, price: OrderPrice, size: OrderSize) -> OrderDraft {
    OrderDraft {
        symbol: symbol(text),
        side,
        price,
        size,
    }
}

/// A purchase at a fixed price.
pub fn buy(text: &str, price: Decimal, shares: i64) -> OrderDraft {
    let size = OrderSize::Shares(shares.into());
    draft(text, Side::Buy, OrderPrice::Limit(price), size)
}

pub fn sell(text: &str, price: Decimal, shares: i64) -> OrderDraft {
    OrderDraft {
        side: Side::Sell,
        ..buy(text, price, shares)
    }
}

pub fn rule(name: &str, text: &str, trigger: Trigger, side: Side, quantity: i64) -> RuleDraft {
    RuleDraft {
        name: name.into(),
        symbol: symbol(text),
        trigger,
        side,
        quantity: quantity.into(),
        price: OrderPrice::Market,
        profit_limit: None,
        until: "2026-09-10".parse().unwrap(),
    }
}

pub fn won(value: i64) -> Decimal {
    value.into()
}
