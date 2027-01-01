//! Orders: checked, confirmed once, sent once and followed until they are over. The journal
//! knows what was sent, and the lists of the broker say what became of it.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};

use chrono::{Days, NaiveDate};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use vs_core::{
    Country, Currency, Event, Limits, Link, Money, Order, OrderDraft, OrderPrice, OrderSize,
    OrderState, Origin, Portfolio, Side, Symbol, Ticket, TicketId, Time, TradeMode, sample,
};

use super::look::{Look, Purpose, held};
use super::{Core, Known, Phase, Task, Undone};
use crate::check::{Facts, Trading, Verdict, judge, over_limits};
use crate::client::{Call, Client, encoded, random};
use crate::deliver::Outcome;
use crate::failure::Failure;
use crate::journal::{Entry, Fate, What};
use crate::limiter::Group;
use crate::paper::Fill;
use crate::wire::{self, Fields, Placed, grouped, money, side_name, side_word};

const NOT_SENT: &str = "주문을 보내지 않음";
const NOT_CANCELED: &str = "주문을 취소하지 못함";
/// Orders of the last days are shown as well.
const DAYS: u64 = 7;
/// Further back an order isn't looked for.
const MOST_DAYS: u64 = 30;
const PAGES: usize = 10;
const SHOWN: usize = 300;
/// Seconds after the last attempt, when whatever is in no list surely never arrived.
const ARRIVAL: u32 = 120;
/// Seconds after which an order that is still open wasn't canceled, although the broker has
/// taken the request.
const CANCEL: u32 = 10;
/// The id of an entry for an order that the broker has made because of a rule.
const AUTO: &str = "auto-";

/// The tickets that the user may confirm.
#[derive(Default)]
pub struct Desk {
    last: TicketId,
    /// Goes up with every change after which a ticket isn't what the user has seen any more.
    era: u64,
    held: Vec<Known<Held>>,
}

struct Held {
    ticket: Ticket,
    /// The facts that it is based on.
    look: Option<Look>,
    /// The user was told that it is large.
    is_large: bool,
    era: u64,
}

impl Desk {
    /// Tickets of before can't be confirmed any more.
    pub fn void(&mut self) {
        self.era += 1;
    }

    pub fn era(&self) -> u64 {
        self.era
    }
}

/// What is known of the real account.
#[derive(Default)]
pub struct Real {
    /// The holdings were asked for, with or without success.
    pub is_known: bool,
    /// As they arrived, because the cash and the rate come on their own.
    holdings: Option<(Value, Time)>,
    held: Vec<Symbol>,
    /// Nothing until there is an answer, which may be that the broker doesn't say it.
    cash: Option<Option<Money>>,
    /// Newest first, those of the last days.
    orders: Vec<Placed>,
    commissions: HashMap<Country, Decimal>,
    /// Orders that the broker has been asked to cancel, and since when it has the request.
    /// The exchange can still refuse it.
    canceling: HashMap<String, Option<Time>>,
}

impl Real {
    pub fn held(&self) -> impl Iterator<Item = &Symbol> {
        self.held.iter()
    }

    /// How many shares of a stock there are, as far as that is known.
    pub fn shares(&self, symbol: &Symbol) -> Option<Decimal> {
        let (holdings, _) = self.holdings.as_ref()?;
        Some(held(holdings, symbol))
    }

    /// All stocks that something depends on here.
    pub fn symbols(&self) -> impl Iterator<Item = &Symbol> {
        let open = self.orders.iter().filter(|o| o.state.is_open());
        self.held.iter().chain(open.map(|o| &o.symbol))
    }
}

/// The lists of orders, read one after the other.
struct Lists {
    open: Vec<Placed>,
    closed: Vec<Placed>,
    /// Whether the second one was read to its end.
    is_whole: bool,
    /// Orders that were in neither, asked for by their id. `None` if the broker doesn't
    /// know them.
    single: Vec<(String, Option<Placed>)>,
}

/// Counts what comes of everything that is undone when everything stops.
#[derive(Default)]
pub struct Tally {
    left: usize,
    orders: usize,
    rules: usize,
    failed: Vec<String>,
    notes: Vec<String>,
}

pub type Shared = Arc<Mutex<Tally>>;

/// An id that nobody has used before, as the broker takes it.
pub fn new_key() -> String {
    format!("vs-{:016x}{:016x}", random(), random())
}

/// `애플 매수 3주, 지정가 $190.00`.
fn describe(name: &str, draft: &OrderDraft) -> String {
    let currency = draft.symbol.country().currency();
    let size = match draft.size {
        OrderSize::Shares(shares) => format!("{}주", grouped(shares)),
        OrderSize::Amount(amount) => format!("{}어치", money(amount, currency)),
    };
    let price = match draft.price {
        OrderPrice::Limit(price) => format!("지정가 {}", money(price, currency)),
        OrderPrice::Market => "시장가".into(),
    };
    format!("{name} {} {size}, {price}", side_word(draft.side))
}

fn drafted(order: &Placed) -> OrderDraft {
    OrderDraft {
        symbol: order.symbol.clone(),
        side: order.side,
        price: order.price,
        size: order.size,
    }
}

fn order_call(draft: &OrderDraft, key: &str, is_large: bool, account: i64) -> Call {
    let text = |value: Decimal| json!(value.normalize().to_string());
    let mut body = json!({
        "clientOrderId": key,
        "symbol": draft.symbol.as_str(),
        "side": side_name(draft.side),
        "confirmHighValueOrder": is_large,
    });
    match draft.price {
        OrderPrice::Limit(price) => {
            body["orderType"] = json!("LIMIT");
            body["price"] = text(price);
        }
        OrderPrice::Market => body["orderType"] = json!("MARKET"),
    }
    match draft.size {
        OrderSize::Shares(shares) => body["quantity"] = text(shares),
        OrderSize::Amount(amount) => body["orderAmount"] = text(amount),
    }
    Call::post(Group::Order, "/api/v1/orders", &body).of(account)
}

