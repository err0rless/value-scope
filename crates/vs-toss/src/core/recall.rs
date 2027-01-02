//! Takes back what is at the broker: an order, a rule, or all of it when the user stops
//! everything. What a stop is about is written down first. It goes on until nothing of that is
//! left, also after a restart.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use vs_core::{OrderDraft, OrderSize, Phrase, RuleDraft, RuleState, Time, phrase, tr, trf};

use super::rules::{DELETED, GRACE, Kept, note, pause_all};
use super::trade::{ARRIVAL, cancel_call};
use super::{Core, Task};
use crate::auto::{Listed, Remote, Run, read_conditional, read_runs};
use crate::client::{Call, Client};
use crate::failure::Failure;
use crate::hours::trading_date;
use crate::journal::{Entry, Fate};
use crate::wire::{Placed, counted};

pub const NOT_CANCELED: Phrase = phrase("주문을 취소하지 못함", "Couldn't cancel the order");
const NOT_DELETED: Phrase = phrase("규칙을 해제하지 못함", "Couldn't remove the rule");
const OFFLINE: Phrase = phrase(
    "토스증권에 연결되지 않음",
    "not connected to Toss Securities",
);
/// What is said of a rule until it is known what it has done before it went.
pub const TRACING: Phrase = phrase(
    "등록이 해제되었습니다. 직전에 주문했는지 확인하고 있습니다.",
    "It was removed. Checking whether it ordered just before.",
);
/// Why a rule is paused after a stop.
pub const STOPPED: Phrase = phrase(
    "전체 중지로 등록을 해제했습니다.",
    "Removed because everything was stopped.",
);
/// How often something is tried while the broker is busy with it.
const TRIES: u32 = 4;
/// Seconds until a stop tries again what it couldn't take back.
const AGAIN: u32 = 30;
/// Seconds until an order that a conditional order has made just before it was deleted surely is
/// in the lists. Nothing new comes of it once it is gone.
const BRIEF: u32 = 5;
/// Seconds between two looks for it.
const SOON: u32 = 2;
/// Seconds by which the clock of this app may differ from the one of the broker.
const SKEW: i64 = 5;
/// What the broker says of an order that is canceled.
const CANCELED: &str = "already-canceled";

/// What came of a cancellation or deletion.
#[derive(Clone, Debug, PartialEq)]
pub enum Undone {
    /// The broker has taken the request.
    Done,
    /// There was nothing to undo any more, and why.
    Over(Failure),
    Failed(Failure),
}

impl Undone {
    fn of(failure: Failure) -> Self {
        let code = failure.refusal().map_or("", |r| r.code.as_str());
        match code {
            CANCELED
            | "already-filled"
            | "already-modified"
            | "already-rejected"
            | "modify-restricted"
            | "order-not-found"
            | "conditional-order-not-found"
            | "strategy-not-found" => Self::Over(failure),
            _ => Self::Failed(failure),
        }
    }

    /// Whether the broker has the request, be it from the first of two that were sent.
    fn is_taken(&self) -> bool {
        match self {
            Self::Done => true,
            Self::Over(failure) => failure.is(CANCELED),
            Self::Failed(_) => false,
        }
    }
}

/// The same with what there was to see of a rule on the way.
pub struct Parting {
    pub undone: Undone,
    sight: Sight,
    /// When a conditional order hadn't ordered anything yet, the last time that somebody has
    /// looked.
    seen: Option<Time>,
}

enum Sight {
    /// There was nothing to look at, or it couldn't be read.
    None,
    /// A conditional order before its deletion, as nobody can read it afterwards.
    Last(Box<Listed>),
    /// It wasn't there any more.
    Missing,
    /// What a strategy has done until its deletion.
    Runs(Vec<Run>),
}

impl From<Undone> for Parting {
    fn from(undone: Undone) -> Self {
        Self {
            undone,
            sight: Sight::None,
            seen: None,
        }
    }
}

/// What is left of a rule that was to be taken back.
pub enum Left {
    /// It is gone and hasn't ordered anything.
    Gone,
    /// It has ended by itself. What came of it is written down and told.
    Ended,
    /// It is ordering at this moment, or finding out whether it has to, so it is still there.
    /// What comes of it is in the next lists.
    Ordering,
    /// It is gone. Within seconds it is known whether it has ordered something just before.
    Fresh,
    /// The same, but that takes longer.
    Unclear,
    /// It is still there.
    Failed(Failure),
}

/// A rule that is gone and may have ordered something just before.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trace {
    /// When it hadn't ordered anything yet, if somebody has looked.
    from: Option<Time>,
    /// Since when it is gone.
    pub since: Time,
    /// The day of a strategy on which it has ordered, once its runs are known.
    pub day: Option<NaiveDate>,
    /// The broker says that it has ordered, but not what.
    is_sure: bool,
}

/// What waits until it is known what a rule has done before it went.
pub type Parted = Box<dyn FnOnce(&mut Core, Left) + Send>;

/// What a stop has tried with something that it couldn't take back at once.
pub struct Attempt {
    last: Instant,
    /// The broker has taken a request to cancel it.
    is_taken: bool,
    /// The user knows that it didn't work.
    is_told: bool,
}

/// Counts what comes of everything that is taken back when everything stops.
#[derive(Default)]
pub struct Tally {
    left: usize,
    orders: usize,
    rules: usize,
    failed: Vec<String>,
    /// In accounts of other keys.
    unreached: Vec<String>,
    notes: Vec<String>,
    /// How many of the rules may have ordered something just before.
    fresh: usize,
}

