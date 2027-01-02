//! Finds something on this page, with the keyboard alone if somebody likes, and goes to it. What
//! there is to find comes from the lists that the parts of the page are drawn from.

mod letters;
mod names;

use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
    Align2, Context, CursorIcon, Event, Id, ImeEvent, Key, Modifiers, Rect, Response, Sense, Ui,
    WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{Metric, Phrase, Store, Symbol, phrase, tr, trf};

use self::letters::Letters;
#[cfg(test)]
pub use self::names::known;
use super::everything::{self, By};
use super::findings::{self, Subject};
use super::{line_of, pressure};
use crate::app::Cx;
use crate::format;
use crate::theme;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::lookup::{self, Lookup};
use crate::ui::motion;
use crate::ui::page;
use crate::ui::sheet;
use crate::ui::text;
use crate::ui::widgets::{Touch, focus_ring};

/// Behind what leads to several lines at once, in the place where others have their part.
pub const START: Phrase = phrase("모아 보기", "Section");
const SUMMARY: Phrase = phrase("요약", "Summary");
const NAME: Phrase = phrase("지표 찾기", "Find a figure");

// --- What there is ------------------------------------------------------------

/// Something that stands on the page.
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    /// Where it stands.
    pub part: &'static str,
    /// What it is now, or why nobody can tell.
    pub value: String,
    /// Where several lines begin.
    pub is_start: bool,
    /// How to get there. `None` for what isn't on the page, as nobody tells it.
    pub way: Option<Way>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    /// By the name that [`crate::ui::spot`] has for the line.
    pub line: Id,
    pub turn: Turn,
}

/// What the page has to show first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    Nothing,
    Subject(Subject),
    Metric(Metric),
    By(By),
    /// Everything about the dividends but the list of all payments.
    Parts,
}

impl Entry {
    /// Nothing but its value may be unknown.
    pub fn line(
        name: impl Into<String>,
        part: &'static str,
        value: Option<String>,
        line: Id,
    ) -> Self {
        Self {
            name: name.into(),
            part,
            value: value.unwrap_or(format::UNKNOWN.into()),
            is_start: false,
            way: Some(Way {
                line,
                turn: Turn::Nothing,
            }),
        }
    }

    pub fn start(name: &'static str, line: Id) -> Self {
        Self {
            is_start: true,
            ..Self::line(name, START.get(), Some(String::new()), line)
        }
    }

    /// It would be on the page if anybody told it.
    pub fn untold(name: &'static str, part: &'static str, why: &str) -> Self {
        Self {
            name: name.into(),
            part,
            value: why.into(),
            is_start: part == START.get(),
            way: None,
        }
    }

    pub fn after(mut self, turn: Turn) -> Self {
        self.way = self.way.map(|way| Way { turn, ..way });
        self
    }

    /// As screen readers say it.
    pub fn spoken(&self) -> String {
        let value = match self.value.as_str() {
            format::UNKNOWN => tr!("알 수 없음", "Unknown"),
            value => value,
        };
        let words = format!("{} {value}", self.name);
        format!("{}, {}", words.trim_end(), self.part)
    }
}

/// Everything on the page, or `None` as long as its figures are on their way. Of what fits equally
/// well the first one is the best: where something begins, and then the complete list.
pub fn entries(
    store: &Store,
    page: &mut super::State,
    symbol: &Symbol,
    now: vs_core::Time,
) -> Option<Vec<Entry>> {
    let (known, days) = super::known(store, symbol);
    let f = known?.ok();
    let days = days.unwrap_or_default();
    let courses = (!days.is_empty()).then_some(&page.courses);
    let mut all = Vec::new();
    // What the sentences are made from, if it stands nowhere else.
    let mut rest = Vec::new();
    for subject in Subject::ALL {
        let Some(f) = f else {
            all.push(Entry {
                is_start: true,
                ..Entry::untold(subject.name(), SUMMARY.get(), tr!("알 수 없음", "unknown"))
            });
            continue;
        };
        let (finding, line) = (findings::of(subject, f, courses), line_of(symbol, subject));
        let turn = Turn::Subject(subject);
        all.push(Entry {
            is_start: true,
            ..Entry::line(subject.name(), SUMMARY.get(), finding.verdict, line).after(turn)
        });
        let figures = finding.figures.into_iter();
        rest.extend(figures.map(|figure| {
            Entry::line(figure.name, subject.name(), Some(figure.value), line).after(turn)
        }));
    }
    all.extend(everything::entries(symbol, f, days, &page.everything));
    let today = now.date_naive();
    all.extend(page.dividends.entries(store, symbol, today));
    all.extend(page.rivals.entries());
    all.extend(pressure::entries(store, symbol));
    rest.retain(|figure| all.iter().all(|other| other.name != figure.name));
    all.extend(rest);
    all.sort_by_key(|entry| !entry.is_start);
    Some(all)
}

