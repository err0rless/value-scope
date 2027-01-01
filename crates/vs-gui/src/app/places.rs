//! Where the user has been, for the buttons at the side of a mouse.

use vs_core::Symbol;

use super::Page;

/// A page, and the stock if it is the page of one.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub page: Page,
    pub symbol: Option<Symbol>,
}

impl Place {
    pub fn new(page: Page, symbol: Option<&Symbol>) -> Self {
        let symbol = symbol.filter(|_| page == Page::Stock).cloned();
        Self { page, symbol }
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
        // The page of a stock waits until there is one to show.
        let is_same = self.here.page == place.page && self.here.symbol.is_none();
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

    fn stock(symbol: &str) -> Place {
        Place::new(Page::Stock, Some(&Symbol::new(symbol)))
    }

    #[test]
    fn places_are_visited_again_in_both_directions() {
        let home = Place::new(Page::Home, Some(&Symbol::new("AAPL")));
        let news = Place::new(Page::News, None);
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
}