type Shared = Arc<Mutex<Tally>>;

fn whole(tally: &Shared) -> MutexGuard<'_, Tally> {
    tally.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Cancels or deletes something. Doing that twice does no harm. `look` comes right before every
/// request and says whether there is no need for it.
pub fn undo(client: &Client, call: &Call, mut look: impl FnMut() -> bool) -> Undone {
    let mut tries = 0;
    loop {
        let mut is_needless = false;
        let result = client.repeat_while(call, 2, &mut || {
            is_needless = look();
            !is_needless
        });
        let failure = match result {
            Ok(_) => return Undone::Done,
            Err(_) if is_needless => return Undone::Done,
            Err(failure) => failure,
        };
        tries += 1;
        let is_busy = failure.is("already-processing") && tries < TRIES;
        if !is_busy || client.rest(client.pace.second).is_err() {
            return Undone::of(failure);
        }
    }
}

/// Deletes a rule, unless it has ended by itself.
fn part(client: &Client, remote: &Remote, account: i64) -> Parting {
    let deletion = remote.deletion(account);
    if let Remote::Strategy(_) = remote {
        let undone = undo(client, &deletion, || false);
        // Those of a deleted one can still be read. If that fails, the next look at the
        // strategies has to do.
        let runs = client.repeat(&remote.runs(account), 1);
        let sight = runs.map_or(Sight::None, |v| Sight::Runs(read_runs(&v)));
        return Parting {
            undone,
            sight,
            seen: None,
        };
    }
    let page = remote.page(account);
    // Only once, as the deletion must not wait long for it.
    let look = || match client.repeat(&page, 0) {
        Ok(v) => match read_conditional(&v, |_| None) {
            Some(last) => Sight::Last(last.into()),
            None => Sight::None,
        },
        Err(failure) if remote.is_missing(&failure) => Sight::Missing,
        Err(_) => Sight::None,
    };
    let (mut sight, mut seen, mut tries) = (Sight::None, None, 0);
    let undone = undo(client, &deletion, || {
        loop {
            let now = client.now();
            sight = look();
            let Sight::Last(last) = &sight else {
                return false;
            };
            if last.is_over() {
                return true;
            }
            if !last.is_ordering {
                seen = Some(now);
                return false;
            }
            tries += 1;
            // Its order has an id in a moment, which nobody could find out without the rule.
            if tries >= TRIES || client.rest(client.pace.second).is_err() {
                return true;
            }
        }
    });
    // Either it has ended by itself, and its page says how. Or a request whose answer was lost
    // has deleted it, and it has no page any more.
    if let Undone::Over(_) = undone {
        sight = look();
    }
    Parting {
        undone,
        sight,
        seen,
    }
}

/// Whether an order can be the one that a rule has made just before it went.
fn is_of(order: &Placed, draft: &RuleDraft, trace: Trace) -> bool {
    // A strategy is worked out for a while. A conditional order makes its order at once, and until
    // it was deleted.
    let around = match draft.trigger.is_daily() {
        true => Duration::minutes(1),
        false => Duration::seconds(SKEW),
    };
    let is_price = [draft.price, draft.profit_price()].contains(&order.price);
    let is_size = match order.size {
        // A strategy orders what is possible if not all of it is.
        OrderSize::Shares(shares) if trace.day.is_some() => shares <= draft.quantity,
        size => size == OrderSize::Shares(draft.quantity),
    };
    let is_new = match (trace.from, trace.day) {
        (Some(from), _) => order.at >= from - around,
        (None, Some(_)) => true,
        (None, None) => order.at >= trace.since - Duration::minutes(10),
    };
    let day = trading_date(draft.symbol.country(), order.at);
    !order.is_refused_change
        && (&order.symbol, order.side) == (&draft.symbol, draft.side)
        && is_price
        && is_size
        && is_new
        && order.at <= trace.since + around
        && trace.day.is_none_or(|d| d == day)
}

impl Core {
    // --- Orders ---------------------------------------------------------------

    /// Asks the broker to cancel an order. `then` gets to know whether it has taken the
    /// request. What came of it is in the next lists.
    pub(super) fn take_back(
        &mut self,
        client: Arc<Client>,
        id: &str,
        account: i64,
        then: impl FnOnce(&mut Self, Undone) + Send + 'static,
    ) {
        self.canceling.insert(id.into(), (account, None));
        self.stale.orders = true;
        let (call, id) = (cancel_call(id, account), id.to_owned());
        let job = move |client: &Client| undo(client, &call, || false).into();
        self.undo(client, job, move |core, parting| {
            let undone = parting.undone;
            if undone.is_taken() {
                let now = core.now();
                core.canceling.insert(id, (account, Some(now)));
            } else {
                core.canceling.remove(&id);
            }
            then(core, undone);
            core.stale.orders = true;
            core.hurry_for(account, &[Task::Orders, Task::Cash]);
        });
    }

    /// What the user wants to cancel by hand.
    pub(super) fn cancel_real(&mut self, client: Arc<Client>, id: &str, account: i64) {
        self.take_back(client, id, account, |core, undone| {
            // That it is canceled is told once it is.
            if let Undone::Over(failure) | Undone::Failed(failure) = &undone
                && !undone.is_taken()
            {
                core.problem(&NOT_CANCELED, &failure.text());
            }
        });
    }

