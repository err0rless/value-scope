//! The ground of a page, its three columns, and the sections and rows in them.

use std::hash::Hash;
use std::ops::Range;
use std::sync::Arc;

use eframe::egui::style::ScrollAnimation;
use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Galley, Id, Layout, Mesh, Painter, Pos2,
    Rangef, Rect, Response, ScrollArea, Sense, Shape, Ui, UiBuilder, WidgetInfo, WidgetType, lerp,
    pos2, remap_clamp, vec2,
};
use vs_core::{is_english, tr};

use super::chrome;
use super::clicks;
use super::icons::{Icon, paint_icon};
use super::motion::{self, Spring};
use super::spot::{self, With};
use super::text;
use super::wheels::Faces;
use super::widgets::{
    Button, Emphasis, Touch, back_button, focus_ring, sample_tag, skeleton, tag_width,
    whole_on_hover,
};
use super::{inside, scrolling};
use crate::format;
use crate::theme;

/// Rows light up a little outside of their text.
pub const ROW_INSET: f32 = 12.0;
/// Between two sections below each other.
pub const SECTION: f32 = 44.0;
/// The line with the name of a section.
const LABEL: f32 = 20.0;
/// Between that and what it names.
const BELOW_LABEL: f32 = 10.0;

/// Three columns of the same width with the same space between them. Everything on every page
/// begins and ends at one of their edges, so there is no need for boxes.
#[derive(Clone, Copy)]
pub struct Grid {
    left: f32,
    column: f32,
    gap: f32,
    /// Above the first line.
    top: f32,
    /// Of the one big number.
    number: f32,
    /// What a window has in height beyond the one that the pages were drawn for.
    pub spare: f32,
}

impl Grid {
    /// A page gets no wider than that. Lines would be too long to follow.
    const WIDEST: f32 = 1560.0;

    pub fn of(window: Rect) -> Self {
        let [least_width, least_height] = crate::LEAST;
        // 1 from the size on that the pages were drawn for.
        let wide = remap_clamp(window.width(), least_width..=1360.0, 0.0..=1.0);
        let high = remap_clamp(window.height(), least_height..=860.0, 0.0..=1.0);
        let margin = lerp(36.0..=64.0, wide).round();
        let gap = lerp(32.0..=56.0, wide).round();
        let width = (window.width() - 2.0 * margin).min(Self::WIDEST);
        let column = ((width - 2.0 * gap) / 3.0).floor();
        let whole = 3.0 * column + 2.0 * gap;
        Self {
            left: (window.center().x - whole / 2.0).floor(),
            column,
            gap,
            top: lerp(28.0..=44.0, high).round(),
            number: lerp(58.0..=76.0, wide.min(high)).round(),
            spare: window.height() - 860.0,
        }
    }

    /// From the first to the last of these columns.
    pub fn span(&self, columns: Range<usize>) -> Rangef {
        let left = self.left + columns.start as f32 * (self.column + self.gap);
        Rangef::new(left, left + self.width(columns.len()))
    }

    /// The free space above the first line.
    pub fn above(&self) -> f32 {
        self.top
    }

    /// The size of a sentence in the place of the big number.
    pub fn headline(&self) -> f32 {
        (0.46 * self.number).round()
    }

    /// How far a sheet of glass reaches beyond the column that its contents stand on.
    pub fn around(&self) -> f32 {
        (0.43 * self.gap).round()
    }

    /// How wide that many columns are with what lies between them.
    pub fn width(&self, columns: usize) -> f32 {
        let columns = columns as f32;
        columns * self.column + (columns - 1.0) * self.gap
    }
}

/// The color of the ground at a place. Light falls in from the upper left, and the edge below
/// the title bar has one color, as that goes on with it.
fn ground(window: Rect, at: Pos2) -> Color32 {
    /// How far the title bar can be told.
    const EDGE: f32 = 56.0;
    let x = (at.x - window.left()) / window.width();
    let y = (at.y - window.top()) / window.height();
    let way = vec2(x - 0.16, 0.9 * y + 0.1).length() / 1.25;
    let [light, middle, deep] = theme::canvas();
    let color = if way < 0.5 {
        light.lerp_to_gamma(middle, way * 2.0)
    } else {
        middle.lerp_to_gamma(deep, (way * 2.0 - 1.0).min(1.0))
    };
    let edge = ((at.y - window.top()) / EDGE).clamp(0.0, 1.0);
    theme::canvas_top().lerp_to_gamma(color, edge)
}

