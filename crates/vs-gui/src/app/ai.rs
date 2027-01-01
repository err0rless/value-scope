//! What an assistant writes, always marked as what it is. An answer is only text: nothing in
//! here can order anything, and only addresses that the app has sent along can be opened.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    Align2, Context, CornerRadius, CursorIcon, Galley, Pos2, Rect, Sense, Stroke, Ui, UiBuilder,
    Vec2, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{AiAnswer, AiJob, AiPoint, AiSection, AiState, AiTask, Command, Store, Time};

use super::ticket::{Note, note};
use super::{Act, Cx, Page};
use crate::format;
use crate::theme;
use crate::ui::glass;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::motion::{self, Spring};
use crate::ui::page::{self, INSET};
use crate::ui::text;
use crate::ui::widgets::{
    Button, Emphasis, Touch, focus_ring, icon_button, put_tag, skeleton, tag_width, whole_on_hover,
};

/// Without a tool nothing on the pages mentions any of this.
pub(super) fn is_on(store: &Store) -> bool {
    store.ai.tool.is_some()
}

/// The last time that somebody asked for this. What was canceled doesn't count.
pub(super) fn find<'a>(store: &'a Store, task: &AiTask) -> Option<&'a AiJob> {
    let mut jobs = store.ai_jobs.iter();
    jobs.find(|job| job.task == *task && job.state != AiState::Canceled)
}

/// What was asked for, in a few words.
pub(super) fn title(store: &Store, task: &AiTask) -> String {
    match task {
        AiTask::Company(symbol) => format!("{} 정리", store.name(symbol)),
        AiTask::Filing(symbol, id) => {
            let filings = store.filings.get(symbol).into_iter().flatten();
            let title = filings.clone().find(|f| f.id == *id).map(|f| &*f.title);
            format!("{} · {}", store.name(symbol), title.unwrap_or("공시 요약"))
        }
        AiTask::Briefing => "내 종목 브리핑".into(),
        AiTask::Ask(_, question) => question.clone(),
        AiTask::Rule(..) => "규칙 양식 채우기".into(),
    }
}

/// How many seconds it has been working. The screen is drawn again after the next one.
pub(super) fn seconds(ctx: &Context, now: Time, job: &AiJob) -> u64 {
    let passed = (now - job.asked).num_milliseconds().max(0) as u64;
    ctx.request_repaint_after(Duration::from_millis(1000 - passed % 1000));
    passed / 1000
}

/// `12초`, `1분 5초`.
pub(super) fn duration(seconds: u64) -> String {
    match seconds {
        ..60 => format!("{seconds}초"),
        _ => format!("{}분 {}초", seconds / 60, seconds % 60),
    }
}

/// A button that asks for something, or leads to the answer if there is one.
pub(super) struct Ask<'a> {
    pub text: &'a str,
    /// What screen readers say.
    pub name: &'a str,
    pub task: AiTask,
    /// Whether the answer is shown.
    pub is_open: bool,
    /// One of many in a list, which do without the icon.
    pub is_plain: bool,
}

