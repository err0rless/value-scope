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
    Country, Currency, Event, Interval, OrderDraft, OrderPrice, OrderSize, Rule, RuleDraft,
    RuleEntry, RuleState, RuleTicket, Side, Symbol, Time, TradeMode, Trigger,
};

use super::look::{Look, Purpose};
use super::market::{or_none, read_candles};
use super::trade::{Shared, new_key, whole};
use super::{Core, RULES, Task, Undone};
use crate::auto::{
    Guard, Listed, Remote, Run, action, bad_rule, cap, is_over, live_warnings, met, met_daily,
    needed, order_price, read_conditional, read_guard, read_runs, read_strategy, registration,
    warnings, worth,
};
use crate::check::{noticed, over_limits};
use crate::client::{Call, Client, encoded};
use crate::deliver::Outcome;
use crate::failure::Failure;
use crate::hours::trading_date;
use crate::journal::{Entry, Fate, Usage, What};
use crate::limiter::Group;
use crate::paper::Ledger;
use crate::wire::{self, Fields};

const NOT_MADE: &str = "규칙을 만들지 않음";
const NOT_CHANGED: &str = "규칙을 바꾸지 않음";
const NOT_DELETED: &str = "규칙을 삭제하지 못함";
/// What a rule did, newest first. Older entries go.
const HISTORY: usize = 30;
/// Above this the broker wants the user to agree to the amount, and rules have no second
/// step in which they could.
const LARGE: Decimal = dec!(100_000_000);
/// Seconds until a new registration has to be in the list.
const GRACE: u32 = 10;
/// Seconds between two looks at a strategy that is making its order.
const SOON: u32 = 3;
/// Seconds after which a change of the shares surely wasn't the order of the rule itself, as
/// that would be in the list by then.
const SETTLED: u32 = 120;
const PAGES: usize = 10;
/// Strategies whose rules are asked for in one go.
const TREES: usize = 10;

/// A real rule of this app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub rule: Rule,
    account: i64,
    /// Under which it was registered the last time.
    key: String,
    /// `None` if it isn't registered, or if nobody knows whether it is.
    remote: Option<Remote>,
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
    /// Since when it has to be in the list of the broker.
    #[serde(skip)]
    since: Option<Time>,
    /// It is being deleted at the broker.
    #[serde(skip)]
    is_leaving: bool,
    /// The broker is making its order.
    #[serde(skip)]
    is_ordering: bool,
    /// Everything was stopped, but it couldn't be deleted or may have ordered before.
    #[serde(default)]
    is_unwanted: bool,
    /// The last day whose trouble is in the history.
    #[serde(default)]
    noted: Option<NaiveDate>,
}

impl Kept {
    /// What keeps a daily rule from its order, as a sentence after another one.
    fn checks(&self) -> String {
        let (Some(held), Some(guard)) = (self.held, self.guard) else {
            return String::new();
        };
        let currency = self.rule.draft.symbol.country().currency();
        let held = wire::grouped(held);
        match guard.cap.map(|cap| wire::money(cap, currency)) {
            Some(cap) => format!(
                " 보유 수량이 {held}주에서 바뀌거나 현재가가 {cap}보다 높으면 주문하지 않습니다."
            ),
            None => format!(" 보유 수량이 {held}주에서 바뀌면 주문하지 않습니다."),
        }
    }

