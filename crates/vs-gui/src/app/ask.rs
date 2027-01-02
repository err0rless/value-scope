//! A question to the assistant from everywhere, about the stock on screen or about all stocks
//! of the user. It also leads back to everything that has been answered since the start.

use eframe::egui::{
    Align, Align2, Color32, Context, CursorIcon, Id, Key, Layout, Rect, Response, Sense, Ui,
    WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{
    AiJob, AiJobId, AiState, AiTask, Phrase, Store, Symbol, is_english, phrase, tr, trf,
};

use super::{Act, Cx, ai};
use crate::format::{self, own};
use crate::theme;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::inside;
use crate::ui::page;
use crate::ui::sheet::{self, Sheet};
use crate::ui::text;
use crate::ui::widgets::{
    AROUND_WORD, Choice, Field, Touch, focus_ring, icon_button, words, words_width,
};

/// More of them are not worth a look.
const MOST: usize = 7;

pub(super) struct State {
    text: String,
    /// The stock that a question can be about.
    symbol: Option<Symbol>,
    is_about_it: bool,
    /// What the user has pointed at on its page, as in [`AiTask::Ask`].
    seen: Option<String>,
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
            seen: None,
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

    pub fn about(self, seen: String) -> Self {
        Self {
            is_about_it: self.symbol.is_some(),
            seen: Some(seen),
            ..self
        }
    }

    pub fn shows(&self, task: &AiTask) -> bool {
        self.shown.as_ref() == Some(task)
    }

    fn subject(&self) -> Option<Symbol> {
        self.symbol.clone().filter(|_| self.is_about_it)
    }

    fn ask(&mut self, cx: &mut Cx, question: &str) {
        let task = AiTask::Ask(self.subject(), self.seen.clone(), question.to_owned());
        let job = ai::find(cx.store, &task);
        // The same again would only take time.
        if !job.is_some_and(|job| matches!(job.state, AiState::Working | AiState::Done(_))) {
            cx.act(Act::Explain(task.clone()));
        }
        self.shown = Some(task);
    }
}

/// Questions about facts. None of them asks what to do.
const ABOUT_A_STOCK: [Phrase; 3] = [
    phrase(
        "최근 분기 실적에서 무엇이 달라졌나요?",
        "What changed in the latest quarter?",
    ),
    phrase(
        "매출은 주로 어디에서 나오나요?",
        "Where does most of the revenue come from?",
    ),
    phrase(
        "최근 공시에서 확인할 내용은 무엇인가요?",
        "What should I check in the recent filings?",
    ),
];
const ABOUT_WHAT_IS_SEEN: [Phrase; 3] = [
    phrase("이거 괜찮은 건가요?", "Is this a healthy figure?"),
    phrase("왜 이런 값이 나왔나요?", "Why is the value like this?"),
    phrase("앞으로도 계속될 수 있나요?", "Can it go on like this?"),
];
const ABOUT_ALL: [Phrase; 3] = [
    phrase(
        "오늘 내 종목과 관련된 소식은 무엇인가요?",
        "What is the news on my stocks today?",
    ),
    phrase(
        "앞으로 확인할 경제 일정은 무엇인가요?",
        "Which economic events are coming up?",
    ),
    phrase(
        "소식이 가장 많은 종목은 어디이고, 왜 그런가요?",
        "Which stock has the most news, and why?",
    ),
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
        // A question that was canceled has no answer, so the list comes back.
        let job = state.shown.as_ref().and_then(|t| ai::find(cx.store, t));
        match state.seen.clone() {
            // The answer says itself what it is about.
            Some(_) if job.is_some() => {}
            Some(seen) => pointed_at(ui, cx.store, state, &seen),
            None => about(ui, cx.store, state),
        }
        let height = (ctx.content_rect().height() * 0.58).min(500.0);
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
    let hint = match state.subject() {
        _ if state.seen.is_some() => tr!("이것에 대해 궁금한 것", "Ask about this").into(),
        Some(symbol) => trf!(
            "{}에 대해 궁금한 것",
            "Ask about {}",
            cx.store.name(&symbol)
        ),
        None => tr!(
            "내 종목과 시장에 대해 궁금한 것",
            "Ask about your stocks and the markets"
        )
        .into(),
    };
    let field = Field {
        hint: &hint,
        height: 46.0,
        inset: [44.0, 50.0],
        ..Field::new(
            tr!("AI에 물어볼 내용", "Question for AI"),
            ui.available_width(),
        )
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
    paint_icon(ui.painter(), at, 18.0, Icon::Sparkle, theme::muted());
    let question = state.text.trim().to_owned();
    let is_ready = !question.is_empty();
    let place =
        Rect::from_center_size(pos2(rect.right() - 24.0, rect.center().y), vec2(34.0, 34.0));
    let is_sent = send_button(ui, place, tr!("질문 보내기", "Send question"), is_ready);
    if is_ready && (is_entered || is_sent) {
        state.ask(cx, &question);
        state.text.clear();
    }
    if is_entered {
        // For the next one.
        response.request_focus();
    }
}

/// At the end of a field whose words go to the assistant.
pub(super) fn send_button(ui: &mut Ui, rect: Rect, name: &str, is_ready: bool) -> bool {
    let sense = crate::ui::widgets::sense(is_ready);
    let response = ui.interact(rect, Id::new(("send", name)), sense);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, is_ready, name));
    let touch = Touch::of(ui, &response);
    let (fill, color) = match is_ready {
        true => (
            theme::solid().lerp_to_gamma(Color32::WHITE, 0.1 * touch.hover),
            theme::on_solid(),
        ),
        false => (theme::well(), theme::muted()),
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
    let size = vec2(ui.available_width(), 24.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut left = rect.left();
    if let Some(symbol) = &state.symbol {
        // Latin letters are narrower.
        let most = if is_english() { 20 } else { 14 };
        let name: String = match store.name(symbol) {
            name if name.chars().count() > most => {
                let start: String = name.chars().take(most - 1).collect();
                format!("{}…", start.trim_end())
            }
            name => name.into(),
        };
        let choices = [
            Choice::new(true, &name).named(tr!("이 종목에 대해", "About this stock")),
            Choice::new(false, tr!("내 종목 전체", "All my stocks"))
                .named(tr!("내 종목 전체에 대해", "About all my stocks")),
        ];
        left += AROUND_WORD;
        let place = (rect.with_min_x(left), Align::Min);
        words(ui, "about", place, &mut state.is_about_it, &choices);
        left += words_width(ui, &choices) + AROUND_WORD + 16.0;
    }
    let text = tr!(
        "질문마다 따로 답하며, 앞의 질문은 기억하지 않습니다.",
        "Each question is answered on its own, without the earlier ones."
    );
    let galley = text::elided(ui, text, theme::regular(13.0), rect.right() - left);
    // Alone it starts where everything does.
    let (at, anchor) = match state.symbol {
        Some(_) => (rect.right_center(), Align2::RIGHT_CENTER),
        None => (rect.left_center(), Align2::LEFT_CENTER),
    };
    text::put(ui.painter(), at, anchor, galley, theme::muted());
}

/// What the next questions are about, and a way to ask about the whole stock instead.
fn pointed_at(ui: &mut Ui, store: &Store, state: &mut State, seen: &str) {
    const END: f32 = 42.0;
    let (title, rest) = seen.split_once('\n').unwrap_or((seen, ""));
    let name = state
        .symbol
        .as_ref()
        .map_or("", |symbol| store.name(symbol));
    let width = ui.available_width() - END;
    let words = text::wrapped(ui, rest, theme::regular(13.5), width, 2);
    let size = vec2(ui.available_width(), words.size().y + 29.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let said = trf!("{name} {title}에 대해", "About {name}, {title}");
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &said));
    let at = pos2(rect.left(), rect.top() + 11.0);
    let font = theme::regular(15.0);
    let (named, _) = text::paint_elided(ui, at, width * 0.5, name, font, theme::muted());
    let at = pos2(named.right() + 8.0, at.y);
    let room = rect.left() + width - at.x;
    let font = theme::semibold(15.0);
    text::paint_elided(ui, at, room, title, font, theme::text());
    let at = pos2(rect.left(), rect.top() + 27.0);
    ui.painter().galley(at, words, theme::muted());
    let place = rect.with_min_x(rect.right() - END);
    let layout = Layout::right_to_left(Align::Min);
    inside(ui, "whole stock", place, layout, |ui| {
        if icon_button(
            ui,
            Icon::Close,
            tr!("이 항목 빼고 묻기", "Ask without this item"),
            true,
        )
        .clicked()
        {
            state.seen = None;
            state.shown = None;
        }
    });
}

fn answer(ui: &mut Ui, cx: &mut Cx, state: &mut State, job: &AiJob, height: f32) {
    let AiTask::Ask(symbol, seen, question) = &job.task else {
        return;
    };
    /// Scrolls with the answer. The light around its first line needs it.
    const ROOM: f32 = 6.0;
    ui.spacing_mut().item_spacing.y -= ROOM;
    let about = match symbol {
        Some(symbol) => cx.store.name(symbol),
        None => tr!("내 종목 전체", "All my stocks"),
    };
    let about = match seen {
        Some(seen) => format!("{about} · {}", ai::first_line(seen)),
        None => about.to_owned(),
    };
    page_title(ui, state, &about, &own::told(question));
    sheet::scroll(ui, ("question", job.id), height - 60.0 + ROOM, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
        ui.add_space(ROOM);
        ai::show(ui, cx, job, false);
    });
}