impl Ask<'_> {
    const HEIGHT: f32 = 28.0;
    const PADDING: f32 = 11.0;
    const FRONT: f32 = 20.0;
    const SIZE: f32 = 12.5;

    fn front(&self) -> f32 {
        if self.is_plain { 0.0 } else { Self::FRONT }
    }

    pub fn width(&self, ui: &Ui) -> f32 {
        let words = text::line(ui, self.text, theme::semibold(Self::SIZE));
        words.size().x + self.front() + 2.0 * Self::PADDING
    }

    /// Returns whether it was clicked. It has asked already if there was no answer yet.
    pub fn show(self, ui: &mut Ui, cx: &mut Cx) -> bool {
        let job = find(cx.store, &self.task);
        let font = theme::semibold(Self::SIZE);
        let words = text::line(ui, self.text, font.clone());
        let size = vec2(self.width(ui), Self::HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let passed = match job.map(|job| (job, &job.state)) {
            Some((job, AiState::Working)) => Some(duration(seconds(ui.ctx(), cx.now, job))),
            _ => None,
        };
        response.widget_info(|| {
            let name = match &passed {
                Some(passed) => format!("{}, {passed}째 작성 중", self.name),
                None => self.name.to_owned(),
            };
            WidgetInfo::selected(WidgetType::Button, true, self.is_open, name)
        });
        let touch = Touch::of(ui, &response);
        let open = motion::on(
            ui.ctx(),
            response.id.with("open"),
            self.is_open,
            Spring::QUICK,
        );
        let is_known = matches!(
            job.map(|job| &job.state),
            Some(AiState::Working | AiState::Done(_))
        );
        // It keeps its width, so nothing next to it moves while the seconds pass.
        let words = match &passed {
            Some(passed) => text::number(ui, passed, font),
            None => words,
        };
        motion::scaled(ui, rect.center(), 1.0 - 0.03 * touch.press, |ui| {
            let round = CornerRadius::from(Self::HEIGHT / 2.0);
            let fill = touch.fill().lerp_to_gamma(theme::FILL_PRESSED, open);
            let painter = ui.painter();
            painter.rect_filled(rect, round, fill);
            let color = if is_known { theme::TEXT } else { theme::MUTED };
            let mut color_of_words = theme::TEXT;
            if self.is_plain {
                color_of_words = color.lerp_to_gamma(theme::TEXT, touch.hover);
            } else {
                let at = rect.left_center() + vec2(Self::PADDING + 7.0, 0.0);
                paint_icon(painter, at, 14.0, Icon::Sparkle, color);
            }
            let area = rect.with_min_x(rect.left() + self.front());
            let (at, anchor) = match self.is_plain {
                true => (area.center(), Align2::CENTER_CENTER),
                false => (
                    area.left_center() + vec2(Self::PADDING, 0.0),
                    Align2::LEFT_CENTER,
                ),
            };
            text::put(painter, at, anchor, words, color_of_words);
        });
        focus_ring(ui, &response, rect, Self::HEIGHT / 2.0);
        let is_clicked = response.clicked();
        response.on_hover_cursor(CursorIcon::PointingHand);
        if is_clicked && !is_known {
            cx.act(Act::Explain(self.task));
        }
        is_clicked
    }
}

/// An answer on a page, in a tray of its own.
#[derive(Default)]
pub(super) struct Place<'a> {
    pub title: &'a str,
    /// What the button is called that closes it.
    pub leave: &'a str,
    /// What it was made from is made up.
    pub is_sample: bool,
    /// The document it is about: its title, something about it, and its address.
    pub about: Option<[String; 2]>,
    pub address: Option<&'a str>,
    /// What does not fit scrolls. Otherwise the tray is as high as the answer.
    pub height: Option<f32>,
    /// Sections can stand next to each other.
    pub is_wide: bool,
}

/// Returns whether the user wants to close it.
pub(super) fn tray(ui: &mut Ui, cx: &mut Cx, job: &AiJob, place: &Place) -> bool {
    let mut is_left = false;
    page::tray(ui, place.height.unwrap_or(0.0), |ui| {
        page::heading(ui, place.title, place.is_sample, |ui| {
            is_left = icon_button(ui, Icon::Close, place.leave, true).clicked();
            let is_done = matches!(job.state, AiState::Done(_));
            if is_done && icon_button(ui, Icon::Refresh, "새로 작성", true).clicked() {
                cx.act(Act::Explain(job.task.clone()));
            }
            if let Some(address) = place.address {
                let original = Button::new("원문").icon(Icon::Out).small();
                if original.emphasis(Emphasis::Quiet).show(ui).clicked() {
                    cx.act(Act::Browse(address.into()));
                }
            }
        });
        let Some(height) = place.height else {
            inset(ui, cx, job, place);
            return;
        };
        let room = height - page::HEADING - 8.0;
        page::list(ui, ("answer", job.id), room, |ui| {
            inset(ui, cx, job, place);
        });
    });
    is_left
}

fn inset(ui: &mut Ui, cx: &mut Cx, job: &AiJob, place: &Place) {
    let inner = ui.available_rect_before_wrap().shrink2(vec2(INSET, 0.0));
    let builder = UiBuilder::new().id_salt(("inset", job.id)).max_rect(inner);
    ui.scope_builder(builder, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
        if let Some([title, about]) = &place.about {
            paragraph(ui, title, 15.0, true);
            ui.add_space(3.0);
            text::paragraph(ui, about, 12.5, theme::QUIET);
            ui.add_space(14.0);
        }
        show(ui, cx, job, place.is_wide);
    });
    ui.add_space(INSET - 4.0);
}

