//! Rules that trade by themselves: what is wrong with one, how the broker is told about it,
//! how its lists are read, and when a rule on paper is due.
//!
//! Prices are watched by conditional orders of the broker and daily averages by its
//! strategies. A strategy runs again every day, so each one also checks that the number of
//! shares is still what it was when the rule was made: after its order it isn't. One that
//! buys at the market price checks that price, too.

use chrono::{Days, Months, NaiveDate};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, dec};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vs_core::{Country, OrderPrice, RuleDraft, RuleState, Side, Symbol, Time, Trigger, tr, trf};

use crate::check::bad_price;
use crate::client::{Call, encoded};
use crate::failure::Failure;
use crate::limiter::Group;
use crate::signals::{Averages, rsi};
use crate::ticks::Scale;
use crate::wire::{Fields, counted, money, number, shares, side, side_name, side_word};

/// What the broker may charge more for a market order than the price that starts it.
const MARGIN: Decimal = dec!(1.01);
/// How far a daily rule that buys at the market price follows the one of its start. Its signal
/// may come months later, and so much of the limits is kept free for it all the time.
const ROOM: Decimal = dec!(1.3);
/// How far above the price that starts it a purchase "at the market price" may go. Enough for an
/// ordinary rise within seconds, while a Korean limit much higher would be above what the exchange
/// takes on a day on which the price has risen a lot already.
const LEEWAY: Decimal = dec!(1.05);
/// How much a dollar may cost more until a rule orders, for what the user is told. A rule can wait
/// for a year.
const RATE_ROOM: Decimal = dec!(1.1);
/// How far a Korean price moves in a day at most.
const RANGE: Decimal = dec!(0.3);
/// An RSI needs five times as many days.
const LONGEST_RSI: u16 = 200;

/// How the broker knows a rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Remote {
    Conditional(String),
    Strategy(String),
}

impl Remote {
    pub fn of(trigger: Trigger, id: String) -> Self {
        if trigger.is_daily() {
            Self::Strategy(id)
        } else {
            Self::Conditional(id)
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Self::Conditional(id) | Self::Strategy(id) => id,
        }
    }

    /// Whether the broker says with this that it doesn't know it.
    pub fn is_missing(&self, failure: &Failure) -> bool {
        failure.is(match self {
            Self::Conditional(_) => "conditional-order-not-found",
            Self::Strategy(_) => "strategy-not-found",
        })
    }

    fn path(&self) -> String {
        match self {
            Self::Conditional(id) => format!("/api/v1/conditional-orders/{}", encoded(id)),
            Self::Strategy(id) => format!("/api/v1/strategies/{}", encoded(id)),
        }
    }

    pub fn deletion(&self, account: i64) -> Call {
        let group = match self {
            Self::Conditional(_) => Group::Conditional,
            Self::Strategy(_) => Group::Strategy,
        };
        Call::delete(group, self.path()).of(account)
    }

    /// Its own page, which also has what the lists leave out.
    pub fn page(&self, account: i64) -> Call {
        Call::get(self.history(), self.path()).of(account)
    }

    /// What a strategy has done so far, the newest first.
    pub fn runs(&self, account: i64) -> Call {
        let call = Call::get(self.history(), format!("{}/runs", self.path()));
        call.of(account).with("limit", "100")
    }

    fn history(&self) -> Group {
        match self {
            Self::Conditional(_) => Group::ConditionalHistory,
            Self::Strategy(_) => Group::StrategyHistory,
        }
    }
}

/// Why a rule can't be made like this. `today` is the trading day of its market.
pub fn bad_rule(
    draft: &RuleDraft,
    scale: Scale,
    today: NaiveDate,
    price: Option<Decimal>,
    is_live: bool,
) -> Option<String> {
    let currency = draft.symbol.country().currency();
    let name = draft.name.trim();
    if name.is_empty() {
        return Some(tr!("규칙 이름을 입력해 주세요.", "Enter a name for the rule.").into());
    }
    if name.chars().count() > 100 {
        return Some(
            tr!(
                "규칙 이름은 100자까지 쓸 수 있습니다.",
                "The name of a rule can have 100 characters at most."
            )
            .into(),
        );
    }
    let is_whole = draft.quantity.fract().is_zero();
    if draft.quantity <= Decimal::ZERO || !is_whole || draft.quantity > dec!(1_000_000_000) {
        return Some(
            tr!(
                "수량을 1주 단위로 입력해 주세요.",
                "Enter the quantity in whole shares."
            )
            .into(),
        );
    }
    let last = today.checked_add_months(Months::new(12));
    if draft.until < today || last.is_some_and(|last| draft.until > last) {
        return Some(
            tr!(
                "기한은 오늘부터 1년 안으로 정해 주세요.",
                "Choose an end date within 1 year from today."
            )
            .into(),
        );
    }
    let wrong = |price| bad_price(price, scale, currency, (None, None));
    let limit = limit_of(draft.price);
    if let Some(why) = limit.and_then(wrong) {
        return Some(trf!("주문 가격: {why}", "Order price: {why}"));
    }
    match draft.trigger {
        Trigger::PriceAtMost(at) | Trigger::PriceAtLeast(at) => {
            wrong(at).map(|why| trf!("조건 가격: {why}", "Trigger price: {why}"))
        }
        Trigger::Bracket {
            stop_loss,
            take_profit,
        } => {
            if draft.side == Side::Buy {
                return Some(
                    tr!(
                        "손절·익절 규칙은 매도만 할 수 있습니다.",
                        "Stop-loss and take-profit rules can only sell."
                    )
                    .into(),
                );
            }
            if let Some(why) = wrong(stop_loss).or_else(|| wrong(take_profit)) {
                return Some(trf!("조건 가격: {why}", "Trigger price: {why}"));
            }
            if stop_loss >= take_profit {
                return Some(
                    tr!(
                        "손절 가격은 익절 가격보다 낮아야 합니다.",
                        "The stop-loss price must be lower than the take-profit price."
                    )
                    .into(),
                );
            }
            // Above the price that starts it an order would wait, while the other one of the two
            // is gone.
            match (limit, draft.profit_limit) {
                (Some(loss), _) if loss > stop_loss => Some(
                    tr!(
                        "손절 주문 가격은 손절 가격과 같거나 낮아야 합니다.",
                        "The order price of the stop-loss must be at or below the \
                         stop-loss price."
                    )
                    .into(),
                ),
                (Some(_), None) => Some(
                    tr!(
                        "익절 주문 가격을 입력해 주세요.",
                        "Enter the order price of the take-profit."
                    )
                    .into(),
                ),
                (Some(_), Some(profit)) if profit > take_profit => Some(
                    tr!(
                        "익절 주문 가격은 익절 가격과 같거나 낮아야 합니다.",
                        "The order price of the take-profit must be at or below the \
                         take-profit price."
                    )
                    .into(),
                ),
                (Some(_), Some(profit)) => wrong(profit)
                    .map(|why| trf!("익절 주문 가격: {why}", "Take-profit order price: {why}")),
                (None, _) if is_live => Some(
                    tr!(
                        "토스증권은 손절·익절 조건주문을 지정가로만 받습니다. 손절과 익절의 주문 \
                     가격을 입력해 주세요.",
                        "Toss Securities only takes limit orders for stop-loss and \
                         take-profit. Enter the order prices of both."
                    )
                    .into(),
                ),
                (None, _) => None,
            }
        }
        Trigger::GoldenCross { short, long } | Trigger::DeadCross { short, long } => {
            let is_right = short >= 2 && short < long && long <= 1000;
            (!is_right).then(|| {
                tr!(
                    "이동평균 기간은 2일에서 1000일 사이로, 짧은 쪽을 먼저 입력해 주세요.",
                    "The moving averages must be between 2 and 1000 days, with the \
                     shorter one first."
                )
                .into()
            })
        }
        Trigger::RsiAtMost { period, value } | Trigger::RsiAtLeast { period, value } => {
            if !(2..=LONGEST_RSI).contains(&period) {
                return Some(trf!(
                    "RSI 기간은 2일에서 {LONGEST_RSI}일 사이여야 합니다.",
                    "The RSI period must be between 2 and {LONGEST_RSI} days."
                ));
            }
            let is_right = value > Decimal::ZERO && value < dec!(100);
            (!is_right).then(|| {
                tr!(
                    "RSI 기준은 0과 100 사이여야 합니다.",
                    "The RSI level must be between 0 and 100."
                )
                .into()
            })
        }
    }
    .or_else(|| {
        // The broker refuses it as well, and has no way to say which direction was meant.
        let why = met(draft.trigger, price?, currency)?;
        Some(trf!(
            "이미 조건을 충족합니다 ({why}). 조건을 다시 정해 주세요.",
            "The condition is already met ({why}). Set another condition."
        ))
    })
}

