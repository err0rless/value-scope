//! The buttons at the side of a mouse.

use super::*;

impl Hand {
    pub(super) fn side_button(&mut self, button: PointerButton) {
        for pressed in [true, false] {
            self.event(Event::PointerButton {
                pos: Pos2::new(300.0, 300.0),
                button,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        self.rest();
    }
}

#[test]
fn side_buttons_go_back_and_forward() {
    let (back, forward) = (PointerButton::Extra1, PointerButton::Extra2);
    let mut hand = Hand::new(World::Sample);
    hand.play("page 시장; rest; open NVDA; rest; open AAPL; rest; page 뉴스; rest");
    let place = |hand: &mut Hand| {
        let app = hand.app();
        (app.page, app.symbol.as_ref().map(|s| s.as_str().to_owned()))
    };
    hand.side_button(back);
    assert_eq!(place(&mut hand), (Page::Stock, Some("AAPL".into())));
    hand.side_button(back);
    assert_eq!(place(&mut hand), (Page::Stock, Some("NVDA".into())));
    hand.side_button(back);
    assert_eq!(place(&mut hand).0, Page::Market);
    hand.side_button(forward);
    assert_eq!(place(&mut hand), (Page::Stock, Some("NVDA".into())));
    for _ in 0..5 {
        hand.side_button(forward);
    }
    assert_eq!(place(&mut hand).0, Page::News);
    for _ in 0..9 {
        hand.side_button(back);
    }
    assert_eq!(place(&mut hand).0, Page::Home);
}

#[test]
fn what_lies_below_a_page_is_a_place_as_well() {
    let (back, forward) = (PointerButton::Extra1, PointerButton::Extra2);
    let mut hand = Hand::new(World::Sample);
    hand.play("open NVDA; detail NVDA; detail AAPL; page 뉴스");
    let mut go = |button: PointerButton| {
        hand.side_button(button);
        let app = hand.app();
        (app.page, app.symbol.as_ref().map(ToString::to_string))
    };
    let of = |page, symbol: &str| (page, Some(symbol.to_owned()));
    assert_eq!(go(back), of(Page::Detail, "AAPL"));
    assert_eq!(go(back), of(Page::Detail, "NVDA"));
    assert_eq!(go(back), of(Page::Stock, "NVDA"));
    assert_eq!(go(forward), of(Page::Detail, "NVDA"));
    assert_eq!(go(forward), of(Page::Detail, "AAPL"));
}

/// Each of them is as it was left, and one that is opened begins at the top.
#[test]
fn what_is_opened_in_the_news_is_a_place_as_well() {
    let (back, forward) = (PointerButton::Extra1, PointerButton::Extra2);
    let mut hand = Hand::new(World::Sample);
    hand.play("page 뉴스; click 분야별; rest; scroll -3");
    let scrolled = hand.headlines();
    hand.play("click 반도체 뉴스 모두 보기; rest");
    assert_eq!(hand.marked()[2], "반도체, 기사 7건");
    let opened = hand.headlines();
    assert!(opened[0].1.y < 120.0, "{opened:?}");
    hand.side_button(back);
    assert_eq!(hand.headlines(), scrolled);
    hand.side_button(back);
    assert_eq!(hand.marked()[2], "모든 주제, 기사 21건");
    hand.side_button(back);
    assert_eq!(hand.app().page, Page::Home);
    for _ in 0..3 {
        hand.side_button(forward);
    }
    assert_eq!(hand.headlines(), opened);
    // A stock that the news have led to lies behind them.
    hand.play("click SK하이닉스 종목 보기; rest");
    assert_eq!(hand.app().page, Page::Stock);
    hand.key(Modifiers::ALT, Key::ArrowLeft);
    hand.rest();
    assert_eq!(hand.headlines(), opened);
    // The cross goes to where all of them are, and the page is as it was there.
    hand.play("click 모든 분야 보기; rest");
    assert_eq!(hand.headlines(), scrolled);
    hand.key(Modifiers::ALT, Key::ArrowLeft);
    hand.rest();
    assert_eq!(hand.headlines(), opened);
    // Whoever chooses the part begins at its top.
    hand.play("click 분야별; rest");
    assert!(hand.headlines()[0].1.y < 120.0);
}
