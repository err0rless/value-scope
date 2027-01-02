//! What is only there for as long as somebody looks at it: what a stock has paid, and what
//! comes in from everything that the user owns. The terms of Tiingo let nobody keep that.
//! However the user leaves a page, the engine learns of it at the end of the same frame.

use vs_core::{Command, Decimal, Link, Source, Store, Symbol};

use super::{Page, detail};

/// What of it is on the screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Looking {
    /// The stock whose payments are shown.
    payouts: Option<Symbol>,
    income: Option<Income>,
}

/// Whose income it is, and of which stocks. The broker has to be there to tell it.
#[derive(Clone, Debug, PartialEq)]
struct Income {
    owned: Vec<Symbol>,
    account: Option<i64>,
    is_connected: bool,
}

impl Looking {
    pub fn at(page: Page, symbol: Option<&Symbol>, store: &Store) -> Self {
        let paying = symbol.filter(|s| page == Page::Detail && detail::has_more(store, s));
        let income = (page == Page::Income).then(|| {
            let holdings = store.portfolio().into_iter().flat_map(|p| &p.holdings);
            let owned = holdings.filter(|h| h.quantity > Decimal::ZERO);
            let mut owned: Vec<Symbol> = owned.map(|h| h.symbol.clone()).collect();
            // The broker may tell them in another order any time.
            owned.sort();
            Income {
                owned,
                account: store.account,
                is_connected: store.link(Source::Toss) == &Link::Connected,
            }
        });
        Self {
            payouts: paying.cloned(),
            income,
        }
    }

    /// What the engine has to hear as soon as somebody looks at something else.
    pub fn turn_to(&mut self, next: Self) -> Vec<Command> {
        let mut commands = Vec::new();
        if self.payouts != next.payouts {
            commands.push(Command::LoadPayouts(next.payouts.clone()));
        }
        if self.income != next.income {
            commands.push(next.ask_for_income());
        }
        *self = next;
        commands
    }

    /// What to ask for again when somebody wants everything anew. Payments come once in months,
    /// and Tiingo doesn't answer often, so those are only asked for if it hasn't worked.
    pub fn again(&self, store: &Store) -> Vec<Command> {
        let has_failed = store
            .payouts
            .as_ref()
            .is_some_and(|(_, found)| found.is_err());
        let payouts = self.payouts.as_ref().filter(|_| has_failed);
        let payouts = payouts.map(|symbol| Command::LoadPayouts(Some(symbol.clone())));
        let income = self.income.is_some().then(|| self.ask_for_income());
        payouts.into_iter().chain(income).collect()
    }

    /// Nothing at all says that nobody looks any more.
    fn ask_for_income(&self) -> Command {
        let owned = self.income.as_ref().map(|income| income.owned.clone());
        Command::LoadIncome(owned.unwrap_or_default())
    }
}