/// Porcelain in soft light, the same on every page.
pub fn canvas(painter: &Painter, window: Rect) {
    const COLUMNS: usize = 16;
    const ROWS: usize = 12;
    let shares = (0..=ROWS).map(|i| i as f32 / ROWS as f32);
    // The colors change fastest at the upper edge.
    let heights: Vec<f32> = shares.map(|t| lerp(window.y_range(), t * t)).collect();
    wash(painter, window, window, COLUMNS, &heights, |_| 1.0);
}

/// Paints the ground once more over a part of the page, more or less opaque at each height.
fn wash(
    painter: &Painter,
    window: Rect,
    area: Rect,
    columns: usize,
    heights: &[f32],
    cover: impl Fn(f32) -> f32,
) {
    let mut mesh = Mesh::default();
    for (row, &y) in heights.iter().enumerate() {
        for column in 0..=columns {
            let x = lerp(area.x_range(), column as f32 / columns as f32);
            let at = pos2(x, y);
            mesh.colored_vertex(at, ground(window, at).gamma_multiply(cover(y)));
            if row > 0 && column > 0 {
                let here = (row * (columns + 1) + column) as u32;
                let above = here - columns as u32 - 1;
                mesh.add_triangle(above - 1, above, here - 1);
                mesh.add_triangle(above, here - 1, here);
            }
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// What scrolls below the bar at the bottom, with its contents in these columns of the grid. It
/// has its own position for each `salt`. The wheel turns it from everywhere in the window,
/// also from the very edge, where the pointer often rests, and from the panel beside it.
pub fn scroll<R>(
    ui: &mut Ui,
    salt: impl Hash,
    window: Rect,
    columns: Range<usize>,
    add: impl FnOnce(&mut Ui, &Grid) -> R,
) -> R {
    let pane = Pane {
        columns,
        top: window.top(),
        wheel: window,
        is_new: false,
    };
    let scrolled = pane.scroll(ui, salt, window, |ui, grid| {
        ui.add_space(grid.top);
        add(ui, grid)
    });
    scrolled.inner
}

/// A part of a page that scrolls while the rest stays where it is.
pub struct Pane {
    /// Those of the grid that its contents stand in.
    pub columns: Range<usize>,
    /// Where it begins. It goes on down to the end of the window, below the bar.
    pub top: f32,
    /// From where the wheel turns it, also if something else is there.
    pub wheel: Rect,
    /// Whether it shows something else from now on, which begins at the top.
    pub is_new: bool,
}

/// What a [`Pane`] returns.
pub struct Scrolled<R> {
    pub inner: R,
    /// Whether there is more than can be seen at once.
    pub is_longer: bool,
}

impl Pane {
    /// Up to the edges of the window, or to the middle between two columns. What lies beside it
    /// has its own glass, and the bar of a page belongs to its edge.
    fn area(&self, window: Rect, grid: &Grid) -> Rect {
        let columns = grid.span(self.columns.clone());
        let left = match self.columns.start {
            0 => window.left(),
            _ => columns.min - grid.gap / 2.0,
        };
        let right = match self.columns.end {
            3 => window.right(),
            _ => columns.max + grid.gap / 2.0,
        };
        let top = super::within(self.top, window.top(), window.bottom());
        Rect::from_min_max(pos2(left, top), pos2(right, window.bottom()))
    }

    pub fn scroll<R>(
        self,
        ui: &mut Ui,
        salt: impl Hash,
        window: Rect,
        add: impl FnOnce(&mut Ui, &Grid) -> R,
    ) -> Scrolled<R> {
        const FADE: f32 = 30.0;
        let grid = Grid::of(window);
        let column = grid.span(self.columns.clone());
        let area = self.area(window, &grid);
        let is_beside = ui.rect_contains_pointer(self.wheel) && !ui.rect_contains_pointer(area);
        let builder = UiBuilder::new().id_salt(("scrolling", self.columns.start));
        ui.scope_builder(builder.max_rect(area), |ui| {
            let adjust = |area: ScrollArea| {
                let area = area.auto_shrink([false, false]);
                match self.is_new {
                    true => area.vertical_scroll_offset(0.0),
                    false => area,
                }
            };
            let scrolled = scrolling(ui, salt, adjust, |ui| {
                let top = ui.available_rect_before_wrap().top();
                let column = Rect::from_x_y_ranges(column, top..=top);
                let builder = UiBuilder::new().max_rect(column);
                ui.scope_builder(builder, |ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                    let result = add(ui, &grid);
                    clicks::watch_height(ui.ctx(), ui.id(), ui.min_rect().height());
                    ui.add_space(chrome::COVERED + 12.0);
                    // Not before the contents, where a list would take it for itself.
                    if is_beside {
                        let way = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
                        ui.scroll_with_delta_animation(vec2(0.0, way), ScrollAnimation::none());
                    }
                    result
                })
                .inner
            });
            // What goes on above or below the place that can be seen fades out.
            let hidden = (scrolled.state.offset.y / FADE).min(1.0);
            let painter = ui.painter();
            if hidden > 0.0 {
                let heights = [area.top(), area.top() + 0.4 * FADE, area.top() + FADE];
                wash(painter, window, area, 8, &heights, |y| {
                    hidden * (1.0 - (y - area.top()) / FADE).powf(0.7)
                });
            }
            // Little is left of it below the bar, whose glass would mix it with the names there.
            let below = Rangef::new(window.bottom() - chrome::COVERED - 8.0, window.bottom());
            let heights = [0.0, 0.2, 0.4, 0.6, 1.0].map(|way| lerp(below.min..=below.max, way));
            wash(painter, window, area, 8, &heights, |y| {
                let way = (y - below.min) / below.span();
                0.97 * (1.0 - (1.0 - way).powf(2.2))
            });
            Scrolled {
                is_longer: scrolled.content_size.y > scrolled.inner_rect.height() + 0.5,
                inner: scrolled.inner,
            }
        })
        .inner
    }
}

/// Parts of a page next to each other, each as wide as that many columns. The highest one
/// decides where the page goes on.
pub fn columns<const N: usize, R>(
    ui: &mut Ui,
    grid: &Grid,
    spans: [usize; N],
    add: impl FnOnce([&mut Ui; N]) -> R,
) -> R {
    let top = ui.cursor().min;
    let mut left = top.x;
    let mut parts = spans.map(|span| {
        let size = vec2(grid.width(span), 0.0);
        let rect = Rect::from_min_size(pos2(left, top.y), size);
        left += size.x + grid.gap;
        let builder = UiBuilder::new().id_salt(("column", rect.left() as i32));
        ui.new_child(builder.max_rect(rect).layout(Layout::top_down(Align::Min)))
    });
    let result = add(parts.each_mut());
    let bottom = parts.iter().map(|ui| ui.min_rect().bottom());
    let bottom = bottom.fold(top.y, f32::max);
    let whole = Rect::from_min_max(top, pos2(left - grid.gap, bottom));
    ui.allocate_rect(whole, Sense::hover());
    result
}

/// The name of the part of a page that follows, and its controls at the other end.
pub fn section(ui: &mut Ui, title: &str, controls: impl FnOnce(&mut Ui)) {
    section_about(ui, title, "", false, controls);
}

/// The same with quiet words next to the name, and whether the contents are samples. Returns
/// where there is room behind all that, in the middle of the line.
pub fn section_about(
    ui: &mut Ui,
    title: &str,
    about: &str,
    is_sample: bool,
    controls: impl FnOnce(&mut Ui),
) -> Pos2 {
    let size = vec2(ui.available_width(), LABEL);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let end = label(ui, rect, title, about, is_sample);
    // They are higher than the line.
    let place = rect.expand2(vec2(0.0, 7.0));
    let layout = Layout::right_to_left(Align::Center);
    inside(ui, ("controls", title), place, layout, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        controls(ui);
    });
    ui.add_space(BELOW_LABEL);
    pos2(end, rect.center().y)
}

/// A name, quiet words about it, and the mark of samples. Returns where they end.
pub fn label(ui: &mut Ui, rect: Rect, title: &str, about: &str, is_sample: bool) -> f32 {
    const BETWEEN: f32 = 8.0;
    /// What the mark takes with the space in front of it.
    const MARK: f32 = 46.0;
    let response = ui.interact(rect, ui.id().with(("label", title)), Sense::hover());
    let words = format!("{title} {about}");
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, words.trim_end()));
    spot::mark(ui, spot::name(("label", title)), rect, With::Below);
    let mark = match is_sample {
        true if is_english() => tag_width(ui, "Sample") + 2.0 * BETWEEN,
        true => MARK,
        false => 0.0,
    };
    let about_width = match about {
        "" => 0.0,
        about => text::line(ui, about, theme::regular(14.0)).size().x + BETWEEN,
    };
    let room = (rect.width() - about_width - mark).max(0.5 * rect.width());
    let at = rect.left_center();
    let font = theme::semibold(15.0);
    let (place, is_cut) = text::paint_elided(ui, at, room, title, font, theme::text());
    whole_on_hover(response, is_cut, title);
    let mut end = place.right();
    let room = rect.right() - mark - end - BETWEEN;
    if !about.is_empty() && room > 24.0 {
        let at = pos2(end + BETWEEN, rect.center().y);
        let font = theme::regular(14.0);
        end = text::paint_elided(ui, at, room, about, font, theme::muted())
            .0
            .right();
    }
    if is_sample {
        let place = Rect::from_min_max(pos2(end + BETWEEN, rect.top()), rect.max);
        let layout = Layout::left_to_right(Align::Center);
        end = inside(ui, ("mark", title), place, layout, |ui| {
            sample_tag(ui);
            ui.min_rect().right()
        });
    }
    end
}

