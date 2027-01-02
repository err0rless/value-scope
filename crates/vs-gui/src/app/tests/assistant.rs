//! What an assistant says is marked as such, and it does nothing.

use eframe::egui::accesskit::Toggled;
use vs_core::rust_decimal::dec;
use vs_core::{AiAnswer, AiEffort, AiModels, AiSettings, AiTool, OrderPrice, RuleDraft, Trigger};

use super::*;

impl Hand {
    /// Whether somebody who looks at the screen can read that.
    pub(super) fn sees(&self, words: &str) -> bool {
        self.texts().iter().any(|text| text.contains(words))
    }
}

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
        for page in [
            "page 홈",
            "page 계좌",
            "open NVDA",
            "page 매매",
            "page 시장; click 종목 찾기; rest",
            "page 뉴스",
        ] {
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
    const CLAUDE: &str = "Claude Sonnet 5.6";
    const CODEX: &str = "Codex GPT-6.3-Astra";
    for (script, name) in [
        (
            "open NVDA; answer 9 company NVDA; read company NVDA; run 400",
            CLAUDE,
        ),
        (
            "open NVDA; endless 9 filing NVDA 1; read filing NVDA 1; run 400",
            CODEX,
        ),
        ("page 뉴스; bare 9 briefing; read briefing; run 400", CODEX),
        (
            "open NVDA; answer 9 ask NVDA 이유?; read ask NVDA 이유?; rest",
            CLAUDE,
        ),
    ] {
        let mut hand = Hand::new(World::Sample);
        hand.play(script);
        for part in [name, "AI 작성 · ", "틀릴 수 있으며 투자 조언이 아닙니다"] {
            assert!(hand.sees(part), "{part} after {script}");
        }
        // How long it has thought may follow.
        let heard = [
            format!("AI({name}) 작성 · "),
            format!("AI({name}, 추론 보통) 작성 · "),
        ];
        assert!(heard.iter().any(|heard| hand.has(heard)), "{script}");
    }
}

/// The models to choose from, and whether it is this one, as screen readers say it.
fn models(hand: &Hand) -> Vec<(String, bool)> {
    let all = AiTool::ALL.map(|tool| vs_core::sample::ai_models(tool).all);
    let all = all.concat();
    let is_model = |node: &AccessKitNode| {
        let name = node.label().unwrap_or_default();
        node.role() == Role::RadioButton && all.iter().any(|model| model.name == name)
    };
    let nodes = hand.harness.query_all_by(is_model);
    let models = nodes.map(|node| {
        let node = node.accesskit_node();
        let is_chosen = node.toggled() == Some(Toggled::True);
        (node.label().unwrap_or_default(), is_chosen)
    });
    models.collect()
}

fn names(models: &AiModels, chosen: &str) -> Vec<(String, bool)> {
    let names = models.all.iter().map(|model| model.name.clone());
    names.map(|name| (name.clone(), name == chosen)).collect()
}

#[test]
fn the_model_is_chosen_in_the_settings_and_where_there_is_an_answer() {
    let claude = vs_core::sample::ai_models(AiTool::Claude);
    for place in [
        "page 설정",
        "open NVDA; answer 9 company NVDA; read company NVDA; run 400",
        "open NVDA; answer 9 filing NVDA 1; read filing NVDA 1; run 400",
        "page 뉴스; answer 9 briefing; read briefing; run 400",
        "open NVDA; answer 9 ask NVDA 이유?; read ask NVDA 이유?; rest",
    ] {
        let mut hand = Hand::new(World::Sample);
        hand.play(place);
        hand.engine.forget();
        hand.play("focus AI 모델 고르기, 지금 Sonnet 5.6; rest; click AI 모델 고르기; rest");
        assert!(hand.has("다음 답변에 쓸 Claude 모델"), "{place}");
        assert_eq!(models(&hand), names(&claude, "Sonnet 5.6"), "{place}");
        hand.play("click Opus 5.6; rest");
        // What is there isn't asked for again.
        let command = Command::SetAiModel(AiTool::Claude, "claude-opus-5-6".into());
        assert_eq!(hand.sent(), [command], "{place}");
        assert!(hand.has("AI 모델 고르기, 지금 Opus 5.6"), "{place}");
        // The keyboard does the same, and what is chosen already changes nothing.
        hand.engine.forget();
        hand.play("enter AI 모델 고르기; rest");
        assert_eq!(models(&hand), names(&claude, "Opus 5.6"), "{place}");
        for model in &claude.all {
            hand.play("key Tab");
            assert_eq!(hand.focused(), model.name, "{place}");
        }
        hand.play("enter Opus 5.6; rest");
        assert_eq!(models(&hand), [], "{place}");
        assert_eq!(hand.sent(), [], "{place}");
        assert_eq!(hand.focused(), "AI 모델 고르기, 지금 Opus 5.6", "{place}");
    }
}

