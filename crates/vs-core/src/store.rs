//! What the screen knows at the moment.

use std::collections::HashMap;

use crate::*;

#[derive(Default)]
pub struct Store {
    pub links: HashMap<Source, Link>,
    pub has_sec_contact: bool,
    pub accounts: Vec<Account>,
    pub account: Option<i64>,
    /// The real account. `None` without a connection.
    pub account_portfolio: Option<Portfolio>,
    /// Made-up money.
    pub paper_portfolio: Option<Portfolio>,
    pub stocks: HashMap<Symbol, Stock>,
    pub quotes: HashMap<Symbol, Quote>,
    pub candles: HashMap<(Symbol, Interval), (Vec<Candle>, Origin)>,
    pub books: HashMap<Symbol, OrderBook>,
    pub flows: HashMap<Symbol, Vec<Flow>>,
    pub indicators: Vec<Indicator>,
    /// Empty as long as nobody knows them.
    pub hours: Vec<MarketHours>,
    pub fundamentals: HashMap<Symbol, Result<Fundamentals, String>>,
    /// What funds pay, which have no fundamentals.
    pub funds: HashMap<Symbol, Payouts>,
    pub filings: HashMap<Symbol, Vec<Filing>>,
    pub news: Vec<News>,
    pub notable: Vec<Notable>,
    pub found: Option<(String, Vec<Stock>)>,
    pub watched: Vec<Symbol>,
    pub screening: Screening,
    pub sectors: HashMap<Symbol, Vec<Business>>,
    pub pressure: HashMap<Symbol, Pressure>,
    /// Of the stock whose deeper page is open.
    pub payouts: Option<(Symbol, Result<Box<Payouts>, String>)>,
    /// What everything that is owned pays in a year, while somebody looks at it.
    pub yearly: HashMap<Symbol, Result<Yearly, String>>,
    /// The dividends of the account. `None` until they are asked for.
    pub received: Option<Result<Vec<Received>, String>>,
    pub orders: Vec<Order>,
    pub rules: Vec<Rule>,
    /// What goes on in accounts that aren't on screen.
    pub elsewhere: Vec<Elsewhere>,
    pub mode: TradeMode,
    pub limits: Limits,
    pub ai: AiSettings,
    pub ai_links: HashMap<AiTool, Link>,
    pub ai_models: HashMap<AiTool, AiModels>,
    /// Newest first.
    pub ai_jobs: Vec<AiJob>,
    pub update: Update,
}

impl Store {
    /// Keeps what an event says. Tickets and messages are for the screen and come back.
    pub fn apply(&mut self, event: Event) -> Option<Event> {
        match event {
            Event::Link(source, link) => {
                self.links.insert(source, link);
            }
            Event::SecContact(is_kept) => self.has_sec_contact = is_kept,
            Event::AiLink(tool, link) => {
                self.ai_links.insert(tool, link);
            }
            Event::AiSettings(settings) => self.ai = settings,
            Event::Update(update) => self.update = update,
            Event::AiModels(tool, models) => {
                self.ai_models.insert(tool, models);
            }
            Event::Ai(job) => match self.ai_jobs.iter_mut().find(|known| known.id == job.id) {
                Some(known) => *known = job,
                None => {
                    self.ai_jobs.insert(0, job);
                    self.ai_jobs.truncate(50);
                }
            },
            Event::Accounts(accounts, chosen) => {
                if self.account != chosen {
                    self.received = None;
                }
                self.accounts = accounts;
                self.account = chosen;
            }
            Event::Portfolio(portfolio) => match portfolio.mode {
                TradeMode::Live => self.account_portfolio = Some(portfolio),
                TradeMode::Paper => self.paper_portfolio = Some(portfolio),
            },
            Event::NoAccount => {
                self.account_portfolio = None;
                // The samples may end now, and nothing on paper has to take its place.
                self.paper_portfolio.take_if(|p| p.origin == Origin::Sample);
                self.received = None;
                self.accounts.clear();
                self.account = None;
            }
            Event::Stock(stock) => {
                self.stocks.insert(stock.symbol.clone(), stock);
            }
            Event::Quote(quote) => {
                self.quotes.insert(quote.symbol.clone(), quote);
            }
            Event::Candles(symbol, interval, candles, origin) => {
                self.candles.insert((symbol, interval), (candles, origin));
            }
            Event::Book(book) => {
                self.books.insert(book.symbol.clone(), book);
            }
            Event::Flows(symbol, flows) => {
                self.flows.insert(symbol, flows);
            }
            Event::Indicators(indicators) => self.indicators = indicators,
            Event::Hours(hours) => self.hours = hours,
            // The terms of Tiingo let nobody keep what isn't looked at any more, so what a fund
            // pays goes as soon as there is something about another stock.
            Event::Fundamentals(f) => {
                self.funds.clear();
                self.fundamentals.insert(f.symbol.clone(), Ok(*f));
            }
            Event::Fund(fund) => {
                self.funds.clear();
                self.fundamentals.remove(&fund.symbol);
                self.funds.insert(fund.symbol.clone(), *fund);
            }
            Event::NoFundamentals(symbol, why) => {
                self.funds.clear();
                self.fundamentals.insert(symbol, Err(why));
            }
            Event::Filings(symbol, filings) => {
                self.filings.insert(symbol, filings);
            }
            Event::News(news) => self.news = news,
            Event::Notable(notable) => self.notable = notable,
            Event::Found(text, stocks) => self.found = Some((text, stocks)),
            Event::Watched(symbols) => self.watched = symbols,
            Event::Listed(..) => {}
            Event::Screening(screening) => self.screening = screening,
            Event::Sectors(symbol, sectors) => {
                self.sectors.insert(symbol, sectors);
            }
            Event::Pressure(symbol, pressure) => {
                self.pressure.insert(symbol, *pressure);
            }
            Event::Payouts(payouts) => self.payouts = payouts,
            Event::Yearly(yearly) => self.yearly = yearly,
            Event::Received(received) => self.received = Some(received),
            Event::Orders(orders) => self.orders = orders,
            Event::Rules(rules) => self.rules = rules,
            Event::Elsewhere(elsewhere) => self.elsewhere = elsewhere,
            Event::Mode(mode) => self.mode = mode,
            Event::Limits(limits) => self.limits = limits,
            event @ (Event::Ticket(_) | Event::RuleTicket(_) | Event::Message { .. }) => {
                return Some(event);
            }
        }
        None
    }

