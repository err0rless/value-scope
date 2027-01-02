//! Own money and shares while they are hidden: nothing tells how much there is, and what has to
//! be confirmed can be read nevertheless.

use std::collections::HashMap;

use eframe::egui::RawInput;
use vs_core::chrono::{Datelike, Months};
use vs_core::rust_decimal::dec;
use vs_core::{AiSettings, AiTool, Currency, Decimal, Money, OrderSize, Received};

use super::tour::{TOUR, WAITING, tour};
use super::*;
use crate::app::account::total;
use crate::choices::tests::Folder;
use crate::format;

const HIDE: &str = "자산 숨기기 (Ctrl+H)";
const SHOW: &str = "자산 보기 (Ctrl+H)";

fn hidden() -> Choices {
    Choices {
        hides_money: true,
        ..Choices::default()
    }
}

/// What has come in every month and year, in the last twelve months and from every stock, in won.
fn added_up(received: &[Received]) -> impl Iterator<Item = Decimal> {
    let a_year_ago = crate::now().date_naive() - Months::new(12);
    let mut sums: HashMap<String, Decimal> = HashMap::new();
    for r in received {
        let won = r.net * r.usd_krw.unwrap_or(Decimal::ONE);
        let (year, month) = (r.day.year(), r.day.month());
        let stock = r.symbol.as_ref().map(ToString::to_string);
        let lately = (r.day > a_year_ago).then(|| "lately".to_owned());
        let spans = [Some(format!("{year}")), Some(format!("{year} {month}"))];
        for key in spans.into_iter().chain([stock, lately]).flatten() {
            *sums.entry(key).or_default() += won;
        }
    }
    sums.into_values()
}

/// What a share has got in the last twelve months. `상세` and the income each know it from
/// somewhere else.
fn a_year_of(store: &Store, symbol: &Symbol) -> Option<Decimal> {
    let today = crate::now().date_naive();
    let yearly = store
        .yearly
        .get(symbol)
        .and_then(|found| found.as_ref().ok());
    let paid = store.payouts.as_ref().filter(|(of, _)| of == symbol);
    let paid = paid.and_then(|(_, found)| found.as_ref().ok()?.year(today));
    let paid = paid.map(|paid| paid.iter().map(|p| p.amount).sum());
    yearly.map(|yearly| yearly.per_share).or(paid)
}

/// Everything that tells how much somebody has, as it is written while it may be seen.
fn own_amounts(store: &Store) -> Vec<String> {
    let mut all = Vec::new();
    let both = [&store.account_portfolio, &store.paper_portfolio];
    for portfolio in both.into_iter().flatten() {
        let mut sums = vec![portfolio.value, portfolio.profit, portfolio.day_profit];
        sums.extend([portfolio.cash, total(portfolio)].into_iter().flatten());
        let mut expected = Money::default();
        for holding in &portfolio.holdings {
            for value in [holding.value, holding.profit, holding.day_profit] {
                let mut sum = Money::default();
                match holding.currency {
                    Currency::Krw => sum.krw = value,
                    Currency::Usd => sum.usd = value,
                }
                sums.push(sum);
            }
            all.push(own::shares(holding.quantity));
            all.push(own::price(holding.currency, holding.average_price));
            // What it would bring in a year.
            if let Some(each) = a_year_of(store, &holding.symbol) {
                let mut sum = Money::default();
                let brings = holding.quantity * each;
                match holding.currency {
                    Currency::Krw => sum.krw = brings,
                    Currency::Usd => sum.usd = brings,
                }
                expected.krw += sum.krw;
                expected.usd += sum.usd;
                sums.extend([sum, expected]);
            }
        }
        let rate = portfolio.usd_krw.unwrap_or(Decimal::ONE);
        for Money { krw, usd } in sums {
            // Each part, and everything in one currency.
            for won in [krw, usd * rate, krw + usd * rate] {
                for (currency, value) in [(Currency::Krw, won), (Currency::Usd, won / rate)] {
                    if !value.is_zero() {
                        all.push(own::sum(currency, value.abs()));
                        all.push(own::short_sum(currency, value.abs()));
                    }
                }
            }
        }
    }
    // The large number has its unit next to it.
    let units = all.iter().filter_map(|text| text.strip_suffix('원'));
    let large = units.filter(|number| number.len() > "1,234,567".len());
    all.extend(large.map(Into::into).collect::<Vec<_>>());
    for order in &store.orders {
        all.push(own::order_size(order.size));
        if let Some(price) = order.average_fill {
            all.push(own::shares(order.filled));
            all.push(own::price(order.currency, price));
        }
    }
    for rule in &store.rules {
        all.push(own::shares(rule.draft.quantity));
    }
    if let Some(Ok(received)) = &store.received {
        all.extend(added_up(received).map(|won| own::sum(Currency::Krw, won)));
        for r in received {
            let rate = r.usd_krw.filter(|_| r.currency == Currency::Usd);
            for value in [r.net, r.amount, r.tax]
                .into_iter()
                .filter(|v| !v.is_zero())
            {
                all.push(own::sum(r.currency, value));
                all.extend(rate.map(|rate| own::sum(Currency::Krw, value * rate)));
            }
        }
    }
    // Somebody can have bought at the price of now, which everybody may see like what a share
    // gets in a year. A sum can also be as small as what a share got in a bad one.
    let prices = store.quotes.iter().map(|(symbol, quote)| {
        let currency = symbol.country().currency();
        format::money(currency, quote.price)
    });
    let yearly = store.yearly.iter().filter_map(|(symbol, yearly)| {
        let per_share = yearly.as_ref().ok()?.per_share;
        Some(format::per_share(symbol.country().currency(), per_share))
    });
    let paid = store.payouts.iter().flat_map(|(symbol, payouts)| {
        let years = payouts
            .iter()
            .flat_map(|p| p.years(crate::now().date_naive()));
        years.map(|year| format::per_share(symbol.country().currency(), year.total))
    });
    let known: Vec<String> = prices.chain(yearly).chain(paid).collect();
    all.retain(|text| !known.contains(text));
    all.sort();
    all.dedup();
    all
}

