//! Conditions in words. An assistant turns them into the same ones that everybody can choose, so
//! what it has understood can be seen, and changed.

use eframe::egui::{Context, Id, Key, Layout, Rect, Sense, Ui, Vec2, pos2, vec2};
use vs_core::{AiState, AiTask, Command, Filter, Metric, Store, tr, trf};

use super::{State, Wanted};
use crate::app::{Act, Cx, ai, ask};
use crate::theme;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::inside;
use crate::ui::page::{self, Note};
use crate::ui::widgets::{Field, icon_button};

#[derive(Default)]
pub(super) struct Wish {
    text: String,
    /// What the assistant is working on.
    asked: Option<AiTask>,
    outcome: Option<Outcome>,
}

/// What has become of the words.
enum Outcome {
    /// Who has made conditions of them, and what of them couldn't be one.
    Done(String),
    Failed(String),
}

impl Wish {
    /// The conditions are others now.
    pub fn forget(&mut self) {
        self.outcome = None;
    }
}

/// What was asked for first decides which stocks come first.
fn order(filter: &Filter) -> (Metric, bool) {
    let mut metrics = filter.ranges.iter().map(|(metric, _)| *metric);
    let first = metrics.find(|metric| *metric != Metric::MarketCap);
    first.map_or((Metric::MarketCap, false), |metric| {
        (metric, metric.is_better_low())
    })
}

/// Takes over what the assistant has answered, once.
pub(super) fn take_answer(ctx: &Context, store: &Store, state: &mut State) {
    let Some(task) = &state.wish.asked else {
        return;
    };
    let outcome = match ai::find(store, task).map(|job| &job.state) {
        Some(AiState::Working) => return,
        Some(AiState::Done(answer)) => {
            let rest = answer.summary.trim();
            let filter = answer.filter.clone().unwrap_or_default();
            if filter == Filter::default() {
                let why = tr!(
                    "조건으로 바꿀 수 있는 내용을 찾지 못했습니다.",
                    "Nothing in it could be turned into filters."
                );
                let why = if rest.is_empty() { why } else { rest };
                Some(Outcome::Failed(why.into()))
            } else {
                let order = order(&filter);
                state.want(ctx, Wanted::new(filter, order));
                let text = {
                    let author = ai::author(answer);
                    trf!(
                        "AI({author})가 조건으로 옮겼습니다. {rest}",
                        "Turned into filters by AI ({author}). {rest}"
                    )
                };
                Some(Outcome::Done(text.trim_end().into()))
            }
        }
        Some(AiState::Failed(why)) => Some(Outcome::Failed(why.clone())),
        // It was canceled.
        Some(AiState::Canceled) | None => None,
    };
    state.wish.asked = None;
    state.wish.outcome = outcome;
}

/// The field for the words, and what has become of the last ones.
pub(super) fn show(ui: &mut Ui, cx: &mut Cx, wish: &mut Wish) {
    const HEIGHT: f32 = 42.0;
    const BUTTON: f32 = 32.0;
    const EDGE: f32 = 5.0;
    let store = cx.store;
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let job = wish.asked.as_ref().and_then(|task| ai::find(store, task));
    let passed = job.map(|job| ai::duration(ai::seconds(ui.ctx(), cx.now, job)));
    let field = Field {
        hint: tr!(
            "말로 적기: PER 15 아래, 매출 20% 성장",
            "P/E below 15, revenue up 20%"
        ),
        unit: passed.as_deref().unwrap_or_default(),
        inset: [38.0, BUTTON + 2.0 * EDGE],
        ..Field::new(
            tr!("찾는 조건을 말로 적기", "Describe what you look for"),
            rect.width(),
        )
    };
    let response = field.put(ui, Id::new("find wish"), rect, &mut wish.text);
    let is_entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let y = rect.center().y;
    let color = match job {
        Some(_) => theme::text(),
        None => theme::muted(),
    };
    let at = pos2(rect.left() + 20.0, y);
    paint_icon(ui.painter(), at, 16.0, Icon::Sparkle, color);
    let at = pos2(rect.right() - EDGE - BUTTON / 2.0, y);
    let place = Rect::from_center_size(at, Vec2::splat(BUTTON));
    if let Some(job) = job {
        let is_clicked = inside(ui, "cancel", place, Layout::default(), |ui| {
            icon_button(
                ui,
                Icon::Close,
                tr!("AI로 조건 채우기 취소", "Cancel filling in filters with AI"),
                true,
            )
            .clicked()
        });
        if is_clicked {
            cx.send(Command::CancelAi(job.id));
            wish.asked = None;
        }
    } else {
        let text = wish.text.trim();
        let is_ready = !text.is_empty();
        let is_sent = ask::send_button(
            ui,
            place,
            tr!("AI로 조건 채우기", "Fill in filters with AI"),
            is_ready,
        );
        if is_ready && (is_sent || is_entered) {
            let task = AiTask::Screen(text.into());
            cx.act(Act::Explain(task.clone()));
            wish.asked = Some(task);
            wish.outcome = None;
        }
    }
    if let Some(outcome) = &wish.outcome {
        ui.add_space(10.0);
        match outcome {
            Outcome::Done(text) => page::point(ui, Icon::Check, text),
            Outcome::Failed(why) => page::note(ui, why, Note::Problem),
        }
    }
}

#[cfg(test)]
mod tests {
    use vs_core::Range;

    use super::*;

    #[test]
    fn what_was_asked_for_first_decides_the_order() {
        let mut filter = Filter::default();
        assert_eq!(order(&filter), (Metric::MarketCap, false));
        // The size is rarely what somebody looks for.
        filter.set(Metric::MarketCap, Range::from(1e12));
        assert_eq!(order(&filter), (Metric::MarketCap, false));
        filter.set(Metric::Per, Range::up_to(15.0));
        filter.set(Metric::RevenueGrowth, Range::from(0.2));
        assert_eq!(order(&filter), (Metric::Per, true));
    }
}