/// What is good to know about the order of a rule before it starts.
pub fn warnings(draft: &RuleDraft) -> Vec<String> {
    match (draft.trigger, draft.price) {
        (_, OrderPrice::Market) => {
            vec![tr!("시장가 주문은 표시된 금액과 다르게 체결될 수 있습니다.", "A market order may be filled for a different amount than shown.").into()]
        }
        // The documents only promise that the other end goes, not that it comes back.
        (Trigger::Bracket { .. }, OrderPrice::Limit(_)) => vec![
            tr!("한쪽 조건이 맞으면 다른 쪽은 취소됩니다. 지정가라서 그 주문이 체결되지 않으면 손절이나 \
             익절 없이 보유하게 됩니다.", "When one condition is met, the other one is canceled. These are limit \
                 orders, so if that order isn't filled, you hold the shares without a \
                 stop-loss or take-profit.")
                .into(),
        ],
        _ => Vec::new(),
    }
}

/// What else is good to know before a rule starts at the broker. `held` is what its strategy would
/// check, `cap` the highest price at which it buys, and `others` is how many daily rules for the
/// same stock there are.
pub fn live_warnings(
    draft: &RuleDraft,
    held: Decimal,
    cap: Option<Decimal>,
    others: usize,
) -> Vec<String> {
    let mut all = Vec::new();
    let currency = draft.symbol.country().currency();
    if draft.trigger.is_daily() {
        all.push(trf!(
            "보유 수량이 지금({})과 달라지면 이 규칙은 주문하지 않습니다. 직접 거래했거나 같은 \
             종목의 다른 규칙이 먼저 주문한 경우도 같습니다.",
            "If the number of shares you hold changes from now ({}), this rule \
                 doesn't order. That is also the case if you trade by hand or another \
                 rule for this stock orders first.",
            shares(held)
        ));
        // Only the app knows that it has ordered, and the strategy only how many shares there are.
        all.push(
            tr!("앱이 꺼져 있으면, 주문이 체결되지 않거나 보유 수량이 다시 지금과 같아졌을 때 또 주문할 \
             수 있습니다.", "While the app is off, it may order again if its order isn't filled or \
                 the number of shares becomes the same as now again.")
                .into(),
        );
    }
    match cap {
        Some(cap) if draft.trigger.is_daily() => all.push(trf!(
            "시장가라서 금액이 늘어날 수 있으므로, 실행할 때 현재가가 {} 이하일 때만 주문합니다. \
             금액은 최대 약 {}입니다.",
            "A market order could cost more by then, so the rule only orders at a \
                 price of {} or lower. The amount is about {} at most.",
            money(cap, currency),
            money(draft.quantity.saturating_mul(cap), currency)
        )),
        Some(cap) => all.push(trf!(
            "금액이 한도를 넘지 않도록, 시장가 대신 {}의 지정가로 주문합니다. 가격이 그보다 높으면 \
             체결되지 않을 수 있고, 남은 주문은 그날이 지나면 취소됩니다.",
            "To stay within the limits, it orders with a limit of {} instead of at \
                 the market price. Above that it may stay unfilled, and what is left of \
                 the order is canceled at the end of the day.",
            money(cap, currency)
        )),
        None => {}
    }
    if others > 0 {
        let stopped = counted(others, "other indicator rule");
        all.push(trf!(
            "이 규칙이 주문하면 보유 수량이 바뀌어 같은 종목의 다른 지표 규칙 {others}개가 멈춥니다.",
            "If this rule orders, the number of shares changes, which pauses {stopped} for this \
             stock."
        ));
    }
    all
}

/// Whether a rule buys at any price.
pub fn is_open_ended(draft: &RuleDraft) -> bool {
    (draft.side, draft.price) == (Side::Buy, OrderPrice::Market)
}

/// The highest price at which a rule still buys "at the market price": never for more than `most`,
/// and not far above the price that starts it, which is about the one of now for a daily rule.
/// Nothing for all others. A limit is enough by itself, and a sale isn't held back by a good price.
/// `highest` is what the exchange takes today, if there is such a price.
pub fn cap(
    draft: &RuleDraft,
    price: Decimal,
    most: Decimal,
    scale: Scale,
    highest: Option<Decimal>,
) -> Option<Decimal> {
    if !is_open_ended(draft) {
        return None;
    }
    let fitting = most.checked_div(draft.quantity.saturating_mul(MARGIN))?;
    let (start, top) = match draft.trigger {
        Trigger::PriceAtMost(at) | Trigger::PriceAtLeast(at) => {
            let top = at.saturating_mul(LEEWAY);
            let highest = highest.filter(|highest| at <= *highest);
            (at, highest.map_or(top, |highest| highest.min(top)))
        }
        _ => (price, price.saturating_mul(ROOM)),
    };
    let (below, _) = scale.around(fitting.min(top));
    Some(below.max(start))
}

/// Why the order of a rule may still come to more than the limits allow, as the broker doesn't ask
/// this app when it makes it. `won` is what it comes to at most as far as anybody can say now, and
/// `most` what the limits allow.
pub fn excess(draft: &RuleDraft, won: Decimal, most: Decimal) -> Option<String> {
    let (why, room) = match (draft.side, draft.symbol.country()) {
        (Side::Sell, Country::Us) => (
            tr!(
                "가격이나 환율이 오르면",
                "If the price or the exchange rate rises"
            ),
            ROOM,
        ),
        (Side::Sell, Country::Kr) => (tr!("가격이 오르면", "If the price rises"), ROOM),
        (Side::Buy, Country::Us) => (
            tr!("환율이 오르면", "If the exchange rate rises"),
            RATE_ROOM,
        ),
        (Side::Buy, Country::Kr) => return None,
    };
    let is_near = won.saturating_mul(room) > most;
    is_near.then(|| {
        let side = side_word(draft.side);
        trf!(
            "{why} {side} 금액이 한도를 넘을 수 있습니다.",
            "{why}, the {side} amount may go over the limit."
        )
    })
}

/// Limits that a Korean exchange may not take on the day on which the rule orders, as it only takes
/// those near its last close. `range` has the highest and the lowest one of today, and `price` is
/// the one of now.
pub fn out_of_range(
    draft: &RuleDraft,
    price: Option<Decimal>,
    (highest, lowest): (Option<Decimal>, Option<Decimal>),
) -> Vec<String> {
    let (Some(highest), Some(lowest)) = (highest, lowest) else {
        return Vec::new();
    };
    let profit = limit_of(draft.profit_price());
    let orders = match draft.trigger {
        Trigger::PriceAtMost(at) | Trigger::PriceAtLeast(at) => {
            vec![("", Some(at), limit_of(draft.price))]
        }
        Trigger::Bracket {
            stop_loss,
            take_profit,
        } => vec![
            (
                tr!("손절 ", "stop-loss "),
                Some(stop_loss),
                limit_of(draft.price),
            ),
            (tr!("익절 ", "take-profit "), Some(take_profit), profit),
        ],
        _ => vec![("", price, limit_of(draft.price))],
    };
    let check = |(what, start, limit): (&str, Option<Decimal>, Option<Decimal>)| {
        let (start, limit) = (start?, limit?);
        // If it can't order today, the day on which it does has another range, but the price that
        // starts it is in there.
        let bottom = match start >= lowest {
            true => lowest,
            false => start * (Decimal::ONE - RANGE),
        };
        let top = match start <= highest {
            true => highest,
            false => start.saturating_mul(Decimal::ONE + RANGE),
        };
        let (bound, word, than) = if limit < bottom {
            (lowest, tr!("하한가", "lower limit"), tr!("낮", "below"))
        } else if limit > top {
            (highest, tr!("상한가", "upper limit"), tr!("높", "above"))
        } else {
            return None;
        };
        let currency = draft.symbol.country().currency();
        let then = match draft.side {
            Side::Buy => tr!("사지", "buy"),
            Side::Sell => tr!("팔지", "sell"),
        };
        Some(trf!(
            "{what}주문 가격 {}이 오늘 {word} {}보다 {than}습니다. 조건이 맞는 날에도 그러면 거래소가 \
             주문을 받지 않아 {then} 못합니다.",
            "The {what}order price {} is {than} today's {word} {}. If that is still so on the day \
             the condition is met, the exchange doesn't take the order, and it can't {then}.",
            money(limit, currency),
            money(bound, currency)
        ))
    };
    orders.into_iter().filter_map(check).collect()
}

