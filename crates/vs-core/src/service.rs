//! How the screen and the engine talk. Neither ever waits for the other.

use crate::*;

/// A secret the user typed. It can't be printed by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Checks the keys, keeps them in the credential store of Windows and connects.
    SaveTossKeys {
        id: Secret,
        secret: Secret,
    },
    /// Forgets them and goes back to samples.
    DeleteTossKeys,
    SaveDartKey(Secret),
    DeleteDartKey,
    /// What the SEC asks for in requests. Only sent if the user enters it.
    SetSecContact(String),
    Reconnect,
    SelectAccount(i64),

    /// The stock on screen. Its price, chart, book, figures, filings and news follow.
    Open(Symbol),
    LoadCandles(Symbol, Interval),
    Search(String),
    Watch(Symbol, bool),
    Refresh,

    /// Answered with [`Event::Ticket`].
    CheckOrder(OrderDraft),
    /// Sends exactly the order of this ticket.
    ConfirmOrder(TicketId),
    CancelOrder(String),

    /// Ends with [`Event::Mode`]. Live is refused without a connection.
    SetMode(TradeMode),
    SetLimits(Limits),
    /// Stops everything: paper mode, all rules paused, open live orders canceled.
    StopAll,

    CreateRule(RuleDraft),
    SetRuleActive(String, bool),
    DeleteRule(String),
    /// Starts over with new made-up money.
    ResetPaper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Toss,
    Dart,
    Sec,
    News,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    /// There is no key.
    Missing,
    Connecting,
    Connected,
    /// What is wrong and what the user can do about it.
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Done,
    Info,
    Problem,
}

#[derive(Clone, Debug)]
pub enum Event {
    Link(Source, Link),
    Accounts(Vec<Account>, Option<i64>),
    /// Of the real account or of paper trading, see [`Portfolio::mode`].
    Portfolio(Portfolio),
    /// The connection to the real account has gone. What is known of it is forgotten.
    NoAccount,
    Stock(Stock),
    Quote(Quote),
    Candles(Symbol, Interval, Vec<Candle>, Origin),
    Book(OrderBook),
    Flows(Symbol, Vec<Flow>),
    Indicators(Vec<Indicator>),
    Fundamentals(Box<Fundamentals>),
    /// There are none, and why.
    NoFundamentals(Symbol, String),
    /// All filings of a stock, newest first.
    Filings(Symbol, Vec<Filing>),
    /// The whole list, sorted by the engine.
    News(Vec<News>),
    Notable(Vec<Notable>),
    Found(String, Vec<Stock>),
    Watched(Vec<Symbol>),

    Ticket(Box<Ticket>),
    Orders(Vec<Order>),
    Rules(Vec<Rule>),
    Mode(TradeMode),
    Limits(Limits),
    Message {
        tone: Tone,
        title: String,
        detail: String,
    },
}

/// The engine behind the screen. `send` and `poll` return at once.
pub trait Service {
    fn send(&self, command: Command);
    fn poll(&self) -> Vec<Event>;
}
