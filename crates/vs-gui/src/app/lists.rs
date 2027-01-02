//! Stocks by country in the order that the user gives them: by pulling a stock, or a whole
//! country by its name, to another place, or with Alt and an arrow.
//!
//! A stock stays with its country. While something is held the list is as it was when that was
//! taken, whatever prices do in the meantime, and nothing changes before it is let go.

use eframe::egui::style::ScrollAnimation;
use eframe::egui::{
    Align2, Context, CornerRadius, CursorIcon, FocusDirection, Id, Key, Modifiers, PointerButton,
    Pos2, Rangef, Rect, Response, Sense, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{Country, Symbol, put_in_order, tr, trf};

use crate::theme;
use crate::ui::chrome;
use crate::ui::clicks;
use crate::ui::glass::{self, Look};
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::menus;
use crate::ui::motion::{self, Spring};
use crate::ui::page::ROW_INSET;
use crate::ui::text;
use crate::ui::widgets::{Touch, focus_ring};

/// The line with the name of a country above its stocks.
const LINE: f32 = 28.0;
/// How far the middle of the name is above them. It is nearer to its own than to the others.
const ABOVE: f32 = 12.0;
/// Of its letters.
const NAME: f32 = 13.5;
/// From the words of what can be moved to the middle of the sign that says so, and to the end
/// of the light around both.
const TO_GRIP: f32 = 9.0;
const TO_END: f32 = 17.0;

pub(super) struct List<'a> {
    /// Those of a country are in their order already.
    pub stocks: &'a [(Country, &'a Symbol)],
    pub korea_first: bool,
    /// Of a row.
    pub height: f32,
    pub names: Names,
}

/// Where the names of the countries stand.
#[derive(Clone, Copy)]
pub(super) enum Names {
    /// In front of the first stock of each, in a column of that width.
    Beside(f32),
    /// Above the stocks of each, if there is more than one. The first of them may have a place
    /// next to the title of the list, and takes no line then.
    Above(Option<Pos2>),
}

pub(super) struct Shown {
    /// What can be clicked. Nothing while something is held.
    pub rows: Vec<(Symbol, Response)>,
    pub change: Option<Change>,
}

/// What the user wants.
pub(super) enum Change {
    Stock(Step),
    KoreaFirst(bool),
}

/// A stock goes right before or behind another one.
pub(super) struct Step {
    moved: Symbol,
    beside: Symbol,
    is_before: bool,
    /// The list as the user has seen it.
    seen: Vec<Symbol>,
}

impl Step {
    /// Nothing else moves, also not what the list on screen doesn't have at the moment. What the
    /// order didn't know yet stays where the user has seen it.
    pub fn take(self, order: &mut Vec<Symbol>) {
        for symbol in self.seen {
            if !order.contains(&symbol) {
                order.push(symbol);
            }
        }
        order.retain(|symbol| *symbol != self.moved);
        let at = order.iter().position(|symbol| *symbol == self.beside);
        let at = at.map_or(order.len(), |at| at + usize::from(!self.is_before));
        order.insert(at, self.moved);
    }
}

pub(super) fn country_name(country: Country) -> &'static str {
    match country {
        Country::Us => tr!("미국", "US"),
        Country::Kr => tr!("국내", "Korea"),
    }
}

/// What can be moved.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Part {
    Stock(Symbol),
    Country(Country),
}

impl Part {
    /// Whether another one of that country goes along with it.
    fn takes(&self, part: &Part, country: Country) -> bool {
        self == part || *self == Self::Country(country)
    }
}

/// A country and its stocks. Heights are below the top of the list.
struct Block<'a> {
    country: Country,
    stocks: Vec<&'a Symbol>,
    top: f32,
    /// Where the middle of the left end of its name is.
    name: Vec2,
    /// Where its first stock begins.
    first: f32,
    end: f32,
}

impl Block<'_> {
    fn index(&self, stock: &Symbol) -> Option<usize> {
        self.stocks.iter().position(|symbol| *symbol == stock)
    }
}

