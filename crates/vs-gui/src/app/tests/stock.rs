//! The page of a stock: the company in numbers beside its chart, and the way from there to an
//! order.

use std::collections::HashSet;

use eframe::egui::vec2;
use vs_core::rust_decimal::dec;
use vs_core::{AiSettings, Interval, Origin, sample};

use super::*;

/// What an order is made with, and is never beside the chart.
const ORDERING: [&str; 6] = [
    "매수 호가",
    "매도 호가",
    "주문 가격",
    "주문 수량",
    "주문 가능 금액의 10%",
    "주문 확인",
];

/// Everything that is said about a company, from above to below.
const FIGURES: [&str; 31] = [
    "PER",
    "PBR",
    "EV/EBITDA",
    "배당수익률",
    "PSR",
    "PEG",
    "FCF 수익률",
    "매출총이익률",
    "영업이익률",
    "순이익률",
    "FCF 마진",
    "ROE",
    "ROA",
    "ROIC",
    "매출 성장",
    "영업이익 성장",
    "순이익 성장",
    "부채비율",
    "유동비율",
    "순차입금/EBITDA",
    "이자보상배율",
    "배당성향",
    "자사주 매입 수익률",
    "주주환원 수익률",
    "주식 수 변화",
    "시가총액",
    "기업가치(EV)",
    "EBITDA",
    "잉여현금흐름(FCF)",
    "EPS",
    "BPS",
];

fn nvidia() -> Symbol {
    Symbol::new("NVDA")
}

/// The newest of its days, as if it weren't on the market for longer.
fn days(count: usize) -> vs_core::Event {
    let all = sample::candles(&nvidia(), Interval::Day);
    let newest = all[all.len() - count..].to_vec();
    vs_core::Event::Candles(nvidia(), Interval::Day, newest, Origin::Sample)
}

impl Hand {
    /// The whole name of a figure, which ends with its value.
    fn figure(&self, name: &str) -> String {
        let nodes = self.harness.query_all_by(|node| {
            let rest = name_of(node).and_then(|other| Some(other.strip_prefix(name)?.to_owned()));
            rest.is_some_and(|rest| rest.starts_with(' '))
        });
        let mut names = nodes.filter_map(|node| name_of(&node.accesskit_node()));
        names
            .next()
            .unwrap_or_else(|| panic!("{name} isn't on the page"))
    }

    /// Whether it can be chosen, as what the curve is about.
    fn is_choice(&self, name: &str) -> bool {
        let name = self.figure(name);
        let is_it = |node: &AccessKitNode| node.role() == Role::RadioButton;
        let mut nodes = self.harness.query_all_by(is_it);
        nodes.any(|node| node.accesskit_node().label().as_deref() == Some(&name))
    }
}

#[test]
fn nothing_is_ordered_beside_a_chart() {
    for world in [World::Sample, World::Live] {
        for symbol in ["AAPL", "NVDA", "005930"] {
            let mut hand = Hand::new(world);
            hand.play(&format!("open {symbol}"));
            for name in ORDERING {
                assert!(!hand.has(name), "{name} is on the page of {symbol}");
            }
            // Everything is where orders are made.
            hand.play(&format!("trade {symbol}"));
            for name in ORDERING {
                assert!(hand.has(name), "{name} is missing for {symbol}");
            }
        }
    }
}

#[test]
fn a_small_button_leads_to_an_order_for_the_same_stock() {
    const ORDER: &str = "삼성전자 매매 화면 열기";
    const ASK: &str = "AI로 이 회사 정리";
    for size in [crate::LEAST, [1360.0, 860.0], [2560.0, 1440.0]] {
        for tool in [Some(vs_core::AiTool::Claude), None] {
            let mut hand = Hand::with(World::Sample, size, 1.0, None);
            hand.engine.push(vs_core::Event::AiSettings(AiSettings {
                tool,
                shares_amounts: false,
                untrained: None,
            }));
            hand.play("open 005930");
            let (button, star) = (hand.place(ORDER), hand.place("관심 종목"));
            assert!((button.center().y - star.center().y).abs() < 1.0);
            assert!(star.right() < button.left() && button.height() < 36.0);
            assert_eq!(hand.has(ASK), tool.is_some());
            let end = match tool {
                Some(_) => hand.place(ASK).left(),
                None => hand.place("005930 차트").right() + 64.0,
            };
            assert!(button.right() < end, "{button:?} goes on to {end}");
            hand.click(ORDER);
            hand.rest();
            assert_eq!(hand.app().page, Page::Trade);
            assert_eq!(hand.app().symbol, Some(Symbol::new("005930")));
            assert!(hand.has("주문할 종목: 삼성전자, 바꾸기"));
            // The keyboard gets there as well.
            hand.play(&format!("open 005930; enter {ORDER}; rest"));
            assert_eq!(hand.app().page, Page::Trade);
        }
    }
}

