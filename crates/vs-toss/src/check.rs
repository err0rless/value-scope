//! Whether an order may be sent, and what to know before it is. Works on facts only, so
//! orders on paper pass the same checks as real ones.

use rust_decimal::{Decimal, dec};
use vs_core::{
    Country, Currency, Filing, Limits, OrderBook, OrderDraft, OrderPrice, OrderSize, Side, Time,
    tr, trf,
};

use crate::hours::{self, Calendar};
use crate::journal::Usage;
use crate::ticks::Scale;
use crate::wire::{self, Listing, counted, grouped, money};

/// More than anyone owns. Also keeps products of two numbers within what a decimal holds.
const LARGEST: Decimal = dec!(1_000_000_000);
/// The broker wants to know that the user has seen an amount like this, in won.
const LARGE: Decimal = dec!(100_000_000);
/// It takes no order above this.
const TOO_LARGE: Decimal = dec!(3_000_000_000);
/// What a market order may cost more than it seems.
const MARGIN: Decimal = dec!(1.01);

pub enum Trading<'a> {
    /// Samples trade around the clock.
    Always,
    Known(&'a Calendar),
    Unknown,
}

pub struct Facts<'a> {
    pub now: Time,
    pub listing: Option<&'a Listing>,
    pub price: Option<Decimal>,
    pub book: Option<&'a OrderBook>,
    /// The highest and the lowest price of the day, if there are any.
    pub range: (Option<Decimal>, Option<Decimal>),
    /// What the broker and the exchange warn of, if that is known.
    pub notices: Option<&'a [Filing]>,
    pub hours: Trading<'a>,
    /// Cash in the currency of the stock for a purchase, shares for a sale.
    pub available: Option<Decimal>,
    /// The share of the amount that the broker takes.
    pub commission: Option<Decimal>,
    /// Taken from sales, too. Only known on paper.
    pub sales_tax: Decimal,
    /// Won for a unit of the currency of the stock, unless it is old.
    pub rate: Option<Decimal>,
    /// An order of the other side is open.
    pub has_opposite: bool,
    /// An order for the same stock may exist or not.
    pub has_unknown: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Verdict {
    /// In the currency of the stock.
    pub amount: Decimal,
    /// What it counts for the limits, in won.
    pub won: Option<Decimal>,
    pub fee: Option<Decimal>,
    pub warnings: Vec<String>,
    pub blocks: Vec<String>,
    /// The user was told that it is large, so the broker may be told that they know.
    pub is_large: bool,
}