fn cancel_call(id: &str, account: i64) -> Call {
    let path = format!("/api/v1/orders/{}/cancel", encoded(id));
    Call::post(Group::Order, path, &json!({})).of(account)
}

fn read_lists(
    client: &Client,
    account: i64,
    from: NaiveDate,
    wanted: &[String],
) -> Result<Lists, Failure> {
    let list = |status| {
        let call = Call::get(Group::OrderHistory, "/api/v1/orders");
        call.of(account).with("status", status)
    };
    // In this order, one that is filled in between is in one of them at least.
    let (open, _) = wire::orders(&client.read(&list("OPEN"))?, true);
    let (mut closed, mut next, mut is_whole) = (Vec::new(), None::<String>, false);
    for _ in 0..PAGES {
        let mut call = list("CLOSED").with("from", from.to_string());
        call = call.with("limit", "100");
        if let Some(next) = &next {
            call = call.with("cursor", next);
        }
        let (page, after) = wire::orders(&client.read(&call)?, false);
        closed.extend(page);
        next = after;
        if next.is_none() {
            is_whole = true;
            break;
        }
    }
    let mut single = Vec::new();
    for id in wanted {
        if open.iter().chain(&closed).any(|o| o.id == *id) {
            continue;
        }
        let path = format!("/api/v1/orders/{}", encoded(id));
        let call = Call::get(Group::OrderHistory, path).of(account);
        match client.read(&call) {
            Ok(order) => single.push((id.clone(), wire::placed(&order, false))),
            Err(failure) if failure.is("order-not-found") => single.push((id.clone(), None)),
            Err(failure) => return Err(failure),
        }
    }
    Ok(Lists {
        open,
        closed,
        is_whole,
        single,
    })
}

/// Whether an order in the list can be this one. Its own id isn't in there.
fn is_it(order: &Placed, entry: &Entry, draft: &OrderDraft) -> bool {
    let early = entry.at - chrono::Duration::minutes(1);
    let late = entry.at + chrono::Duration::minutes(10);
    !order.is_refused_change
        && (&order.symbol, order.side) == (&draft.symbol, draft.side)
        && (order.price, order.size) == (draft.price, draft.size)
        && (early..=late).contains(&order.at)
}

/// What was paid, in won.
fn paid(order: &Placed, entry: &Entry) -> Decimal {
    let price = order.average_fill.or(match order.price {
        OrderPrice::Limit(price) => Some(price),
        OrderPrice::Market => None,
    });
    let amount = order.filled_amount;
    let amount = amount.or_else(|| Some(order.filled.saturating_mul(price?)));
    match (order.side, amount) {
        (Side::Sell, _) => Decimal::ZERO,
        (Side::Buy, _) if order.filled.is_zero() => Decimal::ZERO,
        (Side::Buy, Some(amount)) => amount.saturating_mul(entry.rate).ceil(),
        // It was filled, but not for how much.
        (Side::Buy, None) => entry.counted,
    }
}

impl Core {
    // --- Before an order ------------------------------------------------------

    pub(super) fn check(&mut self, draft: OrderDraft) {
        if self.is_sample || self.phase != Phase::Up {
            return self.issue(draft, None);
        }
        let era = self.desk.era;
        let purpose = match self.mode {
            TradeMode::Paper => Purpose::Paper,
            TradeMode::Live => Purpose::Order(draft.side),
        };
        let symbol = draft.symbol.clone();
        self.look(&symbol, purpose, move |core, look| {
            if core.desk.era == era {
                core.issue(draft, look);
            } else {
                // For the mode and the account that the user sees now.
                core.check(draft);
            }
        });
    }

    fn issue(&mut self, draft: OrderDraft, look: Option<Look>) {
        let verdict = self.assess(&draft, look.as_ref());
        let listing = look.as_ref().and_then(|l| l.listing.as_ref());
        let name = listing.map(|l| l.stock.name.clone());
        self.desk.last += 1;
        let ticket = Ticket {
            id: self.desk.last,
            mode: self.mode,
            name: name.unwrap_or_else(|| self.market.name(&draft.symbol)),
            currency: draft.symbol.country().currency(),
            amount: verdict.amount,
            fee: verdict.fee,
            available: self.available(&draft, look.as_ref()),
            warnings: verdict.warnings,
            blocks: verdict.blocks,
            // The screen compares it with the clock of the computer.
            expires: sample::now()
                + chrono::Duration::from_std(self.setup.pace.ticket).unwrap_or_default(),
            draft,
        };
        self.tell(Event::Ticket(Box::new(ticket.clone())));
        let held = Held {
            ticket,
            look,
            is_large: verdict.is_large,
            era: self.desk.era,
        };
        self.desk.held.push(Known::new(held));
        if self.desk.held.len() > 20 {
            self.desk.held.remove(0);
        }
    }

    /// Cash to buy with, or shares to sell.
    fn available(&self, draft: &OrderDraft, look: Option<&Look>) -> Option<Decimal> {
        match (self.mode, draft.side) {
            (TradeMode::Live, _) => look?.available,
            (TradeMode::Paper, Side::Buy) => {
                let currency = draft.symbol.country().currency();
                Some(self.ledger().available(currency))
            }
            (TradeMode::Paper, Side::Sell) => Some(self.ledger().sellable(&draft.symbol)),
        }
    }

    /// Why nothing can be asked from the broker now.
    pub(super) fn no_connection(&self) -> String {
        match &self.link {
            Some(Link::Failed(why)) => why.clone(),
            Some(Link::Connecting | Link::Connected) => {
                "토스증권에 연결하는 중입니다. 잠시 후 다시 시도해 주세요.".into()
            }
            _ => "설정에서 토스증권 키를 먼저 연결해 주세요.".into(),
        }
    }

