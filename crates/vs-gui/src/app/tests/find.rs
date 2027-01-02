//! Finding stocks by conditions: whatever is chosen, pulled, typed or said leads to the same
//! conditions, and what the screen shows is what meets them.

use eframe::egui::accesskit::Toggled;
use eframe::egui::{pos2, vec2};
use vs_core::chrono::Datelike;
use vs_core::{AiAnswer, Country, Filter, Metric, Preset, Row, ScreenState, sample};
use vs_core::{AiSettings, Range as Limits};

use super::*;
use crate::format::{self, metric};

/// The field for conditions in words.
const WISH: &str = "찾는 조건을 말로 적기";
const SEND: &str = "AI로 조건 채우기";
const CANCEL: &str = "AI로 조건 채우기 취소";
/// Between the name of a stock and its figures, as screen readers hear it.
const PRICE: &str = ", 현재가 ";

fn finder(world: World, script: &str) -> Hand {
    let mut hand = Hand::new(world);
    hand.play("page 시장; click 종목 찾기; rest");
    hand.play(script);
    hand
}

fn rows() -> Vec<Row> {
    sample::screening().rows.to_vec()
}

fn count_of(filter: &Filter) -> usize {
    filter.find(&rows(), Metric::MarketCap, false).len()
}

/// The names of those that meet it, in this order.
fn names_of(filter: &Filter, (by, is_rising): (Metric, bool)) -> Vec<String> {
    let rows = rows();
    let found = filter.choose(&rows, by, is_rising).into_iter();
    found.map(|row| row.name.clone()).collect()
}

/// A ready-made one with something else for one figure.
fn with(preset: Preset, metric: Metric, limits: Limits) -> Filter {
    let mut filter = preset.filter();
    filter.set(metric, limits);
    filter
}

impl Hand {
    /// How many there are, as the big number says.
    fn total(&self) -> usize {
        let nodes = self.harness.query_all_by(|n| n.role() == Role::Label);
        let numbers = nodes.filter_map(|node| {
            let name = name_of(&node.accesskit_node())?;
            name.strip_suffix("개")?.replace(',', "").parse().ok()
        });
        let numbers: Vec<usize> = numbers.collect();
        assert_eq!(numbers.len(), 1, "{numbers:?}");
        numbers[0]
    }

    /// What is heard at each row of the list, from the top to the bottom, with its place.
    fn found_rows(&self) -> Vec<(String, Rect)> {
        let nodes = self.harness.query_all_by(|n| n.role() == Role::Button);
        let rows = nodes.filter_map(|node| {
            let name = name_of(&node.accesskit_node())?;
            name.contains(PRICE).then(|| (name, node.rect()))
        });
        let mut rows: Vec<(String, Rect)> = rows.collect();
        rows.sort_by(|(_, a), (_, b)| a.top().total_cmp(&b.top()));
        rows
    }

    fn stocks(&self) -> Vec<String> {
        let rows = self.found_rows().into_iter();
        rows.map(|(name, _)| name.split(PRICE).next().unwrap().into())
            .collect()
    }

    /// Whether these are in the list, in this order. Of a long one only the first ones are.
    fn lists(&self, wanted: &[String]) {
        let stocks = self.stocks();
        assert!(stocks.len() >= wanted.len().min(10), "{stocks:?}");
        assert_eq!(stocks, wanted[..stocks.len()]);
    }

    /// What is heard at the button with the limits of a figure.
    fn limits(&self, metric: Metric) -> String {
        let start = format!("{} 숫자로 적기, ", metric.name());
        let mut names = self.names().into_iter();
        let name = names.find_map(|name| name.strip_prefix(&start).map(Into::into));
        name.unwrap_or_else(|| panic!("{metric:?} is no condition"))
    }

    fn is_condition(&self, name: &str) -> bool {
        self.has(&format!("{name} 조건 빼기"))
    }

    /// What somebody has asked the assistant for.
    fn wishes(&self) -> Vec<String> {
        let sent = self.sent().into_iter();
        sent.filter_map(|command| match command {
            Command::AskAi(_, AiTask::Screen(wish)) => Some(wish),
            _ => None,
        })
        .collect()
    }

    /// It answers that, or says why it can't.
    fn answer(&mut self, wish: &str, state: AiState) {
        let task = AiTask::Screen(wish.into());
        let sent = self.sent().into_iter().rev();
        let id = sent
            .filter_map(|command| match command {
                Command::AskAi(id, other) if other == task => Some(id),
                _ => None,
            })
            .next();
        self.engine.push(vs_core::Event::Ai(AiJob {
            id: id.expect("somebody who has asked for it"),
            task,
            asked: crate::now(),
            state,
        }));
        self.rest();
    }

    /// As if so many seconds had passed, in which nothing has happened.
    pub(super) fn wait(&mut self, seconds: f64) {
        let now = self.harness.ctx.input(|i| i.time);
        self.harness.input_mut().time = Some(now + seconds);
        self.harness.step();
        self.harness.input_mut().time = None;
        self.rest();
    }

    /// How often the figures were asked for.
    fn loads(&self) -> usize {
        let sent = self.sent().into_iter();
        sent.filter(|command| *command == Command::LoadScreening)
            .count()
    }

    fn back(&mut self) {
        self.key(Modifiers::ALT, Key::ArrowLeft);
        self.rest();
    }
}

fn done(filter: Option<Filter>, summary: &str) -> AiState {
    AiState::Done(Box::new(AiAnswer {
        filter,
        summary: summary.into(),
        ..sample::ai_answer(&AiTask::Briefing)
    }))
}