pub fn judge(draft: &OrderDraft, is_live: bool, facts: &Facts) -> Verdict {
    let mut verdict = Verdict::default();
    let Some(listing) = facts.listing else {
        let text = tr!(
            "종목 정보를 확인하지 못했습니다. 잠시 후 다시 시도해 주세요.",
            "Couldn't check the stock. Try again in a moment."
        );
        verdict.blocks.push(text.into());
        return verdict;
    };
    let country = draft.symbol.country();
    let currency = country.currency();
    let is_parts = match size(draft) {
        Ok(is_parts) => is_parts,
        Err(why) => {
            verdict.blocks.push(why);
            return verdict;
        }
    };
    if listing.is_delisted {
        verdict
            .blocks
            .push(tr!("상장폐지된 종목입니다.", "This stock is delisted.").into());
    } else if listing.is_halted {
        let text = tr!(
            "거래가 정지된 종목입니다.",
            "Trading in this stock is halted."
        );
        verdict.blocks.push(text.into());
    }
    let scale = Scale {
        country,
        is_etf: listing.stock.is_etf,
    };
    if let OrderPrice::Limit(price) = draft.price {
        if let Some(why) = bad_price(price, scale, currency, facts.range) {
            verdict.blocks.push(why);
            return verdict;
        }
        verdict.warnings.extend(far(draft.side, price, facts));
    }
    hours_of(draft, is_parts, facts, &mut verdict);

    let Some(price) = estimate(draft, facts) else {
        let text = tr!(
            "현재가를 확인하지 못했습니다. 잠시 후 다시 시도해 주세요.",
            "Couldn't check the current price. Try again in a moment."
        );
        verdict.blocks.push(text.into());
        return verdict;
    };
    let is_rough = draft.price == OrderPrice::Market && matches!(draft.size, OrderSize::Shares(_));
    verdict.amount = match draft.size {
        OrderSize::Shares(shares) => shares.saturating_mul(price),
        OrderSize::Amount(amount) => amount,
    };
    if is_rough {
        let text = tr!(
            "시장가 주문은 표시된 금액과 다르게 체결될 수 있습니다.",
            "A market order may be filled for a different amount than shown."
        );
        verdict.warnings.push(text.into());
    }
    let taken = match draft.side {
        Side::Buy => facts.commission,
        Side::Sell => facts.commission.map(|c| c + facts.sales_tax),
    };
    verdict.fee = taken.map(|share| fee(verdict.amount, share, currency));
    if is_live && draft.side == Side::Sell {
        let text = tr!(
            "표시된 수수료에는 매도할 때 내는 세금과 제비용이 들어 있지 않습니다.",
            "The fee shown doesn't include the taxes and charges for selling."
        );
        verdict.warnings.push(text.into());
    }
    enough(draft, currency, facts, &mut verdict);

    let margin = if is_rough { MARGIN } else { Decimal::ONE };
    let rate = facts.rate;
    verdict.won = rate.map(|rate| verdict.amount.saturating_mul(rate * margin).ceil());
    match verdict.won {
        None if is_live => verdict.blocks.push(
            tr!(
                "현재 환율을 확인하지 못해 한도를 계산할 수 없습니다. 잠시 후 다시 시도해 주세요.",
                "Couldn't check the exchange rate, so the limits can't be calculated. \
                 Try again in a moment."
            )
            .into(),
        ),
        Some(won) if won > TOO_LARGE => {
            let text = tr!(
                "한 번에 30억 원까지만 주문할 수 있습니다.",
                "One order can be for ₩3 billion at most."
            );
            verdict.blocks.push(text.into());
        }
        Some(won) if won >= LARGE => {
            verdict.is_large = true;
            let text = tr!(
                "1억 원 이상 주문입니다. 금액을 다시 확인해 주세요.",
                "This order is for ₩100 million or more. Check the amount again."
            );
            verdict.warnings.push(text.into());
        }
        _ => {}
    }
    if facts.has_unknown {
        let text = tr!(
            "이 종목에 접수 여부를 확인하지 못한 주문이 있습니다. 토스증권 앱에서 주문 \
                    내역을 먼저 확인해 주세요.",
            "It is unknown whether an earlier order for this stock was accepted. Check \
             the order history in the Toss Securities app first."
        );
        verdict.blocks.push(text.into());
    }
    if facts.has_opposite {
        let text = tr!(
            "같은 종목에 반대 방향의 미체결 주문이 있습니다. 취소하거나 체결된 뒤 \
                    주문해 주세요.",
            "There is an open order on the opposite side for this stock. Order once it \
             is canceled or filled."
        );
        verdict.blocks.push(text.into());
    }
    verdict.warnings.extend(noticed(facts.notices));
    verdict
}

/// What to know about the stock itself. That nobody can say so is worth knowing, too.
pub fn noticed(notices: Option<&[Filing]>) -> Option<String> {
    let Some(notices) = notices else {
        return Some(
            tr!(
                "이 종목의 투자 유의 사항을 확인하지 못했습니다.",
                "Couldn't check the investment notices of this stock."
            )
            .into(),
        );
    };
    let titles: Vec<&str> = notices.iter().map(|n| n.title.as_str()).collect();
    (!titles.is_empty()).then(|| {
        trf!(
            "투자 유의 사항: {}",
            "Investment notices: {}",
            titles.join(", ")
        )
    })
}