impl<'a> List<'a> {
    /// What is held has its new place already, and while that is a country every name has a line
    /// of its own.
    fn blocks(&self, hold: Option<&Hold>, origin: Pos2) -> Vec<Block<'a>> {
        let mut stocks = self.stocks.to_vec();
        if let Some(hold) = hold {
            put_in_order(&mut stocks, &hold.order, |(_, symbol)| symbol);
        }
        let mut both = [Country::Us, Country::Kr];
        if hold.map_or(self.korea_first, |hold| hold.korea_first) {
            both.reverse();
        }
        let of = |country: Country| {
            let own = stocks.iter().filter(move |(of, _)| *of == country);
            own.map(|(_, symbol)| *symbol).collect()
        };
        let blocks = both.map(|country| Block {
            country,
            stocks: of(country),
            top: 0.0,
            name: Vec2::ZERO,
            first: 0.0,
            end: 0.0,
        });
        let mut blocks: Vec<Block> = blocks.into_iter().collect();
        blocks.retain(|block| !block.stocks.is_empty());
        if let Some(hold) = hold {
            hold.put(&mut blocks);
        }
        let is_named = blocks.len() > 1;
        let is_open = hold.is_some_and(|hold| matches!(hold.part, Part::Country(_)));
        let mut top = 0.0;
        for (i, block) in blocks.iter_mut().enumerate() {
            let (line, name) = match self.names {
                Names::Beside(_) => (0.0, vec2(0.0, self.height / 2.0)),
                Names::Above(_) if !is_named => (0.0, Vec2::ZERO),
                Names::Above(Some(at)) if i == 0 && !is_open => (0.0, at - origin),
                Names::Above(_) => (LINE, vec2(0.0, LINE - ABOVE)),
            };
            block.top = top;
            block.name = name + vec2(0.0, top);
            block.first = top + line;
            block.end = block.first + block.stocks.len() as f32 * self.height;
            top = block.end;
        }
        blocks
    }

    /// From the left end of the list to the name of a stock.
    fn inset(&self) -> f32 {
        match self.names {
            Names::Beside(width) => width,
            Names::Above(_) => 0.0,
        }
    }
}

/// What the pointer has taken.
#[derive(Clone)]
struct Hold {
    part: Part,
    /// What egui knows it by.
    handle: Id,
    /// The list at that time.
    order: Vec<Symbol>,
    korea_first: bool,
    /// Which one of its kind it was, and which one it would be now.
    from: usize,
    to: usize,
    /// From its upper edge to where the pointer was pressed, and where that is in the window.
    grip: f32,
    start: f32,
    /// How far it is from its place. It waits there while the pointer is outside of the window.
    away: Option<f32>,
    /// The pointer had it in the last frame, too. Otherwise it is still on its way there.
    is_near: bool,
}

/// How far something goes along with the pointer that could go no farther.
fn within_reach(at: f32, reach: Rangef) -> f32 {
    const MOST: f32 = 5.0;
    let beyond = at - at.clamp(reach.min, reach.max.max(reach.min));
    at - beyond + MOST * beyond / (beyond.abs() + 3.0 * MOST)
}

impl Hold {
    fn take(scene: &Scene, piece: &Piece, handle: Id, pointer: Pos2) -> Self {
        let (list, blocks) = (scene.list, &scene.blocks);
        // The line of a name may only open now.
        let (from, above) = match (&piece.part, list.names) {
            (Part::Stock(symbol), _) => (blocks.iter().find_map(|b| b.index(symbol)), 0.0),
            (Part::Country(country), names) => {
                let from = blocks.iter().position(|block| block.country == *country);
                let above = match names {
                    Names::Beside(_) => list.height / 2.0,
                    Names::Above(_) => LINE - ABOVE,
                };
                (from, above)
            }
        };
        let from = from.unwrap_or(0);
        Self {
            part: piece.part.clone(),
            handle,
            order: scene.order(),
            korea_first: blocks.first().is_some_and(|b| b.country == Country::Kr),
            from,
            to: from,
            grip: pointer.y - piece.place.top() + above,
            start: pointer.y,
            away: None,
            is_near: false,
        }
    }