/// Text with room between its lines.
fn paragraph(ui: &mut Ui, text: &str, size: f32, is_strong: bool) {
    let font = if is_strong {
        theme::semibold(size)
    } else {
        theme::regular(size)
    };
    let width = ui.available_width();
    let galley = text::prose(ui, text, font, width);
    let size = vec2(width, galley.size().y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    ui.painter().galley(rect.min, galley, theme::TEXT);
}

/// The answer, how long it is taking, or why there is none.
pub(super) fn show(ui: &mut Ui, cx: &mut Cx, job: &AiJob, is_wide: bool) {
    let state = std::mem::discriminant(&job.state);
    let t = motion::appear(ui.ctx(), ui.id().with(("state", state)), Spring::SMOOTH);
    ui.multiply_opacity(t.clamp(0.0, 1.0));
    match &job.state {
        AiState::Working => working(ui, cx, job),
        AiState::Done(answer) => self::answer(ui, cx, answer, is_wide),
        AiState::Failed(why) => failed(ui, cx, &job.task, why),
        AiState::Canceled => {}
    }
}

// --- While it works -------------------------------------------------------------

fn working(ui: &mut Ui, cx: &mut Cx, job: &AiJob) {
    let passed = seconds(ui.ctx(), cx.now, job);
    let tool = cx.store.ai.tool.map_or("AI", |tool| tool.name());
    ui.add_space(4.0);
    lines(ui, passed);
    ui.add_space(12.0);
    let size = vec2(ui.available_width(), 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let text = format!("{tool}가 읽고 있습니다");
    let time = duration(passed);
    response
        .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, format!("{text}, {time}째")));
    let font = theme::semibold(14.0);
    let left = Align2::LEFT_CENTER;
    let end = text::paint(ui, rect.left_center(), left, &text, font, theme::TEXT);
    let at = pos2(end.right() + 8.0, rect.center().y);
    text::paint_number(ui, at, left, &time, theme::regular(13.5), theme::MUTED);
    ui.add_space(3.0);
    let about = "보통 1~2분 안에 끝납니다. 다른 화면을 봐도 계속합니다.";
    text::paragraph(ui, about, 13.0, theme::QUIET);
    ui.add_space(12.0);
    if Button::new("취소").named("작성 취소").show(ui).clicked() {
        cx.send(Command::CancelAi(job.id));
    }
    ui.add_space(4.0);
}

/// A lens that goes along lines of text, one step each second. Most of the time it rests, so
/// that it neither draws the eyes nor keeps the processor busy.
fn lines(ui: &mut Ui, seconds: u64) {
    const LINES: [f32; 4] = [0.93, 1.0, 0.86, 0.55];
    const STEP: f32 = 25.0;
    const STOPS: usize = 4;
    const LENS: Vec2 = vec2(64.0, 27.0);
    let width = ui.available_width().min(440.0);
    let size = vec2(width, LINES.len() as f32 * STEP);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let left = |line: usize| pos2(rect.left(), rect.top() + (line as f32 + 0.5) * STEP);
    for (i, share) in LINES.iter().enumerate() {
        skeleton(ui, left(i), width * share, 9.0);
    }
    let step = match motion::is_still(ui.ctx()) {
        true => STOPS + 1,
        false => seconds as usize % (LINES.len() * STOPS),
    };
    let (line, stop) = (step / STOPS, step % STOPS);
    let way = width * LINES[line] - LENS.x;
    let x = LENS.x / 2.0 + way * stop as f32 / (STOPS - 1) as f32;
    let follow = |name: &str, place: f32| {
        motion::follow(ui.ctx(), ui.id().with(name), place, Spring::SMOOTH)
    };
    let at = rect.min
        + vec2(
            follow("lens x", x),
            follow("lens y", left(line).y - rect.top()),
        );
    let lens = Rect::from_center_size(at, LENS);
    glass::lens(ui.painter(), lens, LENS.y / 2.0, 1.0);
}

fn failed(ui: &mut Ui, cx: &mut Cx, task: &AiTask, why: &str) {
    note(ui, why, Note::Problem);
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let again = Button::new("다시 시도").icon(Icon::Refresh);
        if again.show(ui).clicked() {
            cx.act(Act::Explain(task.clone()));
        }
        let settings = Button::new("AI 설정").emphasis(Emphasis::Quiet);
        if settings.show(ui).clicked() {
            cx.act(Act::Go(Page::Settings));
        }
    });
}

// --- What it has answered -------------------------------------------------------

/// The sources that an answer refers to, numbered in the order in which it does. It was
/// given many more than these.
struct Cited(Vec<usize>);

