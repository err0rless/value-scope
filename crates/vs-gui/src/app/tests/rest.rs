//! What moves comes to rest soon, and is in nobody's way until then.

use super::tour::{WAITING, tour};
use super::*;
use crate::ui::{motion, widgets};

/// What asks for a frame earlier than that still moves. The clock of a ticket and a cursor
/// that blinks wait longer.
const SOON: Duration = Duration::from_millis(30);

impl Hand {
    /// Waits until nothing moves, and returns how many seconds that takes.
    fn settle(&mut self, what: &str) -> f32 {
        let mut frames = 0;
        while self.pause() < SOON {
            assert!(frames < 2 * SECOND, "{what} still moves after 2 seconds");
            self.steps(1);
            frames += 1;
        }
        frames as f32 / SECOND as f32
    }
}

#[test]
fn everything_comes_to_rest() {
    tour(Choices::default(), crate::LEAST, false, |name, hand, _| {
        if WAITING.contains(&name) {
            hand.hold_still();
        }
        let pause = hand.pause();
        let moves = pause < SOON;
        moves
            .then(|| format!("asks for the next frame after {pause:?}"))
            .into_iter()
            .collect()
    });
}

/// Otherwise it asks for frame after frame at the end of every second.
#[test]
fn the_clock_of_a_question_waits_for_the_next_second() {
    let job = AiJob {
        id: 1,
        task: AiTask::Briefing,
        asked: crate::now(),
        state: AiState::Working,
    };
    for passed in 9_000..10_000 {
        let now = job.asked + vs_core::chrono::Duration::milliseconds(passed);
        let ctx = Context::default();
        let show = |ctx: &Context| assert_eq!(super::ai::seconds(ctx, now, &job), 9);
        let mut pause = Duration::ZERO;
        // A new context asks for frames of its own at first.
        for _ in 0..4 {
            let output = ctx.run(egui::RawInput::default(), show);
            pause = output.viewport_output[&ViewportId::ROOT].repaint_delay;
        }
        assert!(pause >= SOON, "{pause:?} after {passed} milliseconds");
        assert!(pause <= Duration::from_secs(1));
    }
}

#[test]
fn what_is_on_its_way_moves_only_where_it_can_be_seen() {
    let pause = |top: f32| {
        let ctx = Context::default();
        let mut pause = Duration::ZERO;
        // A new context asks for frames of its own at first.
        for _ in 0..4 {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    widgets::skeleton(ui, egui::pos2(20.0, top), 80.0, 12.0);
                });
            });
            pause = output.viewport_output[&ViewportId::ROOT].repaint_delay;
        }
        pause
    };
    assert!(pause(100.0) < SOON);
    // The page has been scrolled on.
    assert!(pause(-100.0) > Duration::from_secs(60));
}

/// A bar that only stands there looks like something that stays empty.
#[test]
fn what_is_on_its_way_moves_until_it_arrives() {
    let mut hand = Hand::new(World::Empty);
    hand.play("markets awaited");
    hand.rest();
    let pictures = |hand: &mut Hand| {
        let picture = |hand: &mut Hand| {
            hand.steps(SECOND / 5);
            format!("{:?}", hand.harness.output().shapes)
        };
        [picture(hand), picture(hand), picture(hand), picture(hand)]
    };
    let waiting = pictures(&mut hand);
    assert!(waiting.windows(2).any(|pair| pair[0] != pair[1]));
    let mut hand = Hand::new(World::Live);
    hand.settle("the start");
    let there = pictures(&mut hand);
    assert!(there.windows(2).all(|pair| pair[0] == pair[1]));
}

