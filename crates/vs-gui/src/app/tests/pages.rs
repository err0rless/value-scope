//! Every page with every kind of data.

use eframe::egui::pos2;
use vs_core::rust_decimal::dec;

use super::tour::tour;
use super::*;

/// What would advise somebody.
const ADVICE: [&str; 12] = [
    "추천",
    "매수하세요",
    "매도하세요",
    "사세요",
    "파세요",
    "사야 합니다",
    "팔아야 합니다",
    "매수 의견",
    "매도 의견",
    "목표가",
    "저평가",
    "고평가",
];

/// The words that are on the screen are what matters here, so it also finds what no control
/// of its own has, such as the labels of a chart.
#[test]
fn everything_can_be_shown_and_read_aloud() {
    for size in [crate::LEAST, [1360.0, 860.0], [2560.0, 1440.0]] {
        tour(Choices::default(), size, false, |_, hand, _| {
            let mut wrong: Vec<String> = Vec::new();
            let unnamed = hand.unnamed().into_iter();
            wrong.extend(unnamed.map(|place| format!("something at {place:?} has no name")));
            for text in hand.texts() {
                let advice = ADVICE.iter().find(|advice| text.contains(*advice));
                wrong.extend(advice.map(|advice| format!("'{text}' advises: {advice}")));
                for odd in ["NaN", "inf", "None", "Some("] {
                    if text.contains(odd) {
                        wrong.push(format!("'{text}' contains {odd}"));
                    }
                }
            }
            wrong
        });
    }
}

/// Also from the very edge of the window, from the bar where a tab has just been clicked, and
/// from the panel. In a wide window there is a lot of room beside the page.
#[test]
fn the_wheel_turns_the_page_from_everywhere() {
    let check = |page: Page, size: [f32; 2]| {
        let window = Rect::from_min_size(Pos2::ZERO, size.into());
        let (middle, low) = (window.center().y, window.bottom() - 30.0);
        // Where every page is longer than the window.
        let mut hand = Hand::with(World::Extreme, size, 1.0, None);
        hand.app().go(page);
        hand.rest();
        let places = [
            pos2(0.5, middle),
            pos2(window.right() - 0.5, middle),
            pos2(window.right() - 120.0, middle),
            pos2(window.center().x, low),
            pos2(window.right() - 60.0, low),
        ];
        // Down and up again.
        for (at, lines) in places.into_iter().zip([-3.0, 3.0].into_iter().cycle()) {
            assert!(hand.turns(at, lines), "{page:?} in {size:?} from {at:?}");
        }
    };
    let pages = PAGES.map(|(page, ..)| page);
    let pages = [&pages[..], &[Page::Detail, Page::Income]].concat();
    std::thread::scope(|scope| {
        for size in [crate::LEAST, [2560.0, 680.0]] {
            for pages in pages.chunks(2) {
                scope.spawn(move || pages.iter().for_each(|page| check(*page, size)));
            }
        }
    });
}

#[test]
fn a_sheet_that_fits_stays_where_it_is() {
    for (world, script) in [
        (World::Sample, "page 홈; click 거래 방식: 모의투자"),
        (World::Live, "page 홈; click 거래 방식: 실거래"),
        (
            World::Live,
            "trade NVDA; click 주문 가능 금액의 10%; rest; click 주문 확인",
        ),
        (World::Live, "page 매매; enter 규칙 만들기"),
        (
            World::Live,
            "page 매매; enter 규칙 만들기; rest; click 다음: 실거래 규칙 확인",
        ),
        (World::Live, "page 매매; enter 애플 손절·익절 삭제"),
    ] {
        let mut hand = Hand::new(world);
        hand.play(script);
        hand.rest();
        let middle = pos2(540.0, 300.0);
        assert!(!hand.turns(middle, -3.0), "{script}");
    }
}

#[test]
fn the_wheel_leaves_what_is_below_a_sheet_alone() {
    for page in [Page::Home, Page::Account, Page::Stock] {
        let mut hand = Hand::new(World::Sample);
        hand.app().go(page);
        hand.play("rest; key ctrl+K; rest");
        assert!(!hand.turns(pos2(1.0, 300.0), -3.0), "{page:?}");
    }
}