    /// Cancels an order that was open or on its way when everything was stopped.
    pub(super) fn cancel_unwanted(&mut self, key: &str, tally: Option<&Shared>) {
        let Some(entry) = self.journal.get(key).cloned() else {
            return;
        };
        let (client, text) = (self.connected_client(), self.text_of(&entry));
        let (Some(client), Some(id)) = (client, entry.id()) else {
            let why = trf!(
                "{text}: 전체 중지 전에 보낸 주문입니다. 연결되면 바로 취소합니다. 급하면 \
                 토스증권 앱에서 직접 취소해 주세요.",
                "{text}: this order was sent before everything was stopped. It is \
                     canceled as soon as the app is connected. If it is urgent, cancel \
                     it yourself in the Toss Securities app."
            );
            return self.problem(&NOT_CANCELED, &why);
        };
        self.try_again_later(key);
        let tally = tally.cloned();
        if let Some(tally) = &tally {
            whole(tally).left += 1;
        }
        let key = key.to_owned();
        self.take_back(client, id, entry.account, move |core, undone| {
            let now = core.now();
            let attempt = core.attempts.get_mut(&key);
            let (was_taken, was_told) = attempt.map_or((false, false), |a| {
                let before = (a.is_taken, a.is_told);
                a.is_taken |= undone.is_taken();
                a.is_told |= matches!(undone, Undone::Failed(_));
                before
            });
            // Nobody can cancel it any more, and the list tells what became of it.
            if matches!(&undone, Undone::Over(failure) if !failure.is("order-not-found")) {
                let end = |e: &mut Entry| e.is_unwanted = false;
                core.journal.change(&key, now, end);
            }
            if let Some(tally) = tally {
                return core.count(&tally, |tally| match &undone {
                    undone if undone.is_taken() => tally.orders += 1,
                    Undone::Failed(failure) => {
                        tally.failed.push(format!("{text} ({})", failure.text()));
                    }
                    Undone::Done | Undone::Over(_) => {
                        let why = match &undone {
                            Undone::Over(failure) => failure.text(),
                            _ => String::new(),
                        };
                        tally.notes.push(format!("{text}: {why}"));
                    }
                });
            }
            match undone {
                undone if undone.is_taken() => {
                    if !was_taken {
                        let text = trf!(
                            "{text}: 전체 중지 전에 보낸 주문의 취소를 요청했습니다.",
                            "{text}: this order was sent before everything was \
                                 stopped. Its cancellation was requested."
                        );
                        core.inform(tr!("주문 취소 요청", "Cancellation requested"), &text);
                    }
                }
                Undone::Failed(failure) if !was_told => {
                    let why = trf!(
                        "{text}: {} 취소될 때까지 계속 시도합니다. 급하면 토스증권 앱에서 직접 \
                         취소해 주세요.",
                        "{text}: {} The app keeps trying until it is canceled. If it \
                             is urgent, cancel it yourself in the Toss Securities app.",
                        failure.text()
                    );
                    core.problem(&NOT_CANCELED, &why);
                }
                _ => {}
            }
        });
    }

    /// The exchange has refused to cancel it although the broker had taken the request.
    /// Whether a stop goes on with it, and then whether the user has been told of it before.
    pub(super) fn is_refused(&mut self, id: &str) -> Option<bool> {
        let key = self.journal.of(id).filter(|e| e.is_unwanted)?.key.clone();
        if !self.attempts.contains_key(&key) {
            self.try_again_later(&key);
        }
        let attempt = self.attempts.get_mut(&key)?;
        Some(std::mem::replace(&mut attempt.is_told, true))
    }

    // --- Rules ----------------------------------------------------------------

    /// Takes a rule back at the broker and finds out what it has done until then. `then` only
    /// has to say what the user wants to know about that. It comes once that is clear, or if it
    /// takes longer.
    pub(super) fn take_rule_back(
        &mut self,
        client: Arc<Client>,
        id: &str,
        then: impl FnOnce(&mut Self, Left) + Send + 'static,
    ) {
        let key = id.to_owned();
        self.remove_rule(client, id, move |core, left| match left {
            Left::Fresh => {
                core.parted.insert(key, Box::new(then));
            }
            left => then(core, left),
        });
    }

    /// The same, but `then` comes as soon as the broker has answered.
    pub(super) fn remove_rule(
        &mut self,
        client: Arc<Client>,
        id: &str,
        then: impl FnOnce(&mut Self, Left) + Send + 'static,
    ) {
        let Some(kept) = self.kept_rule(id) else {
            return;
        };
        let (Some(remote), account) = (kept.remote.clone(), kept.account) else {
            return;
        };
        kept.is_leaving = true;
        kept.is_asked = true;
        self.keep_rules();
        let id = id.to_owned();
        let job = move |client: &Client| part(client, &remote, account);
        self.undo(client, job, move |core, parting| {
            let left = core.judge(&id, parting);
            then(core, left);
            core.stale.rules = true;
            let all = [Task::Conditionals, Task::Strategies, Task::Orders];
            core.hurry_for(account, &all);
        });
    }

