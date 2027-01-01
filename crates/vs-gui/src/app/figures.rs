//! The key figures of a company at a glance, with what each of them means.

use eframe::egui::{
    Align2, Color32, CornerRadius, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{Currency, Decimal, Fundamentals, Origin, Symbol};

use crate::chart::bars;
use crate::format;
use crate::theme;
use crate::ui::icons::Icon;
use crate::ui::menus;
use crate::ui::page::{self, INSET};
use crate::ui::text;
use crate::ui::widgets::{Touch, focus_ring, icon_button, skeleton};

const ROW: f32 = 38.0;
const GROUP: f32 = 26.0;
const END: f32 = 12.0;

/// The tray always has this height, so what is next to it can line up.
pub(super) const HEIGHT: f32 = page::HEADING + GROUP + 6.0 * ROW + END;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Per,
    Pbr,
    Psr,
    EvEbitda,
    Peg,
    Dividend,
    Ebitda,
    OperatingMargin,
    NetMargin,
    Roe,
    Roa,
    Growth,
    MarketCap,
    EnterpriseValue,
    DebtRatio,
    CurrentRatio,
    Eps,
    Bps,
}

use Kind::*;

/// What somebody wants to know, and the figures that answer it.
const GROUPS: [(&str, [Kind; 6]); 3] = [
    ("주가 수준", [Per, Pbr, Psr, EvEbitda, Peg, Dividend]),
    (
        "수익성",
        [Ebitda, OperatingMargin, NetMargin, Roe, Roa, Growth],
    ),
    (
        "규모와 재무",
        [
            MarketCap,
            EnterpriseValue,
            DebtRatio,
            CurrentRatio,
            Eps,
            Bps,
        ],
    ),
];

