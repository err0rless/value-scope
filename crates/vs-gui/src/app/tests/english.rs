//! Nothing is in Korean while the app speaks English. Every page has a test of its own.

use vs_core::{Language, speak_here};

use super::*;

/// What the app says in Korean on purpose: the other language by its own name, and a word that
/// has to be found on a Korean page of the broker.
const ALLOWED: [&str; 2] = ["한국어", "허용 IP"];

fn is_korean(text: &str) -> bool {
    let rest = ALLOWED
        .iter()
        .fold(text.to_owned(), |text, allowed| text.replace(allowed, ""));
    rest.contains(|c| matches!(c, '가'..='힣' | 'ㄱ'..='ㅣ'))
}

fn english(world: World, size: [f32; 2]) -> Hand {
    speak_here(Language::English);
    let mut hand = Hand::with(world, size, 1.0, None);
    hand.arrange(Choices {
        language: Language::English,
        ..Choices::default()
    });
    hand
}

impl Hand {
    /// Everything in Korean, on the screen or only for a screen reader.
    fn korean(&self) -> Vec<String> {
        let nodes = self.harness.query_all_by(|node| name_of(node).is_some());
        let names = nodes.flat_map(|node| {
            let node = node.accesskit_node();
            [
                name_of(&node),
                node.value(),
                node.placeholder().map(Into::into),
            ]
        });
        let names = names.flatten();
        let mut all: Vec<String> = self.texts().into_iter().chain(names).collect();
        all.retain(|text| is_korean(text));
        all
    }
}

/// Plays each script on a new screen and looks at every step of it, in a small and a large window,
/// and in both kinds of money.
fn check(world: World, scripts: &[&str]) {
    let mut found = std::collections::BTreeSet::new();
    // The others look the same in a large window, which takes long to draw.
    let sizes: &[[f32; 2]] = match world {
        World::Sample => &[crate::LEAST, [1360.0, 860.0]],
        _ => &[crate::LEAST],
    };
    for &size in sizes {
        for trades in [false, true] {
            for script in scripts {
                let mut hand = english(world, size);
                hand.app().trades = trades;
                for step in script.split(';') {
                    hand.play(step);
                    hand.play("rest");
                    found.extend(hand.korean().into_iter().map(|text| (*script, text)));
                }
            }
        }
    }
    assert!(found.is_empty(), "{} texts: {found:#?}", found.len());
}

/// What is below the window as well.
const DOWN: &str = "scroll -12; wheel -12; wheel -12; wheel -40";

fn whole(page: &str) -> String {
    format!("{page}; {DOWN}")
}

#[test]
fn home() {
    check(World::Sample, &["page 홈"]);
    check(World::Live, &["page 홈; markets closed"]);
    check(World::Empty, &["page 홈"]);
    check(World::Broken, &["page 홈"]);
}

#[test]
fn account() {
    for world in [World::Sample, World::Live, World::Empty, World::Broken] {
        check(world, &["page 계좌; wheel -40"]);
    }
}

#[test]
fn income() {
    check(
        World::Live,
        &[
            "income; wheel -40",
            "receives partly; income; wheel -40",
            "stall; income",
        ],
    );
    check(World::Sample, &["income; wheel -40"]);
}

#[test]
fn stock() {
    let korea = whole("open 005930");
    let america = whole("open NVDA");
    check(World::Sample, &[&america, &korea]);
}

#[test]
fn details() {
    let korea = whole("detail 005930");
    let america = whole("detail NVDA");
    check(World::Sample, &[&america, &korea]);
}

#[test]
fn trade() {
    for world in [World::Sample, World::Live] {
        check(world, &["trade NVDA; wheel -40", "trade 005930; wheel -40"]);
    }
}

#[test]
fn markets() {
    for world in [World::Sample, World::Live, World::Empty, World::Broken] {
        check(world, &["page 시장; wheel -40"]);
    }
    check(
        World::Sample,
        &[
            "page 시장; click Fed funds rate; click USD/KRW",
            "page 시장; click US 10Y Treasury; click Yield curve",
        ],
    );
}

#[test]
fn screener() {
    check(
        World::Sample,
        &[
            "page 시장; click Screener; click Cheap and profitable; click Back to profit; wheel -40",
            "page 시장; click Screener; click Filter P/E; click Type P/E; click Korean stocks only",
        ],
    );
    for world in [World::Empty, World::Broken] {
        check(world, &["page 시장; click Screener"]);
    }
}

#[test]
fn news() {
    check(
        World::Sample,
        &[
            "page 뉴스; wheel -40",
            "page 뉴스; click By sector; wheel -40",
            "page 뉴스; click By stock; wheel -40",
        ],
    );
    for world in [World::Empty, World::Broken] {
        check(world, &["page 뉴스", "page 뉴스; click By stock"]);
    }
}

#[test]
fn settings() {
    for world in [World::Sample, World::Live, World::Empty, World::Broken] {
        check(world, &["page 설정; wheel -40"]);
    }
}

#[test]
fn dialogs() {
    type Open = fn() -> Dialog;
    let all: [Open; 7] = [
        || Dialog::Mode,
        || Dialog::Storage,
        || Dialog::ResetPaper,
        || Dialog::ForgetToss,
        || Dialog::ForgetDart,
        || Dialog::ForgetTiingo,
        || Dialog::DeleteRule {
            id: "1".into(),
            name: "rule".into(),
        },
    ];
    let mut found = Vec::new();
    for world in [World::Sample, World::Live] {
        for dialog in all {
            let mut hand = english(world, crate::LEAST);
            hand.app().open(dialog());
            hand.rest();
            found.extend(hand.korean());
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn search_and_questions() {
    check(
        World::Sample,
        &[
            "key ctrl+F; rest; text app; rest",
            "key ctrl+J",
            "open NVDA; key ctrl+J",
            "say Saved/All of it; rest",
        ],
    );
    check(
        World::Live,
        &[
            "working 12 briefing; read briefing",
            "failed 3 briefing; read briefing",
        ],
    );
}

/// A Korean name still finds its stock.
#[test]
fn korean_words_find_stocks() {
    let mut hand = english(World::Sample, crate::LEAST);
    hand.play("key ctrl+F; rest; text 삼성전자; rest");
    assert!(hand.has("Samsung Electronics"), "{:?}", hand.texts());
}