#[test]
fn a_ready_made_choice_fills_in_conditions() {
    let mut hand = finder(World::Sample, "");
    assert_eq!(hand.total(), rows().len());
    hand.lists(&names_of(&Filter::default(), (Metric::MarketCap, false)));
    for preset in Preset::ALL {
        hand.click(preset.name());
        // At once. Only what is painted comes to its place later.
        hand.steps(1);
        let filter = preset.filter();
        assert_eq!(hand.total(), count_of(&filter), "{preset:?}");
        hand.lists(&names_of(&filter, preset.order()));
        for (metric, limits) in &filter.ranges {
            assert_eq!(hand.limits(*metric), metric::range(*metric, *limits));
        }
        assert_eq!(hand.is_condition("흑자 전환"), filter.is_turned);
        assert!(hand.marked().contains(&preset.name().into()), "{preset:?}");
        assert!(hand.sees(preset.about()), "{preset:?}");
        hand.rest();
    }
}

/// Also while the finger is still on it, and with what stands at the end of the slider.
#[test]
fn the_number_follows_the_slider() {
    let mut hand = finder(World::Sample, "click 싸고 잘 버는 회사; rest");
    let knob = |hand: &Hand| hand.place("PER 최대");
    let from = knob(&hand).center();
    hand.point(from);
    hand.button(from, true);
    let mut seen = vec![hand.total()];
    for x in (0..22).map(|i| from.x - 4.0 * i as f32) {
        hand.point(pos2(x, from.y));
        hand.steps(1);
        let limit = hand.limits(Metric::Per);
        let stops = Metric::Per.stops().iter();
        let mut limits = stops.map(|stop| Limits::up_to(*stop));
        let limits = limits.find(|limits| metric::range(Metric::Per, *limits) == limit);
        let limits = limits.expect("a stop");
        let filter = with(Preset::Cheap, Metric::Per, limits);
        assert_eq!(hand.total(), count_of(&filter), "{limit}");
        seen.push(hand.total());
        // The knob stays where the finger is, at the stop that is nearest to it.
        let apart = (knob(&hand).center().x - x).abs();
        assert!(apart < 16.0, "{apart} at {limit}");
    }
    seen.dedup();
    assert!(
        seen.len() > 3 && seen.is_sorted_by(|a, b| a > b),
        "{seen:?}"
    );
    // At the end there is no limit any more, and the condition waits for another one.
    hand.point(pos2(2000.0, from.y));
    hand.steps(1);
    assert_eq!(hand.limits(Metric::Per), "제한 없음");
    assert!(hand.has("PER 최대 제한 없음"));
    hand.button(pos2(2000.0, from.y), false);
    hand.rest();
    let filter = with(Preset::Cheap, Metric::Per, Limits::default());
    assert_eq!(hand.total(), count_of(&filter));
    assert!(hand.is_condition("PER"));
}

/// A press beside a knob brings the nearest one there.
#[test]
fn a_press_on_the_line_moves_the_nearest_end() {
    let mut hand = finder(World::Sample, "click ROE 조건; rest");
    let (least, most) = (hand.place("ROE 최소"), hand.place("ROE 최대"));
    let way = most.center() - least.center();
    hand.click_at(least.center() + 0.3 * way);
    hand.rest();
    let limits = hand.limits(Metric::Roe);
    assert!(limits.ends_with("이상"), "{limits}");
    hand.click_at(least.center() + 0.8 * way);
    hand.rest();
    let limits = hand.limits(Metric::Roe);
    assert!(limits.contains('–'), "{limits}");
    // Where it is already, a click changes nothing.
    hand.click("ROE 최소");
    hand.click("ROE 최대");
    assert_eq!(hand.limits(Metric::Roe), limits);
}

#[test]
fn arrow_keys_move_an_end_from_stop_to_stop() {
    let mut hand = finder(World::Sample, "click 싸고 잘 버는 회사; rest");
    hand.focus("PER 최대 12배");
    let stops = Metric::Per.stops();
    let at = stops.iter().position(|stop| *stop == 12.0).unwrap();
    for (key, stop) in [
        (Key::ArrowLeft, at - 1),
        (Key::ArrowLeft, at - 2),
        (Key::ArrowRight, at - 1),
        (Key::ArrowRight, at),
        (Key::ArrowRight, at + 1),
    ] {
        hand.key(Modifiers::NONE, key);
        let limit = metric::limit(Metric::Per, stops[stop]);
        assert_eq!(hand.focused(), format!("PER 최대 {limit}"));
        let filter = with(Preset::Cheap, Metric::Per, Limits::up_to(stops[stop]));
        assert_eq!(hand.total(), count_of(&filter), "{limit}");
    }
    for _ in 0..stops.len() {
        hand.key(Modifiers::NONE, Key::ArrowRight);
    }
    assert_eq!(hand.focused(), "PER 최대 제한 없음");
    assert_eq!(hand.limits(Metric::Per), "제한 없음");
}