/// With the keyboard alone, which also brings them into view, in the smallest window. The
/// strangest company has losses, and little is known of it.
#[test]
fn every_figure_says_what_it_means() {
    for world in [World::Sample, World::Extreme] {
        let mut hand = Hand::new(world);
        hand.play("open NVDA");
        let window = hand.harness.ctx.content_rect();
        let mut meanings = HashSet::new();
        for name in FIGURES {
            let figure = hand.figure(name);
            hand.play(&format!("focus {figure}; run 40"));
            assert_eq!(hand.focused(), figure);
            // What is explained has its name once more, above everything else.
            let words = hand.words();
            let start = words.iter().rposition(|(text, _)| text == name);
            let said = &words[start.unwrap_or_else(|| panic!("nothing explains {name}"))..];
            let meaning = said
                .iter()
                .map(|(text, _)| text)
                .find(|text| text.ends_with("니다."));
            let meaning = meaning.unwrap_or_else(|| panic!("{name} only says {said:?}"));
            assert!(
                meanings.insert(meaning.clone()),
                "{name} says what another one does: {meaning}"
            );
            assert!(said.len() > 3, "{name} only says {said:?}");
            for (text, at) in said {
                assert!(window.contains(*at), "{name}: {text} is out of sight");
            }
        }
    }
}

#[test]
fn the_curve_follows_the_chosen_multiple() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA");
    for name in ["PBR", "EV/EBITDA", "배당수익률", "PER"] {
        let curve = format!("{name} 추이");
        assert!(!hand.has(&curve));
        let figure = hand.figure(name);
        hand.click(&figure);
        hand.steps(1);
        assert!(hand.has(&curve), "{name}");
        // At the pointer it says what it was on that day.
        let at = hand.place(&curve).center();
        hand.point(at);
        hand.rest();
        let texts = hand.texts();
        let day = texts
            .iter()
            .position(|text| text.len() == "2026.01.02".len() && text.starts_with("202"));
        let day = day.unwrap_or_else(|| panic!("no day: {texts:?}"));
        let unit = if name == "배당수익률" {
            '%'
        } else {
            '배'
        };
        assert!(texts[day + 1].ends_with(unit), "{texts:?}");
        hand.play("gone; rest");
    }
    // What somebody wants to know is the same for every company.
    hand.play("click PBR; rest; open AAPL");
    assert!(hand.has("PBR 추이") && !hand.has("PER 추이"));
}

#[test]
fn the_past_is_as_long_as_what_is_known_of_it() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA");
    for (count, time) in [(1300, "3년 7개월"), (400, "1년 1개월"), (200, "7개월")] {
        hand.engine.push(days(count));
        hand.rest();
        let about = format!("주가 수준 최근 {time}");
        assert!(hand.has(&about), "{count} days: {:?}", hand.texts());
    }
}

#[test]
fn a_past_that_is_too_short_leaves_no_hole() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA");
    assert!(hand.has("PER 추이") && hand.is_choice("PER"));
    hand.engine.push(days(60));
    hand.rest();
    assert!(!hand.has("추이") && !hand.has("주가 수준 최근"));
    // There is nothing to choose, and one line follows the other.
    assert!(!hand.is_choice("PER"));
    let heading = hand.place("주가 수준");
    let rows = FIGURES[..7].iter().map(|name| {
        let figure = hand.figure(name);
        hand.place(&figure)
    });
    let rows: Vec<Rect> = rows.collect();
    assert!(rows[0].top() - heading.bottom() < 16.0);
    for two in rows.windows(2) {
        let between = two[1].top() - two[0].bottom();
        assert!((0.0..4.0).contains(&between), "{between} between two lines");
    }
    hand.engine.push(days(400));
    hand.rest();
    assert!(hand.has("PER 추이") && hand.is_choice("PER"));
}

/// A company that was never in profit has no PER to look back at.
#[test]
fn without_a_past_of_its_own_the_curve_is_about_another_one() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA");
    let mut f = sample::fundamentals(&nvidia()).unwrap();
    let loss = Some(dec!(-5));
    (f.per, f.latest.net_income) = (None, loss);
    f.history
        .iter_mut()
        .for_each(|basis| basis.net_income = loss);
    hand.engine.push(vs_core::Event::Fundamentals(Box::new(f)));
    hand.rest();
    assert!(hand.has("PER 적자") && !hand.is_choice("PER"));
    assert!(hand.has("PBR 추이") && hand.is_choice("PBR"));
}