    pub fn link(&self, source: Source) -> &Link {
        self.links.get(&source).unwrap_or(&Link::Missing)
    }

    pub fn name<'a>(&'a self, symbol: &'a Symbol) -> &'a str {
        match self.stocks.get(symbol) {
            Some(stock) => &stock.name,
            None => symbol.as_str(),
        }
    }

    /// What the page of the account is about: the real one if there is one, whatever the mode
    /// of trading is.
    pub fn portfolio(&self) -> Option<&Portfolio> {
        self.account_portfolio
            .as_ref()
            .or(self.paper_portfolio.as_ref())
    }

    /// What orders of this mode work with.
    pub fn portfolio_of(&self, mode: TradeMode) -> Option<&Portfolio> {
        match mode {
            TradeMode::Live => self.account_portfolio.as_ref(),
            TradeMode::Paper => self.paper_portfolio.as_ref(),
        }
    }

    pub fn holding(&self, symbol: &Symbol, mode: TradeMode) -> Option<&Holding> {
        let holdings = &self.portfolio_of(mode)?.holdings;
        holdings.iter().find(|h| h.symbol == *symbol)
    }

    pub fn is_watched(&self, symbol: &Symbol) -> bool {
        self.watched.contains(symbol)
    }

    /// Whether there is something with real money to stop, in any account. Its orders and rules go
    /// on in paper mode as well, and after every start.
    pub fn has_live(&self) -> bool {
        let is_open = |o: &Order| o.mode == TradeMode::Live && o.state.is_open();
        let is_active = |r: &Rule| r.state == RuleState::Watching || r.is_registered;
        let is_on = |r: &Rule| r.mode == TradeMode::Live && is_active(r);
        self.mode == TradeMode::Live
            || self.orders.iter().any(is_open)
            || self.rules.iter().any(is_on)
            || self.elsewhere.iter().any(|e| e.orders + e.rules > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_fund_pays_is_gone_with_the_next_stock() {
        let fund = sample::payouts(&Symbol::new("AAPL")).unwrap();
        let company = sample::fundamentals(&Symbol::new("KO")).unwrap();
        let why = String::from("nothing");
        for next in [
            Event::Fundamentals(Box::new(company)),
            Event::NoFundamentals(Symbol::new("QQQ"), why),
            Event::Fund(Box::new(Payouts {
                symbol: Symbol::new("SCHD"),
                ..fund.clone()
            })),
        ] {
            let mut store = Store::default();
            store.apply(Event::Fund(Box::new(fund.clone())));
            assert!(store.funds.contains_key(&fund.symbol));
            store.apply(next);
            assert!(!store.funds.contains_key(&fund.symbol));
        }
    }

    #[test]
    fn what_is_held_in_the_samples_ends_with_them() {
        let mut store = Store::default();
        let held = sample::portfolio(&HashMap::new());
        for (origin, stays) in [(Origin::Live, true), (Origin::Sample, false)] {
            store.apply(Event::Portfolio(Portfolio {
                mode: TradeMode::Paper,
                origin,
                ..held.clone()
            }));
            store.apply(Event::NoAccount);
            assert_eq!(store.portfolio().is_some(), stays, "{origin:?}");
        }
    }

    #[test]
    fn whatever_trades_with_real_money_can_be_stopped() {
        let rule = |mode, state, is_registered| Rule {
            mode,
            state,
            is_registered,
            ..sample::rules().remove(0)
        };
        let order = |mode, state| Order {
            mode,
            state,
            ..sample::orders().remove(0)
        };
        let has_live = |rules, orders| {
            let store = Store {
                rules,
                orders,
                ..Store::default()
            };
            store.has_live()
        };
        use TradeMode::{Live, Paper};
        for state in [
            OrderState::Pending,
            OrderState::Canceling,
            OrderState::Unknown,
        ] {
            assert!(has_live(vec![], vec![order(Live, state)]), "{state:?}");
            assert!(!has_live(vec![], vec![order(Paper, state)]), "{state:?}");
        }
        assert!(!has_live(vec![], vec![order(Live, OrderState::Filled)]));
        assert!(has_live(
            vec![rule(Live, RuleState::Watching, false)],
            vec![]
        ));
        assert!(!has_live(
            vec![rule(Paper, RuleState::Watching, false)],
            vec![]
        ));
        // It has ordered, and its strategy is still there.
        assert!(has_live(vec![rule(Live, RuleState::Done, true)], vec![]));
        assert!(!has_live(vec![rule(Live, RuleState::Done, false)], vec![]));
        let store = Store {
            mode: Live,
            ..Store::default()
        };
        assert!(store.has_live());
        // In another account it goes on just the same.
        for (orders, rules, goes_on) in [(1, 0, true), (0, 1, true), (0, 0, false)] {
            let elsewhere = vec![Elsewhere {
                account: Some("···· 5678".into()),
                orders,
                rules,
            }];
            let store = Store {
                elsewhere,
                ..Store::default()
            };
            assert_eq!(store.has_live(), goes_on, "{orders} {rules}");
        }
    }
}
