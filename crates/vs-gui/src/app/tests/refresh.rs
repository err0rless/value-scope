//! How the button for something newer answers, on both pages that have it.

use std::collections::HashSet;

use vs_core::chrono::Duration as Passed;

use super::*;

const REFRESH: &str = "새로 고침 (F5)";
const PAGES_WITH_IT: [&str; 2] = ["page 홈", "page 계좌"];

impl Hand {
    /// What it looks like, wherever it is.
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
fn it_turns_until_there_is_something_newer() {
    let keys: [&dyn Fn(&mut Hand); 3] = [
        &|hand| hand.click(REFRESH),
        &|hand| hand.key(Modifiers::NONE, Key::F5),
        &|hand| hand.key(Modifiers::COMMAND, Key::R),
    ];
    for (page, ask) in PAGES_WITH_IT.iter().flat_map(|p| keys.map(|ask| (p, ask))) {
        let mut hand = Hand::new(World::Live);
        hand.play(page);
        hand.play("gone; rest");
        let before = hand.arrow();
        hand.engine.forget();
        ask(&mut hand);
        assert_eq!(hand.sent(), [Command::Refresh]);
        hand.play("gone");
        for _ in 0..6 {
            hand.steps(SECOND / 2);
            assert!(hand.turned(&before), "{page}");
            assert!(hand.pause() < Duration::from_millis(30));
        }
        hand.renew();
        hand.steps(SECOND * 3 / 2);
        assert!(!hand.turned(&before), "{page}: it stays askew");
        assert!(hand.pause() > Duration::from_millis(30));
    }
}

#[test]
fn it_turns_at_least_once() {
    for (page, is_known_at_once) in PAGES_WITH_IT.iter().flat_map(|p| [(p, false), (p, true)]) {
        let world = match is_known_at_once {
            true => World::Live,
            // Nobody has anything newer than the samples.
            false => World::Sample,
        };
        let mut hand = Hand::new(world);
        hand.play(page);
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
            assert!(frames < SECOND * 2, "{page}, {world:?}: it doesn't stop");
        }
        // That is about as long as one turn takes.
        assert!(frames > SECOND / 2, "{page}, {world:?}: {frames} frames");
        assert!(angles.len() > SECOND / 2);
        hand.steps(2);
        assert!(hand.pause() > Duration::from_millis(30));
    }
}

#[test]
fn it_gives_up_quietly() {
    for page in PAGES_WITH_IT {
        let mut hand = Hand::new(World::Live);
        hand.play(page);
        hand.play("gone; rest");
        let before = hand.arrow();
        let texts = hand.texts();
        hand.key(Modifiers::NONE, Key::F5);
        hand.steps(SECOND * 15 / 2);
        assert!(hand.turned(&before));
        hand.steps(SECOND * 2);
        assert!(!hand.turned(&before));
        assert!(hand.pause() > Duration::from_millis(30));
        assert_eq!(hand.texts(), texts, "{page}");
        // It doesn't wait for what can't come.
        hand.key(Modifiers::NONE, Key::F5);
        hand.steps(SECOND);
        assert!(hand.turned(&before));
        let failed = Link::Failed("연결이 끊겼습니다.".into());
        hand.engine.push(vs_core::Event::Link(Source::Toss, failed));
        hand.steps(SECOND * 3 / 2);
        assert!(!hand.turned(&before), "{page}");
    }
}

/// The question is the same wherever it was asked.
#[test]
fn it_turns_on_every_page_that_has_it() {
    let mut hand = Hand::new(World::Live);
    hand.play("page 계좌; gone; rest");
    let before = hand.arrow();
    hand.play("page 뉴스; key F5; page 홈");
    assert!(hand.turned(&before));
    hand.play("page 계좌; gone");
    assert!(hand.turned(&before));
    hand.renew();
    hand.steps(SECOND * 3 / 2);
    assert!(!hand.turned(&before));
}