#[test]
fn an_answer_keeps_the_name_of_its_model() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA; answer 9 company NVDA; read company NVDA; run 400");
    assert!(hand.sees("Claude Sonnet 5.6") && !hand.sees("다음부터"));
    hand.play("click AI 모델 고르기; rest; click Fable 5.2; rest");
    // Otherwise it would look as if nothing had happened.
    assert!(hand.sees("Claude Sonnet 5.6") && hand.sees("다음부터 Fable 5.2"));
    assert!(hand.has("AI(Claude Sonnet 5.6, 추론 보통) 작성"));
    hand.play("click AI 모델 고르기; rest; click Sonnet 5.6; rest");
    assert!(hand.sees("Claude Sonnet 5.6") && !hand.sees("다음부터"));
    // Another tool has other models.
    hand.play("page 설정; enter Codex; rest; page 종목");
    assert!(hand.sees("Claude Sonnet 5.6") && hand.sees("다음부터 Codex GPT-6.3-Astra"));
    hand.play("click AI 모델 고르기; rest");
    assert!(hand.has("다음 답변에 쓸 Codex 모델"));
}

#[test]
fn how_long_it_thinks_is_chosen_beside_the_model() {
    for (place, open) in [
        (
            "page 설정; focus 추론 강도 고르기, 지금 보통; rest",
            "click 추론 강도 고르기, 지금 보통",
        ),
        (
            "open NVDA; answer 9 company NVDA; read company NVDA; run 400",
            "click AI 모델 고르기",
        ),
    ] {
        let mut hand = Hand::new(World::Sample);
        hand.play(place);
        hand.engine.forget();
        hand.play(open);
        hand.play("rest; click 매우 높음; rest");
        let command = Command::SetAiEffort(AiTool::Claude, AiEffort::Xhigh);
        assert_eq!(hand.sent(), [command], "{place}");
    }
}

#[test]
fn an_answer_tells_how_long_it_has_thought() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA; answer 9 company NVDA; read company NVDA; run 400");
    assert!(hand.sees("Claude Sonnet 5.6, 추론 보통"));
    hand.play("click AI 모델 고르기; rest; click 높음; rest");
    assert!(hand.sees("Claude Sonnet 5.6, 추론 보통") && hand.sees("다음부터 추론 높음"));
    // It stays with the next model, which would think as long as it usually does otherwise.
    hand.play("click AI 모델 고르기; rest; click Haiku 5.5; rest; page 설정");
    assert!(hand.has("추론 강도 고르기, 지금 높음"));
}

#[test]
fn every_tool_has_its_own_model() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 설정; enter Codex; rest; enter AI 모델 고르기, 지금 GPT-6.3-Astra; rest");
    let codex = vs_core::sample::ai_models(AiTool::Codex);
    assert_eq!(codex.all.len(), 9);
    assert_eq!(models(&hand), names(&codex, "GPT-6.3-Astra"));
    hand.play("enter GPT-6-Luna; rest");
    let command = Command::SetAiModel(AiTool::Codex, "gpt-6-luna".into());
    assert_eq!(hand.sent().last(), Some(&command));
    assert!(hand.has("AI 모델 고르기, 지금 GPT-6-Luna"));
    hand.play("enter Claude; rest");
    assert!(hand.has("AI 모델 고르기, 지금 Sonnet 5.6"));
    hand.play("enter Codex; rest");
    assert!(hand.has("AI 모델 고르기, 지금 GPT-6-Luna"));
}

/// The tool may be missing, or hasn't said yet which models it has.
#[test]
fn without_models_there_is_nothing_to_choose() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA; answer 9 company NVDA; read company NVDA; run 400");
    let all = vs_core::sample::ai_models(AiTool::Claude).all;
    for (count, is_shown) in [(4, true), (1, false), (0, false), (2, true)] {
        let models = AiModels {
            all: all[..count].to_vec(),
            // One that is gone. The first one answers.
            chosen: Some("claude-old".into()),
            chosen_effort: None,
        };
        hand.engine
            .push(vs_core::Event::AiModels(AiTool::Claude, models));
        for page in ["page 종목", "page 설정"] {
            hand.play(page);
            assert_eq!(hand.has("AI 모델 고르기"), is_shown, "{count}, {page}");
            assert!(!is_shown || hand.has("AI 모델 고르기, 지금 Sonnet 5.6"));
            assert!(!hand.sees("다음부터"));
        }
        hand.play("page 종목");
        assert!(hand.sees("Claude Sonnet 5.6"), "{count}");
    }
}

