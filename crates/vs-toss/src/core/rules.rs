//! Rules that trade by themselves. Those on paper are watched here, as long as the app runs.
//! Real ones are registered at the broker and work without it; here is only written down
//! what they are, and the lists of the broker say what became of them.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use chrono::NaiveDate;
use rust_decimal::{Decimal, dec};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use vs_core::{
    Country, Currency, Event, Interval, OrderDraft, OrderPrice, OrderSize, Phrase, Rule, RuleDraft,
    RuleEntry, RuleState, RuleTicket, Side, Symbol, Time, TradeMode, Trigger, phrase, tr, trf,
};

use super::look::{Look, Purpose};
use super::market::read_candles;
use super::recall::{Left, STOPPED, TRACING, Trace, Undone, Work, undo};
use super::trade::{ARRIVAL, new_key};
use super::{Core, RULES, Reading, Task};
use crate::auto::{
    Guard, Listed, Remote, Run, action, bad_rule, cap, excess, is_open_ended, is_over,
    live_warnings, met, met_daily, needed, order_price, out_of_range, read_conditional, read_guard,
    read_runs, read_strategy, registration, warnings, worth,
};
use crate::check::{noticed, over_limits};
use crate::client::{Call, Client};
use crate::deliver::Outcome;
use crate::failure::Failure;
use crate::hours::trading_date;
use crate::journal::{Entry, Fate, Usage, What};
use crate::limiter::Group;
use crate::paper::Ledger;
use crate::wire::{self, Fields, Price};

const NOT_MADE: Phrase = phrase("규칙을 만들지 않음", "Rule not created");
const NOT_CHANGED: Phrase = phrase("규칙을 바꾸지 않음", "Rule not changed");
const NOT_DELETED: Phrase = phrase("규칙을 삭제하지 못함", "Couldn't delete the rule");
/// What a rule did, newest first. Older entries go.
const HISTORY: usize = 30;
/// Above this the broker wants the user to agree to the amount, and rules have no second
/// step in which they could.
const LARGE: Decimal = dec!(100_000_000);
/// Seconds until a new registration has to be in the list.
pub const GRACE: u32 = 10;
/// Seconds between two looks at a strategy that is making its order.
const SOON: u32 = 3;
/// Seconds after which a change of the shares surely wasn't the order of the rule itself, as
/// that would be in the list by then.
const SETTLED: u32 = 120;
const PAGES: usize = 10;
const UNCLEAR: Phrase = phrase(
    "직전에 주문했는지 확인하고 있습니다. 확인된 뒤에 다시 시도해 주세요.",
    "Checking whether it ordered just before. Try again once that is known.",
);
pub const DELETED: Phrase = phrase(
    "토스증권에서 삭제되어 멈췄습니다.",
    "Paused because it was deleted at Toss Securities.",
);
const LEAVING: Phrase = phrase(
    "토스증권에서 등록을 해제하는 중입니다. 잠시 후 다시 시도해 주세요.",
    "It is being removed at Toss Securities. Try again in a moment.",
);
/// Strategies whose rules are asked for in one go.
const TREES: usize = 10;

/// A real rule of this app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub rule: Rule,
    pub account: i64,
    /// Under which it was registered the last time.
    key: String,
    /// `None` if it isn't registered, or if nobody knows whether it is.
    pub remote: Option<Remote>,
    /// It was deleted there, but it may have ordered something just before.
    #[serde(default)]
    pub trace: Option<Trace>,
    /// What it may buy for, in won. So much of the limits is kept free for it.
    worth: Decimal,
    /// How many shares there were when it was registered.
    #[serde(default)]
    held: Option<Decimal>,
    /// What its strategy checks, so that it orders once. `None` until that is known: for a rule
    /// of an older version or one whose file was lost.
    #[serde(default)]
    guard: Option<Guard>,
    /// Since when there is another number of shares, so that it doesn't order any more.
    #[serde(skip)]
    blocked: Option<Time>,
    /// Since when the broker has to know it.
    #[serde(skip)]
    pub since: Option<Time>,
    /// Nobody has looked yet whether the price has passed it while it was being registered.
    #[serde(default)]
    is_unchecked: bool,
    /// When the broker was asked the last time and it hadn't ordered anything.
    #[serde(skip)]
    pub idle: Option<Time>,
    /// It is being deleted at the broker.
    #[serde(skip)]
    pub is_leaving: bool,
    /// This app has asked the broker to delete it, so nobody else did.
    #[serde(default)]
    pub is_asked: bool,
    /// The broker is making its order.
    #[serde(skip)]
    pub is_ordering: bool,
    /// Everything was stopped, so it has to go, and so has what it has ordered before.
    #[serde(default)]
    pub is_unwanted: bool,
    /// The last day whose trouble is in the history.
    #[serde(default)]
    noted: Option<NaiveDate>,
    /// It should be gone but couldn't be deleted, and the user knows that.
    #[serde(skip)]
    is_stuck: bool,
}

impl Kept {
    /// It hasn't ordered anything, as far as anybody knows.
    pub fn is_waiting(&self) -> bool {
        matches!(self.rule.state, RuleState::Watching | RuleState::Paused)
    }

    /// Something of it is at the broker, or may be, so it can still order.
    pub fn is_open(&self) -> bool {
        self.rule.state == RuleState::Watching || self.remote.is_some()
    }

    /// Somebody has deleted it elsewhere. They may have ordered the same by hand instead, so an
    /// order that looks like its own can be theirs.
    pub fn is_deleted_elsewhere(&self) -> bool {
        self.trace.is_some() && !self.is_asked && !self.rule.draft.trigger.is_daily()
    }

    /// Whether the orders of both look the same.
    pub fn orders_like(&self, other: &Self) -> bool {
        let of = |k: &Self| {
            let draft = &k.rule.draft;
            let what = (draft.symbol.clone(), draft.side, draft.quantity);
            (k.account, what, draft.price, draft.profit_price())
        };
        of(self) == of(other)
    }

    fn may_start(&self) -> bool {
        matches!(self.rule.state, RuleState::Paused | RuleState::Failed) && !self.is_leaving
    }

    /// What keeps a daily rule from its order, as a sentence after another one.
    fn checks(&self) -> String {
        let (Some(held), Some(guard)) = (self.held, self.guard) else {
            return String::new();
        };
        let currency = self.rule.draft.symbol.country().currency();
        let held = wire::shares(held);
        match guard.cap.map(|cap| wire::money(cap, currency)) {
            Some(cap) => trf!(
                " 보유 수량이 {held}에서 바뀌거나 현재가가 {cap}보다 높으면 주문하지 않습니다.",
                " It only orders while you hold {held} and at a price of {cap} or lower."
            ),
            None => trf!(
                " 보유 수량이 {held}에서 바뀌면 주문하지 않습니다.",
                " It only orders while you hold {held}."
            ),
        }
    }

    /// It isn't at the broker any more, so only what this app knows of it counts.
    fn forget_remote(&mut self) {
        self.remote = None;
        self.trace = None;
        self.is_ordering = false;
        self.is_asked = false;
        self.is_unwanted = false;
        self.is_unchecked = false;
        self.rule.draft.add_profit_limit();
    }
}

/// What is known of rules beyond their own state.
#[derive(Default)]
pub struct Registry {
    /// Made elsewhere, such as in the app of the broker.
    conditionals: Vec<Listed>,
    strategies: Vec<Listed>,
    /// What strategies do, by their id, as the list doesn't say it.
    trees: HashMap<String, Value>,
    /// When a daily rule on paper was tried the last time.
    tried: HashMap<String, Instant>,
    /// How many that can't be shown the user has been told of.
    odd: usize,
    /// The last one that was checked.
    shown: Option<Shown>,
}

/// What a confirmation has named.
struct Shown {
    draft: RuleDraft,
    held: Decimal,
    cap: Option<Decimal>,
}

/// What a real rule is registered with.
struct Terms {
    client: Arc<Client>,
    account: i64,
    name: String,
    /// As it is sent: a purchase at the market price of a price rule gets a limit.
    draft: RuleDraft,
    /// Shares in the account now.
    held: Decimal,
    /// The highest price at which it buys, if the user hasn't named a limit.
    cap: Option<Decimal>,
    rate: Decimal,
    /// What its order comes to at most.
    won: Decimal,
    /// What the limits allow for it.
    most: Decimal,
}

impl Registry {
    /// How many there are at the broker that weren't made in this app.
    pub fn others(&self) -> usize {
        self.conditionals.len() + self.strategies.len()
    }
}

pub fn note(rule: &mut Rule, at: Time, text: impl Into<String>) {
    let text = text.into();
    rule.history.insert(0, RuleEntry { at, text });
    rule.history.truncate(HISTORY);
}

/// Rules on paper only.
pub fn pause_all(ledger: &mut Ledger, now: Time, why: &str) {
    let rules = ledger.rules.iter_mut();
    for rule in rules.filter(|r| r.state == RuleState::Watching) {
        rule.state = RuleState::Paused;
        note(rule, now, why);
    }
}

/// Whether the history has this, which may be from a time with another language.
fn is_said(text: &str, phrase: Phrase) -> bool {
    [phrase.korean, phrase.english].contains(&text)
}

pub fn title(draft: &RuleDraft) -> String {
    format!("'{}'", draft.name.trim())
}

/// Whether a rule in the list does the same. Its own id isn't in there, and neither is the
/// direction in which the price has to move.
fn is_same(listed: &Listed, draft: &RuleDraft) -> bool {
    let Some(other) = &listed.draft else {
        return false;
    };
    let is_named = !draft.trigger.is_daily() || other.name == draft.name.trim();
    is_named
        && (&other.symbol, other.side) == (&draft.symbol, draft.side)
        && (other.quantity, other.price) == (draft.quantity, draft.price)
        && other.profit_price() == draft.profit_price()
        && other.until == draft.until
        && levels(other.trigger) == levels(draft.trigger)
}

/// Whether a rule in the list can be this one although it looks different from what was sent. One
/// that can't be read is only known by its name.
fn is_alike(listed: &Listed, draft: &RuleDraft) -> bool {
    let name = listed
        .label
        .as_ref()
        .map(|(name, _)| name == draft.name.trim());
    let is_alike = |other: &RuleDraft| {
        let what = (&draft.symbol, draft.side, draft.quantity);
        // One of the user for the same stock has other prices. Nobody may stop that one.
        let is_limit = matches!(draft.price, OrderPrice::Limit(_)) && other.price == draft.price;
        let is_price = is_limit || levels(other.trigger) == levels(draft.trigger);
        (&other.symbol, other.side, other.quantity) == what && (is_price || name == Some(true))
    };
    match &listed.draft {
        Some(other) => name != Some(false) && is_alike(other),
        None => name == Some(true),
    }
}

fn levels(trigger: Trigger) -> Trigger {
    match trigger {
        Trigger::PriceAtLeast(at) => Trigger::PriceAtMost(at),
        other => other,
    }
}

/// All pages of a list, and whether that was all.
fn read_pages(client: &Client, call: &Call, key: &str) -> Result<(Vec<Value>, bool), Failure> {
    let (mut all, mut next) = (Vec::new(), None::<String>);
    for _ in 0..PAGES {
        let mut call = call.clone().with("limit", "100");
        if let Some(next) = &next {
            call = call.with("cursor", next);
        }
        let page = client.read(&call)?;
        all.extend(page.list(key).iter().cloned());
        next = wire::next_page(&page);
        if next.is_none() {
            return Ok((all, true));
        }
    }
    Ok((all, false))
}

/// The days of the last week on which a strategy has ordered, the newest first. It is more than
/// one if nobody has taken the first order.
fn busy_days(runs: &[Run], today: NaiveDate) -> Vec<&Run> {
    let week = chrono::Duration::days(7);
    let busy = runs.iter().filter(|r| r.has_ordered());
    busy.filter(|r| today - r.date <= week).collect()
}