    /// Everything that speaks for and against an order at this moment.
    fn assess(&self, draft: &OrderDraft, look: Option<&Look>) -> Verdict {
        let blocked = |why: String| Verdict {
            blocks: vec![why],
            ..Verdict::default()
        };
        let none = Look::default();
        let look = match look {
            Some(look) => look,
            None if self.is_sample => &none,
            None => return blocked(self.no_connection()),
        };
        if let Some(trouble) = &look.trouble {
            return blocked(trouble.clone());
        }
        let is_live = self.mode == TradeMode::Live;
        let (symbol, now, market) = (&draft.symbol, self.now(), &self.market);
        let country = symbol.country();
        let quote = market.quotes.get(symbol).map(|q| q.price);
        let listing = match self.is_sample {
            true => market.listings.get(symbol),
            false => look.listing.as_ref(),
        };
        let costs = market.scale(symbol).map(|s| self.ledger().costs(s));
        let costs = costs.filter(|_| !is_live);
        let commission = self.real.commissions.get(&country).copied();
        let facts = Facts {
            now,
            listing,
            // Newer than the one of the look if there has been a trade since.
            price: quote.filter(|_| self.is_sample || look.price.is_some()),
            book: market.book(symbol).or(look.book.as_ref()),
            range: look.range,
            // Nobody warns of samples.
            notices: look.notices.as_deref().or(self.is_sample.then_some(&[])),
            hours: match market.calendar(country, now) {
                _ if self.is_sample => Trading::Always,
                Some(calendar) => Trading::Known(calendar),
                None => Trading::Unknown,
            },
            available: self.available(draft, Some(look)),
            commission: costs.map(|c| c.commission).or(commission),
            sales_tax: costs.map(|c| c.sales_tax).unwrap_or_default(),
            rate: self.rate_of(country.currency()),
            has_opposite: self.has_opposite(symbol, draft.side),
            has_unknown: is_live && self.has_unknown(symbol),
        };
        let mut verdict = judge(draft, is_live, &facts);
        if is_live {
            verdict.blocks.extend(self.no_live());
            if let Some(won) = verdict.won {
                let usage = self.journal.usage(now);
                let limits = &self.settings.limits;
                let broken = over_limits(draft.side, won, usage, self.reserved(), limits);
                verdict.blocks.extend(broken);
            }
        }
        verdict
    }

    /// The broker refuses an order as long as one of the other side is open.
    fn has_opposite(&self, symbol: &Symbol, side: Side) -> bool {
        let other = match side {
            Side::Buy => Side::Sell,
            Side::Sell => Side::Buy,
        };
        if self.mode == TradeMode::Paper {
            return self.ledger().has_open(symbol, other);
        }
        let is_it = |(s, side): (&Symbol, Side)| s == symbol && side == other;
        let listed = self.real.orders.iter().filter(|o| o.state.is_open());
        let sent = self.sent_orders().filter(|(e, _)| !e.is_over);
        listed.map(|o| (&o.symbol, o.side)).any(is_it)
            || sent
                .map(|(_, draft)| (&draft.symbol, draft.side))
                .any(is_it)
    }

    fn has_unknown(&self, symbol: &Symbol) -> bool {
        let mut sent = self.sent_orders();
        sent.any(|(e, draft)| e.fate == Fate::Unknown && draft.symbol == *symbol)
    }

    /// Orders of this account that this app has sent.
    fn sent_orders(&self) -> impl Iterator<Item = (&Entry, &OrderDraft)> {
        let mine = self.journal.entries().iter();
        let mine = mine.filter(|e| Some(e.account) == self.account);
        mine.filter_map(|e| Some((e, e.order()?)))
    }

    /// Why real orders can't be sent at all.
    fn no_live(&self) -> Option<String> {
        if self.connected_client().is_none() {
            return Some(self.no_connection());
        }
        if self.account.is_none() {
            return Some("주문할 수 있는 계좌가 없습니다.".into());
        }
        self.journal.has_gap(self.now()).then(|| {
            "주문 기록이 손상되어 오늘 보낸 금액을 알 수 없습니다. 다음 오전 8시부터 실거래를 \
             다시 쓸 수 있습니다."
                .into()
        })
    }

    // --- Sending --------------------------------------------------------------

    pub(super) fn confirm(&mut self, id: TicketId) {
        let mut all = self.desk.held.iter();
        let Some(at) = all.position(|held| held.value.ticket.id == id) else {
            let why = "이미 보냈거나 지난 주문 확인입니다. 주문 내역을 확인해 주세요.";
            return self.problem(NOT_SENT, why);
        };
        let held = self.desk.held.remove(at);
        let age = held.age();
        let held = held.value;
        if held.era != self.desk.era {
            let why = "확인하는 사이에 거래 모드나 계좌, 연결이 바뀌었습니다. 다시 확인해 주세요.";
            return self.problem(NOT_SENT, why);
        }
        if age >= self.setup.pace.ticket {
            let why = "주문 확인 시간이 지났습니다. 가격이 달라졌을 수 있으니 다시 확인해 주세요.";
            return self.problem(NOT_SENT, why);
        }
        if let Some(why) = held.ticket.blocks.first() {
            return self.problem(NOT_SENT, why);
        }
        // Prices, limits and other orders may have changed since.
        let verdict = self.assess(&held.ticket.draft, held.look.as_ref());
        if let Some(why) = verdict.blocks.first() {
            return self.problem(NOT_SENT, why);
        }
        if verdict.is_large && !held.is_large {
            let why = "그사이 주문 금액이 1억 원을 넘었습니다. 다시 확인해 주세요.";
            return self.problem(NOT_SENT, why);
        }
        match held.ticket.mode {
            TradeMode::Paper => self.place_on_paper(&held.ticket),
            TradeMode::Live => self.send_order(held.ticket, &verdict),
        }
    }

    fn place_on_paper(&mut self, ticket: &Ticket) {
        let now = self.now();
        let (ledger, market, stale) = self.paper_parts();
        let Some(offer) = market.offer(&ticket.draft.symbol) else {
            return self.problem(NOT_SENT, "현재가를 확인하지 못했습니다.");
        };
        let (id, fill) = ledger.place(&ticket.draft, &ticket.name, None, now, &offer);
        let refusal = ledger.refusal(&id);
        stale.orders = true;
        stale.paper = true;
        stale.ledger = true;
        let text = describe(&ticket.name, &ticket.draft);
        match (refusal, fill) {
            (Some(why), _) => self.problem("모의 주문이 거부됨", &why),
            (None, Some(fill)) => self.tell_fill(&fill),
            (None, None) => self.done("모의 주문 접수", &text),
        }
    }

