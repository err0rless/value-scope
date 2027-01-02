//! What is borrowed to bet on a Korean stock: shares that are sold, and money that buys them.
//! Each of it has an answer in a few words, a sentence, and how it has gone up and down.

use eframe::egui::{Align2, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2};
use vs_core::{
    Country, DayPart, Decimal, Origin, Phrase, Pressure, Store, Symbol, is_english, phrase, tr, trf,
};

use super::find::Entry;
use super::findings::{level, span};
use crate::app::is_cut_off;
use crate::chart::past::{self, Past};
use crate::format;
use crate::theme;
use crate::ui::page::{self, Grid};
use crate::ui::spot::{self, With};
use crate::ui::text;
use crate::ui::widgets::{Trend, skeleton};

const TITLE: Phrase = phrase("빌린 주식과 빌린 돈", "Borrowed shares and money");
const CUT_OFF: Phrase = phrase(
    "토스증권에 연결하지 못해 공매도와 신용 잔고를 알 수 없습니다.",
    "Not connected to Toss Securities, so short selling and margin balances are unknown.",
);

/// One of the things that are borrowed.
struct Loan {
    name: Phrase,
    /// What people call the share of it.
    term: Phrase,
    /// What it is a part of.
    of: Phrase,
    /// What it means in plain words.
    about: Phrase,
    /// That there is none of it, as the end of a sentence.
    none: Phrase,
    days: fn(&Pressure) -> &[DayPart],
}

const LOANS: [Loan; 3] = [
    Loan {
        name: phrase("공매도", "Short selling"),
        term: phrase("공매도 비중", "Short selling"),
        of: phrase("하루 거래대금", "daily turnover"),
        about: phrase(
            "주가가 내릴 것으로 보고, 빌린 주식을 먼저 판 뒤 나중에 사서 갚는 거래입니다.",
            "A bet on a falling price: borrowed shares are sold first, then bought later and returned.",
        ),
        none: phrase("공매도가 없었습니다.", "No short selling"),
        days: |p| &p.sold_short,
    },
    Loan {
        name: phrase("빚내서 산 주식", "Bought on margin"),
        term: phrase("신용 잔고율", "Margin balance"),
        of: phrase("전체 주식", "all shares"),
        about: phrase(
            "개인이 증권사에서 돈을 빌려 산 주식입니다. 주가가 크게 내리면 강제로 팔릴 수 있습니다.",
            "Shares that retail investors bought with money from their broker. They can be sold by force if the price falls far.",
        ),
        none: phrase(
            "빚내서 산 주식이 없었습니다.",
            "No shares were bought on margin",
        ),
        days: |p| &p.on_credit,
    },
    Loan {
        name: phrase("빌려 간 주식", "Shares on loan"),
        term: phrase("대차 잔고율", "Lending balance"),
        of: phrase("전체 주식", "all shares"),
        about: phrase(
            "기관과 외국인이 빌려서 아직 갚지 않은 주식입니다. 공매도에 쓰이지만 모두 판 것은 아닙니다.",
            "Shares that institutions and foreign investors borrowed and haven't returned. They are used for short selling, but not all were sold.",
        ),
        none: phrase("빌려 간 주식이 없었습니다.", "No shares were on loan"),
        days: |p| &p.lent,
    },
];

/// Of the line with a name, and of the answer below it.
const NAME: f32 = 20.0;
const ANSWER: f32 = 27.0;
const CHART: f32 = 168.0;

pub fn show(ui: &mut Ui, store: &Store, grid: &Grid, symbol: &Symbol) {
    let known = store.pressure.get(symbol);
    let is_sample = known.is_some_and(|known| known.origin == Origin::Sample);
    page::section_about(ui, &TITLE, "", is_sample, |_| {});
    let Some(pressure) = known.filter(|known| !known.is_empty()) else {
        if is_cut_off(store) {
            page::empty(ui, &CUT_OFF, None);
        } else if known.is_some() {
            page::empty(
                ui,
                tr!(
                    "이 종목의 공매도와 신용 잔고 자료가 없습니다.",
                    "There is no data on short selling and margin balances for this stock."
                ),
                None,
            );
        } else {
            waiting(ui, grid);
        }
        return;
    };
    ui.add_space(4.0);
    page::columns(ui, grid, [1, 1, 1], |columns| {
        for (ui, loan) in columns.into_iter().zip(&LOANS) {
            one(ui, loan, (loan.days)(pressure), symbol);
        }
    });
}

/// All that stands here, for who looks for something of it. Nobody tells it of American stocks.
pub fn entries(store: &Store, symbol: &Symbol) -> Vec<Entry> {
    let without = |why: &str| {
        let all = LOANS.iter();
        all.map(|loan| Entry::untold(loan.name.get(), TITLE.get(), why))
            .collect()
    };
    if symbol.country() != Country::Kr {
        return without(tr!("국내 종목만", "Korean stocks only"));
    }
    let lines = match store.pressure.get(symbol) {
        Some(known) if !known.is_empty() => {
            let all = LOANS.iter().map(|loan| {
                let answer = Finding::of(loan, (loan.days)(known)).answer;
                let id = spot::name(("loan", loan.name.get()));
                Entry::line(loan.name.get(), TITLE.get(), answer.map(str::to_owned), id)
            });
            all.collect()
        }
        None if !is_cut_off(store) => without(tr!("불러오는 중", "Loading")),
        _ => without(tr!("알 수 없음", "Unknown")),
    };
    let start = Entry::start(TITLE.get(), spot::name(("label", TITLE.get())));
    [start].into_iter().chain(lines).collect()
}

