//! What the user has: money, shares, and what was paid for them. All of it can be hidden while
//! somebody else sees the screen. That is decided here and nowhere else, so whoever writes an
//! amount with this has nothing to think of.

use std::borrow::Cow;
use std::cell::Cell;

use vs_core::{Currency, Decimal, OrderSize, is_english};

use super::{amount, money, plus, quantity, sign, unsigned};

/// What is written instead, and painted by `ui::frost`. It is the same for everything, so nobody
/// can count the digits.
pub const MASK: &str = "••••";

thread_local! {
    /// Of what is painted now, like the palette.
    static IS_HIDDEN: Cell<bool> = const { Cell::new(false) };
}

/// Whether own amounts are hidden from now on.
pub fn hide(is_hidden: bool) {
    IS_HIDDEN.set(is_hidden);
}

pub fn is_hidden() -> bool {
    IS_HIDDEN.get()
}

/// Nothing that is written in there is hidden: nobody may confirm what they can't read.
pub fn in_full<R>(write: impl FnOnce() -> R) -> R {
    let was_hidden = IS_HIDDEN.replace(false);
    let written = write();
    IS_HIDDEN.set(was_hidden);
    written
}

/// A text that is hidden as a whole.
pub fn text(write: impl FnOnce() -> String) -> String {
    match is_hidden() {
        true => MASK.into(),
        false => write(),
    }
}

/// Where something is drawn tells a number as well, so a hidden one has no place.
pub fn drawn(value: Decimal) -> Option<Decimal> {
    (!is_hidden()).then_some(value)
}

/// The places of a sum, which never has parts of a cent.
fn places(currency: Currency) -> u32 {
    match currency {
        Currency::Krw => 0,
        Currency::Usd => 2,
    }
}

/// A value, a fee or cash: `12,000원` or `$0.10`.
pub fn sum(currency: Currency, value: Decimal) -> String {
    text(|| {
        let places = places(currency);
        let number = unsigned(currency, value, places);
        format!("{}{number}", sign(value, places))
    })
}

/// The same for a profit. Zero has no sign.
pub fn signed_sum(currency: Currency, value: Decimal) -> String {
    text(|| {
        let places = places(currency);
        let number = unsigned(currency, value, places);
        format!("{}{number}", plus(value, places))
    })
}

/// The same where there is little room: `1,234만원`.
pub fn short_sum(currency: Currency, value: Decimal) -> String {
    text(|| amount(currency, value))
}

/// What was paid for a share.
pub fn price(currency: Currency, value: Decimal) -> String {
    text(|| money(currency, value))
}

/// `42주`, `1.2345주`, or `42 shares`.
pub fn shares(value: Decimal) -> String {
    text(|| {
        let unit = match is_english() {
            false => "주",
            true if value.abs() == Decimal::ONE => " share",
            true => " shares",
        };
        quantity(value) + unit
    })
}

pub fn order_size(size: OrderSize) -> String {
    match size {
        OrderSize::Shares(count) => shares(count),
        OrderSize::Amount(dollars) => sum(Currency::Usd, dollars),
    }
}

/// What somebody else has written, such as the engine, without its sums and numbers of shares.
/// The prices in it stay, as they don't tell how much the user has.
pub fn told(text: &str) -> Cow<'_, str> {
    match is_hidden() {
        true => covered(text).into(),
        false => text.into(),
    }
}

/// Whether there are sums or numbers of shares in a text.
pub fn has_amounts(text: &str) -> bool {
    covered(text) != text
}

fn covered(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let (before, number) = rest.split_at(start);
        let (words, has_sign) = match before.strip_suffix(['$', '₩']) {
            Some(words) => (words, true),
            None => (before, false),
        };
        let after = after_number(number);
        let (end, is_sum) = after_unit(after).unwrap_or((after, has_sign));
        let is_shares = !is_sum && end.len() < after.len();
        if is_shares || (is_sum && !is_price(words, end)) {
            result += words;
            result += MASK;
        } else {
            result += &rest[..rest.len() - end.len()];
        }
        rest = end;
    }
    result + rest
}

/// What follows the number that a text begins with. A comma or a full stop right behind it
/// belongs to the sentence.
fn after_number(text: &str) -> &str {
    let end = text.find(|c: char| !c.is_ascii_digit() && !matches!(c, ',' | '.'));
    let number = text[..end.unwrap_or(text.len())].trim_end_matches([',', '.']);
    &text[number.len()..]
}

/// What follows the unit behind a number, and whether that is one of money: `원`, `만 5천 원`,
/// `달러` or `주`.
fn after_unit(text: &str) -> Option<(&str, bool)> {
    /// Other words begin like shares, such as weeks and orders.
    const OTHERS: [char; 8] = ['간', '년', '일', '차', '째', '문', '요', '식'];
    let is_number = |c: char| c.is_ascii_digit() || "십백천만억조 ,.".contains(c);
    let unit = text.trim_start_matches(is_number);
    if let Some(end) = unit.strip_prefix("원").or(unit.strip_prefix("달러")) {
        return Some((end, true));
    }
    if let Some(end) = unit.strip_prefix("shares").or(unit.strip_prefix("share")) {
        return Some((end, false));
    }
    let end = unit.strip_prefix('주')?;
    (!end.starts_with(OTHERS)).then_some((end, false))
}

