//! Filings of a company and announcements about its stock in one list.

use eframe::egui::{Align, Align2, Ui, pos2};
use vs_core::chrono::{Datelike, NaiveDate};
use vs_core::{
    AiJob, AiTask, Country, Filing, FilingKind, Link, Origin, Source, Store, Symbol, tr, trf,
};

use super::ai::{self, Ask, Place};
use super::{Act, Cx};
use crate::format;
use crate::theme;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::motion;
use crate::ui::page;
use crate::ui::text;
use crate::ui::widgets::{Choice, icon_button, more, whole_on_hover, words, words_width};

/// Which of them are listed.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Shown {
    #[default]
    All,
    Critical,
    Notices,
}

/// What the user wants to do with them.
pub(super) enum Wanted {
    /// Every one that there is.
    All,
    /// One in short and in Korean.
    Summary(AiTask),
    /// Less again.
    Leave,
}

/// What a kind is called.
pub(super) fn kind(kind: FilingKind) -> &'static str {
    match kind {
        FilingKind::Periodic => tr!("정기 보고서", "Periodic report"),
        FilingKind::Earnings => tr!("실적", "Earnings"),
        FilingKind::Material => tr!("주요 사항", "Material event"),
        FilingKind::Capital => tr!("주식·자본", "Capital"),
        FilingKind::Dividend => tr!("배당", "Dividends"),
        FilingKind::Ownership => tr!("지분", "Ownership"),
        FilingKind::Notice => tr!("공지", "Notice"),
        FilingKind::Other => tr!("기타", "Other"),
    }
}

/// Why there may be none.
fn why_empty(store: &Store, symbol: &Symbol) -> String {
    let source = match symbol.country() {
        Country::Kr => Source::Dart,
        Country::Us => Source::Sec,
    };
    match (store.link(source), source) {
        (Link::Missing, Source::Dart) => tr!(
            "공시를 보려면 설정에서 OpenDART 키를 넣어 주세요. 무료로 받을 수 있습니다.",
            "To see filings, enter an OpenDART key in Settings. It is free."
        )
        .into(),
        (Link::Failed(why), _) => trf!(
            "공시를 받지 못했습니다. {why}",
            "Couldn't get the filings. {why}"
        ),
        (Link::Connecting, _) => tr!("공시를 받고 있습니다.", "Getting the filings.").into(),
        _ => tr!(
            "최근 공시나 공지가 없습니다.",
            "There are no recent filings or notices."
        )
        .into(),
    }
}

/// The newest ones, as many as fit next to something else.
pub(super) fn overview(ui: &mut Ui, cx: &mut Cx, symbol: &Symbol, most: usize) -> Option<Wanted> {
    let filings = cx.store.filings.get(symbol);
    let all = filings.map_or(&[][..], |f| f);
    let mut wanted = None;
    page::section(ui, tr!("공시", "Filings"), |ui| {
        if !all.is_empty()
            && more(
                ui,
                tr!("모두 보기", "See all"),
                tr!("모든 공시와 공지 보기", "See all filings and notices"),
            )
            .clicked()
        {
            wanted = Some(Wanted::All);
        }
    });
    if all.is_empty() {
        let text = match filings {
            Some(_) => why_empty(cx.store, symbol),
            None => tr!("공시를 기다리고 있습니다.", "Waiting for the filings.").into(),
        };
        page::empty(ui, &text, None);
        return wanted;
    }
    ui.add_space(-4.0);
    for filing in all.iter().take(most) {
        if row(ui, cx, filing, false) {
            wanted = Some(summary_of(filing));
        }
    }
    wanted
}

fn summary_of(filing: &Filing) -> Wanted {
    let id = filing.id.clone();
    Wanted::Summary(AiTask::Filing(filing.symbol.clone(), id))
}

/// Every one that is known, or only some of them.
pub(super) fn all(ui: &mut Ui, cx: &mut Cx, symbol: &Symbol, shown: &mut Shown) -> Option<Wanted> {
    let all = cx.store.filings.get(symbol).map_or(&[][..], |f| f);
    let critical = all.iter().filter(|f| f.is_critical).count();
    let mut wanted = None;
    let before = *shown;
    page::section(ui, tr!("공시와 공지", "Filings and notices"), |ui| {
        ui.add_space(-8.0);
        if icon_button(ui, Icon::Close, tr!("공시 접기", "Close filings"), true).clicked() {
            wanted = Some(Wanted::Leave);
        }
        ui.add_space(12.0);
        let important = trf!("중요 {critical}", "Important {critical}");
        let choices = [
            Choice::new(Shown::All, tr!("전체", "All"))
                .named(tr!("모든 공시와 공지", "All filings and notices")),
            Choice::new(Shown::Critical, &important)
                .named(tr!("중요한 공시와 공지", "Important filings and notices")),
            Choice::new(Shown::Notices, tr!("공지", "Notices"))
                .named(tr!("공지만", "Notices only")),
        ];
        let place = ui.available_rect_before_wrap();
        let place = place.with_min_x(place.right() - words_width(ui, &choices));
        words(ui, "filter", (place, Align::Max), shown, &choices);
    });
    let list: Vec<&Filing> = all
        .iter()
        .filter(|f| match before {
            Shown::All => true,
            Shown::Critical => f.is_critical,
            Shown::Notices => f.kind == FilingKind::Notice,
        })
        .collect();
    let lists = [before, *shown].map(|shown| shown as usize);
    motion::swap(ui, ui.id().with("filings"), lists, |ui| {
        if list.is_empty() {
            let text = match before {
                Shown::All => why_empty(cx.store, symbol),
                Shown::Critical => tr!(
                    "눈에 띄는 중요 공시가 없습니다.",
                    "There are no important filings."
                )
                .into(),
                Shown::Notices => {
                    tr!("최근 공지가 없습니다.", "There are no recent notices.").into()
                }
            };
            page::empty(ui, &text, None);
            return;
        }
        page::rows(ui, list.len(), ROW, |ui, i| {
            if row(ui, cx, list[i], true) {
                wanted = Some(summary_of(list[i]));
            }
        });
    });
    wanted
}