#[test]
fn an_exact_limit_can_be_typed() {
    let mut hand = finder(World::Sample, "click 싸고 잘 버는 회사; rest");
    hand.click("PER 숫자로 적기");
    hand.rest();
    // Whoever types writes over the number that is there.
    assert_eq!(hand.focused(), "PER 최대");
    hand.write("9.5");
    hand.steps(1);
    let filter = with(Preset::Cheap, Metric::Per, Limits::up_to(9.5));
    assert_eq!(hand.total(), count_of(&filter));
    assert_eq!(hand.limits(Metric::Per), "9.5배 이하");
    hand.key(Modifiers::NONE, Key::Enter);
    hand.rest();
    assert!(!hand.has("PER 최소#3"));
    assert_eq!(hand.focused(), "PER 숫자로 적기, 9.5배 이하");
    // The slider has the same value, although it isn't one of its stops.
    assert!(hand.has("PER 최대 9.5배"));
    // With the keyboard alone, and with another unit than the one that is there.
    hand.focus("시가총액 숫자로 적기");
    hand.key(Modifiers::NONE, Key::Enter);
    hand.rest();
    assert_eq!(hand.focused(), "시가총액 최소");
    hand.write("2.5조");
    hand.key(Modifiers::NONE, Key::Tab);
    hand.steps(2);
    assert_eq!(hand.focused(), "시가총액 최대");
    hand.write("80,000");
    hand.key(Modifiers::NONE, Key::Escape);
    hand.rest();
    assert_eq!(hand.limits(Metric::MarketCap), "2조 5,000억원–8조원");
    let limits = Limits {
        least: Some(2.5e12),
        most: Some(8e12),
    };
    let mut filter = filter;
    filter.set(Metric::MarketCap, limits);
    assert_eq!(hand.total(), count_of(&filter));
}

/// Until somebody is done with both of them, nobody can know which one they will change.
#[test]
fn limits_in_the_wrong_order_change_places() {
    let mut hand = finder(World::Sample, "click 싸고 잘 버는 회사; rest");
    let before = hand.total();
    hand.play("click PER 숫자로 적기; rest; click PER 최소; text 20; rest");
    assert_eq!(hand.total(), before);
    assert_eq!(hand.limits(Metric::Per), "12배 이하");
    // Something else ends it as well.
    hand.play("click 매출 성장률 조건; rest");
    assert_eq!(hand.limits(Metric::Per), "12배–20배");
    let limits = Limits {
        least: Some(12.0),
        most: Some(20.0),
    };
    let filter = with(Preset::Cheap, Metric::Per, limits);
    assert_eq!(hand.total(), count_of(&filter));
}

#[test]
fn conditions_come_and_go_one_by_one() {
    let mut hand = finder(World::Sample, "");
    let all = hand.total();
    hand.play("click PSR 조건; rest");
    // It waits for its limits.
    assert_eq!(hand.limits(Metric::Psr), "제한 없음");
    assert_eq!(hand.total(), all);
    hand.play("click 흑자 전환 조건; rest");
    let mut filter = Filter {
        is_turned: true,
        ..Filter::default()
    };
    assert_eq!(hand.total(), count_of(&filter));
    hand.focus("PSR 최대");
    hand.key(Modifiers::NONE, Key::ArrowLeft);
    let stops = Metric::Psr.stops();
    filter.set(Metric::Psr, Limits::up_to(stops[stops.len() - 2]));
    assert_eq!(hand.total(), count_of(&filter));
    // With its own cross, or with the word that it came from.
    hand.play("click 흑자 전환 조건 빼기; rest");
    filter.is_turned = false;
    assert_eq!(hand.total(), count_of(&filter));
    assert!(hand.is_condition("PSR") && !hand.is_condition("흑자 전환"));
    hand.play("click PSR 조건; rest");
    assert!(!hand.is_condition("PSR"));
    assert_eq!(hand.total(), all);
}

/// Nothing that somebody has put together is lost by looking at something else.
#[test]
fn own_conditions_can_be_brought_back() {
    let mut hand = finder(World::Sample, "");
    assert!(!hand.has("모두 지우기") && !hand.has("이전 조건으로"));
    hand.play("click 싸고 잘 버는 회사; rest");
    // Those that are there anyway needn't be kept.
    hand.play("click 빠르게 크는 회사; rest");
    assert!(!hand.has("이전 조건으로"));
    hand.focus("매출 성장률 최소");
    hand.key(Modifiers::NONE, Key::ArrowRight);
    hand.rest();
    assert!(hand.sees("내 조건"));
    let (own, limits) = (hand.total(), hand.limits(Metric::RevenueGrowth));
    for other in ["빚 적은 배당주", "모두 지우기"] {
        hand.click(other);
        hand.rest();
        assert_ne!(hand.total(), own, "{other}");
        hand.play("click 이전 조건으로; rest");
        assert_eq!(hand.total(), own, "{other}");
        assert_eq!(hand.limits(Metric::RevenueGrowth), limits);
        assert!(!hand.has("이전 조건으로"), "{other}");
    }
    hand.play("click 모두 지우기; rest");
    assert_eq!(hand.total(), rows().len());
    assert!(!hand.has("모두 지우기"));
}

#[test]
fn a_country_is_a_condition_as_well() {
    let mut hand = finder(World::Sample, "");
    for (name, country) in [
        ("미국 종목만", Some(Country::Us)),
        ("국내 종목만", Some(Country::Kr)),
        ("모든 나라", None),
    ] {
        hand.click(name);
        hand.rest();
        let filter = Filter {
            country,
            ..Filter::default()
        };
        assert_eq!(hand.total(), count_of(&filter), "{name}");
        hand.lists(&names_of(&filter, (Metric::MarketCap, false)));
    }
}

/// None of them could ever meet such a condition, which nobody can know who isn't told.
#[test]
fn what_korean_companies_dont_tell_is_said() {
    const NOTE: &str = "미국 기업에만 있는 자료라";
    let foreign = Metric::ALL.into_iter().filter(|m| !m.is_korean());
    for metric in foreign {
        let mut hand = finder(World::Sample, "");
        hand.click(&format!("{} 조건", metric.name()));
        hand.rest();
        assert!(hand.sees(NOTE), "{metric:?}");
        hand.play("click 미국 종목만; rest");
        assert!(!hand.sees(NOTE), "{metric:?}");
    }
    let mut hand = finder(World::Sample, "click 현금을 잘 버는 회사; rest");
    let american = hand.total();
    assert_eq!(american, count_of(&Preset::CashRich.filter()));
    hand.play("click 국내 종목만; rest");
    assert_eq!(hand.total(), 0);
    assert!(hand.sees("FCF 수익률은 국내 기업에는 없는 자료라 맞는 종목이 없습니다."));
    hand.play("click 미국 종목 보기; rest");
    assert_eq!(hand.total(), american);
}