enum Value {
    Known(Decimal),
    /// There is none because the company loses money, or owes more than it has.
    Loss(&'static str),
    Unknown,
}

/// What a figure is, how it is computed and how to read it.
struct About {
    name: &'static str,
    what: &'static str,
    /// The names of the two figures that it comes from, with their values.
    from: String,
    how: &'static str,
    /// Words of notes that explain why it is missing.
    words: &'static [&'static str],
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Per => "PER",
            Pbr => "PBR",
            Psr => "PSR",
            EvEbitda => "EV/EBITDA",
            Peg => "PEG",
            Dividend => "배당수익률",
            Ebitda => "EBITDA",
            OperatingMargin => "영업이익률",
            NetMargin => "순이익률",
            Roe => "ROE",
            Roa => "ROA",
            Growth => "매출 성장률",
            MarketCap => "시가총액",
            EnterpriseValue => "기업가치(EV)",
            DebtRatio => "부채비율",
            CurrentRatio => "유동비율",
            Eps => "EPS",
            Bps => "BPS",
        }
    }

    fn value(self, f: &Fundamentals) -> Value {
        let is_negative = |v: Option<Decimal>| v.is_some_and(|v| v < Decimal::ZERO);
        let has_no_equity = f.equity.is_some_and(|v| v <= Decimal::ZERO);
        let (value, loss) = match self {
            Per => (f.per, f.is_loss().then_some("적자")),
            Pbr => (f.pbr, has_no_equity.then_some("자본잠식")),
            Psr => (f.psr, None),
            EvEbitda => (f.ev_ebitda, is_negative(f.latest.ebitda).then_some("적자")),
            Peg => (f.peg, f.is_loss().then_some("적자")),
            Dividend => (f.dividend_yield, None),
            Ebitda => (f.latest.ebitda, None),
            OperatingMargin => (f.operating_margin, None),
            NetMargin => (f.net_margin, None),
            Roe => (f.roe, has_no_equity.then_some("자본잠식")),
            Roa => (f.roa, None),
            Growth => (f.revenue_growth, None),
            MarketCap => (f.market_cap, None),
            EnterpriseValue => (f.enterprise_value, None),
            DebtRatio => (f.debt_ratio, has_no_equity.then_some("자본잠식")),
            CurrentRatio => (f.current_ratio, None),
            Eps => (f.eps, None),
            Bps => (f.bps, None),
        };
        match (value, loss) {
            (Some(value), _) => Value::Known(value),
            (None, Some(word)) => Value::Loss(word),
            (None, None) => Value::Unknown,
        }
    }

    fn text(self, currency: Currency, value: Decimal) -> String {
        match self {
            Per | Pbr | Psr | EvEbitda => format::times(value),
            Peg => format::quantity(value.round_dp(2)),
            Growth => format::signed_percent(value),
            Dividend => format::percent_fine(value),
            OperatingMargin | NetMargin | Roe | Roa | DebtRatio | CurrentRatio => {
                format::percent(value)
            }
            Ebitda | MarketCap | EnterpriseValue => format::amount(currency, value),
            Eps | Bps => format::money(currency, value),
        }
    }

    /// The ends of a scale that is the same for all stocks. Sums have none.
    fn scale(self) -> Option<[i64; 2]> {
        Some(match self {
            Per => [0, 40],
            Pbr => [0, 10],
            Psr => [0, 10],
            EvEbitda => [0, 30],
            Peg => [0, 3],
            // In percent.
            Dividend => [0, 8],
            OperatingMargin | NetMargin | Roe => [0, 40],
            Roa => [0, 20],
            Growth => [-40, 40],
            DebtRatio => [0, 300],
            CurrentRatio => [0, 300],
            Ebitda | MarketCap | EnterpriseValue | Eps | Bps => return None,
        })
    }

    fn is_percent(self) -> bool {
        matches!(
            self,
            Dividend | OperatingMargin | NetMargin | Roe | Roa | Growth | DebtRatio | CurrentRatio
        )
    }

    fn about(self, f: &Fundamentals) -> About {
        let sum = |v: Option<Decimal>| {
            v.map_or("알 수 없음".into(), |v| format::amount(f.currency, v))
        };
        let price = format::money(f.currency, f.price);
        let latest = &f.latest;
        let period = &latest.period;
        let (what, from, how, words): (_, _, _, &'static [&'static str]) = match self {
            Per => (
                "주가가 한 해 순이익의 몇 배인지 나타냅니다.",
                format!(
                    "시가총액 {} ÷ {period} 순이익 {}",
                    sum(f.market_cap),
                    sum(latest.net_income)
                ),
                "이익이 지금 그대로라면 그만큼의 햇수를 벌어야 시가총액과 같아집니다. 업종마다 보통 수준이 다릅니다.",
                &["순이익", "PER", "주당", "시가총액", "주식 수"],
            ),
            Pbr => (
                "주가가 회사 순자산의 몇 배인지 나타냅니다.",
                format!("시가총액 {} ÷ 자본 {}", sum(f.market_cap), sum(f.equity)),
                "1배면 시가총액과 장부에 적힌 순자산이 같습니다.",
                &["자본", "PBR", "시가총액", "주식 수"],
            ),
            Psr => (
                "주가가 한 해 매출의 몇 배인지 나타냅니다.",
                format!(
                    "시가총액 {} ÷ {period} 매출 {}",
                    sum(f.market_cap),
                    sum(latest.revenue)
                ),
                "이익이 아직 적거나 없는 회사를 견줄 때 씁니다.",
                &["매출", "PSR", "시가총액", "주식 수"],
            ),
            EvEbitda => (
                "빚까지 더한 회사 값이 EBITDA의 몇 배인지 나타냅니다.",
                format!(
                    "기업가치 {} ÷ {period} EBITDA {}",
                    sum(f.enterprise_value),
                    sum(latest.ebitda)
                ),
                "빚이나 감가상각 방식이 다른 회사끼리 견주기 좋습니다.",
                &["EBITDA", "감가상각", "차입금", "EV"],
            ),
            Peg => (
                "PER를 순이익이 늘어난 속도와 견준 값입니다.",
                "PER ÷ 지난 사업연도 순이익 증가율(%)".into(),
                "순이익이 줄었거나 직전 해가 적자이면 계산하지 않습니다.",
                &["순이익", "PEG"],
            ),
            Dividend => (
                "지금 주가에 견준 한 해 배당의 비율입니다.",
                format!("한 해 배당 ÷ 주가 {price}"),
                "지난 배당으로 계산하며, 앞으로도 그만큼 준다는 뜻은 아닙니다.",
                &["배당"],
            ),
            Ebitda => (
                "이자, 세금, 감가상각비를 빼기 전의 영업 이익입니다.",
                format!(
                    "{period} 영업이익 {} + 감가상각비 {}",
                    sum(latest.operating_income),
                    sum(latest.depreciation)
                ),
                "본업이 현금을 얼마나 버는지 어림잡을 때 씁니다.",
                &["EBITDA", "감가상각"],
            ),
            OperatingMargin => (
                "매출에서 본업으로 남긴 이익의 비율입니다.",
                format!(
                    "{period} 영업이익 {} ÷ 매출 {}",
                    sum(latest.operating_income),
                    sum(latest.revenue)
                ),
                "100원어치를 팔아 몇 원을 남겼는지와 같습니다.",
                &["영업이익", "매출"],
            ),
            NetMargin => (
                "모든 비용과 세금을 뺀 뒤 매출에서 남은 비율입니다.",
                format!(
                    "{period} 순이익 {} ÷ 매출 {}",
                    sum(latest.net_income),
                    sum(latest.revenue)
                ),
                "자산을 판 돈처럼 한 번뿐인 이익도 들어갑니다.",
                &["순이익", "매출"],
            ),
            Roe => (
                "주주의 몫인 자본으로 한 해에 얼마를 벌었는지 나타냅니다.",
                format!(
                    "{period} 순이익 {} ÷ 자본 {}",
                    sum(latest.net_income),
                    sum(f.equity)
                ),
                "빚이 많아 자본이 작으면 높게 나올 수 있습니다.",
                &["순이익", "자본"],
            ),
            Roa => (
                "빚으로 산 것까지 포함한 모든 자산으로 얼마를 벌었는지 나타냅니다.",
                format!(
                    "{period} 순이익 {} ÷ 자산 {}",
                    sum(latest.net_income),
                    sum(f.assets)
                ),
                "공장처럼 자산이 많이 드는 업종은 낮은 편입니다.",
                &["순이익", "자산"],
            ),
            Growth => (
                "지난 사업연도 매출이 그 앞 해보다 얼마나 늘었는지 나타냅니다.",
                growth_of(f),
                "사고판 사업이 있으면 그 영향도 들어갑니다.",
                &["매출", "사업연도"],
            ),
            MarketCap => (
                "모든 주식을 지금 주가로 친 값입니다.",
                format!("주가 {price} × 발행 주식 수"),
                "회사의 크기를 견줄 때 씁니다.",
                &["주식 수", "시가총액", "우선주", "종류별"],
            ),
            EnterpriseValue => (
                "회사를 통째로 산다고 할 때의 값입니다. 빚은 떠안고 현금은 얻으니 시가총액과 다릅니다.",
                format!(
                    "시가총액 {} + 차입금 {} − 현금 {}",
                    sum(f.market_cap),
                    sum(f.debt),
                    sum(f.cash)
                ),
                "현금이 빚보다 많으면 시가총액보다 작습니다.",
                &["차입금", "EV", "현금"],
            ),
            DebtRatio => (
                "자본에 견준 부채의 크기입니다.",
                format!("부채 {} ÷ 자본 {}", sum(f.liabilities), sum(f.equity)),
                "100%면 남의 돈과 자기 돈이 같습니다. 은행이나 보험은 원래 높습니다.",
                &["부채", "자본"],
            ),
            CurrentRatio => (
                "1년 안에 갚을 빚에 견준, 1년 안에 현금이 될 자산의 비율입니다.",
                format!(
                    "유동자산 {} ÷ 유동부채 {}",
                    sum(f.current_assets),
                    sum(f.current_liabilities)
                ),
                "100%보다 낮으면 1년 안에 갚을 돈이 더 많습니다.",
                &["유동"],
            ),
            Eps => (
                "주식 한 주가 벌어들인 순이익입니다.",
                format!("{period} 순이익 {} ÷ 발행 주식 수", sum(latest.net_income)),
                "주가를 이 값으로 나누면 PER입니다.",
                &["순이익", "주당", "주식 수"],
            ),
            Bps => (
                "주식 한 주에 해당하는 순자산입니다.",
                format!("자본 {} ÷ 발행 주식 수", sum(f.equity)),
                "주가를 이 값으로 나누면 PBR입니다.",
                &["자본", "주당", "주식 수"],
            ),
        };
        About {
            name: self.name(),
            what,
            from,
            how,
            words,
        }
    }
}