/// Windows may make it smaller than it wants to be, for example on a small screen.
#[test]
fn a_tiny_window_does_no_harm() {
    for size in [[1.0, 1.0], [60.0, 500.0], [210.0, 210.0], [700.0, 300.0]] {
        for world in [World::Sample, World::Extreme, World::Live, World::Empty] {
            let mut hand = Hand::with(world, size, 1.0, None);
            for (page, ..) in PAGES {
                hand.app().go(page);
                hand.steps(20);
            }
            for page in [Page::Detail, Page::Income] {
                hand.app().go(page);
                hand.steps(20);
            }
            hand.app().go(Page::Detail);
            hand.play("run 20; key G; run 20; text per; run 5; key Enter; run 20");
            hand.play("read screen words; run 20");
            hand.play("key ctrl+K; run 20; key Escape; key ctrl+J; run 20; key Escape");
        }
    }
}

#[test]
fn samples_are_marked_everywhere() {
    for page in [
        "page 홈",
        "page 계좌",
        "income",
        "open NVDA",
        "detail NVDA",
        "page 매매",
        "page 시장",
        "page 시장; click 종목 찾기; rest",
        "page 뉴스",
    ] {
        let mut hand = Hand::new(World::Sample);
        hand.play(page);
        let is_marked = hand.texts().iter().any(|text| text.contains("예시"));
        assert!(is_marked, "{page} shows samples as if they were real");
    }
}

/// Every color on every page of those worlds, by day and at night.
fn every_color(worlds: &[World], check: impl Fn(Appearance, &str, Color32) + Sync) {
    std::thread::scope(|scope| {
        for appearance in [Appearance::Light, Appearance::Dark] {
            for world in worlds {
                let check = &check;
                scope.spawn(move || {
                    let mut hand = Hand::new(*world);
                    hand.arrange(in_look(appearance));
                    for (.., name) in PAGES {
                        hand.play(&format!("page {name}"));
                        let painted = hand.painted();
                        painted
                            .iter()
                            .for_each(|(_, c)| check(appearance, &name, *c));
                    }
                });
            }
        }
    });
}

/// A color is only believed as long as it never says anything else. Red is for what
/// rises and for buying, blue for what falls and for selling. A connection that works has a green
/// dot in the settings.
#[test]
fn colors_only_say_what_they_mean() {
    /// How far the channels are apart in what still is a gray.
    const GRAY: u8 = 26;
    let worlds = [World::Sample, World::Live, World::Broken, World::Extreme];
    every_color(&worlds, |appearance, page, color| {
        let [r, g, b, a] = color.to_srgba_unmultiplied();
        let most = r.max(g).max(b);
        if a < 24 || most - r.min(g).min(b) < GRAY {
            return;
        }
        let is_red = r == most && g.abs_diff(b) < 40;
        let is_blue = b == most && g <= b && r <= g;
        let is_dot = page == "설정" && g == most;
        assert!(
            is_red || is_blue || is_dot,
            "{page} has {color:?}, {appearance:?}"
        );
    });
}

/// Nothing glares on any page and nothing is a hole in it, in paper mode or with real money.
#[test]
fn nothing_is_white_or_black() {
    every_color(&[World::Sample, World::Live], |appearance, page, color| {
        let brightest = match appearance {
            Appearance::Dark => 0xe8,
            _ => 0xf2,
        };
        let (least, most) = (
            color.r().min(color.g()).min(color.b()),
            color.r().max(color.g()).max(color.b()),
        );
        let is_calm = color.a() < 255 || (least <= brightest && most >= 0x18);
        assert!(is_calm, "{page} has {color:?}, {appearance:?}");
    });
}