#[test]
fn where_nothing_is_found_there_is_a_way_out() {
    let mut hand = finder(World::Sample, "click 싸고 잘 버는 회사; rest");
    hand.play("click PER 숫자로 적기; rest; text 0.01; key Enter; rest");
    assert_eq!(hand.total(), 0);
    assert!(hand.stocks().is_empty());
    let filter = with(Preset::Cheap, Metric::Per, Limits::default());
    let others = format::number(count_of(&filter).into(), 0);
    let text = format!("모든 조건에 맞는 종목이 없습니다. PER 조건을 빼면 {others}개가 맞습니다.");
    assert!(hand.sees(&text), "{:?}", hand.texts());
    hand.play("click PER 조건 빼고 보기; rest");
    assert_eq!(hand.total(), count_of(&filter));
    assert!(!hand.is_condition("PER") && hand.is_condition("PBR"));
    // It may be that no single one of them is to blame.
    hand.play("click PBR 숫자로 적기; rest; text 0.0001; key Enter; rest");
    hand.play("click ROE 숫자로 적기; rest; text 99999; key Enter; rest");
    assert_eq!(hand.total(), 0);
    hand.play("click 조건 모두 지우기; rest");
    assert_eq!(hand.total(), rows().len());
}

#[test]
fn a_head_sorts_and_another_click_turns_it_around() {
    let mut hand = finder(World::Sample, "click 미국 종목만; rest");
    let filter = Filter {
        country: Some(Country::Us),
        ..Filter::default()
    };
    // What is better low begins with the lowest.
    for (name, order) in [
        ("PER 낮은 순", (Metric::Per, true)),
        ("PER 낮은 순", (Metric::Per, false)),
        ("ROE 높은 순", (Metric::Roe, false)),
        ("시가총액 큰 순", (Metric::MarketCap, false)),
        ("시가총액 큰 순", (Metric::MarketCap, true)),
    ] {
        hand.click(name);
        hand.steps(1);
        hand.lists(&names_of(&filter, order));
        let (metric, _) = order;
        let marked = hand.marked();
        let is_marked = |name: &String| name.starts_with(metric.name()) && name.ends_with('순');
        assert_eq!(marked.iter().filter(|name| is_marked(name)).count(), 1);
        hand.rest();
    }
}

/// Whoever looks for something wants to see it, in the least window as well.
#[test]
fn every_figure_of_a_ready_made_choice_is_in_the_table() {
    for preset in Preset::ALL {
        let mut hand = finder(World::Sample, "");
        hand.click(preset.name());
        hand.rest();
        let (row, _) = hand.found_rows().swap_remove(0);
        for (metric, _) in preset.filter().ranges {
            let figure = format!(", {} ", metric.name());
            assert!(
                row.contains(&figure),
                "{preset:?} without {metric:?}: {row}"
            );
        }
    }
}

/// The code helps to know a stock whose name is cut, and leaves before it would cut one.
#[test]
fn a_whole_name_is_worth_more_than_the_code() {
    // With room for both, for the name alone, and for neither of them.
    for (name, has_code, explains) in [
        ("예시전자", true, false),
        ("예시인터내셔널홀딩스지주", false, true),
        (
            "예시인터내셔널홀딩스지주의 이름이 아주 긴 자회사",
            true,
            true,
        ),
    ] {
        let mut hand = finder(World::Sample, "");
        let all = sample::screening();
        let mut rows = all.rows.to_vec();
        let of = |row: &Row| row.values.get(Metric::MarketCap).unwrap_or_default();
        let first = rows
            .iter_mut()
            .max_by(|a, b| of(a).total_cmp(&of(b)))
            .unwrap();
        (first.name, first.symbol) = (name.into(), Symbol::new("900999"));
        hand.engine
            .push(vs_core::Event::Screening(vs_core::Screening {
                rows: rows.into(),
                ..all
            }));
        hand.rest();
        assert_eq!(hand.stocks()[0], name);
        let mut words = hand.words().into_iter();
        assert_eq!(words.any(|(text, _)| text == "900999"), has_code, "{name}");
        // What is missing is told at the row.
        hand.hover_row(name);
        hand.steps(SECOND);
        let both = format!("{name} 900999");
        assert_eq!(hand.sees(&both), explains, "{name}");
    }
}