    fn judge(&mut self, id: &str, parting: Parting) -> Left {
        let Parting {
            undone,
            sight,
            seen,
        } = parting;
        let now = self.now();
        let grace = self.span(GRACE);
        let Some(kept) = self.kept_rule(id) else {
            return Left::Gone;
        };
        kept.is_leaving = false;
        kept.idle = seen.or(kept.idle);
        let is_new = kept.since.is_some_and(|since| now - since < grace);
        let kept = kept.clone();
        if !kept.is_waiting() {
            // It is over, and only the strategy had to go. But that went on until now.
            let today = now.date_naive();
            let is_gone = !matches!(undone, Undone::Failed(_));
            if let Sight::Runs(runs) = &sight {
                self.take_more(&kept, runs);
                if is_gone && runs.iter().any(|r| r.is_ordering && r.is_new(today)) {
                    let text = trf!(
                        "{}: 전략을 삭제하기 직전에 다시 주문했을 수 있습니다. 토스증권 앱에서 주문 \
                         내역을 확인해 주세요.",
                        "{}: it may have ordered again just before the strategy was \
                             deleted. Check the order history in the Toss Securities \
                             app.",
                        self.name_of(&kept)
                    );
                    self.problem(tr!("규칙 확인", "Check the rule"), &text);
                }
            }
            return match undone {
                Undone::Failed(failure) => Left::Failed(failure),
                Undone::Done | Undone::Over(_) => Left::Gone,
            };
        }
        let is_gone = !matches!(undone, Undone::Failed(_));
        match (&kept.remote, sight, undone) {
            (_, Sight::Last(last), _) if last.is_ordering => {
                if let Some(kept) = self.kept_rule(id) {
                    kept.is_ordering = true;
                }
                Left::Ordering
            }
            (_, Sight::Last(last), _) if last.is_over() => {
                self.take_state(&kept, &last);
                Left::Ended
            }
            (_, Sight::Runs(runs), undone) => {
                match (self.take_runs(&kept, &runs, is_gone), undone) {
                    (Work::Over, _) => Left::Ended,
                    (Work::Unnamed(day, is_sure), _) => self.start_trace(id, Some(day), is_sure),
                    (Work::Going, _) if is_gone => self.start_trace(id, None, false),
                    (Work::Going, _) => Left::Ordering,
                    (Work::Nothing, Undone::Failed(failure)) => Left::Failed(failure),
                    (Work::Nothing, _) => Left::Gone,
                }
            }
            (_, _, Undone::Failed(failure)) => Left::Failed(failure),
            // It waits although there is nothing to delete. As long as it is shown, it is there.
            (_, Sight::Last(_), Undone::Over(failure)) => Left::Failed(failure),
            // One that was registered a moment ago may not be known everywhere yet.
            (Some(remote), _, Undone::Over(failure))
                if is_new && seen.is_none() && remote.is_missing(&failure) =>
            {
                Left::Failed(failure)
            }
            // Nobody knows it any more, so nobody can tell what it has done.
            (Some(remote @ Remote::Strategy(_)), _, Undone::Over(failure))
                if remote.is_missing(&failure) =>
            {
                Left::Gone
            }
            _ => self.start_trace(id, None, false),
        }
    }

    /// It is gone, and now it has to be found out whether it has ordered something before.
    pub(super) fn start_trace(&mut self, id: &str, day: Option<NaiveDate>, is_sure: bool) -> Left {
        let now = self.now();
        let Some(kept) = self.kept_rule(id) else {
            return Left::Unclear;
        };
        let is_daily = kept.rule.draft.trigger.is_daily();
        let before = kept.trace;
        if before.is_none() {
            kept.rule.state = RuleState::Paused;
            note(&mut kept.rule, now, TRACING);
        }
        kept.trace = Some(Trace {
            from: before.map_or(kept.idle.or(kept.since), |t| t.from),
            since: before.map_or(now, |t| t.since),
            day,
            is_sure,
        });
        if kept.trace != before {
            self.keep_rules();
        }
        match is_daily {
            true => Left::Unclear,
            false => Left::Fresh,
        }
    }

    /// It hasn't ordered anything.
    pub(super) fn end_trace(&mut self, kept: &Kept) {
        let id = &kept.rule.id;
        if !kept.rule.draft.trigger.is_daily() {
            if !kept.is_deleted_elsewhere() {
                self.late.push(kept.clone());
            }
            if let Some(then) = self.parted.remove(id) {
                return then(self, Left::Gone);
            }
            if kept.is_unwanted {
                // The stop has told it already.
                return self.let_go(id, &STOPPED);
            }
        }
        let why = tr!(
            "직전에 낸 주문이 없는 것을 확인했습니다.",
            "Confirmed that it made no order just before."
        );
        self.end_rule(id, RuleState::Paused, why);
        let text = format!("{}: {why}", self.name_of(kept));
        self.inform(tr!("규칙 확인", "Rule checked"), &text);
    }

    /// What the user has to know of a rule that isn't simply gone. `undone` says that they didn't
    /// get what they wanted.
    pub(super) fn tell_left(&self, id: &str, undone: &str, left: &Left) {
        let Some(kept) = self.kept.iter().find(|k| k.rule.id == id) else {
            return;
        };
        let name = self.name_of(kept);
        match left {
            Left::Failed(failure) => self.problem(undone, &format!("{name}: {}", failure.text())),
            Left::Ordering => {
                let text = tr!(
                    "지금 실행 중이라 해제하지 못했습니다. 주문하면 주문 내역에 표시합니다. \
                            계속 켜져 있으면 잠시 후 다시 시도해 주세요.",
                    "It is running now, so it couldn't be removed. If it orders, that is \
                     shown in the order history. If it stays on, try again in a moment."
                );
                self.problem(undone, &format!("{name}: {text}"));
            }
            Left::Unclear => {
                let text = tr!(
                    "등록을 해제했습니다. 직전에 주문했는지 확인하고 있습니다. 확인되면 알려 \
                            드립니다.",
                    "It was removed. Checking whether it ordered just before. You will \
                     be told once that is known."
                );
                self.inform(
                    tr!("규칙 확인 중", "Checking the rule"),
                    &format!("{name}: {text}"),
                );
            }
            Left::Gone | Left::Ended | Left::Fresh => {}
        }
    }

