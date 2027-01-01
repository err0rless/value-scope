//! The buttons at the side of a mouse.

use super::*;

impl Hand {
    fn side_button(&mut self, button: PointerButton) {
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
