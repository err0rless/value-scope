//! What an assistant says is marked as such, and it does nothing.

use vs_core::rust_decimal::dec;
use vs_core::{AiAnswer, AiSettings, AiTool, OrderPrice, RuleDraft, Trigger};

use super::*;

/// Commands that change something outside of the screen.
fn is_harmless(command: &Command) -> bool {
    matches!(
        command,
        Command::Open(_)
            | Command::LoadCandles(..)
            | Command::AskAi(..)
            | Command::CancelAi(_)
            | Command::Search(_)
    )
}

#[test]
fn nothing_mentions_it_while_it_is_off() {
    for world in [World::Sample, World::Live, World::Extreme] {
        let mut hand = Hand::new(world);
        let off = AiSettings {
            tool: None,
            ..Default::default()
        };
        hand.engine.push(vs_core::Event::AiSettings(off));
        hand.rest();
        for page in ["page 홈", "open NVDA", "page 매매", "page 뉴스"] {
            hand.play(page);
            hand.key(Modifiers::COMMAND, Key::J);
            hand.rest();
            assert!(!hand.app().is_covered(), "{page}");
            let text = hand.texts().into_iter().find(|text| text.contains("AI"));
            assert_eq!(text, None, "{world:?}, {page}");
        }
        hand.play("page 매매; enter 규칙 만들기; rest");
        assert!(!hand.has("규칙을 말로 적기"));
    }
}

#[test]
fn who_wrote_it_is_always_said() {
    for script in [
        "open NVDA; answer 9 company NVDA; read company NVDA; run 400",
        "open NVDA; endless 9 filing NVDA 1; read filing NVDA 1; run 400",
        "page 뉴스; bare 9 briefing; read briefing; run 400",
        "open NVDA; answer 9 ask NVDA 이유?; read ask NVDA 이유?; rest",
    ] {
        let mut hand = Hand::new(World::Sample);
        hand.play(script);
        let texts = hand.texts();
        let has = |words: &str| texts.iter().any(|text| text.contains(words));
        assert!(has("AI(Claude) 작성") || has("AI(Codex) 작성"), "{script}");
        assert!(has("틀릴 수 있으며 투자 조언이 아닙니다"), "{script}");
    }
}

#[test]
fn a_message_about_an_answer_goes_as_soon_as_it_is_read() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 홈; answer 9 ask NVDA 이유?; rest");
    assert!(hand.has("답변이 준비됐습니다"));
    hand.play("read ask NVDA 이유?; rest");
    assert!(hand.has("이유?"));
    assert!(!hand.has("답변이 준비됐습니다"));
}

#[test]
fn a_point_without_a_source_says_so() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA; answer 9 company NVDA; read company NVDA; run 400");
    let bare = "소프트웨어 생태계 때문에";
    let backed = "현금이 차입금보다 많아";
    hand.play("move 300 400; wheel -4; rest");
    let name = |hand: &Hand, words: &str| {
        let nodes = hand.harness.query_all_by(|node| {
            let label = node.label().or_else(|| node.value());
            label.is_some_and(|label| label.contains(words))
        });
        let names = nodes.filter_map(|n| {
            let node = n.accesskit_node();
            node.label().or_else(|| node.value())
        });
        names.collect::<Vec<_>>().join(" ")
    };
    assert!(name(&hand, bare).contains("(AI 배경지식)"));
    assert!(!name(&hand, backed).contains("(AI 배경지식)"));
    let sees = |hand: &Hand, words: &str| hand.texts().iter().any(|text| text == words);
    assert!(sees(&hand, "AI 배경지식"));
    // What that means is explained at the pointer, and to screen readers.
    let why = "앱이 넘긴 자료가 아니라 AI가 원래 알던 내용입니다. 최신이 아닐 수 있습니다.";
    let is_told = |node: &AccessKitNode| node.description().as_deref() == Some(why);
    assert_eq!(hand.harness.query_all_by(is_told).count(), 1);
    assert!(!sees(&hand, why));
    hand.play(&format!("hover {bare}; rest"));
    assert!(sees(&hand, why));
}