fn limit_of(price: OrderPrice) -> Option<Decimal> {
    match price {
        OrderPrice::Limit(price) => Some(price),
        OrderPrice::Market => None,
    }
}

/// What the order of a rule is made for when the price is this. A bracket has two.
pub fn order_price(draft: &RuleDraft, price: Decimal) -> OrderPrice {
    match draft.trigger {
        Trigger::Bracket { take_profit, .. } if price >= take_profit => draft.profit_price(),
        _ => draft.price,
    }
}

/// What the order of a rule may be worth, in the currency of the stock. `price` is the one
/// of now, or the highest at which it buys. Of a bracket it is the larger one, which takes the
/// profit.
pub fn worth(draft: &RuleDraft, price: Option<Decimal>) -> Option<Decimal> {
    let (trigger, order) = match draft.trigger {
        Trigger::PriceAtMost(at) | Trigger::PriceAtLeast(at) => (Some(at), draft.price),
        Trigger::Bracket { take_profit, .. } => (Some(take_profit), draft.profit_price()),
        _ => (price, draft.price),
    };
    let share = match (order, draft.side) {
        (OrderPrice::Limit(limit), Side::Buy) => limit,
        // Sold at this price or better.
        (OrderPrice::Limit(limit), Side::Sell) => trigger.map_or(limit, |t| t.max(limit)),
        (OrderPrice::Market, _) => trigger? * MARGIN,
    };
    Some(draft.quantity.saturating_mul(share))
}

/// Why a rule about the price is due, if it is.
pub fn met(trigger: Trigger, price: Decimal, currency: vs_core::Currency) -> Option<String> {
    let show = |p| money(p, currency);
    let (at, is_below) = match trigger {
        Trigger::PriceAtMost(at) if price <= at => (at, true),
        Trigger::PriceAtLeast(at) if price >= at => (at, false),
        Trigger::Bracket { stop_loss, .. } if price <= stop_loss => (stop_loss, true),
        Trigger::Bracket { take_profit, .. } if price >= take_profit => (take_profit, false),
        _ => return None,
    };
    let side = if is_below {
        tr!("이하", "or lower")
    } else {
        tr!("이상", "or higher")
    };
    Some(trf!(
        "현재가 {}, 기준 {} {side}",
        "Price {}, trigger {} {side}",
        show(price),
        show(at)
    ))
}

/// How many daily closes a rule looks at, with the one of today.
pub fn needed(trigger: Trigger) -> usize {
    match trigger {
        Trigger::GoldenCross { long, .. } | Trigger::DeadCross { long, .. } => {
            usize::from(long) + 1
        }
        Trigger::RsiAtMost { period, .. } | Trigger::RsiAtLeast { period, .. } => {
            usize::from(period) * 5
        }
        _ => 0,
    }
}

/// What a daily rule says to the closes up to now, oldest first: whether it is due and what
/// it has seen. `None` if there are too few.
pub fn met_daily(trigger: Trigger, closes: &[Decimal]) -> Option<(bool, String)> {
    Some(match trigger {
        Trigger::GoldenCross { short, long } => {
            let is_met = Averages::of(closes, short.into(), long.into())?.cross_up();
            (is_met, crossed(short, long, tr!("상향", "above"), is_met))
        }
        Trigger::DeadCross { short, long } => {
            let is_met = Averages::of(closes, short.into(), long.into())?.cross_down();
            (is_met, crossed(short, long, tr!("하향", "below"), is_met))
        }
        Trigger::RsiAtMost { period, value } => {
            let now = rsi(closes, period.into())?;
            let text = trf!(
                "RSI({period}) {}, 기준 {value} 이하",
                "RSI({period}) {}, trigger {value} or lower",
                now.round_dp(1)
            );
            (now <= value, text)
        }
        Trigger::RsiAtLeast { period, value } => {
            let now = rsi(closes, period.into())?;
            let text = trf!(
                "RSI({period}) {}, 기준 {value} 이상",
                "RSI({period}) {}, trigger {value} or higher",
                now.round_dp(1)
            );
            (now >= value, text)
        }
        _ => return None,
    })
}

fn crossed(short: u16, long: u16, direction: &str, is_met: bool) -> String {
    let (end, verb) = match is_met {
        true => ("돌파", "crossed"),
        false => ("돌파 없음", "hasn't crossed"),
    };
    trf!(
        "{short}일선의 {long}일선 {direction} {end}",
        "{short}-day average {verb} {direction} the {long}-day average"
    )
}

/// How a rule is described in a sentence, for messages and the history.
pub fn action(draft: &RuleDraft) -> String {
    format!("{} {}", side_word(draft.side), shares(draft.quantity))
}

/// What a strategy checks besides the condition of its rule. It goes on every day, but the rule
/// is for one order, and for about the amount that somebody has agreed to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guard {
    /// Whole shares at the start. Every order is for whole ones, so after the one of the rule
    /// there are more or fewer. Nothing says whether the broker counts parts of a share as well,
    /// and this way it doesn't matter.
    pub shares: Decimal,
    /// The highest price at which it buys.
    pub cap: Option<Decimal>,
}

impl Guard {
    /// `held` is how many shares there are now.
    pub fn new(held: Decimal, cap: Option<Decimal>) -> Self {
        Self {
            shares: held.floor(),
            cap,
        }
    }
}

/// The request that makes a rule at the broker, and the field of the answer with its id.
/// The guard is for a daily rule. The others are over after one order anyway.
pub fn registration(
    draft: &RuleDraft,
    key: &str,
    guard: Guard,
    is_large: bool,
    account: i64,
) -> (Call, &'static str) {
    if draft.trigger.is_daily() {
        let body = strategy(draft, key, guard, is_large);
        let call = Call::post(Group::Strategy, "/api/v1/strategies", &body);
        (call.of(account), "strategyId")
    } else {
        let body = conditional(draft, key, is_large);
        let call = Call::post(Group::Conditional, "/api/v1/conditional-orders", &body);
        (call.of(account), "conditionalOrderId")
    }
}

fn conditional(draft: &RuleDraft, key: &str, is_large: bool) -> Value {
    let leg = |at: Decimal, price: OrderPrice| {
        let mut leg = json!({
            "orderSide": side_name(draft.side),
            "triggerPrice": at.normalize().to_string(),
        });
        if let OrderPrice::Limit(price) = price {
            leg["orderPrice"] = json!(price.normalize().to_string());
        }
        leg
    };
    let mut body = json!({
        "clientOrderId": key,
        "symbol": draft.symbol.as_str(),
        "quantity": draft.quantity.normalize().to_string(),
        "orderType": order_type(draft.price),
        "expireDate": draft.until,
        "confirmHighValueOrder": is_large,
    });
    match draft.trigger {
        Trigger::Bracket {
            stop_loss,
            take_profit,
        } => {
            body["type"] = json!("OCO");
            body["first"] = leg(take_profit, draft.profit_price());
            body["second"] = leg(stop_loss, draft.price);
        }
        Trigger::PriceAtMost(at) | Trigger::PriceAtLeast(at) => {
            body["type"] = json!("SINGLE");
            body["first"] = leg(at, draft.price);
        }
        _ => {}
    }
    body
}

