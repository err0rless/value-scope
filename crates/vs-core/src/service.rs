//! How the screen and the engine talk. Neither ever waits for the other.

use std::collections::HashMap;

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
    /// Of Tiingo, for what funds pay.
    SaveFundKey(Secret),
    DeleteFundKey,
    /// What the SEC asks for in requests. Only sent if the user enters it.
    SetSecContact(String),
    Reconnect,
    SelectAccount(i64),

    /// The stock on screen. Its price, chart, book, figures, filings and news follow.
    Open(Symbol),
    LoadCandles(Symbol, Interval),
    Search(String),
    /// The figures of all stocks, to find some by conditions. Asking again renews the prices.
    /// Answered with [`Event::Screening`], more than once.
    LoadScreening,
    /// For the deeper page of a stock. Answered with [`Event::Sectors`] and, for Korean stocks,
    /// [`Event::Pressure`].
    LoadDetail(Symbol),
    /// What a stock has paid, for as long as somebody looks at it. `None` when they don't any
    /// more, as the terms of Tiingo let nobody keep it. Answered with [`Event::Payouts`].
    LoadPayouts(Option<Symbol>),
    /// The dividends of the account, and what these stocks pay in a year. Who has sold everything
    /// has still received some. `None` when nobody looks at it any more. Answered with [`Event::Received`] and, one after the other, with
    /// [`Event::Yearly`].
    LoadIncome(Option<Vec<Symbol>>),
    Watch(Symbol, bool),
    /// The stocks that are watched, in the order that the user has put them in. Nothing comes or
    /// goes by that, see [`put_in_order`].
    SortWatched(Vec<Symbol>),
    Refresh,

    /// Answered with [`Event::Ticket`].
    CheckOrder(OrderDraft),
    /// Sends exactly the order of this ticket.
    ConfirmOrder(TicketId),
    CancelOrder(String),

    /// Ends with [`Event::Mode`]. Live is refused without a connection.
    SetMode(TradeMode),
    SetLimits(Limits),
    /// Stops everything in every account: paper mode, all rules paused, open live orders canceled.
    StopAll,

    /// Answered with [`Event::RuleTicket`]. Nothing is made.
    CheckRule(RuleDraft),
    CreateRule(RuleDraft),
    SetRuleActive(String, bool),
    DeleteRule(String),
    /// Starts over with new made-up money.
    ResetPaper,

    /// Answered with [`Event::Ai`] under this number, which the screen counts up.
    AskAi(AiJobId, AiTask),
    CancelAi(AiJobId),
    /// Looks for the tool and whether the user is signed in, too.
    SetAi(AiSettings),
    /// The [`crate::AiModel::id`] that answers from now on, for one tool. Answered with
    /// [`Event::AiModels`].
    SetAiModel(AiTool, String),
    /// How long the models of a tool think from now on. Answered the same way.
    SetAiEffort(AiTool, AiEffort),

    /// Whether there is a newer version of the app. Answered with [`Event::Update`].
    LookForUpdate,
    /// Loads the one that was found and puts it in place. It opens with the next start.
    InstallUpdate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Toss,
    Dart,
    Sec,
    Tiingo,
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
    /// Whether one is kept, but never which. See [`Command::SetSecContact`].
    SecContact(bool),
    /// [`Link::Missing`] means that the tool isn't installed.
    AiLink(AiTool, Link),
    AiSettings(AiSettings),
    AiModels(AiTool, AiModels),
    /// A job has started, ended or failed.
    Ai(AiJob),
    Accounts(Vec<Account>, Option<i64>),
    /// Of the real account or of paper trading, see [`Portfolio::mode`].
    Portfolio(Portfolio),
    /// The connection to the real account has gone, or the samples end. What is known of it is
    /// forgotten, and so is what is held in the samples.
    NoAccount,
    Stock(Stock),
    Quote(Quote),
    Candles(Symbol, Interval, Vec<Candle>, Origin),
    Book(OrderBook),
    Flows(Symbol, Vec<Flow>),
    Indicators(Vec<Indicator>),
    /// Of both markets, whenever one opens or closes.
    Hours(Vec<MarketHours>),
    Fundamentals(Box<Fundamentals>),
    /// Instead of fundamentals.
    Fund(Box<Payouts>),
    /// There are none, and why.
    NoFundamentals(Symbol, String),
    /// All filings of a stock, newest first.
    Filings(Symbol, Vec<Filing>),
    /// The whole list, sorted by the engine.
    News(Vec<News>),
    Notable(Vec<Notable>),
    Found(String, Vec<Stock>),
    Watched(Vec<Symbol>),
    /// All stocks that can be bought, and how many won a dollar is. For the research alone.
    Listed(Vec<Listed>, Option<Decimal>),
    Screening(Screening),
    /// The narrowest first. None if the broker knows none or doesn't answer.
    Sectors(Symbol, Vec<Business>),
    Pressure(Symbol, Box<Pressure>),
    /// Or why they aren't known. `None` once nobody looks at them any more.
    Payouts(Option<(Symbol, Result<Box<Payouts>, String>)>),
    /// All that are known so far, or why not.
    Yearly(HashMap<Symbol, Result<Yearly, String>>),
    /// Every dividend that has come into the account, newest first, or why that isn't known.
    Received(Result<Vec<Received>, String>),

    Ticket(Box<Ticket>),
    RuleTicket(Box<RuleTicket>),
    Orders(Vec<Order>),
    Rules(Vec<Rule>),
    /// The orders and rules of the accounts that the other two events aren't about.
    Elsewhere(Vec<Elsewhere>),
    Mode(TradeMode),
    Limits(Limits),
    Update(Update),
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