    fn tell_fill(&self, fill: &Fill) {
        let text = format!(
            "{} {} {}주, 평균 {}",
            fill.name,
            side_word(fill.side),
            grouped(fill.shares),
            money(fill.price, fill.currency)
        );
        self.done("모의 체결", &text);
    }

    fn send_order(&mut self, ticket: Ticket, verdict: &Verdict) {
        let (client, rate) = (self.connected_client(), self.rate_of(ticket.currency));
        let (Some(client), Some(account), Some(won), Some(rate)) =
            (client, self.account, verdict.won, rate)
        else {
            return self.problem(NOT_SENT, "잠시 후 다시 확인해 주세요.");
        };
        let draft = ticket.draft;
        let key = new_key();
        let call = order_call(&draft, &key, verdict.is_large, account);
        let entry = Entry {
            key: key.clone(),
            account,
            at: self.now(),
            name: ticket.name,
            rule: None,
            rate,
            counted: match draft.side {
                Side::Buy => won,
                Side::Sell => Decimal::ZERO,
            },
            what: What::Order(draft),
            fate: Fate::Sending,
            is_over: false,
            is_unwanted: false,
            note: None,
        };
        // Without this the order isn't sent: nobody would know of it after a crash.
        if let Err(why) = self.journal.add(entry) {
            return self.problem(NOT_SENT, &why);
        }
        self.stale.orders = true;
        self.dispatch(client, call, "orderId", move |core, outcome, is_stopped| {
            core.order_answered(&key, outcome, is_stopped);
        });
    }

    fn order_answered(&mut self, key: &str, outcome: Outcome, is_stopped: bool) {
        let now = self.now();
        let Some(entry) = self.journal.get(key).cloned() else {
            return;
        };
        let text = self.text_of(&entry);
        let over = |e: &mut Entry, fate, failure: &Failure| {
            e.fate = fate;
            e.counted = Decimal::ZERO;
            e.is_over = true;
            e.note = Some(failure.text());
        };
        self.journal.change(key, now, |e| match &outcome {
            Outcome::Accepted(id) => e.fate = Fate::Accepted(id.clone()),
            Outcome::Refused(failure) => over(e, Fate::Refused, failure),
            Outcome::Unsent(failure) => over(e, Fate::Unsent, failure),
            Outcome::Unknown => {
                e.fate = Fate::Unknown;
                e.is_unwanted |= is_stopped;
            }
        });
        if outcome == Outcome::Unknown {
            self.doubts.insert(key.into(), now);
        }
        match outcome {
            Outcome::Accepted(id) if is_stopped => self.cancel_unwanted(&id, entry.account, text),
            Outcome::Accepted(_) => self.done("주문 접수", &text),
            Outcome::Refused(failure) => {
                self.problem("주문이 거부됨", &format!("{text}: {}", failure.text()));
            }
            Outcome::Unsent(failure) => {
                self.problem(NOT_SENT, &format!("{text}: {}", failure.text()));
            }
            Outcome::Unknown => {
                let why = format!(
                    "{text}: 응답이 오지 않아 접수되었는지 알 수 없습니다. 같은 주문을 다시 내지 \
                     말고 토스증권 앱에서 주문 내역을 확인해 주세요. 확인되면 이 앱에도 표시합니다."
                );
                self.problem("주문 접수를 확인하지 못함", &why);
            }
        }
        self.stale.orders = true;
        self.hurry(&[Task::Orders, Task::Holdings, Task::Cash]);
    }

    /// An order that arrived although everything was stopped meanwhile.
    fn cancel_unwanted(&mut self, id: &str, account: i64, text: String) {
        let Some(client) = self.connected_client() else {
            let why = format!("{text}: 토스증권 앱에서 직접 취소해 주세요.");
            return self.problem(NOT_CANCELED, &why);
        };
        self.take_back(client, id, account, move |core, undone| match undone {
            Undone::Done => {
                let text = format!("{text}: 전체 중지 전에 보낸 주문의 취소를 요청했습니다.");
                core.inform("주문 취소 요청", &text);
            }
            Undone::Over(failure) | Undone::Failed(failure) => {
                let why = format!(
                    "{text}: {} 토스증권 앱에서 주문 내역을 확인해 주세요.",
                    failure.text()
                );
                core.problem(NOT_CANCELED, &why);
            }
        });
    }

    /// Asks the broker to cancel an order. `then` gets to know whether it has taken the
    /// request. What came of it is in the next lists.
    fn take_back(
        &mut self,
        client: Arc<Client>,
        id: &str,
        account: i64,
        then: impl FnOnce(&mut Self, Undone) + Send + 'static,
    ) {
        self.real.canceling.insert(id.into(), None);
        self.stale.orders = true;
        let (call, id) = (cancel_call(id, account), id.to_owned());
        self.undo(client, call, move |core, undone| {
            if undone == Undone::Done {
                let now = core.now();
                core.real.canceling.insert(id, Some(now));
            } else {
                core.real.canceling.remove(&id);
            }
            then(core, undone);
            core.stale.orders = true;
            core.hurry(&[Task::Orders, Task::Cash]);
        });
    }

    fn text_of(&self, entry: &Entry) -> String {
        match entry.order() {
            Some(draft) => describe(&entry.name, draft),
            None => entry.name.clone(),
        }
    }

    // --- Canceling ------------------------------------------------------------