fn has(all: &[Value], key: &str, id: &str) -> bool {
    all.iter().any(|v| v.text(key) == Some(id))
}

/// What is asked about strategies.
struct Strategies {
    all: Vec<Value>,
    is_whole: bool,
    /// Those that were asked for by their id and that the broker doesn't know.
    gone: Vec<Remote>,
    /// The details of some of them, by their id.
    trees: Vec<(String, Value)>,
    runs: HashMap<String, Vec<Run>>,
}

/// Adds those to a list that aren't in it, each from its own page. Returns what the broker
/// doesn't know at all: a list may be behind, so only that means that something is gone. Of
/// one that can't be read nothing is known, and that is no reason to forget the others.
fn complete(
    client: &Client,
    account: i64,
    wanted: &[Remote],
    key: &str,
    all: &mut Vec<Value>,
) -> Vec<Remote> {
    let mut gone = Vec::new();
    for remote in wanted {
        if has(all, key, remote.id()) {
            continue;
        }
        match client.read(&remote.page(account)) {
            Ok(details) => all.push(details),
            Err(failure) if remote.is_missing(&failure) => gone.push(remote.clone()),
            Err(_) => {}
        }
    }
    gone
}

fn read_strategies(
    client: &Client,
    account: i64,
    wanted: &[Remote],
    known: &[String],
) -> Result<Strategies, Failure> {
    const ID: &str = "strategyId";
    let call = Call::get(Group::StrategyHistory, "/api/v1/strategies").of(account);
    let (mut all, is_whole) = read_pages(client, &call.with("status", "OPEN"), "strategies")?;
    let mut trees = Vec::new();
    for strategy in &all {
        let Some(id) = strategy.text(ID) else {
            continue;
        };
        if trees.len() < TREES && !known.iter().any(|k| k == id) {
            let page = Remote::Strategy(id.into()).page(account);
            trees.extend(client.read(&page).map(|v| (id.to_owned(), v)));
        }
    }
    let gone = complete(client, account, wanted, ID, &mut all);
    let mut runs = HashMap::new();
    for remote in wanted.iter().filter(|r| !gone.contains(r)) {
        if let Ok(result) = client.read(&remote.runs(account)) {
            runs.insert(remote.id().to_owned(), read_runs(&result));
        }
    }
    Ok(Strategies {
        all,
        is_whole,
        gone,
        trees,
        runs,
    })
}

impl Core {
    // --- After a start --------------------------------------------------------

    /// Brings the rules in line with the journal: the app may have ended between the two, or
    /// the file of the rules may be lost.
    pub(super) fn mend_rules(&mut self) {
        let entries = self.journal.entries().iter();
        for entry in entries.filter(|e| !e.is_over) {
            let What::Rule(id, draft) = &entry.what else {
                continue;
            };
            let remote = entry.id().map(|id| Remote::of(draft.trigger, id.into()));
            if let Some(kept) = self.kept.iter_mut().find(|k| k.rule.id == *id) {
                if kept.key == entry.key {
                    kept.remote = kept.remote.take().or(remote);
                    kept.is_unwanted |= entry.is_unwanted;
                }
                continue;
            }
            self.kept.push(Kept {
                rule: Rule {
                    id: id.clone(),
                    mode: TradeMode::Live,
                    draft: draft.clone(),
                    state: RuleState::Watching,
                    is_registered: false,
                    created: entry.at,
                    history: Vec::new(),
                },
                account: entry.account,
                key: entry.key.clone(),
                remote,
                trace: None,
                worth: entry.counted,
                held: None,
                guard: None,
                blocked: None,
                since: None,
                is_unchecked: false,
                idle: None,
                is_leaving: false,
                is_asked: false,
                is_ordering: false,
                is_unwanted: entry.is_unwanted,
                noted: None,
                is_stuck: false,
            });
        }
        // One whose registration is known to have failed.
        let journal = &self.journal;
        let is_open = |k: &Kept| journal.get(&k.key).is_some_and(|e| !e.is_over);
        self.kept
            .retain(|k| k.rule.state != RuleState::Watching || k.remote.is_some() || is_open(k));
        // Those of older versions don't say what a profit is taken for.
        for kept in &mut self.kept {
            if kept.remote.is_none() && !is_open(kept) {
                kept.rule.draft.add_profit_limit();
            }
        }
        self.tell_open_ended();
        self.stale.rules = true;
    }

    /// Older versions have registered purchases at the market price without a limit. The user hears
    /// once which ones may cost more than the limits allow.
    fn tell_open_ended(&mut self) {
        const WHY: Phrase = phrase(
            "시장가로 등록되어 있어 한도보다 많은 금액으로 살 수 있습니다. 멈췄다가 \
                           다시 켜면 상한이 있는 지정가로 바뀝니다.",
            "Registered as a market order, so it may buy for more than the limits. Pause \
             it and turn it on again to make it a limit order with a highest price.",
        );
        let (now, mut names) = (self.now(), Vec::new());
        let open = self.kept.iter_mut().filter(|k| k.is_open());
        for kept in open.filter(|k| !k.rule.draft.trigger.is_daily()) {
            let was_told = kept.rule.history.iter().any(|e| is_said(&e.text, WHY));
            if is_open_ended(&kept.rule.draft) && !was_told {
                note(&mut kept.rule, now, WHY);
                names.push(title(&kept.rule.draft));
            }
        }
        if !names.is_empty() {
            self.keep_rules();
            self.problem(
                tr!("규칙 확인", "Check the rule"),
                &format!("{}: {WHY}", names.join(", ")),
            );
        }
    }

    pub(super) fn keep_rules(&mut self) {
        self.stale.rules = true;
        self.save(RULES, &self.kept);
    }

    pub(super) fn kept_rule(&mut self, id: &str) -> Option<&mut Kept> {
        self.kept.iter_mut().find(|k| k.rule.id == id)
    }

    /// Of real rules, also of those that were made elsewhere.
    pub(super) fn kept_symbols(&self) -> impl Iterator<Item = &Symbol> {
        let kept = self.kept.iter().map(|k| &k.rule);
        let kept = kept.filter(|r| r.state == RuleState::Watching && !self.is_sample);
        let others = self.registry.conditionals.iter();
        let others = others.chain(&self.registry.strategies);
        let others = others.filter_map(|l| l.draft.as_ref());
        kept.map(|r| &r.draft).chain(others).map(|d| &d.symbol)
    }

    /// What rules at the broker may order today without asking this app, apart from the one with
    /// this id.
    pub(super) fn reserved(&self, except: Option<&str>) -> Usage {
        let open = self.kept.iter().filter(|k| k.is_open());
        let open = open.filter(|k| Some(k.rule.id.as_str()) != except);
        open.fold(Usage::default(), |sum, kept| Usage {
            amount: sum.amount + kept.worth,
            orders: sum.orders + 1,
        })
    }

    /// Those of this account for a stock that wait for their signal. None of them orders any more
    /// once the number of shares has changed.
    fn daily_rules(&self, symbol: &Symbol) -> impl Iterator<Item = &Kept> {
        let mine = self.kept.iter();
        let mine = mine.filter(|k| Some(k.account) == self.account);
        mine.filter(move |k| {
            let draft = &k.rule.draft;
            k.rule.state == RuleState::Watching
                && draft.trigger.is_daily()
                && draft.symbol == *symbol
        })
    }

    /// Lower limits only hold for what is still to come. What the broker has already goes on, so
    /// the user is told which rules don't fit.
    pub(super) fn compare_rules(&self) {
        let limits = &self.settings.limits;
        let open = self.kept.iter().filter(|k| k.is_open());
        let too_large = open.filter_map(|kept| {
            let draft = &kept.rule.draft;
            let won = match draft.side {
                Side::Buy => kept.worth,
                // It isn't kept free for a sale.
                Side::Sell => {
                    let price = self.market.quotes.get(&draft.symbol).map(|q| q.price);
                    let rate = self.rate_for(draft.symbol.country().currency());
                    worth(draft, price)?.saturating_mul(rate).ceil()
                }
            };
            let (name, won_text) = (self.name_of(kept), wire::money(won, Currency::Krw));
            (won > limits.per_order)
                .then(|| trf!("{name}(약 {won_text})", "{name} (about {won_text})"))
        });
        let too_large: Vec<String> = too_large.collect();
        let all = self.reserved(None);
        let mut text = String::new();
        if !too_large.is_empty() {
            text += &trf!(
                " {}은 1회 한도보다 많이 주문할 수 있습니다.",
                " {} can order for more than the limit per order.",
                too_large.join(", ")
            );
        }
        if all.amount > limits.per_day {
            text += &trf!(
                " 켜 둔 규칙이 모두 주문하면 약 {}으로 하루 매수 한도를 넘습니다.",
                " If all active rules order, that is about {}, which is over the \
                     daily buying limit.",
                wire::money(all.amount, Currency::Krw)
            );
        }
        if all.orders > limits.orders_per_day {
            let count = all.orders;
            text += &trf!(
                " 켜 둔 규칙 {count}개가 모두 주문하면 하루 주문 횟수를 넘습니다.",
                " If all {count} active rules order, that is more than the number of orders per day."
            );
        }
        if !text.is_empty() {
            let text = trf!(
                "{} 새 한도에 맞추려면 멈춘 뒤 다시 켜 주세요.",
                "{} To fit the new limits, pause them and turn them on again.",
                text.trim()
            );
            self.problem(
                tr!(
                    "켜 둔 규칙에는 새 한도가 적용되지 않음",
                    "The new limits don't apply to active rules"
                ),
                &text,
            );
        }
    }

    pub(super) fn forget_registry(&mut self) {
        self.registry = Registry::default();
    }

    // --- What the user does ---------------------------------------------------

    /// Says what a rule comes to and what speaks against it. Nothing is made or sent.
    pub(super) fn check_rule(&mut self, draft: RuleDraft) {
        let mode = self.mode;
        if self.is_sample {
            return self.show_rule_ticket(draft, mode, None);
        }
        let purpose = match mode {
            TradeMode::Paper => Purpose::Paper,
            TradeMode::Live => Purpose::Rule,
        };
        let symbol = draft.symbol.clone();
        self.look(&symbol, purpose, move |core, look| {
            core.show_rule_ticket(draft, mode, look);
        });
    }

    fn show_rule_ticket(&mut self, draft: RuleDraft, mode: TradeMode, look: Option<Look>) {
        let trouble = match &look {
            Some(look) => look.trouble.clone(),
            None => (!self.is_sample).then(|| self.no_connection()),
        };
        let price = self.market.quotes.get(&draft.symbol).map(|q| q.price);
        let (mut notes, mut shown, mut sent) = (Vec::new(), None, draft.clone());
        let why = trouble.or_else(|| match (mode, &look) {
            (TradeMode::Live, Some(look)) => match self.terms(&draft, look, None, None) {
                Ok(terms) => {
                    let (held, cap) = (terms.held, terms.cap);
                    let others = self.daily_rules(&draft.symbol).count();
                    notes = live_warnings(&draft, held, cap, others);
                    notes.extend(out_of_range(&terms.draft, price, look.range));
                    notes.extend(excess(&draft, terms.won, terms.most));
                    sent = terms.draft;
                    let draft = draft.clone();
                    shown = Some(Shown { draft, held, cap });
                    None
                }
                Err(why) => Some(why),
            },
            (TradeMode::Live, None) => Some(self.no_connection()),
            (TradeMode::Paper, _) => {
                let held = self.ledger().held(&draft.symbol);
                self.bad_start(&draft, Some(held), false)
            }
        });
        self.registry.shown = shown;
        let (amount, profit_amount) = sent.amounts(price);
        let notices = match &look {
            Some(look) => look.notices.as_deref(),
            None => Some(&[][..]),
        };
        self.tell(Event::RuleTicket(Box::new(RuleTicket {
            mode,
            price: sent.price,
            currency: draft.symbol.country().currency(),
            amount,
            profit_amount,
            warnings: noticed(notices)
                .into_iter()
                .chain(warnings(&sent))
                .chain(notes)
                .collect(),
            blocks: why.into_iter().collect(),
            draft,
        })));
    }

