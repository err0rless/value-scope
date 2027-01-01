//! A question to the assistant from everywhere, about the stock on screen or about all stocks
//! of the user. It also leads back to everything that has been answered since the start.

use eframe::egui::{
    Align, Align2, Context, CornerRadius, CursorIcon, Id, Key, Layout, Rect, Response, Sense, Ui,
    UiBuilder, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{AiJob, AiJobId, AiState, AiTask, Store, Symbol};

use super::{Act, Cx, ai};
use crate::format;
use crate::theme;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::inside;
use crate::ui::sheet::{self, Sheet};
use crate::ui::text;
use crate::ui::widgets::{Choice, Field, Touch, focus_ring, icon_button, segmented};

/// More of them are not worth a look.
const MOST: usize = 7;

pub(super) struct State {
    text: String,
    /// The stock that a question can be about.
    symbol: Option<Symbol>,
    is_about_it: bool,
    /// The question whose answer is shown instead of the list.
    shown: Option<AiTask>,
    is_new: bool,
}

impl State {
    /// `is_about_it` if the stock is on the screen.
    pub fn new(symbol: Option<Symbol>, is_about_it: bool) -> Self {
        Self {
            text: String::new(),
            is_about_it: is_about_it && symbol.is_some(),
            symbol,
            shown: None,
            is_new: true,
        }
    }

    pub fn with(self, task: AiTask) -> Self {
        Self {
            shown: Some(task),
            ..self
        }
    }

    pub fn shows(&self, task: &AiTask) -> bool {
        self.shown.as_ref() == Some(task)
    }

    fn about(&self) -> Option<Symbol> {
        self.symbol.clone().filter(|_| self.is_about_it)
    }

    fn ask(&mut self, cx: &mut Cx, question: &str) {
        let task = AiTask::Ask(self.about(), question.to_owned());
        let job = ai::find(cx.store, &task);
        // The same again would only take time.
        if !job.is_some_and(|job| matches!(job.state, AiState::Working | AiState::Done(_))) {
            cx.act(Act::Explain(task.clone()));
        }
        self.shown = Some(task);
    }
}

/// Questions about facts. None of them asks what to do.
const ABOUT_A_STOCK: [&str; 3] = [
    "최근 분기 실적에서 무엇이 달라졌나요?",
    "매출은 주로 어디에서 나오나요?",
    "최근 공시에서 확인할 내용은 무엇인가요?",
];
const ABOUT_ALL: [&str; 3] = [
    "오늘 내 종목과 관련된 소식은 무엇인가요?",
    "앞으로 확인할 경제 일정은 무엇인가요?",
    "소식이 가장 많은 종목은 어디이고, 왜 그런가요?",
];

/// Returns whether the sheet stays.
pub(super) fn show(
    ctx: &Context,
    cx: &mut Cx,
    state: &mut State,
    unread: &[AiJobId],
    from: Rect,
) -> bool {
    let sheet = Sheet {
        width: 600.0,
        from: Some(from),
        is_new: std::mem::take(&mut state.is_new),
        keeps_input: false,
        top: Some((ctx.content_rect().height() * 0.11).round()),
    };
    let is_first = sheet.is_new;
    let shown = sheet::show(ctx, "ask", sheet, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
        field(ui, cx, state, is_first);
        about(ui, cx.store, state);
        let height = (ctx.content_rect().height() * 0.58).min(500.0);
        // A question that was canceled has no answer, so the list comes back.
        let job = state.shown.as_ref().and_then(|t| ai::find(cx.store, t));
        match job {
            Some(job) => {
                answer(ui, cx, state, job, height);
                true
            }
            None => list(ui, cx, state, unread, height),
        }
    });
    shown.inner && !shown.is_left
}

