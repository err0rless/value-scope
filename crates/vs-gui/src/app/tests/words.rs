//! Plain words to choose from: the ground below the chosen one goes over to the next one, and
//! what they are about comes in from there.

use super::*;

/// What asks for a frame earlier than that still moves.
const SOON: Duration = Duration::from_millis(30);

/// Two words of every place that has some.
const PLACES: [(&str, &str, &str); 11] = [
    ("page 계좌", "원화로 보기", "달러로 보기"),
    ("open NVDA", "6개월, 일봉", "1개월, 일봉"),
    ("open NVDA", "6개월, 일봉", "3년, 종가"),
    ("open NVDA; scroll -6", "분기", "연간"),
    ("page 매매", "보유 종목에서 고르기", "관심 종목에서 고르기"),
    ("trade NVDA", "지정가", "금액으로 주문"),
    ("page 매매; enter 규칙 만들기; rest", "3개월", "1년"),
    ("page 뉴스", "전체", "경제"),
    ("page 뉴스", "전체", "눈여겨볼 종목"),
    ("page 뉴스", "중요한 순", "최신순"),
    (
        "open NVDA; enter 모든 공시와 공지 보기; rest",
        "모든 공시와 공지",
        "공지만",
    ),
];

/// What the ground of a word is when nothing moves.
fn below(word: Rect) -> Rect {
    word.shrink2(Vec2::new(0.0, 3.0))
}

fn is_same(a: Rect, b: Rect) -> bool {
    a.min.distance(b.min) < 0.01 && a.max.distance(b.max) < 0.01
}

impl Hand {
    /// The grounds that are painted around the line of that word.
    fn grounds(&self, word: Rect) -> Vec<Rect> {
        let shapes = self.harness.output().shapes.iter();
        let grounds = shapes.filter_map(|clipped| match &clipped.shape {
            Shape::Rect(ground) if ground.fill == theme::fill() => Some(ground.rect),
            _ => None,
        });
        let wanted = below(word);
        let is_in_line = |ground: &Rect| {
            (ground.top() - wanted.top()).abs() < 0.01
                && (ground.bottom() - wanted.bottom()).abs() < 0.01
        };
        grounds.filter(is_in_line).collect()
    }

    /// How far the ground below this text begins before it. Nothing is there without the text.
    fn worn(&self, text: &str) -> Option<Option<f32>> {
        let words = self.words();
        let (_, at) = words.iter().find(|(other, _)| other == text)?;
        let shapes = self.harness.output().shapes.iter();
        let mut grounds = shapes.filter_map(|clipped| match &clipped.shape {
            // It may still be on its way to its color.
            Shape::Rect(ground) if (ground.rect.height() - 26.0).abs() < 0.01 => Some(ground.rect),
            _ => None,
        });
        let ground = grounds.find(|ground| ground.contains(*at));
        Some(ground.map(|ground| at.x - ground.left()))
    }
}

#[test]
fn the_ground_glides_over_to_the_chosen_word() {
    for (script, from, to) in PLACES {
        let what = format!("{script}: {from}, {to}");
        let mut hand = Hand::new(World::Sample);
        hand.play(script);
        let (first, last) = (hand.place(from), hand.place(to));
        let is_there = |hand: &Hand, word: Rect| {
            let grounds = hand.grounds(word);
            grounds.iter().any(|ground| is_same(*ground, below(word)))
        };
        assert!(is_there(&hand, first), "{what}: it isn't below the first");
        assert!(!is_there(&hand, last), "{what}: it is below the other one");
        hand.click(to);
        let way = first.center().x.min(last.center().x)..first.center().x.max(last.center().x);
        let mut between = Vec::new();
        let mut frames = 0;
        while hand.pause() < SOON {
            let grounds = hand.grounds(last);
            let on_way = grounds.iter().filter(|ground| {
                let x = ground.center().x;
                x > way.start + 1.0 && x < way.end - 1.0
            });
            between.extend(on_way.map(|ground| ground.width()));
            hand.steps(1);
            frames += 1;
            assert!(frames < SECOND, "{what}: it still moves");
        }
        // One sees it go, and it stretches meanwhile.
        assert!(between.len() > 4, "{what}: it jumps, {between:?}");
        let widest = between.iter().copied().fold(0.0, f32::max);
        assert!(widest > first.width().min(last.width()) + 4.0, "{what}");
        assert!(
            is_there(&hand, last),
            "{what}: it isn't below the other one"
        );
        assert!(!is_there(&hand, first), "{what}: it is still there");
    }
}

#[test]
fn without_animations_the_ground_is_there_at_once() {
    for (script, from, to) in PLACES {
        let mut hand = Hand::new(World::Sample);
        hand.app().still = Some(true);
        hand.play(script);
        let last = hand.place(to);
        hand.click(to);
        hand.steps(2);
        let grounds = hand.grounds(last);
        let is_there = grounds.iter().any(|ground| is_same(*ground, below(last)));
        assert!(is_there, "{script}: {from}, {to}");
    }
}