    /// Goes along with the pointer. Returns whether that still has it. What it has let go stays
    /// where it is by then, and anything else that ends it puts it back.
    fn look(&mut self, ui: &Ui, list: &List, origin: Pos2) -> bool {
        let ctx = ui.ctx();
        let (at, is_let_go, is_left) = ui.input(|i| {
            let at = i.pointer.latest_pos();
            let is_let_go = i.pointer.button_released(PointerButton::Primary);
            // A finger is gone as soon as it lets go.
            let is_lost = at.is_none() && !is_let_go;
            let is_left = is_lost || !i.focused || i.key_pressed(Key::Escape);
            (at, is_let_go, is_left)
        });
        let has_changed = list.stocks.len() < self.order.len();
        let is_covered = !ctx.memory(|memory| memory.is_above_modal_layer(ui.layer_id()));
        let is_taken = !is_let_go && ctx.dragged_id() != Some(self.handle);
        let is_ended = is_left || has_changed || is_covered || is_taken;

        let was_near = self.away.is_some();
        let is_outside = at.is_some_and(|at| !ctx.content_rect().contains(at));
        if is_ended || is_outside {
            self.to = self.from;
            self.away = None;
        } else if let Some(at) = at {
            self.away = Some(self.follow(list, at.y - origin.y));
        }
        self.is_near = was_near && self.away.is_some();
        !is_ended && !is_let_go
    }

    /// Takes the place for which the pointer is near enough, that far below the top of the list.
    /// Returns how far it is from there.
    fn follow(&mut self, list: &List, pointer: f32) -> f32 {
        let blocks = list.blocks(Some(self), Pos2::ZERO);
        let wanted = pointer - self.grip;
        match &self.part {
            Part::Stock(symbol) => {
                let block = blocks.iter().find(|block| block.index(symbol).is_some());
                let Some(block) = block else { return 0.0 };
                let last = block.end - list.height;
                let top = within_reach(wanted, Rangef::new(block.first, last)) - block.first;
                let way = top / list.height;
                // A little beyond the middle, where the others would go to and fro otherwise.
                if (way - self.to as f32).abs() > 0.56 {
                    self.to = (way.round().max(0.0) as usize).min(block.stocks.len() - 1);
                }
                top - self.to as f32 * list.height
            }
            Part::Country(country) => {
                /// It need not go past half of a long list.
                const ENOUGH: f32 = 130.0;
                let other = blocks.iter().find(|block| block.country != *country);
                let other = other.map_or(0.0, |block| block.end - block.top);
                let place = |index: usize| index as f32 * other;
                let top = within_reach(wanted, Rangef::new(0.0, other));
                let way = (top - place(self.from)).abs();
                let has_gone = self.to != self.from;
                let enough = (other / 2.0).min(ENOUGH) + if has_gone { -3.0 } else { 3.0 };
                self.to = match way > enough {
                    true => 1 - self.from,
                    false => self.from,
                };
                top - place(self.to)
            }
        }
    }

    fn put(&self, blocks: &mut Vec<Block>) {
        match &self.part {
            Part::Stock(symbol) => {
                for block in blocks {
                    if let Some(at) = block.index(symbol) {
                        let stock = block.stocks.remove(at);
                        block.stocks.insert(self.to.min(block.stocks.len()), stock);
                    }
                }
            }
            Part::Country(_) if self.to != self.from => blocks.reverse(),
            Part::Country(_) => {}
        }
    }

    /// What it comes to where it has been let go.
    fn change(&self, blocks: &[Block]) -> Option<Change> {
        if self.to == self.from {
            return None;
        }
        let Part::Stock(moved) = &self.part else {
            return Some(Change::KoreaFirst(!self.korea_first));
        };
        let block = blocks.iter().find(|block| block.index(moved).is_some())?;
        let is_before = self.to < self.from;
        let beside = match is_before {
            true => self.to + 1,
            false => self.to.checked_sub(1)?,
        };
        Some(Change::Stock(Step {
            moved: moved.clone(),
            beside: (*block.stocks.get(beside)?).clone(),
            is_before,
            seen: self.order.clone(),
        }))
    }
}

/// Where the pointer and the focus were when something was moved.
#[derive(Clone, Copy)]
struct Rested {
    pointer: Option<Pos2>,
    focus: Option<Id>,
}

