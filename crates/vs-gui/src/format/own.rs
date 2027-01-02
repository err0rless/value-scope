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

/// What makes a number large in Korean.
const SIZES: [char; 6] = ['십', '백', '천', '만', '억', '조'];

/// Nobody knows for sure what a user means by `5천만`, so rather too much is covered.
fn covered(text: &str) -> String {
    cover_words(&cover_digits(text))
}

fn cover_digits(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let (before, number) = rest.split_at(start);
        let (words, has_sign) = match before.strip_suffix(['$', '₩']) {
            Some(words) => (words, true),
            None => (before, false),
        };
        let after = after_number(number);
        let (end, is_sum) = after_unit(after, has_sign).unwrap_or((after, has_sign));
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

/// The same for sums without a digit: `천만원`, `이천만 원`.
fn cover_words(text: &str) -> String {
    // Without 조, as the reason for a structure is `구조 원인`.
    const NUMBERS: &str = "수몇일이삼사오육칠팔구십백천만억";
    /// Other words begin like the currency: `오만 원유` is crude oil of Oman.
    const OTHERS: [char; 7] = ['유', '화', '자', '전', '하', '해', '래'];
    let mut result = String::with_capacity(text.len());
    let mut from = 0;
    for (at, _) in text.match_indices(['원', '달']) {
        let end = after_currency(&text[at..]).filter(|end| !end.starts_with(OTHERS));
        let Some(end) = end else { continue };
        let number = text[from..at].trim_end();
        let words = number.trim_end_matches(|c| NUMBERS.contains(c));
        let is_sum = number[words.len()..].contains(SIZES);
        if is_sum && !words.ends_with(char::is_alphanumeric) && !is_price(words, end) {
            result += words;
            result += MASK;
            from = text.len() - end.len();
        }
    }
    result + &text[from..]
}

/// What follows the number that a text begins with. A comma or a full stop right behind it
/// belongs to the sentence.
fn after_number(text: &str) -> &str {
    let end = text.find(|c: char| !c.is_ascii_digit() && !matches!(c, ',' | '.'));
    let number = text[..end.unwrap_or(text.len())].trim_end_matches([',', '.']);
    &text[number.len()..]
}

/// What follows the unit behind a number, and whether that is one of money: `원`, `만 5천 원`,
/// `달러`, `주` or `million won`. In Korean a large sum often has none: `5천만`, `1억`.
fn after_unit(text: &str, has_sign: bool) -> Option<(&str, bool)> {
    /// Other words begin like shares, such as weeks and orders.
    const OTHERS: [char; 8] = ['간', '년', '일', '차', '째', '문', '요', '식'];
    let is_number = |c: char| c.is_ascii_digit() || SIZES.contains(&c) || " ,.".contains(c);
    let unit = text.trim_start_matches(is_number);
    if let Some(end) = after_currency(unit) {
        return Some((end, true));
    }
    let is_apart = text[..text.len() - unit.len()].ends_with(' ');
    if let Some(end) = unit.strip_prefix('불').filter(|_| !is_apart) {
        return Some((end, true));
    }
    if let Some(end) = unit.strip_prefix('주').filter(|e| !e.starts_with(OTHERS)) {
        return Some((end, false));
    }
    if let Some(found) = after_english_unit(unit, has_sign) {
        return Some(found);
    }
    let end = after_sizes(text);
    // `5만큼` and `3천%`.
    let is_sum = end.len() < text.len() && !end.starts_with(['큼', '%']);
    is_sum.then_some((end, true))
}

fn after_currency(text: &str) -> Option<&str> {
    text.strip_prefix('원').or(text.strip_prefix("달러"))
}

fn after_english_unit(text: &str, has_sign: bool) -> Option<(&str, bool)> {
    let text = text.trim_start();
    let end = text.find(|c: char| !c.is_ascii_alphabetic());
    let (word, end) = text.split_at(end.unwrap_or(text.len()));
    match word {
        "k" | "thousand" | "million" | "billion" => {
            after_english_unit(end, has_sign).or(Some((end, true)))
        }
        // Without a sign they are a report and a company: `10K`, `3M`.
        "K" | "M" | "m" | "B" | "b" if has_sign => Some((end, true)),
        "share" | "shares" => Some((end, false)),
        "dollar" | "dollars" | "won" | "USD" | "KRW" | "usd" | "krw" => Some((end, true)),
        _ => None,
    }
}

/// What follows the sizes right behind a number: of `억 5천만 넣고` that is ` 넣고`.
fn after_sizes(text: &str) -> &str {
    let end = text.trim_start_matches(SIZES);
    let next = end.trim_start();
    if end.len() == text.len() || !next.starts_with(|c: char| c.is_ascii_digit()) {
        return end;
    }
    let after = after_number(next);
    match after_sizes(after) {
        last if last.len() < after.len() => last,
        _ => end,
    }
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
            // By the user, who writes as they like.
            (
                "NVDA에 5천만 넣었는데 1억 5천 더 있어요",
                "NVDA에 •••• 넣었는데 •••• 더 있어요",
            ),
            ("1억 2026년 3월에 생겨요", "•••• 2026년 3월에 생겨요"),
            (
                "천만원 있는데 이천만 원 더 생기면?",
                "•••• 있는데 •••• 더 생기면?",
            ),
            ("3천 주식에, 5000불 현금", "•••• 주식에, •••• 현금"),
            (
                "I have 5000 dollars in KO, 3 million won and 10k more.",
                "I have •••• in KO, •••• and •••• more.",
            ),
            ("$1.2M, $3 million or 200 USD", "••••, •••• or ••••"),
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
            "RSI 30 조건, 지난 5일 주가",
            "배당만 원해요. 5만큼, 3천% 올라요?",
            "적자 구조 원인과 오만 원유 가격",
            "3 wonderful stocks and 2 shareholders",
            "What does the 10-K of 3M say?",
        ] {
            assert_eq!(hidden(|| told(text).into_owned()), text);
            assert!(!has_amounts(text));
        }
    }
}