#[test]
fn what_is_on_its_way_keeps_its_place() {
    let mut hand = Hand::new(World::Empty);
    hand.play("open NVDA");
    // The chart and the curve beside it say it, and everything else has its name already.
    for text in [
        "차트를 기다리고 있습니다.",
        "지난 흐름을 기다리고 있습니다.",
    ] {
        assert!(hand.has(text), "{text}");
    }
    let texts = hand.texts();
    for name in ["주가 수준", "PER", "PBR", "PSR", "EV/EBITDA", "PEG"] {
        assert!(texts.iter().any(|text| text == name), "{name}");
    }
}

/// Below its first day a name would stand below two years.
#[test]
fn years_are_named_below_their_middle() {
    let mut hand = Hand::new(World::Live);
    hand.play("open NVDA; click PBR; rest");
    let [page, _] = hand.layers();
    let years = page.iter().filter_map(|(text, at)| {
        let year: i32 = text.strip_prefix('’')?.parse().ok()?;
        Some((year, at.x))
    });
    let years: Vec<_> = years.collect();
    assert!(years.len() >= 3, "{years:?}");
    let ways: Vec<f32> = years.windows(2).map(|pair| pair[1].1 - pair[0].1).collect();
    let (_, whole) = ways.split_first().unwrap();
    assert!(
        whole.iter().all(|way| (way - whole[0]).abs() < 3.0),
        "{years:?}"
    );
}

#[test]
fn a_fund_says_why_it_has_no_figures() {
    const WHY: &str = "ETF는 기업이 아니라서 재무제표가 없습니다.";
    for size in [crate::LEAST, [1360.0, 860.0]] {
        let mut hand = Hand::with(World::Sample, size, 1.0, None);
        hand.play("open NVDA; fund NVDA; rest");
        for name in ["주가 수준", "PER", "ROE", "실적"] {
            let is_there = hand.texts().iter().any(|text| text == name);
            assert!(!is_there, "{name}");
        }
        // The third column isn't left empty: the news are there instead of below the chart.
        let (heading, why) = (hand.place("기업 지표"), hand.place(WHY));
        let news = hand.places("이 종목의 뉴스");
        assert_eq!(news.len(), 1);
        assert_eq!(
            (heading.left(), why.left()),
            (news[0].left(), news[0].left())
        );
        assert!((20.0..80.0).contains(&(news[0].top() - why.bottom())));
        assert!(hand.has("NVDA 차트") && hand.has("엔비디아 매매 화면 열기"));
    }
}

#[test]
fn a_fund_says_what_it_pays() {
    for size in [crate::LEAST, [1360.0, 860.0]] {
        let mut hand = Hand::with(World::Sample, size, 1.0, None);
        hand.play("open NVDA; pays NVDA 5 3; rest");
        assert!(!hand.has("PER") && !hand.has("기업 지표"));
        assert!(hand.has("주기 분기마다") && hand.has("분배율 추이"));
        // 1.2345, 1.2245, 1.2145 and 1.2045.
        assert!(hand.has("주당 분배금 $4.88"), "{:?}", hand.texts());
        let yields = hand.texts().iter().any(|text| text == "2.83%");
        assert!(yields, "{:?}", hand.texts());
        assert_eq!(hand.places("이 종목의 뉴스").len(), 1);
        // A young one has no year yet, and one that pays nothing says so.
        hand.play("pays NVDA 0 1; rest");
        assert!(!hand.has("분배율 추이") && hand.has("1년 치 기록이 쌓이면"));
        // Without the key it goes back to the reason.
        hand.play("fund NVDA; rest");
        assert!(hand.has("기업 지표") && !hand.has("주기"));
    }
}

/// What bonds bring follows the rates, so it is told how it has changed, and never that this is
/// good or bad.
#[test]
fn a_fund_tells_its_years() {
    let mut hand = Hand::with(World::Sample, [1360.0, 1600.0], 1.0, None);
    hand.play("open NVDA; pays NVDA 6 1; rest");
    let years = hand.said("연도별 주당 분배금, ");
    assert!(years.matches('$').count() >= 5, "{years}");
    let rises = hand.said("전해보다 늘어난 해 ");
    assert!(rises.contains("년 중 "), "{rises}");
    assert!(hand.said("3년 연평균 ").ends_with('%'));
    for text in hand.texts() {
        let judges = ["연속", "줄였", "늘렸", "멈췄"];
        assert!(!judges.iter().any(|word| text.contains(word)), "{text}");
    }
    // A year of a fund that pays every month, and then as many as there is room for.
    let rows = |hand: &Hand| {
        let is_day = |text: &String| text.len() == "2026.01.01".len() && text.starts_with("20");
        hand.texts().into_iter().filter(is_day).count()
    };
    assert_eq!(rows(&hand), 12);
    hand.play("click 지난 분배금 모두 보기; rest");
    assert!(rows(&hand) > 20, "{}", rows(&hand));
    hand.play("click 지난 분배금 줄이기; rest");
    assert_eq!(rows(&hand), 12);
    // Nearly nothing at first is no base for a rate.
    let mut paid = world::payouts("monthly", &nvidia());
    if let vs_core::Event::Payouts(Some((_, Ok(payouts)))) = &mut paid {
        let (until, tiny) = (payouts.paid.len() - 36, vs_core::rust_decimal::dec!(0.0001));
        payouts.paid[..until]
            .iter_mut()
            .for_each(|p| p.amount = tiny);
        hand.engine.push(vs_core::Event::Fund(payouts.clone()));
    }
    hand.rest();
    assert!(hand.has("연도별 주당 분배금, ") && !hand.has("5년 연평균"));
}

