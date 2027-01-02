//! The page with the details of a company in English: nothing of it is in Korean, in whatever
//! state it is, and its search finds figures by what people call them.

use vs_core::{Language, speak_here};

use super::*;
use crate::app::detail::find::{self, Entry};

/// A bank, a company that pays nothing and one with a loss say other things than the rest.
const STOCKS: [&str; 5] = ["NVDA", "KO", "AAPL", "005930", "000660"];

fn is_hangul(c: char) -> bool {
    matches!(c, '가'..='힣' | 'ㄱ'..='ㅣ')
}

fn deep(world: World, symbol: &str, size: [f32; 2]) -> Hand {
    speak_here(Language::English);
    let mut hand = Hand::with(world, size, 1.0, None);
    hand.play(&format!("detail {symbol}"));
    hand
}

/// High enough for all of the page at once.
const WHOLE: [f32; 2] = [1080.0, 5600.0];

fn all_of(hand: &mut Hand, symbol: &str) -> Vec<Entry> {
    let (app, symbol) = (hand.app(), Symbol::new(symbol));
    find::entries(&app.store, &mut app.detail, &symbol, crate::now()).unwrap_or_default()
}

/// What is seen and what is only read to somebody.
fn korean(hand: &Hand) -> Vec<String> {
    let nodes = hand.harness.query_all_by(|node| name_of(node).is_some());
    let names = nodes.filter_map(|node| name_of(&node.accesskit_node()));
    let all = hand.texts().into_iter().chain(names);
    all.filter(|text| text.contains(is_hangul)).collect()
}

#[test]
fn nothing_on_the_page_is_in_korean() {
    for symbol in STOCKS {
        let mut hand = deep(World::Sample, symbol, WHOLE);
        for step in ["rest", "click Quarterly; rest", "click Annual; rest"] {
            hand.play(step);
            assert_eq!(korean(&hand), [""; 0], "{symbol}: {step}");
        }
        for subject in [
            "Growth",
            "Profitability",
            "Financial health",
            "Shareholder returns",
        ] {
            let rows = hand.harness.query_all_by(|node| {
                let name = name_of(node).unwrap_or_default();
                node.role() == Role::RadioButton && name.starts_with(&format!("{subject}, "))
            });
            let name = rows
                .map(|row| name_of(&row.accesskit_node()).unwrap())
                .next();
            let name = name.unwrap_or_else(|| panic!("{symbol}: no row about {subject}"));
            hand.play(&format!("enter {name}"));
            hand.rest();
            assert_eq!(korean(&hand), [""; 0], "{symbol}: {subject}");
        }
        let hits = all_of(&mut hand, symbol);
        assert!(hits.len() > 120, "{symbol}: {}", hits.len());
        for hit in hits {
            assert!(!hit.spoken().contains(is_hangul), "{symbol}: {hit:?}");
        }
    }
}

/// Without figures, with strange ones, and on the page of a fund.
#[test]
fn nothing_is_in_korean_where_something_is_missing() {
    for symbol in ["NVDA", "005930"] {
        for world in [World::Empty, World::Broken] {
            let mut hand = deep(world, symbol, WHOLE);
            assert_eq!(korean(&hand), [""; 0], "{world:?} {symbol}");
            for hit in all_of(&mut hand, symbol) {
                assert!(!hit.spoken().contains(is_hangul), "{world:?}: {hit:?}");
            }
        }
        let mut hand = deep(World::Sample, symbol, WHOLE);
        hand.play(&format!("loses {symbol}; rest"));
        assert_eq!(korean(&hand), [""; 0], "{symbol} at a loss");
        let mut hand = deep(World::Sample, symbol, WHOLE);
        hand.play(&format!("pays {symbol} 5 3; detail {symbol}"));
        assert!(hand.has("An ETF is not the stock of one company."));
        assert_eq!(korean(&hand), [""; 0]);
    }
}

/// What a figure says under the pointer or with the focus.
#[test]
fn no_explanation_is_in_korean() {
    for symbol in ["NVDA", "005930"] {
        let mut hand = deep(World::Sample, symbol, WHOLE);
        let nodes = hand.harness.query_all_by(|node| {
            node.role() == Role::Label && node.data().supports_action(Action::Focus)
        });
        let names: Vec<String> = nodes
            .filter_map(|node| name_of(&node.accesskit_node()))
            .collect();
        assert!(names.len() > 60, "{symbol}: {}", names.len());
        for name in names {
            // Several have the same name, and say the same.
            let place = hand.places(&name).first().copied();
            let Some(place) = place else { continue };
            hand.point(Pos2::new(place.left() + 20.0, place.center().y));
            hand.steps(50);
            assert_eq!(korean(&hand), [""; 0], "{symbol}: {name}");
        }
    }
}

