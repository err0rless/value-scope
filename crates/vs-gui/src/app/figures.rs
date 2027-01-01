//! The key figures of a company at a glance, with what each of them means.

use eframe::egui::{
    Align2, Color32, CornerRadius, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{Currency, Decimal, Fundamentals, Symbol};

use crate::chart::bars;
use crate::format;
use crate::theme;
use crate::ui::icons::Icon;
use crate::ui::menus;
use crate::ui::page;
use crate::ui::text;
use crate::ui::widgets::{
    Touch, Trend, focus_ring, icon_button, more, paint_fitted_change, skeleton,
};

/// A name with its value below.
pub(super) const CELL: f32 = 54.0;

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

/// Those that are seen without asking for more.
const FIRST: [Kind; 8] = [
    Per,
    Pbr,
    EvEbitda,
    Ebitda,
    MarketCap,
    OperatingMargin,
    Roe,
    Dividend,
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

/// What is called something, in the same form as a figure.
pub(super) struct Fact {
    pub name: String,
    pub value: String,
}

/// The most important ones in a column, and facts about the trade below them. Returns whether
/// the user wants to see all of them.
pub(super) fn overview(
    ui: &mut Ui,
    symbol: &Symbol,
    known: Option<&Result<Fundamentals, String>>,
    facts: &[Fact],
) -> bool {
    let has_more = matches!(known, Some(Ok(_)));
    let mut is_wanted = false;
    page::section(ui, "주요 지표", |ui| {
        is_wanted = has_more && more(ui, "모두 보기", "모든 지표 보기").clicked();
    });
    match known {
        Some(Ok(f)) => pairs(ui, FIRST.len(), |ui, i, cell| {
            figure(ui, symbol, f, FIRST[i], cell);
        }),
        Some(Err(why)) => {
            page::empty(ui, why, None);
            ui.add_space(20.0);
        }
        None => pairs(ui, FIRST.len(), |ui, i, cell| {
            let width = 52.0 + ((i * 17) % 30) as f32;
            skeleton(ui, pos2(cell.left(), cell.top() + 9.0), width, 10.0);
            skeleton(ui, pos2(cell.left(), cell.top() + 31.0), width + 24.0, 15.0);
        }),
    }
    pairs(ui, facts.len(), |ui, i, cell| {
        fact(ui, cell, &facts[i], theme::TEXT)
    });
    is_wanted
}

/// Cells two by two below each other.
fn pairs(ui: &mut Ui, count: usize, mut add: impl FnMut(&mut Ui, usize, Rect)) {
    for first in (0..count).step_by(2) {
        let cells = halves(ui);
        for (i, cell) in cells.into_iter().enumerate() {
            if first + i < count {
                add(ui, first + i, cell);
            }
        }
    }
}

/// Places for two cells next to each other.
pub(super) fn halves(ui: &mut Ui) -> [Rect; 2] {
    const GAP: f32 = 32.0;
    let size = vec2(ui.available_width(), CELL);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let width = (rect.width() - GAP) / 2.0;
    [0.0, width + GAP]
        .map(|x| Rect::from_min_size(pos2(rect.left() + x, rect.top()), vec2(width, CELL)))
}

/// Something with its name above it.
pub(super) fn fact(ui: &mut Ui, cell: Rect, fact: &Fact, color: Color32) {
    let id = ui.id().with(("fact", &fact.name));
    let response = ui.interact(cell, id, Sense::hover());
    response.widget_info(|| {
        let text = format!("{} {}", fact.name, fact.value);
        WidgetInfo::labeled(WidgetType::Label, true, text)
    });
    paint(ui, cell, &fact.name, &fact.value, color);
}

/// The same for what goes up and down.
pub(super) fn change(ui: &mut Ui, cell: Rect, name: &str, text: &str, trend: Trend) {
    let response = ui.interact(cell, ui.id().with(("fact", name)), Sense::hover());
    response.widget_info(|| {
        let sign = match trend {
            Trend::Up => "+",
            Trend::Down => format::MINUS,
            Trend::Flat => "",
        };
        WidgetInfo::labeled(WidgetType::Label, true, format!("{name} {sign}{text}"))
    });
    paint(ui, cell, name, "", theme::TEXT);
    let at = pos2(cell.left(), cell.top() + 31.0);
    let left = Align2::LEFT_CENTER;
    paint_fitted_change(ui, at, left, text, trend, [17.0, 10.0], cell.width());
}

/// The name is small above the value, whose unit is smaller than its digits.
fn paint(ui: &Ui, cell: Rect, name: &str, value: &str, color: Color32) {
    let at = pos2(cell.left(), cell.top() + 9.0);
    let font = theme::regular(13.5);
    text::paint_elided(ui, at, cell.width(), name, font, theme::MUTED);
    let at = pos2(cell.left(), cell.top() + 31.0);
    text::paint_with_unit(ui, at, value, [20.0, 14.0], cell.width(), color);
}

fn figure(ui: &mut Ui, symbol: &Symbol, f: &Fundamentals, kind: Kind, cell: Rect) {
    let lit = Rect::from_min_max(
        cell.min - vec2(10.0, 4.0),
        pos2(cell.right() + 4.0, cell.bottom() - 6.0),
    );
    let (text, color) = explained(ui, symbol, f, kind, lit);
    paint(ui, cell, kind.name(), &text, color);
}

/// The place of a figure, which explains itself under the pointer. Returns what it says.
fn explained(
    ui: &mut Ui,
    symbol: &Symbol,
    f: &Fundamentals,
    kind: Kind,
    lit: Rect,
) -> (String, Color32) {
    let id = ui.id().with(("figure", symbol, kind));
    let response = ui.interact(lit, id, Sense::focusable_noninteractive() | Sense::hover());
    let value = kind.value(f);
    // A loss is a word, or a number with a sign.
    let (text, color) = match &value {
        Value::Known(value) => (kind.text(f.currency, *value), theme::TEXT),
        Value::Loss(word) => ((*word).into(), theme::TEXT),
        Value::Unknown => (format::UNKNOWN.into(), theme::MUTED),
    };
    response.widget_info(|| {
        let text = match value {
            Value::Unknown => "알 수 없음",
            _ => &text,
        };
        WidgetInfo::labeled(WidgetType::Label, true, format!("{} {text}", kind.name()))
    });
    let touch = Touch::of(ui, &response);
    let round = CornerRadius::from(theme::RADIUS);
    ui.painter().rect_filled(lit, round, touch.light());
    focus_ring(ui, &response, lit, theme::RADIUS);
    menus::explain(&response, 320.0, |ui| explain(ui, f, kind, &text, color));
    (text, color)
}

/// Every figure, by what somebody wants to know. Returns whether the user has seen enough.
pub(super) fn all(ui: &mut Ui, symbol: &Symbol, f: &Fundamentals) -> bool {
    const ROW: f32 = 40.0;
    const GAP: f32 = 48.0;
    let day = f.as_of.map_or(String::new(), |day| {
        format!(" · {}까지", format::short_day(day))
    });
    let about = format!("{}{day}", f.source);
    let mut is_left = false;
    page::section_about(ui, "모든 지표", &about, false, |ui| {
        ui.add_space(-8.0);
        is_left = icon_button(ui, Icon::Close, "지표 접기", true).clicked();
    });
    let size = vec2(ui.available_width(), 30.0 + 6.0 * ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let width = (rect.width() - 2.0 * GAP) / 3.0;
    for (column, (title, kinds)) in GROUPS.iter().enumerate() {
        let left = rect.left() + column as f32 * (width + GAP);
        let at = pos2(left, rect.top() + 12.0);
        let font = theme::semibold(14.0);
        text::paint(ui, at, Align2::LEFT_CENTER, title, font, theme::TEXT);
        for (i, kind) in kinds.iter().enumerate() {
            let top = rect.top() + 30.0 + i as f32 * ROW;
            let row = Rect::from_min_size(pos2(left, top), vec2(width, ROW));
            let lit = row.expand2(vec2(12.0, -0.5));
            let (value, color) = explained(ui, symbol, f, *kind, lit);
            let font = theme::regular(14.5);
            let left = Align2::LEFT_CENTER;
            let name = kind.name();
            let name = text::paint(ui, row.left_center(), left, name, font, theme::MUTED);
            let room = row.right() - name.right() - 10.0;
            let galley = text::fitted_number(ui, &value, theme::semibold, 15.0, 10.0, room);
            let right = Align2::RIGHT_CENTER;
            text::put(ui.painter(), row.right_center(), right, galley, color);
        }
    }
    if !f.notes.is_empty() {
        ui.add_space(22.0);
        text::title(ui, "이 지표를 읽을 때");
        ui.add_space(6.0);
        for note in &f.notes {
            text::paragraph(ui, note, 14.0, theme::MUTED);
            ui.add_space(4.0);
        }
    }
    is_left
}

/// Where a value is between the ends of a scale that is the same for all stocks.
fn scale(ui: &mut Ui, kind: Kind, value: Decimal) {
    let Some([low, high]) = kind.scale() else {
        return;
    };
    let unit = match kind {
        _ if kind.is_percent() => "%",
        Peg => "",
        _ => "배",
    };
    let end = |value: i64| {
        let sign = if value < 0 { format::MINUS } else { "" };
        format!("{sign}{}{unit}", value.abs())
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let font = || theme::regular(12.5);
    let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
    let start = text::paint(
        ui,
        rect.left_center(),
        left,
        &end(low),
        font(),
        theme::MUTED,
    );
    let stop = text::paint(
        ui,
        rect.right_center(),
        right,
        &end(high),
        font(),
        theme::MUTED,
    );
    let y = rect.center().y;
    let line = Rect::from_x_y_ranges(start.right() + 10.0..=stop.left() - 10.0, y - 2.0..=y + 2.0);
    let round = CornerRadius::from(2.0);
    let value = format::float(value) * if kind.is_percent() { 100.0 } else { 1.0 };
    let share = ((value - low as f64) / (high - low) as f64) as f32;
    if low >= 0 {
        bars::place_on_scale(ui, line, share);
        return;
    }
    // From the middle to either side.
    let painter = ui.painter();
    painter.rect_filled(line, round, theme::TRACK);
    let middle = line.center().x;
    let x = line.left() + line.width() * share.clamp(0.0, 1.0);
    let bar = Rect::from_x_y_ranges(middle.min(x)..=middle.max(x), line.y_range());
    painter.rect_filled(bar, round, theme::DATA);
    let zero = Rect::from_center_size(pos2(middle, y), vec2(1.5, 9.0));
    painter.rect_filled(zero, 0.0, theme::DATA);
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
            text::paragraph(ui, text, 13.0, theme::TEXT);
        }
        Value::Loss(_) => {
            let text = "최근 4분기가 적자라서 계산하지 않습니다.";
            text::paragraph(ui, text, 13.0, theme::TEXT);
        }
        Value::Unknown => {
            let why = why_unknown(f, &about);
            text::paragraph(ui, &why, 13.0, theme::TEXT);
        }
        Value::Known(value) => scale(ui, kind, value),
    }
    text::paragraph(ui, &about.from, 13.0, theme::MUTED);
    text::paragraph(ui, about.how, 13.0, theme::MUTED);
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