fn growth_of(f: &Fundamentals) -> String {
    let [.., before, last] = f.years.as_slice() else {
        return "두 사업연도의 매출이 필요합니다.".into();
    };
    let of = |f: &Fundamentals, year: &vs_core::Figures| {
        let sum = year.revenue;
        let sum = sum.map_or("알 수 없음".into(), |v| format::amount(f.currency, v));
        format!("{}년 {sum}", year.period)
    };
    format!("{} → {}", of(f, before), of(f, last))
}

/// The tray with all of them. `controls` stand at the end of its heading.
pub(super) fn show(
    ui: &mut Ui,
    symbol: &Symbol,
    known: Option<&Result<Fundamentals, String>>,
    controls: impl FnOnce(&mut Ui),
) {
    page::tray(ui, HEIGHT, |ui| {
        let figures = known.and_then(|known| known.as_ref().ok());
        let is_sample = figures.is_some_and(|f| f.origin == Origin::Sample);
        page::heading(ui, "주요 지표", is_sample, |ui| {
            if let Some(f) = figures {
                source(ui, f);
            }
            controls(ui);
        });
        let room = HEIGHT - page::HEADING;
        match known {
            Some(Ok(f)) => table(ui, symbol, f),
            Some(Err(why)) => {
                page::empty(ui, room, Icon::Report, why, None);
            }
            None => waiting(ui, room),
        }
    });
}