// --- What fits ------------------------------------------------------------------

/// How well something fits, the best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    Name,
    OtherName,
    Beginning,
    Consonants,
    Inside,
    OtherBeginning,
    OtherInside,
    Part,
}

/// What an entry is called.
struct Called {
    name: Letters,
    others: Vec<Letters>,
    part: Letters,
}

impl Called {
    fn of(entry: &Entry) -> Self {
        let others = names::others(&entry.name).into_iter();
        Self {
            name: Letters::of(&entry.name),
            others: others.map(Letters::of).collect(),
            part: match entry.part {
                part if part == START.get() => Letters::default(),
                part => Letters::of(part),
            },
        }
    }

    fn fit(&self, wanted: &Letters) -> Option<Fit> {
        /// A single letter is inside of nearly everything.
        const LEAST: usize = 2;
        let Self { name, others, part } = self;
        let is_long = wanted.len() >= LEAST;
        let any = |fits: &dyn Fn(&Letters) -> bool| others.iter().any(fits);
        Some(match () {
            () if name == wanted => Fit::Name,
            () if any(&|other| other == wanted) => Fit::OtherName,
            () if name.begins(wanted) => Fit::Beginning,
            () if name.has_firsts(wanted, false) => Fit::Consonants,
            () if is_long && (name.has(wanted) || name.has_firsts(wanted, true)) => Fit::Inside,
            () if any(&|other| other.begins(wanted)) => Fit::OtherBeginning,
            () if !is_long => return None,
            () if any(&|other| other.has(wanted) || other.has_firsts(wanted, false)) => {
                Fit::OtherInside
            }
            () if part.has(wanted) => Fit::Part,
            () => return None,
        })
    }
}

/// Those that all of these words fit to. Of several whose names fit, the shortest one is meant.
fn fitting<'a>(all: &'a [Entry], words: &[Letters]) -> Vec<&'a Entry> {
    let fitting = all.iter().filter_map(|entry| {
        let called = Called::of(entry);
        let fits: Option<Vec<Fit>> = words.iter().map(|word| called.fit(word)).collect();
        let fit = fits?.into_iter().max()?;
        let length = match fit {
            Fit::Beginning | Fit::Consonants | Fit::Inside => called.name.len(),
            _ => 0,
        };
        Some(((fit, length), entry))
    });
    let mut fitting: Vec<_> = fitting.collect();
    fitting.sort_by_key(|(fit, _)| *fit);
    fitting.into_iter().map(|(_, entry)| entry).collect()
}

/// Those that fit, the best first.
pub fn search<'a>(all: &'a [Entry], wanted: &str) -> Vec<&'a Entry> {
    let whole = vec![Letters::of(wanted)];
    let words = wanted.split_whitespace().map(Letters::of);
    let words: Vec<Letters> = words.filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let otherwise = |words: &[Letters]| words.iter().map(Letters::otherwise).collect();
    // Nobody looks at the keyboard before something is wrong.
    let others: [Vec<Letters>; 2] = [otherwise(&whole), otherwise(&words)];
    let ways = [whole, words].into_iter().chain(others);
    let mut found = ways.map(|words| fitting(all, &words));
    found.find(|found| !found.is_empty()).unwrap_or_default()
}

