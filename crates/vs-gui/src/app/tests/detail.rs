//! The page one level below that of a stock: the ways there and back, what its sentences stand
//! on, and what it says as long as something is missing.

use std::array;

use eframe::egui::accesskit::Toggled;
use vs_core::{AiSettings, AiTool, Interval, Stock, sample};

use super::*;

/// What asks for a frame earlier than that still moves.
const SOON: Duration = Duration::from_millis(30);
const DEEPER: &str = "엔비디아 상세 화면 열기";
const BACK: &str = "엔비디아 종목 화면으로 돌아가기";
const COMPARED: &str = "이 업종의 중간과 견주면";
const BORROWED: &str = "빌린 주식과 빌린 돈";

/// The start of every sentence, and what is only on the page with its charts.
const SUBJECTS: [(&str, &[&str]); 5] = [
    ("가격,", &["PER 추이"]),
    ("성장,", &["매출 추이", "영업이익 추이"]),
    ("수익성,", &["영업이익률 추이", "순이익률 추이"]),
    ("재무 안전,", &["빌린 돈 ", "가진 현금 ", "자기 자본 "]),
    ("주주환원,", &["배당 추이", "자사주 매입 추이"]),
];

fn nvidia() -> Symbol {
    Symbol::new("NVDA")
}

impl Hand {
    /// With everything in sight that stands above the list of all figures.
    pub(super) fn in_a_high_window(world: World) -> Self {
        Self::with(world, [1360.0, 2100.0], 1.0, None)
    }

    /// The page and the stock that it is about.
    fn spot(&mut self) -> (Page, String) {
        let app = self.app();
        let symbol = app.symbol.as_ref().map(ToString::to_string);
        (app.page, symbol.unwrap_or_default())
    }

    /// The whole name of everything that begins like that.
    pub(super) fn all_said(&self, start: &str) -> Vec<String> {
        let is_it = |node: &AccessKitNode| name_of(node).is_some_and(|n| n.starts_with(start));
        let nodes = self.harness.query_all_by(is_it);
        nodes
            .filter_map(|node| name_of(&node.accesskit_node()))
            .collect()
    }

    pub(super) fn said(&self, start: &str) -> String {
        let first = self.all_said(start).into_iter().next();
        first.unwrap_or_else(|| panic!("nothing begins with {start}"))
    }
}

#[test]
fn a_small_button_leads_one_level_deeper() {
    const ORDER: &str = "삼성전자 매매 화면 열기";
    const DEEPER: &str = "삼성전자 상세 화면 열기";
    for size in [crate::LEAST, [1360.0, 860.0], [2560.0, 1440.0]] {
        for tool in [Some(AiTool::Claude), None] {
            let mut hand = Hand::with(World::Sample, size, 1.0, None);
            hand.engine.push(vs_core::Event::AiSettings(AiSettings {
                tool,
                shares_amounts: false,
                untrained: None,
            }));
            hand.play("open 005930");
            let [star, deeper, order] = ["관심 종목", DEEPER, ORDER].map(|name| hand.place(name));
            assert!(
                star.right() < deeper.left(),
                "{star:?} {deeper:?} in {size:?}"
            );
            let space = order.left() - deeper.right();
            assert!(
                (4.0..16.0).contains(&space),
                "{deeper:?} {order:?} in {size:?}"
            );
            assert!((star.center().y - deeper.center().y).abs() < 1.0);
            assert_eq!(deeper.y_range(), order.y_range());
        }
    }
    let mut hand = Hand::new(World::Sample);
    for way in ["click", "enter"] {
        hand.play(&format!("open 005930; {way} {DEEPER}; run 2"));
        assert_eq!(hand.spot(), (Page::Detail, "005930".into()));
        assert!(hand.has("삼성전자 상세"), "{:?}", hand.texts());
    }
}

