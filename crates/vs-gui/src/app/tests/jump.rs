//! The search for a figure one level below a stock: the key that opens it, what it finds, and
//! that the page goes there.

use eframe::egui::{ImeEvent, vec2};
use vs_core::sample;

use super::*;
use crate::app::detail::find::{self, Entry};
use crate::ui::chrome;

const CONTROL: &str = "지표 찾기 (G)";
const FIELD: &str = "지표 찾기";

/// Both countries tell different things.
const STOCKS: [&str; 2] = ["NVDA", "005930"];

/// The key as Windows tells it.
fn g(pressed: bool) -> Event {
    Event::Key {
        key: Key::G,
        physical_key: Some(Key::G),
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn letter(text: &str) -> Event {
    Event::Text(text.into())
}

impl Hand {
    /// On the page of that stock.
    fn deep(symbol: &str) -> Self {
        let mut hand = Self::new(World::Sample);
        hand.play(&format!("detail {symbol}"));
        hand
    }

    /// All of that in the same frame.
    fn events(&mut self, events: impl IntoIterator<Item = Event>) {
        self.harness.input_mut().events.extend(events);
        self.harness.step();
    }

    /// What stands in the field, if the search is open.
    fn wanted(&self) -> Option<String> {
        let mut fields = self
            .harness
            .query_all_by(|node| name_of(node).is_some_and(|name| name == FIELD));
        let field = fields.next()?.accesskit_node();
        Some(field.value().unwrap_or_default())
    }

    fn entries(&mut self) -> Vec<Entry> {
        let app = self.app();
        let symbol = app.symbol.clone().unwrap();
        find::entries(&app.store, &mut app.detail, &symbol, crate::now()).unwrap()
    }

    /// Goes to the first one that fits.
    fn look_for(&mut self, text: &str) {
        self.play(&format!(
            "key G; run 9; text {text}; run 3; key Enter; run 45"
        ));
        assert_eq!(self.wanted(), None, "{text} leads nowhere");
    }

    /// The names of what has a bar of ink in front of it, as far as it can be seen.
    fn inked(&self) -> Vec<(String, Rect)> {
        let scale = self.harness.ctx.pixels_per_point();
        let window = self.harness.ctx.content_rect();
        let free = window.with_max_y(window.bottom() - chrome::COVERED);
        let bars = super::words::marks(self).into_iter();
        let bars = bars.filter(|bar| free.contains_rect(*bar));
        let named = bars.filter_map(|bar| {
            // Close behind it its line begins.
            let at = bar.center() + vec2(14.0, 0.0);
            let lines = self.harness.query_all_by(|node| name_of(node).is_some());
            let lines = lines.filter(|line| (line.rect() / scale).contains(at));
            let line = lines.min_by(|a, b| a.rect().area().total_cmp(&b.rect().area()))?;
            Some((name_of(&line.accesskit_node())?, bar))
        });
        named.collect()
    }

    /// Where the line with that in it stands, which has to be the only one with a bar.
    fn spot_of(&self, text: &str) -> Rect {
        let inked = self.inked();
        let mut spots = inked.iter().filter(|(name, _)| name.contains(text));
        let (Some((_, spot)), None) = (spots.next(), spots.next()) else {
            panic!("{text} isn't the one of {inked:?}");
        };
        *spot
    }
}

// --- The key --------------------------------------------------------------------

/// The same key gives another letter on a Hangul keyboard, and an input method may tell nothing
/// but that.
#[test]
fn the_key_opens_it_and_writes_nothing() {
    let composed = |text: &str| Event::Ime(ImeEvent::Preedit(text.into()));
    for (what, events) in [
        ("a Latin keyboard", vec![g(true), letter("g")]),
        ("Caps Lock", vec![g(true), letter("G")]),
        ("a Hangul keyboard", vec![g(true), letter("ㅎ")]),
        ("a key without a letter", vec![g(true)]),
        ("a letter without a key", vec![letter("ㅎ")]),
        (
            "a letter that is still open",
            vec![Event::Ime(ImeEvent::Enabled), composed("ㅎ")],
        ),
    ] {
        let mut hand = Hand::deep("NVDA");
        assert_eq!(hand.wanted(), None);
        hand.events(events);
        hand.events([g(false)]);
        hand.rest();
        assert_eq!(hand.wanted().as_deref(), Some(""), "{what}");
        assert_eq!(hand.focused(), FIELD, "{what}");
        assert!(
            hand.texts().iter().any(|text| text == "많이 보는 지표"),
            "{what}"
        );
        // Whatever comes now is meant for it.
        for text in ["p", "e", "g"] {
            hand.events([letter(text)]);
        }
        assert_eq!(hand.wanted().as_deref(), Some("peg"), "{what}");
    }
}

#[test]
fn a_key_that_stays_down_writes_nothing_either() {
    let mut hand = Hand::deep("NVDA");
    hand.events([g(true), letter("g")]);
    for text in ["g", "ㅎ"].into_iter().cycle().take(40) {
        hand.events([g(true), letter(text)]);
    }
    assert_eq!(hand.wanted().as_deref(), Some(""));
    hand.events([g(false)]);
    hand.events([g(true), letter("g")]);
    assert_eq!(hand.wanted().as_deref(), Some("g"));
}

#[test]
fn the_key_means_that_only_where_it_leads_somewhere() {
    let opens = |script: &str, modifiers: Modifiers| {
        let mut hand = Hand::new(World::Sample);
        hand.play(script);
        hand.key(modifiers, Key::G);
        hand.app().finder.is_some()
    };
    let page = "detail NVDA";
    assert!(opens(page, Modifiers::NONE) && opens(page, Modifiers::SHIFT));
    for modifiers in [Modifiers::ALT, Modifiers::COMMAND | Modifiers::CTRL] {
        assert!(!opens(page, modifiers), "{modifiers:?}");
    }
    for script in [
        "page 홈",
        "page 계좌",
        "income",
        "open NVDA",
        "trade NVDA",
        "page 시장; click 종목 찾기; rest",
        // A fund has no figures of its own.
        "detail NVDA; pays NVDA 5 3; rest",
        // Something is open that has the keys for itself.
        "detail NVDA; key ctrl+K; rest",
        "detail NVDA; key ctrl+J; rest",
        "detail NVDA; click 거래 방식: 모의투자; rest",
        "detail NVDA; enter 업종 고르기; rest",
    ] {
        assert!(!opens(script, Modifiers::NONE), "{script}");
    }
}

/// It names the key, and is there for who doesn't know it.
#[test]
fn a_small_control_opens_it_as_well() {
    let mut hand = Hand::deep("005930");
    for way in ["click", "enter"] {
        hand.play(&format!("{way} {CONTROL}; rest"));
        assert_eq!(hand.wanted().as_deref(), Some(""), "{way}");
        hand.play("key Escape; rest");
        assert_eq!(hand.app().page, Page::Detail, "{way}");
    }
    // Without it in sight there is still the key.
    hand.play("scroll -20; key G; rest");
    assert_eq!(hand.wanted().as_deref(), Some(""));
    hand.play("key Escape; pays 005930 5 3; rest");
    assert!(!hand.has(CONTROL), "a fund has nothing to find");
}

#[test]
fn what_lies_above_the_page_goes_first() {
    let mut hand = Hand::deep("NVDA");
    for way in ["Escape", "the mouse"] {
        hand.play("key G; rest");
        match way {
            "Escape" => hand.key(Modifiers::NONE, Key::Escape),
            _ => hand.side_button(PointerButton::Extra1),
        }
        hand.rest();
        assert_eq!(hand.wanted(), None, "{way}");
        assert_eq!(hand.app().page, Page::Detail, "{way}");
    }
    hand.key(Modifiers::NONE, Key::Escape);
    assert_eq!(hand.app().page, Page::Stock);
    // A message may lead to another page.
    hand.play("detail NVDA; key G; rest");
    hand.app().go(Page::News);
    hand.rest();
    assert!(hand.app().finder.is_none());
}

#[test]
fn stocks_are_still_found_with_their_own_keys() {
    for key in ["ctrl+F", "ctrl+K"] {
        let mut hand = Hand::deep("NVDA");
        hand.play(&format!("key G; rest; text per; rest; key {key}; rest"));
        assert_eq!(hand.wanted(), None, "{key}");
        assert!(hand.has("종목 검색"), "{key}");
        // Here it is a letter like any other.
        hand.events([g(true), letter("g")]);
        hand.events([g(false), letter("o")]);
        hand.rest();
        assert!(hand.app().finder.is_none());
        assert!(hand.texts().iter().any(|text| text == "go"), "{key}");
        hand.play(&format!("key {key}; rest; key {key}; rest"));
        hand.play("text 애플; rest; key Enter; rest");
        let app = hand.app();
        assert_eq!(app.page, Page::Stock, "{key}");
        assert_eq!(app.symbol, Some(Symbol::new("AAPL")), "{key}");
    }
}

// --- What it finds --------------------------------------------------------------

#[test]
fn a_figure_is_found_by_whatever_it_is_called() {
    let all = Hand::deep("005930").entries();
    for (typed, name, part) in [
        ("per", "PER", "기업 가치"),
        ("PER", "PER", "기업 가치"),
        ("P/E", "PER", "기업 가치"),
        ("피이알", "PER", "기업 가치"),
        // The keyboard was still set to the other language.
        ("ㅔㄷㄱ", "PER", "기업 가치"),
        ("qoekd", "배당", "모아 보기"),
        ("pbr", "PBR", "기업 가치"),
        ("ev", "기업가치(EV)", "기업 가치"),
        ("ev ebitda", "EV/EBITDA", "기업 가치"),
        ("evebitda", "EV/EBITDA", "기업 가치"),
        ("시총", "시가총액", "기업 가치"),
        ("배당률", "배당수익률", "기업 가치"),
        ("영업익", "영업이익", "손익"),
        ("영업이익률", "영업이익률", "수익성"),
        ("roe", "ROE", "수익성"),
        ("FCF", "잉여현금흐름(FCF)", "현금흐름"),
        ("잉여현금흐름", "잉여현금흐름(FCF)", "현금흐름"),
        ("빚", "부채", "재무 상태"),
        ("부채비율", "부채비율", "재무 상태"),
        ("자사주", "자사주 매입", "주주환원"),
        ("dps", "주당 배당", "한 주의 몫"),
        ("배당", "배당", "모아 보기"),
        ("배당일", "지난 배당", "모아 보기"),
        ("성장", "성장", "요약"),
        ("재무건전성", "재무 안전", "요약"),
        ("ytd", "올해", "주가 변화"),
        ("52주 신고가", "52주 최고가", "주가 위치와 변동"),
        (" 52주최고가 ", "52주 최고가", "주가 위치와 변동"),
        ("mdd", "1년 최대 낙폭", "주가 위치와 변동"),
        ("공매도", "공매도", "빌린 주식과 빌린 돈"),
        ("빚투", "빚내서 산 주식", "빌린 주식과 빌린 돈"),
        // The first consonants, and a word of which only a part is there.
        ("ㅂㄷ", "배당", "모아 보기"),
        ("ㅂㄷㅅㅇㄹ", "배당수익률", "기업 가치"),
        ("배당수", "배당수익률", "기업 가치"),
        ("영업이ㅇ", "영업이익", "손익"),
        // Where it stands helps as well.
        ("roe 비교", "ROE", "같은 업종과 비교"),
        ("같은 업종 per", "PER", "같은 업종과 비교"),
    ] {
        let found = find::search(&all, typed);
        let first = found.first().map(|entry| (&*entry.name, entry.part));
        assert_eq!(first, Some((name, part)), "{typed}");
    }
    for typed in ["qqqq", "삼성전자", "?", "  "] {
        assert!(find::search(&all, typed).is_empty(), "{typed}");
    }
}

/// First what is called just that, then what begins with it, and last what has it somewhere.
#[test]
fn the_best_fit_comes_first() {
    let all = Hand::deep("005930").entries();
    let names = |typed: &str| -> Vec<String> {
        let found = find::search(&all, typed).into_iter();
        found.map(|entry| entry.name.clone()).collect()
    };
    let begin = |names: &[String], with: &str| {
        let count = names.iter().take_while(|name| name.starts_with(with));
        count.count()
    };
    for typed in ["매출", "배당", "순이익", "EBITDA", "현금"] {
        let found = names(typed);
        assert_eq!(found[0], typed);
        let first = begin(&found, typed);
        assert!(first > 1 && first < found.len(), "{typed}: {found:?}");
        let rest = &found[first..];
        assert!(!rest.iter().any(|name| name.starts_with(typed)), "{rest:?}");
        // What has it in its own name is meant rather than what is only also called that.
        let own = rest.iter().take_while(|name| name.contains(typed)).count();
        let other = &rest[own..];
        assert!(!other.iter().any(|name| name.contains(typed)), "{other:?}");
    }
}

/// A line that gets a new name would lose the other ones without anybody noticing.
#[test]
fn every_other_name_belongs_to_a_line() {
    let both = STOCKS.map(|symbol| Hand::deep(symbol).entries());
    for name in find::known() {
        let is_there = both.iter().flatten().any(|entry| entry.name == name);
        assert!(is_there, "nothing is called {name}");
    }
}

/// The names of all lines and of what can be chosen, as they are painted.
fn lines(hand: &Hand) -> Vec<String> {
    let scale = hand.harness.ctx.pixels_per_point();
    let words = hand.words();
    let nodes = hand.harness.query_all_by(|node| {
        let can_focus = node.data().supports_action(Action::Focus);
        let has_value = name_of(node).is_some_and(|name| name.contains([' ', ',']));
        match node.role() {
            Role::Label => can_focus,
            // Plain words to choose from have no value.
            Role::RadioButton => has_value,
            _ => false,
        }
    });
    let names = nodes.filter_map(|node| {
        let place = node.rect() / scale;
        let inside = words.iter().filter(|(_, at)| place.contains(*at));
        // Their name is the first thing in them.
        let order = |at: Pos2| (at.x.round() as i32, at.y as i32);
        let first = inside.min_by_key(|(_, at)| order(*at));
        first.map(|(text, _)| text.clone())
    });
    names.collect()
}

/// Whoever sees something can also look for it. So nothing can be added to the page and be
/// forgotten here.
#[test]
fn whatever_stands_on_the_page_can_be_found() {
    const HEADINGS: [&str; 18] = [
        "배당",
        "최근 1년",
        "늘어난 속도",
        "배당 여력",
        "지난 배당",
        "같은 업종과 비교",
        "모든 지표",
        "기업 가치",
        "주가 변화",
        "주가 위치와 변동",
        "실적의 모든 항목",
        "손익",
        "성장",
        "수익성",
        "현금흐름",
        "재무 상태",
        "한 주의 몫",
        "주주환원",
    ];
    for symbol in STOCKS {
        // High enough for all of it at once.
        let mut hand = Hand::with(World::Sample, [1080.0, 5200.0], 1.0, None);
        hand.play(&format!("detail {symbol}"));
        for by in ["연간", "분기"] {
            hand.play(&format!("click {by}; rest"));
            let all = hand.entries();
            let lines = lines(&hand);
            let least = if by == "연간" { 110 } else { 100 };
            assert!(lines.len() > least, "{symbol} {by}: {}", lines.len());
            for name in &lines {
                // A year of what it can afford goes by the name of all of them.
                let is_period = name == "최근 4분기" || name.parse::<u16>().is_ok();
                let is_there = |e: &Entry| e.name == *name && e.way.is_some();
                let is_known = is_period || all.iter().any(is_there);
                assert!(is_known, "{symbol} {by}: nobody finds {name}");
            }
            let texts = hand.texts();
            for name in HEADINGS {
                let found = find::search(&all, name);
                assert!(found.iter().any(|entry| entry.is_start), "{symbol}: {name}");
                assert!(
                    texts.iter().any(|text| text == name),
                    "{symbol}: no {name} on the page"
                );
            }
        }
    }
}

/// Nobody could tell them apart.
#[test]
fn no_two_hits_look_the_same() {
    for symbol in STOCKS {
        for world in [World::Sample, World::Extreme, World::Broken] {
            let mut hand = Hand::new(world);
            hand.play(&format!("detail {symbol}"));
            let all = hand.entries();
            for (i, entry) in all.iter().enumerate() {
                let same = |other: &&Entry| (&other.name, other.part) == (&entry.name, entry.part);
                let count = all[i..].iter().filter(same).count();
                assert_eq!(count, 1, "{world:?} {symbol}: {entry:?}");
            }
        }
    }
}

#[test]
fn what_nobody_tells_says_so_and_leads_nowhere() {
    let mut hand = Hand::deep("NVDA");
    hand.play("loses NVDA; key G; rest; text 배당성향; rest; key Enter; rest");
    assert!(hand.has("배당성향 계산할 수 없음, 주주환원"));
    assert_eq!(hand.wanted().as_deref(), Some("배당성향"), "it stays open");
    let chosen = |hand: &Hand| {
        let marked = hand.marked();
        let hits = marked.iter().filter(|name| name.contains("주주환원"));
        hits.count()
    };
    assert_eq!(chosen(&hand), 0, "{:?}", hand.marked());
    // The keys go past it.
    hand.play("key Escape; rest; key G; rest; text 배당; rest; key ArrowDown; key ArrowDown");
    hand.rest();
    let wanted = "배당수익률 0%, 기업 가치";
    assert!(
        hand.marked().iter().any(|name| name == wanted),
        "{:?}",
        hand.marked()
    );
    hand.play("key Escape; rest; key G; rest; text 숏; rest");
    assert!(hand.has("공매도 국내 종목만, 빌린 주식과 빌린 돈"));
    // Nothing that is missing looks like a number.
    let mut hand = Hand::new(World::Broken);
    hand.play("detail 005930; key G; rest; text per; rest");
    assert!(hand.has("PER 알 수 없음, 기업 가치"));
    hand.play("key Escape; rest; key G; rest; text 공매도; rest");
    assert!(hand.has("공매도 알 수 없음, 빌린 주식과 빌린 돈"));
    let mut hand = Hand::new(World::Empty);
    hand.play("detail NVDA; key G; rest; text per; rest");
    assert!(hand.has("지표를 불러오고 있습니다."));
    let mut hand = Hand::deep("NVDA");
    hand.play("key G; rest; text qqqq; rest; key Enter; rest");
    assert!(hand.has("'qqqq'에 맞는 지표가 없습니다."));
}

// --- The way there --------------------------------------------------------------

/// From wherever the last one was, in the smallest window, where nearly all of it has to be
/// scrolled to.
#[test]
fn the_page_goes_to_everything_that_is_found() {
    let go = |symbol: &str| {
        let mut hand = Hand::deep(symbol);
        hand.hold_still();
        let all = hand.entries();
        let all: Vec<Entry> = all.into_iter().filter(|e| e.way.is_some()).collect();
        assert!(all.len() > 120, "{symbol}: {}", all.len());
        for entry in &all {
            let part = if entry.is_start { "" } else { entry.part };
            let (what, typed) = (
                format!("{symbol}: {}", entry.spoken()),
                format!("{} {part}", entry.name),
            );
            let hits = find::search(&all, &typed);
            let index = hits.iter().position(|hit| hit.way == entry.way);
            let index = index.unwrap_or_else(|| panic!("{what} isn't found"));
            hand.play(&format!("key G; run 2; text {typed}; run 2"));
            (0..index).for_each(|_| hand.key(Modifiers::NONE, Key::ArrowDown));
            hand.key(Modifiers::NONE, Key::Enter);
            hand.steps(4);
            assert_eq!(hand.wanted(), None, "{what} is still looked for");
            // Just one line has the mark. Others of them have been chosen by somebody.
            let inked = hand.inked();
            let value = match entry.value.as_str() {
                crate::format::UNKNOWN => "알 수 없음",
                value => value,
            };
            let is_it = |line: &String| line.contains(&entry.name) && line.contains(value);
            let found = inked.iter().filter(|(line, _)| is_it(line));
            assert_eq!(found.count(), 1, "{what} isn't the one of {inked:?}");
            let marked = hand.marked();
            let other = inked.iter().find(|(l, _)| !is_it(l) && !marked.contains(l));
            assert!(other.is_none(), "{what}: {other:?} has a mark as well");
        }
    };
    std::thread::scope(|scope| {
        for symbol in STOCKS {
            scope.spawn(move || go(symbol));
        }
    });
}

/// A figure stands in the middle, and where several begin they come after that.
#[test]
fn there_is_room_around_what_was_found() {
    let look = |size: [f32; 2]| {
        let mut hand = Hand::with(World::Sample, size, 1.0, None);
        hand.play("detail 005930");
        let free = size[1] - chrome::COVERED;
        for name in ["PSR", "설비투자", "주당 매출"] {
            hand.look_for(name);
            let at = hand.spot_of(name).center().y;
            assert!((at - free / 2.0).abs() < 90.0, "{name} at {at}, {size:?}");
        }
        let is_above = |at: f32| (30.0..100.0).contains(&at);
        for name in ["같은 업종과 비교", "현금흐름"] {
            hand.look_for(name);
            let at = hand.spot_of(name).center().y;
            assert!(is_above(at), "{name} at {at}, {size:?}");
        }
        // The years of the last line of many stand above the first one.
        hand.look_for("이자보상배율");
        hand.spot_of("이자보상배율");
        let words = hand.words();
        let mut years = words.iter().filter(|(text, _)| text == "최근 4분기");
        assert!(years.any(|(_, at)| is_above(at.y)), "{size:?}: {words:?}");
        // What can be seen well enough doesn't move.
        hand.look_for("영업이익률");
        let before = hand.words();
        hand.look_for("순이익률");
        hand.spot_of("순이익률");
        assert_eq!(hand.words(), before, "{size:?}");
    };
    std::thread::scope(|scope| {
        for size in [crate::LEAST, [1360.0, 860.0]] {
            scope.spawn(move || look(size));
        }
    });
}

#[test]
fn the_page_shows_what_it_belongs_to() {
    let symbol = Symbol::new("NVDA");
    let mut f = sample::fundamentals(&symbol).unwrap();
    // Only the quarters tell it.
    for figures in f.years.iter_mut().chain([&mut f.latest]) {
        figures.research = None;
    }
    let mut hand = Hand::new(World::Sample);
    hand.engine.push(vs_core::Event::Fundamentals(Box::new(f)));
    hand.play("detail NVDA");
    let is_by = |hand: &Hand, by: &str| hand.marked().iter().any(|name| name == by);
    assert!(is_by(&hand, "연간"));
    hand.look_for("연구개발비");
    assert!(is_by(&hand, "분기"));
    hand.spot_of("연구개발비: ");
    // What is there as well needs no other ones.
    hand.look_for("매출");
    assert!(is_by(&hand, "분기"));
    hand.look_for("ROA");
    assert!(is_by(&hand, "연간"));
    hand.spot_of("ROA: ");
    // The charts about a subject, and the others with the same figure.
    hand.look_for("성장");
    assert!(hand.has("매출 추이"));
    hand.look_for("같은 업종 roe");
    assert!(hand.has("ROE 규모가 비슷한 회사"));
    // Every payment takes the place of all the rest about the dividends.
    hand.play("enter 지난 배당 모두 보기; rest");
    assert!(hand.has("모든 배당 접기") && !hand.has("배당 여력"));
    hand.look_for("배당 여력");
    hand.spot_of("배당 여력");
    assert!(!hand.has("모든 배당 접기"));
}

#[test]
fn the_mark_goes_away_by_itself() {
    let mut hand = Hand::deep("NVDA");
    let is_there = |hand: &Hand| hand.inked().iter().any(|(name, _)| name.contains("PSR"));
    hand.look_for("PSR");
    assert!(is_there(&hand));
    hand.steps(SECOND * 2);
    assert!(!is_there(&hand));
    // On the way back to the page nobody looks for it any more.
    hand.look_for("PSR");
    hand.play("key Escape; run 20; key alt+ArrowLeft; run 20");
    assert_eq!(hand.app().page, Page::Detail);
    assert!(!is_there(&hand));
}

/// The page has moved below it, and nobody has pointed at what is there now.
#[test]
fn nothing_is_explained_that_came_below_the_pointer() {
    const MEANING: &str = "주가가 한 해 매출의 몇 배인지";
    let explains = |hand: &Hand| {
        let texts = hand.texts();
        texts.iter().any(|text| text.contains(MEANING))
    };
    let mut hand = Hand::deep("NVDA");
    hand.play("gone");
    hand.look_for("PSR");
    let line = hand.place("PSR ").center();
    let mut hand = Hand::deep("NVDA");
    hand.point(line);
    hand.look_for("PSR");
    hand.rest();
    assert_eq!(hand.place("PSR ").center(), line);
    assert!(!explains(&hand));
    hand.point(line + vec2(3.0, 0.0));
    hand.rest();
    assert!(explains(&hand), "{:?}", hand.texts());
}