/// Whether it is for an amount or for a part of a share.
fn size(draft: &OrderDraft) -> Result<bool, String> {
    let is_us = draft.symbol.country() == Country::Us;
    let is_market = draft.price == OrderPrice::Market;
    let (value, name) = match draft.size {
        OrderSize::Shares(shares) => (shares, tr!("수량", "number of shares")),
        OrderSize::Amount(amount) => (amount, tr!("금액", "amount")),
    };
    if value <= Decimal::ZERO {
        return Err(trf!("{name}을 입력해 주세요.", "Enter the {name}."));
    }
    if value > LARGEST {
        return Err(trf!("{name}이 너무 큽니다.", "The {name} is too large."));
    }
    let places = value.normalize().scale();
    match draft.size {
        OrderSize::Amount(_) if !is_us || !is_market => Err(tr!(
            "금액 주문은 미국 주식 시장가에만 쓸 수 있습니다.",
            "Orders for an amount can only be market orders for US stocks."
        )
        .into()),
        // The documents contradict each other about sales by amount.
        OrderSize::Amount(_) if draft.side == Side::Sell => Err(tr!(
            "금액으로는 살 수만 있습니다. 팔 때는 수량을 입력해 주세요.",
            "Only buying works by amount. To sell, enter the number of shares."
        )
        .into()),
        OrderSize::Amount(_) if places > 2 => Err(tr!(
            "금액은 센트 단위까지 입력해 주세요.",
            "Enter the amount with 2 decimal places at most."
        )
        .into()),
        OrderSize::Amount(_) => Ok(true),
        OrderSize::Shares(_) if places == 0 => Ok(false),
        OrderSize::Shares(_) if !is_us => Err(tr!(
            "국내 주식은 1주 단위로 주문해 주세요.",
            "Korean stocks can only be ordered in whole shares."
        )
        .into()),
        OrderSize::Shares(_) if draft.side == Side::Buy => Err(tr!(
            "소수점으로 사려면 수량 대신 금액으로 주문해 주세요.",
            "To buy part of a share, order by amount instead of shares."
        )
        .into()),
        OrderSize::Shares(_) if !is_market => Err(tr!(
            "소수점 수량은 시장가로만 팔 수 있습니다.",
            "Parts of a share can only be sold with a market order."
        )
        .into()),
        OrderSize::Shares(_) if places > 6 => Err(tr!(
            "수량은 소수점 6자리까지 입력해 주세요.",
            "Enter the number of shares with 6 decimal places at most."
        )
        .into()),
        OrderSize::Shares(_) => Ok(true),
    }
}

/// Why this can't be the price of a limit order.
pub fn bad_price(
    price: Decimal,
    scale: Scale,
    currency: Currency,
    (highest, lowest): (Option<Decimal>, Option<Decimal>),
) -> Option<String> {
    if price <= Decimal::ZERO {
        return Some(tr!("가격을 입력해 주세요.", "Enter a price.").into());
    }
    if price > LARGEST {
        return Some(tr!("가격이 너무 큽니다.", "The price is too large.").into());
    }
    if !scale.accepts(price) {
        let (below, above) = scale.around(price);
        let near: Vec<String> = [below, above]
            .iter()
            .filter(|p| **p > Decimal::ZERO)
            .map(|p| money(*p, currency))
            .collect();
        return Some(trf!(
            "호가 단위({})에 맞지 않는 가격입니다. 가까운 가격: {}",
            "The price doesn't fit the tick size ({}). Nearest prices: {}",
            grouped(scale.tick(price)),
            near.join(", ")
        ));
    }
    if let Some(highest) = highest.filter(|h| price > *h) {
        return Some(trf!(
            "상한가 {}보다 높습니다.",
            "The price is above today's upper limit {}.",
            money(highest, currency)
        ));
    }
    if let Some(lowest) = lowest.filter(|l| price < *l) {
        return Some(trf!(
            "하한가 {}보다 낮습니다.",
            "The price is below today's lower limit {}.",
            money(lowest, currency)
        ));
    }
    None
}

/// A typing error in a price costs money if it is on the wrong side of the market.
fn far(side: Side, price: Decimal, facts: &Facts) -> Option<String> {
    let now = facts.price.filter(|p| *p > Decimal::ZERO)?;
    let away = (price - now) / now * dec!(100);
    let percent = away.abs().round_dp(1).normalize();
    match side {
        Side::Buy if away >= dec!(3) => Some(trf!(
            "현재가보다 {percent}% 높은 가격에 삽니다.",
            "Buys at a price {percent}% above the current one."
        )),
        Side::Sell if away <= dec!(-3) => Some(trf!(
            "현재가보다 {percent}% 낮은 가격에 팝니다.",
            "Sells at a price {percent}% below the current one."
        )),
        _ => None,
    }
}

