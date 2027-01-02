//! The state of the app, and the order of what happens in a frame.

mod account;
mod ai;
mod ask;
mod detail;
mod figures;
mod fund;
mod home;
mod income;
mod lists;
mod looking;
mod market;
mod news;
mod notices;
mod order;
mod payouts;
mod places;
mod refresh;
mod rules;
mod search;
mod settings;
mod stock;
#[cfg(test)]
mod tests;
mod ticket;
mod timeline;
mod trade;
mod turn;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use eframe::egui::{
    self, CentralPanel, Color32, Context, FocusDirection, Frame, Id, Key, Modifiers, Order, Popup,
    Rect, Sense, Theme, Ui,
};
use vs_core::{
    AiJob, AiJobId, AiState, AiTask, Command, Country, Event, Link, OrderDraft, Origin, Phrase,
    Service, Side, Source, Store, Symbol, Time, Tone, TradeMode, is_english, phrase, put_in_order,
    tr, trf,
};

use self::looking::Looking;
use self::places::{Place, Places};
use self::refresh::Refresh;
use self::turn::Turn;
use crate::choices::Choices;
use crate::format::own;
use crate::theme;
use crate::ui::chrome::{self, Mode};
use crate::ui::clicks;
use crate::ui::frost::Frost;
use crate::ui::glass::{self, Glass};
use crate::ui::icons::Icon;
use crate::ui::motion::{self, Picture, Spring};
use crate::ui::page;
use crate::ui::sheet;
use crate::ui::spoken::Spoken;
use crate::ui::spot;

/// Seconds between two looks at whether Windows wants to see animations.
const ANIMATIONS_INTERVAL: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Home,
    Account,
    Stock,
    Trade,
    Market,
    News,
    Settings,
    /// One level below the page of a stock, and about the same one.
    Detail,
    /// One level below the account: what comes in from what the user owns.
    Income,
}

impl Page {
    /// The one whose tab is lit.
    const fn tab(self) -> Self {
        match self {
            Self::Detail => Self::Stock,
            Self::Income => Self::Account,
            page => page,
        }
    }
}

const PAGES: [(Page, Icon, Phrase); 7] = [
    (Page::Home, Icon::Home, phrase("홈", "Home")),
    (Page::Account, Icon::Account, phrase("계좌", "Account")),
    (Page::Stock, Icon::Stock, phrase("종목", "Stock")),
    (Page::Trade, Icon::Trade, phrase("매매", "Trade")),
    (Page::Market, Icon::Market, phrase("시장", "Markets")),
    (Page::News, Icon::News, phrase("뉴스", "News")),
    (Page::Settings, Icon::Gear, phrase("설정", "Settings")),
];

/// What a part of the screen wants to happen. It is done after the frame has been laid
/// out, so a page only reads the store.
pub(crate) enum Act {
    Send(Command),
    /// Asks for everything anew.
    Refresh,
    Go(Page),
    /// Shows a stock on its page.
    Open(Symbol),
    /// Shows one of the indicators large, on the page of the markets.
    Indicator(&'static str),
    /// Shows all news about a stock, or something of everything.
    News(Option<Symbol>),
    /// Only makes it the one that orders are about.
    Choose(Symbol),
    /// Opens an address in the browser.
    Browse(String),
    Ask(Dialog),
    /// Opens the question to the assistant about something on the page of a stock.
    Point(String),
    Search,
    /// Opens the search for a figure on 상세.
    Find,
    /// Asks the engine to check an order. Its ticket opens a sheet.
    Check(OrderDraft),
    /// Asks the assistant for something.
    Explain(AiTask),
    /// Goes to where its answer is shown.
    Read(AiTask),
    Tell(Tone, String, String),
    /// Changes the window itself.
    Arrange(Choices),
    /// Ends the app and starts it again, as another language needs.
    Restart,
}

/// What is asked or explained on a sheet.
pub(crate) enum Dialog {
    /// Explains paper and live trading, and switches between them.
    Mode,
    Ticket(ticket::State),
    Rule(Box<rules::Editor>),
    DeleteRule {
        id: String,
        name: String,
    },
    /// A paused rule for real money goes on.
    ResumeRule {
        id: String,
        proposal: Box<rules::Proposal>,
    },
    ResetPaper,
    ForgetToss,
    ForgetDart,
    ForgetTiingo,
    /// Tells what is kept where, and who gets to know what.
    Storage,
}

/// What a part of the screen works with.
pub(crate) struct Cx<'a> {
    pub store: &'a Store,
    /// Whether anything may lead to an order.
    pub trades: bool,
    pub choices: &'a Choices,
    /// Answers that may tell how much the user has.
    pub private: &'a [AiJobId],
    pub now: Time,
    pub acts: Vec<Act>,
}

