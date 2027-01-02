//! The amounts of the account, and how they go from one currency to the other.

use std::collections::HashSet;

use super::*;

/// Seconds after which everything has come to rest that doesn't wait for anything.
const ONCE: usize = SECOND * 3 / 2;

impl Hand {
    /// How often this is painted.
    pub fn count(&self, text: &str) -> usize {
        self.texts().iter().filter(|other| *other == text).count()
    }
}

#[test]
fn another_currency_never_shows_an_amount_that_is_not_true() {
    for (world, page) in [
        (World::Sample, "page 계좌"),
        (World::Live, "page 계좌"),
        (World::Live, "income"),
        (World::Sample, "income; click 연도별로 보기; rest"),
    ] {
        let mut hand = Hand::new(world);
        hand.play(page);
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
                "{world:?} {page}: {text}"
            );
        }
    }
}

#[test]
fn a_second_click_turns_the_amounts_around() {
    for page in ["page 계좌", "income"] {
        let mut hand = Hand::new(World::Sample);
        hand.play(page);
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
            assert!(hand.painted() == before, "{page} after {frames} frames");
        }
    }
}

#[test]
fn nothing_else_moves_when_the_currency_changes() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 계좌; gone; rest");
    let won = hand.words();
    hand.click("달러로 보기");
    hand.play("gone; rest");
    let dollars = hand.words();
    let stays = won.iter().filter(|word| dollars.contains(word));
    // The words of the switch itself give way under the finger.
    let stays = stays.filter(|(text, _)| !["원화", "달러"].contains(&text.as_str()));
    let stays: Vec<_> = stays.collect();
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
    hand.play("page 계좌");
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
    hand.play("page 계좌");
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