fn field(ui: &mut Ui, cx: &mut Cx, state: &mut State, is_first: bool) {
    let id = Id::new("question field");
    let hint = match state.about() {
        Some(symbol) => format!("{}에 대해 궁금한 것", cx.store.name(&symbol)),
        None => "내 종목과 시장에 대해 궁금한 것".into(),
    };
    let field = Field {
        hint: &hint,
        height: 46.0,
        inset: [42.0, 50.0],
        ..Field::new("AI에 물어볼 내용", ui.available_width())
    };
    let size = vec2(field.width, field.height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let response = field.put(ui, id, rect, &mut state.text);
    if is_first {
        response.request_focus();
    }
    // Only now is the last syllable there that was still being put together.
    let is_entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let at = pos2(rect.left() + 21.0, rect.center().y);
    paint_icon(ui.painter(), at, 18.0, Icon::Sparkle, theme::MUTED);
    let question = state.text.trim().to_owned();
    let is_ready = !question.is_empty();
    let place =
        Rect::from_center_size(pos2(rect.right() - 24.0, rect.center().y), vec2(34.0, 34.0));
    let is_sent = send_button(ui, place, is_ready);
    if is_ready && (is_entered || is_sent) {
        state.ask(cx, &question);
        state.text.clear();
    }
    if is_entered {
        // For the next one.
        response.request_focus();
    }
}

fn send_button(ui: &mut Ui, rect: Rect, is_ready: bool) -> bool {
    let sense = crate::ui::widgets::sense(is_ready);
    let response = ui.interact(rect, Id::new("send question"), sense);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, is_ready, "질문 보내기"));
    let touch = Touch::of(ui, &response);
    let (fill, color) = match is_ready {
        true => (
            theme::ACCENT.lerp_to_gamma(theme::KNOB, 0.25 * touch.hover),
            theme::ON_ACCENT,
        ),
        false => (theme::SUNK, theme::QUIET),
    };
    let radius = rect.width() / 2.0 - 1.0 - touch.press;
    ui.painter().circle_filled(rect.center(), radius, fill);
    paint_icon(ui.painter(), rect.center(), 15.0, Icon::Send, color);
    focus_ring(ui, &response, rect.shrink(1.0), rect.width() / 2.0);
    let is_clicked = response.clicked();
    if is_ready {
        response.on_hover_cursor(CursorIcon::PointingHand);
    }
    is_clicked
}

/// What the question is about, as that decides what the assistant gets to read.
fn about(ui: &mut Ui, store: &Store, state: &mut State) {
    let size = vec2(ui.available_width(), 30.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut left = rect.left() + 4.0;
    if let Some(symbol) = &state.symbol {
        let name: String = match store.name(symbol) {
            name if name.chars().count() > 14 => {
                let start: String = name.chars().take(13).collect();
                format!("{}…", start.trim_end())
            }
            name => name.into(),
        };
        let place = rect.with_min_x(rect.left());
        let layout = Layout::left_to_right(Align::Center);
        left = inside(ui, "about", place, layout, |ui| {
            let choices = [
                Choice::new(true, &name).named("이 종목에 대해"),
                Choice::new(false, "내 종목 전체").named("내 종목 전체에 대해"),
            ];
            let response = segmented(ui, &mut state.is_about_it, &choices, 30.0, None);
            response.rect.right() + 12.0
        });
    }
    let at = pos2(left, rect.center().y);
    let text = "질문마다 따로 답하며, 앞의 질문은 기억하지 않습니다.";
    let font = theme::regular(12.5);
    text::paint_elided(ui, at, rect.right() - left, text, font, theme::QUIET);
}

fn answer(ui: &mut Ui, cx: &mut Cx, state: &mut State, job: &AiJob, height: f32) {
    let AiTask::Ask(symbol, question) = &job.task else {
        return;
    };
    page_title(ui, cx.store, state, symbol.as_ref(), question);
    sheet::scroll(ui, ("question", job.id), height - 60.0, |ui| {
        let inner = ui.available_rect_before_wrap().shrink2(vec2(4.0, 0.0));
        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            ai::show(ui, cx, job, false);
        });
    });
}

/// The question, and the way back to the list.
fn page_title(
    ui: &mut Ui,
    store: &Store,
    state: &mut State,
    symbol: Option<&Symbol>,
    question: &str,
) {
    const END: f32 = 42.0;
    let width = ui.available_width();
    let font = theme::semibold(17.0);
    let galley = text::wrapped(ui, question, font, width - END - 4.0, 4);
    let about = match symbol {
        Some(symbol) => store.name(symbol).to_owned(),
        None => "내 종목 전체".into(),
    };
    let size = vec2(width, galley.size().y + 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, question));
    let at = pos2(rect.left() + 4.0, rect.top() + 8.0);
    let font = theme::regular(12.5);
    text::paint_elided(ui, at, width - END, &about, font, theme::MUTED);
    let at = pos2(rect.left() + 4.0, rect.top() + 21.0);
    ui.painter().galley(at, galley, theme::TEXT);
    let place = Rect::from_min_max(pos2(rect.right() - END, rect.top()), rect.max);
    let layout = Layout::right_to_left(Align::Min);
    inside(ui, "back", place, layout, |ui| {
        if icon_button(ui, Icon::Close, "질문 목록으로", true).clicked() {
            state.shown = None;
        }
    });
}