#[test]
fn only_sources_open() {
    let mut hand = Hand::new(World::Sample);
    let mut answer = world::long_answer();
    // Markup and an address in the text itself are nothing but letters.
    let text = "자세한 내용은 [여기](https://example.com/trap)를 보세요.";
    answer.summary = text.into();
    answer.sections[0].points[0].text = text.into();
    hand.app().asked = 1;
    hand.engine.push(vs_core::Event::Ai(AiJob {
        id: 1,
        task: AiTask::Company(Symbol::new("NVDA")),
        asked: crate::now(),
        state: AiState::Done(Box::new(answer)),
    }));
    hand.play("open NVDA; read company NVDA; run 400");
    for place in hand.places(text) {
        hand.click_at(place.center());
        assert!(hand.opened().is_empty());
    }
    hand.click("근거 2: Annual report");
    assert_eq!(hand.opened(), ["https://www.sec.gov/c"]);
    // One that belongs to the app itself leads nowhere.
    hand.click("근거 1: 재무제표");
    assert!(hand.opened().is_empty());
}

/// Clicks everything that an answer has on it.
#[test]
fn an_answer_does_nothing_by_itself() {
    let mut hand = Hand::new(World::Live);
    hand.engine.forget();
    hand.play("open NVDA; answer 9 company NVDA; read company NVDA; run 400");
    let count = hand.harness.query_all_by_label_contains("근거 ").count();
    assert!(count > 5);
    for i in 0..count {
        let part = hand.harness.query_all_by_label_contains("근거 ").nth(i);
        part.expect("as many as before").focus();
        hand.steps(2);
        hand.key(Modifiers::NONE, Key::Enter);
    }
    let sent = hand.sent();
    assert!(sent.iter().all(is_harmless), "{sent:?}");
    assert!(hand.app().dialog.is_none());
}

#[test]
fn a_sentence_only_fills_in_the_form() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA; page 매매; enter 규칙 만들기; rest; focus 규칙을 말로 적기");
    hand.play("text 200달러까지 떨어지면 1주 사줘; key Enter; rest");
    let sent = hand.sent();
    let Some(Command::AskAi(_, AiTask::Rule(symbol, text))) = sent.last() else {
        panic!("the last command is {:?}", sent.last());
    };
    assert_eq!(symbol, &Symbol::new("NVDA"));
    assert_eq!(text, "200달러까지 떨어지면 1주 사줘");
    assert!(hand.has("AI(Claude)가 아래 양식을 채웠습니다."));
    assert!(!sent.iter().any(|c| matches!(c, Command::CreateRule(_))));
    // It is created by the user, with the same button as always.
    hand.play("click 모의 규칙 만들기; rest");
    let sent = hand.sent();
    let Some(Command::CreateRule(draft)) = sent.last() else {
        panic!("the last command is {:?}", sent.last());
    };
    assert_eq!(draft.trigger, Trigger::PriceAtMost(dec!(200)));
    assert_eq!(draft.price, OrderPrice::Limit(dec!(200)));
    assert_eq!(draft.quantity, dec!(1));
}