fn well_known(all: &[Entry]) -> Vec<&Entry> {
    let names = names::WELL_KNOWN.iter();
    let of = |name: &Phrase| all.iter().find(|entry| entry.name == name.get());
    names.filter_map(of).collect()
}

// --- The key --------------------------------------------------------------------

/// What the key G writes, also while the keyboard is set to Korean.
const LETTERS: [&str; 3] = ["g", "G", "ㅎ"];

fn is_letter(event: &Event) -> bool {
    let text = match event {
        Event::Text(text) => text,
        Event::Ime(ImeEvent::Preedit(text) | ImeEvent::Commit(text)) => text,
        _ => return false,
    };
    LETTERS.contains(&text.as_str())
}

/// Whether somebody presses G and isn't writing. An input method may keep the letter, and then
/// egui goes by the place of the key. Where not even that is told there is still what it writes.
pub fn is_called(ctx: &Context) -> bool {
    let focused = ctx.memory(|memory| memory.focused());
    let writes = focused.is_some_and(|id| TextEditState::load(ctx, id).is_some());
    let is_other = |with: &Modifiers| with.ctrl || with.alt || with.command;
    if writes || ctx.input(|i| is_other(&i.modifiers)) {
        return false;
    }
    let is_press = |event: &Event| match event {
        Event::Key {
            key: Key::G,
            pressed: true,
            modifiers,
            ..
        } => !is_other(modifiers),
        event => is_letter(event),
    };
    ctx.input_mut(|i| {
        let before = i.events.len();
        i.events.retain(|event| !is_press(event));
        i.events.len() < before
    })
}

// --- The sheet ------------------------------------------------------------------

pub struct State {
    lookup: Lookup,
    /// The key that has opened it is still down, and would write its letter again and again.
    is_held: bool,
}

impl State {
    pub fn new() -> Self {
        Self {
            lookup: Lookup::new(),
            is_held: true,
        }
    }

    fn drop_letters(&mut self, ctx: &Context) {
        self.is_held &= ctx.input(|i| i.key_down(Key::G));
        if self.is_held {
            ctx.input_mut(|i| i.events.retain(|event| !is_letter(event)));
        }
    }
}

/// Returns whether the sheet stays.
pub fn show(
    ctx: &Context,
    cx: &Cx,
    state: &mut State,
    page: &mut super::State,
    symbol: &Symbol,
) -> bool {
    state.drop_letters(ctx);
    let all = entries(cx.store, page, symbol, cx.now);
    let wanted = state.lookup.text.trim().to_owned();
    let is_waiting = all.is_none();
    let all = all.unwrap_or_default();
    let found = match wanted.is_empty() {
        true => well_known(&all),
        false => search(&all, &wanted),
    };
    let ways: Vec<Way> = found.iter().filter_map(|entry| entry.way).collect();
    let keys = state.lookup.keys(ctx, ways.len());
    let shown = state
        .lookup
        .show(ctx, "figures", page.control, |ui, lookup| {
            lookup.field(ui, &NAME, tr!("지표 이름이나 약자", "Name or abbreviation"));
            if is_waiting {
                page::empty(
                    ui,
                    tr!("지표를 불러오고 있습니다.", "Loading the figures."),
                    None,
                );
                return None;
            }
            if found.is_empty() {
                let words = trf!(
                    "'{wanted}'에 맞는 지표가 없습니다. 종목은 Ctrl+F로 찾습니다.",
                    "No figure fits '{wanted}'. Stocks are found with Ctrl+F."
                );
                page::empty(ui, &words, None);
                return None;
            }
            let chosen = (lookup.chosen, keys.has_moved);
            list(ui, &found, wanted.is_empty(), chosen)
        });
    let entered = ways.get(state.lookup.chosen).filter(|_| keys.is_entered);
    if let Some(way) = shown.inner.or(entered.copied()) {
        page.go(ctx, way);
        return false;
    }
    !shown.is_left
}