    pub(super) fn create_rule(&mut self, draft: RuleDraft) {
        self.start_rule(draft, self.mode, None);
    }

    /// `old` is the id of a rule that is started again.
    fn start_rule(&mut self, draft: RuleDraft, mode: TradeMode, old: Option<String>) {
        if self.is_sample {
            return match mode {
                TradeMode::Paper => self.start_on_paper(draft, old),
                TradeMode::Live => self.problem(&NOT_MADE, &self.no_connection()),
            };
        }
        let era = self.desk.era();
        let purpose = match mode {
            TradeMode::Paper => Purpose::Paper,
            TradeMode::Live => Purpose::Rule,
        };
        let symbol = draft.symbol.clone();
        self.look(&symbol, purpose, move |core, look| {
            if mode == TradeMode::Live && core.desk.era() != era {
                let why = tr!(
                    "그사이 거래 모드나 계좌, 연결이 바뀌었습니다. 다시 시도해 주세요.",
                    "The trading mode, account or connection has changed meanwhile. Try \
                     again."
                );
                return core.problem(&NOT_MADE, why);
            }
            let trouble = match &look {
                Some(look) => look.trouble.clone(),
                None => Some(core.no_connection()),
            };
            match (trouble, look, mode) {
                (None, Some(look), TradeMode::Live) => core.register(draft, &look, old),
                (None, Some(_), TradeMode::Paper) => core.start_on_paper(draft, old),
                (why, ..) => core.problem(&NOT_MADE, &why.unwrap_or_default()),
            }
        });
    }

    /// Why a rule can't start now.
    fn bad_start(&self, draft: &RuleDraft, held: Option<Decimal>, is_live: bool) -> Option<String> {
        let market = &self.market;
        let Some(listing) = market.listings.get(&draft.symbol) else {
            return Some(
                tr!(
                    "종목 정보를 확인하지 못했습니다. 잠시 후 다시 시도해 주세요.",
                    "Couldn't check the stock. Try again in a moment."
                )
                .into(),
            );
        };
        if listing.is_delisted || listing.is_halted {
            return Some(
                tr!(
                    "거래가 정지되었거나 상장폐지된 종목입니다.",
                    "Trading in this stock is halted, or it is delisted."
                )
                .into(),
            );
        }
        let Some(quote) = market.quotes.get(&draft.symbol) else {
            return Some(
                tr!(
                    "현재가를 확인하지 못했습니다. 잠시 후 다시 시도해 주세요.",
                    "Couldn't check the current price. Try again in a moment."
                )
                .into(),
            );
        };
        let scale = market.scale(&draft.symbol)?;
        let today = trading_date(draft.symbol.country(), self.now());
        if let Some(why) = bad_rule(draft, scale, today, Some(quote.price), is_live) {
            return Some(why);
        }
        match held {
            None => Some(
                tr!(
                    "보유 수량을 확인하지 못했습니다. 잠시 후 다시 시도해 주세요.",
                    "Couldn't check the number of shares you hold. Try again in a moment."
                )
                .into(),
            ),
            Some(held) if draft.side == Side::Sell && draft.quantity > held => Some(trf!(
                "보유 수량 {}보다 많이 팔 수 없습니다.",
                "You can't sell more than the {} you hold.",
                wire::shares(held)
            )),
            _ => None,
        }
    }

    fn start_on_paper(&mut self, draft: RuleDraft, old: Option<String>) {
        let held = self.ledger().held(&draft.symbol);
        if let Some(why) = self.bad_start(&draft, Some(held), false) {
            return self.problem(&NOT_MADE, &why);
        }
        let now = self.now();
        let (ledger, _, stale) = self.paper_parts();
        let text = format!("{}: {}", title(&draft), action(&draft));
        match old {
            Some(id) => {
                let rule = ledger.rules.iter_mut().find(|r| r.id == id);
                // Started by another request or deleted meanwhile.
                let Some(rule) = rule.filter(|r| r.state != RuleState::Watching) else {
                    return;
                };
                rule.state = RuleState::Watching;
                note(rule, now, tr!("다시 시작했습니다.", "Started again."));
            }
            None => {
                let mut rule = Rule {
                    id: ledger.next_id('r'),
                    mode: TradeMode::Paper,
                    draft,
                    state: RuleState::Watching,
                    is_registered: false,
                    created: now,
                    history: Vec::new(),
                };
                note(&mut rule, now, tr!("시작했습니다.", "Started."));
                ledger.rules.insert(0, rule);
            }
        }
        stale.rules = true;
        stale.ledger = true;
        let text = trf!(
            "{text}. 이 규칙은 앱이 켜져 있는 동안에만 작동합니다.",
            "{text}. This rule only works while the app is running."
        );
        self.done(tr!("모의 규칙 시작", "Paper rule started"), &text);
    }

    pub(super) fn switch_rule(&mut self, id: &str, is_on: bool) {
        let now = self.now();
        let (ledger, _, stale) = self.paper_parts();
        if let Some(rule) = ledger.rules.iter_mut().find(|r| r.id == id) {
            let draft = rule.draft.clone();
            match (rule.state, is_on) {
                (RuleState::Watching, false) => {
                    rule.state = RuleState::Paused;
                    note(rule, now, tr!("멈췄습니다.", "Paused."));
                    stale.rules = true;
                    stale.ledger = true;
                }
                (RuleState::Paused | RuleState::Failed, true) => {
                    self.start_rule(draft, TradeMode::Paper, Some(id.into()));
                }
                (RuleState::Done | RuleState::Expired, true) => {
                    self.problem(
                        &NOT_CHANGED,
                        tr!(
                            "이미 끝난 규칙입니다. 새로 만들어 주세요.",
                            "This rule is already over. Create a new one."
                        ),
                    );
                }
                _ => {}
            }
            return;
        }
        let mode = self.mode;
        let Some(kept) = self.kept_rule(id) else {
            let why = tr!(
                "이 앱에서 만들지 않은 규칙은 삭제만 할 수 있습니다. 멈추거나 바꾸려면 \
                       토스증권 앱을 이용해 주세요.",
                "Rules that weren't created in this app can only be deleted. Use the \
                 Toss Securities app to pause or change them."
            );
            return self.problem(&NOT_CHANGED, why);
        };
        let (draft, account) = (kept.rule.draft.clone(), kept.account);
        if is_on && self.is_elsewhere(account) {
            let why = tr!(
                "다른 계좌의 규칙입니다. 그 계좌로 바꾼 뒤 다시 켜 주세요.",
                "This rule belongs to another account. Switch to that account, then turn \
                 it on again."
            );
            return self.problem(&NOT_CHANGED, why);
        }
        let Some(kept) = self.kept_rule(id) else {
            return;
        };
        match (kept.rule.state, is_on) {
            (_, true) if kept.trace.is_some() => self.problem(&NOT_CHANGED, &UNCLEAR),
            (_, true) if kept.is_leaving => self.problem(&NOT_CHANGED, &LEAVING),
            // It is being stopped already.
            (_, false) if kept.is_leaving => {}
            (RuleState::Watching, false) if kept.remote.is_none() => {
                let why = tr!(
                    "등록되었는지 아직 확인하지 못한 규칙입니다. 확인되면 멈출 수 있습니다.",
                    "It isn't known yet whether this rule was registered. It can be \
                     paused once that is known."
                );
                self.problem(&NOT_CHANGED, why);
            }
            (RuleState::Watching, false) => self.pause_rule(id),
            (RuleState::Paused | RuleState::Failed, true) if mode == TradeMode::Live => {
                self.start_rule(draft, TradeMode::Live, Some(id.into()));
            }
            (RuleState::Paused | RuleState::Failed, true) => {
                let why = tr!(
                    "실거래 규칙은 실거래 모드에서만 다시 켤 수 있습니다.",
                    "Live rules can only be turned on again in live mode."
                );
                self.problem(&NOT_CHANGED, why);
            }
            (RuleState::Done | RuleState::Expired, true) => {
                self.problem(
                    &NOT_CHANGED,
                    tr!(
                        "이미 끝난 규칙입니다. 새로 만들어 주세요.",
                        "This rule is already over. Create a new one."
                    ),
                );
            }
            _ => {}
        }
    }

    /// The broker can't pause one on request, so it is deleted there and kept here.
    fn pause_rule(&mut self, id: &str) {
        let Some(client) = self.connected_client() else {
            return self.problem(&NOT_CHANGED, &self.no_connection());
        };
        let key = id.to_owned();
        self.take_rule_back(client, id, move |core, left| match left {
            Left::Gone => core.let_go(
                &key,
                tr!(
                    "토스증권에서 등록을 해제해 멈췄습니다.",
                    "Paused and removed from Toss Securities."
                ),
            ),
            left => core.tell_left(&key, &NOT_CHANGED, &left),
        });
    }

    pub(super) fn delete_rule(&mut self, id: &str) {
        let (ledger, _, stale) = self.paper_parts();
        if ledger.rules.iter().any(|r| r.id == id) {
            ledger.rules.retain(|r| r.id != id);
            ledger.looked.remove(id);
            stale.rules = true;
            stale.ledger = true;
            return;
        }
        let Some(kept) = self.kept_rule(id) else {
            return self.delete_foreign(id);
        };
        if kept.trace.is_some() {
            return self.problem(&NOT_DELETED, &UNCLEAR);
        }
        if kept.is_leaving {
            return self.problem(&NOT_DELETED, &LEAVING);
        }
        if kept.remote.is_some() {
            let Some(client) = self.connected_client() else {
                return self.problem(&NOT_DELETED, &self.no_connection());
            };
            let key = id.to_owned();
            return self.take_rule_back(client, id, move |core, left| match left {
                Left::Gone => core.drop_rule(&key),
                // What it has ordered has to stay in sight.
                left => core.tell_left(&key, &NOT_DELETED, &left),
            });
        }
        if kept.rule.state == RuleState::Watching {
            let why = tr!(
                "등록되었는지 아직 확인하지 못한 규칙입니다. 확인되면 삭제할 수 있습니다.",
                "It isn't known yet whether this rule was registered. It can be deleted \
                 once that is known."
            );
            return self.problem(&NOT_DELETED, why);
        }
        self.drop_rule(id);
    }

    fn delete_foreign(&mut self, id: &str) {
        let all = self.registry.conditionals.iter();
        let all = all.chain(&self.registry.strategies);
        let remote = all.map(|l| &l.remote).find(|r| foreign_id(r) == id);
        let (Some(remote), Some(account)) = (remote.cloned(), self.account) else {
            return self.problem(
                &NOT_DELETED,
                tr!("없는 규칙입니다.", "There is no such rule."),
            );
        };
        let Some(client) = self.connected_client() else {
            return self.problem(&NOT_DELETED, &self.no_connection());
        };
        let call = remote.deletion(account);
        let job = move |client: &Client| undo(client, &call, || false).into();
        self.undo(client, job, move |core, parting| {
            if let Undone::Over(failure) | Undone::Failed(failure) = parting.undone {
                core.problem(&NOT_DELETED, &failure.text());
            } else {
                core.registry.conditionals.retain(|l| l.remote != remote);
                core.registry.strategies.retain(|l| l.remote != remote);
                core.stale.rules = true;
            }
            core.hurry(&[Task::Conditionals, Task::Strategies]);
        });
    }

