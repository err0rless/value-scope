//! Prices and what else the screen shows of the market, American stocks first.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rust_decimal::{Decimal, dec};
use serde_json::json;
use vs_core::{
    Command, Country, Event, FilingKind, INDICATORS, Interval, Origin, ReasonKind, Session, Store,
    Time, TradeMode,
};

use super::screen::{Screen, symbol, won};
use super::server::{Act, EVENING, MORNING, Seen, refusal, time};

fn base(store: &Store, text: &str) -> Option<Decimal> {
    store.quotes.get(&symbol(text))?.base
}

fn asked(screen: &Screen, path: &str) -> Vec<Seen> {
    screen.server.world().calls("GET", path)
}

fn ids(screen: &Screen) -> Vec<String> {
    let seen = screen.seen();
    seen.store.indicators.iter().map(|i| i.id.clone()).collect()
}

#[test]
fn a_change_counts_from_the_regular_close_of_the_day_before() {
    let screen = Screen::connected();
    screen.wait("the closes", |s| {
        base(&s.store, "AAPL").is_some() && base(&s.store, "005930").is_some()
    });
    let seen = screen.seen();
    assert_eq!(base(&seen.store, "AAPL"), Some(dec!(196)));
    assert_eq!(base(&seen.store, "005930"), Some(won(68_600)));
    let quote = &seen.store.quotes[&symbol("005930")];
    assert_eq!(quote.change_rate().unwrap().round_dp(4), dec!(0.0204));
    assert_eq!(quote.origin, Origin::Live);
    drop(seen);
    // A daily candle of a Korean stock goes on until the evening, so it is the price at the
    // end of the regular session.
    let all = asked(&screen, "/api/v1/candles");
    let mut minutes = all.iter().filter(|s| s.query["interval"] == "1m");
    let minute = minutes.find(|s| s.query["symbol"] == "005930").unwrap();
    assert_eq!(minute.query["before"], "2026-07-01T15:31:00+09:00");
}

#[test]
fn after_a_holiday_the_change_counts_from_the_last_open_day() {
    let mut screen = Screen::off();
    let mut world = screen.server.world();
    // The Monday after the free Friday, before the regular session.
    world.set_clock("2026-07-06T18:00:00+09:00");
    world
        .daily
        .insert("AAPL".into(), [180, 190, 200].map(won).into());
    drop(world);
    screen.connect();
    screen.wait("the close of Thursday", |s| {
        base(&s.store, "AAPL") == Some(won(190))
    });
}

#[test]
fn at_the_weekend_the_change_is_the_one_of_the_last_trading_day() {
    let mut screen = Screen::off();
    let mut world = screen.server.world();
    world.set_clock("2026-07-05T12:00:00+09:00");
    world
        .daily
        .insert("AAPL".into(), [180, 190, 200].map(won).into());
    for stock in ["AAPL", "SPY", "QQQ", "NVDA", "PENY"] {
        world
            .traded
            .insert(stock.into(), time("2026-07-03T06:59:00+09:00"));
    }
    drop(world);
    screen.connect();
    // From Wednesday to Thursday. Today, a Sunday, there was none.
    screen.wait("the close of Wednesday", |s| {
        base(&s.store, "AAPL") == Some(won(190))
    });
    let hours = screen.seen().store.hours.clone();
    assert!(
        hours.iter().all(|h| h.session == Session::Closed),
        "{hours:?}"
    );
    let opens = hours[0].until.unwrap();
    assert_eq!(
        (hours[0].country, opens),
        (Country::Us, time("2026-07-06T09:00:00+09:00"))
    );
}