impl Cited {
    fn of(answer: &AiAnswer) -> Self {
        let mut list = Vec::new();
        let points = answer.sections.iter().flat_map(|s| &s.points);
        for source in points.flat_map(|p| &p.sources) {
            if *source < answer.sources.len() && !list.contains(source) {
                list.push(*source);
            }
        }
        Self(list)
    }

    /// Positions in the list.
    fn by(&self, point: &AiPoint) -> Vec<usize> {
        let place = |source: &usize| self.0.iter().position(|cited| cited == source);
        let mut places: Vec<usize> = point.sources.iter().filter_map(place).collect();
        places.sort_unstable();
        places
    }
}

const BARE: &str = "근거 없음";
const SIZE: f32 = 14.0;
/// Between two sections next to each other.
const BETWEEN: f32 = 40.0;

/// A point, with the numbers of its sources behind the last word.
struct Said {
    galley: Arc<Galley>,
    marks: Vec<(usize, Rect)>,
    /// Where it says that nothing backs it.
    bare: Option<Pos2>,
    height: f32,
}

impl Said {
    /// The room for the dot in front.
    const FRONT: f32 = 15.0;

    fn new(ui: &Ui, point: &AiPoint, cited: &Cited, width: f32) -> Self {
        let font = theme::regular(SIZE);
        let room = width - Self::FRONT;
        let galley = text::prose(ui, &point.text, font.clone(), room);
        let line = ui.fonts_mut(|f| f.row_height(&font));
        let last = galley.rows.last().map_or(Rect::ZERO, |row| row.rect());
        let mut at = pos2(last.right() + 7.0, last.top() + line / 2.0);
        let mut place = |width: f32| {
            if at.x + width > room {
                at = pos2(0.0, at.y + text::leading(SIZE));
            }
            let rect = Align2::LEFT_CENTER.anchor_size(at, vec2(width, 17.0));
            at.x = rect.right() + 4.0;
            rect.translate(vec2(Self::FRONT, 0.0))
        };
        let sources = cited.by(point);
        let bare = sources
            .is_empty()
            .then(|| place(tag_width(ui, BARE)).left_center());
        let marks: Vec<(usize, Rect)> = sources
            .into_iter()
            .map(|source| {
                let digits = (source + 1).to_string().len() as f32;
                (source, place(11.0 + 7.5 * digits))
            })
            .collect();
        let marked = marks.last().map(|(_, rect)| rect.bottom());
        let marked = marked.or(bare.map(|at| at.y + 10.0)).unwrap_or(0.0);
        // The space below the last line belongs to what follows.
        let height = (last.top() + line).max(marked);
        Self {
            galley,
            marks,
            bare,
            height,
        }
    }

    fn show(&self, ui: &mut Ui, cx: &mut Cx, answer: &AiAnswer, cited: &Cited, at: Pos2) {
        let size = vec2(self.galley.size().x + Self::FRONT, self.height);
        let id = ui.id().with(("point", at.x as i32, at.y as i32));
        let response = ui.interact(Rect::from_min_size(at, size), id, Sense::hover());
        response.widget_info(|| {
            let text = self.galley.text();
            let text = match self.bare {
                Some(_) => format!("{text} ({BARE})"),
                None => text.to_owned(),
            };
            WidgetInfo::labeled(WidgetType::Label, true, text)
        });
        let painter = ui.painter();
        let dot = at + vec2(3.0, 9.0);
        let color = if self.bare.is_some() {
            // Hollow, as nothing is behind it.
            painter.circle_stroke(dot, 2.6, Stroke::new(1.2, theme::MUTED));
            theme::MUTED
        } else {
            painter.circle_filled(dot, 2.4, theme::DATA);
            theme::TEXT
        };
        let text = at + vec2(Self::FRONT, 0.0);
        painter.galley(text, self.galley.clone(), color);
        if let Some(bare) = self.bare {
            put_tag(ui, at + bare.to_vec2(), BARE);
            let why = "어느 자료에서 나온 내용인지 밝히지 않았습니다. 사실인지 직접 확인해 주세요.";
            response.on_hover_text(why);
        }
        for (i, (source, rect)) in self.marks.iter().enumerate() {
            let rect = rect.translate(at.to_vec2());
            let id = id.with(("mark", i));
            mark(ui, cx, answer, (*source, cited.0[*source]), rect, id);
        }
    }
}