    /// Looks in the lists of orders for what rules have ordered just before they went.
    pub(super) fn find_traces(
        &mut self,
        account: i64,
        asked: Time,
        is_whole: bool,
        all: &[Placed],
    ) {
        let mine = self.kept.iter();
        let mine = mine.filter(|k| k.account == account && k.trace.is_some());
        for kept in mine.cloned().collect::<Vec<_>>() {
            let Some(trace) = kept.trace else { continue };
            let draft = &kept.rule.draft;
            let is_lost =
                |(e, order): (&Entry, &OrderDraft)| e.is_unknown() && order.symbol == draft.symbol;
            // Its runs come first, and so does an order of the user that could be the same.
            if draft.trigger.is_daily() && trace.day.is_none() || self.sent_in(account).any(is_lost)
            {
                continue;
            }
            let limit = self.span(match draft.trigger.is_daily() {
                true => ARRIVAL,
                false => BRIEF,
            });
            let free = all.iter().filter(|o| self.journal.of(&o.id).is_none());
            let found: Vec<&Placed> = free.filter(|o| is_of(o, draft, trace)).collect();
            let (id, name) = (kept.rule.id.as_str(), self.name_of(&kept));
            // Equal rules can have ordered together. Then each of them gets one.
            let equal = self.kept.iter().filter(|k| k.orders_like(&kept));
            let equal = equal.filter(|k| k.trace.is_some() || k.is_leaving);
            let is_shared = found.len() == equal.count();
            match found[..] {
                [_, ..] if kept.is_deleted_elsewhere() => {
                    let why = trf!(
                        "{DELETED} 비슷한 때에 같은 내용의 주문이 {}건 있었습니다. 이 규칙이 낸 \
                         주문인지 토스증권 앱에서 확인해 주세요.",
                        "{DELETED} Around that time there were orders with the same content ({}). Check in the \
                         Toss Securities app whether this rule made them.",
                        found.len()
                    );
                    self.end_rule(id, RuleState::Paused, &why);
                    self.problem(tr!("규칙이 멈춤", "Rule paused"), &format!("{name}: {why}"));
                }
                [order, ..] if found.len() == 1 || is_shared => {
                    self.end_rule(
                        id,
                        RuleState::Done,
                        tr!(
                            "조건을 충족해 주문을 보냈습니다.",
                            "The condition was met, and the order was sent."
                        ),
                    );
                    self.adopt_orders(&kept, order.price, std::slice::from_ref(&order.id));
                    self.tell_ordered(&kept, 1);
                }
                [] if !is_whole || asked - trace.since < limit => {
                    if !draft.trigger.is_daily() {
                        let left = (trace.since + limit - self.now()).to_std();
                        let soon = self.setup.pace.second * SOON;
                        let task = self.task_for(account, Task::Orders);
                        self.hasten(task, soon.min(left.unwrap_or(soon)));
                    }
                    continue;
                }
                [] if trace.is_sure => {
                    let why = tr!(
                        "조건을 충족했지만 주문을 찾지 못했습니다. 토스증권 앱에서 확인해 \
                               주세요.",
                        "The condition was met, but the order wasn't found. Check the \
                         Toss Securities app."
                    );
                    self.end_rule(id, RuleState::Failed, why);
                    self.problem(
                        tr!("규칙 실행 실패", "Rule failed"),
                        &format!("{name}: {why}"),
                    );
                }
                [] => {
                    self.end_trace(&kept);
                    continue;
                }
                _ => {
                    let why = trf!(
                        "직전에 낸 것으로 보이는 주문이 {}건이라 어느 것이 이 규칙의 주문인지 알 \
                         수 없습니다. 토스증권 앱에서 확인해 주세요.",
                        "{} orders look like the one made just before, so it is \
                             unknown which one this rule made. Check the Toss Securities \
                             app.",
                        found.len()
                    );
                    self.end_rule(id, RuleState::Failed, &why);
                    self.problem(
                        tr!("규칙 확인", "Check the rule"),
                        &format!("{name}: {why}"),
                    );
                }
            }
            if let Some(then) = self.parted.remove(id) {
                then(self, Left::Ended);
            }
        }
        self.find_late(account, asked, all);
    }