/// Whether that amount is in the text, and not only as a part of a longer number.
fn tells(text: &str, amount: &str) -> bool {
    let is_digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    text.match_indices(amount).any(|(at, _)| {
        let mut before = text[..at].chars().rev();
        let mut after = text[at + amount.len()..].chars();
        let goes_on = |next: Option<char>, then: Option<char>| {
            is_digit(next) || (matches!(next, Some(',' | '.')) && is_digit(then))
        };
        let starts_earlier = goes_on(before.next(), before.next());
        // `$2,767억` is another sum than `$2,767`.
        let is_larger = after.clone().next().is_some_and(|c| "만억조경".contains(c));
        !starts_earlier && !is_larger && !goes_on(after.next(), after.next())
    })
}

/// Those of these texts that tell one of these amounts.
pub(super) fn telling(texts: Vec<String>, amounts: &[String]) -> Vec<String> {
    let tells = |text: &String| amounts.iter().any(|amount| tells(text, amount));
    texts.into_iter().filter(tells).collect()
}

impl Hand {
    /// Everything that screen readers can say.
    pub(super) fn heard(&self) -> Vec<String> {
        let nodes = self.harness.query_all_by(|_| true);
        let texts = nodes.flat_map(|node| {
            let node = node.accesskit_node();
            [node.label(), node.value(), node.description()]
        });
        texts.flatten().collect()
    }

    /// The words on the page, and those on the sheet in front of it.
    pub fn layers(&self) -> [Vec<(String, Pos2)>; 2] {
        let mut layers = [Vec::new(), Vec::new()];
        let window = self.harness.ctx.content_rect();
        let mut is_sheet = false;
        for clipped in &self.harness.output().shapes {
            if let Shape::Rect(rect) = &clipped.shape {
                // What takes the light from everything behind a sheet.
                is_sheet |= rect.rect == window && rect.fill == theme::dim();
            }
            let words = &mut layers[usize::from(is_sheet)];
            find_words(&clipped.shape, clipped.clip_rect, words);
        }
        layers
    }

    /// What is in the fields.
    fn typed(&self) -> Vec<Option<String>> {
        let nodes = self.harness.query_all_by(|n| n.role() == Role::TextInput);
        nodes.map(|node| node.accesskit_node().value()).collect()
    }

    pub(super) fn amounts(&mut self) -> Vec<String> {
        own::in_full(|| own_amounts(&self.app().store))
    }

    /// Hides everything, or shows it again.
    pub(super) fn switch(&mut self) {
        self.play("key ctrl+H; rest");
    }

