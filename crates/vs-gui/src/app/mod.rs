//! The state of the app, and the order of what happens in a frame.

mod figures;
mod home;
mod news;
mod notices;
mod order;
mod rules;
mod search;
mod settings;
mod stock;
#[cfg(test)]
mod tests;
mod ticket;
mod timeline;
mod trade;

use std::sync::Arc;

use eframe::egui::{
    self, CentralPanel, Context, FocusDirection, Frame, Id, Key, Modifiers, Order, Popup, Rect, Ui,
    emath::TSTransform, vec2,
};
use vs_core::{
    Command, Country, Event, Link, OrderDraft, Origin, Service, Side, Source, Store, Symbol, Time,
    Tone, TradeMode,
};

use crate::theme;
use crate::ui::chrome::{self, Mode};
use crate::ui::clicks;
use crate::ui::glass::{self, Glass};
use crate::ui::icons::Icon;
use crate::ui::motion::{self, Picture, Spring};
use crate::ui::page;
use crate::ui::sheet;

/// Seconds between two looks at whether Windows wants to see animations.
const ANIMATIONS_INTERVAL: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Home,
    Stock,
    Trade,
    News,
    Settings,
}

const PAGES: [(Page, Icon, &str); 5] = [
    (Page::Home, Icon::Home, "홈"),
    (Page::Stock, Icon::Stock, "종목"),
    (Page::Trade, Icon::Trade, "매매"),
    (Page::News, Icon::News, "뉴스"),
    (Page::Settings, Icon::Gear, "설정"),
];

/// What a part of the screen wants to happen. It is done after the frame has been laid
/// out, so a page only reads the store.
pub(crate) enum Act {
    Send(Command),
    Go(Page),
    /// Shows a stock on its page.
    Open(Symbol),
    /// Only makes it the one that orders are about.
    Choose(Symbol),
    /// Opens an address in the browser.
    Browse(String),
    Ask(Dialog),
    Search,
    /// Asks the engine to check an order. Its ticket opens a sheet.
    Check(OrderDraft),
    Tell(Tone, String, String),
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
        text: String,
    },
    ResetPaper,
    ForgetToss,
    ForgetDart,
}

/// What a part of the screen works with.
pub(crate) struct Cx<'a> {
    pub store: &'a Store,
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

pub struct App {
    service: Box<dyn Service>,
    store: Store,
    page: Page,
    /// The side that the page comes from, 1 is the right one.
    turn: f32,
    /// The stock that the page and the order panel are about.
    symbol: Option<Symbol>,
    /// The latest ones first.
    recent: Vec<Symbol>,
    home: home::State,
    stock: stock::State,
    order: order::State,
    trade: trade::State,
    news: news::State,
    settings: settings::State,
    search: Option<search::State>,
    dialog: Option<Dialog>,
    dialog_is_new: bool,
    /// The place of what has opened it.
    dialog_from: Option<Rect>,
    search_place: Rect,
    stop_place: Option<Rect>,
    notices: notices::Notices,
    /// Missing when the graphics card cannot do it.
    glass: Option<Arc<Glass>>,
    /// When to ask again whether anything may move.
    animations_at: f64,
    /// For tests and pictures. Otherwise Windows decides.
    still: Option<bool>,
}

impl App {
    /// `service` is the engine. It wakes the window with `Context::request_repaint` when it
    /// has something to say.
    pub fn new(cc: &eframe::CreationContext<'_>, service: Box<dyn Service>) -> Self {
        theme::apply(&cc.egui_ctx);
        let mut app = Self::with_service(service);
        if let Some(gl) = &cc.gl {
            match Glass::install(&cc.egui_ctx, egui::ViewportId::ROOT, gl) {
                Ok(glass) => app.glass = Some(glass),
                Err(why) => eprintln!("glass is opaque: {why}"),
            }
        }
        #[cfg(windows)]
        crate::platform::dress(cc);
        app
    }

    /// Without what belongs to a real window.
    fn with_service(service: Box<dyn Service>) -> Self {
        Self {
            service,
            store: Store::default(),
            page: Page::Home,
            turn: 0.0,
            symbol: None,
            recent: Vec::new(),
            home: home::State::default(),
            stock: stock::State::default(),
            order: order::State::default(),
            trade: trade::State::default(),
            news: news::State::default(),
            settings: settings::State::default(),
            search: None,
            dialog: None,
            dialog_is_new: false,
            dialog_from: None,
            search_place: Rect::NOTHING,
            stop_place: None,
            notices: notices::Notices::default(),
            glass: None,
            animations_at: 0.0,
            still: None,
        }
    }

    // --- What the engine says -------------------------------------------------