    /// The lists may be further behind than usual. So an order that a rule has made just before it
    /// went is still taken for that if it only turns up after the user was told that there is none.
    fn find_late(&mut self, account: i64, asked: Time, all: &[Placed]) {
        let limit = self.span(ARRIVAL);
        for kept in std::mem::take(&mut self.late) {
            let Some(trace) = kept.trace else { continue };
            if kept.account != account {
                self.late.push(kept);
                continue;
            }
            let (id, draft) = (kept.rule.id.as_str(), &kept.rule.draft);
            let mut free = all.iter().filter(|o| self.journal.of(&o.id).is_none());
            let Some(order) = free.find(|o| is_of(o, draft, trace)) else {
                if asked - trace.since < limit {
                    self.late.push(kept);
                }
                continue;
            };
            let now = self.kept_rule(id).cloned();
            let is_changing = |k: &Kept| {
                let is_starting = k.rule.state == RuleState::Watching && k.remote.is_none();
                is_starting || k.is_leaving || k.trace.is_some()
            };
            if now.as_ref().is_some_and(is_changing) {
                // It is on its way to the broker or back. The next look finds the order again.
                self.late.push(kept);
                continue;
            }
            self.adopt_orders(&kept, order.price, std::slice::from_ref(&order.id));
            let why = tr!(
                "해제하기 직전에 낸 주문을 뒤늦게 확인했습니다.",
                "An order made just before the rule was removed was found late."
            );
            match now.map(|k| k.rule.state) {
                // It was started again and would order twice.
                Some(RuleState::Watching) => {
                    self.give_up(
                        id,
                        trf!(
                            "{why} 두 번 주문하지 않도록 해제했습니다.",
                            "{why} The rule was removed so that it doesn't order twice."
                        ),
                    );
                }
                Some(RuleState::Paused) => self.end_rule(id, RuleState::Done, why),
                _ => {}
            }
            let name = self.name_of(&kept);
            let text = trf!(
                "{name}: {why} 주문 내역을 확인해 주세요.",
                "{name}: {why} Check the order history."
            );
            self.problem(tr!("규칙 실행", "Rule ordered"), &text);
        }
    }

    /// Deletes a rule that was there or on its way when everything was stopped.
    pub(super) fn delete_unwanted(&mut self, id: &str, tally: Option<&Shared>) {
        let Some(client) = self.connected_client() else {
            return;
        };
        let there = self.kept.iter().filter(|k| k.remote.is_some());
        let Some(kept) = there.into_iter().find(|k| k.rule.id == id) else {
            return;
        };
        let name = self.name_of(kept);
        let text = trf!("규칙 {name}", "Rule {name}");
        self.try_again_later(id);
        let tally = tally.cloned();
        if let Some(tally) = &tally {
            whole(tally).left += 1;
        }
        let key = id.to_owned();
        self.remove_rule(client, id, move |core, left| {
            let attempt = core.attempts.get_mut(&key);
            let was_told = attempt.is_some_and(|a| {
                std::mem::replace(&mut a.is_told, matches!(left, Left::Failed(_)))
            });
            if let Left::Gone = left {
                core.let_go(&key, &STOPPED);
            }
            if let Some(tally) = tally {
                return core.count(&tally, |tally| match &left {
                    Left::Gone => tally.rules += 1,
                    Left::Fresh => {
                        tally.rules += 1;
                        tally.fresh += 1;
                    }
                    Left::Ended => tally.notes.push(trf!(
                        "{text}은(는) 이미 끝났습니다. 낸 주문이 열려 있으면 취소합니다.", "{text} is already over. If its order is open, it is canceled."
                    )),
                    Left::Ordering => tally.notes.push(trf!(
                        "{text}은(는) 지금 실행 중입니다. 끝나면 바로 해제하고, 주문했다면 취소합니다.", "{text} is running now. It is removed right after, and if it \
                             ordered, that is canceled."
                    )),
                    Left::Unclear => tally.notes.push(trf!(
                        "{text}은(는) 해제했고, 직전에 주문했는지 확인하고 있습니다. 주문했다면 \
                         취소합니다.", "{text} was removed. Checking whether it ordered just \
                             before. If it did, that is canceled."
                    )),
                    Left::Failed(failure) => {
                        tally.failed.push(format!("{text} ({})", failure.text()));
                    }
                });
            }
            match &left {
                Left::Gone | Left::Fresh => {
                    let text = trf!("{name}: 전체 중지 때 해제하지 못한 규칙을 해제했습니다.", "{name}: this rule couldn't be removed when everything was \
                         stopped, and now it is removed.");
                    core.inform(tr!("규칙 해제", "Rule removed"), &text);
                }
                Left::Failed(failure) if !was_told => {
                    let why = trf!(
                        "{name}: {} 해제될 때까지 계속 시도합니다. 급하면 토스증권 앱에서 직접 \
                         취소해 주세요.", "{name}: {} The app keeps trying until it is removed. If it \
                             is urgent, cancel it yourself in the Toss Securities app.",
                        failure.text()
                    );
                    core.problem(&NOT_DELETED, &why);
                }
                _ => {}
            }
        });
    }

    // --- Everything -----------------------------------------------------------