#[test]
fn many_ways_lead_back() {
    type Way = &'static dyn Fn(&mut Hand);
    let ways: [(&str, Way); 6] = [
        ("the button", &|hand| hand.click(BACK)),
        ("the button with the keyboard", &|hand| {
            hand.play(&format!("enter {BACK}"));
        }),
        ("Escape", &|hand| hand.key(Modifiers::NONE, Key::Escape)),
        ("the tab", &|hand| hand.click("종목")),
        ("the key of the tab", &|hand| {
            hand.key(Modifiers::COMMAND, Key::Num3);
        }),
        ("the way back", &|hand| {
            hand.key(Modifiers::ALT, Key::ArrowLeft)
        }),
    ];
    let mut hand = Hand::new(World::Sample);
    for (what, way) in ways {
        hand.app().go(Page::Market);
        hand.steps(2);
        hand.play(&format!("open NVDA; click {DEEPER}; run 2"));
        // It belongs to the page above it.
        let tab = hand.harness.get_by_label("종목").accesskit_node();
        assert_eq!(tab.toggled(), Some(Toggled::True), "{what}");
        way(&mut hand);
        hand.steps(2);
        assert_eq!(hand.spot(), (Page::Stock, "NVDA".into()), "{what}");
        assert!(hand.has(DEEPER), "{what}");
        // None of them is a detour for who goes on through the places of before.
        for (key, page) in [
            (Key::ArrowRight, Page::Detail),
            (Key::ArrowLeft, Page::Stock),
            (Key::ArrowLeft, Page::Market),
        ] {
            hand.key(Modifiers::ALT, key);
            hand.steps(2);
            assert_eq!(hand.spot().0, page, "{what}");
        }
    }
}

/// What lies above the page goes first.
#[test]
fn escape_closes_one_thing_after_the_other() {
    let mut hand = Hand::new(World::Sample);
    for what in [
        "key G",
        "key ctrl+K",
        "key ctrl+J",
        "click 거래 방식: 모의투자",
    ] {
        hand.play(&format!("detail NVDA; {what}; rest"));
        assert!(hand.app().is_covered(), "{what}");
        hand.key(Modifiers::NONE, Key::Escape);
        hand.steps(20);
        assert!(!hand.app().is_covered(), "{what}");
        assert_eq!(hand.app().page, Page::Detail, "{what}");
    }
    // What only explains something is no list to close.
    hand.play("gone; focus PER 20.88배; rest; key Escape");
    assert_eq!(hand.app().page, Page::Stock);
}

/// The next page is the one after the page that it belongs to.
#[test]
fn the_next_page_is_that_of_the_next_tab() {
    let mut hand = Hand::new(World::Sample);
    for (modifiers, page) in [
        (Modifiers::COMMAND, Page::Trade),
        (Modifiers::COMMAND | Modifiers::SHIFT, Page::Account),
    ] {
        hand.play("detail NVDA");
        hand.key(modifiers, Key::Tab);
        assert_eq!(hand.app().page, page);
    }
}

/// What lies deeper comes from farther away, and the page above it comes back from nearer.
#[test]
fn going_deeper_has_depth() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA; gone; rest");
    let center = hand.harness.ctx.content_rect().center();
    for (script, side) in [
        (format!("enter {DEEPER}"), -1.0),
        ("key Escape".to_owned(), 1.0),
    ] {
        hand.play(&script);
        hand.steps(2);
        let early = hand.words();
        assert!(hand.pause() < SOON, "{script}: nothing moves");
        hand.rest();
        // How much farther from the middle it was, by what is there only once in both.
        let late = hand.words();
        let place = |words: &[(String, Pos2)], text: &str| {
            let mut same = words.iter().filter(|(other, _)| other == text);
            let (_, at) = same.next()?;
            same.next().is_none().then_some(*at)
        };
        let ways = late.iter().filter_map(|(text, _)| {
            let (before, after) = (place(&early, text)?, place(&late, text)?);
            Some(side * (before.distance(center) - after.distance(center)))
        });
        let ways: Vec<f32> = ways.collect();
        let moved = ways.iter().filter(|way| **way > 0.5).count();
        assert!(moved > 10, "{script}: {ways:?}");
        assert!(ways.iter().all(|way| *way > -0.01), "{script}: {ways:?}");
    }
}