/// Returns where the one leads that was clicked.
fn list(
    ui: &mut Ui,
    found: &[&Entry],
    is_start: bool,
    (chosen, has_moved): (usize, bool),
) -> Option<Way> {
    let mut wanted = None;
    let height = lookup::height(ui.ctx());
    sheet::scroll(ui, "found", height, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if is_start {
            lookup::title(ui, tr!("많이 보는 지표", "Popular figures"));
        }
        let mut index = 0;
        for entry in found {
            let Some(way) = entry.way else {
                untold(ui, entry);
                continue;
            };
            let is_chosen = index == chosen;
            index += 1;
            // Several of them may stand in the same line of the page.
            let (name, id) = (entry.spoken(), ("found", entry.part, &entry.name));
            let response = page::choice_row(ui, id, ROW, &name, is_chosen, |ui, rect, _| {
                if is_chosen && has_moved {
                    ui.scroll_to_rect(rect, None);
                }
                paint(ui, rect, entry);
            });
            if response.clicked() {
                wanted = Some(way);
            }
        }
    });
    wanted
}

const ROW: f32 = 42.0;

/// What isn't on the page can be found nevertheless, and says why it isn't there.
fn untold(ui: &mut Ui, entry: &Entry) {
    let size = vec2(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, entry.spoken()));
    paint(ui, rect, entry);
}

/// The name, where that stands, and the value at the other end.
fn paint(ui: &Ui, rect: Rect, entry: &Entry) {
    const BETWEEN: f32 = 10.0;
    const LEAST: f32 = 10.0;
    let color = match entry.way {
        Some(_) => theme::text(),
        None => theme::muted(),
    };
    let most = 0.4 * rect.width();
    let value = match entry.way {
        Some(_) => text::fitted_number(ui, &entry.value, theme::semibold, 15.0, LEAST, most),
        None => text::line(ui, &entry.value, theme::regular(13.5)),
    };
    let width = rect.width() - value.size().x - 2.0 * BETWEEN;
    let value_color = match entry.value.as_str() {
        format::UNKNOWN => theme::muted(),
        _ => color,
    };
    let (at, right) = (rect.right_center(), Align2::RIGHT_CENTER);
    text::put(ui.painter(), at, right, value, value_color);
    let font = theme::semibold(15.0);
    let (name, _) = text::paint_elided(ui, rect.left_center(), width, &entry.name, font, color);
    let at = pos2(name.right() + BETWEEN, rect.center().y);
    let room = width - name.width() - BETWEEN;
    if room > 24.0 {
        let font = theme::regular(13.5);
        text::paint_elided(ui, at, room, entry.part, font, theme::muted());
    }
}

// --- The way to it ----------------------------------------------------------------

/// At the end of the first line of the page. It names the key that does the same.
pub fn control(ui: &mut Ui, line: Rect) -> Response {
    const SIGN: f32 = 14.0;
    const KEY: f32 = 9.0;
    let words = text::line(ui, &NAME, theme::regular(14.0));
    let key = text::line(ui, "G", theme::semibold(13.0));
    let width = SIGN + 7.0 + words.size().x + KEY + key.size().x;
    let (right, left) = (Align2::RIGHT_CENTER, Align2::LEFT_CENTER);
    let rect = right.anchor_size(line.right_center(), vec2(width, 32.0));
    let response = ui.interact(rect, ui.id().with("find"), Sense::click());
    let name = format!("{NAME} (G)");
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &name));
    let touch = Touch::of(ui, &response);
    let color = theme::muted().lerp_to_gamma(theme::text(), touch.hover);
    motion::scaled(ui, rect.center(), 1.0 - 0.05 * touch.press, |ui| {
        let at = rect.left_center() + vec2(SIGN / 2.0, 0.0);
        paint_icon(ui.painter(), at, SIGN, Icon::Search, color);
        let at = rect.left_center() + vec2(SIGN + 7.0, 0.0);
        text::put(ui.painter(), at, left, words, color);
        text::put(ui.painter(), rect.right_center(), right, key, color);
    });
    focus_ring(ui, &response, rect.expand2(vec2(6.0, -3.0)), 9.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}