impl Rested {
    fn now(ctx: &Context) -> Self {
        Self {
            pointer: ctx.input(|i| i.pointer.latest_pos()),
            focus: ctx.memory(|memory| memory.focused()),
        }
    }

    fn is_still(&self, now: &Self) -> bool {
        let is_there = match (self.pointer, now.pointer) {
            (Some(then), Some(now)) => then.distance(now) < 4.0,
            (then, now) => then == now,
        };
        is_there && self.focus == now.focus
    }
}

#[derive(Clone, Default)]
struct State {
    hold: Option<Hold>,
    /// What was moved last. It lies above the rest until it has arrived.
    last: Option<Part>,
    /// That may be out of sight now.
    has_left: bool,
    rested: Option<Rested>,
    pass: u64,
}

impl State {
    /// Nothing is held any more when the list was away in between.
    fn take(ctx: &Context, id: Id) -> Self {
        let pass = ctx.cumulative_pass_nr();
        let known: Option<Self> = ctx.data(|data| data.get_temp(id));
        let known = known.filter(|state| state.pass + 1 >= pass);
        Self {
            pass,
            ..known.unwrap_or_default()
        }
    }

    fn note(&mut self, ctx: &Context, part: &Part) {
        self.last = Some(part.clone());
        self.has_left = true;
        self.rested = Some(Rested::now(ctx));
        clicks::note_change(ctx);
        ctx.request_repaint();
    }
}

/// Lists stocks. `name` is what screen readers say of one, and `paint` shows it in its row.
pub(super) fn show(
    ui: &mut Ui,
    list: &List,
    name: impl Fn(&Symbol) -> String,
    paint: impl Fn(&Ui, Rect, &Symbol),
) -> Shown {
    let ctx = ui.ctx().clone();
    let id = ui.id().with("list");
    let mut state = State::take(&ctx, id);
    let origin = ui.cursor().min;

    let mut hold = state.hold.take();
    let is_held = (hold.as_mut()).is_some_and(|hold| hold.look(ui, list, origin));
    let blocks = list.blocks(hold.as_ref(), origin);
    let mut change = None;
    if let Some(let_go) = hold.take_if(|_| !is_held) {
        change = let_go.change(&blocks);
        state.note(&ctx, &let_go.part);
    }
    let end = blocks.last().map_or(0.0, |block| block.end);
    let size = vec2(ui.available_width(), end);
    let (place, _) = ui.allocate_exact_size(size, Sense::hover());

    let scene = Scene {
        list,
        id,
        place,
        blocks,
        held: hold.as_ref(),
        top: hold
            .as_ref()
            .map(|hold| hold.part.clone())
            .or(state.last.clone()),
    };
    let now = Rested::now(&ctx);
    state.rested = state.rested.filter(|then| then.is_still(&now));
    // Nobody has asked about what has only just come under the pointer.
    let explains = !is_held && state.rested.is_none();

    let pieces = scene.pieces(ui, name);
    let taken = scene.taken(ui, &pieces, explains);
    let is_there = scene.draw(ui, &pieces, paint);
    if is_there {
        state.last = None;
    }
    // Where it is now is known in the frame after it has changed.
    if state.has_left && change.is_none() && !is_held {
        state.has_left = false;
        scene.keep_in_sight(ui, &pieces);
    }
    if is_held {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        scene.scroll(ui);
    } else if let Some(hold) = taken {
        state.last = None;
        state.hold = Some(hold);
        ctx.request_repaint();
    } else if let Some((part, wanted)) = scene.moved_by_key(ui, &pieces) {
        change = Some(wanted);
        state.note(&ctx, part);
    }
    let rows = pieces
        .iter()
        .filter_map(|piece| Some((piece.symbol?.clone(), piece.response.clone()?)));
    let rows = match is_held || state.hold.is_some() {
        true => Vec::new(),
        false => rows.collect(),
    };
    state.hold = state.hold.or(hold);
    ctx.data_mut(|data| data.insert_temp(id, state));
    Shown { rows, change }
}

/// The list in one frame.
struct Scene<'a> {
    list: &'a List<'a>,
    id: Id,
    /// All of it.
    place: Rect,
    blocks: Vec<Block<'a>>,
    held: Option<&'a Hold>,
    /// What lies above the rest: what is held, or what was moved last and isn't there yet.
    top: Option<Part>,
}