#[test]
fn a_chart_that_ends_with_yesterday_doesnt_take_away_what_was_traded_today() {
    let mut screen = Screen::off();
    let mut world = screen.server.world();
    world.set_clock(MORNING);
    world.has_today = false;
    drop(world);
    screen.connect();
    screen.send(Command::Open(symbol("AAPL")));
    let traded = |s: &super::screen::Seen| {
        let quote = s.store.quotes.get(&symbol("AAPL"))?;
        Some((quote.volume?, quote.turnover?))
    };
    screen.wait("the ranking", |s| traded(s).is_some());
    // From now on only the chart can say something about it.
    let odd = Act::Say(400, refusal("odd"));
    let mut world = screen.server.world();
    world.trouble("GET", "/api/v1/rankings", odd, usize::MAX);
    drop(world);
    let charts = |calls: Vec<Seen>| {
        let is_day = |s: &&Seen| s.query["symbol"] == "AAPL" && s.query["interval"] == "1d";
        calls.iter().filter(is_day).count()
    };
    let before = charts(asked(&screen, "/api/v1/candles"));
    screen.send(Command::Refresh);
    screen.server.wait("another chart", |w| {
        charts(w.calls("GET", "/api/v1/candles")) > before
    });
    screen.rest();
    let mut world = screen.server.world();
    world.prices.insert("AAPL".into(), dec!(201));
    drop(world);
    screen.wait("the next price", |s| {
        s.store.quotes[&symbol("AAPL")].price == dec!(201)
    });
    assert_eq!(traded(&screen.seen()), Some((dec!(1_000), dec!(123_456))));
}

#[test]
fn notable_stocks_are_american_first_and_only_say_what_is_known() {
    let screen = Screen::connected();
    screen.wait("names", |s| {
        let notable = &s.store.notable;
        notable.len() == 6 && notable.iter().all(|n| n.name.starts_with("종목"))
    });
    let notable = screen.seen().store.notable.clone();
    let countries: Vec<Country> = notable.iter().map(|n| n.symbol.country()).collect();
    let (us, kr) = (Country::Us, Country::Kr);
    assert_eq!(countries, [us, us, us, kr, kr, kr]);
    let reasons =
        |i: usize| -> Vec<&str> { notable[i].reasons.iter().map(|r| r.text.as_str()).collect() };
    assert_eq!(
        reasons(0),
        ["미국 거래대금 1위", "미국 상승률 1위", "미국 하락률 1위"]
    );
    // The one with the most reasons of its country.
    let expected = [
        "거래대금 2위",
        "상승률 2위",
        "하락률 2위",
        "외국인 순매수 1위",
        "기관 순매수 1위",
    ];
    assert_eq!(
        (notable[3].symbol.as_str(), reasons(3)),
        ("005930", expected.into())
    );
    assert_eq!(notable[3].reasons[3].kind, ReasonKind::ForeignBuying);
    assert!(
        notable
            .iter()
            .all(|n| n.price.is_some() && n.change_rate.is_some())
    );
    // Risky ones are left out where the API can do that.
    let all = asked(&screen, "/api/v1/rankings");
    assert!(
        all.iter()
            .all(|s| s.query["excludeInvestmentCaution"] == "true")
    );
}

#[test]
fn indicators_begin_with_america() {
    let screen = Screen::connected();
    let of_broker = INDICATORS.iter().filter(|kind| {
        let is_listed = ["USDKRW", "KOSPI", "KOSDAQ"].contains(&kind.id);
        kind.is_fund || is_listed || kind.id.starts_with("KR_BOND")
    });
    let all: Vec<&str> = of_broker.map(|kind| kind.id).collect();
    assert_eq!(all.len(), 21);
    screen.wait("all lines", |s| {
        let indicators = &s.store.indicators;
        indicators.len() == all.len()
            && indicators
                .iter()
                .all(|i| i.change.is_some() && i.history.len() > 1)
    });
    assert_eq!(ids(&screen), all);
    let seen = screen.seen();
    let of = |id: &str| seen.store.indicators.iter().find(|i| i.id == id).unwrap();
    assert_eq!(of("SPY").value, dec!(600));
    assert_eq!(of("SPY").change_rate.unwrap(), dec!(0.020408));
    // The middle rate, without what the broker takes.
    assert_eq!(of("USDKRW").value, dec!(1_400));
    assert_eq!(of("KOSPI").value, dec!(2_812.45));
    assert_eq!(of("KR_BOND_3Y").change_rate, None);
}