fn order_type(price: OrderPrice) -> &'static str {
    match price {
        OrderPrice::Limit(_) => "LIMIT",
        OrderPrice::Market => "MARKET",
    }
}

const SHARES: &str = "POSITION_QUANTITY";
const CLOSE: &str = "CLOSE_PRICE";

/// Numbers in the tree of a strategy are numbers, unlike everywhere else.
fn plain(value: Decimal) -> Value {
    if value.fract().is_zero()
        && let Some(whole) = value.to_i64()
    {
        return json!(whole);
    }
    json!(value.to_f64())
}

fn strategy(draft: &RuleDraft, key: &str, guard: Guard, is_large: bool) -> Value {
    let symbol = draft.symbol.as_str();
    let constant = |value| json!({"type": "CONST", "value": plain(value)});
    let average = |period| json!({"type": "SMA", "symbol": symbol, "period": period});
    let strength = |period| json!({"type": "RSI", "symbol": symbol, "period": period});
    let compare = |op: &str, left: Value, right: Value| json!({"type": "COMPARE", "op": op, "left": left, "right": right});
    let cross = |direction: &str, short, long| {
        json!({"type": "CROSS", "direction": direction,
            "left": average(short), "right": average(long)})
    };
    let condition = match draft.trigger {
        Trigger::GoldenCross { short, long } => cross("UP", short, long),
        Trigger::DeadCross { short, long } => cross("DOWN", short, long),
        Trigger::RsiAtMost { period, value } => compare("LTE", strength(period), constant(value)),
        Trigger::RsiAtLeast { period, value } => compare("GTE", strength(period), constant(value)),
        // Those are conditional orders.
        _ => Value::Null,
    };
    let of = |kind: &str| json!({"type": kind, "symbol": symbol});
    let next = guard.shares + Decimal::ONE;
    let mut all = vec![
        condition,
        compare("GTE", of(SHARES), constant(guard.shares)),
        compare("LT", of(SHARES), constant(next)),
    ];
    if let Some(cap) = guard.cap {
        // On the day itself that is the price of the moment.
        all.push(compare("LTE", of(CLOSE), constant(cap)));
    }
    let mut order = json!({"type": "ORDER", "side": side_name(draft.side), "symbol": symbol,
        "orderType": order_type(draft.price), "quantity": constant(draft.quantity)});
    if let OrderPrice::Limit(price) = draft.price {
        order["price"] = constant(price);
    }
    let market = match draft.symbol.country() {
        Country::Kr => "KR",
        Country::Us => "US",
    };
    json!({
        "clientStrategyId": key,
        "name": draft.name.trim(),
        "baseMarket": market,
        "endDate": draft.until,
        "confirmHighValueOrder": is_large,
        "tradingRules": {"rules": [{
            "type": "IF",
            "condition": {"type": "AND", "children": all},
            "then": [order],
        }]},
    })
}

/// A rule as the broker lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub remote: Remote,
    /// `None` if it is of a kind that this app doesn't have.
    pub draft: Option<RuleDraft>,
    /// What even the list says of a strategy: its name and its last day.
    pub label: Option<(String, NaiveDate)>,
    pub state: RuleState,
    /// Somebody has deleted it, in this app or in the one of the broker.
    pub is_deleted: bool,
    pub created: Time,
    /// Its condition is met, but the order has no id yet.
    pub is_ordering: bool,
    /// What it has ordered.
    pub orders: Vec<String>,
    /// That is the order of a bracket that takes the profit.
    pub is_profit: bool,
}

impl Listed {
    /// It won't do anything any more.
    pub fn is_over(&self) -> bool {
        !matches!(self.state, RuleState::Watching | RuleState::Paused)
    }
}

/// From the list of conditional orders. It doesn't tell in which direction the price has to
/// move, but as long as the rule waits, that follows from the price of now.
pub fn read_conditional(v: &Value, price: impl Fn(&Symbol) -> Option<Decimal>) -> Option<Listed> {
    let first = v.field("first");
    let second = v.field("second");
    let orders = [first, second].into_iter().flatten();
    let orders = orders.filter_map(|leg| leg.text("triggeredOrderId"));
    let orders: Vec<String> = orders.map(Into::into).collect();
    let end = |leg: Option<&Value>| {
        let leg = leg?;
        let has_ordered = leg.text("triggeredOrderId").is_some();
        Some((leg.number("triggerPrice")?, has_ordered))
    };
    let is_profit = match (v.text("type"), end(first), end(second)) {
        (Some("OCO"), Some(one), Some(other)) => match one.0 > other.0 {
            true => one.1,
            false => other.1,
        },
        _ => false,
    };
    let status = v.text("status").unwrap_or_default();
    let state = match status {
        "PAUSED" => RuleState::Paused,
        "ORDERED" | "COMPLETED" if !orders.is_empty() => RuleState::Done,
        // The documents don't say why one ends without an order.
        "COMPLETED" => RuleState::Failed,
        "EXPIRED" => RuleState::Expired,
        _ => RuleState::Watching,
    };
    let draft = || {
        let (first, symbol) = (first?, Symbol::new(v.text("symbol")?));
        let at = first.number("triggerPrice")?;
        let side = side(first.text("orderSide")?)?;
        let (trigger, limit, profit_limit) = match (v.text("type")?, second) {
            ("OCO", Some(second)) => {
                let other = second.number("triggerPrice")?;
                let trigger = Trigger::Bracket {
                    stop_loss: at.min(other),
                    take_profit: at.max(other),
                };
                let (loss, profit) = match at < other {
                    true => (first, second),
                    false => (second, first),
                };
                let limit = |leg: &Value| leg.number("orderPrice");
                (trigger, limit(loss), limit(profit))
            }
            (kind, _) => {
                if !matches!(kind, "SINGLE" | "OTO") {
                    return None;
                }
                let is_above = match price(&symbol) {
                    Some(now) if state == RuleState::Watching => at > now,
                    _ => side == Side::Sell,
                };
                let trigger = if is_above {
                    Trigger::PriceAtLeast(at)
                } else {
                    Trigger::PriceAtMost(at)
                };
                (trigger, first.number("orderPrice"), None)
            }
        };
        let name = match v.text("type") {
            Some("OTO") => tr!(
                "토스증권 조건주문 (체결 후 매도 이어짐)",
                "Toss Securities conditional order (sells after it is filled)"
            ),
            _ => tr!("토스증권 조건주문", "Toss Securities conditional order"),
        };
        Some(RuleDraft {
            name: name.into(),
            symbol,
            trigger,
            side,
            quantity: v.number("quantity")?,
            price: limit.map_or(OrderPrice::Market, OrderPrice::Limit),
            profit_limit,
            until: v.date("expireDate").unwrap_or(NaiveDate::MAX),
        })
    };
    Some(Listed {
        remote: Remote::Conditional(v.text("conditionalOrderId")?.into()),
        draft: draft(),
        label: None,
        state,
        // Those just disappear.
        is_deleted: false,
        created: v.time("createdAt")?,
        is_ordering: matches!(status, "ORDERING" | "ORDERED") && orders.is_empty(),
        orders,
        is_profit,
    })
}

/// From the list of strategies, or with its rules from its own page.
pub fn read_strategy(v: &Value) -> Option<Listed> {
    Some(Listed {
        remote: Remote::Strategy(v.text("strategyId")?.into()),
        draft: read_tree(v).map(|(draft, _)| draft),
        label: v.text("name").map(Into::into).zip(v.date("endDate")),
        state: match v.text("status").unwrap_or_default() {
            "PAUSED" => RuleState::Paused,
            "FINISHED" | "DELETED" => RuleState::Expired,
            _ => RuleState::Watching,
        },
        is_deleted: v.text("status") == Some("DELETED"),
        created: v.time("createdAt")?,
        // Its runs say that.
        is_ordering: false,
        orders: Vec::new(),
        is_profit: false,
    })
}