/// The color of the ground is no help with that, so the words have to say it.
#[test]
fn real_money_is_told_on_every_page() {
    let mut hand = Hand::new(World::Live);
    for (.., name) in PAGES {
        hand.play(&format!("page {name}"));
        assert!(hand.has("거래 방식: 실거래"), "{name}");
    }
    // Once more right where it is spent.
    for page in ["page 매매", "trade NVDA"] {
        hand.play(page);
        assert!(hand.has("실거래 · 실제 돈으로 주문합니다"), "{page}");
    }
}

#[test]
fn what_is_unknown_is_not_a_number() {
    let mut hand = Hand::new(World::Extreme);
    hand.play("open NVDA");
    for name in ["EBITDA", "EV/EBITDA"] {
        let figure = format!("{name} 알 수 없음");
        assert!(hand.has(&figure), "{name} is unknown");
    }
    // That there is none because of a loss is known.
    assert!(hand.has("PER 적자"));
}

#[test]
fn cash_that_nobody_knows_is_not_nothing() {
    let mut hand = Hand::new(World::Live);
    let mut real = hand.app().store.account_portfolio.clone().unwrap();
    real.cash = None;
    hand.engine.push(vs_core::Event::Portfolio(real));
    let says = |hand: &Hand, what: &str| hand.texts().iter().any(|t| t.contains(what));
    for page in ["page 계좌", "page 매매", "trade NVDA"] {
        hand.play(page);
        assert!(says(&hand, "알 수 없음"), "{page}");
        for wrong in ["$0.00", "총 자산", "기다리는 중"] {
            assert!(!says(&hand, wrong), "{page} says {wrong}");
        }
    }
    // Nothing can be taken of it.
    hand.play("click 주문 가능 금액의 10%; rest");
    assert!(says(&hand, "수량을 입력해 주세요"));
}

/// The accounts come together with the connection, so nothing else is on its way.
#[test]
fn a_connection_without_an_account_isnt_waited_for() {
    const WHY: &str = "연결되었지만 사용할 수 있는 계좌가 없습니다.";
    let mut hand = Hand::new(World::Empty);
    for event in [
        vs_core::Event::Link(Source::Toss, Link::Connected),
        vs_core::Event::Accounts(Vec::new(), None),
    ] {
        hand.engine.push(event);
    }
    hand.play("page 계좌");
    assert!(hand.sees("계좌 없음") && hand.sees(WHY));
    assert!(!hand.sees("계좌 정보를 받고 있습니다."));
    hand.play("click 연결 설정 보기; rest");
    assert_eq!(hand.app().page, Page::Settings);
    assert!(hand.sees(WHY) && !hand.sees("계좌를 불러오고 있습니다."));
}

/// It is an address of the user, so only that there is one is said.
#[test]
fn what_the_sec_gets_is_never_shown_again() {
    const ADDRESS: &str = "somebody@example.com";
    let mut hand = Hand::new(World::Sample);
    let save = "focus SEC에 보낼 이메일; rest; click SEC 연락처 저장; rest";
    hand.play("page 설정");
    hand.engine.forget();
    hand.play(save);
    hand.play("focus SEC에 보낼 이메일; key Enter; rest");
    assert_eq!(hand.sent(), [], "an empty field deletes nothing");
    hand.play(&format!("focus SEC에 보낼 이메일; text {ADDRESS}; {save}"));
    assert_eq!(hand.sent(), [Command::SetSecContact(ADDRESS.into())]);
    assert!(hand.sees("연락처를 저장해 두었습니다."));
    assert!(!hand.sees(ADDRESS) && !hand.has(ADDRESS) && !hand.has("SEC에 보낼 이메일"));
    hand.play("focus SEC 연락처 삭제; rest; click SEC 연락처 삭제; rest");
    assert_eq!(hand.sent().last(), Some(&Command::SetSecContact("".into())));
    assert!(hand.has("SEC에 보낼 이메일") && !hand.has(ADDRESS));
    hand.play("focus SEC에 보낼 이메일; key ctrl+Z; key Enter; rest");
    assert_eq!(hand.sent().len(), 2, "undoing has brought it back");
}