/// A stock or the name of a country on screen.
struct Piece<'a> {
    part: Part,
    /// Missing for a name.
    symbol: Option<&'a Symbol>,
    country: Country,
    /// Where it belongs, and where it is painted until it has come there. Of a name that is the
    /// middle of its left end.
    slot: Rect,
    place: Rect,
    /// Missing for a name that can't be moved.
    response: Option<Response>,
    touch: Touch,
}

impl<'a> Scene<'a> {
    fn order(&self) -> Vec<Symbol> {
        let stocks = self.blocks.iter().flat_map(|block| &block.stocks);
        stocks.map(|symbol| (*symbol).clone()).collect()
    }

    /// How far the pointer has pulled something from its place.
    fn away(&self, part: &Part, country: Country) -> f32 {
        let hold = self.held.filter(|hold| hold.part.takes(part, country));
        hold.and_then(|hold| hold.away).unwrap_or(0.0)
    }

    /// Where something is painted until it has come to its place. What is held stays with the
    /// pointer.
    fn glide(&self, ui: &Ui, piece: (&Part, Country), edge: &str, target: f32) -> f32 {
        let (part, country) = piece;
        let is_on_top = (self.top.as_ref()).is_some_and(|top| top.takes(part, country));
        let is_near = is_on_top && self.held.is_some_and(|hold| hold.is_near);
        let spring = match is_on_top && self.held.is_none() {
            true => Spring::LIVELY,
            false => Spring::SNAPPY,
        };
        let id = self.id.with((part, edge));
        motion::glide(ui.ctx(), id, target, is_near, spring)
    }