/// The number of a source. It says which one that is, and opens it.
fn mark(
    ui: &mut Ui,
    cx: &mut Cx,
    answer: &AiAnswer,
    (place, source): (usize, usize),
    rect: Rect,
    id: eframe::egui::Id,
) {
    let source = &answer.sources[source];
    let response = ui.interact(rect.expand(2.0), id, Sense::click());
    response.widget_info(|| {
        let name = format!("근거 {}: {}", place + 1, source.title);
        WidgetInfo::labeled(WidgetType::Link, true, name)
    });
    let touch = Touch::of(ui, &response);
    number(ui, rect, place, touch);
    focus_ring(ui, &response, rect, 6.0);
    open_on_click(cx, response, source.url.as_deref(), &source.title);
}

fn number(ui: &Ui, rect: Rect, place: usize, touch: Touch) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::from(6.0), touch.fill());
    let color = theme::MUTED.lerp_to_gamma(theme::TEXT, touch.hover);
    let font = theme::semibold(11.5);
    let text = (place + 1).to_string();
    text::paint(ui, rect.center(), Align2::CENTER_CENTER, &text, font, color);
}

/// Only the address of a source is ever opened, never one from the text of an answer.
fn open_on_click(
    cx: &mut Cx,
    response: eframe::egui::Response,
    address: Option<&str>,
    title: &str,
) {
    let Some(address) = address else {
        response.on_hover_text(format!("{title}\n앱에 표시된 자료입니다."));
        return;
    };
    if response.clicked() {
        cx.act(Act::Browse(address.into()));
    }
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("{title}\n브라우저에서 열기"));
}

/// A section, laid out for a width.
struct Laid {
    title: Arc<Galley>,
    points: Vec<Said>,
    height: f32,
}

impl Laid {
    const TITLE: f32 = 26.0;
    const SPACE: f32 = 9.0;
    /// Below the last point.
    const END: f32 = 22.0;

    fn new(ui: &Ui, section: &AiSection, cited: &Cited, width: f32) -> Self {
        let title = text::elided(ui, &section.title, theme::semibold(13.0), width);
        let points = section.points.iter();
        let points: Vec<Said> = points.map(|p| Said::new(ui, p, cited, width)).collect();
        let heights: f32 = points.iter().map(|p| p.height + Self::SPACE).sum();
        Self {
            title,
            points,
            height: Self::TITLE + heights - Self::SPACE + Self::END,
        }
    }

    fn show(&self, ui: &mut Ui, cx: &mut Cx, answer: &AiAnswer, cited: &Cited, at: Pos2) {
        ui.painter().galley(at, self.title.clone(), theme::MUTED);
        let mut y = at.y + Self::TITLE;
        for point in &self.points {
            point.show(ui, cx, answer, cited, pos2(at.x, y));
            y += point.height + Self::SPACE;
        }
    }
}

/// How many of the sections stand in the first of two columns. They are read one column
/// after the other, and both should be about as high.
fn split(heights: &[f32]) -> usize {
    let whole: f32 = heights.iter().sum();
    let higher = |count: usize| {
        let first: f32 = heights[..count].iter().sum();
        first.max(whole - first)
    };
    let counts = 1..heights.len().max(2);
    counts
        .min_by(|a, b| higher(*a).total_cmp(&higher(*b)))
        .unwrap_or(1)
}

fn answer(ui: &mut Ui, cx: &mut Cx, answer: &AiAnswer, is_wide: bool) {
    byline(ui, cx, answer);
    ui.add_space(13.0);
    paragraph(ui, &answer.summary, 15.5, false);
    ui.add_space(20.0);
    let cited = Cited::of(answer);
    let whole = ui.available_width();
    let is_wide = is_wide && whole > 700.0 && answer.sections.len() > 1;
    let (count, width) = match is_wide {
        true => (2, ((whole - BETWEEN) / 2.0).floor()),
        false => (1, whole),
    };
    let sections = answer.sections.iter();
    let laid: Vec<Laid> = sections.map(|s| Laid::new(ui, s, &cited, width)).collect();
    let heights: Vec<f32> = laid.iter().map(|section| section.height).collect();
    let first = if is_wide { split(&heights) } else { laid.len() };
    let high = |part: &[f32]| part.iter().sum::<f32>();
    let height = high(&heights[..first]).max(high(&heights[first..]));
    let (rect, _) = ui.allocate_exact_size(vec2(whole, height), Sense::hover());
    let mut at = rect.min;
    for (i, section) in laid.iter().enumerate() {
        if i == first {
            at = pos2(rect.left() + width + BETWEEN, rect.top());
        }
        section.show(ui, cx, answer, &cited, at);
        at.y += section.height;
    }
    sources(ui, cx, answer, &cited, count);
}