    fn poll(&mut self, ctx: &Context) {
        for event in self.service.poll() {
            let mode = self.store.mode;
            match self.store.apply(event) {
                Some(Event::Ticket(ticket)) => self.show_ticket(*ticket),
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

    /// Nothing that was prepared for one kind of money may be used with the other.
    fn mode_changed(&mut self) {
        self.order.is_checking = false;
        if matches!(
            self.dialog,
            Some(Dialog::Ticket(_) | Dialog::Mode | Dialog::Rule(_) | Dialog::ResumeRule { .. })
        ) {
            self.dialog = None;
        }
    }

    fn show_ticket(&mut self, ticket: vs_core::Ticket) {
        self.order.is_checking = false;
        // It may have come after the user changed something.
        if ticket.mode != self.store.mode {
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

    fn open(&mut self, dialog: Dialog) {
        self.search = None;
        self.dialog = Some(dialog);
        self.dialog_is_new = true;
        self.dialog_from = None;
    }

    // --- What the user wants --------------------------------------------------

    fn act(&mut self, ctx: &Context, act: Act) {
        match act {
            Act::Send(command) => {
                if matches!(command, Command::ConfirmOrder(_)) {
                    self.order.forget_size();
                }
                self.service.send(command);
            }
            Act::Go(page) => self.go(page),
            Act::Open(symbol) => {
                self.choose(symbol);
                self.go(Page::Stock);
            }
            Act::Choose(symbol) => self.choose(symbol),
            Act::Browse(address) => {
                if !crate::browse(ctx, &address) {
                    let title = "브라우저에서 열 수 없음".into();
                    let detail = "웹 주소가 올바르지 않습니다.".into();
                    self.notices.add(ctx, Tone::Problem, title, detail);
                }
            }
            Act::Ask(dialog) => {
                self.open(dialog);
                self.dialog_from = sheet::clicked_place(ctx);
            }
            Act::Search => self.open_search(),
            Act::Check(draft) => {
                self.order.is_checking = true;
                self.order.asked_at = ctx.input(|i| i.time);
                self.service.send(Command::CheckOrder(draft));
            }
            Act::Tell(tone, title, detail) => self.notices.add(ctx, tone, title, detail),
        }
    }

    fn go(&mut self, page: Page) {
        if page == Page::Stock || page == Page::Trade {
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

    fn open_search(&mut self) {
        if self.dialog.is_none() && self.search.is_none() {
            // Where orders are made only the stock changes, not the page.
            let is_for_order = self.page == Page::Trade;
            self.search = Some(search::State::new(self.recent.clone(), is_for_order));
        }
    }

    /// Stops everything, from wherever the user is.
    fn stop_all(&mut self) {
        self.service.send(Command::StopAll);
        self.dialog = None;
        self.search = None;
    }

    /// Ctrl with a number opens that page. Ctrl+Tab goes to the next one, and with Shift to
    /// the previous one.
    fn keys(&mut self, ctx: &Context) {
        const NUMBERS: [Key; 5] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5];
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        if self.store.mode == TradeMode::Live
            && pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::X)
        {
            self.stop_all();
        }
        if self.dialog.is_some() {
            return;
        }
        if pressed(Modifiers::COMMAND, Key::K) {
            match self.search.take() {
                Some(_) => sheet::closed(ctx),
                None => self.open_search(),
            }
        }
        if self.search.is_some() {
            return;
        }
        if pressed(Modifiers::NONE, Key::F5) || pressed(Modifiers::COMMAND, Key::R) {
            self.service.send(Command::Refresh);
        }
        let number = NUMBERS
            .iter()
            .position(|&key| pressed(Modifiers::COMMAND, key));
        if let Some(index) = number {
            self.go(PAGES[index].0);
        }
        let back = pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab);
        if back || pressed(Modifiers::COMMAND, Key::Tab) {
            // To egui it is an ordinary Tab, which moves the focus.
            ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
            let present = PAGES.iter().position(|(page, ..)| *page == self.page);
            let way = if back { PAGES.len() - 1 } else { 1 };
            self.go(PAGES[(present.unwrap_or(0) + way) % PAGES.len()].0);
        }
    }

    // --- A frame --------------------------------------------------------------

    fn show(&mut self, ctx: &Context) {
        self.watch_animations(ctx);
        self.poll(ctx);
        clicks::begin(ctx);
        let before = self.page;
        self.keys(ctx);
        let wanted = std::mem::replace(&mut self.page, before);
        let acts = CentralPanel::default()
            .frame(Frame::NONE.fill(theme::CANVAS))
            .show(ctx, |ui| self.show_page(ui, wanted))
            .inner;
        for act in acts {
            self.act(ctx, act);
        }
        self.show_sheets(ctx);
        self.stop_above_sheets(ctx);
        self.notices.show(ctx);
        motion::fade(ctx, Order::Foreground);
    }

    /// The page and what floats above it.
    fn show_page(&mut self, ui: &mut Ui, wanted: Page) -> Vec<Act> {
        clicks::ignore_late(ui);
        let window = ui.max_rect();
        let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
        let shapes = || ctx.graphics(|g| g.get(layer).map_or(0, |list| list.next_idx().0));
        page::canvas(ui.painter(), window);
        let start = shapes();
        let acts = ui.scope(|ui| self.turn_to_page(ui, window)).inner;
        let end = shapes();
        motion::fade(&ctx, Order::Background);
        glass::capture(ui.painter());
        let before = self.page;
        let mut page = wanted;
        self.bar(ui, window, &mut page);
        if page != before {
            // It belongs to the page that goes.
            Popup::close_all(&ctx);
            motion::leave(&ctx, Picture::of(&ctx, layer, start..end));
            self.turn = if page as u8 > before as u8 { 1.0 } else { -1.0 };
            self.go(page);
            ctx.request_repaint();
        }
        acts
    }

    /// A page that has just been opened comes from the side where its tab is.
    fn turn_to_page(&mut self, ui: &mut Ui, window: Rect) -> Vec<Act> {
        const WAY: f32 = 24.0;
        let t = motion::appear(ui.ctx(), Id::new(("page", self.page)), Spring::SMOOTH);
        let way = TSTransform::from_translation(vec2(self.turn * WAY * (1.0 - t), 0.0));
        // The other one goes first.
        ui.multiply_opacity(((t - 0.12) / 0.7).clamp(0.0, 1.0));
        let mut cx = Cx {
            store: &self.store,
            now: crate::now(),
            acts: Vec::new(),
        };
        let symbol = self.symbol.as_ref();
        motion::moved(ui, way, |ui| match self.page {
            Page::Home => home::show(ui, &mut cx, &mut self.home, window),
            Page::Stock => {
                stock::show(
                    ui,
                    &mut cx,
                    &mut self.stock,
                    &mut self.order,
                    symbol,
                    window,
                );
            }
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
            Page::News => news::show(ui, &mut cx, &mut self.news, window),
            Page::Settings => settings::show(ui, &mut cx, &mut self.settings, window),
        });
        cx.acts
    }

    fn bar(&mut self, ui: &mut Ui, window: Rect, page: &mut Page) {
        let [mode, tabs, search] = chrome::places(window, PAGES.len());
        chrome::tab_bar(ui, tabs, page, &PAGES);
        self.mode(ui, mode);
        self.search_place = search;
        let response = chrome::search_end(ui, search);
        if response.clicked() {
            self.open_search();
        }
        chrome::live_edge(ui, window, self.store.mode == TradeMode::Live);
    }

    fn mode(&mut self, ui: &mut Ui, place: Rect) {
        let is_live = self.store.mode == TradeMode::Live;
        let (state, is_broken) = self.connection();
        let mode = Mode {
            is_live,
            state: &state,
            is_broken,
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

    /// The account and whether it can be reached, in a few words.
    fn connection(&self) -> (String, bool) {
        let store = &self.store;
        let account = store
            .accounts
            .iter()
            .find(|account| Some(account.id) == store.account);
        match store.link(Source::Toss) {
            Link::Missing => {
                let is_sample = |q: &vs_core::Quote| q.origin == Origin::Sample;
                let text = if store.quotes.values().any(is_sample) {
                    "예시 시세 · 연결 전"
                } else {
                    "토스증권 연결 전"
                };
                (text.into(), false)
            }
            Link::Connecting => ("토스증권 연결 중".into(), false),
            Link::Connected => match account {
                Some(account) => (format!("토스증권 {}", account.label), false),
                None => ("토스증권 연결됨".into(), false),
            },
            Link::Failed(_) => ("토스증권 연결 안 됨".into(), true),
        }
    }

    /// The button that ends live trading stays in reach while a sheet covers the rest.
    fn stop_above_sheets(&mut self, ctx: &Context) {
        let is_covered = self.dialog.is_some() || self.search.is_some();
        let Some(place) = self.stop_place.filter(|_| is_covered) else {
            return;
        };
        let shown = egui::Area::new(Id::new("stop above"))
            .order(Order::Tooltip)
            .fixed_pos(place.min)
            .fade_in(false)
            .show(ctx, |ui| chrome::stop_button().show(ui).clicked());
        if shown.inner {
            self.stop_all();
            sheet::closed(ctx);
        }
    }

    fn show_sheets(&mut self, ctx: &Context) {
        let is_open = self.dialog.is_some() || self.search.is_some();
        sheet::dim(ctx, is_open);
        let mut cx = Cx {
            store: &self.store,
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
        if let Some(mut dialog) = self.dialog.take() {
            let is_new = std::mem::take(&mut self.dialog_is_new);
            let from = self.dialog_from;
            let stays = match &mut dialog {
                Dialog::Ticket(state) => ticket::show(ctx, &mut cx, state, is_new, from),
                Dialog::Rule(editor) => rules::edit(ctx, &mut cx, editor, is_new, from),
                other => settings::ask(ctx, &mut cx, other, is_new, from),
            };
            if stays {
                self.dialog = Some(dialog);
            } else {
                sheet::closed(ctx);
            }
        }
        let acts = cx.acts;
        for act in acts {
            self.act(ctx, act);
        }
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
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.show(ctx);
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
    match mode {
        TradeMode::Paper => format!("모의 {side}"),
        TradeMode::Live => format!("실제 {side}"),
    }
}