/// Of a fund everything is on its page already.
#[test]
fn a_fund_has_nothing_deeper() {
    let stock = Stock {
        is_etf: true,
        ..sample::stock(&nvidia()).unwrap()
    };
    for event in [
        vs_core::Event::Stock(stock),
        super::world::paying(&nvidia(), 5, 1),
    ] {
        let mut hand = Hand::new(World::Sample);
        hand.play("open NVDA");
        assert!(hand.has_control(DEEPER));
        hand.engine.push(event);
        hand.rest();
        assert!(!hand.has_control("상세"));
        assert!(hand.has_control("엔비디아 매매 화면 열기"));
        // Only who was there before gets there, and learns why there is nothing.
        hand.engine.forget();
        hand.play("detail NVDA");
        assert!(hand.has("ETF는 한 회사의 주식이 아닙니다."));
        assert!(!hand.has("가격,") && !hand.has("같은 업종과 비교"));
        assert!(!hand.sent().contains(&Command::LoadDetail(nvidia())));
        hand.play("click 종목 화면 보기; rest");
        assert_eq!(hand.spot(), (Page::Stock, "NVDA".into()));
    }
}

#[test]
fn it_asks_for_what_no_other_page_shows() {
    /// How often both were asked for since the last time.
    fn asked(hand: &Hand, symbol: &str) -> [usize; 2] {
        let sent = hand.sent();
        hand.engine.forget();
        let count = |wanted: &Command| sent.iter().filter(|other| *other == wanted).count();
        let detail = Command::LoadDetail(Symbol::new(symbol));
        [count(&detail), count(&Command::LoadScreening)]
    }
    let mut hand = Hand::new(World::Empty);
    hand.play("open NVDA; rest");
    assert_eq!(asked(&hand, "NVDA"), [0, 0]);
    hand.play("detail NVDA; rest; rest");
    let days = Command::LoadCandles(nvidia(), Interval::Day);
    assert!(hand.sent().contains(&days));
    assert_eq!(asked(&hand, "NVDA"), [1, 1]);
    hand.play("open NVDA; detail NVDA");
    assert_eq!(asked(&hand, "NVDA"), [1, 1], "after coming back");
    hand.play("key F5; rest");
    assert_eq!(
        asked(&hand, "NVDA"),
        [1, 1],
        "for somebody who wants it again"
    );
    hand.play("choose AAPL");
    assert_eq!(asked(&hand, "AAPL"), [1, 1], "for another stock");
    let link = vs_core::Event::Link(Source::Toss, Link::Connected);
    hand.engine.push(link);
    hand.rest();
    assert_eq!(asked(&hand, "AAPL"), [1, 1], "with a new connection");
}

#[test]
fn every_sentence_shows_what_it_is_made_from() {
    let mut hand = Hand::new(World::Sample);
    hand.play("detail NVDA");
    let shown = |hand: &Hand| {
        SUBJECTS.map(|(_, charts)| {
            let count = charts.iter().filter(|chart| hand.has(chart)).count();
            assert!(count == 0 || count == charts.len(), "{charts:?}");
            count > 0
        })
    };
    let only = |k: usize| array::from_fn(|i| i == k);
    // The first one is what one sees at once.
    assert_eq!(shown(&hand), only(0));
    for way in ["click", "enter"] {
        for (i, (start, _)) in SUBJECTS.into_iter().enumerate().rev() {
            hand.play(&format!("{way} {start}; rest"));
            assert_eq!(shown(&hand), only(i), "{way} {start}");
            assert!(hand.marked()[0].starts_with(start), "{:?}", hand.marked());
        }
    }
    // Another company begins with what it costs.
    hand.play("click 재무 안전,; rest; choose AAPL");
    assert_eq!(shown(&hand), only(0));
}

#[test]
fn results_are_told_by_years_and_by_quarters() {
    let mut hand = Hand::new(World::Sample);
    hand.play("detail NVDA; click 성장,; rest");
    let years = hand.said("매출 추이");
    assert!(
        years.contains("2024 $") && years.contains("2025 $"),
        "{years}"
    );
    hand.play("click 분기; rest");
    let quarters = hand.said("매출 추이");
    assert!(quarters.contains("2025.12 $"), "{quarters}");
    // It stays like that for the other ones, and where there are only years nobody is asked.
    hand.play("click 수익성,; rest");
    assert!(hand.said("영업이익률 추이").contains("2025.12 "));
    hand.play("click 주주환원,; rest");
    assert_eq!(hand.count("분기"), 0);
    assert!(hand.said("배당 추이").contains("2025 $"));
}