/// What a page is about.
pub struct Hero<'a> {
    pub label: &'a str,
    /// Quiet words next to it.
    pub about: &'a str,
    pub is_sample: bool,
    /// The one thing to see first, as large as it fits.
    pub number: Faces<String>,
    /// What the line with the name keeps free at its end.
    pub taken: f32,
}

/// The places around the big number.
pub struct Around {
    /// What is left of the line above it.
    pub above: Rect,
    /// The line below it.
    pub below: Rect,
}

/// Between the line with the name and the number.
const ABOVE_NUMBER: f32 = 8.0;
const BELOW_NUMBER: f32 = 12.0;
/// What stands below the number.
const LAST_LINE: f32 = 22.0;

/// How high the three lines at the top are.
pub fn hero_height(grid: &Grid) -> f32 {
    LABEL + ABOVE_NUMBER + grid.number + BELOW_NUMBER + LAST_LINE
}

/// The three lines that every page begins with, at the same place.
pub fn hero(ui: &mut Ui, grid: &Grid, hero: &Hero) -> Around {
    hero_behind(ui, grid, 0.0, hero)
}

/// The same with something in front of the name that is that wide.
pub fn hero_behind(ui: &mut Ui, grid: &Grid, before: f32, hero: &Hero) -> Around {
    let words = [hero.label, hero.about];
    let (around, number) = lines(ui, grid, words, hero.is_sample, [before, hero.taken]);
    let response = ui.interact(number, ui.id().with("number"), Sense::hover());
    let (words, color) = match hero.number.front().as_str() {
        format::UNKNOWN => (tr!("알 수 없음", "Unknown"), theme::muted()),
        number => (number, theme::text()),
    };
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, words));
    let lay_out = |text: &str| text::display(ui, number, text, grid.number);
    hero.number.paint(ui.painter(), color, lay_out);
    around
}