#[test]
fn nothing_keeps_the_user_waiting() {
    /// Seconds. Pages and sheets of Apple take about half a second.
    const MOST: f32 = 0.75;
    let mut hand = Hand::new(World::Live);
    hand.settle("the start");
    let mut check = |what: &str, act: &dyn Fn(&mut Hand)| {
        act(&mut hand);
        assert_eq!(hand.pause(), Duration::ZERO, "{what} comes without moving");
        let seconds = hand.settle(what);
        assert!(seconds < MOST, "{what} takes {seconds} seconds");
    };
    for name in ["종목", "뉴스", "매매", "시장", "홈", "계좌"] {
        check(name, &|hand| hand.click(name));
    }
    check("dollars", &|hand| hand.click("달러로 보기"));
    check("won", &|hand| hand.click("원화로 보기"));
    check("the closed eye", &|hand| hand.click("자산 숨기기 (Ctrl+H)"));
    check("the open eye", &|hand| hand.click("자산 보기 (Ctrl+H)"));
    check("the way to the dividends", &|hand| {
        hand.click("배당 화면 열기")
    });
    check("their years", &|hand| hand.click("연도별로 보기"));
    check("the same in dollars", &|hand| hand.click("달러로 보기"));
    check("and in won", &|hand| hand.click("원화로 보기"));
    check("all that has come", &|hand| {
        hand.click("받은 내역 모두 보기")
    });
    check("enough of it", &|hand| hand.play("enter 모든 내역 접기"));
    check("the way back", &|hand| hand.click("계좌 화면으로 돌아가기"));
    check("a stock that is taken", &|hand| {
        hand.play("pull 46 애플 상세 보기")
    });
    check("its new place", &|hand| hand.play("drop"));
    check("the order by value", &|hand| {
        hand.click("평가금액순으로 정렬")
    });
    check("a country that is taken", &|hand| {
        hand.play("pull 130 미국 순서 바꾸기")
    });
    check("its new place", &|hand| hand.play("drop"));
    check("a step with the keyboard", &|hand| {
        hand.play("focus 국내 순서 바꾸기; key alt+ArrowDown")
    });
    check("the search", &|hand| hand.key(Modifiers::COMMAND, Key::K));
    check("its end", &|hand| hand.key(Modifiers::NONE, Key::Escape));
    check("a question", &|hand| hand.key(Modifiers::COMMAND, Key::J));
    check("its end", &|hand| hand.key(Modifiers::NONE, Key::Escape));
    check("a dialog", &|hand| hand.click("거래 방식: 실거래"));
    check("another kind of money", &|hand| {
        hand.click("모의투자로 돌아가기")
    });
    check("other news", &|hand| hand.play("page 뉴스; click 분야별"));
    check("another order", &|hand| hand.click("최신순"));
    check("all about a field", &|hand| hand.click("반도체, 기사 7건"));
    check("another field", &|hand| hand.click("자동차, 기사 4건"));
    check("something of each", &|hand| hand.click("모든 분야 보기"));
    check("the other part of the market", &|hand| {
        hand.play("page 시장; click 종목 찾기")
    });
    check("ready-made conditions", &|hand| {
        hand.click("싸고 잘 버는 회사")
    });
    check("the other end of the list", &|hand| {
        hand.click("PER 낮은 순")
    });
    check("one more condition", &|hand| hand.click("PSR 조건"));
    check("one condition less", &|hand| hand.click("PBR 조건 빼기"));
    check("another limit", &|hand| {
        hand.play("focus ROE 최소; key ArrowRight")
    });
    check("numbers for it", &|hand| hand.click("ROE 숫자로 적기"));
    check("another country", &|hand| hand.click("미국 종목만"));
    check("all stocks", &|hand| hand.click("모두 지우기"));
    check("another multiple", &|hand| {
        hand.play("open NVDA; click PBR")
    });
    check("a longer past", &|hand| hand.click("3년, 종가"));
    check("the way deeper", &|hand| {
        hand.click("엔비디아 상세 화면 열기")
    });
    check("another subject", &|hand| hand.click("성장,"));
    check("its quarters", &|hand| hand.click("분기"));
    check("every dividend", &|hand| {
        hand.play("enter 지난 배당 모두 보기")
    });
    check("enough of them", &|hand| hand.play("enter 모든 배당 접기"));
    check("another figure", &|hand| hand.play("enter ROE 23.3%,"));
    check("another business", &|hand| {
        hand.play("enter 업종 고르기; rest; click 예시 산업");
    });
    check("the search for a figure", &|hand| {
        hand.key(Modifiers::NONE, Key::G)
    });
    check("its end", &|hand| hand.key(Modifiers::NONE, Key::Escape));
    check("a figure far away", &|hand| {
        hand.play("key G; rest; text 총주주환원율; rest; key Enter")
    });
    check("one that only a year has", &|hand| {
        hand.play("enter 분기; key G; rest; text roic; rest; key Enter")
    });
    check("the way back", &|hand| {
        hand.key(Modifiers::NONE, Key::Escape)
    });
    check("the way to an order", &|hand| {
        hand.click("엔비디아 매매 화면 열기")
    });
    check("a message", &|hand| {
        hand.play("say 주문했습니다/엔비디아 1주 매수");
        hand.steps(1);
    });
    check("the settings", &|hand| hand.click("설정"));
    check("the night", &|hand| hand.click("다크"));
    check("the day", &|hand| hand.click("라이트"));
    check("the models", &|hand| hand.play("enter AI 모델 고르기"));
    check("another model", &|hand| hand.click("Opus 5.6"));
}