/// With the keyboard alone, as on the page above.
#[test]
fn the_figures_below_a_sentence_say_what_they_mean() {
    let mut hand = Hand::new(World::Sample);
    hand.play("detail NVDA");
    let window = hand.harness.ctx.content_rect();
    for name in [
        "PER",
        "영업이익률",
        "ROE",
        "순차입금/EBITDA",
        "이자보상배율",
        "부채비율",
        "배당수익률",
        "자사주 매입 수익률",
        "주식 수 변화",
    ] {
        // The row with the same figure of all companies goes on with a comma.
        let figure = hand.said(&format!("{name} "));
        assert!(!figure.contains(','), "{figure}");
        hand.play(&format!("focus {figure}; run 40"));
        assert_eq!(hand.focused(), figure);
        let words = hand.words();
        let start = words.iter().rposition(|(text, _)| text == name);
        let said = &words[start.unwrap_or_else(|| panic!("nothing explains {name}"))..];
        assert!(
            said.iter().any(|(text, _)| text.ends_with("니다.")),
            "{name}: {said:?}"
        );
        for (text, at) in said {
            assert!(window.contains(*at), "{name}: {text} is out of sight");
        }
    }
}

#[test]
fn a_figure_is_compared_with_companies_of_the_same_size() {
    let mut hand = Hand::in_a_high_window(World::Sample);
    hand.play("detail NVDA");
    assert!(hand.has(COMPARED));
    let rivals = |hand: &Hand| -> Vec<String> {
        let all = hand.names().into_iter();
        all.filter(|name| name.ends_with(", 종목 화면 열기"))
            .collect()
    };
    let first = rivals(&hand);
    assert_eq!(first.len(), 5, "{first:?}");
    assert!(first.iter().all(|name| name.contains('%')), "{first:?}");
    let [returns, price] = ["ROE 23.3%, ", "PER 20.88배, "].map(|start| hand.said(start));
    for way in ["click", "enter"] {
        hand.play(&format!("{way} {returns}; rest"));
        assert!(rivals(&hand).iter().any(|name| name.contains('%')));
        hand.play(&format!("{way} {price}; rest"));
        assert!(hand.marked().contains(&price), "{:?}", hand.marked());
        let now = rivals(&hand);
        // The same ones, and a loss has no such multiple.
        let is_multiple = |name: &String| name.contains('배') || name.contains("적자");
        assert!(now.iter().any(|name| name.contains('배')), "{now:?}");
        assert!(
            now.iter()
                .all(|n| is_multiple(n) || n.contains("알 수 없음")),
            "{now:?}"
        );
    }
    // The chosen one stays for the next company.
    hand.play("choose AAPL");
    assert!(hand.marked().iter().any(|name| name.starts_with("PER ")));
}

#[test]
fn a_rival_opens_and_the_way_back_leads_here() {
    for way in ["click", "enter"] {
        let mut hand = Hand::in_a_high_window(World::Sample);
        hand.play("detail NVDA; click 성장,; rest");
        hand.play(&format!("{way} 애플 −4.6%, 종목 화면 열기; rest"));
        assert_eq!(hand.spot(), (Page::Stock, "AAPL".into()), "{way}");
        hand.key(Modifiers::ALT, Key::ArrowLeft);
        hand.rest();
        assert_eq!(hand.spot(), (Page::Detail, "NVDA".into()), "{way}");
        // As it was left.
        assert!(hand.has("매출 추이"), "{way}");
    }
}

#[test]
fn there_may_be_wider_lines_of_business() {
    let mut hand = Hand::new(World::Sample);
    let now = |name: &str| format!("업종 고르기, 지금 {name}");
    hand.play("detail NVDA");
    let middle = hand.said("영업이익률 25.7%,");
    hand.play(&format!("enter {}; rest", now("예시 업종 34곳")));
    // Escape only closes the list, and the next one leads up.
    hand.key(Modifiers::NONE, Key::Escape);
    hand.rest();
    assert_eq!(hand.spot().0, Page::Detail);
    hand.click(&now("예시 업종 34곳"));
    hand.rest();
    hand.click("예시 산업");
    hand.rest();
    assert!(hand.has(&now("예시 산업 136곳")));
    assert_ne!(hand.said("영업이익률 25.7%,"), middle);
    // Another company has another business.
    hand.play("choose AAPL");
    assert!(hand.has(&now("예시 업종")));
    hand.key(Modifiers::NONE, Key::Escape);
    assert_eq!(hand.app().page, Page::Stock);
}