    /// There is so much more of everything that it takes more digits.
    pub(super) fn enrich(&mut self) {
        const MORE: Decimal = dec!(37);
        // What a stock brings for what was paid for it tells no more than its profit in percent,
        // and may stay. It would be another one at another price.
        let is_of_price = |text: &String| {
            let names = ["산 가격 대비", "산 금액 대비"];
            names.iter().any(|name| text.contains(name))
        };
        let dearer = match self.heard().iter().any(is_of_price) {
            true => Decimal::ONE,
            false => MORE,
        };
        let more = |money: Money| Money {
            krw: money.krw * MORE,
            usd: money.usd * MORE,
        };
        let store = &self.app().store;
        let mut events = Vec::new();
        for portfolio in [&store.account_portfolio, &store.paper_portfolio] {
            let Some(mut portfolio) = portfolio.clone() else {
                continue;
            };
            portfolio.cash = portfolio.cash.map(more);
            portfolio.value = more(portfolio.value);
            portfolio.profit = more(portfolio.profit);
            portfolio.day_profit = more(portfolio.day_profit);
            for holding in &mut portfolio.holdings {
                holding.quantity *= MORE;
                holding.average_price *= dearer;
                holding.value *= MORE;
                holding.profit *= MORE;
                holding.day_profit *= MORE;
            }
            events.push(vs_core::Event::Portfolio(portfolio));
        }
        let mut orders = store.orders.clone();
        for order in &mut orders {
            order.size = match order.size {
                OrderSize::Shares(shares) => OrderSize::Shares(shares * MORE),
                OrderSize::Amount(amount) => OrderSize::Amount(amount * MORE),
            };
            order.filled *= MORE;
            order.average_fill = order.average_fill.map(|price| price * MORE);
        }
        events.push(vs_core::Event::Orders(orders));
        let mut rules = store.rules.clone();
        for rule in &mut rules {
            rule.draft.quantity *= MORE;
        }
        events.push(vs_core::Event::Rules(rules));
        if let Some(Ok(mut received)) = store.received.clone() {
            for r in &mut received {
                r.amount *= MORE;
                r.tax *= MORE;
                r.net *= MORE;
            }
            events.push(vs_core::Event::Received(Ok(received)));
        }
        events.into_iter().for_each(|event| self.engine.push(event));
    }
}

/// What is somewhere else than before, if it is there only once.
fn moved(before: &[(String, Pos2)], after: &[(String, Pos2)]) -> Vec<String> {
    let place = |words: &[(String, Pos2)], text: &str| {
        let mut same = words.iter().filter(|(other, _)| other == text);
        let (_, at) = same.next()?;
        same.next().is_none().then_some(*at)
    };
    let texts = before.iter().map(|(text, _)| text);
    let moved = texts.filter(|text| {
        let places = place(before, text).zip(place(after, text));
        places.is_some_and(|(before, after)| before.distance(after) > 0.01)
    });
    moved.map(|text| format!("{text} moves")).collect()
}

/// A sheet and a message can be read, which is why they are not looked at here.
fn can_be_read(name: &str, hand: &mut Hand) -> bool {
    name == "messages" || hand.app().dialog.is_some()
}

/// The mark of what was found goes away by itself, and nobody may take that for a difference.
fn let_marks_go(name: &str, hand: &mut Hand) {
    if name.ends_with("that was found") {
        hand.play("rest; rest");
    }
}

/// Neither by a number nor by anything else that depends on it, such as the length of a text or
/// the place of a mark: a much larger account looks exactly the same.
#[test]
fn nothing_tells_how_much_there_is() {
    tour(hidden(), crate::LEAST, false, |name, hand, _| {
        // The ring of a ticket follows its seconds a little later than the text does.
        let has_ring = hand.layers()[1]
            .iter()
            .any(|(text, _)| text.contains("초 안에"));
        if WAITING.contains(&name) || has_ring {
            hand.hold_still();
        }
        let_marks_go(name, hand);
        // The cursor in a field blinks nevertheless.
        let ctx = hand.harness.ctx.clone();
        ctx.all_styles_mut(|style| style.visuals.text_cursor.blink = false);
        hand.steps(2);
        let amounts = hand.amounts();
        let [page, sheet] = hand.layers();
        let words = page.iter().map(|(text, _)| text.clone());
        let heard = hand.heard();
        let mut wrong = Vec::new();
        if name != "messages" {
            wrong.extend(telling(words.collect(), &amounts));
        }
        if !can_be_read(name, hand) {
            wrong.extend(telling(heard.clone(), &amounts));
        }
        // Nobody can hear dots.
        wrong.extend(heard.iter().filter(|text| text.contains('•')).cloned());
        let painted = hand.painted();
        hand.enrich();
        hand.rest();
        let (larger, louder) = (hand.painted(), hand.heard());
        // A question counts the seconds. If one has passed, it is no longer the same picture.
        let clock = |heard: &[String]| heard.iter().find(|text| text.ends_with("초째")).cloned();
        // So do a wish, and a ticket until it is over.
        let left = |layers: [&[(String, Pos2)]; 2]| {
            let is_clock = |text: &str| text.ends_with('초') || text.contains("초 안에");
            let mut all = layers.into_iter().flatten();
            let text = all.find(|(text, _)| is_clock(text));
            text.map(|(text, _)| text.clone())
        };
        let [page_now, sheet_now] = hand.layers();
        if clock(&heard) != clock(&louder) || left([&page, &sheet]) != left([&page_now, &sheet_now])
        {
            return wrong;
        }
        wrong.extend(moved(&page, &hand.layers()[0]));
        wrong.extend(louder.into_iter().filter(|text| !heard.contains(text)));
        let differ = |((a, _), (b, _)): (&(Pos2, Color32), &(Pos2, Color32))| a.distance(*b) > 0.01;
        if painted.len() != larger.len() || painted.iter().zip(&larger).any(differ) {
            wrong.push("a larger account looks different".into());
        }
        wrong
    });
}