#[test]
fn the_years_before_of_funds_and_indices_follow() {
    let mut screen = Screen::off();
    for name in ["SPY", "INDEX"] {
        let closes = (1..=1_500).map(won).collect();
        screen.server.world().daily.insert(name.into(), closes);
    }
    screen.connect();
    screen.wait("five years", |s| {
        let of = |id| s.store.indicators.iter().find(|i| i.id == id);
        let has_all = |id| of(id).is_some_and(|i| i.history.len() >= 1_300);
        ["SPY", "KOSPI", "KR_BOND_10Y"].into_iter().all(has_all)
    });
    let seen = screen.seen();
    for indicator in &seen.store.indicators {
        let days = indicator.history.windows(2);
        assert!(
            days.into_iter().all(|two| two[0].0 < two[1].0),
            "{}",
            indicator.id
        );
    }
    drop(seen);
    // Once a day is enough.
    let path = "/api/v1/market-indicators/KOSPI/candles";
    let count = asked(&screen, path).len();
    screen.rest();
    assert_eq!(asked(&screen, path).len(), count);
}

#[test]
fn stocks_have_names_and_funds_are_known_as_such() {
    let screen = Screen::connected();
    screen.wait("the names", |s| {
        ["AAPL", "SPY", "005930"]
            .iter()
            .all(|t| s.store.stocks.contains_key(&symbol(t)))
    });
    let seen = screen.seen();
    let stock = |text| &seen.store.stocks[&symbol(text)];
    assert_eq!(
        (stock("AAPL").name.as_str(), stock("AAPL").is_etf),
        ("종목 AAPL", false)
    );
    assert!(stock("SPY").is_etf);
    assert_eq!(stock("AAPL").market, "NASDAQ");
}

fn shares(seen: &super::screen::Seen) -> Option<Decimal> {
    seen.store.stocks.get(&symbol("AAPL"))?.shares_outstanding
}

#[test]
fn asking_for_new_data_brings_new_shares_and_stocks_that_nobody_knew() {
    let screen = Screen::connected();
    screen.send(Command::Watch(symbol("SPLT"), true));
    screen.wait("the shares", |s| shares(s) == Some(dec!(1_000_000)));
    screen.server.wait("the question", |w| {
        let has = |s: &Seen| s.query.values().any(|v| v.contains("SPLT"));
        w.seen.iter().any(has)
    });
    screen.rest();
    let mut world = screen.server.world();
    world.shares = dec!(4_000_000);
    world.prices.insert("SPLT".into(), dec!(50));
    drop(world);
    // Nobody asks for them all the time.
    screen.rest();
    assert_eq!(shares(&screen.seen()), Some(dec!(1_000_000)));
    screen.send(Command::Refresh);
    screen.wait("as many as there are now", |s| {
        shares(s) == Some(dec!(4_000_000))
    });
    screen.wait("its price", |s| {
        s.store.quotes.contains_key(&symbol("SPLT"))
    });
}

#[test]
fn an_app_that_runs_for_weeks_hears_of_new_shares() {
    let mut screen = Screen::off();
    // An hour lasts less than a second.
    screen.pace.second = Duration::from_micros(200);
    screen.connect();
    screen.wait("the shares", |s| shares(s) == Some(dec!(1_000_000)));
    screen.server.world().shares = dec!(4_000_000);
    screen.wait("as many as there are now", |s| {
        shares(s) == Some(dec!(4_000_000))
    });
}