    fn drop_rule(&mut self, id: &str) {
        let now = self.now();
        if let Some(kept) = self.kept.iter().find(|k| k.rule.id == id) {
            self.journal.change(&kept.key, now, |e| e.is_over = true);
        }
        self.kept.retain(|k| k.rule.id != id);
        self.keep_rules();
    }

    /// Nothing of it is at the broker any more.
    pub(super) fn end_rule(&mut self, id: &str, state: RuleState, why: &str) {
        let now = self.now();
        if let Some(kept) = self.kept_rule(id) {
            kept.rule.state = state;
            // If that took only seconds, it doesn't need a line of its own.
            let history = &mut kept.rule.history;
            let is_brief = !kept.rule.draft.trigger.is_daily();
            if is_brief && history.first().is_some_and(|e| is_said(&e.text, TRACING)) {
                history.remove(0);
            }
            note(&mut kept.rule, now, why);
        }
        self.forget_rule(id);
    }

    /// The same for one that was taken back. If it has ordered before, that stays its state.
    pub(super) fn let_go(&mut self, id: &str, why: &str) {
        let waiting = self.kept_rule(id).filter(|k| k.is_waiting());
        match waiting {
            Some(_) => self.end_rule(id, RuleState::Paused, why),
            None => self.forget_rule(id),
        }
    }

    fn forget_rule(&mut self, id: &str) {
        let now = self.now();
        let Some(kept) = self.kept_rule(id) else {
            return;
        };
        kept.forget_remote();
        let key = kept.key.clone();
        self.journal.change(&key, now, |e| e.is_over = true);
        self.keep_rules();
    }

    // --- Registering ----------------------------------------------------------

    /// What a rule at the broker is made with, or why it isn't made. `highest` is the price up to
    /// which the user has agreed that it buys, and `old` the id of a rule that it replaces.
    fn terms(
        &self,
        draft: &RuleDraft,
        look: &Look,
        highest: Option<Decimal>,
        old: Option<&str>,
    ) -> Result<Terms, String> {
        let (Some(client), Some(account)) = (self.connected_client(), self.account) else {
            return Err(self.no_connection());
        };
        let now = self.now();
        if self.journal.has_gap(now) {
            return Err(tr!(
                "주문 기록이 손상되어 오늘은 한도를 확인할 수 없습니다.",
                "The order record is damaged, so the limits can't be checked today."
            )
            .into());
        }
        let is_same = |what: &What| match what {
            What::Rule(_, other) => other.symbol == draft.symbol,
            What::Order(_) => false,
        };
        let mut lost = self.journal.entries().iter();
        if lost.any(|e| e.fate == Fate::Unknown && is_same(&e.what)) {
            let why = tr!(
                "이 종목에 등록 여부를 확인하지 못한 규칙이 있습니다. 확인된 뒤에 다시 시도해 \
                       주세요.",
                "It is unknown whether a rule for this stock was registered. Try again \
                 once that is known."
            );
            return Err(why.into());
        }
        let has_trace = |k: &Kept| k.trace.is_some() && k.rule.draft.symbol == draft.symbol;
        if self.kept.iter().any(has_trace) {
            let why = tr!(
                "이 종목에 주문했는지 확인하지 못한 규칙이 있습니다. 확인된 뒤에 다시 시도해 \
                       주세요.",
                "It is unknown whether a rule for this stock has ordered. Try again once \
                 that is known."
            );
            return Err(why.into());
        }
        if look.listing.is_none() || look.price.is_none() {
            return Err(tr!(
                "종목 정보를 확인하지 못했습니다. 잠시 후 다시 시도해 주세요.",
                "Couldn't check the stock. Try again in a moment."
            )
            .into());
        }
        if let Some(why) = self.bad_start(draft, look.held, true) {
            return Err(why);
        }
        let price = self.market.quotes.get(&draft.symbol).map(|q| q.price);
        let rate = self.rate_of(draft.symbol.country().currency());
        let (Some(rate), Some(amount)) = (rate, worth(draft, price)) else {
            return Err(tr!(
                "현재 환율을 확인하지 못해 한도를 계산할 수 없습니다.",
                "Couldn't check the exchange rate, so the limits can't be calculated."
            )
            .into());
        };
        let won = amount.saturating_mul(rate).ceil();
        if won >= LARGE {
            return Err(tr!(
                "1억 원 이상을 거래하는 규칙은 만들 수 없습니다.",
                "Rules that trade ₩100 million or more can't be created."
            )
            .into());
        }
        let (usage, reserved) = (self.journal.usage(now), self.reserved(old));
        let limits = &self.settings.limits;
        let broken = over_limits(draft.side, won, usage, reserved, limits);
        if let Some(why) = broken.into_iter().next() {
            return Err(why);
        }
        // What the limits have left for a price that rises until the rule orders.
        let most = match draft.side {
            Side::Buy => limits.per_day - usage.amount - reserved.amount,
            Side::Sell => limits.per_order,
        };
        let most = most.min(limits.per_order).min(LARGE - Decimal::ONE);
        let scale = self.market.scale(&draft.symbol);
        let cap = price.zip(scale).and_then(|(price, scale)| {
            let most = most.checked_div(rate)?;
            let cap = cap(draft, price, most, scale, look.range.0)?;
            Some(highest.map_or(cap, |highest| highest.min(cap)))
        });
        let mut draft = draft.clone();
        if let (Some(cap), false) = (cap, draft.trigger.is_daily()) {
            // The broker takes no other condition for the order.
            draft.price = OrderPrice::Limit(cap);
        }
        let won = match cap.and_then(|cap| worth(&draft, Some(cap))) {
            Some(amount) => amount.saturating_mul(rate).ceil().min(most),
            None => won,
        };
        Ok(Terms {
            client,
            account,
            name: self.market.name(&draft.symbol),
            draft,
            held: look.held.unwrap_or_default(),
            cap,
            rate,
            won,
            most,
        })
    }

    fn register(&mut self, draft: RuleDraft, look: &Look, old: Option<String>) {
        if self.mode != TradeMode::Live {
            return self.problem(
                &NOT_MADE,
                tr!("실거래 모드가 아닙니다.", "The app isn't in live mode."),
            );
        }
        // Started by another request or deleted meanwhile. Two of it would order twice.
        if let Some(id) = &old
            && !self.kept_rule(id).is_some_and(|k| k.may_start())
        {
            return;
        }
        let is_daily = draft.trigger.is_daily();
        let shown = self.registry.shown.as_ref().filter(|s| s.draft == draft);
        let terms = self.terms(&draft, look, shown.and_then(|s| s.cap), old.as_deref());
        let terms = match (terms, shown) {
            (Ok(terms), Some(shown)) if is_daily && terms.held != shown.held => Err(trf!(
                "확인하는 사이에 보유 수량이 {}에서 {}로 바뀌었습니다. 다시 확인해 주세요.",
                "The number of shares you hold changed from {} to {} during the \
                     confirmation. Check it again.",
                wire::shares(shown.held),
                wire::shares(terms.held)
            )),
            (terms, _) => terms,
        };
        let terms = match terms {
            Ok(terms) => terms,
            Err(why) => return self.problem(&NOT_MADE, &why),
        };
        // One that the broker has paused is still there.
        let id = old.clone().unwrap_or_default();
        if self.kept_rule(&id).is_some_and(|k| k.remote.is_some()) {
            let era = self.desk.era();
            return self.take_rule_back(terms.client, &id.clone(), move |core, left| match left {
                // Above all, everything may have been stopped since.
                Left::Gone if core.desk.era() != era => {
                    let why = tr!(
                        "다시 등록하려고 해제했지만, 그사이 전체 중지를 눌렀거나 거래 모드, \
                               계좌, 연결이 바뀌어 등록하지 않았습니다.",
                        "Removed to register it again, but meanwhile everything was \
                         stopped or the trading mode, account or connection changed, so \
                         it wasn't registered."
                    );
                    let name = title(&draft);
                    core.end_rule(&id, RuleState::Paused, why);
                    core.problem(&NOT_CHANGED, &format!("{name}: {why}"));
                }
                Left::Gone => {
                    core.end_rule(
                        &id,
                        RuleState::Paused,
                        tr!(
                            "다시 등록하려고 해제했습니다.",
                            "Removed to register it again."
                        ),
                    );
                    core.start_rule(draft, TradeMode::Live, old);
                }
                left => core.tell_left(&id, &NOT_CHANGED, &left),
            });
        }
        let (now, key, draft) = (self.now(), new_key(), terms.draft);
        let id = old.unwrap_or_else(|| format!("l-{}", &key[3..19]));
        let worth = match draft.side {
            Side::Buy => terms.won,
            Side::Sell => Decimal::ZERO,
        };
        let entry = Entry {
            key: key.clone(),
            account: terms.account,
            at: now,
            what: What::Rule(id.clone(), draft.clone()),
            name: terms.name,
            rule: Some(draft.name.trim().into()),
            rate: terms.rate,
            counted: worth,
            fate: Fate::Sending,
            is_over: false,
            is_unwanted: false,
            given_up: None,
            note: None,
        };
        if let Err(why) = self.journal.add(entry) {
            return self.problem(&NOT_MADE, &why);
        }
        if self.kept_rule(&id).is_none() {
            self.kept.push(Kept {
                rule: Rule {
                    id: id.clone(),
                    mode: TradeMode::Live,
                    draft: draft.clone(),
                    state: RuleState::Watching,
                    is_registered: false,
                    created: now,
                    history: Vec::new(),
                },
                account: terms.account,
                key: String::new(),
                remote: None,
                trace: None,
                worth,
                held: None,
                guard: None,
                blocked: None,
                since: None,
                is_unchecked: false,
                idle: None,
                is_leaving: false,
                is_asked: false,
                is_ordering: false,
                is_unwanted: false,
                noted: None,
                is_stuck: false,
            });
        }
        let guard = Guard::new(terms.held, terms.cap);
        if let Some(kept) = self.kept_rule(&id) {
            kept.rule.state = RuleState::Watching;
            kept.rule.draft = draft.clone();
            kept.key = key.clone();
            kept.worth = worth;
            kept.held = Some(terms.held);
            kept.guard = is_daily.then_some(guard);
            kept.blocked = None;
            kept.since = None;
            kept.idle = None;
            kept.is_asked = false;
            kept.is_unwanted = false;
        }
        self.keep_rules();
        let (call, field) = registration(&draft, &key, guard, false, terms.account);
        self.dispatch(terms.client, call, field, move |core, outcome| {
            core.rule_answered(&id, &key, outcome);
        });
    }