/// The figures of the conditions come first, and they may need all the room there is.
#[test]
fn the_figure_that_decides_the_order_stays_in_the_table() {
    // High enough for all conditions at once, and as narrow as a window can be.
    let mut hand = Hand::with(World::Sample, [crate::LEAST[0], 1400.0], 1.0, None);
    hand.play("page 시장; click 종목 찾기; rest; click PBR 낮은 순; rest");
    let conditions = ["PSR", "영업이익률", "순이익 성장률", "부채비율", "유동비율"];
    for name in conditions {
        hand.click(&format!("{name} 조건"));
        hand.rest();
    }
    let heads = |hand: &Hand| {
        let nodes = hand.harness.query_all_by(|n| n.role() == Role::RadioButton);
        let names = nodes.filter_map(|node| name_of(&node.accesskit_node()));
        names
            .filter(|name| name.ends_with(" 순"))
            .collect::<Vec<_>>()
    };
    let before = heads(&hand);
    assert!(before.len() < conditions.len() + 2, "{before:?}");
    assert_eq!(before.last().unwrap(), "PBR 낮은 순");
    assert!(before.contains(&"PSR 낮은 순".into()), "{before:?}");
    assert!(
        hand.found_rows()
            .iter()
            .all(|(name, _)| name.contains(", PBR "))
    );
    // What a stock has to meet and has no room in the table is told at its row.
    hand.click("시가총액 큰 순");
    hand.rest();
    assert!(!heads(&hand).contains(&"PBR 낮은 순".into()));
    hand.focus("유동비율 최소");
    hand.key(Modifiers::NONE, Key::ArrowRight);
    hand.rest();
    let name = hand.stocks().swap_remove(0);
    let row = rows().into_iter().find(|row| row.name == name).unwrap();
    let ratio = metric::value(Metric::CurrentRatio, row.values.get(Metric::CurrentRatio));
    assert!(!hand.sees(&ratio), "{ratio}");
    hand.hover_row(&name);
    hand.steps(SECOND);
    assert!(hand.sees(&ratio), "{ratio}");
}

/// A figure that isn't known is neither 0 nor the smallest.
#[test]
fn what_isnt_known_is_said_and_comes_last() {
    let rows = rows();
    let unknown = |row: &Row| row.values.get(Metric::Per).is_none();
    assert!(rows.iter().any(unknown));
    for script in [
        "click PER 낮은 순",
        "click PER 낮은 순; rest; click PER 낮은 순",
    ] {
        let mut hand = finder(World::Sample, script);
        hand.rest();
        assert!(
            hand.found_rows()
                .iter()
                .all(|(name, _)| !name.contains("PER 알 수 없음"))
        );
        let (first, _) = hand.found_rows().swap_remove(0);
        hand.focus(&first);
        hand.key(Modifiers::NONE, Key::End);
        hand.rest();
        let (last, place) = hand.found_rows().pop().unwrap();
        assert_eq!(hand.focused(), last);
        assert!(last.contains("PER 알 수 없음"), "{last}");
        let mut words = hand.words().into_iter();
        let is_dash = |(text, at): (String, Pos2)| text == format::UNKNOWN && place.contains(at);
        assert!(words.any(is_dash), "{last}");
    }
}

/// With everything as it was: the part of the page, the conditions, the order and the place.
#[test]
fn the_way_back_from_a_stock_leads_to_the_same_place() {
    let script = "click 국내 종목만; rest; click PBR 조건; rest; click ROE 높은 순; rest";
    let mut hand = finder(World::Sample, script);
    hand.focus("PBR 최대");
    hand.key(Modifiers::NONE, Key::ArrowLeft);
    hand.play("rest; scroll -9; gone; rest");
    let (before, count) = (hand.words(), hand.total());
    let list = hand.found_rows();
    assert!(
        list[0].0.split(PRICE).next()
            != names_of(&Filter::default(), (Metric::Roe, false))
                .first()
                .map(String::as_str)
    );
    let middle = hand.harness.ctx.content_rect().center();
    let (name, place) = list
        .iter()
        .find(|(_, place)| place.top() > middle.y)
        .unwrap();
    hand.click_at(place.center());
    hand.rest();
    assert_eq!(hand.app().page, Page::Stock);
    let symbol = hand.app().symbol.clone().unwrap();
    let row = rows().into_iter().find(|row| row.symbol == symbol).unwrap();
    assert!(name.starts_with(&row.name), "{name}: {row:?}");
    hand.back();
    assert_eq!(hand.app().page, Page::Market);
    hand.play("gone; rest");
    assert_eq!(hand.total(), count);
    assert_eq!(hand.found_rows(), list);
    assert_eq!(hand.words(), before);
}

/// Both parts of the page are places of their own.
#[test]
fn the_parts_of_the_page_can_be_gone_through() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 시장; click 종목 찾기; rest; click 싸고 잘 버는 회사; rest");
    let count = hand.total();
    hand.back();
    assert_eq!(hand.app().page, Page::Market);
    assert!(hand.marked().contains(&"지표".into()));
    hand.key(Modifiers::ALT, Key::ArrowRight);
    hand.rest();
    assert_eq!(hand.total(), count);
    // Another page and back shows the part that was there last.
    hand.play("click 뉴스; rest; click 시장; rest");
    assert_eq!(hand.total(), count);
    // An indicator from somewhere else is in the other part.
    hand.play("page 홈; enter S&P 500 $652.10; rest");
    assert_eq!(hand.app().page, Page::Market);
    assert!(hand.marked().contains(&"지표".into()));
    hand.back();
    hand.back();
    assert_eq!(hand.total(), count);
}

/// Of thousands only those that can be seen are laid out. Otherwise everything would stutter.
#[test]
fn a_long_list_has_only_the_rows_that_can_be_seen() {
    let mut hand = finder(World::Sample, "figures large");
    assert!(hand.total() > 9_000);
    for lines in [0.0, -40.0, -400.0, 90.0] {
        hand.wheel(lines);
        hand.rest();
        let rows = hand.found_rows();
        assert!((10..30).contains(&rows.len()), "{}", rows.len());
        let window = hand.harness.ctx.content_rect();
        assert!(rows.iter().any(|(_, row)| row.bottom() < window.bottom()));
    }
}