/// The same as long as the number is on its way.
pub fn waiting(ui: &mut Ui, grid: &Grid, label: &str, about: &str, taken: f32) -> Around {
    waiting_behind(ui, grid, 0.0, [label, about], taken)
}

pub fn waiting_behind(
    ui: &mut Ui,
    grid: &Grid,
    before: f32,
    words: [&str; 2],
    taken: f32,
) -> Around {
    let (around, number) = lines(ui, grid, words, false, [before, taken]);
    let height = 0.72 * number.height();
    skeleton(ui, number.left_center(), 5.0 * height, height);
    around
}

/// The places around the number, and its own.
fn lines(
    ui: &mut Ui,
    grid: &Grid,
    [name, about]: [&str; 2],
    is_sample: bool,
    [before, taken]: [f32; 2],
) -> (Around, Rect) {
    let size = vec2(ui.available_width(), hero_height(grid));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let above = rect.with_max_y(rect.top() + LABEL);
    let free = Rect::from_x_y_ranges(
        above.left() + before..=above.right() - taken,
        above.y_range(),
    );
    let end = label(ui, free, name, about, is_sample);
    let number = Rect::from_min_size(
        pos2(rect.left(), above.bottom() + ABOVE_NUMBER),
        vec2(rect.width(), grid.number),
    );
    let around = Around {
        // What can be pressed there is higher than the line.
        above: above.with_min_x(end + 6.0).expand2(vec2(0.0, 8.0)),
        below: rect.with_min_y(rect.bottom() - LAST_LINE),
    };
    (around, number)
}