fn one(ui: &mut Ui, loan: &Loan, days: &[DayPart], symbol: &Symbol) {
    let finding = Finding::of(loan, days);
    let size = vec2(ui.available_width(), NAME + ANSWER);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let spoken = format!(
        "{}, {}",
        loan.name,
        finding.answer.unwrap_or(tr!("알 수 없음", "unknown"))
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &spoken));
    // The sentence begins close below.
    let words = rect.with_max_y(rect.bottom() - 5.0);
    spot::mark(
        ui,
        spot::name(("loan", loan.name.get())),
        words,
        With::Below,
    );
    let left = Align2::LEFT_CENTER;
    let at = pos2(rect.left(), rect.top() + NAME / 2.0);
    text::paint(
        ui,
        at,
        left,
        &loan.name,
        theme::regular(14.0),
        theme::muted(),
    );
    let at = pos2(rect.left(), rect.bottom() - ANSWER / 2.0);
    let (answer, color) = match finding.answer {
        Some(answer) => (answer, theme::text()),
        None => (format::UNKNOWN, theme::muted()),
    };
    text::paint(ui, at, left, answer, theme::semibold(17.0), color);
    ui.add_space(4.0);
    text::paragraph(ui, &finding.words, 15.0, theme::text());
    ui.add_space(4.0);
    text::paragraph(ui, &loan.about, 13.5, theme::muted());
    // A line at the bottom would tell nothing more.
    if days.len() > 1 && days.iter().any(|(_, part)| *part != 0.0) {
        ui.add_space(14.0);
        let size = vec2(ui.available_width(), CHART);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        chart(ui, rect, loan, days, symbol);
    }
}

/// How much is borrowed, and whether that is a lot for this stock.
#[derive(Debug, PartialEq)]
struct Finding {
    /// `None` if nobody can tell.
    answer: Option<&'static str>,
    words: String,
}

impl Finding {
    fn of(loan: &Loan, days: &[DayPart]) -> Self {
        /// Fewer days don't tell what is usual.
        const FEWEST: usize = 20;
        let (Some((first, _)), Some((day, last))) = (days.first(), days.last()) else {
            return Self {
                answer: None,
                words: tr!(
                    "이 종목의 자료가 없습니다.",
                    "There is no data for this stock."
                )
                .into(),
            };
        };
        let time = span(*first, *day);
        if days.len() >= FEWEST && days.iter().all(|(_, part)| *part == 0.0) {
            return Self {
                answer: Some(tr!("없음", "None")),
                words: trf!("최근 {time} 동안 {}", "{} over the last {time}.", loan.none),
            };
        }
        let now = trf!(
            "{day} 기준으로 {of}의 {part}",
            "{part} of {of} as of {day}",
            day = format::month_day(*day),
            of = loan.of,
            part = percent(*last)
        );
        if days.len() < FEWEST {
            return Self {
                answer: None,
                words: trf!(
                    "{now}입니다. 기록이 짧아 평소와는 견줄 수 없습니다.",
                    "{now}. The history is too short to compare this with what is usual."
                ),
            };
        }
        // Many days may be the same.
        let below = days.iter().filter(|(_, part)| part < last).count();
        let same = days.iter().filter(|(_, part)| part == last).count();
        let rank = Decimal::from(2 * below + same - 1) / Decimal::from(2 * days.len());
        let level = level(rank);
        let (answer, than) = match level {
            Trend::Up => (
                tr!("평소보다 많음", "More than usual"),
                tr!("많은 편입니다.", "on the high side"),
            ),
            Trend::Down => (
                tr!("평소보다 적음", "Less than usual"),
                tr!("적은 편입니다.", "on the low side"),
            ),
            Trend::Flat => (
                tr!("평소 수준", "Usual level"),
                tr!("중간쯤입니다.", "around the middle"),
            ),
        };
        Self {
            answer: Some(answer),
            words: trf!(
                "{now}로, 최근 {time} 가운데 {than}",
                "{now}, {than} for the last {time}."
            ),
        }
    }
}

/// 0.0321 is `3.21%`, and 0.123 is `12.3%`.
fn percent(part: f64) -> String {
    const TENTH: f64 = 0.1;
    let value = Decimal::from_f64_retain(part).unwrap_or_default();
    match part < TENTH {
        true => format::percent_fine(value),
        false => format::percent(value),
    }
}