    fn rule_answered(&mut self, id: &str, key: &str, outcome: Outcome) {
        let now = self.now();
        let Some(kept) = self.kept_rule(id) else {
            return;
        };
        let (draft, is_unwanted) = (kept.rule.draft.clone(), kept.is_unwanted);
        match outcome {
            Outcome::Accepted(remote) => {
                self.rule_arrived(id, key, &remote);
                // Everything was stopped while it was on its way.
                if is_unwanted {
                    return self.delete_unwanted(id, None);
                }
                let mut text = trf!(
                    "{}: {}. 앱을 꺼도 토스증권에서 계속 작동합니다.",
                    "{}: {}. It goes on at Toss Securities even if the app is \
                         closed.",
                    title(&draft),
                    action(&draft)
                );
                let is_price = !draft.trigger.is_daily();
                if draft.symbol.country() == Country::Us
                    && is_price
                    && draft.price == OrderPrice::Market
                {
                    text += tr!(
                        " 정규장이 아닐 때 조건을 충족하면 시장가 주문이 거부될 수 있습니다.",
                        " If the condition is met outside the regular session, the market \
                         order may be refused."
                    );
                }
                text += &self.kept_rule(id).map(|k| k.checks()).unwrap_or_default();
                self.done(tr!("규칙 등록", "Rule registered"), &text);
            }
            Outcome::Refused(failure) | Outcome::Unsent(failure) => {
                self.rule_failed(id, key, &failure.text());
            }
            Outcome::Unknown => {
                self.journal.change(key, now, |e| {
                    e.fate = Fate::Unknown;
                    e.given_up.get_or_insert(now);
                });
                if let Some(kept) = self.kept_rule(id) {
                    note(
                        &mut kept.rule,
                        now,
                        tr!(
                            "등록되었는지 확인하고 있습니다.",
                            "Checking whether it was registered."
                        ),
                    );
                }
                self.keep_rules();
                let then = match is_unwanted {
                    true => tr!(
                        "확인되면 바로 해제합니다.",
                        "Once that is known, it is removed right away."
                    ),
                    false => tr!(
                        "확인되면 이 앱에도 표시합니다.",
                        "Once that is known, this app shows it as well."
                    ),
                };
                let text = trf!(
                    "{}: 응답이 오지 않아 등록되었는지 알 수 없습니다. 다시 만들지 말고 토스증권 \
                     앱에서 확인해 주세요. {then}",
                    "{}: there was no answer, so it is unknown whether the rule was \
                         registered. Don't create it again, and check the Toss \
                         Securities app. {then}",
                    title(&draft)
                );
                self.problem(
                    tr!("규칙 등록을 확인하지 못함", "Couldn't confirm the rule"),
                    &text,
                );
                let account = self.journal.get(key).map(|e| e.account);
                if let Some(account) = account {
                    self.hurry_for(account, &[Task::Conditionals, Task::Strategies]);
                }
            }
        }
    }

    fn rule_arrived(&mut self, id: &str, key: &str, remote: &str) {
        let now = self.now();
        let fate = Fate::Accepted(remote.into());
        self.journal.change(key, now, |e| e.fate = fate);
        if let Some(kept) = self.kept_rule(id) {
            let trigger = kept.rule.draft.trigger;
            kept.remote = Some(Remote::of(trigger, remote.into()));
            kept.since = Some(now);
            kept.is_unchecked = !trigger.is_daily();
            let text = trf!(
                "토스증권에 등록했습니다.{}",
                "Registered at Toss Securities.{}",
                kept.checks()
            );
            note(&mut kept.rule, now, text);
        }
        self.keep_rules();
        self.hurry(&[Task::Prices]);
    }

    /// The broker isn't told a direction. It waits until the price touches the one of the rule,
    /// so if the price has passed that on the way, it would wait for the way back. The first prices
    /// from after the registration tell.
    pub(super) fn check_sides(&mut self, asked: Time, prices: &[Price]) {
        if self.connected_client().is_none() {
            return;
        }
        let (mut passed, mut is_any) = (Vec::new(), false);
        let new = self.kept.iter_mut().filter(|k| k.is_unchecked);
        let new = new.filter(|k| k.since.is_none_or(|since| asked >= since));
        for kept in new {
            let draft = &kept.rule.draft;
            let Some(price) = prices.iter().find(|p| p.symbol == draft.symbol) else {
                continue;
            };
            kept.is_unchecked = false;
            is_any = true;
            let is_there = kept.rule.state == RuleState::Watching && !kept.is_leaving;
            let currency = draft.symbol.country().currency();
            if let (Some(why), true) = (met(draft.trigger, price.price, currency), is_there) {
                let why = trf!(
                    "등록하는 사이에 가격이 조건을 지나 해제했습니다 ({why}). 가격을 확인한 뒤 다시 \
                     켜거나 직접 주문해 주세요.",
                    "The price passed the condition during the registration, so the \
                         rule was removed ({why}). Check the price, then turn it on \
                         again or order yourself."
                );
                passed.push((kept.rule.id.clone(), why));
            }
        }
        if is_any {
            self.keep_rules();
        }
        for (id, why) in passed {
            self.give_up(&id, why);
        }
    }

    /// Takes a rule back that wouldn't do what the user expects any more, and says so.
    pub(super) fn give_up(&mut self, id: &str, why: String) {
        // Otherwise the next look at the lists finds the same.
        let Some(client) = self.connected_client() else {
            return;
        };
        let key = id.to_owned();
        self.take_rule_back(client, id, move |core, left| {
            let now = core.now();
            let found = core.kept.iter().find(|k| k.rule.id == key);
            let name = found.map_or_else(String::new, |k| core.name_of(k));
            let Some(kept) = core.kept_rule(&key) else {
                return;
            };
            let was_told = std::mem::replace(&mut kept.is_stuck, matches!(left, Left::Failed(_)));
            match left {
                Left::Gone => core.let_go(&key, &why),
                Left::Unclear | Left::Fresh => note(&mut kept.rule, now, why.clone()),
                // It has ordered in the meantime, and the user hears of that. Or it will be found
                // again once its run is over.
                Left::Ended | Left::Ordering => return,
                Left::Failed(_) if was_told => return,
                Left::Failed(failure) => {
                    let text = trf!(
                        "{name}: {} 이 규칙은 의도대로 작동하지 않을 수 있으니 토스증권 앱에서 \
                         취소해 주세요.",
                        "{name}: {} This rule may not work as intended, so cancel it \
                             in the Toss Securities app.",
                        failure.text()
                    );
                    return core.problem(
                        tr!("규칙을 해제하지 못함", "Couldn't remove the rule"),
                        &text,
                    );
                }
            }
            core.problem(tr!("규칙이 멈춤", "Rule paused"), &format!("{name}: {why}"));
            core.tell_left(&key, &NOT_CHANGED, &left);
        });
    }

    /// It surely isn't at the broker. A new rule goes, and one that was there before stays.
    fn rule_failed(&mut self, id: &str, key: &str, why: &str) {
        let now = self.now();
        let sent = self.journal.get(key).map(|e| e.at);
        self.journal.change(key, now, |e| {
            e.fate = Fate::Refused;
            e.is_over = true;
            e.note = Some(why.into());
        });
        let Some(kept) = self.kept.iter().find(|k| k.rule.id == id) else {
            return;
        };
        let text = format!("{}: {why}", self.name_of(kept));
        if sent == Some(kept.rule.created) {
            self.drop_rule(id);
        } else {
            self.end_rule(id, RuleState::Paused, why);
        }
        self.problem(
            tr!("규칙을 등록하지 못함", "Couldn't register the rule"),
            &text,
        );
    }

    // --- What the broker knows ------------------------------------------------

    /// What the lists should tell about.
    fn wanted(&self, account: i64, is_daily: bool) -> Vec<Remote> {
        let mine = self.kept.iter().filter(|k| k.account == account);
        let wanted = mine.filter(|k| match &k.remote {
            Some(Remote::Strategy(_)) => is_daily,
            // Once it is deleted nobody can read it.
            Some(Remote::Conditional(_)) => !is_daily && k.is_waiting() && k.trace.is_none(),
            None => false,
        });
        wanted.filter_map(|k| k.remote.clone()).collect()
    }

    pub(super) fn reading_of_conditionals(&self, account: i64) -> Reading {
        const ID: &str = "conditionalOrderId";
        let asked = self.now();
        let wanted = self.wanted(account, false);
        let is_lost = |k: &Kept| k.remote.is_none() && k.rule.state == RuleState::Watching;
        let mut mine = self.kept.iter().filter(|k| k.account == account);
        let has_lost = mine.any(is_lost);
        Box::new(move |client| {
            let list = |status| {
                let path = "/api/v1/conditional-orders";
                let call = Call::get(Group::ConditionalHistory, path).of(account);
                read_pages(client, &call.with("status", status), "conditionalOrders")
            };
            let (mut all, mut is_whole) = list("OPEN")?;
            if has_lost {
                let (closed, is_end) = list("CLOSED")?;
                is_whole &= is_end;
                // One that has ended in between is in both, and the later list is right.
                all.retain(|v| v.text(ID).is_none_or(|id| !has(&closed, ID, id)));
                all.extend(closed);
            }
            let gone = complete(client, account, &wanted, ID, &mut all);
            Ok(Box::new(move |core: &mut Self| {
                core.take_conditionals(account, asked, &all, is_whole, &gone);
            }))
        })
    }

    fn take_conditionals(
        &mut self,
        account: i64,
        asked: Time,
        all: &[Value],
        is_whole: bool,
        gone: &[Remote],
    ) {
        let quotes = &self.market.quotes;
        let price = |s: &Symbol| quotes.get(s).map(|q| q.price);
        let listed = all.iter().filter_map(|v| read_conditional(v, price));
        let listed: Vec<Listed> = listed.collect();
        self.follow_rules(account, asked, &listed, gone, is_whole, false);
        if listed.iter().any(|l| l.is_ordering && self.is_mine(l)) {
            let task = self.task_for(account, Task::Conditionals);
            self.hasten(task, self.setup.pace.second * SOON);
        }
        // What was made elsewhere is only shown for the account on screen.
        if !self.is_elsewhere(account) {
            self.registry.conditionals = self.foreign(listed);
            self.tell_odd();
        }
    }

    pub(super) fn reading_of_strategies(&self, account: i64) -> Reading {
        let asked = self.now();
        let wanted = self.wanted(account, true);
        let known: Vec<String> = self.registry.trees.keys().cloned().collect();
        Box::new(move |client| {
            let answer = read_strategies(client, account, &wanted, &known)?;
            Ok(Box::new(move |core: &mut Self| {
                core.take_strategies(account, asked, answer);
            }))
        })
    }

    fn take_strategies(&mut self, account: i64, asked: Time, answer: Strategies) {
        self.registry.trees.extend(answer.trees);
        let trees = &self.registry.trees;
        let listed = answer.all.iter().filter_map(|v| {
            let mut listed = read_strategy(v)?;
            let tree = v.text("strategyId").and_then(|id| trees.get(id));
            if let Some(whole) = tree.and_then(read_strategy) {
                listed.draft = listed.draft.or(whole.draft);
            }
            Some(listed)
        });
        let listed: Vec<Listed> = listed.collect();
        let (gone, is_whole) = (answer.gone, answer.is_whole);
        let is_working = self.follow_runs(account, asked, &listed, &gone, &answer.runs);
        self.follow_rules(account, asked, &listed, &gone, is_whole, true);
        self.follow_guards(account);
        if is_working {
            let task = self.task_for(account, Task::Strategies);
            self.hasten(task, self.setup.pace.second * SOON);
        }
        // Only its shares are known, and only what was made elsewhere there is shown.
        if !self.is_elsewhere(account) {
            self.follow_shares(account, asked);
            self.registry.strategies = self.foreign(listed);
            self.tell_odd();
        }
    }

    fn is_mine(&self, listed: &Listed) -> bool {
        let mut kept = self.kept.iter();
        kept.any(|k| k.remote.as_ref() == Some(&listed.remote))
    }

    /// Rules that wait at the broker and weren't made in this app.
    fn foreign(&self, listed: Vec<Listed>) -> Vec<Listed> {
        let is_open = |l: &Listed| matches!(l.state, RuleState::Watching | RuleState::Paused);
        let all = listed.into_iter();
        all.filter(|l| is_open(l) && !self.is_mine(l)).collect()
    }