/// What the way back takes in front of the name of a page.
pub const WAY_BACK: f32 = 40.0;

/// The way up from a page that lies below another one, where its first line begins. Returns
/// whether somebody takes it.
pub fn way_back(ui: &mut Ui, start: Pos2, name: &str, hint: &str) -> bool {
    const SIZE: f32 = 30.0;
    let left = start + vec2(0.0, LABEL / 2.0);
    let place = Align2::LEFT_CENTER.anchor_size(left, vec2(SIZE, SIZE));
    inside(ui, "back", place, Layout::default(), |ui| {
        back_button(ui, name).on_hover_text(hint).clicked()
    })
}

/// The first line of a page whose one big thing is a sentence and not a number.
pub fn first_line(ui: &mut Ui, grid: &Grid) -> Rect {
    let size = vec2(ui.available_width(), LABEL);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    // Such letters stand closer below it than the large digits.
    ui.add_space(ABOVE_NUMBER + 0.08 * grid.number);
    rect
}

/// Lines longer than that are hard to follow.
pub const READABLE: f32 = 560.0;

/// A sentence in the place of the big number, and quiet words below it.
pub fn statement(ui: &mut Ui, grid: &Grid, title: &str, words: &str) {
    let width = ui.available_width();
    let add = |ui: &mut Ui, text: &str, galley: Arc<Galley>, color| {
        let size = vec2(width, galley.size().y);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
        ui.painter().galley(rect.min, galley, color);
    };
    let font = theme::semibold(grid.headline());
    let galley = text::wrapped(ui, title, font, width, 3);
    add(ui, title, galley, theme::text());
    if !words.is_empty() {
        ui.add_space(10.0);
        let galley = text::prose(ui, words, theme::regular(15.0), width.min(READABLE));
        add(ui, words, galley, theme::muted());
    }
}

/// The top of a page that can't show what it is about yet: what is missing in large letters,
/// why, and what to do. Returns whether the button was clicked.
pub fn invitation(
    ui: &mut Ui,
    grid: &Grid,
    name: &str,
    [title, words]: [&str; 2],
    action: &str,
) -> bool {
    let line = first_line(ui, grid);
    label(ui, line, name, "", false);
    statement(ui, grid, title, words);
    ui.add_space(18.0);
    Button::new(action)
        .emphasis(Emphasis::Primary)
        .show(ui)
        .clicked()
}

/// A name and what belongs to it at the other end of the line.
pub fn fact(ui: &mut Ui, label: &str, value: &str, color: Color32) -> Rect {
    let size = vec2(ui.available_width(), 30.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| {
        let text = format!("{label} {value}");
        WidgetInfo::labeled(WidgetType::Label, true, text)
    });
    let at = rect.left_center();
    let font = theme::regular(14.0);
    let label = text::paint(ui, at, Align2::LEFT_CENTER, label, font, theme::muted());
    let room = rect.right() - label.right() - 16.0;
    let galley = text::fitted_number(ui, value, theme::semibold, 14.5, 10.0, room);
    let at = rect.right_center();
    text::put(ui.painter(), at, Align2::RIGHT_CENTER, galley, color);
    rect
}