    /// It isn't at the broker any more, so only what this app knows of it counts.
    fn forget_remote(&mut self) {
        self.remote = None;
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

/// What a confirmation has named of a daily rule.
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
    /// Shares in the account now.
    held: Decimal,
    /// The highest price at which it buys, if it doesn't have a limit anyway.
    cap: Option<Decimal>,
    rate: Decimal,
    /// What its order comes to at most.
    won: Decimal,
}

fn note(rule: &mut Rule, at: Time, text: impl Into<String>) {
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

fn title(draft: &RuleDraft) -> String {
    format!("'{}'", draft.name.trim())
}

/// Whether a rule in the list can be this one. Its own id isn't in there, and neither is the
/// direction in which the price has to move.
fn is_it(listed: &Listed, entry: &Entry, draft: &RuleDraft) -> bool {
    let Some(other) = &listed.draft else {
        return false;
    };
    let early = entry.at - chrono::Duration::minutes(1);
    let late = entry.at + chrono::Duration::minutes(10);
    let is_named = !draft.trigger.is_daily() || other.name == draft.name.trim();
    (early..=late).contains(&listed.created)
        && is_named
        && (&other.symbol, other.side) == (&draft.symbol, draft.side)
        && (other.quantity, other.price) == (draft.quantity, draft.price)
        && other.profit_price() == draft.profit_price()
        && other.until == draft.until
        && levels(other.trigger) == levels(draft.trigger)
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

fn has(all: &[Value], key: &str, id: &str) -> bool {
    all.iter().any(|v| v.text(key) == Some(id))
}

/// What is asked about strategies.
struct Strategies {
    all: Vec<Value>,
    is_whole: bool,
    /// The details of some of them, by their id.
    trees: Vec<(String, Value)>,
    runs: HashMap<String, Vec<Run>>,
}

fn read_strategies(
    client: &Client,
    account: i64,
    wanted: &[String],
    known: &[String],
) -> Result<Strategies, Failure> {
    const ID: &str = "strategyId";
    let get = |path: &str| {
        let path = format!("/api/v1/strategies{path}");
        Call::get(Group::StrategyHistory, path).of(account)
    };
    let (mut all, is_whole) = read_pages(client, &get("").with("status", "OPEN"), "strategies")?;
    let mut trees = Vec::new();
    for strategy in &all {
        let Some(id) = strategy.text(ID) else {
            continue;
        };
        if trees.len() < TREES && !known.iter().any(|k| k == id) {
            let details = or_none(client.read(&get(&format!("/{}", encoded(id)))))?;
            trees.extend(details.map(|v| (id.to_owned(), v)));
        }
    }
    let mut runs = HashMap::new();
    for id in wanted {
        let path = format!("/{}", encoded(id));
        // The list of those that are over can be long, as deleted ones stay in it.
        if !has(&all, ID, id) {
            match client.read(&get(&path)) {
                Ok(details) => all.push(details),
                Err(failure) if failure.is("strategy-not-found") => continue,
                Err(failure) => return Err(failure),
            }
        }
        let call = get(&format!("{path}/runs")).with("limit", "100");
        if let Some(result) = or_none(client.read(&call))? {
            runs.insert(id.clone(), read_runs(&result));
        }
    }
    Ok(Strategies {
        all,
        is_whole,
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
                if kept.key == entry.key && kept.remote.is_none() {
                    kept.remote = remote;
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
                worth: entry.counted,
                held: None,
                guard: None,
                blocked: None,
                since: None,
                is_leaving: false,
                is_ordering: false,
                is_unwanted: entry.is_unwanted,
                noted: None,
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
        self.stale.rules = true;
    }

    fn keep_rules(&mut self) {
        self.stale.rules = true;
        self.save(RULES, &self.kept);
    }

    fn kept_rule(&mut self, id: &str) -> Option<&mut Kept> {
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

    /// What rules at the broker may order today without asking this app.
    pub(super) fn reserved(&self) -> Usage {
        let active = self.kept.iter();
        let active = active.filter(|k| k.rule.state == RuleState::Watching);
        active.fold(Usage::default(), |sum, kept| Usage {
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
        let active = self.kept.iter();
        let active = active.filter(|k| k.rule.state == RuleState::Watching);
        let too_large = active.filter_map(|kept| {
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
            let text = format!("{}(약 {})", title(draft), wire::money(won, Currency::Krw));
            (won > limits.per_order).then_some(text)
        });
        let too_large: Vec<String> = too_large.collect();
        let all = self.reserved();
        let mut text = String::new();
        if !too_large.is_empty() {
            text += &format!(
                " {}은 1회 한도보다 많이 주문할 수 있습니다.",
                too_large.join(", ")
            );
        }
        if all.amount > limits.per_day {
            text += &format!(
                " 켜 둔 규칙이 모두 주문하면 약 {}으로 하루 매수 한도를 넘습니다.",
                wire::money(all.amount, Currency::Krw)
            );
        }
        if all.orders > limits.orders_per_day {
            text += &format!(
                " 켜 둔 규칙 {}개가 모두 주문하면 하루 주문 횟수를 넘습니다.",
                all.orders
            );
        }
        if !text.is_empty() {
            let text = format!("{} 새 한도에 맞추려면 멈춘 뒤 다시 켜 주세요.", text.trim());
            self.problem("켜 둔 규칙에는 새 한도가 적용되지 않음", &text);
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
        let (mut notes, mut shown) = (Vec::new(), None);
        let why = trouble.or_else(|| match (mode, &look) {
            (TradeMode::Live, Some(look)) => match self.terms(&draft, look, None) {
                Ok(Terms { held, cap, .. }) => {
                    let others = self.daily_rules(&draft.symbol).count();
                    notes = live_warnings(&draft, held, cap, others);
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
        self.registry.shown = shown.filter(|s| s.draft.trigger.is_daily());
        let price = self.market.quotes.get(&draft.symbol).map(|q| q.price);
        let (amount, profit_amount) = draft.amounts(price);
        let notices = match &look {
            Some(look) => look.notices.as_deref(),
            None => Some(&[][..]),
        };
        self.tell(Event::RuleTicket(Box::new(RuleTicket {
            mode,
            currency: draft.symbol.country().currency(),
            amount,
            profit_amount,
            warnings: noticed(notices)
                .into_iter()
                .chain(warnings(&draft))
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
                TradeMode::Live => self.problem(NOT_MADE, &self.no_connection()),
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
                let why = "그사이 거래 모드나 계좌, 연결이 바뀌었습니다. 다시 시도해 주세요.";
                return core.problem(NOT_MADE, why);
            }
            let trouble = match &look {
                Some(look) => look.trouble.clone(),
                None => Some(core.no_connection()),
            };
            match (trouble, look, mode) {
                (None, Some(look), TradeMode::Live) => core.register(draft, &look, old),
                (None, Some(_), TradeMode::Paper) => core.start_on_paper(draft, old),
                (why, ..) => core.problem(NOT_MADE, &why.unwrap_or_default()),
            }
        });
    }

    /// Why a rule can't start now.
    fn bad_start(&self, draft: &RuleDraft, held: Option<Decimal>, is_live: bool) -> Option<String> {
        let market = &self.market;
        let Some(listing) = market.listings.get(&draft.symbol) else {
            return Some("종목 정보를 확인하지 못했습니다. 잠시 후 다시 시도해 주세요.".into());
        };
        if listing.is_delisted || listing.is_halted {
            return Some("거래가 정지되었거나 상장폐지된 종목입니다.".into());
        }
        let Some(quote) = market.quotes.get(&draft.symbol) else {
            return Some("현재가를 확인하지 못했습니다. 잠시 후 다시 시도해 주세요.".into());
        };
        let scale = market.scale(&draft.symbol)?;
        let today = trading_date(draft.symbol.country(), self.now());
        if let Some(why) = bad_rule(draft, scale, today, Some(quote.price), is_live) {
            return Some(why);
        }
        match held {
            None => Some("보유 수량을 확인하지 못했습니다. 잠시 후 다시 시도해 주세요.".into()),
            Some(held) if draft.side == Side::Sell && draft.quantity > held => Some(format!(
                "보유 수량 {}주보다 많이 팔 수 없습니다.",
                wire::grouped(held)
            )),
            _ => None,
        }
    }

    fn start_on_paper(&mut self, draft: RuleDraft, old: Option<String>) {
        let held = self.ledger().held(&draft.symbol);
        if let Some(why) = self.bad_start(&draft, Some(held), false) {
            return self.problem(NOT_MADE, &why);
        }
        let now = self.now();
        let (ledger, _, stale) = self.paper_parts();
        let text = format!("{}: {}", title(&draft), action(&draft));
        match old {
            Some(id) => {
                let rules = ledger.rules.iter_mut();
                for rule in rules.filter(|r| r.id == id) {
                    rule.state = RuleState::Watching;
                    note(rule, now, "다시 시작했습니다.");
                }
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
                note(&mut rule, now, "시작했습니다.");
                ledger.rules.insert(0, rule);
            }
        }
        stale.rules = true;
        stale.ledger = true;
        let text = format!("{text}. 이 규칙은 앱이 켜져 있는 동안에만 작동합니다.");
        self.done("모의 규칙 시작", &text);
    }

    pub(super) fn switch_rule(&mut self, id: &str, is_on: bool) {
        let now = self.now();
        let (ledger, _, stale) = self.paper_parts();
        if let Some(rule) = ledger.rules.iter_mut().find(|r| r.id == id) {
            let draft = rule.draft.clone();
            match (rule.state, is_on) {
                (RuleState::Watching, false) => {
                    rule.state = RuleState::Paused;
                    note(rule, now, "멈췄습니다.");
                    stale.rules = true;
                    stale.ledger = true;
                }
                (RuleState::Paused | RuleState::Failed, true) => {
                    self.start_rule(draft, TradeMode::Paper, Some(id.into()));
                }
                (RuleState::Done | RuleState::Expired, true) => {
                    self.problem(NOT_CHANGED, "이미 끝난 규칙입니다. 새로 만들어 주세요.");
                }
                _ => {}
            }
            return;
        }
        let mode = self.mode;
        let Some(kept) = self.kept_rule(id) else {
            let why = "이 앱에서 만들지 않은 규칙은 삭제만 할 수 있습니다. 멈추거나 바꾸려면 \
                       토스증권 앱을 이용해 주세요.";
            return self.problem(NOT_CHANGED, why);
        };
        let draft = kept.rule.draft.clone();
        match (kept.rule.state, is_on) {
            (RuleState::Watching, false) if kept.remote.is_none() => {
                let why = "등록되었는지 아직 확인하지 못한 규칙입니다. 확인되면 멈출 수 있습니다.";
                self.problem(NOT_CHANGED, why);
            }
            (RuleState::Watching, false) => self.pause_rule(id),
            (RuleState::Paused | RuleState::Failed, true) if mode == TradeMode::Live => {
                self.start_rule(draft, TradeMode::Live, Some(id.into()));
            }
            (RuleState::Paused | RuleState::Failed, true) => {
                let why = "실거래 규칙은 실거래 모드에서만 다시 켤 수 있습니다.";
                self.problem(NOT_CHANGED, why);
            }
            (RuleState::Done | RuleState::Expired, true) => {
                self.problem(NOT_CHANGED, "이미 끝난 규칙입니다. 새로 만들어 주세요.");
            }
            _ => {}
        }
    }

    /// The broker can't pause one on request, so it is deleted there and kept here.
    fn pause_rule(&mut self, id: &str) {
        let key = id.to_owned();
        self.withdraw(id, move |core, undone| match undone {
            Undone::Done => {
                let why = "토스증권에서 등록을 해제해 멈췄습니다.";
                core.end_rule(&key, RuleState::Paused, why);
            }
            // The next list says what has happened to it.
            Undone::Over(_) => core.inform(
                "규칙 확인 중",
                "이미 실행되었거나 토스증권에서 삭제된 규칙입니다. 결과를 확인하고 있습니다.",
            ),
            Undone::Failed(failure) => core.problem(NOT_CHANGED, &failure.text()),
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
        if let Some(kept) = self.kept_rule(id) {
            let is_active = matches!(kept.rule.state, RuleState::Watching | RuleState::Paused);
            if is_active && kept.remote.is_some() {
                let key = id.to_owned();
                return self.withdraw(id, move |core, undone| match undone {
                    Undone::Done => core.drop_rule(&key),
                    Undone::Over(failure) => {
                        // If it has just sent its order, it has to stay in sight.
                        core.inform("규칙 확인 중", &failure.text());
                    }
                    Undone::Failed(failure) => core.problem(NOT_DELETED, &failure.text()),
                });
            }
            if kept.rule.state == RuleState::Watching {
                let why =
                    "등록되었는지 아직 확인하지 못한 규칙입니다. 확인되면 삭제할 수 있습니다.";
                return self.problem(NOT_DELETED, why);
            }
            return self.drop_rule(id);
        }
        self.delete_foreign(id);
    }

    fn delete_foreign(&mut self, id: &str) {
        let all = self.registry.conditionals.iter();
        let all = all.chain(&self.registry.strategies);
        let remote = all.map(|l| &l.remote).find(|r| foreign_id(r) == id);
        let (Some(remote), Some(account)) = (remote.cloned(), self.account) else {
            return self.problem(NOT_DELETED, "없는 규칙입니다.");
        };
        let Some(client) = self.connected_client() else {
            return self.problem(NOT_DELETED, &self.no_connection());
        };
        self.undo(client, remote.deletion(account), move |core, undone| {
            if let Undone::Over(failure) | Undone::Failed(failure) = undone {
                core.problem(NOT_DELETED, &failure.text());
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
    fn end_rule(&mut self, id: &str, state: RuleState, why: &str) {
        let now = self.now();
        let Some(kept) = self.kept_rule(id) else {
            return;
        };
        kept.rule.state = state;
        kept.forget_remote();
        kept.is_unwanted = false;
        note(&mut kept.rule, now, why);
        let key = kept.key.clone();
        self.journal.change(&key, now, |e| e.is_over = true);
        self.keep_rules();
    }

    /// Deletes a rule at the broker.
    fn withdraw(&mut self, id: &str, then: impl FnOnce(&mut Self, Undone) + Send + 'static) {
        let client = self.connected_client();
        let why = self.no_connection();
        let Some(kept) = self.kept_rule(id) else {
            return;
        };
        let (Some(client), Some(remote)) = (client, &kept.remote) else {
            return self.problem(NOT_CHANGED, &why);
        };
        let call = remote.deletion(kept.account);
        kept.is_leaving = true;
        let id = id.to_owned();
        self.undo(client, call, move |core, undone| {
            if let Some(kept) = core.kept_rule(&id) {
                kept.is_leaving = false;
            }
            then(core, undone);
            core.stale.rules = true;
            core.hurry(&[Task::Conditionals, Task::Strategies, Task::Orders]);
        });
    }

    // --- Registering ----------------------------------------------------------

    /// What a rule at the broker is made with, or why it isn't made. `highest` is the price up to
    /// which the user has agreed that it buys.
    fn terms(
        &self,
        draft: &RuleDraft,
        look: &Look,
        highest: Option<Decimal>,
    ) -> Result<Terms, String> {
        let (Some(client), Some(account)) = (self.connected_client(), self.account) else {
            return Err(self.no_connection());
        };
        let now = self.now();
        if self.journal.has_gap(now) {
            return Err("주문 기록이 손상되어 오늘은 한도를 확인할 수 없습니다.".into());
        }
        let is_same = |what: &What| match what {
            What::Rule(_, other) => other.symbol == draft.symbol,
            What::Order(_) => false,
        };
        let mut lost = self.journal.entries().iter();
        if lost.any(|e| e.fate == Fate::Unknown && is_same(&e.what)) {
            let why = "이 종목에 등록 여부를 확인하지 못한 규칙이 있습니다. 확인된 뒤에 다시 시도해 \
                       주세요.";
            return Err(why.into());
        }
        if look.listing.is_none() || look.price.is_none() {
            return Err("종목 정보를 확인하지 못했습니다. 잠시 후 다시 시도해 주세요.".into());
        }
        if let Some(why) = self.bad_start(draft, look.held, true) {
            return Err(why);
        }
        let price = self.market.quotes.get(&draft.symbol).map(|q| q.price);
        let rate = self.rate_of(draft.symbol.country().currency());
        let (Some(rate), Some(amount)) = (rate, worth(draft, price)) else {
            return Err("현재 환율을 확인하지 못해 한도를 계산할 수 없습니다.".into());
        };
        let won = amount.saturating_mul(rate).ceil();
        if won >= LARGE {
            return Err("1억 원 이상을 거래하는 규칙은 만들 수 없습니다.".into());
        }
        let (usage, reserved) = (self.journal.usage(now), self.reserved());
        let limits = &self.settings.limits;
        let broken = over_limits(draft.side, won, usage, reserved, limits);
        if let Some(why) = broken.into_iter().next() {
            return Err(why);
        }
        // What the limits have left for a price that rises until the rule orders.
        let most = limits.per_day - usage.amount - reserved.amount;
        let most = most.min(limits.per_order).min(LARGE - Decimal::ONE);
        let scale = self.market.scale(&draft.symbol);
        let cap = price.zip(scale).and_then(|(price, scale)| {
            let most = most.checked_div(rate)?;
            let cap = cap(draft, price, most, scale)?;
            Some(highest.map_or(cap, |highest| highest.min(cap)))
        });
        let won = match cap.and_then(|cap| worth(draft, Some(cap))) {
            Some(amount) => amount.saturating_mul(rate).ceil().min(most),
            None => won,
        };
        Ok(Terms {
            client,
            account,
            name: self.market.name(&draft.symbol),
            held: look.held.unwrap_or_default(),
            cap,
            rate,
            won,
        })
    }

    fn register(&mut self, draft: RuleDraft, look: &Look, old: Option<String>) {
        if self.mode != TradeMode::Live {
            return self.problem(NOT_MADE, "실거래 모드가 아닙니다.");
        }
        let shown = self.registry.shown.as_ref().filter(|s| s.draft == draft);
        let terms = self.terms(&draft, look, shown.and_then(|s| s.cap));
        let terms = match (terms, shown) {
            (Ok(terms), Some(shown)) if terms.held != shown.held => Err(format!(
                "확인하는 사이에 보유 수량이 {}주에서 {}주로 바뀌었습니다. 다시 확인해 주세요.",
                wire::grouped(shown.held),
                wire::grouped(terms.held)
            )),
            (terms, _) => terms,
        };
        let terms = match terms {
            Ok(terms) => terms,
            Err(why) => return self.problem(NOT_MADE, &why),
        };
        // One that the broker has paused is still there. Two of it would order twice.
        let id = old.clone().unwrap_or_default();
        if self.kept_rule(&id).is_some_and(|k| k.remote.is_some()) {
            return self.withdraw(&id.clone(), move |core, undone| match undone {
                Undone::Done => {
                    core.end_rule(&id, RuleState::Paused, "다시 등록하려고 해제했습니다.");
                    core.start_rule(draft, TradeMode::Live, old);
                }
                Undone::Over(failure) | Undone::Failed(failure) => {
                    core.problem(NOT_CHANGED, &failure.text());
                }
            });
        }
        let (now, key) = (self.now(), new_key());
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
            note: None,
        };
        if let Err(why) = self.journal.add(entry) {
            return self.problem(NOT_MADE, &why);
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
                worth,
                held: None,
                guard: None,
                blocked: None,
                since: None,
                is_leaving: false,
                is_ordering: false,
                is_unwanted: false,
                noted: None,
            });
        }
        let guard = Guard::new(terms.held, terms.cap);
        if let Some(kept) = self.kept_rule(&id) {
            kept.rule.state = RuleState::Watching;
            kept.key = key.clone();
            kept.worth = worth;
            kept.held = Some(terms.held);
            kept.guard = draft.trigger.is_daily().then_some(guard);
            kept.blocked = None;
            kept.since = None;
            kept.is_unwanted = false;
        }
        self.keep_rules();
        let (call, field) = registration(&draft, &key, guard, false, terms.account);
        self.dispatch(terms.client, call, field, move |core, outcome, stopped| {
            core.rule_answered(&id, &key, outcome, stopped);
        });
    }

    fn rule_answered(&mut self, id: &str, key: &str, outcome: Outcome, is_stopped: bool) {
        let now = self.now();
        let Some(draft) = self.kept_rule(id).map(|k| k.rule.draft.clone()) else {
            return;
        };
        match outcome {
            Outcome::Accepted(remote) => {
                self.rule_arrived(id, key, &remote);
                if is_stopped {
                    return self.pause_rule(id);
                }
                let mut text = format!(
                    "{}: {}. 앱을 꺼도 토스증권에서 계속 작동합니다.",
                    title(&draft),
                    action(&draft)
                );
                let is_price = !draft.trigger.is_daily();
                if draft.symbol.country() == Country::Us
                    && is_price
                    && draft.price == OrderPrice::Market
                {
                    text += " 정규장이 아닐 때 조건을 충족하면 시장가 주문이 거부될 수 있습니다.";
                }
                text += &self.kept_rule(id).map(|k| k.checks()).unwrap_or_default();
                self.done("규칙 등록", &text);
            }
            Outcome::Refused(failure) | Outcome::Unsent(failure) => {
                self.rule_failed(id, key, &failure.text());
            }
            Outcome::Unknown => {
                self.doubts.insert(key.into(), now);
                self.journal.change(key, now, |e| {
                    e.fate = Fate::Unknown;
                    e.is_unwanted |= is_stopped;
                });
                if let Some(kept) = self.kept_rule(id) {
                    kept.is_unwanted |= is_stopped;
                    note(&mut kept.rule, now, "등록되었는지 확인하고 있습니다.");
                }
                self.keep_rules();
                let text = format!(
                    "{}: 응답이 오지 않아 등록되었는지 알 수 없습니다. 다시 만들지 말고 토스증권 \
                     앱에서 확인해 주세요. 확인되면 이 앱에도 표시합니다.",
                    title(&draft)
                );
                self.problem("규칙 등록을 확인하지 못함", &text);
                self.hurry(&[Task::Conditionals, Task::Strategies]);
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
            let text = format!("토스증권에 등록했습니다.{}", kept.checks());
            note(&mut kept.rule, now, text);
        }
        self.keep_rules();
        self.check_side(id);
    }

    /// The broker isn't told a direction. It waits until the price touches the one of the rule,
    /// so if the price has passed that on the way, it would wait for the way back.
    fn check_side(&mut self, id: &str) {
        let Some(kept) = self.kept_rule(id) else {
            return;
        };
        let (draft, key) = (kept.rule.draft.clone(), kept.key.clone());
        if draft.trigger.is_daily() {
            return;
        }
        let id = id.to_owned();
        let call = Call::get(Group::MarketData, "/api/v1/prices");
        let call = call.with("symbols", draft.symbol.as_str());
        self.work(
            move |client| client.read(&call).map(|v| wire::prices(&v)),
            move |core, prices| {
                let prices = prices.unwrap_or_default();
                let Some(price) = prices.iter().find(|p| p.symbol == draft.symbol) else {
                    return;
                };
                let currency = draft.symbol.country().currency();
                let is_same = |k: &&mut Kept| {
                    k.key == key && k.rule.state == RuleState::Watching && !k.is_leaving
                };
                if let Some(why) = met(draft.trigger, price.price, currency)
                    && core.kept_rule(&id).filter(is_same).is_some()
                {
                    let why = format!(
                        "등록하는 사이에 가격이 조건을 지나 해제했습니다 ({why}). 가격을 확인한 뒤 \
                         다시 켜거나 직접 주문해 주세요."
                    );
                    core.give_up(&id, why);
                }
            },
        );
    }

    /// Takes a rule back that wouldn't do what the user expects any more, and says so.
    fn give_up(&mut self, id: &str, why: String) {
        let key = id.to_owned();
        self.withdraw(id, move |core, undone| {
            let Some(kept) = core.kept_rule(&key) else {
                return;
            };
            let name = title(&kept.rule.draft);
            match undone {
                Undone::Done => {
                    core.end_rule(&key, RuleState::Paused, &why);
                    core.problem("규칙이 멈춤", &format!("{name}: {why}"));
                }
                // It has ordered in the meantime, and the next list says so.
                Undone::Over(_) => {}
                Undone::Failed(failure) => {
                    let text = format!(
                        "{name}: {} 이 규칙은 의도대로 작동하지 않을 수 있으니 토스증권 앱에서 \
                         취소해 주세요.",
                        failure.text()
                    );
                    core.problem("규칙을 해제하지 못함", &text);
                }
            }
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
        let Some(kept) = self.kept_rule(id) else {
            return;
        };
        let text = format!("{}: {why}", title(&kept.rule.draft));
        if sent == Some(kept.rule.created) {
            self.drop_rule(id);
        } else {
            self.end_rule(id, RuleState::Paused, why);
        }
        self.problem("규칙을 등록하지 못함", &text);
    }

    // --- What the broker knows ------------------------------------------------

    /// The ids of the rules that the lists should tell about.
    fn wanted(&self, account: i64, is_daily: bool) -> Vec<String> {
        let mine = self.kept.iter().filter(|k| k.account == account);
        let ids = mine.filter_map(|k| match (&k.remote, k.rule.state) {
            (Some(Remote::Strategy(id)), _) if is_daily => Some(id.clone()),
            (Some(Remote::Conditional(id)), RuleState::Watching | RuleState::Paused)
                if !is_daily =>
            {
                Some(id.clone())
            }
            _ => None,
        });
        ids.collect()
    }

    pub(super) fn ask_conditionals(&mut self) {
        const ID: &str = "conditionalOrderId";
        let Some(account) = self.account else {
            return self.settle(Task::Conditionals);
        };
        let asked = self.now();
        let wanted = self.wanted(account, false);
        let is_lost = |k: &Kept| k.remote.is_none() && k.rule.state == RuleState::Watching;
        let has_lost = self.kept.iter().any(is_lost);
        self.ask(
            Task::Conditionals,
            move |client| {
                let list = |status| {
                    let path = "/api/v1/conditional-orders";
                    let call = Call::get(Group::ConditionalHistory, path).of(account);
                    read_pages(client, &call.with("status", status), "conditionalOrders")
                };
                let (mut all, mut is_whole) = list("OPEN")?;
                if has_lost || wanted.iter().any(|id| !has(&all, ID, id)) {
                    let (closed, is_end) = list("CLOSED")?;
                    is_whole &= is_end;
                    // One that has ended in between is in both, and the later list is right.
                    all.retain(|v| v.text(ID).is_none_or(|id| !has(&closed, ID, id)));
                    all.extend(closed);
                }
                Ok((all, is_whole))
            },
            move |core, (all, is_whole)| {
                let quotes = &core.market.quotes;
                let price = |s: &Symbol| quotes.get(s).map(|q| q.price);
                let listed = all.iter().filter_map(|v| read_conditional(v, price));
                let listed: Vec<Listed> = listed.collect();
                core.follow_rules(account, asked, &listed, is_whole, false);
                core.registry.conditionals = core.foreign(listed);
                core.tell_odd();
            },
        );
    }

    pub(super) fn ask_strategies(&mut self) {
        let Some(account) = self.account else {
            return self.settle(Task::Strategies);
        };
        let asked = self.now();
        let wanted = self.wanted(account, true);
        let known: Vec<String> = self.registry.trees.keys().cloned().collect();
        self.ask(
            Task::Strategies,
            move |client| read_strategies(client, account, &wanted, &known),
            move |core, answer| {
                core.registry.trees.extend(answer.trees);
                let trees = &core.registry.trees;
                let listed = answer.all.iter().filter_map(|v| {
                    let mut listed = read_strategy(v)?;
                    let tree = v.text("strategyId").and_then(|id| trees.get(id));
                    if let Some(whole) = tree.and_then(read_strategy) {
                        listed.draft = listed.draft.or(whole.draft);
                    }
                    Some(listed)
                });
                let listed: Vec<Listed> = listed.collect();
                let is_ordering = core.follow_runs(account, &answer.runs);
                core.follow_rules(account, asked, &listed, answer.is_whole, true);
                core.follow_guards(account);
                core.follow_shares(account, asked);
                if is_ordering {
                    core.settle_for(Task::Strategies, SOON);
                }
                core.registry.strategies = core.foreign(listed);
                core.tell_odd();
            },
        );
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
            let text = format!(
                "토스증권에 이 앱이 표시할 수 없는 조건주문이나 전략이 {odd}개 있습니다. \
                 토스증권 앱에서 확인해 주세요."
            );
            self.inform("표시하지 못하는 규칙", &text);
        }
        self.registry.odd = odd;
    }

    /// Brings the rules of this app in line with a list of the broker.
    fn follow_rules(
        &mut self,
        account: i64,
        asked: Time,
        listed: &[Listed],
        is_whole: bool,
        is_daily: bool,
    ) {
        let grace = self.span(GRACE);
        let mine = self.kept.iter().filter(|k| {
            k.account == account && k.rule.draft.trigger.is_daily() == is_daily && !k.is_leaving
        });
        for kept in mine.cloned().collect::<Vec<_>>() {
            let id = kept.rule.id.as_str();
            let is_waiting = matches!(kept.rule.state, RuleState::Watching | RuleState::Paused);
            let Some(remote) = &kept.remote else {
                if kept.rule.state == RuleState::Watching {
                    self.find_rule(&kept, asked, listed, is_whole);
                }
                continue;
            };
            if !is_waiting {
                continue;
            }
            const GONE: &str = "토스증권에서 삭제되어 멈췄습니다.";
            match listed.iter().find(|l| l.remote == *remote) {
                Some(found) if found.is_deleted => self.end_rule(id, RuleState::Paused, GONE),
                Some(found) => self.take_state(&kept, found),
                None if is_whole && kept.since.is_none_or(|since| asked - since > grace) => {
                    self.end_rule(id, RuleState::Paused, GONE);
                }
                None => {}
            }
        }
    }

    fn take_state(&mut self, kept: &Kept, found: &Listed) {
        let id = kept.rule.id.as_str();
        let now = self.now();
        match (found.state, kept.rule.state) {
            (RuleState::Done, _) => {
                self.end_rule(id, RuleState::Done, "조건을 충족해 주문을 보냈습니다.");
                self.rule_ordered(kept, &found.orders);
            }
            (RuleState::Failed, _) => {
                let why = "조건주문이 끝났지만 만들어진 주문이 없습니다. 토스증권 앱에서 이유를 \
                           확인해 주세요.";
                self.end_rule(id, RuleState::Failed, why);
                let text = format!("{}: {why}", title(&kept.rule.draft));
                self.problem("규칙 실행 실패", &text);
            }
            // Its order comes first.
            (RuleState::Expired, _) if kept.is_ordering => {}
            (RuleState::Expired, _) => {
                self.end_rule(
                    id,
                    RuleState::Expired,
                    "조건을 충족하지 않고 기한이 지났습니다.",
                );
            }
            (RuleState::Paused, RuleState::Watching) => {
                let why = "토스증권에서 일시 정지되었습니다. Open API 주문 일시 정지나 토스증권 \
                           앱을 확인한 뒤 다시 켜 주세요.";
                if let Some(kept) = self.kept_rule(id) {
                    kept.rule.state = RuleState::Paused;
                    note(&mut kept.rule, now, why);
                }
                self.keep_rules();
                let text = format!("{}: {why}", title(&kept.rule.draft));
                self.problem("규칙이 멈춤", &text);
            }
            (RuleState::Watching, RuleState::Paused) => {
                if let Some(kept) = self.kept_rule(id) {
                    kept.rule.state = RuleState::Watching;
                    note(&mut kept.rule, now, "토스증권에서 다시 시작되었습니다.");
                }
                self.keep_rules();
            }
            _ => {}
        }
    }

    /// The broker has made orders because of a rule.
    fn rule_ordered(&mut self, kept: &Kept, orders: &[String]) {
        let draft = &kept.rule.draft;
        let order = OrderDraft {
            symbol: draft.symbol.clone(),
            side: draft.side,
            price: draft.price,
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
        let text = format!("{}: {} 주문을 보냈습니다.", title(draft), action(draft));
        self.done("규칙 실행", &text);
    }

    /// What strategies did. They would go on every day, but a rule of this app is for one
    /// order, so it is deleted after that. Whether one of them is making its order just now.
    fn follow_runs(&mut self, account: i64, runs: &HashMap<String, Vec<Run>>) -> bool {
        let today = self.now().date_naive();
        let mut is_any_ordering = false;
        let mine = self.kept.iter().filter(|k| k.account == account);
        for kept in mine.cloned().collect::<Vec<_>>() {
            let (Some(Remote::Strategy(remote)), false) = (&kept.remote, kept.is_leaving) else {
                continue;
            };
            let id = kept.rule.id.clone();
            if !matches!(kept.rule.state, RuleState::Watching | RuleState::Paused) {
                // It has ordered, but couldn't be deleted then.
                self.retire(&id);
                continue;
            }
            let runs = runs.get(remote).map_or(&[][..], Vec::as_slice);
            let Some(run) = runs.iter().find(|r| r.is_triggered) else {
                self.note_trouble(&id, runs);
                continue;
            };
            // Without its id the order would neither count for the limits nor be canceled when
            // everything stops. And without the strategy it might never be made.
            let is_new = today - run.date <= chrono::Duration::days(2);
            let is_ordering = run.is_ordering && is_new;
            if let Some(kept) = self.kept_rule(&id) {
                kept.is_ordering = is_ordering;
            }
            if is_ordering {
                is_any_ordering = true;
                continue;
            }
            let day = run.date.format("%-m월 %-d일");
            let (state, text) = if run.orders.is_empty() {
                let why = run.trouble.as_deref();
                let why = why.unwrap_or("토스증권 앱에서 주문 내역을 확인해 주세요.");
                (
                    RuleState::Failed,
                    format!("{day}에 조건을 충족했지만 주문하지 못했습니다: {why}"),
                )
            } else {
                (
                    RuleState::Done,
                    format!("{day}에 조건을 충족해 주문을 보냈습니다."),
                )
            };
            let now = self.now();
            if let Some(kept) = self.kept_rule(&id) {
                kept.rule.state = state;
                note(&mut kept.rule, now, text.clone());
            }
            self.journal.change(&kept.key, now, |e| e.is_over = true);
            self.keep_rules();
            if state == RuleState::Failed {
                let text = format!("{}: {text}", title(&kept.rule.draft));
                self.problem("규칙 실행 실패", &text);
            } else {
                self.rule_ordered(&kept, &run.orders);
            }
            self.retire(&id);
        }
        is_any_ordering
    }

    /// Learns what the strategies check whose registration isn't known here. One that could
    /// order more than once is taken back.
    fn follow_guards(&mut self, account: i64) {
        let (mut wrong, mut is_new) = (Vec::new(), false);
        let trees = &self.registry.trees;
        let mine = self.kept.iter_mut().filter(|k| k.account == account);
        for kept in mine.filter(|k| k.guard.is_none() && !k.is_leaving) {
            let is_waiting = matches!(kept.rule.state, RuleState::Watching | RuleState::Paused);
            let tree = match &kept.remote {
                Some(Remote::Strategy(id)) if is_waiting => trees.get(id),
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
            let why = "토스증권에 등록된 조건으로는 여러 번 주문할 수 있어 해제했습니다. 다시 켜면 \
                       한 번만 주문하는 조건으로 등록합니다.";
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
                let why = format!(
                    "이 종목의 보유 수량이 {}주에서 {}주로 바뀌어 더 이상 주문하지 않습니다. 다시 \
                     켜면 지금 수량에서 새로 시작합니다.",
                    wire::grouped(before),
                    wire::grouped(now)
                );
                blocked.push((kept.rule.id.clone(), why));
            }
        }
        for (id, why) in blocked {
            self.give_up(&id, why);
        }
    }

    /// Deletes a strategy that has done its work.
    fn retire(&mut self, id: &str) {
        let key = id.to_owned();
        self.withdraw(id, move |core, undone| match undone {
            Undone::Done | Undone::Over(_) => {
                if let Some(kept) = core.kept_rule(&key) {
                    kept.forget_remote();
                }
                core.keep_rules();
            }
            // It is tried again with the next list.
            Undone::Failed(_) => {}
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
            let text = format!("{} 확인 실패: {why}", run.date.format("%-m월 %-d일"));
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
        let found = listed.iter().filter(|l| !self.is_mine(l));
        let found = found.filter(|l| is_it(l, &entry, draft));
        let count = found.clone().count();
        // Whoever has made the same again elsewhere did so after this one.
        if let Some(first) = found.min_by_key(|l| l.created) {
            let (Remote::Conditional(remote) | Remote::Strategy(remote)) = &first.remote;
            self.rule_arrived(id, &entry.key, remote);
            let text = format!("{}: 등록된 것을 확인했습니다.", title(draft));
            self.tell_found("규칙", &text, count);
            if entry.is_unwanted || kept.is_unwanted {
                self.pause_rule(id);
            }
        } else if is_whole && self.is_late(&entry.key, asked) {
            let why = "토스증권에 등록되지 않은 것을 확인했습니다.";
            self.rule_failed(id, &entry.key, why);
        }
    }

    /// Takes all rules of this app back from the broker.
    pub(super) fn stop_rules(&mut self, tally: &Shared, now: Time) {
        let client = self.connected_client();
        let active = self.kept.iter().filter(|k| match k.rule.state {
            RuleState::Watching => true,
            // One that the broker has paused can be started again in its app.
            RuleState::Paused => k.remote.is_some(),
            _ => false,
        });
        for kept in active.cloned().collect::<Vec<_>>() {
            let id = kept.rule.id.clone();
            let text = format!("규칙 {}", title(&kept.rule.draft));
            let (Some(client), Some(remote)) = (client.clone(), &kept.remote) else {
                if let Some(kept) = self.kept_rule(&id) {
                    kept.is_unwanted = true;
                }
                let unwanted = |e: &mut Entry| e.is_unwanted = e.fate == Fate::Unknown;
                self.journal.change(&kept.key, now, unwanted);
                match kept.remote {
                    Some(_) => whole(tally).failed(text),
                    None => whole(tally).note(format!(
                        "{text}은(는) 등록된 것으로 확인되면 바로 해제합니다. 토스증권 앱에서도 \
                         확인해 주세요."
                    )),
                }
                continue;
            };
            whole(tally).expect();
            if let Some(kept) = self.kept_rule(&id) {
                kept.is_leaving = true;
            }
            let (tally, call) = (tally.clone(), remote.deletion(kept.account));
            self.undo(client, call, move |core, undone| {
                if let Some(kept) = core.kept_rule(&id) {
                    kept.is_leaving = false;
                    // If it has ordered just before, that order has to go as well.
                    kept.is_unwanted = undone != Undone::Done;
                }
                if undone == Undone::Done {
                    core.end_rule(&id, RuleState::Paused, "전체 중지로 등록을 해제했습니다.");
                }
                core.keep_rules();
                core.count(&tally, |tally| match &undone {
                    Undone::Done => tally.rule_ended(),
                    Undone::Over(_) => tally.note(format!(
                        "{text}은(는) 이미 실행되었거나 삭제되어 결과를 확인하고 있습니다."
                    )),
                    Undone::Failed(failure) => {
                        tally.failed(format!("{text} ({})", failure.text()));
                    }
                });
                core.hurry(&[Task::Conditionals, Task::Strategies, Task::Orders]);
            });
        }
        let others = self.registry.conditionals.len() + self.registry.strategies.len();
        if others > 0 {
            whole(tally).note(format!(
                "이 앱에서 만들지 않은 조건주문과 전략 {others}개는 그대로 두었습니다."
            ));
        }
        self.keep_rules();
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
                    || "지표를 계산할 일봉이 부족합니다.".into(),
                    |(_, text)| format!("조건 미충족: {text}"),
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
            trouble = Some("주문할 수 있는 돈이나 수량이 없습니다.".to_owned());
        } else if draft.trigger.is_daily() && ledger.has_open(&draft.symbol, other) {
            // The broker refuses that to strategies, but not to conditional orders.
            trouble = Some("반대 방향의 미체결 주문이 있습니다.".to_owned());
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
        let order = format!(
            "모의 {} {}주",
            wire::side_word(draft.side),
            wire::grouped(quantity)
        );
        let text = match &trouble {
            Some(trouble) => format!("{why}. 주문하지 못했습니다: {trouble}"),
            None if fill.is_some() => format!("{why}. {order} 체결"),
            None => format!("{why}. {order} 접수"),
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
            Some(_) => self.problem("모의 규칙 실행 실패", &text),
            None => self.done("모의 규칙 실행", &text),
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
                note(rule, now, "기한이 지났습니다.");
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
            let is_mine = |k: &&Kept| self.account.is_none_or(|account| k.account == account);
            all.extend(self.kept.iter().filter(is_mine).map(|k| Rule {
                is_registered: k.remote.is_some(),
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