/// Otherwise the test above would find nothing because it doesn't know what to look for.
#[test]
fn what_is_hidden_is_there_before_and_afterwards() {
    for world in [World::Sample, World::Live] {
        for (script, least) in [
            ("page 계좌", 20),
            ("income", 20),
            ("income; enter 받은 내역 모두 보기; rest", 20),
            ("detail KO; focus 1년 배당 ; rest", 2),
            ("open AAPL", 3),
            ("page 매매", 8),
            ("trade AAPL", 8),
        ] {
            let mut hand = Hand::new(world);
            hand.play(script);
            let amounts = hand.amounts();
            let seen = telling(hand.texts(), &amounts);
            let heard = telling(hand.heard(), &amounts);
            assert!(seen.len() >= least, "{world:?}, {script}: {seen:?}");
            assert!(heard.len() >= 2, "{world:?}, {script}: {heard:?}");
            hand.switch();
            assert_eq!(telling(hand.texts(), &amounts), [""; 0]);
            assert_eq!(telling(hand.heard(), &amounts), [""; 0]);
            hand.switch();
            assert_eq!(telling(hand.texts(), &amounts), seen);
            assert_eq!(telling(hand.heard(), &amounts), heard);
        }
    }
}

/// Everything else stays where it is, a sheet stays as it is, and in the end it is the picture
/// from before.
#[test]
fn nothing_jumps_when_it_is_switched() {
    tour(Choices::default(), crate::LEAST, false, |name, hand, _| {
        if WAITING.contains(&name) {
            hand.hold_still();
        }
        let_marks_go(name, hand);
        // Time goes on meanwhile, for a ticket and for the assistant.
        let is_clock =
            |(text, _): &(String, Pos2)| text.contains("초 안에") || text.ends_with('초');
        let (picture, [page, mut sheet]) = (hand.painted(), hand.layers());
        let has_clock = page.iter().chain(&sheet).any(is_clock);
        hand.switch();
        let [hidden, mut in_full] = hand.layers();
        sheet.retain(|word| !is_clock(word));
        in_full.retain(|word| !is_clock(word));
        let mut wrong = moved(&page, &hidden);
        // They follow the amount in front of them. If they stayed, everybody could see how long
        // that is.
        let follows = |text: &String| {
            let text = text.strip_suffix(" moves").unwrap_or(text);
            let is_year = text
                .strip_suffix('년')
                .is_some_and(|y| y.parse::<u16>().is_ok());
            ["총 수익", "지난해 같은 기간"].contains(&text) || (is_year && name.contains("income"))
        };
        wrong.retain(|text| !follows(text));
        // What is at the pointer is as wide as what it says.
        wrong.retain(|_| name != "a day of the assets");
        if hand.app().dialog.is_some() && sheet != in_full {
            wrong.push("the sheet is another one".into());
        }
        hand.switch();
        if !has_clock && hand.painted() != picture {
            wrong.push("the picture is another one".into());
        }
        wrong
    });
}