const WARNING: &str = "틀릴 수 있으며 투자 조언이 아닙니다";

/// Who wrote it, and what it is not.
fn byline(ui: &mut Ui, cx: &Cx, answer: &AiAnswer) {
    const FRONT: f32 = 20.0;
    let who = format!(
        "AI({}) 작성 · {}",
        answer.tool.name(),
        format::ago(cx.now, answer.at)
    );
    let text = format!("{who} · {WARNING}");
    let width = ui.available_width();
    let font = theme::regular(12.5);
    let galley = match text::line(ui, &text, font.clone()) {
        line if line.size().x <= width - FRONT => line,
        // Two whole lines read better than one that breaks somewhere.
        _ => text::wrapped(ui, &format!("{who}\n{WARNING}"), font, width - FRONT, 3),
    };
    let size = vec2(width, galley.size().y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &text));
    let at = rect.min + vec2(7.0, 7.5);
    paint_icon(ui.painter(), at, 13.0, Icon::Sparkle, theme::MUTED);
    let at = rect.min + vec2(FRONT, 0.0);
    ui.painter().galley(at, galley, theme::QUIET);
}

fn sources(ui: &mut Ui, cx: &mut Cx, answer: &AiAnswer, cited: &Cited, columns: usize) {
    const ROW: f32 = 30.0;
    if cited.0.is_empty() {
        return;
    }
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, theme::LINE);
    ui.add_space(14.0);
    let size = vec2(ui.available_width(), 22.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = rect.left_center();
    let font = theme::semibold(13.0);
    text::paint(ui, at, Align2::LEFT_CENTER, "근거", font, theme::MUTED);
    ui.add_space(2.0);
    let rows = cited.0.len().div_ceil(columns);
    let size = vec2(ui.available_width(), rows as f32 * ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let width = (rect.width() - (columns - 1) as f32 * BETWEEN) / columns as f32;
    for (place, source) in cited.0.iter().enumerate() {
        let source = &answer.sources[*source];
        let at = vec2(
            (place / rows) as f32 * (width + BETWEEN),
            (place % rows) as f32 * ROW,
        );
        let row = Rect::from_min_size(rect.min + at, vec2(width, ROW));
        let lit = row.expand2(vec2(8.0, -1.0));
        let response = ui.interact(lit, ui.id().with(("source", place)), Sense::click());
        response.widget_info(|| {
            let name = format!("근거 {} 열기: {}", place + 1, source.title);
            WidgetInfo::labeled(WidgetType::Link, source.url.is_some(), name)
        });
        let touch = Touch::of(ui, &response);
        let round = CornerRadius::from(9.0);
        ui.painter().rect_filled(lit, round, touch.shade());
        let digits = (place + 1).to_string().len() as f32;
        let mark =
            Align2::LEFT_CENTER.anchor_size(row.left_center(), vec2(11.0 + 7.5 * digits, 17.0));
        number(ui, mark, place, Touch::default());
        let end = if source.url.is_some() { 22.0 } else { 0.0 };
        let at = pos2(row.left() + 31.0, row.center().y);
        let room = row.right() - end - at.x;
        let font = theme::regular(13.0);
        let (_, is_cut) = text::paint_elided(ui, at, room, &source.title, font, theme::MUTED);
        if source.url.is_some() {
            let at = row.right_center() - vec2(7.0, 0.0);
            let color = theme::FAINT.lerp_to_gamma(theme::TEXT, touch.hover);
            paint_icon(ui.painter(), at, 12.0, Icon::Out, color);
        }
        focus_ring(ui, &response, lit, 9.0);
        let response = whole_on_hover(response, is_cut, &source.title);
        if let Some(address) = &source.url {
            if response.clicked() {
                cx.act(Act::Browse(address.clone()));
            }
            response.on_hover_cursor(CursorIcon::PointingHand);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_columns_are_about_as_high() {
        assert_eq!(split(&[100.0, 100.0]), 1);
        assert_eq!(split(&[100.0, 90.0, 80.0, 70.0]), 2);
        assert_eq!(split(&[300.0, 50.0, 50.0, 50.0]), 1);
        assert_eq!(split(&[10.0, 10.0, 200.0]), 2);
    }
}