#[test]
fn a_message_goes_away_by_itself() {
    let mut hand = Hand::new(World::Sample);
    hand.play("say 주문했습니다/엔비디아 1주 매수; rest");
    assert!(hand.has("알림: 주문했습니다"));
    hand.steps(SECOND * 5);
    assert!(!hand.has("알림: 주문했습니다"));
    hand.settle("the end of a message");
}

/// It would be kept with everything that was on it, for as long as the app runs.
#[test]
fn nothing_is_left_of_what_has_gone() {
    let mut hand = Hand::new(World::Live);
    let count = |hand: &Hand| motion::ghosts(&hand.harness.ctx);
    hand.play("open NVDA; hover PER; rest; say 주문했습니다/엔비디아 1주 매수; rest");
    assert_eq!(count(&hand), 2);
    hand.play("gone; run 360");
    assert!(!hand.has("알림: 주문했습니다"));
    assert_eq!(count(&hand), 0);
}

#[test]
fn a_message_waits_for_somebody_to_read_it() {
    let mut hand = Hand::new(World::Sample);
    hand.harness.input_mut().focused = false;
    hand.play("say 주문했습니다/엔비디아 1주 매수; rest");
    hand.steps(SECOND * 20);
    assert!(hand.has("알림: 주문했습니다"));
    hand.harness.input_mut().focused = true;
    hand.steps(SECOND * 6);
    assert!(!hand.has("알림: 주문했습니다"));
}