#[test]
fn the_arrow_keys_go_through_the_list() {
    let mut hand = finder(World::Sample, "click 빠르게 크는 회사; rest");
    let names = names_of(&Preset::Growing.filter(), Preset::Growing.order());
    let at = |hand: &Hand| {
        let name = hand.focused();
        let name = name.split(PRICE).next().unwrap().to_owned();
        let at = names.iter().position(|other| *other == name);
        at.unwrap_or_else(|| panic!("{name} has the focus"))
    };
    let (first, _) = hand.found_rows().swap_remove(0);
    hand.focus(&first);
    for (key, wanted) in [
        (Key::ArrowDown, 1),
        (Key::ArrowDown, 2),
        (Key::ArrowUp, 1),
        (Key::End, names.len() - 1),
        (Key::ArrowDown, names.len() - 1),
        (Key::Home, 0),
        (Key::ArrowUp, 0),
    ] {
        hand.key(Modifiers::NONE, key);
        hand.rest();
        assert_eq!(at(&hand), wanted, "{key:?}");
        // It can be seen, between the heads and the bar.
        let place = hand.place(&hand.focused());
        assert!(place.top() > 220.0 && place.bottom() < 610.0, "{place:?}");
    }
    hand.key(Modifiers::NONE, Key::PageDown);
    hand.rest();
    let page = at(&hand);
    assert!((4..12).contains(&page), "{page}");
    // Tab leaves the list, and comes back to the same stock. Its star is on the way, also
    // where it can't be seen before.
    let star = format!("{} 관심 등록", names[page]);
    hand.key(Modifiers::NONE, Key::Tab);
    hand.steps(2);
    assert_eq!(hand.focused(), star);
    hand.key(Modifiers::NONE, Key::Tab);
    hand.steps(2);
    assert!(!hand.focused().contains(&names[page]));
    hand.harness.input_mut().modifiers = Modifiers::SHIFT;
    hand.key(Modifiers::SHIFT, Key::Tab);
    hand.steps(2);
    assert_eq!(hand.focused(), star);
    hand.key(Modifiers::SHIFT, Key::Tab);
    hand.harness.input_mut().modifiers = Modifiers::NONE;
    hand.steps(2);
    assert_eq!(at(&hand), page);
    hand.key(Modifiers::NONE, Key::Enter);
    hand.rest();
    assert_eq!(hand.app().page, Page::Stock);
}

#[test]
fn a_star_puts_a_stock_on_the_list_of_the_user() {
    let mut hand = finder(World::Sample, "gone; rest");
    let stars = |hand: &Hand| {
        let names = hand.names().into_iter();
        names
            .filter(|name| name.contains(" 관심 "))
            .collect::<Vec<_>>()
    };
    // Those that are on it have one.
    let watched = hand.app().store.watched.clone();
    let before = stars(&hand);
    assert!(!before.is_empty());
    assert!(
        before.iter().all(|name| name.ends_with("해제")),
        "{before:?}"
    );
    let rows = rows();
    let mut all = rows.iter().filter(|row| !watched.contains(&row.symbol));
    let row = all.find(|row| row.name == "마이크로소프트").unwrap();
    hand.hover_row(&row.name);
    hand.engine.forget();
    hand.click(&format!("{} 관심 등록", row.name));
    assert!(
        hand.sent()
            .contains(&Command::Watch(row.symbol.clone(), true))
    );
    assert_eq!(hand.app().page, Page::Market);
    hand.play("gone; rest");
    assert_eq!(stars(&hand).len(), before.len() + 1);
    hand.engine.forget();
    hand.click(&format!("{} 관심 해제", row.name));
    assert!(
        hand.sent()
            .contains(&Command::Watch(row.symbol.clone(), false))
    );
}

impl Hand {
    fn hover_row(&mut self, name: &str) {
        let at = self.place(&format!("{name}{PRICE}")).center();
        self.point(at);
        self.rest();
    }
}

#[test]
fn a_wish_becomes_conditions_that_can_be_changed() {
    const TEXT: &str = "PER 15 아래인데 매출이 20% 넘게 크는 회사";
    let mut hand = finder(World::Sample, "think");
    // With Enter and with the button.
    for is_clicked in [false, true] {
        hand.play("click 빚 적은 배당주; rest");
        hand.engine.forget();
        hand.focus(WISH);
        hand.write(TEXT);
        match is_clicked {
            true => hand.click(SEND),
            false => hand.key(Modifiers::NONE, Key::Enter),
        }
        assert_eq!(hand.wishes(), [TEXT]);
        hand.rest();
        // Until then everything stays as it is, and can be used.
        assert!(hand.has(CANCEL));
        assert_eq!(hand.total(), count_of(&Preset::Payer.filter()));
        let mut filter = Filter::default();
        filter.set(Metric::Per, Limits::up_to(15.0));
        filter.set(Metric::RevenueGrowth, Limits::from(0.2));
        let summary = "순이익 전망은 없는 자료라 넣지 않았습니다.";
        hand.answer(TEXT, done(Some(filter.clone()), summary));
        assert!(!hand.has(CANCEL));
        assert_eq!(hand.total(), count_of(&filter));
        assert_eq!(hand.limits(Metric::Per), "15배 이하");
        assert_eq!(hand.limits(Metric::RevenueGrowth), "20% 이상");
        hand.lists(&names_of(&filter, (Metric::Per, true)));
        // Who it was, and what couldn't be one of them.
        assert!(hand.sees("AI(Claude Sonnet 5.6)가 조건으로 옮겼습니다."));
        assert!(hand.sees(summary));
        hand.focus("PER 최대 15배");
        hand.key(Modifiers::NONE, Key::ArrowRight);
        hand.rest();
        assert_ne!(hand.limits(Metric::Per), "15배 이하");
        // What the user has changed isn't changed back.
        assert_ne!(hand.total(), count_of(&filter));
        hand.focus(WISH);
        hand.key(Modifiers::COMMAND, Key::A);
    }
    assert!(
        !hand
            .sent()
            .iter()
            .any(|c| matches!(c, Command::CreateRule(_)))
    );
}

