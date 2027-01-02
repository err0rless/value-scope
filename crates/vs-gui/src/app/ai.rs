//! What an assistant writes, always marked as what it is. An answer is only text: nothing in
//! here can order anything, and only addresses that the app has sent along can be opened.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, FontId, Galley, Id, Pos2, Rect, RectAlign,
    Response, Sense, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{
    AiAnswer, AiEffort, AiJob, AiModels, AiPoint, AiSection, AiState, AiTask, AiTool, Command,
    Phrase, Store, Time, phrase, tr, trf,
};

use super::{Act, Cx, Page};
use crate::choices::Choices;
use crate::format::{self, own};
use crate::theme;
use crate::ui::chrome;
use crate::ui::glass;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::menus;
use crate::ui::motion::{self, Spring};
use crate::ui::page::{self, Note, note};
use crate::ui::text;
use crate::ui::widgets::{
    Button, Emphasis, Touch, focus_ring, icon_button, more, skeleton, whole_on_hover,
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

/// What the user has pointed at, without what it is made from.
pub(super) fn first_line(seen: &str) -> &str {
    seen.lines().next().unwrap_or_default()
}

/// What was asked for, in a few words.
pub(super) fn title(store: &Store, task: &AiTask) -> String {
    match task {
        AiTask::Company(symbol) => trf!("{} 정리", "{} overview", store.name(symbol)),
        AiTask::Filing(symbol, id) => {
            let filings = store.filings.get(symbol).into_iter().flatten();
            let title = filings.clone().find(|f| f.id == *id).map(|f| &*f.title);
            format!(
                "{} · {}",
                store.name(symbol),
                title.unwrap_or(tr!("공시 요약", "Filing summary"))
            )
        }
        AiTask::Briefing => tr!("내 종목 브리핑", "Briefing on my stocks").into(),
        AiTask::Ask(_, None, question) => question.clone(),
        AiTask::Ask(_, Some(seen), question) => format!("{} · {question}", first_line(seen)),
        AiTask::Rule(..) => tr!("규칙 양식 채우기", "Filling in the rule form").into(),
        AiTask::Screen(wish) => wish.clone(),
    }
}

/// How many seconds it has been working. The screen is drawn again after the next one.
pub(super) fn seconds(ctx: &Context, now: Time, job: &AiJob) -> u64 {
    let passed = (now - job.asked).num_milliseconds().max(0) as u64;
    // Never in less than a moment, or there would be frame after frame at the end of a second.
    let wait = (1000 - passed % 1000).max(50);
    ctx.request_repaint_after(Duration::from_millis(wait));
    passed / 1000
}

/// `12초`, `1분 5초`.
pub(super) fn duration(seconds: u64) -> String {
    match seconds {
        ..60 => trf!("{seconds}초", "{seconds} s"),
        _ => trf!("{}분 {}초", "{} min {} s", seconds / 60, seconds % 60),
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
}

impl Ask<'_> {
    const HEIGHT: f32 = 30.0;
    const PADDING: f32 = 12.0;
    const SIZE: f32 = 13.5;

    /// How wide the one in a list is.
    pub fn width(&self, ui: &Ui) -> f32 {
        let words = text::line(ui, self.text, theme::semibold(Self::SIZE));
        words.size().x + 2.0 * Self::PADDING
    }

    /// How long it has been working on that, and whether it has or will have an answer.
    fn state(&self, ui: &Ui, cx: &Cx) -> (Option<String>, bool) {
        let job = find(cx.store, &self.task);
        match job.map(|job| (job, &job.state)) {
            Some((job, AiState::Working)) => (Some(duration(seconds(ui.ctx(), cx.now, job))), true),
            Some((_, AiState::Done(_))) => (None, true),
            _ => (None, false),
        }
    }

    fn name(&self, passed: Option<&String>) -> String {
        match passed {
            Some(passed) => trf!(
                "{}, {passed}째 작성 중",
                "{}, writing for {passed}",
                self.name
            ),
            None => self.name.to_owned(),
        }
    }

    /// One of many in a list. Returns whether it was clicked, and whether it has the focus.
    /// It has asked already if there was no answer yet.
    pub fn show(self, ui: &mut Ui, cx: &mut Cx) -> (bool, bool) {
        let size = vec2(self.width(ui), Self::HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let (passed, is_known) = self.state(ui, cx);
        response.widget_info(|| {
            let name = self.name(passed.as_ref());
            WidgetInfo::selected(WidgetType::Button, true, self.is_open, name)
        });
        let touch = Touch::of(ui, &response);
        // It keeps its width, so nothing next to it moves while the seconds pass.
        let text = passed.as_deref().unwrap_or(self.text);
        let words = text::number(ui, text, theme::semibold(Self::SIZE));
        motion::scaled(ui, rect.center(), 1.0 - 0.03 * touch.press, |ui| {
            let round = CornerRadius::from(Self::HEIGHT / 2.0);
            let painter = ui.painter();
            painter.rect_filled(rect, round, touch.fill());
            let center = Align2::CENTER_CENTER;
            text::put(painter, rect.center(), center, words, theme::text());
        });
        focus_ring(ui, &response, rect, Self::HEIGHT / 2.0);
        let (is_clicked, has_focus) = (response.clicked(), response.has_focus());
        response.on_hover_cursor(CursorIcon::PointingHand);
        if is_clicked && !is_known {
            cx.act(Act::Explain(self.task));
        }
        (is_clicked, has_focus)
    }

    /// The one that a page has, on glass of its own. What lies below it was captured before.
    /// Returns whether it was clicked.
    pub fn float(self, ui: &mut Ui, cx: &mut Cx, rect: Rect) -> bool {
        let (passed, is_known) = self.state(ui, cx);
        let text = passed.as_deref().unwrap_or(self.text);
        let name = self.name(passed.as_ref());
        let response = chrome::capsule(ui, rect, Icon::Sparkle, text, &name, self.is_open);
        let is_clicked = response.clicked();
        if is_clicked && !is_known {
            cx.act(Act::Explain(self.task));
        }
        is_clicked
    }
}

/// An answer on a page.
#[derive(Default)]
pub(super) struct Place<'a> {
    pub title: &'a str,
    /// What the button is called that closes it.
    pub leave: &'a str,
    /// What it was made from is made up.
    pub is_sample: bool,
    /// The document it is about: its title, and something about it.
    pub about: Option<[String; 2]>,
    /// Where that is.
    pub address: Option<&'a str>,
    /// Sections can stand next to each other.
    pub is_wide: bool,
}

/// Returns whether the user wants to close it.
pub(super) fn section(ui: &mut Ui, cx: &mut Cx, job: &AiJob, place: &Place) -> bool {
    let mut is_left = false;
    page::section_about(ui, place.title, "", place.is_sample, |ui| {
        ui.add_space(-8.0);
        is_left = icon_button(ui, Icon::Close, place.leave, true).clicked();
        let is_done = matches!(job.state, AiState::Done(_));
        if is_done
            && icon_button(ui, Icon::Refresh, tr!("새로 작성", "Write again"), true).clicked()
        {
            cx.act(Act::Explain(job.task.clone()));
        }
        if let Some(address) = place.address {
            ui.add_space(6.0);
            if more(
                ui,
                tr!("원문", "Original"),
                tr!("브라우저에서 원문 열기", "Open the original in the browser"),
            )
            .clicked()
            {
                cx.act(Act::Browse(address.into()));
            }
        }
    });
    if let Some([title, about]) = &place.about {
        ui.add_space(2.0);
        paragraph(ui, title, 17.0, true);
        ui.add_space(4.0);
        text::paragraph(ui, about, 13.5, theme::muted());
        ui.add_space(16.0);
    }
    ui.push_id(("answer", job.id), |ui| show(ui, cx, job, place.is_wide));
    is_left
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
    ui.painter().galley(rect.min, galley, theme::text());
}

/// The answer, how long it is taking, or why there is none.
pub(super) fn show(ui: &mut Ui, cx: &mut Cx, job: &AiJob, is_wide: bool) {
    let state = std::mem::discriminant(&job.state);
    let t = motion::appear(ui.ctx(), ui.id().with(("state", state)), Spring::SMOOTH);
    ui.multiply_opacity(t.clamp(0.0, 1.0));
    match &job.state {
        AiState::Working => working(ui, cx, job),
        AiState::Done(_) if own::is_hidden() && is_private(cx, job) => hidden(ui, cx),
        AiState::Done(answer) => self::answer(ui, cx, answer, is_wide),
        AiState::Failed(why) => failed(ui, cx, &job.task, why),
        AiState::Canceled => {}
    }
}

/// Whether an answer may tell how much the user has: somebody has told the assistant, and it can
/// say so in any words.
fn is_private(cx: &Cx, job: &AiJob) -> bool {
    let has_told = |question: &str| own::has_amounts(question);
    let is_told = matches!(&job.task, AiTask::Ask(.., question) if has_told(question));
    is_told || cx.private.contains(&job.id)
}

/// In the place of such an answer.
fn hidden(ui: &mut Ui, cx: &mut Cx) {
    let why = tr!(
        "내 보유 수량이나 금액이 들어 있을 수 있어 답변을 가렸습니다.",
        "The answer is hidden, as it may contain your share counts or amounts."
    );
    if page::empty(ui, why, Some(tr!("자산 보기", "Show amounts"))) {
        cx.act(Act::Arrange(Choices {
            hides_money: false,
            ..cx.choices.clone()
        }));
    }
}

// --- Which model it is ----------------------------------------------------------

/// The models of the tool in use, if there are any to choose from.
pub(super) fn models(store: &Store) -> Option<(AiTool, &AiModels)> {
    let tool = store.ai.tool?;
    let models = store.ai_models.get(&tool)?;
    (models.all.len() > 1).then_some((tool, models))
}

/// Who has answered: the tool, and its model where that is known.
pub(super) fn author(answer: &AiAnswer) -> String {
    let tool = answer.tool.name();
    match &answer.model {
        Some(model) => format!("{tool} {model}"),
        None => tool.to_owned(),
    }
}

fn thinking(effort: AiEffort) -> String {
    trf!("추론 {}", "{} effort", effort.name())
}

/// The same, and how long it has thought.
fn signature(answer: &AiAnswer) -> String {
    let effort = answer.effort.map(thinking);
    let parts = [Some(author(answer)), effort];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    parts.join(", ")
}

/// Who answers from the next time on, if that is somebody else or thinks for another time.
fn successor(store: &Store, answer: &AiAnswer) -> Option<String> {
    let (tool, models) = models(store)?;
    let next = &models.current()?.name;
    if tool != answer.tool {
        return Some(format!("{} {next}", tool.name()));
    }
    if answer.model.as_ref()? != next {
        return Some(next.clone());
    }
    let next = models.effort()?;
    (answer.effort? != next).then(|| thinking(next))
}

/// What a button is called that opens them.
pub(super) fn models_label(models: &AiModels) -> String {
    let now = models.current().map_or("", |model| &model.name);
    trf!("AI 모델 고르기, 지금 {now}", "Choose AI model, now {now}")
}

/// A menu with all of them, and how long they think. What is chosen answers from the next time
/// on, and nothing is asked again because of it.
fn model_menu(cx: &mut Cx, button: &Response, (tool, models): (AiTool, &AiModels)) {
    menus::menu(
        button,
        tr!("AI 모델", "AI model"),
        RectAlign::BOTTOM_START,
        |ui| {
            model_choices(ui, cx, tool, models);
            if models.effort().is_some() {
                menus::heading(ui, tr!("추론 강도", "Reasoning effort"));
                effort_choices(ui, cx, tool, models);
            }
        },
    );
}

/// What is known about a choice, in a line.
fn hint(about: &str, is_usual: bool) -> String {
    let usual = if is_usual {
        tr!("기본", "default")
    } else {
        ""
    };
    let parts = [about, usual].into_iter().filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join(" · ")
}

pub(super) fn model_choices(ui: &mut Ui, cx: &mut Cx, tool: AiTool, models: &AiModels) {
    menus::heading(
        ui,
        &trf!(
            "다음 답변에 쓸 {} 모델",
            "{} model for the next answers",
            tool.name()
        ),
    );
    for (i, model) in models.all.iter().enumerate() {
        let is_chosen = models.current() == Some(model);
        let hint = hint("", i == 0);
        if menus::choice(ui, &model.name, &hint, is_chosen).clicked() && !is_chosen {
            cx.send(Command::SetAiModel(tool, model.id.clone()));
        }
    }
}

/// How long the model in use can think.
pub(super) fn effort_choices(ui: &mut Ui, cx: &mut Cx, tool: AiTool, models: &AiModels) {
    let Some(model) = models.current() else {
        return;
    };
    for &effort in &model.efforts {
        let about = match effort {
            AiEffort::Low => tr!("가장 빠름", "Fastest"),
            AiEffort::Medium => "",
            AiEffort::High => tr!("더 깊게 생각", "Thinks deeper"),
            AiEffort::Xhigh => tr!("몇 분 걸릴 수 있음", "May take minutes"),
            AiEffort::Max => tr!("가장 느림, 한도 소모 큼", "Slowest, uses much of the limit"),
        };
        let is_chosen = models.effort() == Some(effort);
        let hint = hint(about, model.effort == Some(effort));
        if menus::choice(ui, effort.name(), &hint, is_chosen).clicked() && !is_chosen {
            cx.send(Command::SetAiEffort(tool, effort));
        }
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
    let text = trf!("{tool}가 읽고 있습니다", "{tool} is reading");
    let time = duration(passed);
    response.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Label,
            true,
            trf!("{text}, {time}째", "{text}, for {time}"),
        )
    });
    let font = theme::semibold(14.0);
    let left = Align2::LEFT_CENTER;
    let end = text::paint(ui, rect.left_center(), left, &text, font, theme::text());
    let at = pos2(end.right() + 8.0, rect.center().y);
    text::paint_number(ui, at, left, &time, theme::regular(13.5), theme::muted());
    ui.add_space(3.0);
    let effort = models(cx.store).and_then(|(_, models)| models.effort());
    let about = if effort.is_some_and(AiEffort::is_slow) {
        tr!(
            "추론 강도가 높아 몇 분 걸릴 수 있습니다. 다른 화면을 봐도 계속합니다.",
            "This effort may take a few minutes. It goes on while you look at other pages."
        )
    } else {
        tr!(
            "보통 1~2분 안에 끝납니다. 다른 화면을 봐도 계속합니다.",
            "Usually done in 1–2 minutes. It goes on while you look at other pages."
        )
    };
    text::paragraph(ui, about, 13.0, theme::muted());
    ui.add_space(12.0);
    if Button::new(tr!("취소", "Cancel"))
        .named(tr!("작성 취소", "Cancel writing"))
        .show(ui)
        .clicked()
    {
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
        let again = Button::new(tr!("다시 시도", "Try again")).icon(Icon::Refresh);
        if again.show(ui).clicked() {
            cx.act(Act::Explain(task.clone()));
        }
        let settings = Button::new(tr!("AI 설정", "AI settings")).emphasis(Emphasis::Quiet);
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

/// What a point says that comes from no source, at the place where their numbers would be.
const BARE: Phrase = phrase("AI 배경지식", "AI's own knowledge");
const WHY_BARE: Phrase = phrase(
    "앱이 넘긴 자료가 아니라 AI가 원래 알던 내용입니다. 최신이 아닐 수 있습니다.",
    "Not from the data of the app, but what the AI already knew. It may be out of date.",
);
const SIZE: f32 = 15.0;
/// Between two sections next to each other.
const BETWEEN: f32 = 56.0;

/// A point, with the numbers of its sources behind the last word.
struct Said {
    galley: Arc<Galley>,
    marks: Vec<(usize, Rect)>,
    /// Where it says that it has none.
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
        let bare = sources.is_empty().then(|| {
            let width = text::line(ui, &BARE, Self::small()).size().x;
            place(width).left_center()
        });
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

    fn small() -> FontId {
        theme::regular(12.5)
    }

    fn show(
        &self,
        ui: &mut Ui,
        cx: &mut Cx,
        answer: &AiAnswer,
        cited: &Cited,
        (at, id): (Pos2, Id),
    ) {
        let size = vec2(self.galley.size().x + Self::FRONT, self.height);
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
        painter.circle_filled(at + vec2(3.0, 9.0), 2.4, theme::data());
        let text = at + vec2(Self::FRONT, 0.0);
        painter.galley(text, self.galley.clone(), theme::text());
        if let Some(bare) = self.bare {
            // Smaller letters stand on the same line as the others a little further down.
            let bare = at + bare.to_vec2() + vec2(0.0, 1.0);
            let left = Align2::LEFT_CENTER;
            text::paint(ui, bare, left, &BARE, Self::small(), theme::muted());
            let ctx = ui.ctx();
            ctx.accesskit_node_builder(response.id, |node| node.set_description(WHY_BARE.get()));
            response.on_hover_text(WHY_BARE.get());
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
    id: Id,
) {
    let source = &answer.sources[source];
    let response = ui.interact(rect.expand(2.0), id, Sense::click());
    response.widget_info(|| {
        let name = trf!("근거 {}: {}", "Source {}: {}", place + 1, source.title);
        WidgetInfo::labeled(WidgetType::Link, true, name)
    });
    let touch = Touch::of(ui, &response);
    motion::scaled(ui, rect.center(), 1.0 - 0.10 * touch.press, |ui| {
        number(ui, rect, place, touch);
    });
    focus_ring(ui, &response, rect, 6.0);
    open_on_click(cx, response, source.url.as_deref(), &source.title);
}

fn number(ui: &Ui, rect: Rect, place: usize, touch: Touch) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::from(6.0), touch.fill());
    let color = theme::muted().lerp_to_gamma(theme::text(), touch.hover);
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
        response.on_hover_text(trf!(
            "{title}\n앱에 표시된 자료입니다.",
            "{title}\nShown in the app."
        ));
        return;
    };
    if response.clicked() {
        cx.act(Act::Browse(address.into()));
    }
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(trf!(
            "{title}\n브라우저에서 열기",
            "{title}\nOpen in the browser"
        ));
}