/// What keeps a strategy from ordering more than once and for more than was agreed to. `None` if
/// nothing does, as with those of older versions, or if it can't be read.
pub fn read_guard(v: &Value) -> Option<Guard> {
    let (draft, checks) = read_tree(v)?;
    let at = |kind: &str, op: &str| {
        let check = checks.iter().find(|c| (c.kind, c.op) == (kind, op));
        check.map(|c| c.value)
    };
    let (shares, next) = (at(SHARES, "GTE")?, at(SHARES, "LT")?);
    let cap = at(CLOSE, "LTE");
    let is_open = (draft.side, draft.price) == (Side::Buy, OrderPrice::Market);
    let is_enough = next - shares == Decimal::ONE && (cap.is_some() || !is_open);
    is_enough.then_some(Guard { shares, cap })
}

/// A comparison that a strategy makes besides the condition of its rule.
struct Check<'a> {
    kind: &'a str,
    op: &'a str,
    value: Decimal,
}

/// Only trees that this app could have made. Anything else would be shown wrongly.
fn read_tree(v: &Value) -> Option<(RuleDraft, Vec<Check<'_>>)> {
    fn is(node: &Value, kind: &str) -> bool {
        node.text("type") == Some(kind)
    }
    fn constant(node: &Value) -> Option<Decimal> {
        is(node, "CONST")
            .then(|| number(node.field("value")?))
            .flatten()
    }
    fn check<'a>(node: &'a Value, symbol: &str) -> Option<Check<'a>> {
        let left = node.field("left")?;
        let (kind, op) = (left.text("type")?, node.text("op")?);
        let value = constant(node.field("right")?)?;
        let is_it = is(node, "COMPARE") && left.text("symbol") == Some(symbol);
        let is_latest = left.number("offsetFromLatest").is_none_or(|n| n.is_zero());
        let is_known = is_it && is_latest && matches!(kind, SHARES | CLOSE);
        is_known.then_some(Check { kind, op, value })
    }
    fn only(list: &[Value]) -> Option<&Value> {
        match list {
            [one] => Some(one),
            _ => None,
        }
    }
    let node = only(v.field("tradingRules")?.list("rules")).filter(|n| is(n, "IF"))?;
    let order = only(node.list("then")).filter(|n| is(n, "ORDER"))?;
    if !node.list("otherwise").is_empty() {
        return None;
    }
    let condition = node.field("condition")?;
    let (condition, checks) = match condition.list("children") {
        [first, checks @ ..] if is(condition, "AND") => (first, checks),
        _ => (condition, &[][..]),
    };
    let symbol = order.text("symbol")?;
    let period = |node: &Value, kind: &str| {
        let is_latest = node.number("offsetFromLatest").is_none_or(|n| n.is_zero());
        let is_it = is(node, kind) && node.text("symbol") == Some(symbol) && is_latest;
        is_it.then(|| node.number("period")?.to_u16()).flatten()
    };
    let (left, right) = (condition.field("left")?, condition.field("right")?);
    let trigger = match (condition.text("type")?, condition.text("direction")) {
        ("CROSS", Some(direction)) => {
            let (short, long) = (period(left, "SMA")?, period(right, "SMA")?);
            match direction {
                "UP" => Trigger::GoldenCross { short, long },
                "DOWN" => Trigger::DeadCross { short, long },
                _ => return None,
            }
        }
        ("COMPARE", _) => {
            let (period, value) = (period(left, "RSI")?, constant(right)?);
            match condition.text("op")? {
                "LTE" | "LT" => Trigger::RsiAtMost { period, value },
                "GTE" | "GT" => Trigger::RsiAtLeast { period, value },
                _ => return None,
            }
        }
        _ => return None,
    };
    let checks = checks.iter().map(|node| check(node, symbol));
    let checks = checks.collect::<Option<Vec<_>>>()?;
    let draft = RuleDraft {
        name: v
            .text("name")
            .unwrap_or(tr!("토스증권 전략", "Toss Securities strategy"))
            .into(),
        symbol: Symbol::new(symbol),
        trigger,
        side: side(order.text("side")?)?,
        quantity: constant(order.field("quantity")?)?,
        price: match order.text("orderType")? {
            "MARKET" => OrderPrice::Market,
            "LIMIT" => OrderPrice::Limit(constant(order.field("price")?)?),
            _ => return None,
        },
        profit_limit: None,
        until: v.date("endDate").unwrap_or(NaiveDate::MAX),
    };
    Some((draft, checks))
}

/// What a strategy did on a day.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub date: NaiveDate,
    /// It has ordered something, or tried to.
    pub is_triggered: bool,
    /// It isn't done yet, so there may be orders whose ids aren't known.
    pub is_ordering: bool,
    pub orders: Vec<String>,
    /// Why nothing came of it.
    pub trouble: Option<String>,
}

impl Run {
    pub fn has_ordered(&self) -> bool {
        self.is_triggered && !self.orders.is_empty()
    }

    /// Whether what isn't known of it yet may still come.
    pub fn is_new(&self, today: NaiveDate) -> bool {
        today - self.date <= chrono::Duration::days(2)
    }
}

/// Newest first, without days on which nothing happened.
pub fn read_runs(result: &Value) -> Vec<Run> {
    let read = |v: &Value| {
        let reason = |v: &Value| Some(v.field("reason")?.text("message")?.to_owned());
        let status = v.text("status")?;
        let (is_triggered, is_failed) = (status == "TRIGGERED", status == "FAILED");
        let is_running = status == "RUNNING";
        if !is_triggered && !is_failed && !is_running {
            return None;
        }
        let orders = v.list("orders");
        let is_failure = |o: &&Value| o.text("status") == Some("FAILED");
        let failed = orders.iter().filter(is_failure).filter_map(reason).next();
        let is_settled = |o: &Value| is_failure(&o) || o.text("orderId").is_some();
        Some(Run {
            date: v.date("runDate")?,
            is_triggered,
            is_ordering: is_running
                || is_triggered && (orders.is_empty() || !orders.iter().all(is_settled)),
            orders: orders
                .iter()
                .filter_map(|o| o.text("orderId"))
                .map(Into::into)
                .collect(),
            trouble: reason(v).or(failed).or_else(|| {
                is_failed.then(|| tr!("이유를 알 수 없습니다", "The reason is unknown").into())
            }),
        })
    };
    result.list("runs").iter().filter_map(read).collect()
}

/// The last day on which a rule is looked at. The day itself counts.
pub fn is_over(draft: &RuleDraft, today: NaiveDate) -> bool {
    draft
        .until
        .checked_add_days(Days::new(1))
        .is_some_and(|d| today >= d)
}

#[cfg(test)]
mod tests {
    use vs_core::{Currency, Language, speak_here};

    use super::*;

    fn draft(symbol: &str, trigger: Trigger, side: Side, price: OrderPrice) -> RuleDraft {
        RuleDraft {
            name: "규칙".into(),
            symbol: Symbol::new(symbol),
            trigger,
            side,
            quantity: dec!(3),
            price,
            profit_limit: None,
            until: "2026-09-10".parse().unwrap(),
        }
    }

    fn scale(symbol: &str) -> Scale {
        Scale {
            country: Symbol::new(symbol).country(),
            is_etf: false,
        }
    }

    const GOLDEN: Trigger = Trigger::GoldenCross {
        short: 20,
        long: 60,
    };

    fn rsi_below(value: Decimal) -> Trigger {
        Trigger::RsiAtMost { period: 14, value }
    }

    fn guard(held: Decimal) -> Guard {
        Guard::new(held, None)
    }

    fn why(draft: &RuleDraft, price: Decimal, is_live: bool) -> String {
        let today = "2026-07-02".parse().unwrap();
        let scale = scale(draft.symbol.as_str());
        bad_rule(draft, scale, today, Some(price), is_live).unwrap_or_default()
    }