/// Questions to start with, and what has been answered. Returns whether the sheet stays.
fn list(ui: &mut Ui, cx: &mut Cx, state: &mut State, unread: &[AiJobId], height: f32) -> bool {
    let store = cx.store;
    let mut stays = true;
    sheet::scroll(ui, "questions", height, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        title(ui, "예를 들면");
        let questions = match state.about() {
            Some(_) => ABOUT_A_STOCK,
            None => ABOUT_ALL,
        };
        for question in questions {
            let end = |ui: &mut Ui, rect: Rect| {
                let at = rect.right_center() - vec2(6.0, 0.0);
                paint_icon(ui.painter(), at, 11.0, Icon::Forward, theme::FAINT);
            };
            if row(ui, question, Icon::Sparkle, question, 20.0, end).clicked() {
                state.ask(cx, question);
            }
        }
        let recent = recent(store);
        if recent.is_empty() {
            return;
        }
        ui.add_space(6.0);
        title(ui, "최근 답변");
        for job in recent {
            let name = ai::title(store, &job.task);
            let (note, color) = match &job.state {
                AiState::Working => {
                    let passed = ai::seconds(ui.ctx(), cx.now, job);
                    (format!("작성 중 {}", ai::duration(passed)), theme::TEXT)
                }
                AiState::Failed(_) => ("실패".into(), theme::CAUTION),
                _ => (format::ago(cx.now, job.asked), theme::MUTED),
            };
            let is_unread = unread.contains(&job.id);
            let galley = text::number(ui, &note, theme::regular(12.5));
            let room = galley.size().x + if is_unread { 24.0 } else { 12.0 };
            let end = |ui: &mut Ui, rect: Rect| {
                let right = Align2::RIGHT_CENTER;
                let end = text::put(ui.painter(), rect.right_center(), right, galley, color);
                if is_unread {
                    let at = pos2(end.left() - 9.0, rect.center().y);
                    ui.painter().circle_filled(at, 3.5, theme::TEXT);
                }
            };
            let icon = match job.task {
                AiTask::Company(_) => Icon::Stock,
                AiTask::Filing(..) => Icon::Report,
                AiTask::Briefing => Icon::News,
                AiTask::Ask(..) | AiTask::Rule(..) => Icon::Sparkle,
            };
            if row(ui, job.id, icon, &name, room, end).clicked() {
                match &job.task {
                    AiTask::Ask(..) => state.shown = Some(job.task.clone()),
                    other => {
                        cx.act(Act::Read(other.clone()));
                        stays = false;
                    }
                }
            }
        }
    });
    stays
}

/// The latest answer to each request. A filled-in form is not something to come back to.
fn recent(store: &Store) -> Vec<&AiJob> {
    let mut recent: Vec<&AiJob> = Vec::new();
    for job in &store.ai_jobs {
        let is_known = recent.iter().any(|known| known.task == job.task);
        let is_gone = job.state == AiState::Canceled || matches!(job.task, AiTask::Rule(..));
        if !is_known && !is_gone && recent.len() < MOST {
            recent.push(job);
        }
    }
    recent
}

fn title(ui: &mut Ui, text: &str) {
    let size = vec2(ui.available_width(), 30.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = pos2(rect.left() + 10.0, rect.center().y + 1.0);
    let font = theme::semibold(12.5);
    text::paint(ui, at, Align2::LEFT_CENTER, text, font, theme::MUTED);
}

/// A line that can be clicked, with something at its end.
fn row(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    icon: Icon,
    text: &str,
    end_width: f32,
    end: impl FnOnce(&mut Ui, Rect),
) -> Response {
    const ROW: f32 = 40.0;
    let size = vec2(ui.available_width(), ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let response = ui.interact(rect, ui.id().with(("row", id)), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, text));
    let touch = Touch::of(ui, &response);
    let lit = rect.shrink2(vec2(0.0, 1.0));
    let round = CornerRadius::from(theme::RADIUS + 1.0);
    ui.painter().rect_filled(lit, round, touch.veil());
    let inner = rect.shrink2(vec2(12.0, 0.0));
    let at = pos2(inner.left() + 8.0, rect.center().y);
    paint_icon(ui.painter(), at, 15.0, icon, theme::MUTED);
    let at = pos2(inner.left() + 28.0, rect.center().y);
    let room = inner.right() - end_width - at.x;
    text::paint_elided(ui, at, room, text, theme::regular(14.0), theme::TEXT);
    end(ui, inner);
    focus_ring(ui, &response, lit, theme::RADIUS);
    response.on_hover_cursor(CursorIcon::PointingHand)
}