/// A section, laid out for a width.
struct Laid {
    title: Arc<Galley>,
    points: Vec<Said>,
    height: f32,
}

impl Laid {
    const TITLE: f32 = 30.0;
    const SPACE: f32 = 10.0;
    /// Below the last point.
    const END: f32 = 30.0;

    fn new(ui: &Ui, section: &AiSection, cited: &Cited, width: f32) -> Self {
        let title = text::elided(ui, &section.title, theme::semibold(15.0), width);
        let points = section.points.iter();
        let points: Vec<Said> = points.map(|p| Said::new(ui, p, cited, width)).collect();
        let heights: f32 = points.iter().map(|p| p.height + Self::SPACE).sum();
        Self {
            title,
            points,
            height: Self::TITLE + heights - Self::SPACE + Self::END,
        }
    }

    fn show(
        &self,
        ui: &mut Ui,
        cx: &mut Cx,
        answer: &AiAnswer,
        cited: &Cited,
        (at, id): (Pos2, Id),
    ) {
        ui.painter().galley(at, self.title.clone(), theme::text());
        let mut y = at.y + Self::TITLE;
        for (i, point) in self.points.iter().enumerate() {
            let place = (pos2(at.x, y), id.with(i));
            point.show(ui, cx, answer, cited, place);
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
    ui.add_space(14.0);
    paragraph(ui, &answer.summary, 17.0, false);
    ui.add_space(26.0);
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
        let id = ui.id().with(("section", i));
        section.show(ui, cx, answer, &cited, (at, id));
        at.y += section.height;
    }
    sources(ui, cx, answer, &cited, count);
}

const WARNING: Phrase = phrase(
    "틀릴 수 있으며 투자 조언이 아닙니다",
    "May be wrong, not investment advice",
);

/// Who wrote it, and what it is not. The name opens the models for the next answer, and what is
/// chosen there is told right behind it: this answer stays what it is.
fn byline(ui: &mut Ui, cx: &mut Cx, answer: &AiAnswer) {
    const FRONT: f32 = 20.0;
    /// For the sign that there are others.
    const SIGN: f32 = 17.0;
    let models = models(cx.store);
    let name = signature(answer);
    let next = successor(cx.store, answer).map(|next| trf!("다음부터 {next}", "Next time {next}"));
    let written = format::ago(cx.now, answer.at);
    let sign = if models.is_some() { SIGN } else { 0.0 };
    let width = ui.available_width();
    let who = text::elided(ui, &name, theme::regular(13.5), width - FRONT - sign);
    let about = trf!("AI 작성 · {written}", "Written by AI · {written}");
    let parts = next
        .as_deref()
        .into_iter()
        .chain([about.as_str(), &WARNING]);
    let (parts, height) = flow(ui, parts, [FRONT, FRONT + who.size().x + sign]);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let heard = [
        trf!(
            "AI({name}) 작성 · {written}",
            "Written by AI ({name}) · {written}"
        ),
        WARNING.into(),
    ];
    let heard: Vec<String> = heard.into_iter().chain(next.clone()).collect();
    let heard = heard.join(" · ");
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &heard));
    after_name(ui, rect.min, parts, next.is_some());
    let place = Rect::from_min_size(rect.min + vec2(FRONT, 0.0), who.size());
    let write = |ui: &Ui, color: Color32| {
        let at = rect.min + vec2(7.0, 7.5);
        paint_icon(ui.painter(), at, 13.0, Icon::Sparkle, color);
        ui.painter().galley(place.min, who, color);
    };
    let Some(models) = models else {
        write(ui, theme::muted());
        return;
    };
    let lit = Rect::from_x_y_ranges(rect.left()..=place.right() + 12.0, place.y_range());
    let lit = lit.expand2(vec2(6.0, 5.0));
    let button = ui.interact(lit, ui.id().with("model"), Sense::click());
    let label = || WidgetInfo::labeled(WidgetType::Button, true, models_label(models.1));
    button.widget_info(label);
    let touch = Touch::of(ui, &button);
    let round = CornerRadius::from(8.0);
    ui.painter().rect_filled(lit, round, touch.light());
    let color = theme::muted().lerp_to_gamma(theme::text(), touch.hover);
    write(ui, color);
    let at = pos2(place.right() + 9.0, place.center().y);
    paint_icon(ui.painter(), at, 11.0, Icon::Choose, color);
    focus_ring(ui, &button, lit.shrink(2.0), 6.0);
    model_menu(cx, &button, models);
}