/// The others come from elsewhere, where somebody may still answer.
#[test]
fn what_only_the_broker_tells_isnt_waited_for_without_it() {
    const WAITING: &str = "아직 값을 받지 못했습니다.";
    let mut hand = Hand::new(World::Broken);
    for (id, is_waiting) in [
        ("SPY", false),
        ("KOSPI", false),
        ("KR_BOND_3Y", false),
        ("USDKRW", true),
        ("US_10Y", true),
    ] {
        hand.app().market.choose(id);
        hand.play("page 시장");
        assert_eq!(hand.sees(WAITING), is_waiting, "{id}");
    }
}

/// It has the places of its price, also if it is below a dollar.
#[test]
fn a_fund_changes_by_cents() {
    let mut hand = Hand::new(World::Sample);
    let mut all = vs_core::sample::indicators();
    let fund = all.iter_mut().find(|i| i.id == "SPY").unwrap();
    fund.value = dec!(86.55);
    (fund.change, fund.change_rate) = (Some(dec!(0.44)), Some(dec!(0.0051)));
    hand.engine.push(vs_core::Event::Indicators(all));
    hand.app().market.choose("SPY");
    hand.play("page 시장");
    assert!(hand.sees("$0.44 · 0.51%"), "{:?}", hand.texts());
}

/// Whoever can't see the curve only has its name.
#[test]
fn the_past_of_stocks_alone_isnt_called_that_of_everything() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 계좌");
    assert!(hand.has("총 자산이 걸어온 길"));
    let mut paper = hand.app().store.paper_portfolio.clone().unwrap();
    paper.cash = None;
    hand.engine.push(vs_core::Event::Portfolio(paper));
    hand.rest();
    assert!(hand.has("보유 주식 평가금액이 걸어온 길"));
    assert!(!hand.has("총 자산"));
}

#[test]
fn a_stock_is_found_with_the_keyboard_alone() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 홈; key ctrl+K; rest; text 테슬; rest; key Enter; rest");
    assert_eq!(hand.app().page, Page::Stock);
    assert_eq!(hand.app().symbol, Some(Symbol::new("TSLA")));
    // The second one of the list, which begins with what was looked at last.
    hand.play("page 홈; open NVDA; page 홈; key ctrl+K; rest; key ArrowDown; key Enter; rest");
    assert_eq!(hand.app().symbol, Some(Symbol::new("TSLA")));
    // Where orders are made only the stock changes.
    hand.play("page 매매; key ctrl+K; rest; text aapl; rest; key Enter; rest");
    assert_eq!(hand.app().page, Page::Trade);
    assert_eq!(hand.app().symbol, Some(Symbol::new("AAPL")));
}

#[test]
fn keys_open_every_page() {
    let mut hand = Hand::new(World::Sample);
    let keys = [
        (Key::Num1, Page::Home),
        (Key::Num2, Page::Account),
        (Key::Num3, Page::Stock),
        (Key::Num4, Page::Trade),
        (Key::Num5, Page::Market),
        (Key::Num6, Page::News),
        (Key::Num7, Page::Settings),
    ];
    assert_eq!(keys.map(|(_, page)| page), PAGES.map(|(page, ..)| page));
    for (key, page) in keys.into_iter().rev() {
        hand.key(Modifiers::COMMAND, key);
        assert_eq!(hand.app().page, page);
    }
    hand.key(Modifiers::COMMAND, Key::Tab);
    assert_eq!(hand.app().page, Page::Account);
    hand.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab);
    hand.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab);
    assert_eq!(hand.app().page, Page::Settings);
}