    pub(super) fn cancel(&mut self, id: &str) {
        let (ledger, _, stale) = self.paper_parts();
        if ledger.orders.iter().any(|o| o.id == id) {
            let result = ledger.cancel(id);
            stale.orders = true;
            stale.paper = true;
            stale.ledger = true;
            return match result {
                Ok(()) => {}
                Err(why) => self.problem(NOT_CANCELED, why),
            };
        }
        if self.journal.get(id).is_some() {
            let why = "접수되었는지 확인하지 못한 주문입니다. 확인되면 취소할 수 있습니다. 급하면 \
                       토스증권 앱에서 취소해 주세요.";
            return self.problem(NOT_CANCELED, why);
        }
        let sent = self.journal.of(id).filter(|e| !e.is_over);
        let listed = self.real.orders.iter().find(|o| o.id == id);
        let account = sent.map(|e| e.account).or(self.account);
        let is_open = match listed {
            Some(order) => order.state.is_open(),
            None => sent.is_some(),
        };
        let (true, Some(account)) = (is_open, account) else {
            return self.problem(NOT_CANCELED, "없거나 이미 끝난 주문입니다.");
        };
        let Some(client) = self.connected_client() else {
            let why = format!(
                "{} 급하면 토스증권 앱에서 취소해 주세요.",
                self.no_connection()
            );
            return self.problem(NOT_CANCELED, &why);
        };
        self.take_back(client, id, account, |core, undone| {
            // That it is canceled is told once it is.
            if let Undone::Over(failure) | Undone::Failed(failure) = undone {
                core.problem(NOT_CANCELED, &failure.text());
            }
        });
    }

    // --- Modes and limits -----------------------------------------------------

    pub(super) fn choose_mode(&mut self, mode: TradeMode) {
        if mode == TradeMode::Paper {
            return self.go_paper();
        }
        if let Some(why) = self.no_live() {
            self.problem("실거래를 켤 수 없음", &why);
        } else if self.mode != mode {
            self.mode = mode;
            self.desk.void();
        }
        self.tell(Event::Mode(self.mode));
    }

    /// Always possible.
    pub(super) fn go_paper(&mut self) {
        if self.mode != TradeMode::Paper {
            self.mode = TradeMode::Paper;
            self.desk.void();
        }
        self.tell(Event::Mode(TradeMode::Paper));
    }

    pub(super) fn set_limits(&mut self, limits: Limits) {
        if limits.per_order.is_sign_negative() || limits.per_day.is_sign_negative() {
            self.problem("한도를 바꾸지 않음", "한도는 0원 이상으로 입력해 주세요.");
        } else if self.settings.limits != limits {
            self.settings.limits = limits;
            self.save_settings();
            self.compare_rules();
        }
        self.tell(Event::Limits(self.settings.limits.clone()));
    }

    pub(super) fn reset_paper(&mut self) {
        let now = self.now();
        let (ledger, _, stale) = self.paper_parts();
        ledger.reset();
        super::rules::pause_all(ledger, now, "모의투자를 초기화해 멈췄습니다.");
        stale.orders = true;
        stale.rules = true;
        stale.paper = true;
        stale.ledger = true;
        self.done(
            "모의투자 초기화",
            "모의 잔고를 처음 금액으로 되돌리고 모의 규칙을 모두 멈췄습니다.",
        );
    }

    /// Nothing leaves any more, and what has left is taken back as far as possible.
    pub(super) fn stop_all(&mut self) {
        self.halts.fetch_add(1, Ordering::SeqCst);
        self.stops += 1;
        self.go_paper();
        self.desk.void();
        let now = self.now();
        for ledger in [&mut self.samples, &mut self.paper] {
            super::rules::pause_all(ledger, now, "전체 중지로 멈췄습니다.");
        }
        self.save(super::SAMPLES, &self.samples);
        self.save(super::PAPER, &self.paper);
        self.stale.rules = true;

        // One for this function, so that the end is told once and last.
        let tally = Tally {
            left: 1,
            ..Tally::default()
        };
        let tally: Shared = Arc::new(Mutex::new(tally));
        self.stop_orders(&tally, now);
        self.stop_rules(&tally, now);
        self.count(&tally, |_| {});
    }

    fn stop_orders(&mut self, tally: &Shared, now: Time) {
        let entries: Vec<Entry> = self.journal.open_orders(now).cloned().collect();
        let client = self.connected_client();
        let mut lost = 0;
        for entry in entries {
            let text = self.text_of(&entry);
            let Some(id) = entry.id().map(str::to_owned) else {
                // One that is still on its way is canceled when its answer comes.
                lost += usize::from(entry.fate == Fate::Unknown);
                let change = |e: &mut Entry| e.is_unwanted = e.fate == Fate::Unknown;
                self.journal.change(&entry.key, now, change);
                continue;
            };
            let Some(client) = client.clone() else {
                whole(tally).failed.push(text);
                continue;
            };
            whole(tally).left += 1;
            let tally = tally.clone();
            self.take_back(client, &id, entry.account, move |core, undone| {
                core.count(&tally, |tally| match &undone {
                    Undone::Done => tally.orders += 1,
                    Undone::Over(failure) => {
                        tally.notes.push(format!("{text}: {}", failure.text()));
                    }
                    Undone::Failed(failure) => {
                        tally.failed.push(format!("{text} ({})", failure.text()));
                    }
                });
            });
        }
        if lost > 0 {
            whole(tally).notes.push(format!(
                "접수되었는지 확인하지 못한 주문 {lost}건은 접수된 것으로 확인되면 바로 \
                 취소합니다. 토스증권 앱에서도 확인해 주세요."
            ));
        }
        let mine = |o: &&Placed| self.journal.of(&o.id).is_some();
        let open = self.real.orders.iter().filter(|o| o.state.is_open());
        let others = open.filter(|o| !mine(o)).count();
        if others > 0 {
            whole(tally).notes.push(format!(
                "이 앱에서 내지 않은 미체결 주문 {others}건은 그대로 두었습니다."
            ));
        }
        self.stale.orders = true;
    }