/// Whether the words around a sum say that it is the price of a share. Whoever writes an English
/// one has to use these words.
fn is_price(before: &str, after: &str) -> bool {
    const NAMES: [&str; 9] = [
        "현재가",
        "현재가가",
        "기준",
        "지정가",
        "상한가",
        "하한가",
        "price",
        "trigger",
        "limit",
    ];
    const LIMITS: [&str; 4] = ["이하", "이상", "or lower", "or higher"];
    let (before, after) = (before.trim_end(), after.trim_start());
    let ends = |name: &&str| {
        let start = before.len().checked_sub(name.len());
        start
            .and_then(|start| before.get(start..))
            .is_some_and(|end| end.eq_ignore_ascii_case(name))
    };
    NAMES.iter().any(ends) || LIMITS.iter().any(|limit| after.starts_with(limit))
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;

    use super::*;

    /// As long as it is hidden. Every test has a thread of its own.
    fn hidden<R>(write: impl FnOnce() -> R) -> R {
        hide(true);
        let written = write();
        hide(false);
        written
    }

    #[test]
    fn sums_have_signs_and_commas() {
        assert_eq!(sum(Currency::Usd, dec!(0.1)), "$0.10");
        assert_eq!(sum(Currency::Krw, dec!(-1234567.8)), "−1,234,568원");
        assert_eq!(signed_sum(Currency::Usd, dec!(-0.004)), "$0.00");
        assert_eq!(signed_sum(Currency::Usd, dec!(1231.4)), "+$1,231.40");
        assert_eq!(short_sum(Currency::Krw, dec!(-123400)), "−12.3만원");
        assert_eq!(shares(dec!(1234.50)), "1,234.5주");
        assert_eq!(order_size(OrderSize::Amount(dec!(50))), "$50.00");
    }

    /// A short one looks like a long one, a loss like a profit, and nothing like something.
    #[test]
    fn whatever_is_hidden_looks_the_same() {
        let all = || {
            let values = [dec!(0), dec!(3), dec!(-1.5), dec!(123_456_789)];
            let all = values.map(|value| {
                [
                    sum(Currency::Krw, value),
                    signed_sum(Currency::Usd, value),
                    short_sum(Currency::Krw, value),
                    price(Currency::Usd, value),
                    shares(value),
                    order_size(OrderSize::Shares(value)),
                    order_size(OrderSize::Amount(value)),
                ]
            });
            all.concat()
        };
        assert!(hidden(all).iter().all(|text| text == MASK));
        assert!(hidden(|| drawn(dec!(3))).is_none());
        // What has to be read can be, and everything else is as before afterwards.
        hidden(|| {
            assert!(in_full(all).iter().all(|text| !text.contains(MASK)));
            assert_eq!(in_full(|| drawn(dec!(3))), Some(dec!(3)));
            assert!(is_hidden());
        });
        assert!(all().iter().all(|text| !text.contains(MASK)));
    }

    #[test]
    fn what_others_write_keeps_everything_but_the_amounts() {
        for (text, seen) in [
            (
                "현재가 $172.10, 기준 $150.00 이하. 모의 매수 1,234주 체결",
                "현재가 $172.10, 기준 $150.00 이하. 모의 매수 •••• 체결",
            ),
            (
                "20일선의 60일선 상향 돌파. 모의 매수 3주 접수",
                "20일선의 60일선 상향 돌파. 모의 매수 •••• 접수",
            ),
            (
                "보유 수량이 12주에서 바뀌거나 현재가가 84,300원보다 높으면 주문하지 않습니다.",
                "보유 수량이 ••••에서 바뀌거나 현재가가 84,300원보다 높으면 주문하지 않습니다.",
            ),
            (
                "이 주문 약 50,001원, 오늘 쓴 금액 약 $1,185.50.",
                "이 주문 약 ••••, 오늘 쓴 금액 약 ••••.",
            ),
            ("7만 5천원과 300 달러로 1.5주", "••••과 ••••로 ••••"),
            ("12주 이상 팔면", "•••• 이상 팔면"),
            ("애플 $150.00 이하 매수", "애플 $150.00 이하 매수"),
            ("애플 200달러 10주 매수", "애플 •••• •••• 매수"),
            (
                "Price $172.10, trigger $150.00 or lower. Paper buy of 1,234 shares filled.",
                "Price $172.10, trigger $150.00 or lower. Paper buy of •••• filled.",
            ),
            (
                "This order is about ₩50,001, and 1 share is left.",
                "This order is about ••••, and •••• is left.",
            ),
        ] {
            assert_eq!(hidden(|| told(text).into_owned()), seen);
            assert_eq!(told(text), text);
            assert_eq!(has_amounts(text), text != seen);
        }
        for text in [
            "",
            "일시 정지됨",
            "1월 5일 14:20 주문을 보냈습니다.",
            "RSI(14) 28.3, 기준 30 이하",
            "2026년 1분기 매출이 12% 늘었습니다.",
            "3주간 거래량 1,234",
        ] {
            assert_eq!(hidden(|| told(text).into_owned()), text);
            assert!(!has_amounts(text));
        }
    }
}