/// Where the figures are from, and what there is to know about them.
fn source(ui: &mut Ui, f: &Fundamentals) {
    if !f.notes.is_empty() {
        let response = icon_button(ui, Icon::Info, "지표 설명", true);
        menus::explain(&response, 340.0, |ui| {
            text::title(ui, "이 지표를 읽을 때");
            for note in &f.notes {
                text::paragraph(ui, &format!("· {note}"), 13.0, theme::MUTED);
            }
        });
    }
    let day = f.as_of.map_or(String::new(), |day| {
        format!(" · {}까지", format::short_day(day))
    });
    page::aside(ui, &format!("{}{day}", f.source));
}

fn places(ui: &mut Ui, room: f32) -> [Rect; 3] {
    const GAP: f32 = 30.0;
    let size = vec2(ui.available_width(), room);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let inner = rect.shrink2(vec2(INSET, 0.0));
    let width = (inner.width() - 2.0 * GAP) / 3.0;
    [0.0, 1.0, 2.0].map(|i| {
        let left = inner.left() + i * (width + GAP);
        Rect::from_min_size(pos2(left, inner.top()), vec2(width, inner.height()))
    })
}

fn table(ui: &mut Ui, symbol: &Symbol, f: &Fundamentals) {
    let places = places(ui, HEIGHT - page::HEADING);
    for ((title, kinds), place) in GROUPS.iter().zip(places) {
        let at = pos2(place.left(), place.top() + 9.0);
        let font = theme::semibold(12.5);
        text::paint(ui, at, Align2::LEFT_CENTER, title, font, theme::ACCENT);
        for (i, kind) in kinds.iter().enumerate() {
            let top = place.top() + GROUP + i as f32 * ROW;
            let cell = Rect::from_min_size(pos2(place.left(), top), vec2(place.width(), ROW));
            self::cell(ui, symbol, f, *kind, cell);
        }
    }
}