/// An answer that comes when the user has left the form can be about anything.
#[test]
fn a_rule_that_is_being_confirmed_stays_as_it_is() {
    const SLIDE: &str = "밀어서 실제 매수 규칙 시작";
    let mut hand = Hand::new(World::Live);
    hand.engine.think();
    hand.play("open NVDA; page 매매; enter 규칙 만들기; rest; focus 규칙을 말로 적기");
    hand.play("text 많이 떨어지면 사 줘; click AI로 양식 채우기; rest");
    let sent = hand.sent();
    let Some(Command::AskAi(id, task)) = sent.last().cloned() else {
        panic!("the last command is {:?}", sent.last());
    };
    hand.play("click 다음: 실거래 규칙 확인; rest");
    let sent = hand.sent();
    // Nobody needs the answer any more.
    assert!(sent.contains(&Command::CancelAi(id)));
    let Some(Command::CheckRule(draft)) = sent.last() else {
        panic!("the last command is {:?}", sent.last());
    };
    let ticket = hand.engine.live_rule_ticket(draft);
    hand.engine
        .push(vs_core::Event::RuleTicket(Box::new(ticket)));
    hand.rest();
    let other = RuleDraft {
        name: "다른 규칙".into(),
        symbol: Symbol::new("NVDA"),
        trigger: Trigger::PriceAtMost(dec!(171)),
        side: Side::Buy,
        quantity: dec!(100),
        price: OrderPrice::Market,
        profit_limit: None,
        until: vs_core::sample::now().date_naive() + vs_core::chrono::Duration::days(300),
    };
    let sentence = |hand: &Hand| {
        let mut texts = hand.texts().into_iter();
        texts.find(|text| text.contains("매수합니다"))
    };
    let shown = sentence(&hand).expect("what the rule does");
    assert!(!shown.contains("100주"));
    // It comes while the knob is on its way.
    let track = hand.place(SLIDE);
    let knob = track.left_center() + Vec2::new(30.0, 0.0);
    let way = Vec2::new(track.width() - 62.0, 0.0);
    hand.point(knob);
    hand.button(knob, true);
    hand.point(knob + way * 0.5);
    hand.engine.push(vs_core::Event::Ai(AiJob {
        id,
        task,
        asked: crate::now(),
        state: AiState::Done(Box::new(AiAnswer {
            rule: Some(other.clone()),
            ..world::long_answer()
        })),
    }));
    hand.steps(3);
    assert_eq!(sentence(&hand), Some(shown));
    hand.point(knob + way);
    hand.button(knob + way, false);
    hand.rest();
    let sent = hand.sent();
    let made = sent.iter().filter_map(|command| match command {
        Command::CreateRule(draft) => Some(draft),
        _ => None,
    });
    let made: Vec<&RuleDraft> = made.collect();
    assert_eq!(made.len(), 1);
    assert_ne!(made[0], &other);
    assert_eq!(made[0].quantity, dec!(1));
}

#[test]
fn what_is_canceled_was_never_asked() {
    let mut hand = Hand::new(World::Live);
    hand.play("open NVDA; working 9 company NVDA; read company NVDA");
    assert!(hand.has("AI로 이 회사 정리, 9초째 작성 중") || hand.has("초째 작성 중"));
    hand.click("작성 취소");
    let id = hand.app().asked;
    assert!(hand.sent().contains(&Command::CancelAi(id)));
    hand.engine.push(vs_core::Event::Ai(AiJob {
        id,
        task: AiTask::Company(Symbol::new("NVDA")),
        asked: crate::now(),
        state: AiState::Canceled,
    }));
    hand.rest();
    // The filings are back, and nothing complains.
    assert!(!hand.has("정리 닫기"));
    assert!(!hand.has("알림"));
    assert_eq!(hand.places("AI로 이 회사 정리").len(), 1);
}

#[test]
fn an_answer_waits_for_the_user() {
    let mut hand = Hand::new(World::Live);
    hand.play("open NVDA; working 9 company NVDA; page 뉴스");
    assert!(hand.has("AI에 질문, 답변 작성 중"));
    let id = hand.app().asked;
    hand.engine.push(vs_core::Event::Ai(AiJob {
        id,
        task: AiTask::Company(Symbol::new("NVDA")),
        asked: crate::now(),
        state: AiState::Done(Box::new(world::long_answer())),
    }));
    hand.rest();
    assert_eq!(
        hand.app().page,
        Page::News,
        "nobody is taken away from the page"
    );
    assert!(hand.has("AI에 질문, 새 답변 있음"));
    hand.click("알림: 답변이 준비됐습니다");
    hand.rest();
    assert_eq!(hand.app().page, Page::Stock);
    assert!(hand.has("정리 닫기"));
    assert!(!hand.has("새 답변 있음"));
    // It is still there after a look at something else.
    hand.play("page 홈; page 종목");
    assert!(hand.has("정리 닫기"));
}

#[test]
fn amounts_are_only_shared_when_the_user_wants_it() {
    let mut hand = Hand::new(World::Sample);
    assert!(!hand.app().store.ai.shares_amounts);
    hand.play(
        "page 설정; focus 보유 수량·금액도 보내기; rest; click 보유 수량·금액도 보내기; rest",
    );
    let wanted = AiSettings {
        tool: Some(AiTool::Claude),
        shares_amounts: true,
    };
    assert_eq!(hand.sent().last(), Some(&Command::SetAi(wanted)));
    assert!(hand.app().store.ai.shares_amounts);
}
