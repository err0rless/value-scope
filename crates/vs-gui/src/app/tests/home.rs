//! The amounts on the first page: how they go from one currency to the other, and how the button
//! for new ones answers.

use std::collections::HashSet;

use vs_core::chrono::Duration as Passed;

use super::*;

const REFRESH: &str = "새로 고침 (F5)";

/// Seconds after which everything has come to rest that doesn't wait for anything.
const ONCE: usize = SECOND * 3 / 2;

impl Hand {
    /// How often this is painted.
    fn count(&self, text: &str) -> usize {
        self.texts().iter().filter(|other| *other == text).count()
    }

    /// What the button for new amounts looks like, wherever it is.
    fn arrow(&self) -> Vec<(i32, i32, Color32)> {
        let place = self.place(REFRESH);
        let painted = self.painted().into_iter();
        let painted = painted.filter(|(at, _)| place.contains(*at));
        painted
            .map(|(at, color)| {
                let at = (at - place.center()) * 100.0;
                (at.x.round() as i32, at.y.round() as i32, color)
            })
            .collect()
    }

    /// Whether the arrow is somewhere else than it was.
    fn turned(&mut self, before: &[(i32, i32, Color32)]) -> bool {
        self.arrow() != before
    }

    /// The engine tells what there is as of a second later, which is the same.
    fn renew(&mut self) {
        let mut portfolio = self.app().store.portfolio().unwrap().clone();
        portfolio.at = portfolio.at.map(|at| at + Passed::seconds(1));
        self.engine.push(vs_core::Event::Portfolio(portfolio));
    }
}

#[test]
fn another_currency_never_shows_an_amount_that_is_not_true() {
    for world in [World::Sample, World::Live] {
        let mut hand = Hand::new(world);
        hand.rest();
        let won: HashSet<String> = hand.texts().into_iter().collect();
        hand.click("달러로 보기");
        let mut between = Vec::new();
        for _ in 0..ONCE {
            between.extend(hand.texts());
            hand.steps(1);
        }
        let dollars: HashSet<String> = hand.texts().into_iter().collect();
        assert!(won.symmetric_difference(&dollars).count() > 12);
        for text in between {
            // The unit is a part of its own.
            assert!(
                won.contains(&text) || dollars.contains(&text),
                "{world:?}: {text}"
            );
        }
    }
}

#[test]
fn a_second_click_turns_the_amounts_around() {
    let mut hand = Hand::new(World::Sample);
    hand.play("gone; rest");
    let before = hand.painted();
    for frames in [1, 6, 14, ONCE] {
        let at = hand.place("달러로 보기").center();
        hand.click_at(at);
        hand.steps(frames);
        assert!(hand.painted() != before);
        let at = hand.place("원화로 보기").center();
        hand.click_at(at);
        hand.play("gone; rest");
        assert!(hand.painted() == before, "after {frames} frames");
    }
}

#[test]
fn nothing_else_moves_when_the_currency_changes() {
    let mut hand = Hand::new(World::Sample);
    hand.play("gone; rest");
    let won = hand.words();
    hand.click("달러로 보기");
    hand.play("gone; rest");
    let dollars = hand.words();
    let stays: Vec<_> = won.iter().filter(|word| dollars.contains(word)).collect();
    // Names, prices, shares of the whole, the heads of the columns, and what is beside them.
    assert!(stays.len() > 60, "{}", stays.len());
    hand.click("원화로 보기");
    for _ in 0..ONCE {
        let words = hand.words();
        for (text, at) in &stays {
            let mut same = words.iter().filter(|(other, _)| other == text);
            assert!(
                same.any(|(_, other)| other.distance(*at) < 0.01),
                "{text} has moved"
            );
        }
        hand.steps(1);
    }
}