    /// One thing less to wait for. The last one tells what came of everything.
    pub(super) fn count(&self, tally: &Shared, act: impl FnOnce(&mut Tally)) {
        let mut tally = whole(tally);
        act(&mut tally);
        tally.left = tally.left.saturating_sub(1);
        if tally.left > 0 {
            return;
        }
        let mut text = String::from("모의투자로 전환하고 규칙을 멈췄습니다.");
        if tally.orders > 0 {
            text += &format!(" 실거래 주문 {}건의 취소를 요청했습니다.", tally.orders);
        }
        if tally.rules > 0 {
            text += &format!(" 토스증권에 등록한 규칙 {}개를 해제했습니다.", tally.rules);
        }
        for note in &tally.notes {
            text += &format!(" {note}");
        }
        if tally.failed.is_empty() {
            return self.done("전체 중지", &text);
        }
        let failed = tally.failed.join(" / ");
        text += &format!(" 다음은 중지하지 못했으니 토스증권 앱에서 직접 취소해 주세요: {failed}");
        self.problem("일부를 중지하지 못함", &text);
    }

    // --- What the broker knows ------------------------------------------------

    pub(super) fn ask_holdings(&mut self) {
        let Some(account) = self.account else {
            return self.settle(Task::Holdings);
        };
        let call = Call::get(Group::Asset, "/api/v1/holdings").of(account);
        self.work(
            move |client| client.read(&call),
            |core, result| {
                core.real.is_known = true;
                match result {
                    Ok(holdings) => {
                        core.settle(Task::Holdings);
                        let symbols = holdings.list("items").iter();
                        let symbols = symbols.filter_map(|i| i.text("symbol"));
                        core.real.held = symbols.map(Symbol::new).collect();
                        core.real.holdings = Some((holdings, core.now()));
                        core.stale.real = true;
                        // They have names and charts as well.
                        core.hurry_new(&[Task::Listings, Task::Charts]);
                    }
                    Err(failure) => core.fail(Task::Holdings, &failure),
                }
            },
        );
    }

    /// The same as [`Self::hurry`], but only if a stock in the account is new.
    fn hurry_new(&mut self, tasks: &[Task]) {
        let listings = &self.market.listings;
        if self.real.held.iter().any(|s| !listings.contains_key(s)) {
            self.hurry(tasks);
        }
    }

    pub(super) fn ask_cash(&mut self) {
        let Some(account) = self.account else {
            return self.settle(Task::Cash);
        };
        self.work(
            move |client| {
                let cash = |currency| {
                    let call = Call::get(Group::OrderInfo, "/api/v1/buying-power");
                    let call = call.with("currency", currency).of(account);
                    Ok(client.read(&call)?.number("cashBuyingPower"))
                };
                let (krw, usd) = (cash("KRW")?, cash("USD")?);
                Ok(krw.zip(usd).map(|(krw, usd)| Money { krw, usd }))
            },
            |core, cash| match cash {
                Ok(cash) => {
                    core.settle(Task::Cash);
                    core.real.cash = Some(cash);
                    core.stale.real = true;
                }
                Err(failure) => {
                    if failure.refusal().is_some() && !failure.is_general() {
                        let was_unknown = core.real.cash.replace(None) == Some(None);
                        core.stale.real = true;
                        // The holdings don't wait for it.
                        if !was_unknown {
                            core.problem("주문 가능 금액을 불러오지 못함", &failure.text());
                        }
                    }
                    core.fail(Task::Cash, &failure);
                }
            },
        );
    }

    pub(super) fn ask_commissions(&mut self) {
        let Some(account) = self.account else {
            return self.settle(Task::Commissions);
        };
        let today = self.now().date_naive();
        self.ask(
            Task::Commissions,
            move |client| {
                let call = Call::get(Group::OrderInfo, "/api/v1/commissions");
                client.read(&call.of(account))
            },
            move |core, result| {
                let of = |country| Some((country, wire::commission(&result, country, today)?));
                let all = [Country::Us, Country::Kr].into_iter().filter_map(of);
                let all: HashMap<Country, Decimal> = all.collect();
                core.paper.commissions = all.clone();
                core.real.commissions = all;
            },
        );
    }

    pub(super) fn ask_orders(&mut self) {
        let Some(account) = self.account else {
            return self.settle(Task::Orders);
        };
        let asked = self.now();
        let today = asked.date_naive();
        let back = |days| today.checked_sub_days(Days::new(days)).unwrap_or(today);
        let open = || self.sent_orders().filter(|(e, _)| !e.is_over);
        let lost = open().filter(|(e, _)| e.is_unknown());
        let lost = lost.map(|(e, _)| e.at.date_naive()).min();
        let from = lost.map_or(back(DAYS), |day| day.min(back(DAYS)));
        let from = from.max(back(MOST_DAYS));
        let wanted = open().filter_map(|(e, _)| e.id().map(str::to_owned));
        let wanted: Vec<String> = wanted.take(20).collect();
        self.ask(
            Task::Orders,
            move |client| read_lists(client, account, from, &wanted),
            move |core, lists| core.take_orders(asked, lists),
        );
    }

    fn take_orders(&mut self, asked: Time, lists: Lists) {
        let mut all = lists.closed;
        let single = lists.single.iter().filter_map(|(_, order)| order.clone());
        for order in lists.open.into_iter().chain(single) {
            if !all.iter().any(|o| o.id == order.id) {
                all.push(order);
            }
        }
        all.sort_by_key(|o| std::cmp::Reverse(o.at));
        self.end_cancels(asked, &all);
        self.find_lost(asked, lists.is_whole, &all);
        let gone: Vec<&String> = {
            let single = lists.single.iter().filter(|(_, order)| order.is_none());
            single.map(|(id, _)| id).collect()
        };
        self.end_orders(asked, &all, &gone);
        self.real.orders = all;
        self.stale.orders = true;
    }