    fn tell_odd(&mut self) {
        self.stale.rules = true;
        let all = self.registry.conditionals.iter();
        let all = all.chain(self.registry.strategies.iter().filter(|l| {
            // Whose rules haven't been asked for yet.
            let Remote::Strategy(id) = &l.remote else {
                return true;
            };
            self.registry.trees.contains_key(id)
        }));
        let odd = all.filter(|l| l.draft.is_none()).count();
        if odd > self.registry.odd {
            let said = match odd {
                1 => "1 conditional order or strategy".to_owned(),
                _ => format!("{odd} conditional orders or strategies"),
            };
            let text = trf!(
                "토스증권에 이 앱이 표시할 수 없는 조건주문이나 전략이 {odd}개 있습니다. \
                 토스증권 앱에서 확인해 주세요.",
                "Toss Securities has {said} that this app can't show. Check the Toss Securities app."
            );
            self.inform(
                tr!("표시하지 못하는 규칙", "Rules that can't be shown"),
                &text,
            );
        }
        self.registry.odd = odd;
    }

    /// Brings the rules of this app in line with a list of the broker. `gone` are those that it
    /// doesn't know any more.
    fn follow_rules(
        &mut self,
        account: i64,
        asked: Time,
        listed: &[Listed],
        gone: &[Remote],
        is_whole: bool,
        is_daily: bool,
    ) {
        let mine = self.kept.iter().filter(|k| {
            k.account == account && k.rule.draft.trigger.is_daily() == is_daily && !k.is_leaving
        });
        for kept in mine.cloned().collect::<Vec<_>>() {
            let id = kept.rule.id.as_str();
            let Some(remote) = &kept.remote else {
                if kept.rule.state == RuleState::Watching {
                    self.find_rule(&kept, asked, listed, is_whole);
                }
                continue;
            };
            // What it has ordered comes first.
            if !kept.is_waiting() || kept.trace.is_some() || kept.is_ordering && is_daily {
                continue;
            }
            if self.is_gone(&kept, asked, listed, gone) {
                self.end_gone(&kept);
            } else if let Some(found) = listed.iter().find(|l| l.remote == *remote) {
                self.take_state(&kept, found);
                if let Some(kept) = self.kept_rule(id) {
                    kept.is_ordering = found.is_ordering;
                    if !found.is_ordering && !is_daily {
                        kept.idle = Some(asked);
                    }
                }
            }
        }
    }

    /// Whether a rule isn't at the broker any more. One that was registered a moment ago may not be
    /// known everywhere yet.
    fn is_gone(&self, kept: &Kept, asked: Time, listed: &[Listed], gone: &[Remote]) -> bool {
        let Some(remote) = &kept.remote else {
            return false;
        };
        let grace = self.span(GRACE);
        match listed.iter().find(|l| l.remote == *remote) {
            Some(found) => found.is_deleted,
            None => gone.contains(remote) && kept.since.is_none_or(|s| asked - s > grace),
        }
    }

    /// It isn't at the broker any more. A conditional order may have ordered something since
    /// somebody has looked at it, which has to be known first.
    fn end_gone(&mut self, kept: &Kept) {
        let id = kept.rule.id.as_str();
        if kept.rule.draft.trigger.is_daily() {
            return self.tell_gone(kept);
        }
        self.start_trace(id, None, false);
        let key = id.to_owned();
        self.parted.insert(
            key.clone(),
            Box::new(move |core, left| {
                if let (Left::Gone, Some(kept)) = (left, core.kept_rule(&key).cloned()) {
                    core.tell_gone(&kept);
                }
            }),
        );
        self.hurry_for(kept.account, &[Task::Orders]);
    }

    /// It doesn't protect or buy anything any more.
    fn tell_gone(&mut self, kept: &Kept) {
        let name = self.name_of(kept);
        if kept.is_unwanted {
            // That is what the user wanted, and the answer about it was lost.
            self.end_rule(&kept.rule.id, RuleState::Paused, &STOPPED);
            let text = tr!(
                "전체 중지 때 해제하지 못한 규칙이 없어진 것을 확인했습니다.",
                "Confirmed that the rule that couldn't be removed when everything was \
                 stopped is gone."
            );
            return self.inform(tr!("규칙 해제", "Rule removed"), &format!("{name}: {text}"));
        }
        self.end_rule(&kept.rule.id, RuleState::Paused, &DELETED);
        self.problem(
            tr!("규칙이 멈춤", "Rule paused"),
            &format!("{name}: {DELETED}"),
        );
    }

    /// The same for one of which nobody knows what it has done until then.
    fn tell_lost(&self, kept: &Kept) {
        let name = self.name_of(kept);
        let text = trf!(
            "{name}: {DELETED} 직전에 주문했는지 확인하고 있습니다.",
            "{name}: {DELETED} Checking whether it ordered just before."
        );
        self.problem(tr!("규칙이 멈춤", "Rule paused"), &text);
    }

    pub(super) fn take_state(&mut self, kept: &Kept, found: &Listed) {
        let id = kept.rule.id.as_str();
        let now = self.now();
        match (found.state, kept.rule.state) {
            (RuleState::Done, _) => {
                self.end_rule(
                    id,
                    RuleState::Done,
                    tr!(
                        "조건을 충족해 주문을 보냈습니다.",
                        "The condition was met, and the order was sent."
                    ),
                );
                let draft = &kept.rule.draft;
                let price = match found.is_profit {
                    true => draft.profit_price(),
                    false => draft.price,
                };
                self.adopt_orders(kept, price, &found.orders);
                self.tell_ordered(kept, found.orders.len());
            }
            (RuleState::Failed, _) => {
                let why = tr!(
                    "조건주문이 끝났지만 만들어진 주문이 없습니다. 토스증권 앱에서 이유를 \
                           확인해 주세요.",
                    "The conditional order is over, but it made no order. Check the \
                     reason in the Toss Securities app."
                );
                self.end_rule(id, RuleState::Failed, why);
                let text = format!("{}: {why}", self.name_of(kept));
                self.problem(tr!("규칙 실행 실패", "Rule failed"), &text);
            }
            (RuleState::Expired, _) => {
                self.end_rule(
                    id,
                    RuleState::Expired,
                    tr!(
                        "조건을 충족하지 않고 기한이 지났습니다.",
                        "The end date passed without the condition being met."
                    ),
                );
            }
            (RuleState::Paused, RuleState::Watching) => {
                let why = tr!(
                    "토스증권에서 일시 정지되었습니다. Open API 주문 일시 정지나 토스증권 \
                           앱을 확인한 뒤 다시 켜 주세요.",
                    "Suspended at Toss Securities. Check the Toss Securities app and \
                     whether Open API orders are suspended, then turn it on again."
                );
                if let Some(kept) = self.kept_rule(id) {
                    kept.rule.state = RuleState::Paused;
                    note(&mut kept.rule, now, why);
                }
                self.keep_rules();
                let text = format!("{}: {why}", self.name_of(kept));
                self.problem(tr!("규칙이 멈춤", "Rule paused"), &text);
            }
            (RuleState::Watching, RuleState::Paused) => {
                if let Some(kept) = self.kept_rule(id) {
                    kept.rule.state = RuleState::Watching;
                    note(
                        &mut kept.rule,
                        now,
                        tr!(
                            "토스증권에서 다시 시작되었습니다.",
                            "Started again at Toss Securities."
                        ),
                    );
                }
                self.keep_rules();
            }
            _ => {}
        }
    }

    /// Takes over what the broker has ordered because of a rule.
    pub(super) fn adopt_orders(&mut self, kept: &Kept, price: OrderPrice, orders: &[String]) {
        let draft = &kept.rule.draft;
        let order = OrderDraft {
            symbol: draft.symbol.clone(),
            side: draft.side,
            price,
            size: OrderSize::Shares(draft.quantity),
        };
        let sent = self.journal.get(&kept.key).map(|e| e.rate);
        let rate = sent.unwrap_or_else(|| self.rate_for(draft.symbol.country().currency()));
        let terms = (rate, kept.worth);
        let name = draft.name.trim();
        for id in orders {
            let (account, draft) = (kept.account, order.clone());
            self.adopt(id, account, draft, name, terms, kept.is_unwanted);
        }
    }

    pub(super) fn tell_ordered(&self, kept: &Kept, count: usize) {
        let draft = &kept.rule.draft;
        let (name, action) = (self.name_of(kept), action(draft));
        let text = match count {
            0 | 1 => trf!(
                "{name}: {action} 주문을 보냈습니다.",
                "{name}: sent the order to {action}."
            ),
            _ => trf!(
                "{name}: {action} 주문을 {count}건 보냈습니다.",
                "{name}: sent {count} orders to {action}."
            ),
        };
        self.done(tr!("규칙 실행", "Rule ordered"), &text);
    }

    /// A strategy that has ordered goes on until it is deleted, and orders again if nobody has
    /// taken the first order. That one has to be known, too.
    pub(super) fn take_more(&mut self, kept: &Kept, runs: &[Run]) {
        let now = self.now();
        let days = busy_days(runs, now.date_naive()).into_iter();
        let orders = days.flat_map(|run| &run.orders);
        let new = orders.filter(|id| self.journal.of(id).is_none());
        let new: Vec<String> = new.cloned().collect();
        if new.is_empty() {
            return;
        }
        self.adopt_orders(kept, kept.rule.draft.price, &new);
        let text = tr!(
            "전략이 삭제되기 전에 다시 주문했습니다.",
            "It ordered again before the strategy was deleted."
        );
        if let Some(kept) = self.kept_rule(&kept.rule.id) {
            note(&mut kept.rule, now, text);
        }
        self.keep_rules();
        let text = trf!(
            "{}: {text} 주문 내역을 확인해 주세요.",
            "{}: {text} Check the order history.",
            self.name_of(kept)
        );
        self.problem(tr!("규칙 실행", "Rule ordered"), &text);
    }

    /// What strategies did. They would go on every day, but a rule of this app is for one
    /// order, so it is deleted after that. Whether there is more to come in a moment.
    fn follow_runs(
        &mut self,
        account: i64,
        asked: Time,
        listed: &[Listed],
        gone: &[Remote],
        runs: &HashMap<String, Vec<Run>>,
    ) -> bool {
        let mut is_any_working = false;
        let mine = self.kept.iter().filter(|k| k.account == account);
        for kept in mine.cloned().collect::<Vec<_>>() {
            let (Some(remote @ Remote::Strategy(_)), false) = (&kept.remote, kept.is_leaving)
            else {
                continue;
            };
            let id = kept.rule.id.as_str();
            if !kept.is_waiting() {
                // It has ordered, but couldn't be deleted then.
                if let Some(runs) = runs.get(remote.id()) {
                    self.take_more(&kept, runs);
                }
                self.retire(id);
                continue;
            }
            let is_gone = kept.trace.is_some() || self.is_gone(&kept, asked, listed, gone);
            let Some(runs) = runs.get(remote.id()) else {
                // If nobody can tell any more what it has done, only the orders can.
                let day = |at| Some(trading_date(kept.rule.draft.symbol.country(), at));
                let limit = self.span(ARRIVAL);
                match kept.trace {
                    Some(trace) if trace.day.is_none() && asked - trace.since > limit => {
                        self.start_trace(id, day(trace.since), false);
                    }
                    None if is_gone => {
                        self.start_trace(id, day(asked), false);
                        self.tell_lost(&kept);
                    }
                    _ => {}
                }
                continue;
            };
            let work = self.take_runs(&kept, runs, is_gone);
            is_any_working |= matches!(work, Work::Going);
            if let Some(kept) = self.kept_rule(id) {
                kept.is_ordering = matches!(work, Work::Going);
                if let Work::Nothing = work {
                    kept.idle = Some(asked);
                }
            }
            match work {
                Work::Nothing if kept.trace.is_some() => self.end_trace(&kept),
                Work::Nothing => self.note_trouble(id, runs),
                Work::Going => {}
                Work::Unnamed(day, is_sure) => {
                    self.start_trace(id, Some(day), is_sure);
                }
                Work::Over => self.retire(id),
            }
        }
        is_any_working
    }

