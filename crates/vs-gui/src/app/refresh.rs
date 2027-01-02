//! The wish to have everything anew. Its button is on the pages that begin with something of
//! the present moment, and its arrow turns until there is an answer, wherever it was asked for.

use eframe::egui::{Context, Ui};
use vs_core::{Origin, Store, Time, tr};

use super::{Act, Cx, is_cut_off};
use crate::ui::motion;
use crate::ui::widgets::refresh_button;

/// What the user has asked for, and waits for.
pub(super) struct Refresh {
    since: f64,
    /// How new the amounts of the account were at that time. They come with all the rest.
    at: Option<Time>,
}

impl Refresh {
    pub fn new(ctx: &Context, store: &Store) -> Self {
        Self {
            since: ctx.input(|i| i.time),
            at: store.portfolio().and_then(|portfolio| portfolio.at),
        }
    }

    /// Whether something newer may still come.
    fn is_open(&self, ctx: &Context, store: &Store) -> bool {
        /// An answer may be there before anybody has seen that there was a question.
        const LEAST: f64 = 0.2;
        const MOST: f64 = 8.0;
        let seconds = ctx.input(|i| i.time) - self.since;
        let is_older = store.portfolio().is_some_and(|portfolio| {
            // Samples stay as they are.
            portfolio.at <= self.at && portfolio.origin != Origin::Sample
        });
        seconds < LEAST || (seconds < MOST && is_older && !is_cut_off(store))
    }
}

/// Asks for everything anew, like its key.
pub(super) fn button(ui: &mut Ui, cx: &mut Cx, refresh: Option<&Refresh>) {
    let waits = refresh.is_some_and(|refresh| refresh.is_open(ui.ctx(), cx.store));
    let turn = motion::spin(ui.ctx(), ui.id().with("turn"), waits);
    if refresh_button(ui, tr!("새로 고침 (F5)", "Refresh (F5)"), turn).clicked() {
        cx.act(Act::Refresh);
    }
}
