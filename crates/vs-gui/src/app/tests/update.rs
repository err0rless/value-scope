//! Another version of the app, in the settings.

use vs_core::Update;

use super::*;

fn with(update: Update) -> Hand {
    let mut hand = Hand::new(World::Sample);
    hand.engine.push(vs_core::Event::Update(update));
    hand.play("page 설정; rest");
    hand
}

#[test]
fn a_new_version_is_found_loaded_and_opened() {
    let mut hand = with(Update::Unknown);
    hand.click("업데이트 확인");
    hand.rest();
    assert!(hand.sent().contains(&Command::LookForUpdate));
    assert!(hand.has("9.0.0 버전이 있습니다"));
    hand.click("업데이트");
    hand.rest();
    assert!(hand.sent().contains(&Command::InstallUpdate));
    assert!(!hand.app().again.get());
    hand.click("다시 시작");
    assert!(hand.app().again.get());
}

#[test]
fn nothing_can_be_pressed_while_it_is_on_its_way() {
    for (update, text) in [
        (Update::Looking, "새 버전을 확인하는 중"),
        (
            Update::Loading("1.1.0".into(), 43),
            "1.1.0 버전을 받는 중 · 43%",
        ),
    ] {
        let hand = with(update);
        assert!(hand.has(text));
        for button in ["업데이트 확인", "업데이트", "다시 시작", "다시 시도"] {
            assert!(!hand.has(button), "{text}: {button}");
        }
    }
}

#[test]
fn what_failed_can_be_tried_again() {
    let version = Some("1.1.0".to_owned());
    for (new, wanted) in [
        (None, Command::LookForUpdate),
        (version, Command::InstallUpdate),
    ] {
        let mut hand = with(Update::Failed(new, "이유\n자세히".into()));
        assert!(hand.has("이유 자세히") && hand.has("릴리즈 페이지"));
        hand.click("다시 시도");
        assert!(hand.sent().contains(&wanted));
    }
}

#[test]
fn a_build_that_stays_as_it_is_only_tells_its_version() {
    let hand = with(Update::Off);
    assert!(hand.has(concat!("ValueScope ", env!("CARGO_PKG_VERSION"))));
    assert!(!hand.has("업데이트 확인"));
}

/// The longest reason leaves the buttons their room, in the smallest window too.
#[test]
fn a_long_reason_is_cut() {
    let mut hand = Hand::with(World::Sample, crate::LEAST, 1.0, None);
    let why = "아주 긴 이유 ".repeat(60);
    hand.engine
        .push(vs_core::Event::Update(Update::Failed(None, why)));
    hand.play("page 설정; rest");
    let (again, page) = (hand.place("다시 시도"), hand.place("릴리즈 페이지"));
    assert!(again.right() < page.left() && page.right() < crate::LEAST[0]);
}