#[test]
fn without_animations_everything_is_there_at_once() {
    let mut hand = Hand::new(World::Sample);
    hand.app().still = Some(true);
    // The cursor in a field blinks nevertheless.
    let ctx = hand.harness.ctx.clone();
    ctx.all_styles_mut(|style| style.visuals.text_cursor.blink = false);
    hand.rest();
    let mut check = |what: &str, act: &dyn Fn(&mut Hand)| {
        act(&mut hand);
        // A sheet is laid out before it is shown, and egui paints twice after every input.
        hand.steps(4);
        let first = hand.painted();
        assert!(hand.pause() >= SOON, "{what} asks for more frames");
        hand.steps(12);
        assert!(hand.painted() == first, "{what} moves");
    };
    for name in ["종목", "뉴스", "매매", "시장", "홈", "계좌"] {
        check(name, &|hand| hand.click(name));
    }
    check("dollars", &|hand| hand.click("달러로 보기"));
    check("new amounts", &|hand| hand.click("새로 고침 (F5)"));
    check("the way to the dividends", &|hand| {
        hand.click("배당 화면 열기")
    });
    check("their years", &|hand| hand.click("연도별로 보기"));
    check("all that has come", &|hand| {
        hand.click("받은 내역 모두 보기")
    });
    check("the way back", &|hand| {
        hand.key(Modifiers::NONE, Key::Escape)
    });
    check("the closed eye", &|hand| hand.click("자산 숨기기 (Ctrl+H)"));
    check("a stock that is taken", &|hand| {
        hand.play("scroll -99; pull 46 애플 상세 보기")
    });
    check("its new place", &|hand| hand.play("drop"));
    check("a country that is taken", &|hand| {
        hand.play("pull 130 미국 순서 바꾸기")
    });
    check("its new place", &|hand| hand.play("drop"));
    check("the search", &|hand| hand.key(Modifiers::COMMAND, Key::K));
    check("its end", &|hand| hand.key(Modifiers::NONE, Key::Escape));
    check("a dialog", &|hand| hand.click("거래 방식: 모의투자"));
    check("its end", &|hand| hand.key(Modifiers::NONE, Key::Escape));
    check("a form", &|hand| hand.play("page 매매; enter 규칙 만들기"));
    check("its end", &|hand| hand.key(Modifiers::NONE, Key::Escape));
    check("other news", &|hand| hand.play("page 뉴스; click 분야별"));
    check("another order", &|hand| hand.click("최신순"));
    check("all about a field", &|hand| hand.click("반도체, 기사 7건"));
    check("another field", &|hand| hand.click("자동차, 기사 4건"));
    check("something of each", &|hand| hand.click("모든 분야 보기"));
    check("the other part of the market", &|hand| {
        hand.play("page 시장; click 종목 찾기")
    });
    check("ready-made conditions", &|hand| {
        hand.click("싸고 잘 버는 회사")
    });
    check("the other end of the list", &|hand| {
        hand.click("PER 낮은 순")
    });
    check("one more condition", &|hand| hand.click("PSR 조건"));
    check("one condition less", &|hand| hand.click("PBR 조건 빼기"));
    check("another limit", &|hand| {
        hand.play("focus ROE 최소; key ArrowRight")
    });
    check("numbers for it", &|hand| hand.click("ROE 숫자로 적기"));
    check("another country", &|hand| hand.click("미국 종목만"));
    check("all stocks", &|hand| hand.click("모두 지우기"));
    check("another multiple", &|hand| {
        hand.play("open NVDA; click PBR")
    });
    check("a longer past", &|hand| hand.click("3년, 종가"));
    check("the way deeper", &|hand| {
        hand.click("엔비디아 상세 화면 열기")
    });
    check("another subject", &|hand| hand.click("성장,"));
    check("its quarters", &|hand| hand.click("분기"));
    check("the search for a figure", &|hand| {
        hand.key(Modifiers::NONE, Key::G)
    });
    check("what fits", &|hand| hand.write("총주주환원율"));
    check("the way to it", &|hand| {
        hand.key(Modifiers::NONE, Key::Enter)
    });
    check("the end of its mark", &|hand| hand.play("rest; rest"));
    check("the way back", &|hand| {
        hand.key(Modifiers::NONE, Key::Escape)
    });
    check("the settings", &|hand| hand.click("설정"));
    check("the night", &|hand| hand.click("다크"));
    // The bar of the page is there for a while after it has moved.
    let script = "focus AI 모델 고르기; rest; key Enter";
    check("the models", &|hand| hand.play(script));
    check("another model", &|hand| hand.click("Opus 5.6"));
    let script = "open NVDA; answer 9 company NVDA; read company NVDA";
    check("an answer", &|hand| hand.play(script));
    check("its models", &|hand| hand.click("AI 모델 고르기"));
    check("the one of before", &|hand| hand.click("Sonnet 5.6"));
}

#[test]
fn the_wish_for_no_animations_is_followed_while_running() {
    let mut hand = Hand::new(World::Sample);
    for is_still in [true, false, true] {
        hand.app().still = Some(is_still);
        hand.steps(2);
        let ctx = &hand.harness.ctx;
        assert_eq!(motion::is_still(ctx), is_still);
        assert_eq!(ctx.style().animation_time == 0.0, is_still);
    }
}

#[test]
fn a_page_can_be_used_before_it_has_arrived() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA; page 홈");
    hand.click("종목");
    hand.steps(1);
    hand.engine.forget();
    hand.click("관심 종목에서 빼기");
    let symbol = Symbol::new("NVDA");
    assert!(hand.sent().contains(&Command::Watch(symbol, false)));
}

#[test]
fn what_fades_away_is_in_nobodys_way() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 계좌; key ctrl+K; rest");
    hand.key(Modifiers::NONE, Key::Escape);
    assert!(hand.app().search.is_none());
    // It can still be seen, but neither read aloud nor clicked.
    hand.steps(1);
    assert!(
        hand.texts()
            .iter()
            .any(|text| text == "최근에 본 종목" || text == "보유 종목")
    );
    assert!(!hand.has("애플 AAPL"));
    hand.click("뉴스");
    assert_eq!(hand.app().page, Page::News);
    // The same goes for the page before.
    hand.steps(1);
    assert!(!hand.has("달러로 보기"));
}
