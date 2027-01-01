//! Filings of a company and announcements about its stock in one list.

use eframe::egui::{
    Align2, Color32, CornerRadius, Sense, Stroke, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::chrono::{Datelike, NaiveDate};
use vs_core::{AiJob, AiTask, Country, Filing, FilingKind, Link, Origin, Source, Store, Symbol};

use super::ai::{self, Ask, Place};
use super::{Act, Cx};
use crate::format;
use crate::theme;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::page::{self, INSET};
use crate::ui::text;
use crate::ui::widgets::{Choice, segmented, whole_on_hover};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Shown {
    #[default]
    All,
    Critical,
    Notices,
}

/// The icon of a kind and its name in a few letters.
pub(super) fn kind(kind: FilingKind) -> (Icon, &'static str) {
    match kind {
        FilingKind::Periodic => (Icon::Report, "정기 보고서"),
        FilingKind::Earnings => (Icon::Earnings, "실적"),
        FilingKind::Material => (Icon::Contract, "주요 사항"),
        FilingKind::Capital => (Icon::Capital, "주식·자본"),
        FilingKind::Dividend => (Icon::Dividend, "배당"),
        FilingKind::Ownership => (Icon::Owner, "지분"),
        FilingKind::Notice => (Icon::Notice, "공지"),
        FilingKind::Other => (Icon::Other, "기타"),
    }
}

/// Why there may be none.
fn why_empty(store: &Store, symbol: &Symbol) -> String {
    let source = match symbol.country() {
        Country::Kr => Source::Dart,
        Country::Us => Source::Sec,
    };
    match (store.link(source), source) {
        (Link::Missing, Source::Dart) => {
            "공시를 보려면 설정에서 OpenDART 키를 넣어 주세요. 무료로 받을 수 있습니다.".into()
        }
        (Link::Failed(why), _) => format!("공시를 받지 못했습니다. {why}"),
        (Link::Connecting, _) => "공시를 받고 있습니다.".into(),
        _ => "최근 공시나 공지가 없습니다.".into(),
    }
}

/// `height` is the room it has. What does not fit scrolls. Returns the summary that the user
/// wants to read.
pub(super) fn show(
    ui: &mut Ui,
    cx: &mut Cx,
    symbol: &Symbol,
    shown: &mut Shown,
    height: f32,
) -> Option<AiTask> {
    let filings = cx.store.filings.get(symbol);
    let mut wanted = None;
    page::tray(ui, height, |ui| {
        let all = filings.map_or(&[][..], |f| f);
        let is_sample = all.iter().any(|f| f.origin == Origin::Sample);
        let critical = all.iter().filter(|f| f.is_critical).count();
        page::heading(ui, "공시·공지", is_sample, |ui| {
            let important = format!("중요 {critical}");
            let choices = [
                Choice::new(Shown::All, "전체").named("모든 공시와 공지"),
                Choice::new(Shown::Critical, &important).named("중요한 공시와 공지"),
                Choice::new(Shown::Notices, "공지").named("공지만"),
            ];
            segmented(ui, shown, &choices, 30.0, None);
        });
        let list: Vec<&Filing> = all
            .iter()
            .filter(|f| match shown {
                Shown::All => true,
                Shown::Critical => f.is_critical,
                Shown::Notices => f.kind == FilingKind::Notice,
            })
            .collect();
        let room = height - page::HEADING;
        if filings.is_none() {
            page::empty(ui, room, Icon::Clock, "공시를 기다리고 있습니다.", None);
            return;
        }
        if list.is_empty() {
            let text = match shown {
                Shown::All => why_empty(cx.store, symbol),
                Shown::Critical => "눈에 띄는 중요 공시가 없습니다.".into(),
                Shown::Notices => "최근 공지가 없습니다.".into(),
            };
            page::empty(ui, room, Icon::Report, &text, None);
            return;
        }
        let salt = ("timeline", symbol, *shown as u8);
        page::list(ui, salt, room - 8.0, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            page::rows(ui, list.len(), ROW, |ui, i| {
                let before = i.checked_sub(1).map(|i| list[i]);
                if row(ui, cx, list[i], before, i + 1 == list.len()) {
                    let id = list[i].id.clone();
                    wanted = Some(AiTask::Filing(symbol.clone(), id));
                }
            });
        });
    });
    wanted
}

/// When it was filed, what it is and by whom, as far as that is known.
fn about(today: NaiveDate, filing: &Filing) -> String {
    let day = if filing.date.year() == today.year() || (today - filing.date).num_days() < 300 {
        format::day(today, filing.date)
    } else {
        format::short_day(filing.date)
    };
    let mut about = format!("{day} · {} · {}", kind(filing.kind).1, filing.source);
    if let Some(form) = &filing.form {
        about += &format!(" {form}");
    }
    if let Some(submitter) = &filing.submitter {
        about += &format!(" · {submitter}");
    }
    about
}