#[test]
fn a_wish_without_an_answer_changes_nothing() {
    const TEXT: &str = "좋은 회사";
    let unusable = "조건으로 바꿀 수 있는 내용을 찾지 못했습니다.";
    for (state, why) in [
        (AiState::Failed(world::REFUSED.into()), world::REFUSED.get()),
        (done(None, ""), unusable),
        (done(Some(Filter::default()), ""), unusable),
        (
            done(None, "무엇이 좋은지는 숫자로 정할 수 없습니다."),
            "무엇이 좋은지는 숫자로 정할 수 없습니다.",
        ),
    ] {
        let mut hand = finder(World::Sample, "think; click 빚 적은 배당주; rest");
        let count = hand.total();
        hand.focus(WISH);
        hand.write(TEXT);
        hand.key(Modifiers::NONE, Key::Enter);
        hand.rest();
        hand.answer(TEXT, state);
        assert_eq!(hand.total(), count);
        // It is told in lines, so only its start can be looked for.
        let start: String = why.chars().take(12).collect();
        assert!(hand.sees(&start), "{why}: {:?}", hand.texts());
        // The words are still there to be changed.
        assert!(hand.sees(TEXT));
        assert!(hand.has(SEND));
    }
}

#[test]
fn a_wish_can_be_taken_back() {
    let mut hand = finder(World::Sample, "think");
    hand.focus(WISH);
    hand.write("빚이 적은 회사");
    hand.key(Modifiers::NONE, Key::Enter);
    hand.rest();
    hand.click(CANCEL);
    hand.rest();
    assert!(matches!(hand.sent().last(), Some(Command::CancelAi(_))));
    assert!(!hand.has(CANCEL));
    // What comes nevertheless is ignored.
    hand.answer("빚이 적은 회사", done(Some(Preset::Payer.filter()), ""));
    assert_eq!(hand.total(), rows().len());
}

/// It comes while the user is somewhere else. A message leads back, where it has become
/// conditions.
#[test]
fn an_answer_waits_for_the_user() {
    const TEXT: &str = "빚이 적은 배당주";
    let mut hand = finder(World::Sample, "think");
    hand.focus(WISH);
    hand.write(TEXT);
    hand.key(Modifiers::NONE, Key::Enter);
    hand.play("rest; page 시장; click 지표; rest");
    let filter = Preset::Payer.filter();
    hand.answer(TEXT, done(Some(filter.clone()), ""));
    hand.play("click 알림: 답변이 준비됐습니다; rest");
    assert_eq!(hand.total(), count_of(&filter));
    assert!(hand.has("빚 적은 배당주"));
}

#[test]
fn without_an_assistant_nothing_offers_one() {
    let mut hand = finder(World::Sample, "");
    assert!(hand.has(WISH));
    let off = AiSettings {
        tool: None,
        ..Default::default()
    };
    hand.engine.push(vs_core::Event::AiSettings(off));
    hand.rest();
    assert!(!hand.has(WISH) && !hand.has(SEND));
    hand.play("click 싸고 잘 버는 회사; rest");
    assert_eq!(hand.total(), count_of(&Preset::Cheap.filter()));
}

/// The engine takes care of how old they may get, so it is asked again and again, but only
/// while somebody looks at them.
#[test]
fn the_figures_are_asked_for_while_somebody_looks() {
    let mut hand = Hand::new(World::Sample);
    for (page, ..) in PAGES {
        hand.app().go(page);
        hand.rest();
    }
    assert_eq!(hand.loads(), 0);
    hand.play("page 시장; click 종목 찾기; rest");
    assert_eq!(hand.loads(), 1);
    // It wakes up for it by itself.
    assert!(
        hand.pause() <= Duration::from_secs(65),
        "{:?}",
        hand.pause()
    );
    hand.wait(30.0);
    assert_eq!(hand.loads(), 1);
    hand.wait(40.0);
    assert_eq!(hand.loads(), 2);
    hand.play("click 지표; rest");
    hand.wait(200.0);
    assert_eq!(hand.loads(), 2);
    hand.play("click 종목 찾기; rest");
    assert_eq!(hand.loads(), 3);
}

/// The broker tells first which stocks there are, and nothing else would answer.
#[test]
fn without_a_connection_nobody_waits_for_the_figures() {
    let mut hand = finder(World::Broken, "");
    assert!(hand.sees("재무 정보를 받지 못했습니다"));
    assert!(!hand.sees("1분쯤 걸립니다."));
    hand.play("click 연결 설정 보기; rest");
    assert_eq!(hand.app().page, Page::Settings);
}

#[test]
fn figures_that_dont_come_can_be_asked_for_again() {
    let mut hand = finder(World::Empty, "figures failed");
    assert!(hand.sees("재무 정보를 받지 못했습니다"));
    assert!(hand.sees("인터넷에 연결할 수 없습니다."));
    let before = hand.loads();
    hand.click("다시 시도");
    hand.steps(2);
    assert_eq!(hand.loads(), before + 1);
    // Something happens, also if the same answer comes at once.
    assert!(hand.sees("다시 받는 중"));
    hand.wait(4.0);
    assert!(hand.has("다시 시도"));
    hand.play("figures live");
    assert_eq!(hand.total(), rows().len());
    // What is there stays if they don't come any more.
    hand.play("figures stale");
    assert_eq!(hand.total(), rows().len());
    assert!(hand.sees("새로 받지 못해 이전 정보를 보여 드립니다."));
    hand.click("다시 시도");
    assert_eq!(hand.loads(), before + 2);
}