/// The question, and the way back to the list.
fn page_title(ui: &mut Ui, state: &mut State, about: &str, question: &str) {
    const END: f32 = 42.0;
    let width = ui.available_width();
    let font = theme::semibold(20.0);
    let galley = text::wrapped(ui, question, font, width - END, 4);
    let size = vec2(width, galley.size().y + 34.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, question));
    let at = pos2(rect.left(), rect.top() + 16.0);
    let font = theme::regular(13.0);
    text::paint_elided(ui, at, width - END, about, font, theme::muted());
    let at = pos2(rect.left(), rect.top() + 29.0);
    ui.painter().galley(at, galley, theme::text());
    let place = rect.with_min_x(rect.right() - END);
    let layout = Layout::right_to_left(Align::Min);
    inside(ui, "back", place, layout, |ui| {
        if icon_button(
            ui,
            Icon::Close,
            tr!("질문 목록으로", "Back to questions"),
            true,
        )
        .clicked()
        {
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
        title(ui, tr!("예를 들면", "For example"));
        let questions = match state.subject() {
            _ if state.seen.is_some() => ABOUT_WHAT_IS_SEEN,
            Some(_) => ABOUT_A_STOCK,
            None => ABOUT_ALL,
        };
        for question in questions.map(Phrase::get) {
            if row(ui, question, Icon::Sparkle, question, 0.0, |_, _| {}).clicked() {
                state.ask(cx, question);
            }
        }
        let recent = recent(store);
        if recent.is_empty() {
            return;
        }
        ui.add_space(10.0);
        title(ui, tr!("최근 답변", "Recent answers"));
        for job in recent {
            let name = ai::title(store, &job.task);
            let name = own::told(&name);
            let (note, color) = match &job.state {
                AiState::Working => {
                    let passed = ai::seconds(ui.ctx(), cx.now, job);
                    (
                        trf!("작성 중 {}", "Writing, {}", ai::duration(passed)),
                        theme::text(),
                    )
                }
                AiState::Failed(_) => (tr!("실패", "Failed").into(), theme::text()),
                _ => (format::ago(cx.now, job.asked), theme::muted()),
            };
            let is_unread = unread.contains(&job.id);
            let galley = text::number(ui, &note, theme::regular(13.5));
            let room = galley.size().x + if is_unread { 24.0 } else { 12.0 };
            let end = |ui: &mut Ui, rect: Rect| {
                let right = Align2::RIGHT_CENTER;
                let end = text::put(ui.painter(), rect.right_center(), right, galley, color);
                if is_unread {
                    let at = pos2(end.left() - 9.0, rect.center().y);
                    ui.painter().circle_filled(at, 3.5, theme::text());
                }
            };
            let icon = match job.task {
                AiTask::Company(_) => Icon::Stock,
                AiTask::Filing(..) => Icon::Report,
                AiTask::Briefing => Icon::News,
                AiTask::Ask(..) | AiTask::Rule(..) | AiTask::Screen(_) => Icon::Sparkle,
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
        let is_gone = job.state == AiState::Canceled
            || matches!(job.task, AiTask::Rule(..) | AiTask::Screen(_));
        if !is_known && !is_gone && recent.len() < MOST {
            recent.push(job);
        }
    }
    recent
}

fn title(ui: &mut Ui, text: &str) {
    let size = vec2(ui.available_width(), 30.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let font = theme::regular(13.0);
    text::paint(
        ui,
        rect.left_center(),
        Align2::LEFT_CENTER,
        text,
        font,
        theme::muted(),
    );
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
    const LEFT: f32 = 27.0;
    page::row(ui, ("row", id), ROW, text, |ui, rect, _| {
        let at = rect.left_center() + vec2(8.0, 0.0);
        paint_icon(ui.painter(), at, 16.0, icon, theme::muted());
        let at = rect.left_center() + vec2(LEFT, 0.0);
        let room = rect.width() - LEFT - end_width;
        text::paint_elided(ui, at, room, text, theme::regular(14.5), theme::text());
        end(ui, rect);
    })
}