#[test]
fn an_answer_without_a_known_model_names_its_tool() {
    let mut hand = Hand::new(World::Sample);
    hand.app().asked = 1;
    hand.engine.push(vs_core::Event::Ai(AiJob {
        id: 1,
        task: AiTask::Briefing,
        asked: crate::now(),
        state: AiState::Done(Box::new(AiAnswer {
            model: None,
            effort: None,
            ..world::long_answer()
        })),
    }));
    hand.play("page 뉴스; read briefing; run 400");
    assert!(hand.texts().iter().any(|text| text == "Claude"));
    assert!(hand.has("AI(Claude) 작성"));
    assert!(!hand.sees("다음부터"), "it may have been the same");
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
    assert!(hand.has("AI(Claude Sonnet 5.6)가 아래 양식을 채웠습니다."));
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
            filter: None,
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

/// Somebody may choose another one for the next time.
#[test]
fn who_is_reading_keeps_its_name() {
    const READS: &str = "Claude가 읽고 있습니다";
    const USUAL: &str = "보통 1~2분 안에 끝납니다.";
    let mut hand = Hand::new(World::Sample);
    hand.engine.think();
    hand.play("open NVDA; click AI로 이 회사 정리; rest");
    assert!(hand.sees(READS) && hand.sees(USUAL));
    hand.play("page 설정; enter Codex; rest; page 종목");
    hand.engine.push(vs_core::Event::AiModels(
        AiTool::Codex,
        AiModels {
            chosen_effort: Some(AiEffort::Max),
            ..vs_core::sample::ai_models(AiTool::Codex)
        },
    ));
    hand.rest();
    assert!(hand.sees(READS) && hand.sees(USUAL));
}

/// What a company does is the same tomorrow, but not the news and what the user has.
#[test]
fn what_is_about_today_is_asked_again_the_next_day() {
    let asks = |days: i64, task: AiTask, script: &str| {
        let mut hand = Hand::new(World::Sample);
        hand.app().asked = 1;
        // The engine isn't who tells, or a notice would be in the way.
        hand.app().store.apply(vs_core::Event::Ai(AiJob {
            id: 1,
            task,
            asked: crate::now() - vs_core::chrono::Duration::days(days),
            state: AiState::Done(Box::new(world::long_answer())),
        }));
        hand.play(script);
        let sent = hand.sent();
        let asks = sent.iter().any(|c| matches!(c, Command::AskAi(..)));
        assert_ne!(asks, hand.sees("데이터센터용 GPU가 매출의"), "{script}");
        asks
    };
    let ask = |symbol: Option<&str>| {
        let symbol = symbol.map(Symbol::new);
        AiTask::Ask(symbol, None, "이유?".into())
    };
    let company = AiTask::Company(Symbol::new("NVDA"));
    const QUESTION: &str = "key ctrl+J; rest; text 이유?; key Enter; rest";
    for (task, script, is_daily) in [
        (
            AiTask::Briefing,
            "page 뉴스; click AI로 내 종목 브리핑; rest".to_owned(),
            true,
        ),
        (ask(None), format!("page 뉴스; {QUESTION}"), true),
        (ask(Some("NVDA")), format!("open NVDA; {QUESTION}"), false),
        (
            company,
            "open NVDA; click AI로 이 회사 정리; rest".to_owned(),
            false,
        ),
    ] {
        assert!(!asks(0, task.clone(), &script), "{script}");
        assert_eq!(asks(1, task, &script), is_daily, "{script}");
    }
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
        untrained: None,
    };
    assert_eq!(hand.sent().last(), Some(&Command::SetAi(wanted)));
    assert!(hand.app().store.ai.shares_amounts);
}

#[test]
fn what_funds_pay_is_only_shared_once_the_user_has_confirmed_it() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 설정");
    assert!(!hand.has("ETF 분배금도 보내기"));
    hand.play("linked Tiingo; focus ETF 분배금도 보내기; rest; click ETF 분배금도 보내기; rest");
    assert!(hand.app().store.ai.shares_payouts());
    assert!(!hand.app().store.ai.shares_amounts);
    hand.play("click ETF 분배금도 보내기; rest");
    assert!(!hand.app().store.ai.shares_payouts());
}