/// In the smallest window there is as much in the bar as in any other, also with real money.
#[test]
fn the_tabs_leave_room_for_both_corners() {
    for width in (crate::LEAST[0] as u16..=1600).step_by(8) {
        let size = [f32::from(width), crate::LEAST[1]];
        let window = Rect::from_min_size(Pos2::ZERO, size.into());
        let [mode, tabs, tools] = chrome::places(window, PAGES.len(), 2);
        let gaps = [tabs.left() - mode.right(), tools.left() - tabs.right()];
        assert!(gaps.into_iter().all(|gap| gap >= 12.0), "{width}: {gaps:?}");
        assert!(mode.width() > 260.0, "{width}: {}", mode.width());
    }
    let mut hand = Hand::new(World::Live);
    hand.play("page 홈; gone; rest");
    let names = PAGES.map(|(.., name)| name.get());
    let all = ["거래 방식: 실거래", "모두 중지"].into_iter().chain(names);
    let all: Vec<&str> = all.chain(["종목 검색", "AI에 질문"]).collect();
    let places: Vec<Rect> = all.iter().map(|name| hand.place(name)).collect();
    for (two, names) in places.windows(2).zip(all.windows(2)) {
        assert!(two[0].right() <= two[1].left() + 0.5, "{names:?}: {two:?}");
    }
    let is_cut = |(text, at): &(String, Pos2)| at.y > places[0].top() && text.ends_with('…');
    assert!(!hand.words().iter().any(is_cut), "{:?}", hand.words());
}

/// It leads to the choices, closes when one is taken, and hands the focus back to its button.
#[test]
fn a_menu_can_be_used_with_the_keyboard() {
    const CHOICE: &str = "5일 이동평균선";
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA; enter 이동평균선 고르기; rest; key Tab");
    assert_eq!(hand.focused(), CHOICE);
    hand.play("key Enter; rest");
    assert!(!hand.has(CHOICE));
    assert!(hand.focused().starts_with("이동평균선 고르기, 지금 5일"));
    hand.play("key Enter; rest; key Tab; key Escape; rest");
    assert!(!hand.has(CHOICE));
    assert!(hand.focused().starts_with("이동평균선 고르기, 지금 5일"));
}

/// With Tab from the first to the last, and back with Shift.
#[test]
fn the_keyboard_gets_everywhere() {
    for (page, wanted) in [
        (
            "open AAPL",
            &[
                "관심 종목에 넣기",
                "애플 매매 화면 열기",
                "일봉",
                "AAPL 차트",
                "PER",
                "ROE",
                "순이익 성장",
                "BPS",
                "AI로 이 회사 정리",
            ][..],
        ),
        (
            "detail 005930",
            &[
                "삼성전자 종목 화면으로 돌아가기",
                "지표 찾기 (G)",
                "가격, ",
                "PER 14.97배",
                "주주환원, ",
                "주식 수 변화",
                "주당 배당 1,440원",
                "산 가격 대비 ",
                "3년 연평균 ",
                "2025 배당, 순이익 대비 ",
                "지난 배당 모두 보기",
                "EV/EBITDA",
                "업종 고르기, 지금 예시 업종",
                "영업이익률 29.3%, ",
                "SK하이닉스 −16.8%, 종목 화면 열기",
            ],
        ),
        (
            "income",
            &[
                "계좌 화면으로 돌아가기",
                "달러로 보기",
                "연도별로 보기",
                "1년 예상 배당, 보유 종목 6개 ",
                "산 금액 대비 ",
                "받은 내역 모두 보기",
                "주가 대비",
                "지금까지 받음",
                "코카콜라 종목 보기, 보유 30주, ",
                "JP모건 종목 보기, 판 종목, ",
            ],
        ),
        (
            "trade AAPL",
            &[
                "매수 호가 231.42",
                "매도",
                "주문 수량",
                "주문 가능 금액의 50%",
            ],
        ),
        (
            "page 시장; click 종목 찾기; rest; click 싸고 잘 버는 회사; rest",
            &[
                "지표",
                "빠르게 크는 회사",
                "국내 종목만",
                "찾는 조건을 말로 적기",
                "PER 숫자로 적기, 12배 이하",
                "PER 조건 빼기",
                "PER 최소 제한 없음",
                "PER 최대 12배",
                "모두 지우기",
                "흑자 전환 조건",
                "유동비율 조건",
                "ROE 높은 순",
                "현재가 $174.38",
            ],
        ),
        (
            "page 뉴스; click 종목별; rest; click 삼성전자, 보유; rest",
            &[
                "시장 전체",
                "분야별",
                "최신순",
                "모든 종목, 기사 30건",
                "테슬라, 관심, ",
                "다른 종목 4개 보기",
                "AI로 내 종목 브리핑",
                "[예시] 반도체 수출 석 달 연속 증가",
                "삼성전자 종목 보기",
                "모든 종목 보기",
                "[예시] 삼성전자, 신제품 공개 행사 일정 확정",
            ],
        ),
    ] {
        let mut hand = Hand::new(World::Sample);
        hand.play(page);
        let mut names: Vec<String> = Vec::new();
        loop {
            hand.key(Modifiers::NONE, Key::Tab);
            hand.steps(3);
            let name = hand.focused();
            assert!(!name.is_empty(), "something has the focus, {page}");
            // After the last one the first one follows.
            if names.first() == Some(&name) {
                break;
            }
            names.push(name);
            assert!(names.len() < 300, "it never ends: {names:?}");
        }
        let everywhere = ["홈", "거래 방식: 모의투자", "종목 검색"];
        for wanted in wanted.iter().chain(&everywhere) {
            let is_there = names.iter().any(|name| name.contains(wanted));
            assert!(is_there, "{wanted} is not among {names:#?}");
        }
        let bar = |name: &String| name == "스크롤 막대";
        assert!(!names.iter().any(bar), "the focus stops at a scroll bar");
        hand.harness.input_mut().modifiers = Modifiers::SHIFT;
        hand.harness.get_by_label("종목 검색").focus();
        hand.steps(3);
        let last = names.iter().position(|name| name == "종목 검색").unwrap();
        for name in names[..last].iter().rev() {
            hand.key(Modifiers::SHIFT, Key::Tab);
            hand.steps(3);
            assert_eq!(hand.focused(), *name, "{page}");
        }
    }
}

