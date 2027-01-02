//! Where the user has been, for the buttons at the side of a mouse.

use vs_core::Symbol;

use super::{Page, market, news};

/// A page, with the stock if it is about one, and with what of the news or the markets is on
/// theirs.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub page: Page,
    pub symbol: Option<Symbol>,
    pub news: Option<news::Spot>,
    pub market: Option<market::Part>,
}

impl Place {
    pub fn new(
        page: Page,
        symbol: Option<&Symbol>,
        news: &news::Spot,
        market: market::Part,
    ) -> Self {
        Self {
            page,
            symbol: symbol
                .filter(|_| matches!(page, Page::Stock | Page::Detail))
                .cloned(),
            news: (page == Page::News).then(|| news.clone()),
            market: (page == Page::Market).then_some(market),
        }
    }
}

/// The places before and after this one, the nearest last.
pub struct Places {
    here: Place,
    before: Vec<Place>,
    after: Vec<Place>,
}

impl Places {
    pub fn new(here: Place) -> Self {
        Self {
            here,
            before: Vec::new(),
            after: Vec::new(),
        }
    }

    /// The user is there now. What came after the place before is forgotten, as in a browser.
    pub fn visit(&mut self, place: Place) {
        const MOST: usize = 50;
        if place == self.here {
            return;
        }
        // Who goes up from below a page is back there, and from there the way forward leads down
        // again.
        let is_up = place.page != self.here.page && place.page == self.here.page.tab();
        if is_up && self.before.last() == Some(&place) {
            self.back();
            return;
        }
        // The page of a stock waits until there is one to show.
        let is_waiting = self.here.page == Page::Stock && self.here.symbol.is_none();
        let is_same = is_waiting && place.page == Page::Stock;
        let left = std::mem::replace(&mut self.here, place);
        if is_same {
            return;
        }
        self.before.push(left);
        self.after.clear();
        if self.before.len() > MOST {
            self.before.remove(0);
        }
    }

    pub fn back(&mut self) -> Option<Place> {
        let place = self.before.pop()?;
        let left = std::mem::replace(&mut self.here, place.clone());
        self.after.push(left);
        Some(place)
    }

    pub fn forward(&mut self) -> Option<Place> {
        let place = self.after.pop()?;
        let left = std::mem::replace(&mut self.here, place.clone());
        self.before.push(left);
        Some(place)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(page: Page, symbol: Option<&str>) -> Place {
        let symbol = symbol.map(Symbol::new);
        let (news, market) = (news::Spot::default(), market::Part::default());
        Place::new(page, symbol.as_ref(), &news, market)
    }

    fn stock(symbol: &str) -> Place {
        page(Page::Stock, Some(symbol))
    }

    #[test]
    fn places_are_visited_again_in_both_directions() {
        let home = page(Page::Home, Some("AAPL"));
        let news = page(Page::News, None);
        let mut places = Places::new(home.clone());
        assert_eq!((places.back(), places.forward()), (None, None));
        places.visit(stock("AAPL"));
        places.visit(stock("AAPL"));
        places.visit(stock("NVDA"));
        assert_eq!(places.back(), Some(stock("AAPL")));
        assert_eq!(places.back(), Some(home.clone()));
        assert_eq!(places.back(), None);
        assert_eq!(places.forward(), Some(stock("AAPL")));
        // Somewhere else from here on.
        places.visit(news);
        assert_eq!(places.forward(), None);
        assert_eq!(places.back(), Some(stock("AAPL")));
        assert_eq!(places.back(), Some(home));
    }

    #[test]
    fn the_way_up_is_the_way_back_for_who_came_from_there() {
        let deeper = |symbol: &str| page(Page::Detail, Some(symbol));
        let mut places = Places::new(page(Page::Home, None));
        places.visit(stock("AAPL"));
        places.visit(deeper("AAPL"));
        places.visit(stock("AAPL"));
        assert_eq!(places.forward(), Some(deeper("AAPL")));
        assert_eq!(places.back(), Some(stock("AAPL")));
        assert_eq!(places.back(), Some(page(Page::Home, None)));
        // Who came from somewhere else goes on, and another stock is another place.
        let mut places = Places::new(page(Page::Home, None));
        places.visit(deeper("AAPL"));
        places.visit(stock("AAPL"));
        assert_eq!(places.back(), Some(deeper("AAPL")));
        places.visit(stock("NVDA"));
        assert_eq!(places.back(), Some(deeper("AAPL")));
        assert_eq!(places.back(), Some(page(Page::Home, None)));
        // What lies below the account does the same.
        let mut places = Places::new(page(Page::Account, None));
        places.visit(page(Page::Income, None));
        places.visit(page(Page::Account, None));
        assert_eq!(places.forward(), Some(page(Page::Income, None)));
        assert_eq!(places.back(), Some(page(Page::Account, None)));
        assert_eq!(places.back(), None);
        // A stock that is opened again from the page of another one is no way up.
        let mut places = Places::new(stock("AAPL"));
        places.visit(stock("NVDA"));
        places.visit(stock("AAPL"));
        assert_eq!(places.back(), Some(stock("NVDA")));
    }

    #[test]
    fn a_stock_that_had_to_be_waited_for_is_no_second_place() {
        let home = page(Page::Home, None);
        let mut places = Places::new(home.clone());
        places.visit(page(Page::Stock, None));
        places.visit(stock("AAPL"));
        assert_eq!(places.back(), Some(home));
        assert_eq!(places.back(), None);
    }
}