    /// Nothing leaves any more, and what has left is taken back.
    pub(super) fn stop_all(&mut self) {
        self.halts.fetch_add(1, Ordering::SeqCst);
        self.knows_stop = true;
        self.go_paper();
        self.desk.void();
        let now = self.now();
        // First of all, so that it goes on if the app ends before the broker has answered.
        if !self.journal.stop(now) {
            let why = tr!(
                "전체 중지를 기록하지 못했습니다. 끝나기 전에 앱을 닫으면 이어지지 않습니다.",
                "Couldn't record the stop. If the app is closed before it is done, it \
                 doesn't go on."
            );
            self.problem(tr!("저장하지 못함", "Couldn't save"), why);
        }
        for kept in self.kept.iter_mut().filter(|k| k.is_open()) {
            kept.is_unwanted = true;
        }
        for kept in &mut self.late {
            kept.is_unwanted = true;
        }
        self.keep_rules();
        for ledger in [&mut self.samples, &mut self.paper] {
            pause_all(
                ledger,
                now,
                tr!(
                    "전체 중지로 멈췄습니다.",
                    "Paused because everything was stopped."
                ),
            );
        }
        self.save(super::SAMPLES, &self.samples);
        self.save(super::PAPER, &self.paper);

        // One for this function, so that the end is told once and last.
        let mut tally = Tally {
            left: 1,
            ..Tally::default()
        };
        if self.elsewhere().iter().any(|e| e.account.is_some()) {
            tally.notes.push(
                tr!(
                    "화면에 없는 계좌도 함께 중지합니다.",
                    "Accounts that aren't on screen are stopped as well."
                )
                .into(),
            );
        }
        let tally: Shared = Arc::new(Mutex::new(tally));
        self.stop_orders(&tally, now);
        self.stop_rules(&tally);
        self.count(&tally, |_| {});
    }

    fn stop_orders(&mut self, tally: &Shared, now: Time) {
        let entries: Vec<Entry> = self.journal.open_orders(now).cloned().collect();
        let is_connected = self.connected_client().is_some();
        let (mut sending, mut lost) = (0, 0);
        for entry in entries {
            match &entry.fate {
                Fate::Sending => sending += 1,
                Fate::Unknown => lost += 1,
                // By hand, a moment ago.
                Fate::Accepted(id) if self.canceling.contains_key(id) => {
                    whole(tally).orders += 1;
                }
                Fate::Accepted(_) if !is_connected => {
                    let text = format!("{} ({OFFLINE})", self.text_of(&entry));
                    whole(tally).failed.push(text);
                }
                Fate::Accepted(_) if !self.is_reached(entry.account) => {
                    whole(tally).unreached.push(self.text_of(&entry));
                }
                Fate::Accepted(_) => self.cancel_unwanted(&entry.key, Some(tally)),
                Fate::Refused | Fate::Unsent => {}
            }
        }
        let mut tally = whole(tally);
        if sending > 0 {
            let said = counted(sending, "order");
            tally.notes.push(trf!(
                "보내는 중이던 주문 {sending}건은 접수되면 바로 취소합니다.",
                "{said} on the way to the broker: canceled as soon as accepted."
            ));
        }
        if lost > 0 {
            let said = counted(lost, "order");
            tally.notes.push(trf!(
                "접수되었는지 확인하지 못한 주문 {lost}건은 접수된 것으로 확인되면 바로 \
                 취소합니다. 토스증권 앱에서도 확인해 주세요.",
                "{said} without an answer: canceled as soon as confirmed as accepted. Check the \
                 Toss Securities app as well."
            ));
        }
        let mine = |o: &&Placed| self.journal.of(&o.id).is_some();
        let open = self.real.orders.iter().filter(|o| o.state.is_open());
        let others = open.filter(|o| !mine(o)).count();
        if others > 0 {
            let said = counted(others, "open order");
            tally.notes.push(trf!(
                "이 앱에서 내지 않은 미체결 주문 {others}건은 그대로 두었습니다.",
                "{said} from outside this app: left alone."
            ));
        }
        self.stale.orders = true;
    }

    /// Takes all rules of this app back from the broker.
    fn stop_rules(&mut self, tally: &Shared) {
        let is_connected = self.connected_client().is_some();
        let open = self.kept.iter().filter(|k| k.is_open());
        for kept in open.cloned().collect::<Vec<Kept>>() {
            let text = trf!("규칙 {}", "Rule {}", self.name_of(&kept));
            let note = match &kept.remote {
                None => trf!(
                    "{text}은(는) 등록된 것으로 확인되면 바로 해제합니다. 토스증권 앱에서도 \
                     확인해 주세요.",
                    "{text} is removed once it is confirmed as registered. Check the \
                         Toss Securities app as well."
                ),
                Some(_) if is_connected && !self.is_reached(kept.account) => {
                    whole(tally).unreached.push(text);
                    continue;
                }
                Some(_) if kept.trace.is_some() => trf!(
                    "{text}은(는) 직전에 주문했는지 확인하고 있습니다. 주문했다면 취소합니다.",
                    "{text}: checking whether it ordered just before. If it did, \
                         that is canceled."
                ),
                Some(_) if kept.is_leaving => trf!(
                    "{text}은(는) 해제하는 중입니다.",
                    "{text} is being removed."
                ),
                Some(_) if !is_connected => {
                    whole(tally).failed.push(format!("{text} ({OFFLINE})"));
                    continue;
                }
                Some(_) => {
                    self.delete_unwanted(&kept.rule.id, Some(tally));
                    continue;
                }
            };
            whole(tally).notes.push(note);
        }
        let others = self.registry.others();
        if others > 0 {
            let said = match others {
                1 => "1 conditional order or strategy".to_owned(),
                _ => format!("{others} conditional orders and strategies"),
            };
            whole(tally).notes.push(trf!(
                "이 앱에서 만들지 않은 조건주문과 전략 {others}개는 그대로 두었습니다.",
                "{said} from outside this app: left alone."
            ));
        }
    }