/// A filing in short and in Korean. Returns whether the user wants the list back.
pub(super) fn summary(
    ui: &mut Ui,
    cx: &mut Cx,
    symbol: &Symbol,
    id: &str,
    job: &AiJob,
    height: f32,
) -> bool {
    let filings = cx.store.filings.get(symbol).into_iter().flatten();
    let filing = filings.clone().find(|f| f.id == id);
    let today = cx.now.date_naive();
    let place = Place {
        title: "공시 요약",
        leave: "요약 닫고 공시 목록 보기",
        is_sample: filing.is_some_and(|f| f.origin == Origin::Sample),
        about: filing.map(|f| [f.title.clone(), about(today, f)]),
        address: filing.and_then(|f| f.url.as_deref()),
        height: Some(height),
        ..Place::default()
    };
    ai::tray(ui, cx, job, &place)
}

const ROW: f32 = 54.0;

/// Returns whether the user wants to read its summary.
fn row(ui: &mut Ui, cx: &mut Cx, filing: &Filing, before: Option<&Filing>, is_last: bool) -> bool {
    const TIME: f32 = 26.0;
    let (icon, kind_name) = kind(filing.kind);
    let name = format!("{kind_name}: {}", filing.title);
    let today = cx.now.date_naive();
    let mut is_cut = false;
    let mut is_wanted = false;
    // There is nothing to read behind an announcement without a document.
    let is_readable = filing.url.is_some() || filing.origin == Origin::Sample;
    let has_summary = ai::is_on(cx.store) && is_readable;
    let response = page::row(ui, &filing.id, ROW, &name, |ui, rect, _| {
        let center = pos2(rect.left() + TIME / 2.0 - 1.0, rect.center().y);
        let painter = ui.painter();
        // The line of time goes through all rows.
        let line = Stroke::new(1.5, Color32::from_white_alpha(0x1c));
        let top = if before.is_none() {
            center.y
        } else {
            rect.top()
        };
        let bottom = if is_last { center.y } else { rect.bottom() };
        painter.vline(center.x, top..=bottom, line);
        let (fill, color) = disc(filing.is_critical);
        painter.circle_filled(center, 14.5, theme::TRAY);
        painter.circle_filled(center, 12.5, fill);
        paint_icon(painter, center, 13.0, icon, color);

        let left = rect.left() + TIME + 12.0;
        let mut end = rect.right() - if filing.url.is_some() { 20.0 } else { 0.0 };
        if has_summary {
            let name = format!("{} 한국어 요약", filing.title);
            let ask = Ask {
                text: "요약",
                name: &name,
                task: AiTask::Filing(filing.symbol.clone(), filing.id.clone()),
                is_open: false,
                is_plain: true,
            };
            let id = ui.id().with(("summary", &filing.id));
            let at = pos2(end, rect.center().y);
            let width = ask.width(ui);
            is_wanted = page::at_end(ui, id, at, width, |ui| ask.show(ui, cx));
            end -= width + 10.0;
        }
        let font = theme::semibold(13.5);
        let at = pos2(left, rect.center().y - 9.5);
        (_, is_cut) = text::paint_elided(ui, at, end - left, &filing.title, font, theme::TEXT);
        let about = about(today, filing);
        let mut x = left;
        let y = rect.center().y + 10.0;
        if filing.is_critical {
            let font = theme::semibold(12.5);
            let at = pos2(x, y);
            let end = text::paint(ui, at, Align2::LEFT_CENTER, "중요", font, theme::TEXT);
            x = end.right() + 6.0;
        }
        let font = theme::regular(12.5);
        text::paint_elided(ui, pos2(x, y), end - x, &about, font, theme::QUIET);
        if filing.url.is_some() {
            let at = pos2(rect.right() - 6.0, rect.center().y);
            paint_icon(ui.painter(), at, 12.0, Icon::Out, theme::FAINT);
        }
    });
    let response = whole_on_hover(response, is_cut, &filing.title);
    if let Some(url) = filing.url.as_ref().filter(|_| response.clicked()) {
        cx.act(Act::Browse(url.clone()));
    }
    is_wanted
}

/// What lies behind the icon of a filing, and the icon. Critical ones are bright among
/// dark ones, which is seen at once without a color.
fn disc(is_critical: bool) -> (Color32, Color32) {
    if is_critical {
        (theme::KNOB, theme::ON_ACCENT)
    } else {
        (Color32::from_rgb(0x52, 0x5d, 0x66), theme::MUTED)
    }
}

/// The few critical ones of the last weeks in one line, above everything else.
pub(super) fn alert(ui: &mut Ui, store: &Store, symbol: &Symbol, today: NaiveDate) {
    const DAYS: i64 = 14;
    let filings = store.filings.get(symbol).map_or(&[][..], |f| f);
    let recent = filings
        .iter()
        .find(|f| f.is_critical && (today - f.date).num_days() <= DAYS);
    let Some(filing) = recent else { return };
    let size = vec2(ui.available_width(), 34.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| {
        let text = format!("중요 공시: {}", filing.title);
        WidgetInfo::labeled(WidgetType::Label, true, text)
    });
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::from(17.0), theme::WELL);
    let at = pos2(rect.left() + 18.0, rect.center().y);
    let (fill, color) = disc(true);
    painter.circle_filled(at, 11.0, fill);
    paint_icon(painter, at, 12.0, kind(filing.kind).0, color);
    let text = format!("{} · {}", format::day(today, filing.date), filing.title);
    let left = pos2(rect.left() + 38.0, rect.center().y);
    let font = theme::semibold(13.0);
    let room = rect.width() - 38.0 - INSET;
    text::paint_elided(ui, left, room, &text, font, theme::TEXT);
}
