//! The charts behind a sentence, and a few words on how to read them.

use eframe::egui::{
    Align, Align2, CornerRadius, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{Decimal, Figures, Fundamentals, Part, Phrase, is_english, phrase, tr, trf};

use super::findings::{self, Subject};
use crate::app::figures::course::Courses;
use crate::app::figures::kind::{Kind, MULTIPLES};
use crate::app::figures::way;
use crate::chart::bars::{self, Figure, Unit};
use crate::format;
use crate::theme;
use crate::ui::page;
use crate::ui::text;
use crate::ui::widgets::{Choice, words};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum By {
    #[default]
    Years,
    Quarters,
}

#[derive(Default)]
pub struct State {
    by: By,
    /// What the user wants to see of what the stock has cost. What the sentence is about until
    /// then.
    multiple: Option<Kind>,
}

/// A chart over the years or the quarters: its name, what it counts, and where that stands.
type Series = (Phrase, Unit, Part);

/// As on the page of the stock.
const CHART: f32 = 168.0;
const BELOW_CHART: f32 = 30.0;

pub fn show(
    ui: &mut Ui,
    state: &mut State,
    f: &Fundamentals,
    courses: Option<&Courses>,
    subject: Subject,
) {
    const MARGINS: &[Series] = &[
        (
            phrase("영업이익률", "Operating margin"),
            Unit::Share,
            |f| f.margin(|f| f.operating_income),
        ),
        (phrase("순이익률", "Net margin"), Unit::Share, |f| {
            f.margin(|f| f.net_income)
        }),
    ];
    const RETURNS: &[Series] = &[(phrase("ROE", "ROE"), Unit::Share, Figures::roe)];
    const BUYBACKS: Phrase = phrase("자사주 매입", "Buybacks");
    const SHARES: Phrase = phrase("주식 수", "Number of shares");
    let money = Unit::Money(f.currency);
    let title = subject.name();
    match subject {
        Subject::Price => price(ui, state, f, courses),
        Subject::Growth => {
            let sales: &[Series] = &[
                (phrase("매출", "Revenue"), money, |f| f.revenue),
                (phrase("영업이익", "Operating income"), money, |f| {
                    f.operating_income
                }),
                (phrase("순이익", "Net income"), money, |f| f.net_income),
            ];
            results(ui, state, f, title, sales, true);
            explain(
                ui,
                tr!(
                    "영업이익은 매출에서 만들고 파는 데 든 비용을 뺀, 본업으로 번 돈입니다.",
                    "Operating income is what the core business earns: revenue minus the costs of making and selling."
                ),
            );
        }
        Subject::Profit if has_any(f, MARGINS) => {
            results(ui, state, f, title, MARGINS, true);
            explain(
                ui,
                tr!(
                    "매출 가운데 이익으로 남은 비율입니다. 순이익은 이자와 세금까지 뺀 것입니다.",
                    "The share of revenue left as profit. Net income is after interest and taxes, too."
                ),
            );
        }
        Subject::Profit => {
            results(ui, state, f, title, RETURNS, false);
            let about = Kind::Roe.about(f);
            explain(ui, &format!("{} {}", about.what, about.how));
        }
        Subject::Safety => safety(ui, f),
        Subject::Owners => {
            // Who gets nothing may still have to share it with more and more others.
            let given: &[Series] = &[
                (phrase("배당", "Dividends"), money, |f| f.dividends),
                (BUYBACKS, money, |f| f.buybacks),
                (SHARES, Unit::Shares, |f| f.shares),
            ];
            let shown = results(ui, state, f, title, given, false);
            if shown.contains(&SHARES) {
                explain(
                    ui,
                    tr!(
                        "주식 수가 늘면 한 주의 몫이 작아지고, 줄면 커집니다. 액면분할은 빼고 견줍니다.",
                        "More shares make the part of each one smaller, fewer make it larger. Stock splits are left out."
                    ),
                );
            } else if shown.contains(&BUYBACKS) {
                explain(
                    ui,
                    tr!(
                        "회사가 자기 주식을 사들이면 남은 주식이 줄어 한 주의 몫이 커집니다.",
                        "When a company buys back its own shares, fewer are left and the part of each one grows."
                    ),
                );
            }
        }
    }
}

fn explain(ui: &mut Ui, words: &str) {
    ui.add_space(16.0);
    text::paragraph(ui, words, 13.5, theme::muted());
}

fn has_any(f: &Fundamentals, all: &[Series]) -> bool {
    let mut periods = f.years.iter().chain(&f.quarters);
    periods.any(|period| all.iter().any(|(.., part)| part(period).is_some()))
}

/// What the market has paid on earlier days, in the measure of the sentence or another one.
fn price(ui: &mut Ui, state: &mut State, f: &Fundamentals, courses: Option<&Courses>) {
    page::section(ui, Subject::Price.name(), |_| {});
    let of = |kind: Kind| courses.and_then(|courses| courses.of(kind));
    let known: Vec<Kind> = MULTIPLES
        .into_iter()
        .filter(|kind| of(*kind).is_some())
        .collect();
    let first = [state.multiple, findings::measured(f)]
        .into_iter()
        .flatten();
    let mut all = first.chain(known.iter().copied());
    let Some((mut kind, course)) = all.find_map(|kind| Some((kind, of(kind)?))) else {
        let text = tr!(
            "예전과 견줄 만큼 기록이 쌓이지 않았습니다.",
            "The history is too short to compare with the past."
        );
        page::empty(ui, text, None);
        return;
    };
    let now = kind;
    let choices: Vec<Choice<Kind>> = known.iter().map(|k| Choice::new(*k, k.name())).collect();
    let size = vec2(ui.available_width(), 28.0);
    let (line, _) = ui.allocate_exact_size(size, Sense::hover());
    if words(ui, "multiple", (line, Align::Min), &mut kind, &choices) {
        state.multiple = Some(kind);
    }
    ui.add_space(12.0);
    let size = vec2(
        ui.available_width(),
        (0.82 * ui.available_width()).clamp(230.0, 320.0),
    );
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    way(ui, f, now, course, rect);
    let about = now.about(f);
    explain(ui, &format!("{} {}", about.what, about.how));
}

/// A chart below the other for each of them that is known. At most two, and the first ones are
/// the most important. Of a quarter there isn't everything. Returns which ones there are.
fn results(
    ui: &mut Ui,
    state: &mut State,
    f: &Fundamentals,
    title: &str,
    all: &[Series],
    has_quarters: bool,
) -> Vec<Phrase> {
    const MOST: usize = 2;
    let has_quarters = has_quarters && f.quarters.len() > 1;
    page::section(ui, title, |ui| {
        if has_quarters {
            let choices = [
                Choice::new(By::Years, tr!("연간", "Yearly")),
                Choice::new(By::Quarters, tr!("분기", "Quarterly")),
            ];
            let place = (ui.max_rect(), Align::Max);
            words(ui, "by", place, &mut state.by, &choices);
        }
    });
    let by = match has_quarters {
        true => state.by,
        false => By::Years,
    };
    let list: &[Figures] = match by {
        By::Years => &f.years,
        By::Quarters => &f.quarters,
    };
    let is_known = |(.., part): &&Series| list.iter().any(|f| part(f).is_some());
    let is_none = |(.., part): &&Series| {
        let mut sums = list.iter().map(part);
        sums.all(|sum| sum.is_some_and(|sum| sum.is_zero()))
    };
    // What there has never been needs no picture.
    let (none, mut shown): (Vec<_>, Vec<_>) = all.iter().filter(is_known).partition(is_none);
    shown.truncate(MOST);
    if none.is_empty() && shown.is_empty() {
        let text = trf!(
            "공시에서 {title} 자료를 찾지 못했습니다.",
            "Nothing on this was found in the filings."
        );
        page::empty(ui, &text, None);
    }
    for (i, &&(name, unit, part)) in shown.iter().enumerate() {
        if i > 0 {
            ui.add_space(BELOW_CHART);
        }
        let size = vec2(ui.available_width(), CHART);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let values: Vec<_> = list.iter().map(|f| (f.period.clone(), part(f))).collect();
        let figure = Figure::new(&name, unit, &values);
        response.widget_info(|| {
            let all = trf!("{name} 추이, {}", "{name} over time, {}", figure.said());
            WidgetInfo::labeled(WidgetType::Other, true, all)
        });
        let id = ui
            .id()
            .with(("evidence", &f.symbol, name.get(), by == By::Years));
        bars::figure(ui, id, rect, &figure);
    }
    if !none.is_empty() {
        if !shown.is_empty() {
            ui.add_space(16.0);
        }
        let time = match by {
            By::Years => tr!("사업연도", "fiscal year"),
            By::Quarters => tr!("분기", "quarter"),
        };
        let names: Vec<&str> = none.iter().map(|(name, ..)| name.get()).collect();
        if is_english() {
            let names = findings::and(&names).to_lowercase();
            let (count, time) = (list.len(), time.to_owned() + format::plural(list.len()));
            let words = format!("There were no {names} in the last {count} {time}.");
            page::empty(ui, &words, None);
            return shown.into_iter().map(|(name, ..)| *name).collect();
        }
        let names = findings::with(&findings::and(&names), "은", "는");
        let words = format!("최근 {}개 {time} 동안 {names} 없었습니다.", list.len());
        page::empty(ui, &words, None);
    }
    shown.into_iter().map(|(name, ..)| *name).collect()
}

/// What is owed against what there is to pay it with.
fn safety(ui: &mut Ui, f: &Fundamentals) {
    page::section(ui, Subject::Safety.name(), |_| {});
    let pairs = [
        [
            (tr!("빌린 돈", "Debt"), f.debt),
            (tr!("가진 현금", "Cash"), f.cash),
        ],
        [
            (
                tr!("1년 안에 갚을 돈", "Due within a year"),
                f.current_liabilities,
            ),
            (
                tr!("1년 안에 현금이 될 자산", "Cash within a year"),
                f.current_assets,
            ),
        ],
        [
            (tr!("모든 부채", "All liabilities"), f.liabilities),
            (tr!("자기 자본", "Equity"), f.equity),
        ],
    ];
    let known = pairs
        .into_iter()
        .filter(|pair| pair.iter().all(|(_, sum)| sum.is_some()));
    let mut is_first = true;
    for pair in known {
        if !std::mem::take(&mut is_first) {
            ui.add_space(22.0);
        }
        against(ui, f, pair);
    }
    if is_first {
        let text = tr!(
            "공시에서 부채와 현금을 찾지 못했습니다.",
            "No liabilities or cash were found in the filings."
        );
        page::empty(ui, text, None);
        return;
    }
    explain(
        ui,
        tr!(
            "현금에는 1년 안에 찾을 수 있는 예금도 들어갑니다. 벌이(EBITDA)는 이자와 세금, \
         감가상각비를 빼기 전의 이익입니다.",
            "Cash includes deposits that can be withdrawn within a year. Earnings (EBITDA) are profit before interest, taxes, depreciation and amortization."
        ),
    );
}

/// Two sums as bars of the same scale.
fn against(ui: &mut Ui, f: &Fundamentals, pair: [(&str, Option<Decimal>); 2]) {
    const HEIGHT: f32 = 44.0;
    let most = pair.iter().filter_map(|(_, sum)| *sum).max();
    let most = most.map_or(0.0, format::float).max(f64::MIN_POSITIVE);
    for (i, (name, sum)) in pair.into_iter().enumerate() {
        let size = vec2(ui.available_width(), HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let sum = sum.unwrap_or_default();
        let text = format::amount(f.currency, sum);
        response
            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, format!("{name} {text}")));
        let y = rect.top() + 11.0;
        let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
        let font = theme::regular(14.0);
        text::paint(ui, pos2(rect.left(), y), left, name, font, theme::muted());
        let font = theme::semibold(14.5);
        text::paint_number(ui, pos2(rect.right(), y), right, &text, font, theme::text());
        let track = Rect::from_min_size(
            pos2(rect.left(), rect.top() + 25.0),
            vec2(rect.width(), 7.0),
        );
        let share = (format::float(sum) / most).clamp(0.0, 1.0) as f32;
        let round = CornerRadius::from(3.5);
        ui.painter().rect_filled(track, round, theme::track());
        let wide = (share * track.width()).max(track.height());
        // What is owed comes first, and weighs more.
        let color = match i {
            0 => theme::text(),
            _ => theme::data(),
        };
        if !sum.is_zero() && !sum.is_sign_negative() {
            let bar = track.with_max_x(track.left() + wide);
            ui.painter().rect_filled(bar, round, color);
        }
    }
}