    /// What the runs of a strategy say. If it is gone, nothing new comes, and what it has ordered
    /// may be missing.
    pub(super) fn take_runs(&mut self, kept: &Kept, runs: &[Run], is_gone: bool) -> Work {
        let now = self.now();
        let today = now.date_naive();
        let limit = self.span(ARRIVAL);
        let is_late = kept.trace.is_some_and(|t| now - t.since > limit);
        // Without its id the order would neither count for the limits nor be canceled when
        // everything stops. And without the strategy it might never be made.
        let latest = runs.iter().find(|r| r.is_triggered || r.is_ordering);
        if let Some(run) = latest.filter(|r| r.is_ordering && r.is_new(today)) {
            let is_empty = run.is_triggered && run.orders.is_empty();
            return match is_gone && (is_empty || is_late) {
                true => Work::Unnamed(run.date, run.is_triggered),
                false => Work::Going,
            };
        }
        let Some(last) = runs.iter().find(|r| r.is_triggered) else {
            return Work::Nothing;
        };
        let day = |run: &Run| wire::month_day(run.date);
        let mut days = busy_days(runs, today);
        if days.is_empty() {
            // The app was off for longer.
            days.extend(runs.iter().find(|r| r.has_ordered()));
        }
        let (state, notes) = if days.is_empty() {
            let why = last.trouble.as_deref();
            let why = why.unwrap_or(tr!(
                "토스증권 앱에서 주문 내역을 확인해 주세요.",
                "Check the order history in the Toss Securities app."
            ));
            let text = trf!(
                "{}에 조건을 충족했지만 주문하지 못했습니다: {why}",
                "The condition was met on {}, but it couldn't order: {why}",
                day(last)
            );
            (RuleState::Failed, vec![text])
        } else {
            let notes = days.iter().rev();
            let notes = notes.map(|r| {
                trf!(
                    "{}에 조건을 충족해 주문을 보냈습니다.",
                    "The condition was met on {}, and the order was sent.",
                    day(r)
                )
            });
            (RuleState::Done, notes.collect())
        };
        if let Some(kept) = self.kept_rule(&kept.rule.id) {
            kept.rule.state = state;
            kept.is_ordering = false;
            kept.is_stuck = false;
            for text in &notes {
                note(&mut kept.rule, now, text);
            }
        }
        match is_gone {
            true => self.forget_rule(&kept.rule.id),
            false => self.keep_rules(),
        }
        if state == RuleState::Failed {
            let text = format!("{}: {}", self.name_of(kept), notes.concat());
            self.problem(tr!("규칙 실행 실패", "Rule failed"), &text);
        } else {
            let orders: Vec<String> = days.iter().flat_map(|r| r.orders.clone()).collect();
            self.adopt_orders(kept, kept.rule.draft.price, &orders);
            self.tell_ordered(kept, orders.len());
        }
        Work::Over
    }

    /// Learns what the strategies check whose registration isn't known here. One that could
    /// order more than once is taken back.
    fn follow_guards(&mut self, account: i64) {
        let (mut wrong, mut is_new) = (Vec::new(), false);
        let trees = &self.registry.trees;
        let mine = self.kept.iter_mut().filter(|k| k.account == account);
        for kept in mine.filter(|k| k.guard.is_none() && !k.is_leaving && k.trace.is_none()) {
            let tree = match &kept.remote {
                Some(Remote::Strategy(id)) if kept.is_waiting() => trees.get(id),
                _ => None,
            };
            // It may not have been asked for yet.
            let Some(tree) = tree else { continue };
            kept.guard = read_guard(tree);
            match kept.guard {
                Some(_) => is_new = true,
                None => wrong.push(kept.rule.id.clone()),
            }
        }
        if is_new {
            self.keep_rules();
        }
        for id in wrong {
            let why = tr!(
                "토스증권에 등록된 조건으로는 여러 번 주문할 수 있어 해제했습니다. 다시 켜면 \
                       한 번만 주문하는 조건으로 등록합니다.",
                "The condition registered at Toss Securities could order several times, \
                 so the rule was removed. Turn it on again to register a condition that \
                 orders only once."
            );
            self.give_up(&id, why.into());
        }
    }

    /// A strategy only orders while the number of shares is what it was at the start. If
    /// something else has changed that, it would wait in vain and nobody would know.
    fn follow_shares(&mut self, account: i64, asked: Time) {
        let limit = self.span(SETTLED);
        let mut blocked = Vec::new();
        for kept in self.kept.iter_mut().filter(|k| k.account == account) {
            let since = kept.blocked.take();
            let is_waiting = kept.rule.state == RuleState::Watching
                && matches!(kept.remote, Some(Remote::Strategy(_)))
                && !kept.is_leaving
                && !kept.is_ordering;
            let now = self.real.shares(&kept.rule.draft.symbol);
            let (Some(guard), Some(now), true) = (kept.guard, now, is_waiting) else {
                continue;
            };
            let (before, is_same) = match kept.held {
                Some(before) => (before, now == before),
                // The strategy itself only knows of whole ones.
                None => (guard.shares, now.floor() == guard.shares),
            };
            if is_same {
                continue;
            }
            let since = since.unwrap_or(asked);
            kept.blocked = Some(since);
            if asked - since > limit {
                let why = trf!(
                    "이 종목의 보유 수량이 {}에서 {}로 바뀌어 더 이상 주문하지 않습니다. 다시 \
                     켜면 지금 수량에서 새로 시작합니다.",
                    "The number of shares you hold changed from {} to {}, so it \
                         doesn't order any more. Turn it on again to start anew from the \
                         current number.",
                    wire::shares(before),
                    wire::shares(now)
                );
                blocked.push((kept.rule.id.clone(), why));
            }
        }
        for (id, why) in blocked {
            self.give_up(&id, why);
        }
    }

    /// Deletes a strategy that has done its work. It would go on every day.
    fn retire(&mut self, id: &str) {
        let (Some(client), Some(kept)) = (self.connected_client(), self.kept_rule(id)) else {
            return;
        };
        let (key, was_told) = (id.to_owned(), kept.is_stuck);
        if kept.remote.is_none() {
            return;
        }
        self.remove_rule(client, id, move |core, left| {
            let found = core.kept.iter().find(|k| k.rule.id == key);
            let name = found.map_or_else(String::new, |k| core.name_of(k));
            let Some(kept) = core.kept_rule(&key) else {
                return;
            };
            match left {
                Left::Failed(failure) => {
                    // It is tried again with the next list.
                    kept.is_stuck = true;
                    if !was_told {
                        let text = trf!(
                            "{name}: 주문은 끝났지만 토스증권에서 전략을 삭제하지 못했습니다. {} \
                             다시 주문할 수 있으니 삭제될 때까지 계속 시도합니다.",
                            "{name}: the order is done, but the strategy couldn't be \
                                 deleted at Toss Securities. {} It could order again, so \
                                 the app keeps trying until it is deleted.",
                            failure.text()
                        );
                        core.problem(
                            tr!("규칙을 해제하지 못함", "Couldn't remove the rule"),
                            &text,
                        );
                    }
                }
                _ => {
                    kept.is_stuck = false;
                    core.forget_rule(&key);
                    if was_told {
                        let text = trf!(
                            "{name}: 주문을 마친 전략을 삭제했습니다.",
                            "{name}: the strategy was deleted after its order was done."
                        );
                        core.inform(tr!("규칙 해제", "Rule removed"), &text);
                    }
                }
            }
        });
    }

    /// Days on which a strategy couldn't be worked out.
    fn note_trouble(&mut self, id: &str, runs: &[Run]) {
        let now = self.now();
        let Some(kept) = self.kept_rule(id) else {
            return;
        };
        let last = kept.noted;
        let new = runs
            .iter()
            .filter(|r| last.is_none_or(|last| r.date > last));
        let mut new: Vec<&Run> = new.filter(|r| r.trouble.is_some()).collect();
        new.reverse();
        for run in &new {
            let why = run.trouble.as_deref().unwrap_or_default();
            let text = trf!(
                "{} 확인 실패: {why}",
                "Check on {} failed: {why}",
                wire::month_day(run.date)
            );
            note(&mut kept.rule, now, text);
            kept.noted = Some(run.date);
        }
        if !new.is_empty() {
            self.keep_rules();
        }
    }

    /// Looks for a rule whose registration got no answer.
    fn find_rule(&mut self, kept: &Kept, asked: Time, listed: &[Listed], is_whole: bool) {
        let entry = self.journal.get(&kept.key);
        // One that is still on its way isn't lost.
        let Some(entry) = entry.filter(|e| e.fate == Fate::Unknown).cloned() else {
            return;
        };
        let (id, draft) = (kept.rule.id.as_str(), &kept.rule.draft);
        let others: Vec<&Listed> = listed.iter().filter(|l| !self.is_mine(l)).collect();
        let same = others.iter().filter(|l| is_same(l, draft));
        let is_later = same.clone().any(|l| l.created > entry.at);
        let found = same.filter(|l| entry.can_be_from(l.created));
        let count = found.clone().count();
        // Whoever has made the same again elsewhere did so after this one.
        let first = found.min_by_key(|l| l.created);
        let near = others.iter().filter(|l| entry.can_be_from(l.created));
        let odd = near.clone().filter(|l| is_alike(l, draft));
        let odd = odd.min_by_key(|l| l.created);
        let is_near = |l: &&&Listed| l.draft.as_ref().is_none_or(|d| d.symbol == draft.symbol);
        let is_near = near.clone().any(|l| is_near(&l));
        let is_late = self.is_late(&entry, asked);
        if let Some(first) = first {
            self.rule_arrived(id, &entry.key, first.remote.id());
            let text = trf!(
                "{}: 등록된 것을 확인했습니다.",
                "{}: confirmed as registered.",
                self.name_of(kept)
            );
            self.tell_found(tr!("규칙", "rule"), &text, count);
        } else if let Some(odd) = odd {
            // The right one may still come, or it may only be that nobody has asked for the rules
            // of a strategy yet.
            let is_read = self.registry.trees.contains_key(odd.remote.id());
            if is_late || is_read && odd.draft.is_none() {
                self.take_odd(kept, &entry.key, odd);
            }
        } else if is_whole && is_late {
            let why = match (is_near, is_later) {
                (true, _) => {
                    tr!(
                        "토스증권에 내용이 같은 규칙이 없습니다. 비슷한 시각에 등록된 다른 규칙이 있으니, \
                     다시 만들기 전에 토스증권 앱에서 확인해 주세요.",
                        "Toss Securities has no rule with the same content. Another rule \
                         was registered around the same time, so check the Toss \
                         Securities app before you create it again."
                    )
                }
                (false, true) => {
                    tr!(
                        "토스증권에 등록되지 않은 것을 확인했습니다. 내용이 같은 규칙이 그 뒤에 다른 \
                     곳에서 등록되어 그대로 두었습니다.",
                        "Confirmed that it wasn't registered at Toss Securities. A rule \
                         with the same content was registered elsewhere later and was \
                         left alone."
                    )
                }
                (false, false) => tr!(
                    "토스증권에 등록되지 않은 것을 확인했습니다.",
                    "Confirmed that it wasn't registered at Toss Securities."
                ),
            };
            self.rule_failed(id, &entry.key, why);
        }
    }

