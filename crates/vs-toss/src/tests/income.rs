//! Dividends that have come into the account.

use serde_json::{Value, json};
use vs_core::rust_decimal::dec;
use vs_core::{Command, Symbol};

use super::screen::Screen;

fn dividend(symbol: &str, day: &str, amount: &str, tax: &str, net: &str) -> Value {
    let is_us = symbol.starts_with(|c: char| c.is_ascii_alphabetic());
    json!({"transactionType": "DIVIDEND", "marketCountry": if is_us { "US" } else { "KR" },
        "currency": if is_us { "USD" } else { "KRW" }, "symbol": symbol, "assetClass": "STOCK",
        "isinCode": "", "quantity": null, "filledPrice": null, "amount": amount,
        "commission": "0", "tax": tax, "netAmount": net,
        "exchangeRate": if is_us { json!("1384.8") } else { Value::Null },
        "settlementDate": day, "settled": true, "transactionTime": null,
        "isCancellation": false})
}

fn asked(screen: &Screen) -> usize {
    let world = screen.server.world();
    world.calls("GET", "/api/v1/transactions").len()
}

#[test]
fn every_dividend_of_the_account_is_told_once() {
    let screen = Screen::connected();
    {
        let mut world = screen.server.world();
        world.page = 2;
        let mut taken_back = dividend("005930", "2026-05-20", "999", "0", "999");
        taken_back["isCancellation"] = json!(true);
        world.dividends = vec![
            dividend("005930", "2026-05-20", "3610", "556", "3054"),
            taken_back,
            dividend("AAPL", "2026-05-14", "2.73", "0", "2.73"),
            dividend("TSLA", "2025-08-14", "1", "0.15", "0.85"),
            dividend("AAPL", "2025-11-13", "2.6", "0", "2.6"),
        ];
    }
    let owned = vec![Symbol::new("AAPL"), Symbol::new("005930")];
    screen.send(Command::LoadIncome(Some(owned.clone())));
    screen.wait("the dividends", |s| s.store.received.is_some());
    let found = screen.seen().store.received.clone().unwrap().unwrap();
    let days: Vec<String> = found.iter().map(|r| r.day.to_string()).collect();
    assert_eq!(
        days,
        ["2026-05-20", "2026-05-14", "2025-11-13", "2025-08-14"]
    );
    assert_eq!((found[0].amount, found[0].tax), (dec!(3610), dec!(556)));
    assert_eq!((found[0].net, found[0].usd_krw), (dec!(3054), None));
    assert_eq!(found[1].usd_krw, Some(dec!(1384.8)));
    // What isn't owned any more has a name.
    let sold = Symbol::new("TSLA");
    screen.wait("its name", |s| s.store.stocks.contains_key(&sold));
    let count = asked(&screen);
    assert_eq!(count, 3);
    // Coming back soon asks nothing, and leaving doesn't either.
    screen.send(Command::LoadIncome(None));
    screen.send(Command::LoadIncome(Some(owned)));
    screen.rest();
    assert_eq!(asked(&screen), count);
}

#[test]
fn another_account_has_dividends_of_its_own() {
    let screen = Screen::with_two_accounts();
    let paid = dividend("AAPL", "2026-05-14", "2.73", "0", "2.73");
    screen.server.world().dividends = vec![paid];
    let owned = vec![Symbol::new("AAPL")];
    screen.send(Command::LoadIncome(Some(owned.clone())));
    let count = |s: &super::screen::Seen| match &s.store.received {
        Some(Ok(all)) => Some(all.len()),
        _ => None,
    };
    screen.wait("the dividends", |s| count(s) == Some(1));
    let other = screen.seen().store.accounts[1].id;
    screen.turn_to(other);
    assert_eq!(screen.seen().store.received, None);
    screen.send(Command::LoadIncome(Some(owned)));
    screen.wait("none", |s| count(s) == Some(0));
}

#[test]
fn who_has_sold_everything_still_sees_what_has_come() {
    let screen = Screen::connected();
    let paid = dividend("AAPL", "2026-05-14", "2.73", "0", "2.73");
    screen.server.world().dividends = vec![paid];
    screen.send(Command::LoadIncome(Some(Vec::new())));
    screen.wait(
        "the dividend",
        |s| matches!(&s.store.received, Some(Ok(all)) if all.len() == 1),
    );
}