#[test]
fn news_open_in_the_browser_and_nothing_else_does() {
    let mut hand = Hand::new(World::Sample);
    let mut news = vs_core::sample::news();
    for (i, news) in news.iter_mut().enumerate() {
        news.url = format!("https://example.com/{i}");
    }
    hand.engine.push(vs_core::Event::News(news.clone()));
    hand.play("page 뉴스");
    hand.click(&news[0].title);
    assert_eq!(hand.opened(), [news[0].url.clone()]);
    // A feed that wants to start a program.
    news.iter_mut()
        .for_each(|n| n.url = "file:///C:/Windows/System32/calc.exe".into());
    hand.engine.push(vs_core::Event::News(news.clone()));
    hand.rest();
    hand.click(&news[0].title);
    assert!(hand.opened().is_empty());
    hand.steps(2);
    assert!(hand.has("알림: 브라우저에서 열 수 없음"));
}

#[test]
fn keys_leave_the_screen_as_soon_as_they_are_sent() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 설정; focus 토스증권 client_id; text made-up-id");
    hand.play("focus 토스증권 client_secret; text made-up-secret; rest");
    let is_shown = |hand: &Hand| hand.texts().iter().any(|text| text.contains("made-up"));
    assert!(!is_shown(&hand), "a secret can be read on the screen");
    hand.play("key Enter; run 2");
    let sent = hand.sent();
    assert!(
        sent.iter()
            .any(|c| matches!(c, Command::SaveTossKeys { .. }))
    );
    // Not even what the command says about itself.
    assert!(!format!("{sent:?}").contains("made-up"));
}

#[test]
fn a_stock_is_found_with_either_shortcut() {
    for key in [Key::F, Key::K] {
        let mut hand = Hand::new(World::Sample);
        hand.key(Modifiers::COMMAND, key);
        hand.rest();
        assert!(hand.app().search.is_some(), "{key:?} opens the search");
        // What is typed goes right into the field.
        hand.write("엔비");
        hand.rest();
        assert!(hand.has("엔비"), "{key:?}");
        hand.key(Modifiers::COMMAND, key);
        hand.rest();
        assert!(hand.app().search.is_none(), "{key:?} closes it");
    }
}

/// The same press doesn't take the first stock of the list already.
#[test]
fn enter_on_its_button_only_opens_the_search() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 홈; enter 종목 검색; rest");
    assert!(hand.app().search.is_some());
    assert_eq!(hand.app().page, Page::Home);
}