    #[test]
    fn a_rule_that_makes_no_sense_says_why() {
        use OrderPrice::{Limit, Market};
        use Side::{Buy, Sell};
        let at_most = |at| draft("AAPL", Trigger::PriceAtMost(at), Buy, Market);
        let bracket = |stop_loss, take_profit, price| {
            let trigger = Trigger::Bracket {
                stop_loss,
                take_profit,
            };
            let mut draft = draft("AAPL", trigger, Sell, price);
            draft.add_profit_limit();
            draft
        };
        let day = |trigger| draft("AAPL", trigger, Buy, Market);
        for (rule, expected) in [
            (at_most(dec!(190)), ""),
            (at_most(dec!(200)), "이미 조건을"),
            (at_most(dec!(190.001)), "호가 단위"),
            (at_most(dec!(-1)), "가격을 입력"),
            (bracket(dec!(190), dec!(210), Limit(dec!(189))), ""),
            (
                bracket(dec!(190), dec!(210), Limit(dec!(195))),
                "손절 가격과 같거나",
            ),
            (bracket(dec!(190), dec!(210), Market), "지정가로만"),
            (
                bracket(dec!(210), dec!(190), Limit(dec!(1))),
                "낮아야 합니다",
            ),
            (bracket(dec!(201), dec!(210), Limit(dec!(1))), "이미 조건을"),
            (day(GOLDEN), ""),
            (
                day(Trigger::GoldenCross {
                    short: 60,
                    long: 20,
                }),
                "짧은 쪽을 먼저",
            ),
            (day(Trigger::DeadCross { short: 1, long: 20 }), "2일에서"),
            (day(rsi_below(dec!(30))), ""),
            (day(rsi_below(dec!(0))), "0과 100"),
            (
                day(Trigger::RsiAtLeast {
                    period: 500,
                    value: dec!(70),
                }),
                "RSI 기간",
            ),
        ] {
            let why = why(&rule, dec!(200), true);
            assert!(
                why.contains(expected) && why.is_empty() == expected.is_empty(),
                "{rule:?}: {why}"
            );
        }
        // On paper both ends may sell at the market price.
        let rule = bracket(dec!(190), dec!(210), Market);
        assert_eq!(why(&rule, dec!(200), false), "");
        let mut rule = at_most(dec!(190));
        rule.until = "2026-07-01".parse().unwrap();
        assert!(why(&rule, dec!(200), true).contains("기한"));
        rule.until = "2027-07-03".parse().unwrap();
        assert!(why(&rule, dec!(200), true).contains("기한"));
        rule.until = "2027-07-02".parse().unwrap();
        assert_eq!(why(&rule, dec!(200), true), "");
        rule.quantity = dec!(0.5);
        assert!(why(&rule, dec!(200), true).contains("1주 단위"));
        rule.name = "  ".into();
        assert!(why(&rule, dec!(200), true).contains("이름"));
    }

    #[test]
    fn a_price_becomes_a_conditional_order() {
        let rule = draft(
            "AAPL",
            Trigger::PriceAtMost(dec!(190.50)),
            Side::Buy,
            OrderPrice::Limit(dec!(191)),
        );
        let expected = json!({"clientOrderId": "k", "symbol": "AAPL", "type": "SINGLE",
            "quantity": "3", "orderType": "LIMIT", "expireDate": "2026-09-10",
            "first": {"orderSide": "BUY", "triggerPrice": "190.5", "orderPrice": "191"},
            "confirmHighValueOrder": false});
        assert_eq!(conditional(&rule, "k", false), expected);
        let trigger = Trigger::Bracket {
            stop_loss: dec!(65_000),
            take_profit: dec!(80_000),
        };
        let price = OrderPrice::Limit(dec!(64_000));
        let mut rule = draft("005930", trigger, Side::Sell, price);
        rule.profit_limit = Some(dec!(79_900));
        let body = conditional(&rule, "k", true);
        assert_eq!(body["type"], "OCO");
        let leg = |at, price| json!({"orderSide": "SELL", "triggerPrice": at, "orderPrice": price});
        assert_eq!(body["first"], leg("80000", "79900"));
        assert_eq!(body["second"], leg("65000", "64000"));
        assert_eq!(body["confirmHighValueOrder"], true);
        // For the limits it is worth what the larger one of the two brings.
        assert_eq!(worth(&rule, None), Some(dec!(240_000)));
        let rule = draft(
            "AAPL",
            Trigger::PriceAtLeast(dec!(210)),
            Side::Sell,
            OrderPrice::Market,
        );
        let body = conditional(&rule, "k", false);
        assert_eq!(
            body["first"],
            json!({"orderSide": "SELL", "triggerPrice": "210"})
        );
    }

    #[test]
    fn a_daily_rule_becomes_a_strategy_that_orders_once() {
        let rule = draft("AAPL", GOLDEN, Side::Buy, OrderPrice::Limit(dec!(200.5)));
        let expected = json!({"clientStrategyId": "k", "name": "규칙", "baseMarket": "US",
            "endDate": "2026-09-10", "confirmHighValueOrder": false,
            "tradingRules": {"rules": [{"type": "IF",
                "condition": {"type": "AND", "children": [
                    {"type": "CROSS", "direction": "UP",
                        "left": {"type": "SMA", "symbol": "AAPL", "period": 20},
                        "right": {"type": "SMA", "symbol": "AAPL", "period": 60}},
                    {"type": "COMPARE", "op": "GTE",
                        "left": {"type": "POSITION_QUANTITY", "symbol": "AAPL"},
                        "right": {"type": "CONST", "value": 10}},
                    {"type": "COMPARE", "op": "LT",
                        "left": {"type": "POSITION_QUANTITY", "symbol": "AAPL"},
                        "right": {"type": "CONST", "value": 11}}]},
                "then": [{"type": "ORDER", "side": "BUY", "symbol": "AAPL",
                    "orderType": "LIMIT", "price": {"type": "CONST", "value": 200.5},
                    "quantity": {"type": "CONST", "value": 3}}]}]}});
        assert_eq!(strategy(&rule, "k", guard(dec!(10.5)), false), expected);
        let trigger = Trigger::RsiAtLeast {
            period: 14,
            value: dec!(70),
        };
        let rule = draft("005930", trigger, Side::Sell, OrderPrice::Market);
        let body = strategy(&rule, "k", guard(dec!(20)), false);
        assert_eq!(body["baseMarket"], "KR");
        let node = &body["tradingRules"]["rules"][0];
        let children = &node["condition"]["children"];
        assert_eq!(children[0]["op"], "GTE");
        assert_eq!(children[0]["right"]["value"], 70);
        // After the sale there are fewer shares, so it doesn't sell again the next day.
        assert_eq!(
            (&children[1]["op"], &children[1]["right"]["value"]),
            (&json!("GTE"), &json!(20))
        );
        assert!(node["then"][0].get("price").is_none());
        let rule = draft("005930", GOLDEN, Side::Buy, OrderPrice::Market);
        let guard = Guard::new(dec!(0), Some(dec!(91_000)));
        let body = strategy(&rule, "k", guard, false);
        let children = &body["tradingRules"]["rules"][0]["condition"]["children"];
        let highest = json!({"type": "COMPARE", "op": "LTE",
            "left": {"type": "CLOSE_PRICE", "symbol": "005930"},
            "right": {"type": "CONST", "value": 91_000}});
        assert_eq!(children[3], highest);
    }

    #[test]
    fn a_daily_rule_buys_up_to_a_price_that_the_limits_allow() {
        let rule = |trigger, side, price| draft("005930", trigger, side, price);
        let golden = rule(GOLDEN, Side::Buy, OrderPrice::Market);
        let korean = scale("005930");
        let most = |rule: &RuleDraft, won| cap(rule, dec!(70_000), won, korean, None);
        // Three of them and one percent more, in steps of a hundred won.
        assert_eq!(most(&golden, dec!(250_000)), Some(dec!(82_500)));
        assert_eq!(most(&golden, dec!(212_101)), Some(dec!(70_000)));
        assert_eq!(most(&golden, dec!(50_000_000)), Some(dec!(91_000)));
        let limited = OrderPrice::Limit(dec!(71_000));
        let fall = Trigger::PriceAtMost(dec!(60_000));
        for other in [
            rule(GOLDEN, Side::Buy, limited),
            rule(GOLDEN, Side::Sell, OrderPrice::Market),
            rule(fall, Side::Buy, limited),
            rule(fall, Side::Sell, OrderPrice::Market),
        ] {
            assert_eq!(most(&other, dec!(250_000)), None, "{other:?}");
        }
    }