#[test]
fn the_chosen_word_gets_its_weight_from_the_other_one() {
    let mut hand = Hand::new(World::Sample);
    hand.rest();
    let counts = |hand: &Hand| ["원화", "달러"].map(|word| hand.count(word));
    let before = counts(&hand);
    hand.click("달러로 보기");
    hand.steps(4);
    // Both of them are on their way, with plain and with strong letters.
    assert_eq!(counts(&hand), before.map(|count| count + 1));
    hand.rest();
    assert_eq!(counts(&hand), before);
    // So are others of this kind.
    let before = hand.count("3개월");
    hand.click("3개월");
    hand.steps(4);
    assert_eq!(hand.count("3개월"), before + 1);
}

#[test]
fn screen_readers_hear_the_new_amount_at_once() {
    let mut hand = Hand::new(World::Sample);
    hand.rest();
    // The large number comes first.
    let total = |hand: &Hand| {
        let nodes = hand.harness.query_all_by(|n| n.role() == Role::Label);
        let names = nodes.filter_map(|node| name_of(&node.accesskit_node()));
        let mut sums = names.filter(|name| name.ends_with('원') || name.starts_with('$'));
        sums.next().unwrap()
    };
    assert!(total(&hand).ends_with('원'));
    hand.click("달러로 보기");
    hand.steps(1);
    assert!(total(&hand).starts_with('$'));
}

#[test]
fn the_button_turns_until_there_are_new_amounts() {
    let keys: [&dyn Fn(&mut Hand); 3] = [
        &|hand| hand.click(REFRESH),
        &|hand| hand.key(Modifiers::NONE, Key::F5),
        &|hand| hand.key(Modifiers::COMMAND, Key::R),
    ];
    for ask in keys {
        let mut hand = Hand::new(World::Live);
        hand.play("gone; rest");
        let before = hand.arrow();
        hand.engine.forget();
        ask(&mut hand);
        assert_eq!(hand.sent(), [Command::Refresh]);
        hand.play("gone");
        for _ in 0..6 {
            hand.steps(SECOND / 2);
            assert!(hand.turned(&before));
            assert!(hand.pause() < Duration::from_millis(30));
        }
        hand.renew();
        hand.steps(SECOND * 3 / 2);
        assert!(!hand.turned(&before), "it stays askew");
        assert!(hand.pause() > Duration::from_millis(30));
    }
}

#[test]
fn the_button_turns_at_least_once() {
    for is_known_at_once in [false, true] {
        let world = match is_known_at_once {
            true => World::Live,
            // Nobody has anything newer than the samples.
            false => World::Sample,
        };
        let mut hand = Hand::new(world);
        hand.play("gone; rest");
        let before = hand.arrow();
        hand.key(Modifiers::NONE, Key::F5);
        if is_known_at_once {
            hand.renew();
        }
        let mut angles = HashSet::new();
        let mut frames = 0;
        while hand.turned(&before) || frames == 0 {
            angles.insert(format!("{:?}", hand.arrow()));
            hand.steps(1);
            frames += 1;
            assert!(frames < SECOND * 2, "{world:?}: it doesn't stop");
        }
        // That is about as long as one turn takes.
        assert!(frames > SECOND / 2, "{world:?}: {frames} frames");
        assert!(angles.len() > SECOND / 2);
        hand.steps(2);
        assert!(hand.pause() > Duration::from_millis(30));
    }
}

#[test]
fn the_button_gives_up_quietly() {
    let mut hand = Hand::new(World::Live);
    hand.play("gone; rest");
    let before = hand.arrow();
    let texts = hand.texts();
    hand.key(Modifiers::NONE, Key::F5);
    hand.steps(SECOND * 15 / 2);
    assert!(hand.turned(&before));
    hand.steps(SECOND * 2);
    assert!(!hand.turned(&before));
    assert!(hand.pause() > Duration::from_millis(30));
    assert_eq!(hand.texts(), texts);
    // It doesn't wait for what can't come.
    hand.key(Modifiers::NONE, Key::F5);
    hand.steps(SECOND);
    assert!(hand.turned(&before));
    let failed = Link::Failed("연결이 끊겼습니다.".into());
    hand.engine.push(vs_core::Event::Link(Source::Toss, failed));
    hand.steps(SECOND * 3 / 2);
    assert!(!hand.turned(&before));
}