    /// One thing less to wait for. The last one tells what came of everything.
    fn count(&self, tally: &Shared, act: impl FnOnce(&mut Tally)) {
        let mut tally = whole(tally);
        act(&mut tally);
        tally.left = tally.left.saturating_sub(1);
        if tally.left > 0 {
            return;
        }
        let mut text = String::from(tr!(
            "모의투자로 전환하고 모의 규칙을 멈췄습니다.",
            "Switched to paper trading and paused the paper rules."
        ));
        if tally.orders > 0 {
            let count = tally.orders;
            let said = counted(count, "live order");
            text += &trf!(
                " 실거래 주문 {count}건의 취소를 요청했습니다.",
                " Requested the cancellation of {said}."
            );
        }
        if tally.rules > 0 {
            let count = tally.rules;
            let said = counted(count, "rule");
            text += &trf!(
                " 토스증권에 등록한 규칙 {count}개를 해제했습니다.",
                " Removed {said} from Toss Securities."
            );
        }
        if tally.fresh > 0 {
            text += tr!(
                " 해제하기 직전에 주문했는지 몇 초 동안 확인하고, 주문했다면 취소합니다.",
                " The app checks for a few seconds whether they ordered just before, and \
                 cancels what they did."
            );
        }
        for note in &tally.notes {
            text += &format!(" {note}");
        }
        if !tally.failed.is_empty() {
            text += &trf!(
                " 다음은 아직 중지하지 못해 계속 시도합니다. 급하면 토스증권 앱에서 직접 취소해 \
                 주세요: {}",
                " These couldn't be stopped yet, and the app keeps trying. If it is \
                     urgent, cancel them yourself in the Toss Securities app: {}",
                tally.failed.join(" / ")
            );
        }
        if !tally.unreached.is_empty() {
            text += &trf!(
                " 다음은 지금 키로 중지할 수 없으니 토스증권 앱에서 직접 취소해 주세요: {}",
                " These can't be stopped with this key, so cancel them yourself in \
                     the Toss Securities app: {}",
                tally.unreached.join(" / ")
            );
        }
        match tally.failed.is_empty() && tally.unreached.is_empty() {
            true => self.done(tr!("전체 중지", "Everything stopped"), &text),
            false => self.problem(
                tr!("일부를 중지하지 못함", "Couldn't stop everything"),
                &text,
            ),
        }
    }

    /// Tries again what a stop couldn't take back, and takes back what has turned up since.
    pub(super) fn go_on_stopping(&mut self) {
        if self.connected_client().is_none() {
            return;
        }
        let pause = self.setup.pace.second * AGAIN;
        let is_due = |key: &str| {
            let attempt = self.attempts.get(key);
            attempt.is_none_or(|a| a.last.elapsed() >= pause)
        };
        let orders = self.journal.open_orders(self.now());
        let orders = orders.filter(|e| e.is_unwanted && is_due(&e.key));
        let orders = orders.filter(|e| self.is_reached(e.account));
        let orders = orders.filter(|e| e.id().is_some_and(|id| !self.canceling.contains_key(id)));
        let orders: Vec<String> = orders.map(|e| e.key.clone()).collect();
        let rules = self.kept.iter().filter(|k| {
            let is_there = k.remote.is_some() && k.trace.is_none() && !k.is_leaving;
            k.is_unwanted && is_there && self.is_reached(k.account) && is_due(&k.rule.id)
        });
        let rules: Vec<String> = rules.map(|k| k.rule.id.clone()).collect();
        for key in orders {
            self.cancel_unwanted(&key, None);
        }
        for id in rules {
            self.delete_unwanted(&id, None);
        }
    }

    fn try_again_later(&mut self, key: &str) {
        let now = Instant::now();
        let attempt = self.attempts.entry(key.into()).or_insert(Attempt {
            last: now,
            is_taken: false,
            is_told: false,
        });
        attempt.last = now;
    }

    /// Says once after a start that an earlier stop isn't over.
    pub(super) fn tell_unstopped(&mut self) {
        if self.knows_stop {
            return;
        }
        let orders = self.journal.open_orders(self.now());
        let orders = orders.filter(|e| e.is_unwanted).count();
        let rules = self.kept.iter().filter(|k| k.is_unwanted && k.is_open());
        let rules = rules.count();
        let (said, kept) = (counted(orders, "order"), counted(rules, "rule"));
        let left = match (orders, rules) {
            (0, 0) => return,
            (orders, 0) => trf!("주문 {orders}건이", "{said}"),
            (0, rules) => trf!("규칙 {rules}개가", "{kept}"),
            (orders, rules) => trf!("주문 {orders}건과 규칙 {rules}개가", "{said} and {kept}"),
        };
        let text = trf!(
            "지난번 전체 중지 때 취소가 확인되지 않은 {left} 있습니다. 연결되면 취소될 때까지 \
             계속 시도합니다. 급하면 토스증권 앱에서 직접 취소해 주세요.",
            "Not confirmed as canceled since everything was stopped last time: {left}. The app keeps \
             trying once it is connected, until they are gone. If it is urgent, cancel them yourself \
             in the Toss Securities app."
        );
        self.problem(
            tr!("전체 중지를 이어서 진행함", "Going on with the stop"),
            &text,
        );
        self.knows_stop = true;
    }
}

/// What the runs of a strategy say about a rule.
pub enum Work {
    /// It hasn't ordered.
    Nothing,
    /// It is ordering, or finding out whether it has to.
    Going,
    /// It was deleted so soon that its order isn't named there. With the day of it, and whether
    /// there surely is one.
    Unnamed(NaiveDate, bool),
    /// It has ordered or failed. That is written down and told.
    Over,
}