    /// Learns what became of the requests to cancel something.
    fn end_cancels(&mut self, asked: Time, all: &[Placed]) {
        let limit = self.span(CANCEL);
        let mut left = Vec::new();
        self.real.canceling.retain(|id, since| {
            let Some(since) = *since else {
                return true;
            };
            let mut open = all.iter().filter(|o| o.state.is_open());
            let Some(order) = open.find(|o| o.id == *id) else {
                // A list from before may have missed it.
                return asked < since;
            };
            let is_refused = order.state != OrderState::Canceling && asked - since > limit;
            if is_refused {
                left.push(order);
            }
            !is_refused
        });
        for order in left {
            let text = describe(&self.market.name(&order.symbol), &drafted(order));
            let why = format!(
                "{text}: 거래소가 취소를 받아들이지 않아 주문이 그대로 남아 있습니다. 다시 \
                 취소하거나 토스증권 앱에서 확인해 주세요."
            );
            self.problem(NOT_CANCELED, &why);
        }
    }

    /// Looks for orders whose answer was lost.
    fn find_lost(&mut self, asked: Time, is_whole: bool, all: &[Placed]) {
        let lost: Vec<Entry> = {
            let lost = self.sent_orders().map(|(e, _)| e);
            lost.filter(|e| e.fate == Fate::Unknown).cloned().collect()
        };
        for entry in lost {
            let Some(draft) = entry.order() else { continue };
            let text = self.text_of(&entry);
            let free = all.iter().filter(|o| self.journal.of(&o.id).is_none());
            let found = free.filter(|o| is_it(o, &entry, draft));
            let count = found.clone().count();
            // Whoever has ordered the same again elsewhere did so after this one.
            if let Some(first) = found.min_by_key(|o| o.at) {
                let id = first.id.clone();
                self.journal
                    .change(&entry.key, asked, |e| e.fate = Fate::Accepted(id));
                let text = format!("{text}: 접수된 것을 확인했습니다.");
                self.tell_found("주문", &text, count);
            } else if is_whole && self.is_late(&entry.key, asked) {
                let note = "토스증권에 접수되지 않은 것을 확인했습니다.";
                self.journal.change(&entry.key, asked, |e| {
                    e.fate = Fate::Unsent;
                    e.counted = Decimal::ZERO;
                    e.is_over = true;
                    e.note = Some(note.into());
                });
                self.inform("주문 확인", &format!("{text}: {note}"));
            }
        }
    }

    /// That something without an answer is there after all, and maybe more than once.
    pub(super) fn tell_found(&self, what: &str, text: &str, count: usize) {
        if count < 2 {
            return self.inform(&format!("{what} 확인"), text);
        }
        let text = format!(
            "{text} 그런데 내용이 같은 {what}이 모두 {count}건입니다. 필요하지 않은 것은 취소해 \
             주세요."
        );
        self.problem(&format!("같은 {what}이 여러 건 있음"), &text);
    }

    /// Whether a list from this moment has to have everything that was sent with this key.
    /// Requests can take a while, and after a start nobody knows when the last one left.
    pub(super) fn is_late(&mut self, key: &str, asked: Time) -> bool {
        let now = self.now();
        let since = *self.doubts.entry(key.into()).or_insert(now);
        asked - since > self.span(ARRIVAL)
    }

    /// Learns what became of the orders that had arrived.
    fn end_orders(&mut self, asked: Time, all: &[Placed], gone: &[&String]) {
        let open: Vec<Entry> = {
            let open = self.sent_orders().map(|(e, _)| e);
            let open = open.filter(|e| !e.is_over && e.id().is_some());
            open.cloned().collect()
        };
        for entry in open {
            let Some(id) = entry.id() else { continue };
            let Some(order) = all.iter().find(|o| o.id == id) else {
                // An order is for one day, so after that it is over in any case.
                let is_old = asked - entry.at > chrono::Duration::days(2);
                if is_old && gone.iter().any(|g| *g == id) {
                    self.journal.change(&entry.key, asked, |e| {
                        e.is_over = true;
                        e.note = Some("토스증권 주문 내역에 없습니다.".into());
                    });
                }
                continue;
            };
            let is_auto = entry.key.starts_with(AUTO);
            let is_open = order.state.is_open();
            self.journal.change(&entry.key, asked, |e| {
                if is_auto {
                    // When the rule has ordered, not when the app has heard of it.
                    e.at = order.at;
                }
                e.is_over = !is_open;
                e.is_unwanted &= is_open;
                if !is_open && order.state != OrderState::Replaced {
                    e.counted = paid(order, &entry);
                }
            });
            if is_open && entry.is_unwanted {
                let stop = |e: &mut Entry| e.is_unwanted = false;
                self.journal.change(&entry.key, asked, stop);
                let text = self.text_of(&entry);
                self.cancel_unwanted(id, entry.account, text);
            }
            if !is_open && asked - order.at < chrono::Duration::days(1) {
                self.tell_end(&entry, order);
            }
        }
    }

    fn tell_end(&self, entry: &Entry, order: &Placed) {
        let text = self.text_of(entry);
        let filled = match order.average_fill {
            Some(price) => format!(
                "{}주, 평균 {}",
                grouped(order.filled),
                money(price, order.currency)
            ),
            None => format!("{}주", grouped(order.filled)),
        };
        match order.state {
            OrderState::Filled => self.done("체결", &format!("{text}: {filled}")),
            OrderState::Canceled if order.filled > Decimal::ZERO => {
                let text = format!("{text}: {filled}만 체결되고 나머지는 취소되었습니다.");
                self.inform("일부 체결", &text);
            }
            OrderState::Canceled => self.inform("주문 취소", &text),
            OrderState::Rejected => {
                let text = format!("{text}: 토스증권 앱에서 이유를 확인해 주세요.");
                self.problem("주문이 거부됨", &text);
            }
            _ => {}
        }
    }

