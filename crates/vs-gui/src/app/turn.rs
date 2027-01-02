//! How a page comes, and how the one that was there goes.

use eframe::egui::{Context, Rect, emath::TSTransform, vec2};

use super::Page;
use crate::ui::motion::{self, Picture};

/// Where a page comes from that has just been opened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    /// The side where its tab is, 1 is the right one.
    Side(f32),
    /// With 1 from farther away, as it lies below the page that was there. With -1 that one
    /// comes back from where it has passed the user.
    Depth(f32),
}

impl Turn {
    /// How much smaller is what lies one level deeper.
    const AWAY: f32 = 0.05;

    pub fn between(before: Page, next: Page) -> Self {
        let sign = |is_ahead: bool| if is_ahead { 1.0 } else { -1.0 };
        let [from, to] = [before, next].map(|page| page.tab() as u8);
        if from == to {
            return Self::Depth(sign(next != next.tab()));
        }
        Self::Side(sign(to > from))
    }

    /// Where the page is that has come this part of its way.
    pub fn coming(self, window: Rect, t: f32) -> TSTransform {
        const WAY: f32 = 24.0;
        let left = 1.0 - t;
        match self {
            Self::Side(side) => TSTransform::from_translation(vec2(side * WAY * left, 0.0)),
            Self::Depth(depth) => motion::scaling(window.center(), 1.0 - Self::AWAY * depth * left),
        }
    }

    /// Lets the page go that was there. Who goes deeper passes it.
    pub fn leave(self, ctx: &Context, window: Rect, picture: Picture) {
        let scale = match self {
            Self::Side(_) => 1.0,
            Self::Depth(depth) => 1.0 + Self::AWAY * depth,
        };
        motion::leave(ctx, picture, window.center(), scale);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::pos2;

    use super::*;

    #[test]
    fn a_page_comes_from_its_tab_or_from_below() {
        let turns = [
            (Page::Home, Page::Market, Turn::Side(1.0)),
            (Page::Market, Page::Home, Turn::Side(-1.0)),
            (Page::Stock, Page::Detail, Turn::Depth(1.0)),
            (Page::Detail, Page::Stock, Turn::Depth(-1.0)),
            // It is where the page above it is.
            (Page::Detail, Page::Trade, Turn::Side(1.0)),
            (Page::Detail, Page::Home, Turn::Side(-1.0)),
            (Page::Settings, Page::Detail, Turn::Side(-1.0)),
            (Page::Account, Page::Income, Turn::Depth(1.0)),
            (Page::Income, Page::Account, Turn::Depth(-1.0)),
            (Page::Income, Page::Detail, Turn::Side(1.0)),
            (Page::Income, Page::Home, Turn::Side(-1.0)),
        ];
        for (before, next, turn) in turns {
            assert_eq!(Turn::between(before, next), turn, "{before:?} → {next:?}");
        }
    }

    #[test]
    fn a_page_ends_up_exactly_where_it_belongs() {
        let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(1083.0, 717.0));
        for turn in [Turn::Side(1.0), Turn::Depth(1.0), Turn::Depth(-1.0)] {
            assert_eq!(turn.coming(window, 1.0), TSTransform::IDENTITY, "{turn:?}");
            assert_ne!(turn.coming(window, 0.5), TSTransform::IDENTITY, "{turn:?}");
        }
        // What lies deeper is smaller, and what has been passed is larger.
        assert!(Turn::Depth(1.0).coming(window, 0.0).scaling < 1.0);
        assert!(Turn::Depth(-1.0).coming(window, 0.0).scaling > 1.0);
    }
}