impl Cx<'_> {
    pub fn act(&mut self, act: Act) {
        self.acts.push(act);
    }

    pub fn send(&mut self, command: Command) {
        self.acts.push(Act::Send(command));
    }
}

/// Nothing of the broker is on its way any more.
fn is_cut_off(store: &Store) -> bool {
    matches!(store.link(Source::Toss), Link::Failed(_))
}

/// What the window needs before its first frame.
fn prepare(ctx: &Context) {
    theme::apply(ctx);
    ctx.add_plugin(Spoken);
    ctx.add_plugin(Frost::default());
}

pub struct App {
    service: Box<dyn Service>,
    /// Whether anything leads to an order.
    trades: bool,
    store: Store,
    /// How the user has put what they watch, until the engine says the same.
    sorted: Option<Vec<Symbol>>,
    choices: Choices,
    /// Whether the app starts again after its end.
    again: Rc<Cell<bool>>,
    /// Where they are kept. Missing in tests.
    dir: Option<PathBuf>,
    page: Page,
    /// Where the user was before.
    places: Places,
    /// How the page has come.
    turn: Turn,
    /// What the engine has heard last of what is on the screen.
    looking: Looking,
    /// The stock that its page and the orders are about.
    symbol: Option<Symbol>,
    /// The latest ones first.
    recent: Vec<Symbol>,
    refresh: Option<Refresh>,
    account: account::State,
    income: income::State,
    stock: stock::State,
    detail: detail::State,
    order: order::State,
    trade: trade::State,
    market: market::State,
    news: news::State,
    settings: settings::State,
    search: Option<search::State>,
    finder: Option<detail::find::State>,
    question: Option<ask::State>,
    dialog: Option<Dialog>,
    dialog_is_new: bool,
    /// The place of what has opened it.
    dialog_from: Option<Rect>,
    search_place: Rect,
    question_place: Rect,
    stop_place: Option<Rect>,
    notices: notices::Notices,
    /// How often the assistant was asked, which also numbers what it does.
    asked: AiJobId,
    /// Answers that nobody has looked at yet.
    unread: Vec<AiJobId>,
    /// Answers that may tell how much the user has, as the assistant was told.
    private: Vec<AiJobId>,
    /// Missing when the graphics card cannot do it.
    glass: Option<Arc<Glass>>,
    /// When to ask again whether anything may move.
    animations_at: f64,
    /// For tests and pictures. Otherwise Windows decides.
    still: Option<bool>,
    /// The color that the title bar has, and what Windows was like when it got it.
    title_bar: Option<(Color32, Option<Theme>)>,
}