#[test]
fn a_chart_goes_back_as_far_as_there_are_days() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA");
    let ranges = |hand: &Hand| {
        let words = ["1일", "1개월", "3개월", "6개월", "1년", "3년", "5년"];
        words.map(|word| {
            let names = hand.places(&format!("{word}, "));
            usize::from(!names.is_empty())
        })
    };
    assert_eq!(ranges(&hand), [1, 1, 1, 1, 1, 1, 0]);
    hand.play("click 3년, 종가; rest");
    // So much of it is a line.
    let has_line = |hand: &Hand| {
        let chart = hand.place("NVDA 차트");
        let mut shapes = hand.harness.output().shapes.iter();
        shapes.any(|clipped| match &clipped.shape {
            Shape::Path(path) => {
                let count = path.points.len();
                count > 1000 && chart.contains(path.points[count / 2])
            }
            _ => false,
        })
    };
    assert!(has_line(&hand));
    hand.play("click 6개월, 일봉; rest");
    assert!(!has_line(&hand));
    hand.play("click 3년, 종가; rest");
    // A younger company has less, and the longest time of it is marked.
    hand.engine.push(days(300));
    hand.rest();
    assert_eq!(ranges(&hand), [1, 1, 1, 1, 1, 0, 0]);
    let node = hand.harness.get_by_label("1년, 일봉");
    assert_eq!(
        node.accesskit_node().toggled(),
        Some(eframe::egui::accesskit::Toggled::True)
    );
}

/// The way to the summary of a filing stays while the pointer is anywhere on the row, and above
/// all on that way itself.
#[test]
fn the_way_to_a_summary_stays_under_the_pointer() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA; gone; rest");
    let filings = hand.app().store.filings[&nvidia()].clone();
    let mut looked_at = 0;
    for filing in &filings {
        let name = format!("{} 한국어 요약", filing.title);
        let Some(&button) = hand.places(&name).first() else {
            continue;
        };
        if button.bottom() > hand.harness.ctx.content_rect().bottom() - 90.0 {
            continue;
        }
        looked_at += 1;
        // Beside it on the same row, at its edge, on it, and above it in the row.
        let center = button.center();
        let ways = [
            vec2(-220.0, 0.0),
            vec2(-20.0, 0.0),
            Vec2::ZERO,
            vec2(0.0, -20.0),
        ];
        for way in ways {
            hand.point(center + way);
            hand.rest();
            assert_eq!(hand.count("요약"), 1, "{name} {way:?}");
        }
    }
    assert!(looked_at > 0);
    hand.point(Pos2::new(2.0, 2.0));
    hand.rest();
    assert_eq!(hand.count("요약"), 0);
}

/// What is named is the extreme of what can be seen, whatever that is.
#[test]
fn the_chart_names_its_highest_and_its_lowest_price() {
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA; gone; rest");
    let days = sample::candles(&nvidia(), Interval::Day);
    for (range, count) in [("1개월", 21), ("3개월", 63), ("6개월", 126)] {
        hand.click(range);
        hand.play("gone; rest");
        let seen = &days[days.len() - count..];
        let high = seen.iter().map(|day| day.high).max().unwrap();
        let low = seen.iter().map(|day| day.low).min().unwrap();
        let chart = hand.place("NVDA 차트").expand(1.0);
        for (name, price) in [("최고", high), ("최저", low)] {
            let words = hand.words();
            let in_chart = |text: &str| {
                let mut all = words.iter().filter(|(_, at)| chart.contains(*at));
                all.any(|(word, _)| word == text)
            };
            let price = crate::format::price(vs_core::Currency::Usd, price);
            assert!(in_chart(name) && in_chart(&price), "{range} {name} {price}");
        }
    }
}