fn cell(ui: &mut Ui, symbol: &Symbol, f: &Fundamentals, kind: Kind, rect: Rect) {
    let id = ui.id().with(("figure", symbol, kind));
    let response = ui.interact(rect, id, Sense::focusable_noninteractive() | Sense::hover());
    let value = kind.value(f);
    let is_bad = |v: &Decimal| *v < Decimal::ZERO && kind != Growth;
    let (text, color) = match &value {
        Value::Known(value) if is_bad(value) => (kind.text(f.currency, *value), theme::CAUTION),
        Value::Known(value) => (kind.text(f.currency, *value), theme::TEXT),
        Value::Loss(word) => ((*word).into(), theme::CAUTION),
        Value::Unknown => (format::UNKNOWN.into(), theme::QUIET),
    };
    response.widget_info(|| {
        let text = match value {
            Value::Unknown => "알 수 없음",
            _ => &text,
        };
        WidgetInfo::labeled(WidgetType::Label, true, format!("{} {text}", kind.name()))
    });
    let touch = Touch::of(ui, &response);
    let lit = rect.expand2(vec2(8.0, -1.0));
    let round = CornerRadius::from(9.0);
    ui.painter().rect_filled(lit, round, touch.shade());
    let y = rect.top() + 15.0;
    let at = pos2(rect.left(), y);
    let font = theme::regular(13.0);
    let name = text::paint(ui, at, Align2::LEFT_CENTER, kind.name(), font, theme::MUTED);
    let room = rect.right() - name.right() - 8.0;
    let number = text::fitted_number(ui, &text, theme::semibold, 14.5, 10.0, room);
    let at = pos2(rect.right(), y);
    text::put(ui.painter(), at, Align2::RIGHT_CENTER, number, color);
    let line = Rect::from_x_y_ranges(rect.x_range(), rect.top() + 28.0..=rect.top() + 31.0);
    if let Some(ends) = kind.scale() {
        let known = match value {
            Value::Known(value) => Some(value),
            _ => None,
        };
        scale(ui, line, kind, ends, known);
    }
    focus_ring(ui, &response, lit, 9.0);
    menus::explain(&response, 320.0, |ui| explain(ui, f, kind, &text, color));
}

/// Where the value is between the ends of the scale.
fn scale(ui: &Ui, line: Rect, kind: Kind, [low, high]: [i64; 2], value: Option<Decimal>) {
    let track = Color32::from_white_alpha(0x16);
    let round = CornerRadius::from(1.5);
    let Some(value) = value else {
        ui.painter()
            .rect_filled(line, round, track.gamma_multiply(0.6));
        return;
    };
    let value = format::float(value) * if kind.is_percent() { 100.0 } else { 1.0 };
    let share = ((value - low as f64) / (high - low) as f64) as f32;
    if low < 0 {
        // From the middle to either side.
        ui.painter().rect_filled(line, round, track);
        let middle = line.center().x;
        let x = line.left() + line.width() * share.clamp(0.0, 1.0);
        let bar = Rect::from_x_y_ranges(middle.min(x)..=middle.max(x), line.y_range());
        ui.painter()
            .rect_filled(bar, round, theme::ACCENT.gamma_multiply(0.8));
        let zero = Rect::from_center_size(pos2(middle, line.center().y), vec2(1.5, 7.0));
        ui.painter().rect_filled(zero, 0.0, theme::FAINT);
        return;
    }
    bars::place_on_scale(ui, line, share, theme::ACCENT);
}