/// Something in a line, and how far it is from the start of the first one.
type Part = (Vec2, Arc<Galley>);

/// Lays out what goes on behind something, and how high all of it is. What doesn't fit begins a
/// line of its own: two whole lines read better than one that breaks somewhere. Lines begin at
/// `left`, and the first one is taken up to `end`.
fn flow<'a>(
    ui: &Ui,
    parts: impl Iterator<Item = &'a str>,
    [left, end]: [f32; 2],
) -> (Vec<Part>, f32) {
    /// Between two lines, for the light around the name.
    const SPACE: f32 = 4.0;
    let width = ui.available_width();
    let font = || theme::regular(13.5);
    let line = text::line(ui, "AI", font()).size().y;
    let mut at = vec2(end, 0.0);
    let mut laid = Vec::new();
    for part in parts {
        let whole = text::line(ui, &format!(" · {part}"), font());
        if at.x + whole.size().x <= width {
            laid.push((at, whole.clone()));
            at.x += whole.size().x;
            continue;
        }
        let whole = text::wrapped(ui, part, font(), width - left, 2);
        let start = vec2(left, at.y + line + SPACE);
        laid.push((start, whole.clone()));
        at = start + whole.size() - vec2(0.0, line);
    }
    (laid, at.y + line)
}

/// What stands behind the name. When the model for the next answer comes in as the first part,
/// the others make room for it.
fn after_name(ui: &Ui, origin: Pos2, parts: Vec<Part>, has_next: bool) {
    let next = parts.first().filter(|(at, _)| has_next && at.y == 0.0);
    let room = next.map_or(0.0, |(_, part)| part.size().x);
    let made = motion::follow(ui.ctx(), ui.id().with("next"), room, Spring::SMOOTH);
    for (i, (at, part)) in parts.into_iter().enumerate() {
        let (place, color) = (origin + at, theme::muted());
        if i == 0 && room > 0.0 {
            // As far as there is room by now.
            let clip = Rect::from_min_size(place, vec2(made, part.size().y));
            let painter = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
            painter.galley(place, part, color.gamma_multiply((made / room).min(1.0)));
            continue;
        }
        let way = if at.y == 0.0 { made - room } else { 0.0 };
        ui.painter().galley(place + vec2(way, 0.0), part, color);
    }
}