/// The same with everything that the graphics card does.
#[test]
fn the_pixels_come_back_as_well() {
    let size = crate::LEAST.map(|n| n as u32);
    for appearance in [Appearance::Light, Appearance::Dark] {
        let Some(screen) = Screen::new(size) else {
            return;
        };
        let mut hand = Hand::with(World::Live, crate::LEAST, 1.0, Some(&screen));
        hand.arrange(in_look(appearance));
        hand.play("page 계좌; gone; rest");
        let draw = |hand: &Hand| screen.draw(&hand.harness.ctx, hand.harness.output());
        let before = draw(&hand);
        hand.switch();
        assert!(draw(&hand) != before);
        hand.switch();
        assert!(draw(&hand) == before, "{appearance:?}");
    }
}

#[test]
fn what_has_to_be_confirmed_can_be_read() {
    for name in [
        "a ticket",
        "a ticket to sell",
        "a ticket for real money",
        "a ticket that is blocked",
        "a ticket that is over",
        "a rule to confirm",
        "a rule that goes on",
    ] {
        let stop = TOUR.iter().find(|(other, ..)| *other == name);
        let (_, world, script) = stop.expect("a stop of the tour");
        let mut hand = Hand::new(*world);
        hand.arrange(hidden());
        hand.play(script);
        let [_, sheet] = hand.layers();
        let text: Vec<String> = sheet.into_iter().map(|(text, _)| text).collect();
        let text = text.join(" ");
        assert!(own::has_amounts(&text), "{name}: {text}");
        assert!(!text.contains(own::MASK), "{name}: {text}");
    }
}

/// Before it is a ticket, too.
#[test]
fn what_is_being_ordered_can_be_read() {
    let mut hand = Hand::new(World::Sample);
    hand.arrange(hidden());
    hand.play("trade AAPL; click 매도; rest");
    hand.click("보유 수량의 50%");
    hand.rest();
    assert!(
        hand.typed().contains(&Some("6".into())),
        "{:?}",
        hand.typed()
    );
    let texts = hand.texts();
    assert!(texts.iter().any(|text| text.starts_with("$1,388.52")));
    // But not what there is of it.
    let amounts = hand.amounts();
    assert_eq!(telling(texts, &amounts), [""; 0]);
    let words = hand.words();
    let (_, held) = words.iter().find(|(text, _)| text == "보유").unwrap();
    let mut beside = words.iter().filter(|(_, at)| at.y == held.y);
    assert!(beside.any(|(text, _)| text == own::MASK));
    hand.play("open AAPL");
    assert!(hand.has("내 보유 숨김"));
}

#[test]
fn messages_can_be_read() {
    let mut hand = Hand::new(World::Sample);
    hand.arrange(hidden());
    hand.play("say 주문했습니다/엔비디아 12주 매수; say !주문하지 못했습니다/3,250,000원이 필요합니다.; rest");
    for text in ["엔비디아 12주 매수", "3,250,000원이 필요합니다."] {
        assert!(hand.texts().iter().any(|other| other == text), "{text}");
        assert!(hand.has(text));
    }
}

#[test]
fn a_click_on_the_eye_hides_everything_at_once() {
    let folder = Folder::new("eye");
    for world in [World::Sample, World::Live] {
        let mut hand = Hand::new(world);
        hand.app().dir = Some(folder.0.clone());
        hand.play("page 계좌");
        let amounts = hand.amounts();
        hand.click(HIDE);
        hand.steps(1);
        assert_eq!(telling(hand.texts(), &amounts), [""; 0]);
        assert_eq!(telling(hand.heard(), &amounts), [""; 0]);
        assert!(Choices::read(&folder.0).hides_money);
        // There is no question about it, and the same button brings everything back.
        assert!(!hand.app().is_covered());
        assert!(!hand.has(HIDE));
        hand.click(SHOW);
        hand.steps(1);
        assert!(!telling(hand.texts(), &amounts).is_empty());
        assert!(!Choices::read(&folder.0).hides_money);
        assert!(hand.has(HIDE) && !hand.has(SHOW));
    }
}

/// In a field it would delete a letter otherwise.
#[test]
fn the_keys_work_everywhere_and_change_nothing_else() {
    let folder = Folder::new("keys");
    let mut hand = Hand::new(World::Sample);
    hand.app().dir = Some(folder.0.clone());
    let mut is_hidden = false;
    for script in [
        "page 홈",
        "page 계좌",
        "open AAPL",
        "trade AAPL; click 수량; text 3",
        "page 매매",
        "page 시장",
        "page 뉴스",
        "page 설정",
        "focus 토스증권 client_id; text abc",
        "key ctrl+K; rest; text 애플",
        "key Escape; rest; key ctrl+J; rest; text 왜 올랐나요",
        "key Escape; rest; click 거래 방식: 모의투자; rest",
        "key Escape; rest; page 매매; enter 규칙 만들기; rest",
    ] {
        hand.play(script);
        hand.rest();
        let (typed, is_covered) = (hand.typed(), hand.app().is_covered());
        hand.switch();
        is_hidden = !is_hidden;
        assert_eq!(hand.app().choices.hides_money, is_hidden, "{script}");
        assert_eq!(Choices::read(&folder.0).hides_money, is_hidden, "{script}");
        assert_eq!(hand.typed(), typed, "{script}");
        assert_eq!(hand.app().is_covered(), is_covered, "{script}");
    }
}