    fn pieces(&self, ui: &Ui, name: impl Fn(&Symbol) -> String) -> Vec<Piece<'a>> {
        /// The rest of a longer list only needs its space.
        const MANY: usize = 60;
        let height = self.list.height;
        let is_short = self.list.stocks.len() <= MANY;
        let near = ui.clip_rect().y_range().expand(4.0 * height);
        let mut pieces = Vec::new();
        for block in &self.blocks {
            pieces.extend(self.name(ui, block));
            for (i, symbol) in block.stocks.iter().enumerate() {
                let part = Part::Stock((*symbol).clone());
                let at = self.place.top() + block.first + i as f32 * height;
                let is_near = near.contains(at + self.away(&part, block.country));
                let is_held = self.held.is_some_and(|hold| hold.part == part);
                if is_short || is_near || is_held {
                    pieces.push(self.stock(ui, block, i, &name));
                }
            }
        }
        pieces
    }

    /// The name of a country, if it has one.
    fn name(&self, ui: &Ui, block: &Block) -> Option<Piece<'a>> {
        let country = block.country;
        let can_move = self.blocks.len() > 1;
        let (width, height) = match self.list.names {
            Names::Above(_) if !can_move => return None,
            Names::Above(_) => {
                let name = text::line(ui, country_name(country), theme::regular(NAME));
                (name.size().x + 8.0, LINE)
            }
            // Up to where the light of its first stock begins.
            Names::Beside(width) => (width - TO_END, self.list.height),
        };
        let at = self.place.min + block.name;
        let part = Part::Country(country);
        let response = can_move.then(|| {
            let area = Rect::from_min_max(
                at - vec2(TO_END, height / 2.0),
                at + vec2(width, height / 2.0),
            );
            let response = ui.interact(area, self.id.with(&part), Sense::click_and_drag());
            response.widget_info(|| {
                let text = trf!("{} 순서 바꾸기", "Reorder {}", country_name(country));
                WidgetInfo::labeled(WidgetType::Button, true, text)
            });
            response
        });
        let away = self.away(&part, country);
        let x = self.glide(ui, (&part, country), "x", block.name.x);
        let y = self.glide(ui, (&part, country), "y", block.name.y + away);
        let touch = response.as_ref().map(|response| Touch::of(ui, response));
        Some(Piece {
            part,
            symbol: None,
            country,
            slot: Rect::from_min_size(at, Vec2::ZERO),
            place: Rect::from_min_size(self.place.min + vec2(x, y), Vec2::ZERO),
            response,
            touch: touch.unwrap_or_default(),
        })
    }

    fn stock(
        &self,
        ui: &Ui,
        block: &Block<'a>,
        i: usize,
        name: impl Fn(&Symbol) -> String,
    ) -> Piece<'a> {
        let (symbol, country) = (block.stocks[i], block.country);
        let part = Part::Stock(symbol.clone());
        let top = block.first + i as f32 * self.list.height;
        let at = self.place.min + vec2(0.0, top);
        let slot = Rect::from_min_size(at, vec2(self.place.width(), self.list.height));
        let y = top + self.away(&part, country);
        let y = self.glide(ui, (&part, country), "y", y);

        let lit = self.lit(slot);
        let mut area = lit;
        if i > 0 || self.blocks.len() == 1 {
            // In front of the first one is the name of its country, which can be moved.
            area.min.x = self.place.left() - TO_END;
        }
        let sense = match ui.input(|i| i.has_touch_screen()) {
            true => Sense::click(),
            false => Sense::click_and_drag(),
        };
        let mut response = ui.interact(area, ui.id().with(symbol), sense);
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name(symbol)));
        let touch = Touch::of(ui, &response);
        response.rect = lit;
        Piece {
            part,
            symbol: Some(symbol),
            country,
            slot,
            place: slot.translate(vec2(0.0, y - top)),
            response: Some(response),
            touch,
        }
    }

    /// Where the light on a stock is.
    fn lit(&self, row: Rect) -> Rect {
        let left = row.left() + self.list.inset() - TO_END;
        Rect::from_x_y_ranges(left..=row.right() + ROW_INSET, row.y_range().expand(-0.5))
    }

    /// The middle of the sign that something can be moved.
    fn sign(&self, piece: &Piece) -> Pos2 {
        let inset = match piece.symbol {
            Some(_) => self.list.inset(),
            None => 0.0,
        };
        piece.place.left_center() + vec2(inset - TO_GRIP, 0.0)
    }

    /// Says that things can be moved, and returns what the pointer takes.
    fn taken(&self, ui: &Ui, pieces: &[Piece], explains: bool) -> Option<Hold> {
        let (pointer, origin) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.press_origin()));
        let is_touched = ui.input(|i| i.has_touch_screen());
        let mut taken = None;
        for piece in pieces {
            let Some(response) = &piece.response else {
                continue;
            };
            let size = vec2(2.0 * (TO_END - TO_GRIP), self.list.height);
            let sign = Rect::from_center_size(self.sign(piece), size);
            let mut handle = response.clone();
            if is_touched && piece.symbol.is_some() {
                // A finger on the rest of the row scrolls the page.
                let id = response.id.with("sign");
                handle = ui.interact(sign.expand2(vec2(8.0, 0.0)), id, Sense::DRAG);
            }
            if let Some(at) = origin
                && handle.drag_started_by(PointerButton::Primary)
            {
                taken = Some(Hold::take(self, piece, handle.id, at));
            }
            let is_on_sign = piece.symbol.is_none() || pointer.is_some_and(|at| sign.contains(at));
            if response.hovered() {
                ui.ctx().set_cursor_icon(match is_on_sign {
                    true => CursorIcon::Grab,
                    false => CursorIcon::PointingHand,
                });
            }
            if piece.symbol.is_none() && explains {
                menus::hint(
                    response,
                    tr!(
                        "끌어서 순서 바꾸기 · Alt+↑, Alt+↓",
                        "Drag to reorder · Alt+↑, Alt+↓"
                    ),
                );
            }
        }
        taken
    }

    /// What Alt and an arrow do to what has the focus.
    fn moved_by_key<'p>(&self, ui: &Ui, pieces: &'p [Piece]) -> Option<(&'p Part, Change)> {
        let has_focus = |piece: &&Piece| piece.response.as_ref().is_some_and(Response::has_focus);
        let piece = pieces.iter().find(has_focus)?;
        let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::ALT, key));
        let (up, down) = (pressed(Key::ArrowUp), pressed(Key::ArrowDown));
        if up == down {
            return None;
        }
        // To egui the arrow moves the focus.
        ui.memory_mut(|memory| memory.move_focus(FocusDirection::None));
        let step = |at: usize| if up { at.checked_sub(1) } else { Some(at + 1) };
        let is_own = |block: &Block| block.country == piece.country;
        let at = self.blocks.iter().position(is_own)?;
        let Part::Stock(moved) = &piece.part else {
            self.blocks.get(step(at)?)?;
            let is_first = self.blocks[0].country == Country::Kr;
            return Some((&piece.part, Change::KoreaFirst(!is_first)));
        };
        let block = &self.blocks[at];
        let beside = *block.stocks.get(step(block.index(moved)?)?)?;
        let step = Step {
            moved: moved.clone(),
            beside: beside.clone(),
            is_before: up,
            seen: self.order(),
        };
        Some((&piece.part, Change::Stock(step)))
    }

    /// What of the page nothing covers.
    fn seen(ui: &Ui) -> Rangef {
        let window = ui.clip_rect();
        Rangef::new(window.top(), window.bottom() - chrome::COVERED)
    }

    /// Goes after what was moved last.
    fn keep_in_sight(&self, ui: &Ui, pieces: &[Piece]) {
        const AROUND: f32 = 96.0;
        let piece = pieces
            .iter()
            .find(|piece| Some(&piece.part) == self.top.as_ref());
        let Some(piece) = piece else { return };
        let seen = Self::seen(ui);
        let slot = piece.slot.y_range();
        if slot.min < seen.min || slot.max > seen.max {
            ui.scroll_to_rect(piece.slot.expand2(vec2(0.0, AROUND)), None);
        }
    }

    /// The page goes on when something is pulled to its edge, as long as it could go farther
    /// there. egui keeps the wheel from it meanwhile.
    fn scroll(&self, ui: &Ui) {
        const EDGE: f32 = 64.0;
        /// Points in a second.
        const FASTEST: f32 = 800.0;
        let Some(hold) = self.held else { return };
        let (first, last) = match &hold.part {
            Part::Stock(symbol) => {
                let own = self
                    .blocks
                    .iter()
                    .find(|block| block.index(symbol).is_some());
                own.map_or((0.0, 0.0), |block| (block.first, block.end))
            }
            Part::Country(_) => (0.0, self.place.height()),
        };
        let (first, last) = (self.place.top() + first, self.place.top() + last);
        let seen = Self::seen(ui);
        let mut way = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
        let pointer = ui.input(|i| i.pointer.latest_pos());
        if let (Some(at), Some(_)) = (pointer, hold.away) {
            // How much it is pulled there. What only lies near an edge when it is taken stays.
            let pull = |depth: f32, pulled: f32| (depth.min(pulled) / EDGE).clamp(0.0, 1.0);
            let up = pull(seen.min + EDGE - at.y, hold.start - at.y);
            let down = pull(at.y - seen.max + EDGE, at.y - hold.start);
            let pace = if first < seen.min + self.list.height / 2.0 && up > 0.0 {
                up * up
            } else if last > seen.max && down > 0.0 {
                -down * down
            } else {
                0.0
            };
            if pace != 0.0 {
                way += pace * FASTEST * ui.input(|i| i.stable_dt).clamp(0.001, 0.05);
                ui.ctx().request_repaint();
            }
        }
        ui.scroll_with_delta_animation(vec2(0.0, way), ScrollAnimation::none());
    }

    /// Paints everything. Returns whether nothing lies above the rest any more.
    fn draw(&self, ui: &Ui, pieces: &[Piece], paint: impl Fn(&Ui, Rect, &Symbol)) -> bool {
        let is_on_top = |piece: &&Piece| {
            let top = self.top.as_ref();
            top.is_some_and(|top| top.takes(&piece.part, piece.country))
        };
        let (over, under): (Vec<&Piece>, Vec<&Piece>) = pieces.iter().partition(is_on_top);
        let way = over
            .iter()
            .map(|piece| piece.place.min.distance(piece.slot.min));
        let is_up = self.held.is_some() || way.fold(0.0, f32::max) > 0.5;
        let risen = self.top.as_ref().map_or(0.0, |top| {
            let id = self.id.with((top, "risen"));
            let goal = f32::from(u8::from(is_up));
            let risen = motion::follow_from(ui.ctx(), id, 0.0, goal, Spring::QUICK);
            risen.clamp(0.0, 1.0)
        });
        for name in pieces.iter().filter(|piece| piece.symbol.is_none()) {
            let share = if is_on_top(&name) { 1.0 - risen } else { 1.0 };
            self.light(ui, name, pieces, share);
        }
        for piece in under {
            self.put(ui, piece, 0.0, &paint);
        }
        self.card(ui, &over, risen);
        for piece in over {
            self.put(ui, piece, risen, &paint);
        }
        !is_up && risen == 0.0
    }

    /// Lights everything that the pointer would move with a name.
    fn light(&self, ui: &Ui, name: &Piece, pieces: &[Piece], share: f32) {
        let own = pieces.iter().filter(|piece| piece.country == name.country);
        let rows = own.filter(|piece| piece.symbol.is_some());
        let mut lit = rows.fold(Rect::NOTHING, |all, piece| all.union(self.lit(piece.place)));
        if lit.is_positive() {
            lit.min.x = self.place.left() - TO_END;
            let light = name.touch.light().gamma_multiply(share);
            let round = CornerRadius::from(theme::RADIUS);
            ui.painter().rect_filled(lit, round, light);
        }
    }

    /// The glass below what lies above the rest.
    fn card(&self, ui: &Ui, over: &[&Piece], risen: f32) {
        let rows = over.iter().filter(|piece| piece.symbol.is_some());
        let mut card = rows.fold(Rect::NOTHING, |all, piece| all.union(self.lit(piece.place)));
        if risen == 0.0 || !card.is_positive() {
            return;
        }
        let own = |block: &&Block| self.top == Some(Part::Country(block.country));
        if let Some(block) = self.blocks.iter().find(own) {
            card.min.x = self.place.left() - TO_END;
            // The line of the name may still open, and must not cover the title until then.
            let top = card.min.y - (block.first - block.top);
            card.min.y = top.max(self.place.top() - 6.0).min(card.min.y);
        }
        let card = card.expand2(vec2(0.0, 1.5) + vec2(2.0, 1.0) * risen);
        glass::capture(ui.painter());
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(risen);
        glass::panel(&painter, card, Look::MENU.radius(theme::RADIUS + 2.0));
    }

    /// Paints a stock or a name that has risen that far above the others.
    fn put(&self, ui: &Ui, piece: &Piece, risen: f32, paint: impl Fn(&Ui, Rect, &Symbol)) {
        let Piece { place, touch, .. } = piece;
        // Only what the pointer has of all that moves with it.
        let held = match self.top.as_ref() == Some(&piece.part) {
            true => risen,
            false => 0.0,
        };
        if let Some(symbol) = piece.symbol {
            let lit = self.lit(*place);
            let light = touch.light().gamma_multiply(1.0 - risen);
            ui.painter()
                .rect_filled(lit, CornerRadius::from(theme::RADIUS), light);
            paint(ui, *place, symbol);
            if let Some(response) = &piece.response {
                focus_ring(ui, response, lit.shrink(1.0), theme::RADIUS);
            }
        } else {
            let name = country_name(piece.country);
            let color = theme::muted().lerp_to_gamma(theme::text(), touch.hover.max(held));
            let font = theme::regular(NAME);
            let word = text::paint(ui, place.min, Align2::LEFT_CENTER, name, font, color);
            if let Some(response) = &piece.response {
                let around = Rect::from_min_max(
                    pos2(place.left() - TO_END + 2.0, place.top() - 12.0),
                    pos2(word.right() + 7.0, place.top() + 12.0),
                );
                focus_ring(ui, response, around, 7.0);
            }
        }
        let Some(response) = &piece.response else {
            return;
        };
        // Nothing hovers over what a finger could take.
        let is_touched = piece.symbol.is_some() && ui.input(|i| i.has_touch_screen());
        let shown = match is_touched || response.has_focus() {
            true => 1.0,
            false => touch.hover.max(held),
        };
        if shown > 0.0 {
            let color = theme::muted().gamma_multiply(shown);
            paint_icon(ui.painter(), self.sign(piece), 14.0, Icon::Grip, color);
        }
    }
}