fn sources(ui: &mut Ui, cx: &mut Cx, answer: &AiAnswer, cited: &Cited, columns: usize) {
    const ROW: f32 = 30.0;
    if cited.0.is_empty() {
        return;
    }
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, theme::line());
    ui.add_space(14.0);
    let size = vec2(ui.available_width(), 22.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = rect.left_center();
    let font = theme::semibold(13.0);
    text::paint(
        ui,
        at,
        Align2::LEFT_CENTER,
        tr!("근거", "Sources"),
        font,
        theme::muted(),
    );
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
            let name = trf!(
                "근거 {} 열기: {}",
                "Open source {}: {}",
                place + 1,
                source.title
            );
            WidgetInfo::labeled(WidgetType::Link, source.url.is_some(), name)
        });
        let touch = Touch::of(ui, &response);
        let round = CornerRadius::from(9.0);
        ui.painter().rect_filled(lit, round, touch.light());
        let digits = (place + 1).to_string().len() as f32;
        let mark =
            Align2::LEFT_CENTER.anchor_size(row.left_center(), vec2(11.0 + 7.5 * digits, 17.0));
        number(ui, mark, place, Touch::default());
        let end = if source.url.is_some() { 22.0 } else { 0.0 };
        let at = pos2(row.left() + 31.0, row.center().y);
        let room = row.right() - end - at.x;
        let font = theme::regular(13.0);
        let (_, is_cut) = text::paint_elided(ui, at, room, &source.title, font, theme::muted());
        if source.url.is_some() {
            let at = row.right_center() - vec2(7.0, 0.0);
            let color = theme::faint().lerp_to_gamma(theme::text(), touch.hover);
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