fn hours_of(draft: &OrderDraft, is_parts: bool, facts: &Facts, verdict: &mut Verdict) {
    let country = draft.symbol.country();
    let calendar = match facts.hours {
        Trading::Always => return,
        Trading::Unknown => {
            let text = tr!(
                "거래 시간을 확인하지 못해 주문할 수 없습니다. 잠시 후 다시 시도해 주세요.",
                "Couldn't check the trading hours, so the order can't be placed. Try \
                 again in a moment."
            );
            return verdict.blocks.push(text.into());
        }
        Trading::Known(calendar) => calendar,
    };
    if let Some(why) = calendar.closed(country, facts.now) {
        return verdict.blocks.push(why);
    }
    let session = hours::name(calendar.state(country, facts.now).session);
    if is_parts && !calendar.takes_parts(facts.now) {
        let what = match draft.size {
            OrderSize::Amount(_) => tr!("금액 주문", "Orders for an amount"),
            OrderSize::Shares(_) => tr!("소수점 수량", "Orders for part of a share"),
        };
        let when = match calendar.is_regular(facts.now) {
            true => tr!("지금은 그 시간이 지났습니다.", "That time has passed.").into(),
            false => trf!("지금은 {session}입니다.", "Current session: {session}."),
        };
        verdict.blocks.push(trf!(
            "{what}은 미국 정규장 시작부터 종료 1시간 전까지만 보낼 수 있습니다. {when}",
            "{what} can only be sent from the start of the US regular session until \
                 1 hour before its end. {when}"
        ));
    } else if !calendar.is_regular(facts.now) {
        // What a market order costs in a thin session is anyone's guess.
        if draft.price == OrderPrice::Market {
            verdict.blocks.push(trf!(
                "시장가 주문은 정규장에서만 보냅니다. 지금은 {session}이니 지정가로 주문해 주세요.",
                "Market orders are only sent in the regular session. Current \
                     session: {session}. Use a limit order."
            ));
        } else {
            verdict.warnings.push(trf!(
                "지금은 {session}입니다. 거래가 적어 체결이 늦거나 가격 차이가 클 수 있습니다.",
                "Current session: {session}. Trading is thin, so fills may be slow \
                     or the price may differ widely."
            ));
        }
    }
}

/// What a share costs or brings at once.
fn estimate(draft: &OrderDraft, facts: &Facts) -> Option<Decimal> {
    let OrderPrice::Limit(price) = draft.price else {
        let best = facts.book.and_then(|book| match draft.side {
            Side::Buy => book.asks.first(),
            Side::Sell => book.bids.first(),
        });
        let price = best.map(|level| level.price).or(facts.price);
        return price.filter(|p| *p > Decimal::ZERO && *p <= LARGEST);
    };
    Some(price)
}

/// Rounded up, so that nothing costs more than shown.
pub fn fee(amount: Decimal, share: Decimal, currency: Currency) -> Decimal {
    let places = match currency {
        Currency::Krw => 0,
        Currency::Usd => 2,
    };
    let fee = amount.saturating_mul(share);
    fee.round_dp_with_strategy(places, rust_decimal::RoundingStrategy::AwayFromZero)
}

fn enough(draft: &OrderDraft, currency: Currency, facts: &Facts, verdict: &mut Verdict) {
    let what = match draft.side {
        Side::Buy => tr!("주문 가능 금액", "the buying power"),
        Side::Sell => tr!("팔 수 있는 수량", "the number of shares that can be sold"),
    };
    let Some(available) = facts.available else {
        return verdict.blocks.push(trf!(
            "{what}을 확인하지 못했습니다. 잠시 후 다시 시도해 주세요.",
            "Couldn't check {what}. Try again in a moment."
        ));
    };
    match (draft.side, draft.size) {
        (Side::Buy, _) => {
            let needed = verdict.amount + verdict.fee.unwrap_or_default();
            if needed > available {
                let hint = match currency {
                    Currency::Usd => tr!(
                        " 원화는 자동으로 환전되지 않습니다.",
                        " Won aren't exchanged automatically."
                    ),
                    Currency::Krw => "",
                };
                verdict.blocks.push(trf!(
                    "주문 가능 금액이 부족합니다. 필요 {}, 가능 {}.{hint}",
                    "Not enough buying power. Needed {}, available {}.{hint}",
                    money(needed, currency),
                    money(available, currency)
                ));
            }
        }
        (Side::Sell, OrderSize::Shares(shares)) if shares > available => {
            verdict.blocks.push(trf!(
                "팔 수 있는 수량은 {}입니다.",
                "You can sell at most {}.",
                wire::shares(available.max(Decimal::ZERO))
            ));
        }
        _ => {}
    }
}