    /// Takes over what is most likely this rule, as nobody else would stop it. It is shown as it is
    /// registered, and the user has to have a look at it.
    fn take_odd(&mut self, kept: &Kept, key: &str, odd: &Listed) {
        let (id, now) = (kept.rule.id.as_str(), self.now());
        let name = self.name_of(kept);
        let (what, why) = match &odd.draft {
            Some(_) => (
                tr!(
                    "종목과 방향, 수량, 등록 시각",
                    "stock, side, quantity and time of registration"
                ),
                tr!(
                    "나머지는 요청한 것과 달라 등록된 대로 표시하니",
                    "The rest differs from the request and is shown as registered."
                ),
            ),
            None => (
                tr!("이름과 등록 시각", "name and time of registration"),
                tr!("내용은 읽지 못했으니", "Its content couldn't be read."),
            ),
        };
        let kind = match odd.remote {
            Remote::Conditional(_) => tr!("조건주문", "conditional order"),
            Remote::Strategy(_) => tr!("전략", "strategy"),
        };
        let text = trf!(
            "{what}이 같은 {kind}이 토스증권에 있어 이 규칙으로 봅니다. {why} 토스증권 앱에서 확인해 \
             주세요.",
            "Toss Securities has a {kind} with the same {what}, so it is taken for \
                 this rule. {why} Check the Toss Securities app."
        );
        let mut draft = kept.rule.draft.clone();
        if let Some((_, until)) = odd.label {
            draft.until = until;
        }
        if let Some(other) = &odd.draft {
            let is_same = levels(other.trigger) == levels(draft.trigger);
            draft = RuleDraft {
                name: draft.name,
                trigger: if is_same {
                    draft.trigger
                } else {
                    other.trigger
                },
                ..other.clone()
            };
        }
        let price = self.market.quotes.get(&draft.symbol).map(|q| q.price);
        let rate = self.journal.get(key).map_or(Decimal::ZERO, |e| e.rate);
        let won = worth(&draft, price).map_or(Decimal::ZERO, |sum| sum.saturating_mul(rate).ceil());
        let what = What::Rule(id.into(), draft.clone());
        self.journal.change(key, now, |e| e.what = what);
        if let Some(kept) = self.kept_rule(id) {
            if draft.side == Side::Buy {
                kept.worth = kept.worth.max(won);
            }
            if odd.draft.is_some() {
                // What it checks is read from what is there, too.
                kept.guard = None;
            }
            kept.rule.draft = draft;
        }
        self.rule_arrived(id, key, odd.remote.id());
        if let Some(kept) = self.kept_rule(id) {
            note(&mut kept.rule, now, text.clone());
        }
        self.keep_rules();
        self.problem(
            tr!("규칙 확인", "Check the rule"),
            &format!("{name}: {text}"),
        );
    }

    // --- On paper -------------------------------------------------------------

    /// Whether an order of a rule would be taken at this moment.
    fn may_run(&self, draft: &RuleDraft, at: Time) -> bool {
        if self.is_sample {
            return true;
        }
        let country = draft.symbol.country();
        let Some(calendar) = self.market.calendar(country, at) else {
            return false;
        };
        match (country, draft.price) {
            (Country::Us, OrderPrice::Limit(_)) => calendar.part(at).is_some(),
            _ => calendar.is_regular(at),
        }
    }

    /// Rules about the price that the last trade of a stock has met.
    pub(super) fn run_price_rules(&mut self, symbol: &Symbol) {
        let Some(quote) = self.market.quotes.get(symbol) else {
            return;
        };
        let (price, at) = (quote.price, quote.at);
        let currency = symbol.country().currency();
        let rules = self.ledger().rules.iter();
        let rules = rules.filter(|r| r.state == RuleState::Watching && r.draft.symbol == *symbol);
        let due = rules.filter_map(|r| {
            let why = met(r.draft.trigger, price, currency)?;
            // A trade of the last session says nothing about this one.
            let may_run = at.is_some_and(|at| self.may_run(&r.draft, at));
            (may_run && self.may_run(&r.draft, self.now())).then(|| (r.id.clone(), why))
        });
        for (id, why) in due.collect::<Vec<_>>() {
            self.fire(&id, &why);
        }
    }

    /// Daily rules, once in the last part of a regular session, as the broker does it.
    pub(super) fn run_daily_rules(&mut self, now: Time) {
        let pause = self.setup.pace.second * 60;
        let ledger = self.ledger();
        let daily = ledger.rules.iter();
        let daily = daily.filter(|r| r.state == RuleState::Watching && r.draft.trigger.is_daily());
        let due = daily.filter_map(|r| {
            let country = r.draft.symbol.country();
            let day = match self.is_sample {
                true => now.date_naive(),
                false => self.market.calendar(country, now)?.daily_rules(now)?,
            };
            let is_new = ledger.looked.get(&r.id) != Some(&day);
            let tried = self.registry.tried.get(&r.id);
            let is_time = tried.is_none_or(|at| at.elapsed() > pause);
            (is_new && is_time).then(|| (r.id.clone(), r.draft.clone(), day))
        });
        for (id, draft, day) in due.collect::<Vec<_>>() {
            self.registry.tried.insert(id.clone(), Instant::now());
            if self.is_sample {
                let closes = self.market.closes_before(&draft.symbol, day);
                self.judge_daily(&id, day, closes);
                continue;
            }
            let (symbol, count) = (draft.symbol, needed(draft.trigger) + 1);
            self.work(
                move |client| read_candles(client, &symbol, Interval::Day, count),
                move |core, candles| {
                    let Ok(candles) = candles else { return };
                    let before = candles.iter().filter(|c| c.at.date_naive() < day);
                    core.judge_daily(&id, day, before.map(|c| c.close).collect());
                },
            );
        }
    }

    /// `closes` are those before this day. The price of now stands for the one of today.
    fn judge_daily(&mut self, id: &str, day: NaiveDate, mut closes: Vec<Decimal>) {
        let now = self.now();
        let rules = self.ledger().rules.iter();
        let rule = rules.filter(|r| r.state == RuleState::Watching);
        let Some(draft) = rule
            .into_iter()
            .find(|r| r.id == id)
            .map(|r| r.draft.clone())
        else {
            return;
        };
        let country = draft.symbol.country();
        let quote = self.market.quotes.get(&draft.symbol);
        let today = quote
            .filter(|q| self.is_sample || q.at.is_some_and(|at| trading_date(country, at) == day));
        // It is tried again in a while, as long as the session goes on.
        let Some(today) = today.map(|q| q.price) else {
            return;
        };
        closes.push(today);
        let seen = met_daily(draft.trigger, &closes);
        let (ledger, _, stale) = self.paper_parts();
        ledger.looked.insert(id.into(), day);
        stale.ledger = true;
        match seen {
            Some((true, why)) => self.fire(id, &why),
            other => {
                let text = other.map_or_else(
                    || {
                        tr!(
                            "지표를 계산할 일봉이 부족합니다.",
                            "There aren't enough daily prices for the indicator."
                        )
                        .into()
                    },
                    |(_, text)| trf!("조건 미충족: {text}", "Condition not met: {text}"),
                );
                let rules = ledger.rules.iter_mut();
                for rule in rules.filter(|r| r.id == id) {
                    note(rule, now, text.clone());
                }
                stale.rules = true;
            }
        }
    }

    /// Orders on paper what a rule says, and ends it.
    fn fire(&mut self, id: &str, why: &str) {
        let now = self.now();
        let (ledger, market, stale) = self.paper_parts();
        let rule = ledger.rules.iter().find(|r| r.id == id);
        let Some(draft) = rule.map(|r| r.draft.clone()) else {
            return;
        };
        let Some(offer) = market.offer(&draft.symbol) else {
            return;
        };
        let mut quantity = draft.quantity;
        if draft.trigger.is_daily() {
            // Strategies of the broker order what is possible if not all of it is.
            quantity = quantity.min(ledger.possible(&draft, &offer)).floor();
        }
        let other = match draft.side {
            Side::Buy => Side::Sell,
            Side::Sell => Side::Buy,
        };
        let (mut trouble, mut fill) = (None, None);
        if quantity <= Decimal::ZERO {
            trouble = Some(
                tr!(
                    "주문할 수 있는 돈이나 수량이 없습니다.",
                    "There is no cash or there are no shares to order with."
                )
                .to_owned(),
            );
        } else if draft.trigger.is_daily() && ledger.has_open(&draft.symbol, other) {
            // The broker refuses that to strategies, but not to conditional orders.
            trouble = Some(
                tr!(
                    "반대 방향의 미체결 주문이 있습니다.",
                    "There is an open order on the opposite side."
                )
                .to_owned(),
            );
        } else {
            let order = OrderDraft {
                symbol: draft.symbol.clone(),
                side: draft.side,
                price: order_price(&draft, offer.price),
                size: OrderSize::Shares(quantity),
            };
            let (name, rule) = (market.name(&draft.symbol), draft.name.trim());
            let (order, filled) = ledger.place(&order, &name, Some(rule), now, &offer);
            trouble = trouble.or(ledger.refusal(&order));
            fill = filled;
        }
        let order = trf!(
            "모의 {} {}",
            "Paper {} of {}",
            wire::side_word(draft.side),
            wire::shares(quantity)
        );
        let text = match &trouble {
            Some(trouble) => trf!(
                "{why}. 주문하지 못했습니다: {trouble}",
                "{why}. It couldn't order: {trouble}"
            ),
            None if fill.is_some() => trf!("{why}. {order} 체결", "{why}. {order} filled"),
            None => trf!("{why}. {order} 접수", "{why}. {order} accepted"),
        };
        for rule in ledger.rules.iter_mut().filter(|r| r.id == id) {
            rule.state = match trouble {
                Some(_) => RuleState::Failed,
                None => RuleState::Done,
            };
            note(rule, now, text.clone());
        }
        stale.rules = true;
        stale.orders = true;
        stale.paper = true;
        stale.ledger = true;
        let text = format!("{}: {text}", title(&draft));
        match trouble {
            Some(_) => self.problem(tr!("모의 규칙 실행 실패", "Paper rule failed"), &text),
            None => self.done(tr!("모의 규칙 실행", "Paper rule ordered"), &text),
        }
    }

    /// Rules on paper whose last day has passed.
    pub(super) fn end_rules(&mut self, now: Time) {
        let (ledger, _, stale) = self.paper_parts();
        for rule in &mut ledger.rules {
            let is_waiting = matches!(rule.state, RuleState::Watching | RuleState::Paused);
            let today = trading_date(rule.draft.symbol.country(), now);
            if is_waiting && is_over(&rule.draft, today) {
                rule.state = RuleState::Expired;
                note(
                    rule,
                    now,
                    tr!("기한이 지났습니다.", "The end date has passed."),
                );
                stale.rules = true;
                stale.ledger = true;
            }
        }
    }

    // --- What is shown --------------------------------------------------------

    /// Those on paper and the real ones together, newest first.
    pub(super) fn all_rules(&self) -> Vec<Rule> {
        let mut all = self.ledger().rules.clone();
        if !self.is_sample {
            let is_here = |k: &&Kept| !self.is_elsewhere(k.account);
            all.extend(self.kept.iter().filter(is_here).map(|k| Rule {
                is_registered: k.remote.is_some() && k.trace.is_none(),
                ..k.rule.clone()
            }));
            let others = self.registry.conditionals.iter();
            let others = others.chain(&self.registry.strategies);
            all.extend(others.filter_map(|l| {
                Some(Rule {
                    id: foreign_id(&l.remote),
                    mode: TradeMode::Live,
                    draft: l.draft.clone()?,
                    state: l.state,
                    is_registered: false,
                    created: l.created,
                    history: Vec::new(),
                })
            }));
        }
        all.sort_by_key(|r| std::cmp::Reverse(r.created));
        all
    }
}

/// What the screen calls a rule that wasn't made in this app.
fn foreign_id(remote: &Remote) -> String {
    match remote {
        Remote::Conditional(id) => format!("c-{id}"),
        Remote::Strategy(id) => format!("s-{id}"),
    }
}