/// Searches until the list has come.
#[track_caller]
fn find(screen: &Screen, text: &str) -> Vec<String> {
    for _ in 0..200 {
        screen.send(Command::Search(text.into()));
        screen.wait("an answer", |s| {
            s.store.found.as_ref().is_some_and(|(t, _)| t == text)
        });
        let found = screen.seen().store.found.take().unwrap().1;
        if !found.is_empty() {
            return found.iter().map(|s| s.symbol.to_string()).collect();
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("nothing found for {text}");
}

#[test]
fn stocks_are_found_by_code_and_by_both_names() {
    let mut screen = Screen::connected();
    assert_eq!(find(&screen, "nvd"), ["NVDA"]);
    assert_eq!(find(&screen, "tsla inc"), ["TSLA"]);
    assert_eq!(find(&screen, "종목 0006"), ["000660"]);
    // The list is kept for the day.
    let count = asked(&screen, "/api/v1/stocks/all").len();
    assert_eq!(count, 7);
    screen.stop();
    screen.start();
    assert_eq!(find(&screen, "nvd"), ["NVDA"]);
    screen.wait("the connection", |s| !s.store.hours.is_empty());
    screen.rest();
    assert_eq!(asked(&screen, "/api/v1/stocks/all").len(), count);
}

#[test]
fn all_companies_are_told_with_prices_and_shares() {
    let screen = Screen::connected();
    screen.send(Command::LoadScreening);
    let listed = |s: &crate::tests::screen::Seen| {
        s.log.iter().find_map(|e| match e {
            Event::Listed(all, rate) => Some((all.clone(), *rate)),
            _ => None,
        })
    };
    screen.wait("all stocks", |s| listed(s).is_some());
    let (all, rate) = listed(&screen.seen()).unwrap();
    assert!(rate.is_some());
    let find = |text: &str| all.iter().find(|l| l.symbol == symbol(text));
    for text in ["AAPL", "005930"] {
        let stock = find(text).unwrap();
        assert!(
            stock.price > Decimal::ZERO && stock.shares.is_some(),
            "{text}"
        );
    }
    // A fund has no earnings.
    assert!(find("SPY").is_none());
    // Nobody needs them again within a minute.
    let count = asked(&screen, "/api/v1/stocks/all").len();
    screen.send(Command::LoadScreening);
    screen.rest();
    assert_eq!(asked(&screen, "/api/v1/stocks/all").len(), count);
}

#[test]
fn companies_in_the_same_business_are_found_from_the_widest_sector_down() {
    let mut screen = Screen::connected();
    screen.send(Command::LoadDetail(symbol("AAPL")));
    screen.wait("the sectors", |s| {
        s.store.sectors.contains_key(&symbol("AAPL"))
    });
    let found = screen.seen().store.sectors[&symbol("AAPL")].clone();
    let names: Vec<&str> = found.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["업종 111", "업종 11", "업종 1"]);
    assert_eq!(found[0].members, [symbol("NVDA"), symbol("AAPL")]);
    // Nobody has to look below a sector without the stock.
    assert!(asked(&screen, "/api/v1/sectors/21/stocks").is_empty());
    assert!(screen.seen().store.pressure.is_empty());
    // It is kept for the next start, too.
    screen.stop();
    screen.start();
    screen.wait("the connection", |s| !s.store.hours.is_empty());
    screen.send(Command::LoadDetail(symbol("NVDA")));
    screen.wait("the sectors", |s| {
        s.store.sectors.contains_key(&symbol("NVDA"))
    });
    assert_eq!(asked(&screen, "/api/v1/sectors").len(), 1);
    assert_eq!(asked(&screen, "/api/v1/sectors/1/stocks").len(), 1);
}

#[test]
fn what_is_borrowed_of_a_korean_stock_is_told() {
    let screen = Screen::connected();
    screen.send(Command::Open(symbol("005930")));
    screen.wait("the stock", |s| {
        s.store.stocks.contains_key(&symbol("005930"))
    });
    screen.send(Command::LoadDetail(symbol("005930")));
    screen.wait("the pressure", |s| !s.store.pressure.is_empty());
    let found = screen.seen().store.pressure[&symbol("005930")].clone();
    let short: Vec<f64> = found.sold_short.iter().map(|(_, part)| *part).collect();
    assert_eq!(short, [0.03, 0.05]);
    assert_eq!(found.on_credit.len(), 1);
    assert_eq!(found.lent.len(), 1);
    assert!(found.lent[0].1 > 0.0);
}

#[test]
fn what_is_lent_of_a_stock_doesnt_depend_on_what_was_open_before() {
    let screen = Screen::connected();
    screen.rest();
    // It is neither held nor in a ranking.
    let stock = symbol("196170");
    assert!(!screen.seen().store.stocks.contains_key(&stock));
    screen.send(Command::LoadDetail(stock.clone()));
    screen.wait("the pressure", |s| s.store.pressure.contains_key(&stock));
    assert_eq!(screen.seen().store.pressure[&stock].lent.len(), 1);
}

#[test]
fn a_stock_that_nobody_knows_doesnt_stop_the_others() {
    let screen = Screen::connected();
    screen.send(Command::Watch(symbol("NOPE"), true));
    screen.send(Command::Watch(symbol("BAD CODE,X"), true));
    screen.send(Command::Watch(symbol("TSLA"), true));
    screen.wait("the price", |s| {
        s.store.quotes.contains_key(&symbol("TSLA"))
    });
    screen.rest();
    let before = screen.server.world().seen.len();
    screen
        .server
        .world()
        .prices
        .insert("TSLA".into(), dec!(301));
    screen.wait("the next price", |s| {
        s.store.quotes[&symbol("TSLA")].price == dec!(301)
    });
    screen.rest();
    let world = screen.server.world();
    let has = |s: &Seen, text: &str| s.query.values().any(|v| v.contains(text));
    assert!(
        !world
            .seen
            .iter()
            .any(|s| has(s, "BAD") || s.path.contains("BAD"))
    );
    // It was asked for once and isn't again.
    assert!(world.seen.iter().any(|s| has(s, "NOPE")));
    assert!(!world.seen[before..].iter().any(|s| has(s, "NOPE")));
    drop(world);
    // They stay in the list, which belongs to the user.
    assert_eq!(screen.seen().store.watched.len(), 3);
}

#[test]
fn what_the_user_watches_is_kept() {
    let mut screen = Screen::connected();
    for (text, is_on) in [
        ("TSLA", true),
        ("005930", true),
        ("TSLA", false),
        ("NVDA", true),
    ] {
        screen.send(Command::Watch(symbol(text), is_on));
    }
    let expected = [symbol("005930"), symbol("NVDA")];
    screen.wait("the list", |s| s.store.watched == expected);
    screen.stop();
    screen.start();
    screen.wait("the list", |s| s.store.watched == expected);
}

#[test]
fn what_the_user_watches_stays_in_their_order() {
    let mut screen = Screen::connected();
    let all = |text: &str| text.split(' ').map(symbol).collect::<Vec<_>>();
    for symbol in all("TSLA 005930 NVDA AAPL") {
        screen.send(Command::Watch(symbol, true));
    }
    screen.wait("the list", |s| s.store.watched.len() == 4);
    // One of them is unknown, one is there twice, and one is missing.
    screen.send(Command::SortWatched(all("NVDA MSFT 005930 NVDA TSLA")));
    let sorted = all("NVDA 005930 TSLA AAPL");
    screen.wait("their order", |s| s.store.watched == sorted);
    screen.stop();
    screen.start();
    screen.wait("the same order", |s| s.store.watched == sorted);
    // What comes later stands behind the rest.
    screen.send(Command::Watch(symbol("MSFT"), true));
    let more = all("NVDA 005930 TSLA AAPL MSFT");
    screen.wait("one more", |s| s.store.watched == more);
}

#[test]
fn small_charts_come_without_asking_and_large_ones_when_a_stock_is_opened() {
    let screen = Screen::connected();
    let day = |text: &str| (symbol(text), Interval::Day);
    // For everything in the account, and for what the user watches.
    screen.wait("small charts", |s| {
        ["AAPL", "005930", "SPY"]
            .iter()
            .all(|t| s.store.candles.contains_key(&day(t)))
    });
    assert!(!screen.seen().store.candles.contains_key(&day("NVDA")));
    let closes: Vec<Decimal> = (1..=1500).map(Decimal::from).collect();
    screen
        .server
        .world()
        .daily
        .insert("NVDA".into(), closes.clone());
    screen.server.world().minutes = 500;
    screen.send(Command::Watch(symbol("NVDA"), true));
    screen.wait("one page", |s| {
        s.store
            .candles
            .get(&day("NVDA"))
            .is_some_and(|(c, _)| c.len() == 200)
    });
    screen.send(Command::Open(symbol("NVDA")));
    screen.wait("more than a year", |s| {
        s.store.candles[&day("NVDA")].0.len() > 390
    });
    screen.wait("the years before", |s| {
        s.store.candles[&day("NVDA")].0.len() >= 1300
    });
    let minute = (symbol("NVDA"), Interval::Minute);
    screen.wait("a whole session", |s| {
        s.store
            .candles
            .get(&minute)
            .is_some_and(|(c, _)| c.len() > 390)
    });
    // Newer candles are added, and everything stays in order.
    screen.server.world().set_clock("2026-07-02T23:40:00+09:00");
    screen.wait("new minutes", |s| {
        let last = s.store.candles[&minute].0.last().unwrap();
        last.at >= time("2026-07-02T23:40:00+09:00")
    });
    let seen = screen.seen();
    for key in [day("NVDA"), minute] {
        let (candles, origin) = &seen.store.candles[&key];
        assert!(candles.windows(2).all(|w| w[0].at < w[1].at), "{key:?}");
        assert_eq!(*origin, Origin::Live);
    }
    assert_eq!(
        seen.store.candles[&day("NVDA")].0.last().unwrap().close,
        dec!(1500)
    );
}

#[test]
fn a_chart_has_no_hole_after_a_long_sleep() {
    let screen = Screen::connected();
    screen.send(Command::Open(symbol("NVDA")));
    let minute = (symbol("NVDA"), Interval::Minute);
    screen.wait("minutes", |s| s.store.candles.contains_key(&minute));
    // Three hours later the newest page doesn't reach back to the old one.
    screen.server.world().set_clock("2026-07-03T02:30:00+09:00");
    screen.wait("new minutes", |s| {
        let last = s.store.candles[&minute].0.last().unwrap();
        last.at >= time("2026-07-03T02:30:00+09:00")
    });
    let seen = screen.seen();
    let candles = &seen.store.candles[&minute].0;
    let step = chrono::Duration::minutes(1);
    assert!(
        candles.windows(2).all(|w| w[1].at - w[0].at == step),
        "{}",
        candles.len()
    );
}

/// Until the socket follows this.
#[track_caller]
fn wait_heard(screen: &Screen, topic: &str) {
    let server = &screen.server;
    server.wait(topic, |_| server.is_heard(topic));
}

fn best_ask(store: &Store) -> Option<Decimal> {
    Some(store.books.get(&symbol("AAPL"))?.asks[0].price)
}

#[test]
fn a_book_from_before_doesnt_undo_the_one_of_the_socket() {
    let screen = Screen::connected();
    let gate = Arc::new(AtomicBool::new(false));
    let late = Act::Late(gate.clone());
    screen
        .server
        .world()
        .trouble("GET", "/api/v1/orderbook", late, 1);
    screen.send(Command::Open(symbol("AAPL")));
    screen.server.wait("the question", |w| {
        !w.calls("GET", "/api/v1/orderbook").is_empty()
    });
    wait_heard(&screen, "orderbook:us:AAPL");
    let level = |price: &str| json!([{"price": price, "volume": "7"}]);
    screen.server.publish(
        "orderbook:us:AAPL",
        json!({"timestamp": null, "asks": level("201.6"), "bids": level("201.4")}),
    );
    screen.wait("the book", |s| best_ask(&s.store) == Some(dec!(201.6)));
    gate.store(true, Ordering::Relaxed);
    screen.rest();
    assert_eq!(best_ask(&screen.seen().store), Some(dec!(201.6)));
}

#[test]
fn the_stock_on_screen_follows_every_trade() {
    let screen = Screen::connected();
    screen.send(Command::Open(symbol("AAPL")));
    wait_heard(&screen, "trade:us:AAPL");
    let now = || screen.server.world().now().to_rfc3339();
    let price = |s: &super::screen::Seen| s.store.quotes[&symbol("AAPL")].price;
    // The list of prices is behind the socket for a while and doesn't undo it.
    let old = time("2026-07-02T23:00:00+09:00");
    screen.server.world().traded.insert("AAPL".into(), old);
    screen.server.publish(
        "trade:us:AAPL",
        json!({"price": "201.5", "volume": "3", "timestamp": now()}),
    );
    screen.wait("the trade", |s| price(s) == dec!(201.5));
    screen.rest();
    assert_eq!(price(&screen.seen()), dec!(201.5));
    let level = |price: &str| json!([{"price": price, "volume": "7"}]);
    screen.server.publish(
        "orderbook:us:AAPL",
        json!({"timestamp": now(), "asks": level("201.6"), "bids": level("201.4")}),
    );
    screen.wait("the book", |s| best_ask(&s.store) == Some(dec!(201.6)));
    // As long as it tells everything, the book isn't asked for.
    let count = || asked(&screen, "/api/v1/orderbook").len();
    let before = count();
    screen.rest();
    assert_eq!(count(), before);

    // Without it everything goes on a little slower.
    screen.server.set_deaf(true);
    screen.server.cut();
    screen.server.world().traded.clear();
    screen
        .server
        .world()
        .prices
        .insert("AAPL".into(), dec!(203));
    screen.wait("the price", |s| price(s) == dec!(203));
    screen.wait("the book", |s| best_ask(&s.store) == Some(dec!(203.01)));
    assert!(count() > before);
    screen.server.set_deaf(false);
    wait_heard(&screen, "trade:us:AAPL");
    // Every list named all topics, as a new one replaces the one before.
    let last = screen.server.declared().pop().unwrap();
    assert_eq!(last.as_array().unwrap().len(), 5, "{last}");
}

#[test]
fn a_book_is_read_once_more_when_the_socket_begins_to_tell_about_it() {
    let screen = Screen::connected();
    screen.server.set_deaf(true);
    screen.server.cut();
    screen.send(Command::Open(symbol("AAPL")));
    screen.wait("the book", |s| best_ask(&s.store) == Some(dec!(200.01)));
    // It changes before anybody tells about it, and can't be read for a while.
    let odd = Act::Say(400, refusal("odd"));
    let mut world = screen.server.world();
    world.trouble("GET", "/api/v1/orderbook", odd, usize::MAX);
    world.prices.insert("AAPL".into(), dec!(203));
    drop(world);
    screen.server.set_deaf(false);
    wait_heard(&screen, "orderbook:us:AAPL");
    screen.rest();
    screen.server.world().calm();
    screen.wait("the book of now", |s| {
        best_ask(&s.store) == Some(dec!(203.01))
    });
}

#[test]
fn warnings_of_the_broker_are_notices() {
    let screen = Screen::connected();
    let stock = symbol("035420");
    let warning = json!([{"warningType": "INVESTMENT_WARNING", "exchange": "KRX",
        "startDate": "2026-07-01", "endDate": null}]);
    screen
        .server
        .world()
        .warnings
        .insert("035420".into(), warning);
    screen.send(Command::Open(stock.clone()));
    screen.wait("the notice", |s| {
        s.store.filings.get(&stock).is_some_and(|f| !f.is_empty())
    });
    let notice = screen.seen().store.filings[&stock][0].clone();
    assert_eq!(
        (notice.kind, notice.source.as_str()),
        (FilingKind::Notice, "토스증권")
    );
    assert_eq!(notice.title, "투자경고 종목 지정");
    assert!(notice.is_critical && notice.url.is_none());
    // Once it is over, an empty list says so.
    screen.server.world().warnings.clear();
    screen.wait("no notice", |s| s.store.filings[&stock].is_empty());
}

#[test]
fn a_warning_stays_while_the_broker_gets_too_many_requests() {
    const PATH: &str = "/api/v1/stocks/035420/warnings";
    let screen = Screen::connected();
    let stock = symbol("035420");
    let warning = json!([{"warningType": "INVESTMENT_WARNING", "exchange": "KRX",
        "startDate": "2026-07-01", "endDate": null}]);
    let mut world = screen.server.world();
    world.warnings.insert("035420".into(), warning);
    drop(world);
    screen.send(Command::Open(stock.clone()));
    let has_notice = |s: &super::screen::Seen| {
        let filings = s.store.filings.get(&stock);
        filings.is_some_and(|f| !f.is_empty())
    };
    screen.wait("the notice", has_notice);
    let mut world = screen.server.world();
    world.trouble("GET", PATH, Act::Busy("0"), usize::MAX);
    let before = world.calls("GET", PATH).len();
    drop(world);
    // One question and three repetitions, and then the next one.
    screen
        .server
        .wait("no answer", |w| w.calls("GET", PATH).len() > before + 4);
    assert!(has_notice(&screen.seen()));
}

#[test]
fn investors_are_only_known_for_korean_stocks() {
    let screen = Screen::connected();
    screen.send(Command::Open(symbol("005930")));
    screen.wait("who bought", |s| {
        s.store.flows.contains_key(&symbol("005930"))
    });
    let flows = screen.seen().store.flows[&symbol("005930")].clone();
    assert_eq!(flows[0].foreigner, Some(won(119_900)));
    assert_eq!(flows[0].individual, None);
    screen.send(Command::Open(symbol("AAPL")));
    screen.wait("nobody", |s| {
        s.store
            .flows
            .get(&symbol("AAPL"))
            .is_some_and(Vec::is_empty)
    });
    screen.rest();
    assert!(asked(&screen, "/api/v1/stocks/AAPL/investor-trading").is_empty());
}

#[test]
fn the_hours_of_both_markets_are_told_as_they_change() {
    let screen = Screen::connected_at(EVENING);
    let hours = |screen: &Screen| {
        let hours = screen.seen().store.hours.clone();
        hours
            .iter()
            .map(|h| (h.country, h.session, h.until.unwrap()))
            .collect::<Vec<_>>()
    };
    let expected = [
        (
            Country::Us,
            Session::Regular,
            time("2026-07-03T05:00:00+09:00"),
        ),
        (
            Country::Kr,
            Session::Closed,
            time("2026-07-03T08:00:00+09:00"),
        ),
    ];
    assert_eq!(hours(&screen), expected);
    screen.server.world().set_clock("2026-07-03T05:10:00+09:00");
    screen.wait("the next session", |s| {
        s.store.hours[0].session == Session::After
    });
    // The next day is a holiday in America only.
    screen.server.world().set_clock("2026-07-03T10:00:00+09:00");
    screen.wait("the Korean session", |s| {
        s.store.hours[1].session == Session::Regular
    });
    let expected = (
        Country::Us,
        Session::Closed,
        time("2026-07-06T09:00:00+09:00"),
    );
    assert_eq!(hours(&screen)[0], expected);
}

#[test]
fn asking_for_new_data_asks_for_everything_that_is_shown() {
    let screen = Screen::connected();
    screen.rest();
    let paths = [
        "/api/v1/rankings",
        "/api/v1/market-calendar/US",
        "/api/v1/conditional-orders",
    ];
    let before = paths.map(|path| asked(&screen, path).len());
    let count = screen.seen().log.len();
    screen.send(Command::Refresh);
    screen.server.wait("new answers", |w| {
        let mut all = paths.iter().zip(before);
        all.all(|(path, before)| w.calls("GET", path).len() > before)
    });
    // Nothing goes dark meanwhile.
    let log = &screen.seen().log[count..];
    assert!(!log.iter().any(|e| matches!(e, Event::NoAccount)));
}

const HOLDINGS: &str = "/api/v1/holdings";

/// When the real account was told, by what it says itself.
fn told(screen: &Screen) -> Vec<Time> {
    let seen = screen.seen();
    let all = seen.log.iter().filter_map(|e| match e {
        Event::Portfolio(p) if p.mode == TradeMode::Live => p.at,
        _ => None,
    });
    all.collect()
}

#[test]
fn an_account_in_which_nothing_changes_doesnt_look_old() {
    let screen = Screen::connected();
    screen.rest();
    let count = || told(&screen).len();
    let before = (count(), asked(&screen, HOLDINGS).len());
    let start = Instant::now();
    while count() < before.0 + 3 {
        assert!(start.elapsed() < Duration::from_secs(10), "it isn't told");
        std::thread::sleep(Duration::from_millis(5));
    }
    // But not every time that the broker is asked.
    let asked = asked(&screen, HOLDINGS).len() - before.1;
    assert!(asked > 6, "asked {asked} times");
}

#[test]
fn asking_for_new_data_tells_how_new_the_account_is() {
    let mut screen = Screen::off();
    // So slow that nothing is told again by itself.
    screen.pace.second = Duration::from_secs(1);
    screen.connect();
    let before = *told(&screen).last().unwrap();
    std::thread::sleep(Duration::from_millis(20));
    screen.send(Command::Refresh);
    let is_newer = |s: &super::screen::Seen| {
        let real = s.store.account_portfolio.as_ref();
        real.and_then(|p| p.at).is_some_and(|at| at > before)
    };
    screen.wait("the same amounts, but new", is_newer);

    let refusal = json!({"error": {"code": "internal", "message": "no"}});
    let mut world = screen.server.world();
    world.trouble("GET", HOLDINGS, Act::Say(400, refusal), 1);
    drop(world);
    screen.send(Command::Refresh);
    screen.hear("계좌를 새로 고치지 못함");
}