#[test]
fn a_figure_is_found_by_its_usual_names() {
    let mut hand = deep(World::Sample, "005930", crate::LEAST);
    let all = all_of(&mut hand, "005930");
    for (typed, name, part) in [
        ("p/e", "P/E", "Valuation"),
        ("pe", "P/E", "Valuation"),
        ("per", "P/E", "Valuation"),
        ("PER", "P/E", "Valuation"),
        ("price to earnings", "P/E", "Valuation"),
        ("earnings yield", "P/E", "Valuation"),
        ("pbr", "P/B", "Valuation"),
        ("price to book", "P/B", "Valuation"),
        ("ev", "Enterprise value (EV)", "Valuation"),
        ("ev ebitda", "EV/EBITDA", "Valuation"),
        ("market cap", "Market cap", "Valuation"),
        ("fcf", "Free cash flow (FCF)", "Cash flow"),
        ("free cash flow", "Free cash flow (FCF)", "Cash flow"),
        ("ocf", "Operating cash flow", "Cash flow"),
        ("capex", "Capex", "Cash flow"),
        ("debt", "Debt", "Balance sheet"),
        ("net debt", "Net debt", "Balance sheet"),
        ("debt ratio", "Liabilities/equity", "Balance sheet"),
        ("equity", "Equity", "Balance sheet"),
        ("sales", "Revenue", "Income statement"),
        ("revenue", "Revenue", "Income statement"),
        ("net profit", "Net income", "Income statement"),
        ("ebit", "Operating income", "Income statement"),
        ("r&d", "R&D", "Income statement"),
        ("operating margin", "Operating margin", "Profitability"),
        ("margin operating", "Operating margin", "Profitability"),
        ("roe", "ROE", "Profitability"),
        ("return on equity", "ROE", "Profitability"),
        ("dividend", "Dividends", "Section"),
        ("dividend yield", "Dividend yield", "Valuation"),
        ("dps", "Dividend per share", "Per share"),
        ("payout ratio", "Payout ratio", "Shareholder returns"),
        ("buyback", "Buybacks", "Shareholder returns"),
        ("ex-date", "Past dividends", "Section"),
        ("ytd", "Year to date", "Price change"),
        ("52 week high", "52-week high", "Price range and volatility"),
        ("mdd", "1-year max drawdown", "Price range and volatility"),
        ("short", "Short selling", "Borrowed shares and money"),
        ("peers", "Industry comparison", "Section"),
        ("growth", "Growth", "Summary"),
        // Who is used to the Korean names finds the same.
        ("영업이익률", "Operating margin", "Profitability"),
        ("시총", "Market cap", "Valuation"),
        ("배당", "Dividends", "Section"),
        ("공매도", "Short selling", "Borrowed shares and money"),
    ] {
        let found = find::search(&all, typed);
        let first = found.first().map(|entry| (&*entry.name, entry.part));
        assert_eq!(first, Some((name, part)), "{typed}");
    }
    for typed in ["qqqq", "samsung", "?", "  "] {
        assert!(find::search(&all, typed).is_empty(), "{typed}");
    }
}

/// A line that gets a new name would lose the other ones without anybody noticing.
#[test]
fn every_other_name_belongs_to_a_line() {
    let both = ["NVDA", "005930"];
    let both = both.map(|symbol| all_of(&mut deep(World::Sample, symbol, crate::LEAST), symbol));
    for name in find::known() {
        let is_there = both.iter().flatten().any(|entry| entry.name == name);
        assert!(is_there, "nothing is called {name}");
    }
}

#[test]
fn no_two_hits_look_the_same() {
    for world in [World::Sample, World::Extreme, World::Broken] {
        for symbol in ["NVDA", "005930"] {
            let all = all_of(&mut deep(world, symbol, crate::LEAST), symbol);
            for (i, entry) in all.iter().enumerate() {
                let same = |other: &&Entry| (&other.name, other.part) == (&entry.name, entry.part);
                let count = all[i..].iter().filter(same).count();
                assert_eq!(count, 1, "{world:?} {symbol}: {entry:?}");
            }
        }
    }
}

#[test]
fn the_page_goes_to_what_was_found() {
    let mut hand = deep(World::Sample, "NVDA", crate::LEAST);
    for (typed, seen) in [
        ("net debt", "Net debt"),
        ("dps", "Dividend per share"),
        ("peers", "Industry comparison"),
    ] {
        hand.play(&format!(
            "key G; run 9; text {typed}; run 3; key Enter; run 45"
        ));
        assert!(hand.app().finder.is_none(), "{typed} leads nowhere");
        let words = hand.words();
        let window = hand.harness.ctx.content_rect();
        let is_there = |(text, at): &(String, Pos2)| text == seen && window.contains(*at);
        assert!(words.iter().any(is_there), "{typed}: {words:?}");
    }
}