    #[test]
    fn a_price_rule_buys_a_little_above_the_price_that_starts_it() {
        let most = |trigger, won, highest| {
            let rule = draft("005930", trigger, Side::Buy, OrderPrice::Market);
            cap(&rule, dec!(70_000), won, scale("005930"), highest)
        };
        let fall = Trigger::PriceAtMost(dec!(60_000));
        let rise = Trigger::PriceAtLeast(dec!(90_000));
        let plenty = dec!(50_000_000);
        assert_eq!(most(fall, plenty, None), Some(dec!(63_000)));
        assert_eq!(most(rise, plenty, None), Some(dec!(94_500)));
        // Three of them and one percent more.
        assert_eq!(most(rise, dec!(280_000), None), Some(dec!(92_400)));
        // The exchange takes nothing above the highest price of the day, as far as the rule can
        // order on this day at all.
        let highest = Some(dec!(91_000));
        assert_eq!(most(rise, plenty, highest), Some(dec!(91_000)));
        let later = Trigger::PriceAtLeast(dec!(100_000));
        assert_eq!(most(later, plenty, highest), Some(dec!(105_000)));
    }

    #[test]
    fn a_korean_limit_that_the_exchange_may_refuse_is_told() {
        let range = (Some(dec!(91_000)), Some(dec!(49_000)));
        let told = |rule: &RuleDraft| out_of_range(rule, Some(dec!(70_000)), range);
        let rule = |trigger, side, price: i64| {
            draft("005930", trigger, side, OrderPrice::Limit(price.into()))
        };
        let bracket = |stop_loss: i64, loss, profit: i64| {
            let trigger = Trigger::Bracket {
                stop_loss: stop_loss.into(),
                take_profit: dec!(80_000),
            };
            let mut rule = rule(trigger, Side::Sell, loss);
            rule.profit_limit = Some(profit.into());
            rule
        };
        assert_eq!(
            told(&bracket(65_000, 40_000, 80_000)),
            [
                "손절 주문 가격 40,000원이 오늘 하한가 49,000원보다 낮습니다. 조건이 맞는 날에도 \
              그러면 거래소가 주문을 받지 않아 팔지 못합니다."
            ]
        );
        assert_eq!(told(&bracket(65_000, 49_000, 80_000)), [""; 0]);
        let fall = |at: i64| Trigger::PriceAtMost(at.into());
        // That can't be today, and by then the range has moved with the price.
        assert_eq!(told(&rule(fall(45_000), Side::Sell, 44_000)), [""; 0]);
        for (rule, what) in [
            (rule(fall(45_000), Side::Sell, 31_000), "하한가 49,000원"),
            (rule(fall(60_000), Side::Buy, 95_000), "상한가 91,000원"),
            (rule(GOLDEN, Side::Buy, 48_000), "하한가 49,000원"),
            (rule(GOLDEN, Side::Sell, 92_000), "상한가 91,000원"),
        ] {
            let told = told(&rule);
            assert!(
                told.len() == 1 && told[0].contains(what),
                "{rule:?}: {told:?}"
            );
        }
        // There is no such range in America.
        let rule = bracket(65_000, 40_000, 80_000);
        assert_eq!(out_of_range(&rule, None, (None, None)), [""; 0]);
    }

    #[test]
    fn a_rule_that_may_go_beyond_the_limits_says_why() {
        let rule = |symbol, side| {
            let trigger = Trigger::PriceAtLeast(dec!(90_000));
            draft(symbol, trigger, side, OrderPrice::Market)
        };
        let why = |rule: &RuleDraft, won| excess(rule, won, dec!(1_000_000)).unwrap_or_default();
        let (korean, american) = (rule("005930", Side::Sell), rule("AAPL", Side::Sell));
        assert_eq!(
            why(&korean, dec!(800_000)),
            "가격이 오르면 매도 금액이 한도를 넘을 수 있습니다."
        );
        assert!(why(&american, dec!(800_000)).starts_with("가격이나 환율이 오르면 매도"));
        assert_eq!(why(&korean, dec!(700_000)), "");
        // What is bought has a limit, but not one in won.
        let (korean, american) = (rule("005930", Side::Buy), rule("AAPL", Side::Buy));
        assert_eq!(why(&korean, dec!(1_000_000)), "");
        assert!(why(&american, dec!(950_000)).starts_with("환율이 오르면 매수"));
        assert_eq!(why(&american, dec!(900_000)), "");
    }

    #[test]
    fn what_the_app_has_made_is_read_back_the_same() {
        for trigger in [
            GOLDEN,
            Trigger::DeadCross { short: 5, long: 20 },
            rsi_below(dec!(30.5)),
            Trigger::RsiAtLeast {
                period: 9,
                value: dec!(70),
            },
        ] {
            let rule = draft("AAPL", trigger, Side::Sell, OrderPrice::Limit(dec!(200.5)));
            let guard = guard(dec!(3.5));
            let mut body = strategy(&rule, "k", guard, false);
            body["strategyId"] = json!("s");
            body["status"] = json!("ACTIVE");
            body["createdAt"] = json!("2026-07-02T09:00:00+09:00");
            let listed = read_strategy(&body).unwrap();
            assert_eq!(listed.draft, Some(rule));
            assert_eq!(listed.state, RuleState::Watching);
            assert_eq!(read_guard(&body), Some(guard));
        }
    }

    #[test]
    fn a_strategy_that_could_order_again_is_known_by_its_checks() {
        let rule = draft("AAPL", GOLDEN, Side::Buy, OrderPrice::Market);
        let guard = Guard::new(dec!(10.5), Some(dec!(260)));
        let whole = json!({"strategyId": "s", "createdAt": "2026-07-02T09:00:00+09:00",
            "tradingRules": strategy(&rule, "k", guard, false)["tradingRules"]});
        assert_eq!(read_guard(&whole), Some(guard));
        const CHILDREN: &str = "/tradingRules/rules/0/condition/children";
        // The fewest shares, the most shares, the highest price.
        for missing in 1..=3 {
            let mut other = whole.clone();
            let children = other.pointer_mut(CHILDREN).unwrap();
            children.as_array_mut().unwrap().remove(missing);
            assert_eq!(read_guard(&other), None, "without {missing}");
            // But it can be shown.
            assert!(read_strategy(&other).unwrap().draft.is_some());
        }
    }

    #[test]
    fn a_bracket_is_read_back_with_both_of_its_prices() {
        let trigger = Trigger::Bracket {
            stop_loss: dec!(180),
            take_profit: dec!(230),
        };
        let mut rule = draft("AAPL", trigger, Side::Sell, OrderPrice::Limit(dec!(178)));
        rule.profit_limit = Some(dec!(229.5));
        let mut body = conditional(&rule, "k", false);
        body["conditionalOrderId"] = json!("c");
        body["status"] = json!("WATCHING");
        body["createdAt"] = json!("2026-07-02T09:00:00+09:00");
        // Other programs may name them the other way round.
        for _ in 0..2 {
            let listed = read_conditional(&body, |_| None).unwrap();
            let draft = listed.draft.unwrap();
            assert_eq!((draft.trigger, draft.price), (rule.trigger, rule.price));
            assert_eq!(draft.profit_limit, rule.profit_limit);
            let first = body["first"].take();
            body["first"] = body["second"].take();
            body["second"] = first;
        }
    }

    #[test]
    fn a_strategy_of_another_shape_isnt_shown_wrongly() {
        let rule = draft("AAPL", GOLDEN, Side::Buy, OrderPrice::Market);
        let whole = json!({"strategyId": "s", "createdAt": "2026-07-02T09:00:00+09:00",
            "tradingRules": strategy(&rule, "k", guard(dec!(0)), false)["tradingRules"]});
        assert!(read_strategy(&whole).unwrap().draft.is_some());
        let changes: [(&str, Value); 7] = [
            ("/tradingRules/rules/0/then/0/symbol", json!("MSFT")),
            ("/tradingRules/rules/0/then/0/orderType", json!("LOC")),
            ("/tradingRules/rules/0/condition/type", json!("OR")),
            (
                "/tradingRules/rules/0/condition/children/0/left/type",
                json!("EMA"),
            ),
            (
                "/tradingRules/rules/0/condition/children/1/left/type",
                json!("VOLUME"),
            ),
            (
                "/tradingRules/rules/0/condition/children/2/left/symbol",
                json!("MSFT"),
            ),
            (
                "/tradingRules/rules/0/then/0/quantity",
                json!({"type": "POSITION_QUANTITY", "symbol": "AAPL"}),
            ),
        ];
        for (path, value) in changes {
            let mut other = whole.clone();
            *other.pointer_mut(path).unwrap() = value;
            let listed = read_strategy(&other).unwrap();
            assert_eq!(listed.draft, None, "{path}");
        }
    }