impl App {
    /// `service` is the engine. It wakes the window with `Context::request_repaint` when it
    /// has something to say. `dir` has the files of the app.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        service: Box<dyn Service>,
        dir: PathBuf,
        trades: bool,
        again: Rc<Cell<bool>>,
    ) -> Self {
        prepare(&cc.egui_ctx);
        let mut app = Self::with_service(service);
        app.trades = trades;
        app.again = again;
        app.choices = Choices::read(&dir);
        app.dir = Some(dir);
        // What Windows is like is not known before the first frame, and that one is in time.
        if app.choices.appearance.is_dark(None) {
            theme::wear(&cc.egui_ctx, theme::DARK);
        }
        if let Some(gl) = &cc.gl {
            match Glass::install(&cc.egui_ctx, egui::ViewportId::ROOT, gl) {
                Ok(glass) => app.glass = Some(glass),
                Err(why) => eprintln!("glass is opaque: {why}"),
            }
        }
        app
    }

    /// Without what belongs to a real window.
    fn with_service(service: Box<dyn Service>) -> Self {
        let (news, market) = (news::State::default(), market::State::default());
        let here = Place::new(Page::Home, None, news.spot(), market.part());
        Self {
            service,
            trades: true,
            store: Store::default(),
            sorted: None,
            choices: Choices::default(),
            again: Rc::default(),
            dir: None,
            page: Page::Home,
            places: Places::new(here),
            turn: Turn::Side(0.0),
            looking: Looking::default(),
            symbol: None,
            recent: Vec::new(),
            refresh: None,
            account: account::State::default(),
            income: income::State::default(),
            stock: stock::State::default(),
            detail: detail::State::default(),
            order: order::State::default(),
            trade: trade::State::default(),
            market,
            news,
            settings: settings::State::default(),
            search: None,
            finder: None,
            question: None,
            dialog: None,
            dialog_is_new: false,
            dialog_from: None,
            search_place: Rect::NOTHING,
            question_place: Rect::NOTHING,
            stop_place: None,
            notices: notices::Notices::default(),
            asked: 0,
            unread: Vec::new(),
            private: Vec::new(),
            glass: None,
            animations_at: 0.0,
            still: None,
            title_bar: None,
        }
    }

    // --- What the engine says -------------------------------------------------

    fn poll(&mut self, ctx: &Context) {
        for mut event in self.service.poll() {
            let mode = self.store.mode;
            match &mut event {
                Event::Ai(job) => self.answered(ctx, job),
                Event::Watched(watched) => self.keep_order(watched),
                _ => {}
            }
            match self.store.apply(event) {
                Some(Event::Ticket(ticket)) => self.show_ticket(*ticket),
                Some(Event::RuleTicket(ticket)) => self.take_rule_ticket(*ticket),
                Some(Event::Message {
                    tone,
                    title,
                    detail,
                }) => {
                    self.order.is_checking = false;
                    self.notices.add(ctx, tone, title, detail);
                }
                _ => {}
            }
            if self.store.mode != mode {
                self.mode_changed();
            }
        }
    }

    /// What the engine says may be older than what the user has moved last.
    fn keep_order(&mut self, watched: &mut [Symbol]) {
        let Some(order) = &self.sorted else { return };
        let said = watched.to_vec();
        put_in_order(watched, order, |symbol| symbol);
        if *watched == said {
            self.sorted = None;
        }
    }

    /// Says that an answer is there, if the user has gone somewhere else in the meantime.
    fn answered(&mut self, ctx: &Context, job: &AiJob) {
        let name = || ai::title(&self.store, &job.task);
        let (tone, title, detail) = match &job.state {
            _ if self.is_read(&job.task) => return,
            AiState::Done(_) => (
                Tone::Done,
                tr!("답변이 준비됐습니다", "The answer is ready"),
                name(),
            ),
            AiState::Failed(why) => (
                Tone::Problem,
                tr!("답변을 받지 못했습니다", "No answer was received"),
                why.clone(),
            ),
            AiState::Working | AiState::Canceled => return,
        };
        let task = job.task.clone();
        self.notices.add_link(ctx, tone, title.into(), detail, task);
        self.unread.push(job.id);
    }

    /// Whether the answer to this is on the screen, or right behind a sheet.
    fn is_read(&self, task: &AiTask) -> bool {
        match task {
            AiTask::Company(symbol) | AiTask::Filing(symbol, _) => {
                let is_there = self.page == Page::Stock && self.symbol.as_ref() == Some(symbol);
                is_there && self.stock.reads(symbol, task)
            }
            AiTask::Briefing => self.page == Page::News && self.news.has_briefing(),
            AiTask::Ask(..) => self.question.as_ref().is_some_and(|q| q.shows(task)),
            AiTask::Screen(_) => {
                self.page == Page::Market && self.market.part() == market::Part::Find
            }
            // The form takes it over.
            AiTask::Rule(..) => true,
        }
    }

    /// Nothing that was prepared for one kind of money may be used with the other.
    fn mode_changed(&mut self) {
        self.order.forget_question();
        if matches!(
            self.dialog,
            Some(Dialog::Ticket(_) | Dialog::Mode | Dialog::Rule(_) | Dialog::ResumeRule { .. })
        ) {
            self.dialog = None;
        }
    }

    fn show_ticket(&mut self, ticket: vs_core::Ticket) {
        // It may come after the user has asked for something else, or has left.
        if ticket.mode != self.store.mode || !self.order.takes(&ticket.draft) {
            return;
        }
        let state = ticket::State::new(ticket);
        // One that has expired is checked again on the same sheet.
        if let Some(Dialog::Ticket(old)) = &mut self.dialog {
            *old = state;
            return;
        }
        let from = self.order.button;
        self.open(Dialog::Ticket(state));
        self.dialog_from = from;
    }

    /// The rule is on a sheet already, and waits for this.
    fn take_rule_ticket(&mut self, ticket: vs_core::RuleTicket) {
        let proposal = match &mut self.dialog {
            Some(Dialog::Rule(editor)) => editor.proposal(),
            Some(Dialog::ResumeRule { proposal, .. }) => Some(&mut **proposal),
            _ => None,
        };
        if let Some(proposal) = proposal.filter(|_| ticket.mode == self.store.mode) {
            proposal.take(ticket);
        }
    }

    fn open(&mut self, dialog: Dialog) {
        self.put_away();
        self.dialog = Some(dialog);
        self.dialog_is_new = true;
        self.dialog_from = None;
    }

    // --- What the user wants --------------------------------------------------

    fn act(&mut self, ctx: &Context, act: Act) {
        match act {
            Act::Send(command) => {
                match &command {
                    Command::ConfirmOrder(_) => self.order.forget_size(),
                    // What was let go has to stay there from now on.
                    Command::SortWatched(order) => {
                        put_in_order(&mut self.store.watched, order, |symbol| symbol);
                        self.sorted = Some(order.clone());
                    }
                    _ => {}
                }
                self.service.send(command);
            }
            Act::Refresh => self.refresh(ctx),
            Act::Go(page) => self.go(page),
            Act::Open(symbol) => {
                self.choose(symbol);
                self.go(Page::Stock);
            }
            Act::Indicator(id) => {
                self.market.choose(id);
                self.go(Page::Market);
            }
            Act::News(stock) => self.news.start(stock),
            Act::Choose(symbol) => self.choose(symbol),
            Act::Browse(address) => {
                if !crate::browse(ctx, &address) {
                    let title = tr!("브라우저에서 열 수 없음", "Cannot open in the browser").into();
                    let detail = tr!(
                        "웹 주소가 올바르지 않습니다.",
                        "The web address is not valid."
                    )
                    .into();
                    self.notices.add(ctx, Tone::Problem, title, detail);
                }
            }
            Act::Point(seen) => {
                self.open_question();
                self.question = self.question.take().map(|q| q.about(seen));
            }
            Act::Ask(dialog) => {
                self.open(dialog);
                self.dialog_from = sheet::clicked_place(ctx);
            }
            Act::Search => self.open_search(),
            Act::Find => self.open_finder(),
            Act::Check(draft) => {
                self.order.ask(draft.clone(), ctx.input(|i| i.time));
                self.service.send(Command::CheckOrder(draft));
            }
            Act::Explain(task) => self.explain(task),
            Act::Read(task) => self.read(task),
            Act::Tell(tone, title, detail) => self.notices.add(ctx, tone, title, detail),
            Act::Arrange(choices) => self.arrange(ctx, choices),
            Act::Restart => {
                self.again.set(true);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn refresh(&mut self, ctx: &Context) {
        self.refresh = Some(Refresh::new(ctx, &self.store));
        self.service.send(Command::Refresh);
        self.detail.ask_again();
        for command in self.looking.again(&self.store) {
            self.service.send(command);
        }
    }

    /// Nothing of this may stay when nobody looks at it any more, wherever the user has gone.
    fn look(&mut self) {
        let now = Looking::at(self.page, self.symbol.as_ref(), &self.store);
        let commands = self.looking.turn_to(now);
        if !commands.is_empty() {
            self.detail.forget();
            self.income.forget();
        }
        for command in commands {
            self.service.send(command);
        }
    }

    /// Follows what the user has chosen at once, and keeps it for the next time.
    fn arrange(&mut self, ctx: &Context, choices: Choices) {
        own::hide(choices.hides_money);
        ctx.request_repaint();
        let kept = self.dir.as_ref().map(|dir| choices.write(dir));
        self.choices = choices;
        if let Some(Err(why)) = kept {
            let title = tr!(
                "화면 설정을 저장하지 못했습니다",
                "Display settings could not be saved"
            )
            .into();
            let detail = trf!(
                "앱을 다시 켜면 이전 설정으로 보입니다. {why}",
                "The previous settings will be back after a restart. {why}"
            );
            self.notices.add(ctx, Tone::Problem, title, detail);
        }
    }

    fn explain(&mut self, task: AiTask) {
        self.asked += 1;
        // They may choose otherwise before they read the answer.
        let is_told = matches!(task, AiTask::Briefing | AiTask::Ask(..));
        if is_told && self.store.ai.shares_amounts {
            self.private.push(self.asked);
        }
        let job = AiJob {
            id: self.asked,
            task: task.clone(),
            asked: crate::now(),
            state: AiState::Working,
        };
        // The engine says so, too, but the button has to answer at once.
        self.store.apply(Event::Ai(job));
        self.service.send(Command::AskAi(self.asked, task));
    }

    /// Shows what the assistant has answered, at the place that it is about.
    fn read(&mut self, task: AiTask) {
        match &task {
            AiTask::Company(symbol) | AiTask::Filing(symbol, _) => {
                let symbol = symbol.clone();
                self.choose(symbol.clone());
                self.go(Page::Stock);
                self.stock.read(symbol, task);
            }
            AiTask::Briefing => {
                self.go(Page::News);
                self.news.brief();
            }
            AiTask::Ask(..) if self.dialog.is_none() => {
                self.open_question();
                self.question = self.question.take().map(|q| q.with(task));
            }
            // The conditions are taken over there.
            AiTask::Screen(_) => {
                self.market
                    .go(market::Part::Find, self.page == Page::Market);
                self.go(Page::Market);
            }
            AiTask::Ask(..) | AiTask::Rule(..) => {}
        }
    }

    /// The pages that have a tab.
    fn pages(&self) -> Vec<(Page, Icon, Phrase)> {
        let is_there = |page| self.trades || page != Page::Trade;
        let pages = PAGES.into_iter();
        pages.filter(|(page, ..)| is_there(*page)).collect()
    }

    fn go(&mut self, page: Page) {
        if matches!(page, Page::Stock | Page::Detail | Page::Trade) {
            self.choose_any();
        }
        self.page = page;
    }

    fn choose(&mut self, symbol: Symbol) {
        if self.symbol.as_ref() != Some(&symbol) {
            self.order.start_over(&symbol);
            self.stock.start_over();
            self.service.send(Command::Open(symbol.clone()));
            self.remember(&symbol);
            self.symbol = Some(symbol);
        }
    }

    /// The page of a stock is never empty if there is one that the user cares about. What
    /// they own comes first, and American stocks before Korean ones.
    fn choose_any(&mut self) {
        if self.symbol.is_some() {
            return;
        }
        let store = &self.store;
        let held = store.portfolio().into_iter().flat_map(|p| &p.holdings);
        let all: Vec<&Symbol> = held
            .map(|h| &h.symbol)
            .chain(&store.watched)
            .chain(store.notable.iter().map(|n| &n.symbol))
            .collect();
        let american = all.iter().find(|s| s.country() == Country::Us);
        if let Some(symbol) = american.or(all.first()) {
            self.choose((*symbol).clone());
        }
    }

    /// What was looked at last comes first when the search opens.
    fn remember(&mut self, symbol: &Symbol) {
        const MOST: usize = 8;
        self.recent.retain(|s| s != symbol);
        self.recent.insert(0, symbol.clone());
        self.recent.truncate(MOST);
    }

    fn open_question(&mut self) {
        if ai::is_on(&self.store) && self.dialog.is_none() && self.question.is_none() {
            self.put_away();
            let is_there = matches!(self.page, Page::Stock | Page::Detail | Page::Trade);
            self.question = Some(ask::State::new(self.symbol.clone(), is_there));
        }
    }

    /// Whether a sheet lies above the page.
    fn is_covered(&self) -> bool {
        self.dialog.is_some()
            || self.search.is_some()
            || self.finder.is_some()
            || self.question.is_some()
    }

    /// Everything that lies above the page without waiting for an answer.
    fn put_away(&mut self) {
        self.search = None;
        self.finder = None;
        self.question = None;
    }

    /// The same by the wish of the user, who sees it go.
    fn leave_sheet(&mut self, ctx: &Context) {
        if self.is_covered() {
            self.put_away();
            sheet::closed(ctx);
        }
    }

    fn open_search(&mut self) {
        if !self.is_covered() {
            // Where orders are made only the stock changes, not the page.
            let is_for_order = self.page == Page::Trade;
            self.search = Some(search::State::new(self.recent.clone(), is_for_order));
        }
    }

    /// Only on 상세, and not of a fund, which has no figures of its own.
    fn open_finder(&mut self) {
        let has_figures = |symbol| detail::has_more(&self.store, symbol);
        let is_there = self.page == Page::Detail && self.symbol.as_ref().is_some_and(has_figures);
        if is_there && !self.is_covered() {
            self.finder = Some(detail::find::State::new());
        }
    }

    /// Stops everything, from wherever the user is.
    fn stop_all(&mut self) {
        self.service.send(Command::StopAll);
        self.dialog = None;
        self.put_away();
    }

    /// Ctrl with a number opens that page. Ctrl+Tab goes to the next one, and with Shift to
    /// the previous one. The buttons at the side of a mouse, or Alt with an arrow, go back to where
    /// the user was and forward again, and Escape leads up from a page below another one. Ctrl+F
    /// or Ctrl+K finds a stock, and G alone a figure on 상세. Ctrl+J asks a question, Ctrl+H hides
    /// what the user has, and Ctrl with a comma opens the settings.
    fn keys(&mut self, ctx: &Context) {
        const NUMBERS: [Key; PAGES.len()] = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
        ];
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        if self.trades
            && self.store.has_live()
            && pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::X)
        {
            self.stop_all();
        }
        // Somebody may come up at any time. In a field these keys would delete a letter.
        if pressed(Modifiers::COMMAND, Key::H) {
            let hides_money = !self.choices.hides_money;
            self.arrange(
                ctx,
                Choices {
                    hides_money,
                    ..self.choices.clone()
                },
            );
        }
        if self.dialog.is_some() {
            return;
        }
        if pressed(Modifiers::COMMAND, Key::F) || pressed(Modifiers::COMMAND, Key::K) {
            let was_open = self.search.is_some();
            self.leave_sheet(ctx);
            if !was_open {
                self.open_search();
            }
        }
        if pressed(Modifiers::COMMAND, Key::J) {
            let was_open = self.question.is_some();
            self.leave_sheet(ctx);
            if !was_open {
                self.open_question();
            }
        }
        if pressed(Modifiers::COMMAND, Key::Comma) {
            self.leave_sheet(ctx);
            self.go(Page::Settings);
        }
        let is_clicked = |button| ctx.input(|i| i.pointer.button_pressed(button));
        let back =
            is_clicked(egui::PointerButton::Extra1) || pressed(Modifiers::ALT, Key::ArrowLeft);
        let forward =
            is_clicked(egui::PointerButton::Extra2) || pressed(Modifiers::ALT, Key::ArrowRight);
        if self.is_covered() {
            // What lies above the page is the last place.
            if back {
                self.leave_sheet(ctx);
            }
            return;
        }
        let place = match (back, forward) {
            (true, _) => self.places.back(),
            (_, true) => self.places.forward(),
            _ => None,
        };
        if let Some(place) = place {
            if let Some(symbol) = place.symbol {
                self.choose(symbol);
            }
            if let Some(spot) = place.news {
                self.news.go(spot, !back);
            }
            if let Some(part) = place.market {
                self.market.go(part, self.page == Page::Market);
            }
            self.go(place.page);
        }
        // One level up. A list that is open takes the keys for itself.
        let is_deeper = self.page != self.page.tab() && !Popup::is_any_open(ctx);
        if is_deeper && pressed(Modifiers::NONE, Key::Escape) {
            self.go(self.page.tab());
        }
        if is_deeper && self.page == Page::Detail && detail::find::is_called(ctx) {
            self.open_finder();
        }
        if pressed(Modifiers::NONE, Key::F5) || pressed(Modifiers::COMMAND, Key::R) {
            self.refresh(ctx);
        }
        let number = NUMBERS
            .iter()
            .position(|&key| pressed(Modifiers::COMMAND, key));
        let pages = self.pages();
        if let Some((page, ..)) = number.and_then(|index| pages.get(index)) {
            self.go(*page);
        }
        let back = pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab);
        if back || pressed(Modifiers::COMMAND, Key::Tab) {
            // To egui it is an ordinary Tab, which moves the focus.
            ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
            let present = pages.iter().position(|(page, ..)| *page == self.page.tab());
            let way = if back { pages.len() - 1 } else { 1 };
            self.go(pages[(present.unwrap_or(0) + way) % pages.len()].0);
        }
    }

    // --- A frame --------------------------------------------------------------

    fn show(&mut self, ctx: &Context) {
        /// Nothing fits into less, which would only give parts a negative size.
        const LEAST: f32 = 200.0;
        self.watch_animations(ctx);
        self.light(ctx);
        own::hide(self.choices.hides_money);
        self.poll(ctx);
        if ctx.content_rect().size().min_elem() < LEAST {
            return;
        }
        clicks::begin(ctx);
        let before = self.page;
        self.keys(ctx);
        let wanted = std::mem::replace(&mut self.page, before);
        let acts = CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| self.show_page(ui, wanted))
            .inner;
        for act in acts {
            self.act(ctx, act);
        }
        self.show_sheets(ctx);
        self.stop_above_sheets(ctx);
        let mut notices = std::mem::take(&mut self.notices);
        let wanted = notices.show(ctx, |task| self.is_read(task));
        self.notices = notices;
        if let Some(task) = wanted {
            self.read(task);
        }
        self.forget_read();
        if self.page != before {
            self.turn = Turn::between(before, self.page);
            spot::forget(ctx);
        }
        let (symbol, spot) = (self.symbol.as_ref(), self.news.spot());
        let place = Place::new(self.page, symbol, spot, self.market.part());
        self.places.visit(place);
        self.look();
        motion::fade(ctx, Order::Foreground);
    }

    fn forget_read(&mut self) {
        let mut unread = std::mem::take(&mut self.unread);
        unread.retain(|id| {
            let job = self.store.ai_jobs.iter().find(|job| job.id == *id);
            job.is_some_and(|job| !self.is_read(&job.task))
        });
        self.unread = unread;
    }

    /// The page and what floats above it.
    fn show_page(&mut self, ui: &mut Ui, wanted: Page) -> Vec<Act> {
        clicks::ignore_late(ui);
        let window = ui.max_rect();
        let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
        page::canvas(ui.painter(), window);
        let start = motion::painted(&ctx, layer);
        let mut acts = ui.scope(|ui| self.turn_to_page(ui, window)).inner;
        let end = motion::painted(&ctx, layer);
        motion::fade(&ctx, Order::Background);
        glass::capture(ui.painter());
        let before = self.page;
        let mut page = wanted;
        // What leads to another page is like a click on its tab.
        acts.retain(|act| match act {
            Act::Go(next) => {
                page = *next;
                false
            }
            Act::News(_) => {
                page = Page::News;
                true
            }
            _ => true,
        });
        self.bar(ui, window, &mut page);
        if page != before {
            // It belongs to the page that goes.
            Popup::close_all(&ctx);
            let picture = Picture::of(&ctx, layer, start..end);
            Turn::between(before, page).leave(&ctx, window, picture);
            self.go(page);
            ctx.request_repaint();
        }
        acts
    }

    /// A page that has just been opened comes from the side where its tab is, or from below the
    /// one that it belongs to.
    fn turn_to_page(&mut self, ui: &mut Ui, window: Rect) -> Vec<Act> {
        let t = motion::appear(ui.ctx(), Id::new(("page", self.page)), Spring::SMOOTH);
        let way = self.turn.coming(window, t);
        ui.multiply_opacity(motion::clear(t));
        let mut cx = Cx {
            store: &self.store,
            trades: self.trades,
            choices: &self.choices,
            private: &self.private,
            now: crate::now(),
            acts: Vec::new(),
        };
        let symbol = self.symbol.as_ref();
        let refresh = self.refresh.as_ref();
        motion::moved(ui, way, |ui| match self.page {
            Page::Home => home::show(ui, &mut cx, refresh, window),
            Page::Account => account::show(ui, &mut cx, &mut self.account, refresh, window),
            Page::Income => {
                let in_dollars = &mut self.account.in_dollars;
                income::show(ui, &mut cx, &mut self.income, in_dollars, window);
            }
            Page::Stock => stock::show(ui, &mut cx, &mut self.stock, symbol, window),
            Page::Detail => detail::show(ui, &mut cx, &mut self.detail, symbol, window),
            Page::Trade => {
                trade::show(
                    ui,
                    &mut cx,
                    &mut self.trade,
                    &mut self.order,
                    symbol,
                    window,
                );
            }
            Page::Market => market::show(ui, &mut cx, &mut self.market, window),
            Page::News => news::show(ui, &mut cx, &mut self.news, window),
            Page::Settings => settings::show(ui, &mut cx, &mut self.settings, window),
        });
        cx.acts
    }

    fn bar(&mut self, ui: &mut Ui, window: Rect, page: &mut Page) {
        let asking = ai::is_on(&self.store).then(|| {
            let mut jobs = self.store.ai_jobs.iter();
            let working = jobs.rfind(|job| job.state == AiState::Working);
            chrome::Asking {
                seconds: working.map(|job| ai::seconds(ui.ctx(), crate::now(), job)),
                is_unread: !self.unread.is_empty(),
            }
        });
        let count = 1 + usize::from(asking.is_some());
        let pages = self.pages();
        let [mode, tabs, tools] = chrome::places(window, pages.len(), count);
        let mut tab = page.tab();
        if chrome::tab_bar(ui, tabs, &mut tab, &pages) {
            *page = tab;
        }
        if self.trades {
            self.mode(ui, mode);
        } else {
            let ([state, _], _) = self.connection();
            let state = state.trim_start_matches(tr!("토스증권 ", "Toss Securities "));
            if chrome::broker_end(ui, mode, self.store.link(Source::Toss), state).clicked() {
                *page = Page::Settings;
            }
        }
        let tools = chrome::tool_bar(ui, tools, asking.as_ref());
        self.search_place = tools.search.rect;
        if tools.search.clicked() {
            self.open_search();
        }
        if let Some(question) = tools.question {
            self.question_place = question.rect;
            if question.clicked() {
                self.open_question();
            }
        }
    }

    fn mode(&mut self, ui: &mut Ui, place: Rect) {
        let is_live = self.store.mode == TradeMode::Live;
        let (state, is_broken) = self.connection();
        let mode = Mode {
            is_live,
            state: [&state[0], &state[1]],
            is_broken,
            can_stop: self.store.has_live(),
        };
        let (pressed, response) = chrome::mode_end(ui, place, &mode);
        self.stop_place = pressed.stop_place;
        if pressed.stop {
            self.stop_all();
        } else if pressed.is_mode {
            self.open(Dialog::Mode);
            self.dialog_from = Some(response.rect);
        }
    }

    /// The account or what is wrong with the connection, in a few words and in even fewer.
    fn connection(&self) -> ([String; 2], bool) {
        let store = &self.store;
        let account = store
            .accounts
            .iter()
            .find(|account| Some(account.id) == store.account);
        let broker = |state: &str| {
            [
                trf!("토스증권 {state}", "Toss Securities {state}"),
                state.into(),
            ]
        };
        match store.link(Source::Toss) {
            Link::Missing => {
                let is_sample = |q: &vs_core::Quote| q.origin == Origin::Sample;
                let state = if store.quotes.values().any(is_sample) {
                    [
                        tr!("예시 시세 · 연결 전", "Sample quotes · not connected").into(),
                        tr!("예시 시세", "Sample quotes").into(),
                    ]
                } else {
                    broker(tr!("연결 전", "not connected"))
                };
                (state, false)
            }
            Link::Connecting => (broker(tr!("연결 중", "connecting")), false),
            Link::Connected => match account {
                Some(account) => (broker(&account.label), false),
                None => (broker(tr!("연결됨", "connected")), false),
            },
            Link::Failed(_) => (broker(tr!("연결 안 됨", "connection failed")), true),
        }
    }

    /// The button that ends live trading stays in reach while a sheet covers the rest.
    fn stop_above_sheets(&mut self, ctx: &Context) {
        let is_covered = self.trades && self.is_covered();
        let Some(place) = self.stop_place.filter(|_| is_covered) else {
            return;
        };
        let shown = egui::Area::new(Id::new("stop above"))
            .order(Order::Tooltip)
            // The button has the focus, not the place around it.
            .sense(Sense::hover())
            .fixed_pos(place.min)
            .fade_in(false)
            .show(ctx, |ui| {
                let is_live = self.store.mode == TradeMode::Live;
                chrome::stop_above(ui, is_live).clicked()
            });
        if shown.inner {
            self.stop_all();
            sheet::closed(ctx);
        }
    }

    fn show_sheets(&mut self, ctx: &Context) {
        sheet::dim(ctx, self.is_covered());
        let mut cx = Cx {
            store: &self.store,
            trades: self.trades,
            choices: &self.choices,
            private: &self.private,
            now: crate::now(),
            acts: Vec::new(),
        };
        if let Some(mut state) = self.search.take() {
            if search::show(ctx, &mut cx, &mut state, self.search_place) {
                self.search = Some(state);
            } else {
                sheet::closed(ctx);
            }
        }
        if let Some(mut state) = self.finder.take() {
            // A message may have led to another page.
            let symbol = self.symbol.as_ref().filter(|_| self.page == Page::Detail);
            let page = &mut self.detail;
            let stays =
                symbol.is_some_and(|symbol| detail::find::show(ctx, &cx, &mut state, page, symbol));
            if stays {
                self.finder = Some(state);
            } else {
                sheet::closed(ctx);
            }
        }
        if let Some(mut state) = self.question.take() {
            if ask::show(ctx, &mut cx, &mut state, &self.unread, self.question_place) {
                self.question = Some(state);
            } else {
                sheet::closed(ctx);
            }
        }
        if let Some(mut dialog) = self.dialog.take() {
            let is_new = std::mem::take(&mut self.dialog_is_new);
            let from = self.dialog_from;
            // Nobody may confirm what they can't read.
            let stays = own::in_full(|| match &mut dialog {
                Dialog::Ticket(state) => ticket::show(ctx, &mut cx, state, is_new, from),
                Dialog::Rule(editor) => rules::edit(ctx, &mut cx, editor, is_new, from),
                Dialog::ResumeRule { id, proposal } => {
                    rules::resume(ctx, &mut cx, (id, proposal), is_new, from)
                }
                other => settings::ask(ctx, &mut cx, other, is_new, from),
            });
            if stays {
                self.dialog = Some(dialog);
            } else {
                sheet::closed(ctx);
                self.order.forget_question();
            }
        }
        let acts = cx.acts;
        for act in acts {
            self.act(ctx, act);
        }
    }

    /// The colors of this frame. By day and by night they are others, and change softly.
    fn light(&self, ctx: &Context) {
        let is_dark = self.choices.appearance.is_dark(ctx.system_theme());
        let night = motion::on(ctx, Id::new("night"), is_dark, Spring::SMOOTH);
        theme::wear(ctx, theme::between(night));
    }

    /// Nothing moves when the user has turned that off in Windows.
    fn watch_animations(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        if now < self.animations_at && self.still.is_none() {
            return;
        }
        self.animations_at = now + ANIMATIONS_INTERVAL;
        let is_still = self.still.unwrap_or_else(|| !crate::has_animations());
        if is_still != motion::is_still(ctx) {
            motion::set_still(ctx, is_still);
            ctx.all_styles_mut(|style| theme::animate(style, !is_still));
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.show(ctx);
        // Windows gives it letters of its own liking whenever it changes itself.
        let title_bar = Some((theme::canvas_top(), ctx.system_theme()));
        if self.title_bar != title_bar {
            self.title_bar = title_bar;
            crate::dress(frame);
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let (Some(gl), Some(glass)) = (gl, &self.glass) {
            glass.destroy(gl);
        }
    }
}

/// The words for buying and selling, in the kind of money that is used.
pub(crate) fn order_name(mode: TradeMode, side: Side) -> String {
    let side = crate::format::side(side);
    let side = match is_english() {
        true => side.to_lowercase(),
        false => side.into(),
    };
    match mode {
        TradeMode::Paper => trf!("모의 {side}", "Paper {side}"),
        TradeMode::Live => trf!("실제 {side}", "Live {side}"),
    }
}