    /// Takes an order into the journal that the broker has made because of a rule, so that it
    /// counts for the limits and is canceled if everything stops.
    pub(super) fn adopt(
        &mut self,
        id: &str,
        account: i64,
        draft: OrderDraft,
        rule: &str,
        (rate, counted): (Decimal, Decimal),
        is_unwanted: bool,
    ) {
        if self.journal.of(id).is_some() {
            return;
        }
        let entry = Entry {
            key: format!("{AUTO}{id}"),
            account,
            at: self.now(),
            name: self.market.name(&draft.symbol),
            what: What::Order(draft),
            rule: Some(rule.into()),
            rate,
            counted,
            fate: Fate::Accepted(id.into()),
            is_over: false,
            is_unwanted,
            note: None,
        };
        if !self.journal.keep(entry) {
            let why = "규칙이 낸 주문을 기록하지 못했습니다. 디스크 공간을 확인해 주세요.";
            self.problem("저장하지 못함", why);
        }
        self.hurry(&[Task::Orders, Task::Holdings, Task::Cash]);
    }

    /// Seconds, but faster in tests.
    pub(super) fn span(&self, seconds: u32) -> chrono::Duration {
        let span = self.setup.pace.second * seconds;
        chrono::Duration::from_std(span).unwrap_or(chrono::Duration::MAX)
    }

    // --- What is shown --------------------------------------------------------

    /// Those on paper and the real ones together, newest first.
    pub(super) fn all_orders(&self) -> Vec<Order> {
        let real = self.real.orders.iter().filter(|o| !o.is_refused_change);
        let mut all: Vec<Order> = real.map(|o| self.listed(o)).collect();
        let today = self.now() - chrono::Duration::days(1);
        for (entry, draft) in self.sent_orders() {
            let is_listed = |id: &str| self.real.orders.iter().any(|o| o.id == id);
            let (id, state, note) = match &entry.fate {
                Fate::Accepted(id) if entry.is_over || is_listed(id) => continue,
                // It isn't in the list yet.
                Fate::Accepted(id) if self.real.canceling.contains_key(id) => {
                    (id, OrderState::Canceling, None)
                }
                Fate::Accepted(id) => (id, OrderState::Pending, None),
                Fate::Sending => (&entry.key, OrderState::Pending, Some("접수하는 중")),
                Fate::Unknown => {
                    let note = "접수되었는지 확인하고 있습니다. 다시 주문하지 마세요.";
                    (&entry.key, OrderState::Unknown, Some(note))
                }
                Fate::Refused | Fate::Unsent if entry.at < today => continue,
                Fate::Refused | Fate::Unsent => (&entry.key, OrderState::Rejected, None),
            };
            all.push(Order {
                id: id.clone(),
                mode: TradeMode::Live,
                symbol: draft.symbol.clone(),
                name: entry.name.clone(),
                side: draft.side,
                price: draft.price,
                size: draft.size,
                currency: draft.symbol.country().currency(),
                state,
                filled: Decimal::ZERO,
                average_fill: None,
                at: entry.at,
                rule: entry.rule.clone(),
                note: entry.note.clone().or(note.map(Into::into)),
            });
        }
        all.extend(self.ledger().orders.iter().cloned());
        all.sort_by_key(|o| std::cmp::Reverse(o.at));
        let mut count = 0;
        all.retain(|o| {
            count += usize::from(!o.state.is_open());
            o.state.is_open() || count <= SHOWN
        });
        all
    }

    fn listed(&self, order: &Placed) -> Order {
        let entry = self.journal.of(&order.id);
        let is_leaving = order.state.is_open() && self.real.canceling.contains_key(&order.id);
        Order {
            id: order.id.clone(),
            mode: TradeMode::Live,
            symbol: order.symbol.clone(),
            name: self.market.name(&order.symbol),
            side: order.side,
            price: order.price,
            size: order.size,
            currency: order.currency,
            state: match is_leaving {
                true => OrderState::Canceling,
                false => order.state,
            },
            filled: order.filled,
            average_fill: order.average_fill,
            at: order.at,
            rule: entry.and_then(|e| e.rule.clone()),
            note: match entry {
                Some(entry) => entry.note.clone(),
                None => Some("다른 곳에서 낸 주문".into()),
            },
        }
    }

    pub(super) fn paper_portfolio(&self) -> Portfolio {
        let origin = match self.is_sample {
            true => Origin::Sample,
            false => Origin::Live,
        };
        let quotes = &self.market.quotes;
        self.ledger().portfolio(quotes, self.usd_krw(), origin)
    }

    pub(super) fn real_portfolio(&self) -> Option<Portfolio> {
        let (holdings, at) = self.real.holdings.as_ref()?;
        let cash = self.real.cash?;
        Some(wire::portfolio(holdings, cash, self.usd_krw(), *at))
    }

    /// What a new price means for everything on paper.
    pub(super) fn on_price(&mut self, symbol: &Symbol) {
        let (ledger, market, stale) = self.paper_parts();
        stale.paper |= ledger.held(symbol) > Decimal::ZERO;
        let Some(offer) = market.offer(symbol) else {
            return;
        };
        ledger.see(symbol, offer.price);
        let fills = ledger.work(symbol, &offer);
        if !fills.is_empty() {
            stale.orders = true;
            stale.paper = true;
            stale.ledger = true;
        }
        for fill in &fills {
            self.tell_fill(fill);
        }
        self.run_price_rules(symbol);
    }

    /// What depends on the time only.
    pub(super) fn look_at_the_clock(&mut self) {
        let now = self.now();
        if !self.is_sample {
            self.show_hours(now);
            if self.paper.expire(now) {
                self.stale.orders = true;
                self.stale.paper = true;
                self.stale.ledger = true;
            }
        }
        self.end_rules(now);
        self.run_daily_rules(now);
    }

    /// Won for a dollar when a rule was registered, or now.
    pub(super) fn rate_for(&self, currency: Currency) -> Decimal {
        let known = self.rate_of(currency).or(self.usd_krw());
        known.unwrap_or_default()
    }
}

pub(super) fn whole(tally: &Shared) -> std::sync::MutexGuard<'_, Tally> {
    tally.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Tally {
    /// Something else that has to be waited for.
    pub fn expect(&mut self) {
        self.left += 1;
    }

    pub fn rule_ended(&mut self) {
        self.rules += 1;
    }

    pub fn failed(&mut self, what: String) {
        self.failed.push(what);
    }

    pub fn note(&mut self, what: String) {
        self.notes.push(what);
    }
}