/// The engine needs a moment to answer, and until then the list is that of an older search.
#[test]
fn enter_opens_what_was_typed_and_not_what_was_found_before() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 홈; key ctrl+K; rest; text NVDA; rest; key Escape; rest");
    hand.play("key ctrl+K; rest; text TSLA; key Enter");
    assert_eq!(hand.app().symbol, None);
    hand.rest();
    assert_eq!(hand.app().symbol, Some(Symbol::new("TSLA")));
    assert!(hand.app().search.is_none());
    // Nothing fits, so there is nothing that could open later.
    hand.play("key ctrl+K; rest; text nobody; key Enter; rest; key ctrl+A; text NVDA; rest");
    assert_eq!(hand.app().symbol, Some(Symbol::new("TSLA")));
    assert!(hand.app().search.is_some());
    hand.play("key Enter; rest");
    assert_eq!(hand.app().symbol, Some(Symbol::new("NVDA")));
}

#[test]
fn a_comma_opens_the_settings_from_everywhere() {
    for before in [Key::Num2, Key::F, Key::J, Key::Comma] {
        let mut hand = Hand::new(World::Sample);
        hand.key(Modifiers::COMMAND, before);
        hand.rest();
        hand.key(Modifiers::COMMAND, Key::Comma);
        hand.rest();
        assert_eq!(hand.app().page, Page::Settings, "{before:?}");
        assert!(!hand.app().is_covered(), "{before:?} is still open");
    }
}

/// The periods are written like those of real companies: `2026.09`.
#[test]
fn results_have_periods_that_fit_and_no_chart_without_a_value() {
    // As narrow as it can be, and high enough for all of it.
    let size = [crate::LEAST[0], 2000.0];
    let mut hand = Hand::with(World::Sample, size, 1.0, None);
    let symbol = Symbol::new("AAPL");
    let mut f = vs_core::sample::fundamentals(&symbol).unwrap();
    for quarter in &mut f.quarters {
        (quarter.operating_income, quarter.ebitda) = (None, None);
    }
    hand.engine.push(vs_core::Event::Fundamentals(Box::new(f)));
    hand.play("open AAPL; rest");
    let texts = hand.texts();
    let count = |text: &str| texts.iter().filter(|t| *t == text).count();
    // Each of the four charts that are left, and two of margins.
    assert_eq!((count("25.3"), count("26.3")), (6, 6), "{texts:?}");
    assert!(count("6월") >= 12 && count("2026.03") == 0, "{texts:?}");
    assert!(hand.has("공시 자료에 없는 항목: 영업이익, EBITDA"));
    hand.play("click 연간; rest");
    assert!(!hand.has("공시 자료에 없는 항목: 영업이익, EBITDA"));
}

/// The app can be built so that it only shows what there is.
#[test]
fn nothing_leads_to_an_order_while_trading_is_off() {
    for world in [World::Sample, World::Live] {
        let mut hand = Hand::new(world);
        hand.app().trades = false;
        hand.engine.forget();
        hand.play("page 홈; rest; open NVDA; rest");
        assert!(!hand.has("매매"), "no tab");
        assert!(!hand.has("엔비디아 매매 화면 열기"));
        assert!(!hand.has("모두 중지"));
        for (key, page) in [(Key::Num4, Page::Market), (Key::Num6, Page::Settings)] {
            hand.key(Modifiers::COMMAND, key);
            hand.rest();
            assert_eq!(hand.app().page, page);
        }
        for name in ["한도 저장", "모의투자 처음부터"] {
            assert!(!hand.has(name), "{name}");
        }
        // Once around with the keyboard.
        for _ in 0..6 {
            hand.key(Modifiers::COMMAND, Key::Tab);
            hand.rest();
            assert_ne!(hand.app().page, Page::Trade);
        }
        assert_eq!(hand.app().page, Page::Settings);
        // What is left at the broker can still be stopped.
        assert_eq!(hand.has("모두 중지"), world == World::Live);
    }
}