/// It never flies in from somewhere else, and is never behind.
#[test]
fn the_ground_stays_with_its_word() {
    let mut hand = Hand::new(World::Sample);
    hand.rest();
    let count = hand.app().store.news.len();
    let name = format!("전체 {count}");
    hand.click("뉴스");
    hand.steps(1);
    let check = |hand: &mut Hand, name: &str, what: &str| {
        let mut seen = 0;
        for frame in 0..SECOND / 2 {
            if let Some(apart) = hand.worn(name) {
                let is_there = apart.is_some_and(|apart| (apart - 10.0).abs() < 1.0);
                assert!(is_there, "{what}: {apart:?} after {frame} frames");
                seen += 1;
            }
            hand.steps(1);
        }
        assert!(seen > 20, "{what}: {name} is there for {seen} frames");
    };
    check(&mut hand, &name, "while the page comes in");
    hand.point(Pos2::new(1.0, 300.0));
    hand.wheel(-0.5);
    check(&mut hand, &name, "while the page scrolls");
    // There are more of them, so the word gets wider.
    let mut news = vs_core::sample::news();
    let more: Vec<_> = (0..120)
        .map(|i| {
            let mut news = news[i % news.len()].clone();
            news.id = format!("another {i}");
            news
        })
        .collect();
    news.extend(more);
    let name = format!("전체 {}", news.len());
    hand.engine.push(vs_core::Event::News(news));
    hand.steps(1);
    let word = hand.place(&name);
    assert!(hand.grounds(word).iter().any(|g| is_same(*g, below(word))));
    check(&mut hand, &name, "with more of them");
}

/// Those of another topic come from the side where its word is. They can be read and clicked
/// from the first frame on.
#[test]
fn what_a_word_is_about_comes_from_its_side() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 뉴스");
    for (word, side) in [
        ("경제", 1.0),
        ("눈여겨볼 종목", 1.0),
        ("최신순", 1.0),
        ("중요한 순", -1.0),
        ("전체", -1.0),
    ] {
        hand.click(word);
        hand.steps(3);
        let (early, first) = (hand.words(), hand.controls().len());
        assert!(hand.pause() < SOON, "{word}: nothing moves");
        let mut frames = 3;
        while hand.pause() < SOON {
            hand.steps(1);
            frames += 1;
            assert!(frames < SECOND * 3 / 4, "{word}: it still moves");
        }
        assert_eq!(hand.controls().len(), first, "{word}");
        // How far the headlines still had to go, if they stand in the same line.
        let late = hand.words();
        let titles = hand.app().store.news.iter().map(|news| news.title.clone());
        let titles: Vec<String> = titles.collect();
        let listed = late.iter().filter(|(text, _)| titles.contains(text));
        let ways: Vec<f32> = listed
            .flat_map(|(text, at)| {
                let same = early.iter().filter(move |(other, _)| other == text);
                let in_line = same.filter(|(_, from)| (from.y - at.y).abs() < 0.5);
                in_line.map(|(_, from)| side * (from.x - at.x))
            })
            .filter(|way| way.abs() < 21.0)
            .collect();
        let coming = ways.iter().filter(|way| **way > 0.5).count();
        assert!(coming > 0, "{word}: {ways:?}");
        assert!(ways.iter().all(|way| *way > -0.01), "{word}: {ways:?}");
    }
}

/// Whoever goes on before the last one has arrived ends where the last click was.
#[test]
fn many_quick_choices_end_at_the_last_one() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 뉴스");
    for word in ["경제", "보유", "전체", "눈여겨볼 종목", "경제"] {
        hand.click(word);
        hand.steps(2);
    }
    hand.rest();
    let word = hand.place("경제");
    let grounds = hand.grounds(word);
    assert!(grounds.iter().any(|ground| is_same(*ground, below(word))));
    assert!(hand.pause() >= SOON);
    // Nothing of the others is left: every headline is there once.
    let texts = hand.texts();
    for news in &hand.app().store.news.clone() {
        let count = texts.iter().filter(|text| **text == news.title).count();
        assert!(count <= 1, "{} is there {count} times", news.title);
    }
}

/// The marks of the chosen rows, from top to bottom.
fn marks(hand: &Hand) -> Vec<Rect> {
    let shapes = hand.harness.output().shapes.iter();
    let marks = shapes.filter_map(|clipped| match &clipped.shape {
        // A scroll bar is as narrow, but much longer.
        Shape::Rect(mark)
            if (mark.rect.width() - 3.0).abs() < 0.01 && mark.rect.height() < 30.0 =>
        {
            Some(mark.rect)
        }
        _ => None,
    });
    marks.collect()
}

#[test]
fn the_mark_of_the_chosen_row_glides_over_to_the_next_one() {
    let mut hand = Hand::new(World::Sample);
    hand.play("page 설정; focus Codex; rest");
    let [from] = marks(&hand)[..] else {
        panic!("{:?}", marks(&hand));
    };
    hand.click("Codex");
    let mut places = Vec::new();
    for _ in 0..90 {
        hand.steps(1);
        let [mark] = marks(&hand)[..] else {
            panic!("{:?}", marks(&hand));
        };
        places.push(mark.center().y);
    }
    let to = *places.last().unwrap();
    assert!((to - from.center().y - 40.0).abs() < 0.5, "{from:?} {to}");
    let between = places
        .iter()
        .filter(|y| **y > from.center().y + 2.0 && **y < to - 2.0);
    assert!(between.count() >= 3, "{places:?}");
}