/// What a line with a sign in front of it is about.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Note {
    /// What to do next.
    Hint,
    /// Something to know before going on.
    Warning,
    /// Something hasn't worked.
    Problem,
    /// Why it can't be done.
    Block,
}

/// A few words that somebody should read. What is wrong has a stronger sign, but no color.
pub fn note(ui: &mut Ui, text: &str, note: Note) {
    let (icon, color) = match note {
        Note::Hint => (Icon::Info, theme::muted()),
        Note::Warning | Note::Problem => (Icon::Warning, theme::text()),
        Note::Block => (Icon::Blocked, theme::text()),
    };
    signed(ui, icon, text, color);
}

/// A line of an explanation.
pub fn point(ui: &mut Ui, icon: Icon, text: &str) {
    signed(ui, icon, text, theme::muted());
}

fn signed(ui: &mut Ui, icon: Icon, text: &str, color: Color32) {
    const LEFT: f32 = 27.0;
    let width = ui.available_width();
    let galley = text::prose(ui, text, theme::regular(14.0), width - LEFT);
    let size = vec2(width, galley.size().y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    // In the middle of the first line.
    let at = pos2(rect.left() + 8.0, rect.top() + text::leading(14.0) / 2.0);
    paint_icon(ui.painter(), at, 16.0, icon, color);
    let at = pos2(rect.left() + LEFT, rect.top());
    ui.painter().galley(at, galley, theme::text());
}

/// A row that can be clicked. Its contents are painted into the given place.
pub fn row(
    ui: &mut Ui,
    id: impl Hash,
    height: f32,
    name: &str,
    add: impl FnOnce(&mut Ui, Rect, Touch),
) -> Response {
    let info = || WidgetInfo::labeled(WidgetType::Button, true, name);
    row_with(ui, id, (height, Sense::click()), info, add)
}

/// The same in a list that the arrow keys go through. Tab stops at only one of its rows, or
/// nobody would get to what follows.
pub fn list_row(
    ui: &mut Ui,
    id: impl Hash,
    height: f32,
    name: &str,
    is_stop: bool,
    add: impl FnOnce(&mut Ui, Rect, Touch),
) -> Response {
    let info = || WidgetInfo::labeled(WidgetType::Button, true, name);
    let sense = if is_stop {
        Sense::click()
    } else {
        Sense::CLICK
    };
    row_with(ui, id, (height, sense), info, add)
}

/// One of several rows of which one is chosen. That one has a mark of ink, which goes over to
/// the next one. What is in it learns how far it has become the chosen one.
pub fn choice_row(
    ui: &mut Ui,
    id: impl Hash,
    height: f32,
    name: &str,
    is_chosen: bool,
    add: impl FnOnce(&mut Ui, Rect, f32),
) -> Response {
    let info = || WidgetInfo::selected(WidgetType::RadioButton, true, is_chosen, name);
    let own = ui.id().with(&id);
    row_with(ui, id, (height, Sense::click()), info, |ui, rect, _| {
        if is_chosen {
            paint_chosen(ui, own, rect);
        }
        let on = motion::on(ui.ctx(), own.with("on"), is_chosen, Spring::SMOOTH);
        add(ui, rect, on);
    })
}

fn row_with(
    ui: &mut Ui,
    id: impl Hash,
    (height, sense): (f32, Sense),
    info: impl Fn() -> WidgetInfo,
    add: impl FnOnce(&mut Ui, Rect, Touch),
) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let lit = rect.expand2(vec2(ROW_INSET, -0.5));
    let response = ui.interact(lit, ui.id().with(&id), sense);
    response.widget_info(info);
    let mut touch = Touch::around(ui, &response);
    touch.hover = touch
        .hover
        .max(spot::here(ui, spot::name(&id), rect, With::Nothing));
    let round = CornerRadius::from(theme::RADIUS);
    ui.painter().rect_filled(lit, round, touch.light());
    add(ui, rect, touch);
    focus_ring(ui, &response, lit.shrink(1.0), theme::RADIUS);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Whether something of that height can be seen if it comes next, or is so near that the
/// keyboard can reach it. Of a long list the rest only needs its space.
pub fn is_near(ui: &Ui, height: f32) -> bool {
    const AROUND: f32 = 400.0;
    let top = ui.cursor().top();
    let seen = ui.clip_rect().y_range().expand(AROUND);
    seen.intersects(Rangef::new(top, top + height))
}

/// Marks the one row that is chosen. Among the rows of a list the mark glides. Where none was
/// chosen before, it grows.
fn paint_chosen(ui: &Ui, id: Id, row: Rect) {
    /// When the mark was there last, and how often it has come back since.
    #[derive(Clone, Copy)]
    struct Last {
        pass: u64,
        times: u32,
    }
    let (ctx, list) = (ui.ctx(), ui.id().with("chosen row"));
    let pass = ctx.cumulative_pass_nr();
    let last: Option<Last> = ctx.data(|data| data.get_temp(list));
    let times = last.map_or(0, |last| last.times + u32::from(last.pass + 1 < pass));
    ctx.data_mut(|data| data.insert_temp(list, Last { pass, times }));
    let list = list.with(times);
    let at = pos2(row.left() - 10.5, row.center().y);
    let mark = Rect::from_center_size(at, vec2(3.0, 16.0));
    let mark = motion::slide(ctx, list, id.value() as usize, mark);
    let grown = match times {
        0 => 1.0,
        _ => motion::appear(ctx, list.with("grown"), Spring::SNAPPY),
    };
    let mark = Rect::from_center_size(mark.center(), vec2(3.0, mark.height() * grown));
    ui.painter().rect_filled(mark, 1.5, theme::text());
}

/// Rows of the same height. Of many only those are laid out that can be seen, and a few
/// around them, which the keyboard can reach.
pub fn rows(ui: &mut Ui, count: usize, height: f32, mut add: impl FnMut(&mut Ui, usize)) {
    let Range { start, end } = near(ui, count, height);
    ui.add_space(start as f32 * height);
    for i in start..end {
        add(ui, i);
    }
    ui.add_space((count - end) as f32 * height);
}

/// Those that [`rows`] lays out if they come next.
pub fn near(ui: &Ui, count: usize, height: f32) -> Range<usize> {
    const MANY: usize = 60;
    const AROUND: usize = 4;
    match count {
        0..=MANY => 0..count,
        _ => seen(ui.clip_rect(), ui.cursor().top(), height, count, AROUND),
    }
}

fn seen(clip: Rect, top: f32, height: f32, count: usize, around: usize) -> Range<usize> {
    let index = |y: f32| ((y - top) / height).floor().max(0.0) as usize;
    let start = index(clip.top()).saturating_sub(around).min(count);
    let end = (index(clip.bottom()) + 1 + around).clamp(start, count);
    start..end
}

/// Says why there is nothing to see, and what could be done about it. Returns whether the
/// button was clicked.
pub fn empty(ui: &mut Ui, text: &str, action: Option<&str>) -> bool {
    ui.add_space(4.0);
    text::paragraph(ui, text, 14.0, theme::muted());
    let Some(action) = action else {
        return false;
    };
    ui.add_space(12.0);
    Button::new(action).show(ui).clicked()
}

/// The place for something at the end of a row, which has controls of its own.
pub fn at_end<R>(
    ui: &mut Ui,
    id: Id,
    right: Pos2,
    width: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let size = vec2(width, theme::CONTROL_HEIGHT);
    let place = Align2::RIGHT_CENTER.anchor_size(right, size);
    let layout = Layout::right_to_left(Align::Center);
    inside(ui, id, place, layout, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        add(ui)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rows_near_the_window_are_laid_out() {
        let clip = Rect::from_min_max(pos2(0.0, 100.0), pos2(10.0, 300.0));
        assert_eq!(seen(clip, 0.0, 50.0, 1000, 1), 1..8);
        assert_eq!(seen(clip, 200.0, 50.0, 1000, 0), 0..3);
        assert_eq!(seen(clip, -100_000.0, 50.0, 1000, 2), 1000..1000);
        assert_eq!(seen(clip, 900.0, 50.0, 1000, 0), 0..1);
    }
}