    #[test]
    fn conditional_orders_of_other_programs_are_read_as_far_as_possible() {
        let mut v = json!({"conditionalOrderId": "c", "type": "SINGLE", "status": "WATCHING",
            "symbol": "AAPL", "market": "US", "quantity": "2", "orderType": "MARKET",
            "expireDate": "2026-09-10", "createdAt": "2026-06-12T09:00:00+09:00",
            "first": {"type": "STOP", "status": "WATCHING", "orderSide": "SELL",
                "triggerPrice": "190", "orderPrice": null, "triggeredOrderId": null},
            "second": null});
        let read = |v: &Value| read_conditional(v, |_| Some(dec!(200))).unwrap();
        // A sale below the price of now: a loss is cut.
        let listed = read(&v);
        let draft = listed.draft.unwrap();
        assert_eq!(draft.trigger, Trigger::PriceAtMost(dec!(190)));
        assert_eq!(draft.price, OrderPrice::Market);
        v["first"]["triggerPrice"] = json!("210");
        let trigger = read(&v).draft.unwrap().trigger;
        assert_eq!(trigger, Trigger::PriceAtLeast(dec!(210)));
        for (status, state) in [
            ("ORDERING", RuleState::Watching),
            ("ORDERED", RuleState::Watching),
            ("COMPLETED", RuleState::Failed),
        ] {
            v["status"] = json!(status);
            assert_eq!(read(&v).state, state, "{status} without an order");
        }
        v["first"]["triggeredOrderId"] = json!("order-9");
        let listed = read(&v);
        assert_eq!(
            (listed.state, listed.orders),
            (RuleState::Done, vec!["order-9".into()])
        );
        // A rate of profit isn't a price.
        v["first"]["triggerPrice"] = Value::Null;
        assert_eq!(read(&v).draft, None);
    }

    #[test]
    fn daily_rules_tell_what_they_have_seen() {
        let closes: Vec<Decimal> = [14, 12, 11, 13, 16].map(Decimal::from).into();
        let cross = Trigger::GoldenCross { short: 2, long: 3 };
        let (is_met, text) = met_daily(cross, &closes).unwrap();
        assert!(is_met && text == "2일선의 3일선 상향 돌파", "{text}");
        assert_eq!(met_daily(cross, &closes[..3]), None);
        assert_eq!(needed(cross), 4);
        let low = Trigger::RsiAtMost {
            period: 2,
            value: dec!(30),
        };
        let falling: Vec<Decimal> = (1..=10).rev().map(Decimal::from).collect();
        let (is_met, text) = met_daily(low, &falling).unwrap();
        assert!(is_met && text.contains("RSI(2) 0"), "{text}");
        assert_eq!(needed(low), 10);
    }

    #[test]
    fn a_rule_about_a_price_is_due_from_that_price_on() {
        let bracket = Trigger::Bracket {
            stop_loss: dec!(190),
            take_profit: dec!(210),
        };
        let is_met = |price| met(bracket, price, Currency::Usd).is_some();
        assert!(is_met(dec!(190)) && is_met(dec!(210)) && is_met(dec!(150)));
        assert!(!is_met(dec!(190.01)) && !is_met(dec!(209.99)));
        let text = met(Trigger::PriceAtLeast(dec!(5)), dec!(6), Currency::Usd).unwrap();
        assert_eq!(text, "현재가 $6.00, 기준 $5.00 이상");
    }

    #[test]
    fn the_worth_of_a_rule_is_never_too_low() {
        let price = Some(dec!(200));
        let of = |trigger, side, order| worth(&draft("AAPL", trigger, side, order), price);
        let bracket = Trigger::Bracket {
            stop_loss: dec!(190),
            take_profit: dec!(210),
        };
        let limit = OrderPrice::Limit;
        assert_eq!(of(bracket, Side::Sell, limit(dec!(189))), Some(dec!(630)));
        assert_eq!(of(GOLDEN, Side::Buy, OrderPrice::Market), Some(dec!(606)));
        assert_eq!(of(GOLDEN, Side::Buy, limit(dec!(205))), Some(dec!(615)));
        let low = Trigger::PriceAtMost(dec!(150));
        assert_eq!(of(low, Side::Buy, OrderPrice::Market), Some(dec!(454.5)));
        let rule = draft("AAPL", GOLDEN, Side::Buy, OrderPrice::Market);
        assert_eq!(worth(&rule, None), None);
    }

    #[test]
    fn runs_tell_what_was_ordered_and_what_failed() {
        let runs = read_runs(&json!({"runs": [
            {"runDate": "2026-11-27", "status": "RUNNING", "reason": null, "orders": []},
            {"runDate": "2026-11-26", "status": "TRIGGERED", "reason": null, "orders": [
                {"orderId": "o", "symbol": "AAPL", "orderSide": "BUY", "status": "ORDERED"}]},
            {"runDate": "2026-11-25", "status": "TRIGGERED", "orders": [
                {"orderId": null, "symbol": "AAPL", "orderSide": "BUY", "status": "FAILED",
                    "reason": {"code": "INSUFFICIENT_BUYING_POWER", "message": "부족합니다."}}]},
            {"runDate": "2026-11-24", "status": "NOT_TRIGGERED", "orders": []},
            {"runDate": "2026-11-23", "status": "FAILED", "orders": [],
                "reason": {"code": "INSUFFICIENT_DATA", "message": "일봉이 부족합니다."}}]}));
        let [running, ordered, refused, failed] = &runs[..] else {
            panic!("{runs:?}");
        };
        // Nobody knows yet what comes of it.
        assert!(running.is_ordering && !running.is_triggered);
        assert_eq!(ordered.orders, ["o"]);
        assert!(refused.is_triggered && refused.trouble.as_deref() == Some("부족합니다."));
        assert!(!failed.is_triggered && failed.trouble.is_some());
        assert!(![ordered, refused, failed].iter().any(|r| r.is_ordering));
    }

    #[test]
    fn an_order_without_an_id_is_still_being_made() {
        let is_ordering = |orders: Value| {
            let run = json!({"runDate": "2026-11-26", "status": "TRIGGERED", "orders": orders});
            read_runs(&json!({"runs": [run]}))[0].is_ordering
        };
        let made = json!({"orderId": "o", "status": "ORDERED"});
        let failed = json!({"orderId": null, "status": "FAILED"});
        assert!(!is_ordering(json!([made, failed])));
        for status in ["ORDERING", "SCHEDULED", "SOMETHING_NEW"] {
            let waiting = json!({"orderId": null, "status": status});
            assert!(is_ordering(json!([made, waiting])), "{status}");
        }
        assert!(is_ordering(json!([])));
    }

    /// The screen hides numbers of shares and sums in them, and knows a price by these words.
    #[test]
    fn the_history_of_a_rule_speaks_english() {
        speak_here(Language::English);
        let why = met(Trigger::PriceAtMost(dec!(150)), dec!(149.5), Currency::Usd).unwrap();
        assert_eq!(why, "Price $149.50, trigger $150.00 or lower");
        let draft = draft(
            "AAPL",
            Trigger::PriceAtMost(dec!(150)),
            Side::Buy,
            OrderPrice::Limit(dec!(150)),
        );
        assert_eq!(action(&draft), "buy 3 shares");
        let closes: Vec<Decimal> = [14, 12, 11, 13, 16].map(Decimal::from).into();
        let cross = Trigger::GoldenCross { short: 2, long: 3 };
        let (is_met, text) = met_daily(cross, &closes).unwrap();
        assert!(is_met);
        assert_eq!(text, "2-day average crossed above the 3-day average");
    }
}