/// Somebody may be looking while the app starts.
#[test]
fn it_is_hidden_from_the_first_frame_on() {
    let folder = Folder::new("first");
    for hides_money in [true, false] {
        let choices = Choices {
            hides_money,
            ..Choices::default()
        };
        choices.write(&folder.0).unwrap();
        // Whatever this thread has painted before.
        own::hide(!hides_money);
        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(
            &cc,
            Box::new(Engine::new(World::Live)),
            folder.0.clone(),
            true,
            Default::default(),
        );
        // Nothing on the first page has to be hidden.
        app.page = Page::Account;
        let mut has_amounts = false;
        for frame in 0..30 {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, crate::LEAST.into())),
                time: Some(frame as f64 / 60.0),
                ..RawInput::default()
            };
            let output = ctx.run(input, |ctx| app.show(ctx));
            let mut words = Vec::new();
            for clipped in &output.shapes {
                find_words(&clipped.shape, clipped.clip_rect, &mut words);
            }
            let words = words.into_iter().map(|(text, _)| text).collect();
            let amounts = own::in_full(|| own_amounts(&app.store));
            has_amounts |= !telling(words, &amounts).is_empty();
        }
        assert_eq!(has_amounts, !hides_money);
    }
}

#[test]
fn the_currency_can_be_changed_meanwhile() {
    let mut hand = Hand::new(World::Sample);
    hand.arrange(hidden());
    hand.play("page 계좌");
    let before = hand.texts();
    hand.play("click 달러로 보기; gone; rest");
    // Only the weight of the two words is another one.
    assert_eq!(hand.texts(), before);
    hand.switch();
    assert!(hand.texts().iter().any(|text| text.starts_with("$16,")));
}

/// It has been told how much there is, or somebody has told it in the question.
#[test]
fn an_answer_that_could_tell_it_is_hidden() {
    const WHY: &str = "답변을 가렸습니다";
    let answer = world::long_answer().summary;
    let ask = |is_told: bool, question: &str| {
        let mut hand = Hand::new(World::Sample);
        let settings = AiSettings {
            tool: Some(AiTool::Claude),
            shares_amounts: is_told,
            untrained: None,
        };
        hand.engine.push(vs_core::Event::AiSettings(settings));
        hand.play("open NVDA; key ctrl+J; rest");
        hand.write(question);
        hand.key(Modifiers::NONE, Key::Enter);
        hand.rest();
        let id = hand.app().asked;
        hand.engine.push(vs_core::Event::Ai(AiJob {
            id,
            task: AiTask::Ask(Some(Symbol::new("NVDA")), None, question.into()),
            asked: crate::now(),
            state: AiState::Done(Box::new(world::long_answer())),
        }));
        hand.rest();
        hand
    };
    for (is_told, question, title) in [
        (true, "팔아도 될까요?", "팔아도 될까요?"),
        (false, "12주를 팔아도 될까요?", "••••를 팔아도 될까요?"),
    ] {
        let mut hand = ask(is_told, question);
        assert!(hand.has(&answer) && !hand.has(WHY));
        hand.switch();
        assert!(!hand.has(&answer) && hand.has(WHY), "{question}");
        assert!(
            hand.texts().iter().any(|text| text == title),
            "{:?}",
            hand.texts()
        );
        hand.click("자산 보기");
        hand.rest();
        assert!(hand.has(&answer) && !hand.has(WHY));
        assert!(hand.texts().iter().any(|text| text == question));
    }
    // Nobody has told it anything.
    let mut hand = ask(false, "왜 올랐나요?");
    hand.switch();
    assert!(hand.has(&answer) && !hand.has(WHY));
    // What it writes about a company never has to do with the account.
    let mut hand = ask(true, "왜 올랐나요?");
    hand.switch();
    hand.play("key Escape; rest; answer 9 company NVDA; read company NVDA; run 400");
    assert!(hand.has(&answer) && !hand.has(WHY));
}