fn day(today: NaiveDate, filing: &Filing) -> String {
    if filing.date.year() == today.year() || (today - filing.date).num_days() < 300 {
        format::day(today, filing.date)
    } else {
        format::short_day(filing.date)
    }
}

/// What it is, where it was filed, and by whom, as far as that is known.
fn about(filing: &Filing) -> String {
    let mut about = format!("{} · {}", kind(filing.kind), filing.source);
    if let Some(form) = &filing.form {
        about += &format!(" {form}");
    }
    if let Some(submitter) = &filing.submitter {
        about += &format!(" · {submitter}");
    }
    about
}

/// A filing in short and in Korean. Returns whether the user has read enough.
pub(super) fn summary(ui: &mut Ui, cx: &mut Cx, symbol: &Symbol, id: &str, job: &AiJob) -> bool {
    let filings = cx.store.filings.get(symbol).into_iter().flatten();
    let filing = filings.clone().find(|f| f.id == id);
    let today = cx.now.date_naive();
    let about = filing.map(|f| {
        let about = format!("{} · {}", day(today, f), about(f));
        [f.title.clone(), about]
    });
    let place = Place {
        title: tr!("공시 요약", "Filing summary"),
        leave: tr!("요약 닫기", "Close summary"),
        is_sample: filing.is_some_and(|f| f.origin == Origin::Sample),
        about,
        address: filing.and_then(|f| f.url.as_deref()),
        is_wide: true,
    };
    ai::section(ui, cx, job, &place)
}

pub(super) const ROW: f32 = 54.0;

/// One of them. Without `is_whole` the way to its summary only appears under the pointer, in
/// the place of its day. Returns whether the user wants to read that.
fn row(ui: &mut Ui, cx: &mut Cx, filing: &Filing, is_whole: bool) -> bool {
    let name = format!("{}: {}", kind(filing.kind), filing.title);
    let today = cx.now.date_naive();
    let mut is_cut = false;
    let mut is_wanted = false;
    // There is nothing to read behind an announcement without a document.
    let is_readable = filing.url.is_some() || filing.origin == Origin::Sample;
    let has_summary = ai::is_on(cx.store) && is_readable;
    let response = page::row(ui, &filing.id, ROW, &name, |ui, rect, touch| {
        let (first, second) = (rect.center().y - 9.5, rect.center().y + 10.0);
        let right = Align2::RIGHT_CENTER;
        let mut end = rect.right();
        // How much of the way to the summary can be seen.
        let mut shown = if is_whole { 1.0 } else { touch.hover };
        if has_summary {
            let name = trf!("{} 한국어 요약", "Summary of {}", filing.title);
            let ask = Ask {
                text: tr!("요약", "Summary"),
                name: &name,
                task: AiTask::Filing(filing.symbol.clone(), filing.id.clone()),
                is_open: false,
            };
            let id = ui.id().with(("summary", &filing.id));
            if ui.data(|d| d.get_temp(id)).unwrap_or(false) {
                shown = 1.0;
            }
            let width = ask.width(ui);
            let at = pos2(rect.right(), rect.center().y);
            let has_focus = page::at_end(ui, id, at, width, |ui| {
                ui.multiply_opacity(shown);
                let (is_clicked, has_focus) = ask.show(ui, cx);
                is_wanted = is_clicked;
                has_focus
            });
            ui.data_mut(|d| d.insert_temp(id, has_focus));
            if is_whole {
                end -= width + 18.0;
            }
        }
        let when = text::number(ui, &day(today, filing), theme::regular(14.0));
        let width = when.size().x;
        let (y, opacity) = match is_whole {
            true => (rect.center().y, 1.0),
            false if has_summary => (first, 1.0 - shown),
            false => (first, 1.0),
        };
        let color = theme::muted().gamma_multiply(opacity);
        text::put(ui.painter(), pos2(end, y), right, when, color);
        end -= width + 16.0;
        let font = theme::semibold(15.0);
        let at = pos2(rect.left(), first);
        let room = end - rect.left();
        (_, is_cut) = text::paint_elided(ui, at, room, &filing.title, font, theme::text());
        let mut x = rect.left();
        if filing.is_critical {
            let font = theme::semibold(13.5);
            let at = pos2(x, second);
            let mark = text::paint(
                ui,
                at,
                Align2::LEFT_CENTER,
                tr!("중요", "Important"),
                font,
                theme::text(),
            );
            x = mark.right() + 6.0;
        }
        let font = theme::regular(13.5);
        let about = about(filing);
        let at = pos2(x, second);
        let (place, _) = text::paint_elided(ui, at, end - x, &about, font, theme::muted());
        if filing.url.is_some() {
            // It leads out of the app.
            let at = pos2(place.right() + 11.0, second);
            let color = theme::muted().gamma_multiply(touch.hover);
            paint_icon(ui.painter(), at, 11.0, Icon::Out, color);
        }
    });
    let response = whole_on_hover(response, is_cut, &filing.title);
    if let Some(url) = filing.url.as_ref().filter(|_| response.clicked()) {
        cx.act(Act::Browse(url.clone()));
    }
    is_wanted
}