#[test]
fn only_a_korean_stock_tells_what_is_borrowed() {
    let mut hand = Hand::new(World::Sample);
    hand.play("detail NVDA");
    assert!(hand.has(COMPARED) && !hand.has(BORROWED));
    hand.play("choose 005930");
    for name in [BORROWED, "공매도, ", "빚내서 산 주식, ", "빌려 간 주식, "] {
        assert!(hand.has(name), "{name}");
    }
    for name in ["공매도 비중 추이", "신용 잔고율 추이", "대차 잔고율 추이"] {
        assert!(hand.has(name), "{name}");
    }
    // Nobody tells by the same rules what Korean companies pay. The sentence about it stays, and
    // so does the figure at the end.
    assert_eq!(hand.all_said("배당수익률 "), ["배당수익률 1.87%"; 2]);
}

/// What is missing says why, and nothing stands in for it.
#[test]
fn what_is_missing_says_why() {
    const FIRST: &str = "이 회사의 실적은 알 수 없습니다.";
    const SEARCH: &str = "어느 업종인지 찾고 있습니다.";
    const CUT_OFF: &str = "토스증권에 연결하지 못해";
    for (world, script, all) in [
        (World::Empty, "detail 005930", &[SEARCH][..]),
        (
            World::Broken,
            "detail 005930",
            &[
                FIRST,
                "토스증권에 연결하지 못해 어느 업종인지 알 수 없습니다.",
                "토스증권에 연결하지 못해 공매도와 신용 잔고를 알 수 없습니다.",
            ],
        ),
        (
            World::Live,
            "detail NVDA; companies awaited",
            &["처음에는 1분쯤 걸립니다. 42%"],
        ),
        (
            World::Live,
            "detail NVDA; companies failed",
            &[super::world::OFFLINE.get()],
        ),
        (
            World::Live,
            "detail NVDA; companies few",
            &["실적을 아는 같은 업종 회사가 6곳보다 적어"],
        ),
        (
            World::Live,
            "detail NVDA; companies unsorted",
            &["토스증권에 이 종목의 업종 정보가 없습니다."],
        ),
    ] {
        let mut hand = Hand::new(world);
        hand.play(script);
        for text in all {
            assert!(hand.has(text), "{world:?} {script}: {text}");
        }
        assert!(!hand.has(COMPARED), "{world:?} {script}");
        let is_cut_off = world == World::Broken;
        assert_eq!(hand.has(CUT_OFF), is_cut_off, "{world:?} {script}");
    }
    // What is there already is compared while the rest is on its way.
    let mut hand = Hand::new(World::Live);
    hand.play("detail NVDA; companies more");
    assert!(hand.has(COMPARED));
    assert!(hand.has("다른 회사의 실적을 더 모으고 있습니다(42%)."));
    // A key of the other country is nobody's business here.
    hand.play("companies few NVDA");
    assert!(!hand.has("OpenDART"));
    hand.play("detail 005930; companies few 005930");
    assert!(hand.has("OpenDART"));
}

#[test]
fn a_loss_is_told_as_it_is() {
    let mut hand = Hand::new(World::Sample);
    hand.play("detail NVDA; loses NVDA");
    assert!(hand.has("매출은 늘지만 아직 적자입니다."));
    let price = hand.said("가격,");
    assert!(price.contains("적자라서 순자산과 견줍니다."), "{price}");
    assert!(price.contains("PBR") && !price.contains("PER"), "{price}");
    assert!(hand.said("수익성,").contains("적자"));
    assert!(
        hand.said("주주환원,")
            .contains("배당도 자사주 매입도 없었습니다.")
    );
    // No number stands where there is none.
    assert!(hand.said("PER 적자, ").starts_with("PER 적자, 업종 중간"));
    // Who gets nothing sees what becomes of the own part.
    hand.play("click 주주환원,; rest");
    assert!(hand.has("주식 수 추이") && !hand.has("배당 추이"));
    assert!(hand.has("최근 5개 사업연도 동안 배당과 자사주 매입은 없었습니다."));
}