fn chart(ui: &mut Ui, rect: Rect, loan: &Loan, days: &[DayPart], symbol: &Symbol) {
    let values: Vec<_> = days
        .iter()
        .map(|(day, part)| (*day, 100.0 * part))
        .collect();
    let mut sorted: Vec<f64> = values.iter().map(|(_, value)| *value).collect();
    sorted.sort_by(f64::total_cmp);
    let note = match is_english() {
        true => format!("as a share of {}", loan.of),
        false => loan.of.into(),
    };
    let past = Past {
        name: &loan.term,
        values: &values,
        ends: past::ends(&values),
        middle: sorted[sorted.len() / 2],
        note: &note,
        gap: &|_| tr!("자료 없음", "No data"),
        write: &|value| percent(value / 100.0),
    };
    past::past(
        ui,
        ui.id().with(("loan", symbol, loan.name.get())),
        rect,
        &past,
    );
}

/// The same lines before there is anything in them.
fn waiting(ui: &mut Ui, grid: &Grid) {
    ui.add_space(4.0);
    page::columns(ui, grid, [1, 1, 1], |columns| {
        for (ui, loan) in columns.into_iter().zip(&LOANS) {
            let size = vec2(ui.available_width(), NAME + ANSWER + 54.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let at = |y: f32| pos2(rect.left(), rect.top() + y);
            let (left, font) = (Align2::LEFT_CENTER, theme::regular(14.0));
            text::paint(ui, at(NAME / 2.0), left, &loan.name, font, theme::muted());
            skeleton(ui, at(NAME + ANSWER / 2.0), 96.0, 13.0);
            skeleton(ui, at(NAME + ANSWER + 15.0), 0.9 * rect.width(), 12.0);
            skeleton(ui, at(NAME + ANSWER + 39.0), 0.6 * rect.width(), 12.0);
        }
    });
}

#[cfg(test)]
mod tests {
    use vs_core::chrono::{Duration, NaiveDate};

    use super::*;

    fn days(parts: impl IntoIterator<Item = f64>) -> Vec<DayPart> {
        let first = NaiveDate::from_ymd_opt(2026, 8, 3).unwrap();
        let parts = parts.into_iter().enumerate();
        parts
            .map(|(i, part)| (first + Duration::days(i as i64), part))
            .collect()
    }

    #[test]
    fn what_is_borrowed_is_compared_with_the_days_before() {
        let rising = days((0..60).map(|i| 0.01 + 0.001 * f64::from(i)));
        let finding = Finding::of(&LOANS[0], &rising);
        assert_eq!(finding.answer, Some("평소보다 많음"));
        let wanted = "10월 1일 기준으로 하루 거래대금의 6.90%로, 최근 2개월 가운데 많은 편입니다.";
        assert_eq!(finding.words, wanted);
        let falling = days((0..60).map(|i| 0.2 - 0.001 * f64::from(i)));
        let finding = Finding::of(&LOANS[2], &falling);
        assert_eq!(finding.answer, Some("평소보다 적음"));
        assert!(finding.words.contains("전체 주식의 14.1%로"), "{finding:?}");
        let middle = days(
            (0..60)
                .map(|i| f64::from((i * 7 + 3) % 20) / 100.0)
                .chain([0.1]),
        );
        assert_eq!(Finding::of(&LOANS[1], &middle).answer, Some("평소 수준"));
        let same = Finding::of(&LOANS[1], &days([0.02; 60]));
        assert_eq!(same.answer, Some("평소 수준"));
        let none = Finding::of(&LOANS[1], &days([0.0; 60]));
        let wanted = "최근 2개월 동안 빚내서 산 주식이 없었습니다.";
        assert_eq!((none.answer, none.words.as_str()), (Some("없음"), wanted));
    }

    #[test]
    fn what_is_borrowed_is_told_in_english() {
        vs_core::speak_here(vs_core::Language::English);
        let rising = days((0..60).map(|i| 0.01 + 0.001 * f64::from(i)));
        let finding = Finding::of(&LOANS[0], &rising);
        let wanted = "6.90% of daily turnover as of Oct 1, on the high side for the last 2 months.";
        assert_eq!(
            (finding.answer, &*finding.words),
            (Some("More than usual"), wanted)
        );
        let none = Finding::of(&LOANS[1], &days([0.0; 60]));
        let wanted = "No shares were bought on margin over the last 2 months.";
        assert_eq!((none.answer, &*none.words), (Some("None"), wanted));
        let few = Finding::of(&LOANS[1], &days([0.004, 0.005]));
        assert!(
            few.words.starts_with("0.50% of all shares as of Aug 4. "),
            "{few:?}"
        );
    }

    #[test]
    fn a_few_days_dont_tell_what_is_usual() {
        let finding = Finding::of(&LOANS[1], &days([0.004, 0.005]));
        assert_eq!(finding.answer, None);
        assert!(
            finding
                .words
                .starts_with("8월 4일 기준으로 전체 주식의 0.50%입니다.")
        );
        let none = Finding::of(&LOANS[1], &[]);
        assert_eq!(
            (none.answer, none.words.as_str()),
            (None, "이 종목의 자료가 없습니다.")
        );
    }
}