/// What of the limits an order breaks. Asked when it is checked and again right before it
/// is sent. `reserved` is what rules at the broker may still order by themselves today:
/// nobody asks this app when they do.
pub fn over_limits(
    side: Side,
    won: Decimal,
    usage: Usage,
    reserved: Usage,
    limits: &Limits,
) -> Vec<String> {
    let mut broken = Vec::new();
    let show = |won| money(won, Currency::Krw);
    if won > limits.per_order {
        broken.push(trf!(
            "1회 한도 {}을 넘습니다. 이 주문은 약 {}입니다.",
            "Over the limit per order of {}. This order is about {}.",
            show(limits.per_order),
            show(won)
        ));
    }
    if side == Side::Buy && usage.amount + reserved.amount + won > limits.per_day {
        let parts = [
            (tr!("이 주문", "this order"), won),
            (tr!("오늘 쓴 금액", "spent today"), usage.amount),
            (
                tr!("켜 둔 규칙 몫", "kept for active rules"),
                reserved.amount,
            ),
        ];
        let parts = parts.iter().filter(|(_, won)| !won.is_zero());
        let parts: Vec<String> = parts
            .map(|(what, won)| trf!("{what} 약 {}", "{what} about {}", show(*won)))
            .collect();
        broken.push(trf!(
            "하루 매수 한도 {}을 넘습니다. {}입니다. 한도는 매일 오전 8시에 새로 시작합니다.",
            "Over the daily buying limit of {}: {}. The limit starts anew every day \
                 at 8:00 AM.",
            show(limits.per_day),
            parts.join(", ")
        ));
    }
    if usage.orders + reserved.orders >= limits.orders_per_day {
        let most = limits.orders_per_day;
        let rules = match reserved.orders {
            0 => String::new(),
            count => {
                let kept = counted(count as usize, "active rule");
                trf!(
                    " 켜 둔 규칙 {count}개도 1회씩 포함합니다.",
                    " That includes one for each of {kept}."
                )
            }
        };
        broken.push(trf!(
            "하루 주문 횟수 {most}회를 모두 썼습니다.{rules} 횟수는 매일 오전 8시에 새로 시작합니다.",
            "The daily limit of {most} orders is used up.{rules} The count starts anew every day \
             at 8:00 AM."
        ));
    }
    broken
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use vs_core::{Language, Stock, Symbol, speak_here};

    use super::*;
    use crate::hours::tests::at;

    fn listing(symbol: &str) -> Listing {
        let symbol = Symbol::new(symbol);
        Listing {
            stock: Stock {
                name: "종목".into(),
                market: "NASDAQ".into(),
                currency: symbol.country().currency(),
                shares_outstanding: None,
                is_etf: false,
                symbol,
            },
            english: None,
            is_halted: false,
            is_delisted: false,
        }
    }

    fn draft(symbol: &str, side: Side, price: OrderPrice, size: OrderSize) -> OrderDraft {
        OrderDraft {
            symbol: Symbol::new(symbol),
            side,
            price,
            size,
        }
    }

    fn shares(count: Decimal) -> OrderSize {
        OrderSize::Shares(count)
    }

    fn limit(price: Decimal) -> OrderPrice {
        OrderPrice::Limit(price)
    }

    fn facts<'a>(listing: &'a Listing, hours: Trading<'a>) -> Facts<'a> {
        Facts {
            now: at("2026-07-02T23:00:00+09:00"),
            listing: Some(listing),
            price: Some(dec!(200)),
            book: None,
            range: (None, None),
            notices: Some(&[]),
            hours,
            available: Some(dec!(10_000)),
            commission: Some(dec!(0.001)),
            sales_tax: dec!(0),
            rate: Some(dec!(1_400)),
            has_opposite: false,
            has_unknown: false,
        }
    }

    /// A summer day: day market 9:00 to 16:50, pre-market from 17:00, regular 22:30 to 5:00.
    fn calendar() -> Calendar {
        let part = |from: &str, to: &str| {
            json!({"startTime": format!("2026-07-{from}:00+09:00"),
            "endTime": format!("2026-07-{to}:00+09:00")})
        };
        let result = json!({"today": {"date": "2026-07-02",
            "dayMarket": part("02T09:00", "02T16:50"), "preMarket": part("02T17:00", "02T22:30"),
            "regularMarket": part("02T22:30", "03T05:00"),
            "afterMarket": part("03T05:00", "03T07:00")}});
        Calendar::read(&result, Country::Us).unwrap()
    }

    fn blocks(draft: &OrderDraft, facts: &Facts) -> String {
        judge(draft, true, facts).blocks.join(" / ")
    }

    #[test]
    fn a_plain_order_is_counted_in_won() {
        let listing = listing("AAPL");
        let order = draft("AAPL", Side::Buy, limit(dec!(200)), shares(dec!(3)));
        let verdict = judge(&order, true, &facts(&listing, Trading::Always));
        assert_eq!(verdict.blocks, Vec::<String>::new());
        assert_eq!(verdict.amount, dec!(600));
        assert_eq!(verdict.won, Some(dec!(840_000)));
        assert_eq!(verdict.fee, Some(dec!(0.6)));
        // A market order may cost a little more than it seems.
        let order = draft("AAPL", Side::Buy, OrderPrice::Market, shares(dec!(3)));
        let verdict = judge(&order, true, &facts(&listing, Trading::Always));
        assert_eq!(verdict.won, Some(dec!(848_400)));
        assert!(verdict.warnings[0].contains("시장가"));
    }

    #[test]
    fn without_a_rate_dollars_are_blocked_and_not_guessed() {
        let listing = listing("AAPL");
        let order = draft("AAPL", Side::Sell, limit(dec!(200)), shares(dec!(1)));
        let mut facts = facts(&listing, Trading::Always);
        facts.rate = None;
        assert!(blocks(&order, &facts).contains("환율"));
        // On paper there are no limits to check.
        assert!(judge(&order, false, &facts).blocks.is_empty());
    }

    #[test]
    fn sizes_follow_the_rules_of_the_market() {
        use OrderPrice::Market;
        use Side::{Buy, Sell};
        let amount = OrderSize::Amount;
        for (order, why) in [
            (draft("AAPL", Buy, Market, amount(dec!(100.50))), None),
            (draft("AAPL", Sell, Market, shares(dec!(0.123456))), None),
            (
                draft("AAPL", Buy, limit(dec!(200)), shares(dec!(2.0))),
                None,
            ),
            (
                draft("AAPL", Sell, Market, shares(dec!(0.1234567))),
                Some("6자리"),
            ),
            (
                draft("AAPL", Buy, Market, shares(dec!(0.5))),
                Some("금액으로 주문"),
            ),
            (
                draft("AAPL", Sell, limit(dec!(200)), shares(dec!(0.5))),
                Some("시장가로만"),
            ),
            (
                draft("AAPL", Buy, limit(dec!(200)), amount(dec!(100))),
                Some("시장가에만"),
            ),
            (
                draft("AAPL", Sell, Market, amount(dec!(100))),
                Some("살 수만"),
            ),
            (
                draft("AAPL", Buy, Market, amount(dec!(100.505))),
                Some("센트"),
            ),
            (
                draft("005930", Buy, Market, amount(dec!(100))),
                Some("미국 주식"),
            ),
            (
                draft("005930", Sell, Market, shares(dec!(1.5))),
                Some("1주 단위"),
            ),
            (draft("AAPL", Buy, Market, shares(dec!(0))), Some("수량")),
            (
                draft("AAPL", Buy, Market, shares(Decimal::MAX)),
                Some("너무 큽니다"),
            ),
            (
                draft("AAPL", Buy, limit(Decimal::MAX), shares(dec!(1))),
                Some("너무 큽니다"),
            ),
        ] {
            let listing = listing(order.symbol.as_str());
            let blocks = blocks(&order, &facts(&listing, Trading::Always));
            match why {
                None => assert_eq!(blocks, "", "{order:?}"),
                Some(why) => assert!(blocks.contains(why), "{order:?}: {blocks}"),
            }
        }
    }

    #[test]
    fn a_price_between_two_steps_names_the_right_ones() {
        let apple = listing("AAPL");
        let order = draft("AAPL", Side::Buy, limit(dec!(185.505)), shares(dec!(1)));
        let why = blocks(&order, &facts(&apple, Trading::Always));
        assert!(why.contains("$185.50, $185.51"), "{why}");
        // Below a dollar four places are fine.
        let mut facts = facts(&apple, Trading::Always);
        facts.price = Some(dec!(0.5));
        let order = draft("AAPL", Side::Buy, limit(dec!(0.5123)), shares(dec!(1)));
        assert_eq!(blocks(&order, &facts), "");
        let samsung = listing("005930");
        facts.listing = Some(&samsung);
        facts.price = Some(dec!(70_000));
        facts.available = Some(dec!(1_000_000));
        facts.range = (Some(dec!(91_000)), Some(dec!(49_000)));
        for (price, why) in [
            (dec!(70_050), "70,000원, 70,100원"),
            (dec!(91_100), "상한가 91,000원"),
            (dec!(48_950), "하한가 49,000원"),
        ] {
            let order = draft("005930", Side::Buy, limit(price), shares(dec!(1)));
            let blocks = blocks(&order, &facts);
            assert!(blocks.contains(why), "{blocks}");
        }
    }

    #[test]
    fn every_american_session_says_what_it_doesnt_take() {
        let listing = listing("AAPL");
        let calendar = calendar();
        let amount = draft(
            "AAPL",
            Side::Buy,
            OrderPrice::Market,
            OrderSize::Amount(dec!(100)),
        );
        let part = draft("AAPL", Side::Sell, OrderPrice::Market, shares(dec!(0.5)));
        let market = draft("AAPL", Side::Buy, OrderPrice::Market, shares(dec!(1)));
        let limited = draft("AAPL", Side::Buy, limit(dec!(200)), shares(dec!(1)));
        for (time, session, takes) in [
            // amount, part of a share, market order, limit order
            ("02T10:00", "데이마켓", [false, false, false, true]),
            ("02T18:00", "프리마켓", [false, false, false, true]),
            ("02T23:00", "", [true, true, true, true]),
            ("03T00:30", "", [true, true, true, true]),
            ("03T04:30", "지났습니다", [false, false, true, true]),
            ("03T05:30", "애프터마켓", [false, false, false, true]),
            ("02T16:55", "열립니다", [false, false, false, false]),
        ] {
            let mut facts = facts(&listing, Trading::Known(&calendar));
            facts.now = at(&format!("2026-07-{time}:00+09:00"));
            for (order, takes) in [&amount, &part, &market, &limited].iter().zip(takes) {
                let blocks = blocks(order, &facts);
                assert_eq!(blocks.is_empty(), takes, "{time} {order:?}: {blocks}");
                assert!(takes || blocks.contains(session), "{time}: {blocks}");
            }
        }
        assert!(blocks(&limited, &facts(&listing, Trading::Unknown)).contains("거래 시간"));
    }

    #[test]
    fn money_and_shares_have_to_be_there() {
        let listing = listing("AAPL");
        let mut facts = facts(&listing, Trading::Always);
        let buy = draft("AAPL", Side::Buy, limit(dec!(200)), shares(dec!(5)));
        // Just enough for the shares, but not for the fee.
        facts.available = Some(dec!(1_000));
        let why = blocks(&buy, &facts);
        assert!(why.contains("$1,001.00") && why.contains("환전"), "{why}");
        facts.available = Some(dec!(1_001));
        assert_eq!(blocks(&buy, &facts), "");
        let sell = draft("AAPL", Side::Sell, limit(dec!(200)), shares(dec!(5)));
        facts.available = Some(dec!(4.5));
        assert!(blocks(&sell, &facts).contains("4.5주"));
        facts.available = None;
        assert!(blocks(&sell, &facts).contains("확인하지 못했습니다"));
    }

    #[test]
    fn a_large_order_is_told_and_a_huge_one_refused() {
        let listing = listing("AAPL");
        let mut facts = facts(&listing, Trading::Always);
        facts.available = Some(dec!(100_000_000));
        let order = |count| draft("AAPL", Side::Buy, limit(dec!(200)), shares(count));
        let verdict = judge(&order(dec!(357)), true, &facts);
        assert!(!verdict.is_large, "{:?}", verdict.won);
        let verdict = judge(&order(dec!(358)), true, &facts);
        assert!(verdict.is_large && verdict.warnings.iter().any(|w| w.contains("1억")));
        assert!(blocks(&order(dec!(10_800)), &facts).contains("30억"));
    }

    #[test]
    fn what_else_speaks_against_an_order_is_told() {
        let mut stock = listing("AAPL");
        stock.is_halted = true;
        let mut facts = facts(&stock, Trading::Always);
        facts.has_opposite = true;
        facts.has_unknown = true;
        let order = draft("AAPL", Side::Buy, limit(dec!(207)), shares(dec!(1)));
        let verdict = judge(&order, true, &facts);
        let all = verdict.blocks.join(" ");
        for why in ["거래가 정지", "반대 방향", "접수 여부"] {
            assert!(all.contains(why), "{all}");
        }
        assert!(verdict.warnings[0].contains("3.5% 높은"));
        facts.listing = None;
        assert!(blocks(&order, &facts).contains("종목 정보"));
    }

    #[test]
    fn limits_count_sales_only_as_a_number() {
        let limits = Limits::default();
        let used = |amount, orders| Usage { amount, orders };
        let none = Usage::default();
        let broken = |side, won, usage| over_limits(side, won, usage, none, &limits).len();
        assert_eq!(broken(Side::Buy, dec!(100_000), used(dec!(200_000), 9)), 0);
        assert_eq!(broken(Side::Buy, dec!(100_001), used(dec!(100_000), 0)), 1);
        assert_eq!(broken(Side::Buy, dec!(100_000), used(dec!(200_001), 0)), 1);
        assert_eq!(broken(Side::Sell, dec!(100_000), used(dec!(300_000), 9)), 0);
        assert_eq!(broken(Side::Sell, dec!(1), used(dec!(0), 10)), 1);
        assert_eq!(broken(Side::Sell, dec!(100_001), used(dec!(0), 0)), 1);
    }

    #[test]
    fn rules_at_the_broker_keep_their_part_of_the_limits() {
        let limits = Limits::default();
        let used = |amount, orders| Usage { amount, orders };
        let broken =
            |won, usage, rules| over_limits(Side::Buy, won, usage, rules, &limits).join(" ");
        let rules = used(dec!(150_000), 2);
        assert_eq!(broken(dec!(50_000), used(dec!(100_000), 7), rules), "");
        let why = broken(dec!(50_001), used(dec!(100_000), 7), rules);
        let parts = "이 주문 약 50,001원, 오늘 쓴 금액 약 100,000원, 켜 둔 규칙 몫 약 150,000원";
        assert!(why.contains(parts), "{why}");
        let why = broken(dec!(1), used(dec!(0), 8), rules);
        assert!(why.contains("규칙 2개"), "{why}");
    }

    #[test]
    fn checks_speak_english() {
        speak_here(Language::English);
        let limits = Limits {
            per_order: dec!(1_000_000),
            per_day: dec!(2_000_000),
            orders_per_day: 10,
        };
        let usage = Usage {
            amount: dec!(1_500_000),
            orders: 8,
        };
        let reserved = Usage {
            amount: dec!(0),
            orders: 2,
        };
        let all = over_limits(Side::Buy, dec!(1_200_000), usage, reserved, &limits);
        assert_eq!(
            all,
            [
                "Over the limit per order of ₩1,000,000. This order is about ₩1,200,000.",
                "Over the daily buying limit of ₩2,000,000: this order about ₩1,200,000, spent \
                 today about ₩1,500,000. The limit starts anew every day at 8:00 AM.",
                "The daily limit of 10 orders is used up. That includes one for each of 2 active \
                 rules. The count starts anew every day at 8:00 AM.",
            ]
        );
    }
}