/// Values beyond everything, endless names and gaps.
#[test]
fn the_strangest_companies_do_no_harm() {
    for symbol in ["NVDA", "005930"] {
        for world in [World::Sample, World::Extreme] {
            let mut hand = Hand::new(world);
            hand.play(&format!("detail {symbol}; companies strange {symbol}"));
            let rows: Vec<String> = hand.marked();
            assert!(rows.len() >= 2, "{rows:?}");
            for (start, _) in SUBJECTS {
                hand.play(&format!("enter {start}; run 5"));
            }
            for metric in ["매출 성장률 ", "PER ", "부채비율 "] {
                let row = hand.said(metric);
                hand.play(&format!("enter {row}; run 5"));
            }
            let window = hand.harness.ctx.content_rect();
            let is_beside = |at: &Pos2| at.x < window.left() || at.x > window.right();
            let words = hand.words();
            let beside = words.iter().find(|(_, at)| is_beside(at));
            assert!(beside.is_none(), "{world:?} {symbol}: {beside:?}");
        }
    }
}

#[test]
fn a_sentence_can_be_given_to_the_assistant() {
    const ASK: &str = "주주환원 AI에 물어보기";
    const FINE: &str = "이거 괜찮은 건가요?";
    let with = |tool| {
        let mut hand = Hand::in_a_high_window(World::Sample);
        hand.engine.push(vs_core::Event::AiSettings(AiSettings {
            tool,
            shares_amounts: false,
            untrained: None,
        }));
        hand.play("detail NVDA");
        hand
    };
    assert!(!with(None).has(ASK));
    let mut hand = with(Some(AiTool::Claude));
    hand.click(ASK);
    hand.rest();
    assert!(
        hand.has("엔비디아 주주환원 이익의 63%에 대해"),
        "the sheet says what it is about"
    );
    hand.click(FINE);
    hand.rest();
    let sent = hand.engine.sent();
    let Some(Command::AskAi(_, AiTask::Ask(symbol, seen, question))) = sent.last() else {
        panic!("{:?}", sent.last());
    };
    assert_eq!(
        (symbol.as_ref(), question.as_str()),
        (Some(&nvidia()), FINE)
    );
    let seen = seen.as_ref().unwrap();
    let (title, rest) = seen.split_once('\n').unwrap();
    assert!(title.starts_with("주주환원 이익의"), "{title}");
    assert!(rest.contains("배당수익률"), "{rest}");
    // Without it the next question is about the whole stock.
    hand.click("질문 목록으로");
    hand.rest();
    hand.click("이 항목 빼고 묻기");
    hand.rest();
    hand.click("매출은 주로 어디에서 나오나요?");
    hand.rest();
    let sent = hand.engine.sent();
    let last = sent.last();
    assert!(matches!(
        last,
        Some(Command::AskAi(_, AiTask::Ask(Some(_), None, _)))
    ));
}

#[test]
fn every_figure_stands_at_the_end_by_year_and_by_quarter() {
    let mut hand = Hand::with(World::Sample, [1360.0, 4000.0], 1.0, None);
    hand.play("detail NVDA; rest");
    assert!(hand.said("자산: ").contains("2021 $"));
    assert!(
        hand.said("매출 증가율: 2021 알 수 없음, 2022 +")
            .contains("최근 4분기")
    );
    assert!(hand.has("52주 최고가"));
    hand.play("click 분기; rest");
    assert!(hand.said("자산: ").contains("2026.09 $"));
    // A quarter earns only a part of what a year does.
    assert!(hand.all_said("ROA: ").is_empty());
    // What nobody tells has no line.
    let mut f = sample::fundamentals(&nvidia()).unwrap();
    let all = f.years.iter_mut().chain(&mut f.quarters);
    for figures in all.chain([&mut f.latest]) {
        figures.research = None;
    }
    hand.engine.push(vs_core::Event::Fundamentals(Box::new(f)));
    hand.rest();
    assert!(hand.all_said("연구개발비").is_empty());
}