fn explain(ui: &mut Ui, f: &Fundamentals, kind: Kind, value: &str, color: Color32) {
    let about = kind.about(f);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let left = Align2::LEFT_CENTER;
    let font = theme::semibold(15.0);
    text::paint(ui, rect.left_center(), left, about.name, font, theme::TEXT);
    let font = theme::semibold(15.0);
    let right = Align2::RIGHT_CENTER;
    text::paint_number(ui, rect.right_center(), right, value, font, color);
    text::paragraph(ui, about.what, 13.5, theme::TEXT);
    match kind.value(f) {
        Value::Loss("자본잠식") => {
            let text = "부채가 자산보다 많아 자본이 0보다 작습니다. 그래서 계산하지 않습니다.";
            text::paragraph(ui, text, 13.0, theme::CAUTION);
        }
        Value::Loss(_) => {
            let text = "최근 4분기가 적자라서 계산하지 않습니다.";
            text::paragraph(ui, text, 13.0, theme::CAUTION);
        }
        Value::Unknown => {
            let why = why_unknown(f, &about);
            text::paragraph(ui, &why, 13.0, theme::CAUTION);
        }
        Value::Known(_) => {}
    }
    text::paragraph(ui, &about.from, 13.0, theme::MUTED);
    text::paragraph(ui, about.how, 13.0, theme::MUTED);
    if let Some([low, high]) = kind.scale() {
        let unit = match kind {
            _ if kind.is_percent() => "%",
            Peg => "",
            _ => "배",
        };
        let low = if low < 0 {
            format!("{}{}", format::MINUS, -low)
        } else {
            low.to_string()
        };
        let text = format!("막대는 {low}{unit}에서 {high}{unit} 사이의 위치입니다.");
        text::paragraph(ui, &text, 12.5, theme::MUTED);
    }
}

/// The notes that are about this figure, or what can be said without one.
fn why_unknown(f: &Fundamentals, about: &About) -> String {
    let is_about = |note: &&String| about.words.iter().any(|word| note.contains(word));
    let notes: Vec<&str> = f.notes.iter().filter(is_about).map(|n| &**n).collect();
    if notes.is_empty() {
        "공시된 재무제표에서 이 값을 찾지 못했습니다.".into()
    } else {
        notes.join(" ")
    }
}

/// Places of figures that are still on their way.
fn waiting(ui: &mut Ui, room: f32) {
    for (column, place) in places(ui, room).into_iter().enumerate() {
        for i in 0..6 {
            let y = place.top() + GROUP + (i as f32 + 0.5) * ROW - 4.0;
            let width = 48.0 + ((i * 17 + column * 11) % 30) as f32;
            skeleton(ui, pos2(place.left(), y), width, 10.0);
            let end = 40.0 + ((i * 23 + column * 7) % 26) as f32;
            skeleton(ui, pos2(place.right() - end, y), end, 10.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;
    use vs_core::sample;

    use super::*;

    #[test]
    fn a_loss_is_not_an_unknown_figure() {
        let mut f = sample::fundamentals(&Symbol::new("AAPL")).unwrap();
        f.latest.net_income = Some(dec!(-5));
        f.per = None;
        f.psr = None;
        f.equity = Some(dec!(-1));
        f.pbr = None;
        assert!(matches!(Per.value(&f), Value::Loss("적자")));
        assert!(matches!(Pbr.value(&f), Value::Loss("자본잠식")));
        assert!(matches!(Psr.value(&f), Value::Unknown));
    }

    #[test]
    fn a_missing_figure_has_its_own_reason() {
        let mut f = sample::fundamentals(&Symbol::new("AAPL")).unwrap();
        f.latest.ebitda = None;
        f.notes = vec![
            "시가총액은 보통주만 계산합니다.".into(),
            "감가상각비를 찾지 못했습니다.".into(),
        ];
        let why = why_unknown(&f, &Ebitda.about(&f));
        assert_eq!(why, "감가상각비를 찾지 못했습니다.");
        assert!(why_unknown(&f, &Dividend.about(&f)).contains("재무제표"));
    }
}