/// It takes a minute, so it shows how far it is, and what there is already can be used.
#[test]
fn it_shows_how_far_the_figures_are() {
    let mut hand = finder(World::Empty, "");
    assert!(hand.sees("재무 정보를 기다리는 중"));
    hand.play("figures loading");
    assert!(hand.sees("재무 정보 모으는 중 42%"));
    assert!(hand.stocks().is_empty());
    // The Korean ones come later, and until then nobody knows how many there are.
    hand.play("figures partial");
    assert!(hand.sees("모두 미국 종목 · 재무 정보 모으는 중 42%"));
    assert_eq!(hand.total(), 300);
    hand.play("click 국내 종목만; rest");
    assert!(hand.sees("국내 종목의 재무 정보를 아직 모으고 있습니다."));
    assert!(!hand.sees("0개"));
    hand.play("click 모든 나라 보기; rest");
    hand.play("click 싸고 잘 버는 회사; rest");
    let found = hand.total();
    assert!(found > 0 && found < 300);
    hand.play("figures live");
    assert_eq!(hand.total(), count_of(&Preset::Cheap.filter()));
    assert!(!hand.sees("모으는 중"));
}

#[test]
fn what_is_missing_is_said() {
    let mut hand = finder(World::Live, "figures without Korea");
    assert!(hand.sees("국내 기업의 재무 정보는 OpenDART 키를 등록하면"));
    // It isn't the fault of the conditions, so they stay.
    hand.play("click 싸고 잘 버는 회사; rest");
    let found = hand.total();
    hand.play("click 국내 종목만; rest");
    assert!(hand.sees("국내 종목의 재무 정보는 아직 없습니다."));
    // Nobody knows how many there are.
    assert!(hand.sees(format::UNKNOWN));
    assert!(!hand.sees("0개") && !hand.sees("실적 기준"));
    hand.play("click 모든 나라 보기; rest");
    assert_eq!(hand.total(), found);
    hand.play("figures none");
    assert!(hand.sees("재무 정보가 있는 종목이 없습니다."));
}

/// How old the figures are, and that this is no advice.
#[test]
fn what_it_is_based_on_is_said() {
    let rows = rows();
    let month = rows.iter().filter_map(|row| row.as_of).max().unwrap();
    let hand = finder(World::Sample, "");
    let words = format!("{}년 {}월 실적 기준", month.year(), month.month());
    assert!(hand.sees(&words), "{words}");
    assert!(hand.sees("투자 의견이 아닙니다."));
    assert!(hand.sees("예시"));
}

#[test]
fn the_wheel_turns_the_list_from_everywhere() {
    for size in [crate::LEAST, [2560.0, 680.0]] {
        let mut hand = Hand::with(World::Sample, size, 1.0, None);
        hand.play("page 시장; click 종목 찾기; rest");
        let window = hand.harness.ctx.content_rect();
        // Above the heads, on the list, beside everything, on the bar, and on the conditions
        // as long as those have room.
        let places = [
            pos2(0.5, 300.0),
            pos2(200.0, 60.0),
            pos2(300.0, 400.0),
            pos2(window.center().x, window.bottom() - 30.0),
        ];
        for (at, lines) in places.into_iter().zip([-3.0, 3.0].into_iter().cycle()) {
            let before = hand.stocks();
            hand.point(at);
            hand.wheel(4.0 * lines);
            hand.rest();
            assert_ne!(hand.stocks(), before, "{size:?} from {at:?}");
        }
    }
}

/// Those that don't fit scroll by themselves, and what was found stays where it is.
#[test]
fn many_conditions_scroll_beside_the_list() {
    let mut hand = finder(World::Sample, "click 꾸준히 크는 회사; rest");
    let (list, name) = (hand.found_rows(), hand.place("영업이익률 숫자로 적기"));
    hand.point(vec2(900.0, 400.0).to_pos2());
    hand.wheel(-6.0);
    hand.rest();
    assert_eq!(hand.found_rows(), list);
    assert!(hand.place("영업이익률 숫자로 적기").top() < name.top() - 50.0);
}

/// Something else is found, so it begins at its top again. New figures alone don't move it.
#[test]
fn a_change_begins_at_the_top_of_the_list() {
    let first = |hand: &Hand| {
        let window = hand.harness.ctx.content_rect();
        let top = hand.place("종목#1");
        let rows = hand.found_rows().into_iter();
        let mut rows = rows.filter(|(_, row)| row.center().y > 230.0 && window.contains_rect(*row));
        (rows.next().unwrap().0, top)
    };
    let mut hand = finder(World::Sample, "scroll -20");
    let scrolled = first(&hand);
    hand.play("figures live");
    assert_eq!(first(&hand).0, scrolled.0);
    hand.play("click 흑자 전환 조건; rest");
    let filter = Filter {
        is_turned: true,
        ..Filter::default()
    };
    hand.lists(&names_of(&filter, (Metric::MarketCap, false)));
    let state = hand.app().store.screening.state.clone();
    assert_eq!(state, ScreenState::Ready);
}

/// Everything that is chosen says so, not only to those who see its ground.
#[test]
fn a_figure_that_is_a_condition_is_checked() {
    let hand = finder(World::Sample, "click 싸고 잘 버는 회사; rest");
    let checked = hand.harness.query_all_by(|node| {
        node.role() == Role::CheckBox && node.toggled() == Some(Toggled::True)
    });
    let mut names: Vec<String> = checked
        .filter_map(|node| node.accesskit_node().label())
        .collect();
    names.sort();
    let mut wanted: Vec<String> = Preset::Cheap
        .filter()
        .ranges
        .iter()
        .map(|(metric, _)| format!("{} 조건", metric.name()))
        .collect();
    wanted.sort();
    assert_eq!(names, wanted);
}
