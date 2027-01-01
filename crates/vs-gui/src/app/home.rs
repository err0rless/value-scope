//! The first page: what the user owns, and what moves it today. American stocks come first
//! everywhere, as they are what the user trades most.

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, Layout, Rect, Sense, Stroke, Ui, WidgetInfo, WidgetType,
    pos2, vec2,
};
use vs_core::{
    Command, Country, Currency, Decimal, Holding, Indicator, Interval, Link, Money, News, Notable,
    Origin, Portfolio, Session, Source, Store, Symbol, Topic, TradeMode,
};

use super::{Act, Cx, Page, news, stock};
use crate::chart::spark;
use crate::format;
use crate::theme;
use crate::ui::icons::Icon;
use crate::ui::inside;
use crate::ui::page::{self, GAP, INSET};
use crate::ui::text;
use crate::ui::widgets::{
    Button, Choice, Emphasis, Trend, icon_button, named_value, named_width, paint_change, put_tag,
    sample_tag, segmented, skeleton, tag, tag_width, whole_on_hover,
};

#[derive(Default)]
pub(super) struct State {
    /// Only holdings of this country are listed.
    country: Option<Country>,
    /// Sums are in dollars instead of won.
    in_dollars: bool,
}

pub(super) fn show(ui: &mut Ui, cx: &mut Cx, state: &mut State, window: Rect) {
    let area = window.shrink2(vec2(page::EDGE, 0.0));
    page::scroll(ui, "home", area, page::centered(area, 1560.0), |ui| {
        let width = ui.available_width();
        let side = (width * 0.335).clamp(376.0, 500.0).round();
        page::columns(ui, &[width - side - GAP, side], |columns| {
            let [main, side] = columns else { return };
            assets(main, cx, state);
            holdings(main, cx, state);
            notable(main, cx);
            market(side, cx);
            economy(side, cx);
            watched(side, cx);
        });
    });
}

/// Everything in won. `None` if something is in dollars and nobody knows their price.
pub(super) fn in_krw(portfolio: &Portfolio, money: Money) -> Option<Decimal> {
    if money.usd.is_zero() {
        return Some(money.krw);
    }
    let dollars = money.usd.checked_mul(portfolio.usd_krw?)?;
    money.krw.checked_add(dollars)
}

/// Everything in one currency.
fn convert(portfolio: &Portfolio, money: Money, to: Currency) -> Option<Decimal> {
    match to {
        Currency::Krw => in_krw(portfolio, money).map(|won| won.round()),
        Currency::Usd if money.krw.is_zero() => Some(money.usd),
        Currency::Usd => {
            let won = money.krw.checked_div(portfolio.usd_krw?)?;
            money.usd.checked_add(won).map(|v| v.round_dp(2))
        }
    }
}

fn sum(a: Money, b: Money) -> Money {
    Money {
        krw: a.krw.saturating_add(b.krw),
        usd: a.usd.saturating_add(b.usd),
    }
}

/// The stocks and the cash, if anybody knows how much that is.
pub(super) fn total(portfolio: &Portfolio) -> Option<Money> {
    Some(sum(portfolio.value, portfolio.cash?))
}

fn is_zero(money: Money) -> bool {
    money.krw.is_zero() && money.usd.is_zero()
}

/// In one currency if possible, otherwise both next to each other.
fn worth(
    portfolio: &Portfolio,
    money: Money,
    to: Currency,
    show: fn(Currency, Decimal) -> String,
) -> String {
    match convert(portfolio, money, to) {
        Some(value) => show(to, value),
        None if money.krw.is_zero() => show(Currency::Usd, money.usd),
        None => format!(
            "{} · {}",
            show(Currency::Usd, money.usd),
            show(Currency::Krw, money.krw)
        ),
    }
}

/// What a change is relative to what was there before it.
fn rate(portfolio: &Portfolio, change: Money, value: Money) -> Option<Decimal> {
    let change = in_krw(portfolio, change)?;
    let before = in_krw(portfolio, value)?.checked_sub(change)?;
    (before > Decimal::ZERO)
        .then(|| change.checked_div(before))
        .flatten()
}

fn trend_of(portfolio: &Portfolio, money: Money) -> Trend {
    match in_krw(portfolio, money) {
        Some(krw) => Trend::of(krw.round()),
        None if money.krw.is_sign_positive() == money.usd.is_sign_positive() => {
            Trend::of(money.krw.saturating_add(money.usd))
        }
        None => Trend::Flat,
    }
}

/// What the page is about.
fn assets(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    const HEIGHT: f32 = 142.0;
    let store = cx.store;
    let (tray, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    ui.painter().add(page::tray_shape(tray));
    let rect = tray.shrink2(vec2(INSET, 7.0));
    let Some(portfolio) = store.portfolio() else {
        no_assets(ui, cx, rect);
        return;
    };
    let left = rect.left();
    let top = rect.with_max_y(rect.top() + 34.0);
    let layout = Layout::left_to_right(Align::Center);
    let (name, shown) = match total(portfolio) {
        Some(total) => ("총 자산", total),
        None => ("보유 주식 평가금액", portfolio.value),
    };
    inside(ui, "assets", top, layout, |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let title = text::line(ui, name, theme::semibold(15.0));
        let (place, response) = ui.allocate_exact_size(title.size(), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, name));
        ui.painter().galley(place.min, title, theme::TEXT);
        if portfolio.origin == Origin::Sample {
            sample_tag(ui);
        } else if portfolio.mode == TradeMode::Paper {
            tag(ui, "모의투자", theme::MUTED);
        }
        if let Some(at) = portfolio.at {
            let text = format!("{} 기준", format::ago(cx.now, at));
            let galley = text::line(ui, &text, theme::regular(12.5));
            let (place, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
            ui.painter().galley(place.min, galley, theme::MUTED);
        }
        if icon_button(ui, Icon::Refresh, "새로 고침 (F5)", true).clicked() {
            cx.send(Command::Refresh);
        }
        if *store.link(Source::Toss) == Link::Missing {
            let connect = Button::new("내 토스증권 연결").icon(Icon::Key).small();
            if connect.show(ui).clicked() {
                cx.act(Act::Go(Page::Settings));
            }
        }
    });
    let currency = if state.in_dollars {
        Currency::Usd
    } else {
        Currency::Krw
    };
    let bar = (rect.width() * 0.36).min(340.0);
    let text = worth(portfolio, shown, currency, format::sum);
    let room = rect.width() - bar - 150.0;
    let number = text::fitted_number(ui, &text, theme::semibold, 38.0, 18.0, room);
    let at = pos2(left, rect.top() + 65.0);
    let end = text::put(ui.painter(), at, Align2::LEFT_CENTER, number, theme::TEXT);
    let place = Rect::from_min_size(pos2(end.right() + 14.0, at.y - 15.0), vec2(110.0, 30.0));
    if portfolio.usd_krw.is_some() {
        inside(ui, "currency", place, Layout::default(), |ui| {
            let choices = [
                Choice::new(false, "원").named("원화로 보기"),
                Choice::new(true, "$").named("달러로 보기"),
            ];
            segmented(ui, &mut state.in_dollars, &choices, 30.0, None);
        });
    }
    let below = rect.with_min_y(rect.bottom() - 30.0);
    let taken = changes(ui, portfolio, currency, below);
    let place = Rect::from_min_max(
        pos2(rect.right() - bar, rect.top() + 44.0),
        pos2(rect.right(), rect.top() + 96.0),
    );
    parts(ui, portfolio, place);
    if let Some(rate) = portfolio.usd_krw {
        let text = format!("1달러 {}원", format::index(rate));
        let galley = text::number(ui, &text, theme::semibold(13.0));
        let at = pos2(rect.right(), rect.bottom() - 18.0);
        // The market beside it names it, too.
        if taken + 16.0 < at.x - galley.size().x {
            text::put(ui.painter(), at, Align2::RIGHT_CENTER, galley, theme::TEXT);
        }
    }
}

/// What to do as long as nothing is known about the money of the user.
fn no_assets(ui: &mut Ui, cx: &mut Cx, rect: Rect) {
    let left = rect.left();
    let width = rect.width().min(640.0);
    let (title, text, action) = match cx.store.link(Source::Toss) {
        Link::Missing => (
            "내 토스증권을 연결해 주세요",
            "연결하면 내 자산과 실시간 시세가 이 화면에 모입니다. 뉴스와 미국 공시는 지금도 볼 수 있습니다.",
            "토스증권 연결",
        ),
        Link::Failed(why) => (
            "토스증권에 연결하지 못했습니다",
            why.as_str(),
            "연결 설정 보기",
        ),
        Link::Connecting | Link::Connected => {
            let font = theme::semibold(15.0);
            let at = pos2(left, rect.top() + 17.0);
            text::paint(ui, at, Align2::LEFT_CENTER, "총 자산", font, theme::TEXT);
            let text = "계좌 정보를 받고 있습니다.";
            let at = pos2(left + 64.0, at.y);
            let font = theme::regular(12.5);
            text::paint(ui, at, Align2::LEFT_CENTER, text, font, theme::MUTED);
            skeleton(ui, pos2(left, rect.top() + 65.0), 280.0, 30.0);
            let y = rect.bottom() - 18.0;
            skeleton(ui, pos2(left, y), 160.0, 16.0);
            skeleton(ui, pos2(left + 182.0, y), 200.0, 16.0);
            return;
        }
    };
    // All three with the same room above and below them.
    const TITLE: f32 = 32.0;
    const GAP: f32 = 12.0;
    let words = text::wrapped(ui, text, theme::regular(14.0), width, 2);
    let height = TITLE + words.size().y + GAP + theme::CONTROL_HEIGHT;
    let top = rect.center().y - height / 2.0;
    let font = theme::semibold(24.0);
    let at = pos2(left, top + 13.0);
    text::paint(ui, at, Align2::LEFT_CENTER, title, font, theme::TEXT);
    let below = top + TITLE + words.size().y + GAP;
    let at = pos2(left, top + TITLE);
    ui.painter().galley(at, words, theme::MUTED);
    let size = vec2(width, theme::CONTROL_HEIGHT);
    let below = Rect::from_min_size(pos2(left, below), size);
    let layout = Layout::left_to_right(Align::Min);
    inside(ui, "connect", below, layout, |ui| {
        let button = Button::new(action).icon(Icon::Key);
        if button.emphasis(Emphasis::Primary).show(ui).clicked() {
            cx.act(Act::Go(Page::Settings));
        }
    });
}

/// How the value changes, and what can be spent, as long as there is room. Returns where
/// they end.
fn changes(ui: &mut Ui, portfolio: &Portfolio, currency: Currency, rect: Rect) -> f32 {
    const SPACE: f32 = 22.0;
    type Show = fn(Currency, Decimal) -> String;
    let texts = |ui: &Ui, signed: Show, plain: Show| {
        let change = |name: &'static str, change: Money| {
            let mut text = worth(portfolio, change, currency, signed);
            if let Some(rate) = rate(portfolio, change, portfolio.value) {
                text += &format!(" ({})", format::signed_percent(rate));
            }
            (name, text, Some(trend_of(portfolio, change)))
        };
        let mut all = vec![
            change("오늘", portfolio.day_profit),
            change("총 수익", portfolio.profit),
        ];
        // Never added up: Toss doesn't change won into dollars for an order.
        let both = |cash: Money| {
            let dollars = plain(Currency::Usd, cash.usd);
            format!("{dollars} · {}", plain(Currency::Krw, cash.krw))
        };
        let cash = portfolio.cash.filter(|cash| !is_zero(*cash)).map(both);
        let unknown = portfolio.cash.is_none().then(|| "알 수 없음".into());
        all.extend(cash.or(unknown).map(|text| ("주문 가능", text, None)));
        let widths = all
            .iter()
            .map(|(n, t, trend)| named_width(ui, n, t, *trend));
        let width = widths.sum::<f32>() + SPACE * (all.len() - 1) as f32;
        (all, width)
    };
    let (mut all, width) = texts(ui, format::signed_sum, format::sum);
    if width > rect.width() {
        (all, _) = texts(ui, format::signed_amount, format::amount);
    }
    let layout = Layout::left_to_right(Align::Min);
    inside(ui, "changes", rect, layout, |ui| {
        ui.spacing_mut().item_spacing.x = SPACE;
        let mut end = rect.left();
        for (name, text, trend) in all {
            if end + named_width(ui, name, &text, trend) > rect.right() {
                break;
            }
            end = named_value(ui, name, &text, trend).rect.right() + SPACE;
        }
        end
    })
}

/// How the assets are spread, as one tube with a legend below it. Without the cash it is
/// about the stocks alone, like the sum next to it.
fn parts(ui: &mut Ui, portfolio: &Portfolio, rect: Rect) {
    const COLORS: [Color32; 4] = [
        Color32::from_rgb(0xe6, 0xe8, 0xed),
        Color32::from_rgb(0xb9, 0xbb, 0xbf),
        Color32::from_rgb(0x92, 0x94, 0x97),
        Color32::from_rgb(0x75, 0x76, 0x79),
    ];
    let none = Decimal::ZERO;
    let won = |krw, usd| in_krw(portfolio, Money { krw, usd });
    let cash = portfolio.cash.unwrap_or_default();
    let parts = [
        ("미국", won(none, portfolio.value.usd)),
        ("국내", won(portfolio.value.krw, none)),
        ("달러", won(none, cash.usd)),
        ("원화", won(cash.krw, none)),
    ];
    let mut shares = [0.0f32; 4];
    for (share, (_, value)) in shares.iter_mut().zip(&parts) {
        let Some(value) = value else { return };
        *share = format::float(*value).max(0.0) as f32;
    }
    let total: f32 = shares.iter().sum();
    if total <= 0.0 {
        return;
    }
    let tube = rect.with_max_y(rect.top() + 12.0);
    let painter = ui.painter();
    let round = CornerRadius::from(6.0);
    painter.rect_filled(tube.translate(vec2(0.0, 1.0)), round, theme::TRAY_LIP);
    painter.rect_filled(tube, round, theme::TRAY_SHADE);
    let mut left = tube.left();
    for (i, share) in shares.iter().enumerate() {
        let width = tube.width() * share / total;
        if width < 0.5 {
            continue;
        }
        let part = Rect::from_x_y_ranges(left..=left + width, tube.y_range());
        let clip = part.shrink2(vec2(0.75, 0.0));
        painter
            .with_clip_rect(clip.intersect(painter.clip_rect()))
            .rect_filled(tube.shrink(2.0), CornerRadius::from(4.0), COLORS[i]);
        left += width;
    }
    let named: Vec<_> = (0..parts.len())
        .filter(|i| shares[*i] / total >= 0.0005)
        .map(|i| {
            let text = format!("{} {:.0}%", parts[i].0, shares[i] / total * 100.0);
            (i, text::number(ui, &text, theme::regular(12.5)))
        })
        .collect();
    // In one line, or in two columns.
    const MARK: f32 = 13.0;
    const SPACE: f32 = 14.0;
    let widths = named.iter().map(|(_, text)| MARK + text.size().x + SPACE);
    let is_one_line = widths.sum::<f32>() - SPACE <= rect.width();
    let mut x = rect.left();
    for (n, (i, text)) in named.into_iter().enumerate() {
        let (at, row) = if is_one_line {
            (x, 0)
        } else {
            (rect.left() + (n % 2) as f32 * rect.width() / 2.0, n / 2)
        };
        let y = tube.bottom() + 18.0 + row as f32 * 18.0;
        x += MARK + text.size().x + SPACE;
        painter.circle_filled(pos2(at + 4.0, y), 4.0, COLORS[i]);
        let at = pos2(at + MARK, y);
        text::put(painter, at, Align2::LEFT_CENTER, text, theme::MUTED);
    }
}

/// The closes of the last days for a small line.
pub(super) fn closes(store: &Store, symbol: &Symbol, count: usize) -> Vec<f32> {
    let key = (symbol.clone(), Interval::Day);
    let candles = store.candles.get(&key).map_or(&[][..], |(c, _)| c);
    let start = candles.len().saturating_sub(count);
    candles[start..]
        .iter()
        .map(|c| format::float(c.close) as f32)
        .collect()
}

/// Money in one currency.
fn money_in(currency: Currency, value: Decimal) -> Money {
    let none = Decimal::ZERO;
    match currency {
        Currency::Krw => Money {
            krw: value,
            usd: none,
        },
        Currency::Usd => Money {
            krw: none,
            usd: value,
        },
    }
}

fn holdings(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    const ROW: f32 = 54.0;
    let Some(portfolio) = cx.store.portfolio() else {
        return;
    };
    page::tray(ui, 180.0, |ui| {
        let is_sample = portfolio.origin == Origin::Sample;
        let title = format!("보유 종목 {}", portfolio.holdings.len());
        page::heading(ui, &title, is_sample, |ui| {
            let choices = [
                Choice::new(None, "전체").named("모든 보유 종목"),
                Choice::new(Some(Country::Us), "미국").named("미국 보유 종목"),
                Choice::new(Some(Country::Kr), "국내").named("국내 보유 종목"),
            ];
            segmented(ui, &mut state.country, &choices, 30.0, None);
        });
        let in_country = |country: Country| {
            let mut list: Vec<&Holding> = portfolio
                .holdings
                .iter()
                .filter(|h| h.country == country && state.country.is_none_or(|c| c == country))
                .collect();
            list.sort_by(|a, b| b.value.cmp(&a.value).then(a.symbol.cmp(&b.symbol)));
            list
        };
        let groups = [Country::Us, Country::Kr].map(|country| (country, in_country(country)));
        if groups.iter().all(|(_, list)| list.is_empty()) {
            let text = if portfolio.holdings.is_empty() {
                "아직 보유한 종목이 없습니다."
            } else {
                "이 시장에서 보유한 종목이 없습니다."
            };
            page::empty(ui, 120.0, Icon::Stock, text, None);
            return;
        }
        let total = total(portfolio).and_then(|total| in_krw(portfolio, total));
        let about = About {
            portfolio,
            in_dollars: state.in_dollars,
        };
        columns_of_holdings(ui);
        let are_both = groups.iter().all(|(_, list)| !list.is_empty());
        for (country, list) in &groups {
            if are_both {
                group_of_holdings(ui, &about, *country, list);
            }
            page::rows(ui, list.len(), ROW, |ui, i| {
                let holding = list[i];
                let name = format!("{} 상세 보기", holding.name);
                let response = page::row(ui, &holding.symbol, ROW, &name, |ui, rect, _| {
                    let value = in_krw(portfolio, money_in(holding.currency, holding.value));
                    let share = value.zip(total).and_then(|(part, total)| {
                        (total > Decimal::ZERO)
                            .then(|| part.checked_div(total))
                            .flatten()
                    });
                    holding_row(ui, cx.store, rect, holding, &about, share);
                });
                if response.clicked() {
                    cx.act(Act::Open(holding.symbol.clone()));
                }
            });
        }
        ui.add_space(8.0);
    });
}

/// The sums of a market above its stocks, in the same columns and the same currency.
fn group_of_holdings(ui: &mut Ui, about: &About, country: Country, list: &[&Holding]) {
    const HEIGHT: f32 = 36.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let band = rect.shrink2(vec2(10.0, 2.0));
    ui.painter().rect_filled(
        band,
        CornerRadius::from(9.0),
        theme::SUNK.gamma_multiply(0.75),
    );
    let rect = rect.shrink2(vec2(INSET, 0.0));
    let (ends, _) = holding_columns(rect.width());
    let y = rect.center().y;
    let currency = country.currency();
    let name = match country {
        Country::Us => "미국",
        Country::Kr => "국내",
    };
    let text = format!("{name} {}종목", list.len());
    let at = pos2(rect.left(), y);
    let font = theme::semibold(13.0);
    text::paint_number(ui, at, Align2::LEFT_CENTER, &text, font, theme::TEXT);
    let add = |part: fn(&Holding) -> Decimal| {
        list.iter()
            .map(|h| part(h))
            .fold(Decimal::ZERO, Decimal::saturating_add)
    };
    let (value, profit, day) = (add(|h| h.value), add(|h| h.profit), add(|h| h.day_profit));
    let x = ends.map(|end| rect.left() + rect.width() * end);
    let right = Align2::RIGHT_CENTER;
    let (text, _) = about.sums(currency, day, format::signed_sum);
    let text = format!("오늘 {text}");
    let trend = Trend::of(day.round_dp(2));
    let room = rect.width() * (ends[0] - 0.24);
    let galley = text::fitted_number(ui, &text, theme::regular, 12.5, 10.0, room);
    text::put(ui.painter(), pos2(x[0], y), right, galley, trend.text());
    let (text, _) = about.sums(currency, value, format::sum);
    let room = x[1] - x[0] - 14.0;
    let galley = text::fitted_number(ui, &text, theme::semibold, 13.0, 10.0, room);
    text::put(ui.painter(), pos2(x[1], y), right, galley, theme::TEXT);
    let (text, _) = about.sums(currency, profit, format::signed_sum);
    let trend = Trend::of(profit.round_dp(2));
    let room = x[2] - x[1] - 30.0;
    let galley = text::fitted_number(ui, &text, theme::semibold, 13.0, 10.0, room);
    text::put(ui.painter(), pos2(x[2], y), right, galley, trend.text());
}

/// What the name of a holding takes of its row.
const NAME: f32 = 0.27;
const LINE_GAP: f32 = 12.0;

/// Right ends of price, value and profit, and whether a small line fits.
fn holding_columns(width: f32) -> ([f32; 3], bool) {
    if width >= 740.0 {
        ([0.56, 0.79, 1.0], true)
    } else {
        ([0.53, 0.77, 1.0], false)
    }
}

fn columns_of_holdings(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let rect = rect.shrink2(vec2(INSET, 0.0));
    let (ends, has_line) = holding_columns(rect.width());
    let y = rect.center().y - 3.0;
    let font = || theme::regular(12.0);
    let at = pos2(rect.left(), y);
    text::paint(ui, at, Align2::LEFT_CENTER, "종목", font(), theme::QUIET);
    if has_line {
        let at = pos2(rect.left() + rect.width() * NAME + LINE_GAP, y);
        text::paint(ui, at, Align2::LEFT_CENTER, "30일", font(), theme::QUIET);
    }
    for (end, name) in ends.into_iter().zip(["현재가", "평가 금액", "수익"]) {
        let at = pos2(rect.left() + rect.width() * end, y);
        text::paint(ui, at, Align2::RIGHT_CENTER, name, font(), theme::QUIET);
    }
}

/// How sums are shown.
struct About<'a> {
    portfolio: &'a Portfolio,
    in_dollars: bool,
}

impl About<'_> {
    /// A sum in the currency that the user wants to see, and in the other one.
    fn sums(
        &self,
        currency: Currency,
        value: Decimal,
        show: fn(Currency, Decimal) -> String,
    ) -> (String, Option<String>) {
        let own = show(currency, value);
        if currency == Currency::Krw {
            return (own, None);
        }
        let won = in_krw(self.portfolio, money_in(currency, value));
        match won.map(|won| show(Currency::Krw, won.round())) {
            Some(won) if self.in_dollars => (own, Some(won)),
            Some(won) => (won, Some(own)),
            None => (own, None),
        }
    }
}

fn holding_row(
    ui: &mut Ui,
    store: &Store,
    rect: Rect,
    h: &Holding,
    about: &About,
    share: Option<Decimal>,
) {
    let (ends, has_line) = holding_columns(rect.width());
    let x = ends.map(|end| rect.left() + rect.width() * end);
    let (first, second) = (rect.center().y - 9.5, rect.center().y + 10.0);
    let small = || theme::regular(12.5);
    let strong = || theme::semibold(14.0);
    let right = Align2::RIGHT_CENTER;

    let name_end = rect.left() + rect.width() * if has_line { NAME } else { 0.30 };
    let width = name_end - rect.left();
    let at = pos2(rect.left(), first);
    text::paint_elided(ui, at, width, &h.name, strong(), theme::TEXT);
    let owned = format!(
        "{} · 평균 {}",
        format::shares(h.quantity),
        format::money(h.currency, h.average_price)
    );
    let at = pos2(rect.left(), second);
    text::paint_elided(ui, at, width, &owned, small(), theme::QUIET);

    let day = Trend::of(h.day_rate.round_dp(4));
    if has_line {
        let line = Rect::from_min_max(
            pos2(name_end + LINE_GAP, rect.top() + 15.0),
            pos2(name_end + 80.0, rect.bottom() - 15.0),
        );
        let values = closes(store, &h.symbol, 30);
        spark::line(ui.painter(), line, &values);
    }
    let text = format::money(h.currency, h.price);
    let room = x[0] - name_end - if has_line { 88.0 } else { 8.0 };
    let galley = text::fitted_number(ui, &text, theme::semibold, 14.0, 10.0, room);
    text::put(ui.painter(), pos2(x[0], first), right, galley, theme::TEXT);
    let text = format::signed_percent(h.day_rate);
    paint_change(ui, pos2(x[0], second), right, &text, day, 12.5);

    let room = x[1] - x[0] - 16.0;
    let (value, other) = about.sums(h.currency, h.value, format::sum);
    let galley = text::fitted_number(ui, &value, theme::semibold, 14.0, 10.0, room);
    text::put(ui.painter(), pos2(x[1], first), right, galley, theme::TEXT);
    let share = share.map(|share| format!("비중 {}", format::percent(share)));
    let parts: Vec<String> = other.into_iter().chain(share).collect();
    let text = parts.join(" · ");
    let galley = text::fitted_number(ui, &text, theme::regular, 12.5, 9.5, room);
    text::put(
        ui.painter(),
        pos2(x[1], second),
        right,
        galley,
        theme::QUIET,
    );

    let profit = Trend::of(h.profit_rate.round_dp(4));
    let room = x[2] - x[1] - 16.0;
    let (value, _) = about.sums(h.currency, h.profit, format::signed_sum);
    let galley = text::fitted_number(ui, &value, theme::semibold, 14.0, 10.0, room);
    text::put(
        ui.painter(),
        pos2(x[2], first),
        right,
        galley,
        profit.text(),
    );
    let text = format::signed_percent(h.profit_rate);
    paint_change(ui, pos2(x[2], second), right, &text, profit, 12.5);
}

/// What is about America comes first, then the exchange rate, then Korea.
fn rank(indicator: &Indicator) -> u8 {
    match indicator.id.as_str() {
        "USDKRW" => 1,
        id if id.starts_with("KOSPI") || id.starts_with("KOSDAQ") => 2,
        id if id.starts_with("KR") => 3,
        _ => 0,
    }
}

/// Whether the markets trade, indices, the exchange rate and bond yields.
fn market(ui: &mut Ui, cx: &mut Cx) {
    const TILE: f32 = 78.0;
    let store = cx.store;
    page::tray(ui, 148.0, |ui| {
        let is_sample = store.indicators.iter().any(|i| i.origin == Origin::Sample);
        page::heading(ui, "시장", is_sample, |_| {});
        sessions(ui, cx);
        if store.indicators.is_empty() {
            let text = "지수와 환율을 기다리고 있습니다.";
            page::empty(ui, 100.0, Icon::Clock, text, None);
            return;
        }
        let mut list: Vec<&Indicator> = store.indicators.iter().collect();
        list.sort_by_key(|i| rank(i));
        let rows = list.len().div_ceil(2);
        let size = vec2(ui.available_width(), rows as f32 * TILE + 4.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let rect = rect.shrink2(vec2(INSET, 0.0));
        let width = (rect.width() - 20.0) / 2.0;
        for (i, indicator) in list.into_iter().enumerate() {
            let at = vec2((i % 2) as f32 * (width + 20.0), (i / 2) as f32 * TILE);
            let tile = Rect::from_min_size(rect.min + at, vec2(width, TILE - 12.0));
            indicator_tile(ui, tile, indicator);
        }
    });
}

/// America trades nearly around the clock, so its session matters most.
fn sessions(ui: &mut Ui, cx: &Cx) {
    let of = |country: Country| cx.store.hours.iter().find(move |h| h.country == country);
    let known = [("미국", of(Country::Us)), ("국내", of(Country::Kr))];
    if known.iter().all(|(_, hours)| hours.is_none()) {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let mut x = rect.left() + INSET;
    let y = rect.top() + 9.0;
    for (name, hours) in known {
        let Some(hours) = hours else { continue };
        // Full while the exchange is open, a ring while only the trade around it goes on.
        let dot = pos2(x + 3.5, y);
        match hours.session {
            Session::Regular => ui.painter().circle_filled(dot, 3.5, theme::TEXT),
            Session::Closed => ui.painter().circle_filled(dot, 3.0, theme::FAINT),
            Session::Day | Session::Pre | Session::After => {
                let line = Stroke::new(1.5, theme::TEXT);
                ui.painter().circle_stroke(dot, 3.0, line)
            }
        };
        let text = format!("{name} {}", stock::session_text(hours, cx.now));
        let at = pos2(x + 13.0, y);
        let room = rect.right() - INSET - at.x;
        let font = theme::regular(12.5);
        let (place, _) = text::paint_elided(ui, at, room, &text, font, theme::MUTED);
        x = place.right() + 16.0;
    }
}

fn indicator_tile(ui: &mut Ui, rect: Rect, indicator: &Indicator) {
    let name = &indicator.name;
    let trend = indicator
        .change_rate
        .map_or(Trend::Flat, |rate| Trend::of(rate.round_dp(4)));
    let id = ui.id().with(("indicator", &indicator.id));
    let response = ui.interact(rect, id, Sense::hover());
    let value = format::index(indicator.value);
    response
        .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, format!("{name} {value}")));
    let at = pos2(rect.left(), rect.top() + 8.0);
    let half = if indicator.trend.len() > 1 {
        rect.width() * 0.56
    } else {
        rect.width()
    };
    let (_, is_cut) = text::paint_elided(ui, at, half, name, theme::regular(12.5), theme::MUTED);
    whole_on_hover(response, is_cut, name);
    let at = pos2(rect.left(), rect.top() + 29.0);
    let number = text::fitted_number(ui, &value, theme::semibold, 17.0, 11.0, half);
    text::put(ui.painter(), at, Align2::LEFT_CENTER, number, theme::TEXT);
    let at = pos2(rect.left(), rect.top() + 50.0);
    match indicator.change_rate {
        Some(rate) => {
            let text = format::signed_percent(rate);
            paint_change(ui, at, Align2::LEFT_CENTER, &text, trend, 12.5);
        }
        None => {
            let font = theme::regular(12.5);
            text::paint(
                ui,
                at,
                Align2::LEFT_CENTER,
                format::UNKNOWN,
                font,
                theme::QUIET,
            );
        }
    }
    let line = Rect::from_min_max(
        pos2(rect.left() + half + 8.0, rect.top() + 12.0),
        pos2(rect.right() - 2.0, rect.bottom() - 12.0),
    );
    spark::line(ui.painter(), line, &indicator.trend);
}

/// What moves everything, the most important first.
fn economy(ui: &mut Ui, cx: &mut Cx) {
    const MOST: usize = 5;
    let mut list: Vec<&News> = cx
        .store
        .news
        .iter()
        .filter(|n| n.topics.contains(&Topic::Economy))
        .collect();
    list.sort_by_key(|n| std::cmp::Reverse(n.importance));
    list.truncate(MOST);
    page::tray(ui, 160.0, |ui| {
        let is_sample = list.iter().any(|n| n.origin == Origin::Sample);
        page::heading(ui, "중요한 경제 뉴스", is_sample, |ui| {
            let more = Button::new("더 보기")
                .named("뉴스 더 보기")
                .emphasis(Emphasis::Quiet)
                .small();
            if more.show(ui).clicked() {
                cx.act(Act::Go(Page::News));
            }
        });
        if list.is_empty() {
            let text = news::why_empty(cx.store, "아직 경제 뉴스가 없습니다.");
            page::empty(ui, 110.0, Icon::News, &text, None);
            return;
        }
        for news in list {
            news::row(ui, cx, news, false);
        }
        ui.add_space(8.0);
    });
}

fn notable(ui: &mut Ui, cx: &mut Cx) {
    const ROW: f32 = 52.0;
    let mut list: Vec<&Notable> = cx.store.notable.iter().collect();
    list.sort_by_key(|n| n.symbol.country() == Country::Kr);
    page::tray(ui, 150.0, |ui| {
        let is_sample = list.iter().any(|n| n.origin == Origin::Sample);
        page::heading(ui, "눈여겨볼 종목", is_sample, |ui| {
            page::aside(ui, "거래와 공시가 평소보다 많은 종목");
        });
        if list.is_empty() {
            let text = "평소보다 움직임이 큰 종목이 없습니다.";
            page::empty(ui, 100.0, Icon::Search, text, None);
            return;
        }
        for notable in list {
            let name = format!("{} 살펴보기", notable.name);
            let response = page::row(ui, &notable.symbol, ROW, &name, |ui, rect, _| {
                notable_row(ui, rect, notable);
            });
            if response.clicked() {
                cx.act(Act::Open(notable.symbol.clone()));
            }
        }
        ui.add_space(8.0);
    });
}

fn notable_row(ui: &mut Ui, rect: Rect, notable: &Notable) {
    let (first, second) = (rect.center().y - 9.5, rect.center().y + 9.5);
    let name_width = rect.width() * 0.25;
    let at = pos2(rect.left(), first);
    let font = theme::semibold(14.0);
    text::paint_elided(ui, at, name_width, &notable.name, font, theme::TEXT);
    let at = pos2(rect.left(), second);
    let symbol = notable.symbol.as_str();
    text::paint_elided(
        ui,
        at,
        name_width,
        symbol,
        theme::regular(12.5),
        theme::QUIET,
    );

    let end = rect.right();
    let currency = notable.symbol.country().currency();
    let price = notable
        .price
        .map_or(format::UNKNOWN.into(), |p| format::money(currency, p));
    let font = theme::semibold(14.0);
    let place = text::paint_number(
        ui,
        pos2(end, first),
        Align2::RIGHT_CENTER,
        &price,
        font,
        theme::TEXT,
    );
    if let Some(rate) = notable.change_rate {
        let text = format::signed_percent(rate);
        let trend = Trend::of(rate.round_dp(4));
        paint_change(
            ui,
            pos2(end, second),
            Align2::RIGHT_CENTER,
            &text,
            trend,
            12.5,
        );
    }
    // As many reasons as fit.
    let mut x = rect.left() + name_width + 14.0;
    let last = place.left() - 20.0;
    for reason in &notable.reasons {
        if x + tag_width(ui, &reason.text) > last {
            break;
        }
        let at = pos2(x, rect.center().y);
        x = put_tag(ui, at, &reason.text) + 6.0;
    }
}

fn watched(ui: &mut Ui, cx: &mut Cx) {
    const ROW: f32 = 50.0;
    let store = cx.store;
    page::tray(ui, 150.0, |ui| {
        let quotes = store.watched.iter().filter_map(|s| store.quotes.get(s));
        let is_sample = quotes.into_iter().any(|q| q.origin == Origin::Sample);
        let title = format!("관심 종목 {}", store.watched.len());
        page::heading(ui, &title, is_sample, |ui| {
            if icon_button(ui, Icon::Plus, "관심 종목 찾기", true).clicked() {
                cx.act(Act::Search);
            }
        });
        if store.watched.is_empty() {
            let text = "관심 있는 종목의 별을 누르면 여기에 모입니다.";
            if page::empty(ui, 120.0, Icon::Star, text, Some("종목 찾기")) {
                cx.act(Act::Search);
            }
            return;
        }
        let mut list: Vec<&Symbol> = store.watched.iter().collect();
        list.sort_by_key(|s| s.country() == Country::Kr);
        page::rows(ui, list.len(), ROW, |ui, i| {
            let symbol = list[i];
            let name = format!("{} 관심 종목", store.name(symbol));
            let response = page::row(ui, symbol, ROW, &name, |ui, rect, _| {
                stock_row(ui, store, rect, symbol);
            });
            if response.clicked() {
                cx.act(Act::Open(symbol.clone()));
            }
        });
        ui.add_space(8.0);
    });
}

/// A stock with its way of the last weeks and its price.
pub(super) fn stock_row(ui: &mut Ui, store: &Store, rect: Rect, symbol: &Symbol) {
    let (first, second) = (rect.center().y - 9.0, rect.center().y + 9.5);
    let small = || theme::regular(12.5);
    let width = rect.width() * 0.38;
    let at = pos2(rect.left(), first);
    let font = theme::semibold(14.0);
    text::paint_elided(ui, at, width, store.name(symbol), font, theme::TEXT);
    let at = pos2(rect.left(), second);
    text::paint_elided(ui, at, width, symbol.as_str(), small(), theme::QUIET);
    let Some(quote) = store.quotes.get(symbol) else {
        let at = pos2(rect.right(), rect.center().y);
        let text = "시세 없음";
        text::paint(ui, at, Align2::RIGHT_CENTER, text, small(), theme::QUIET);
        return;
    };
    let rate = quote.change_rate();
    let trend = rate.map_or(Trend::Flat, |rate| Trend::of(rate.round_dp(4)));
    let line = Rect::from_min_max(
        pos2(rect.left() + width + 10.0, rect.top() + 14.0),
        pos2(
            rect.left() + width + 10.0 + rect.width() * 0.22,
            rect.bottom() - 14.0,
        ),
    );
    let values = closes(store, symbol, 30);
    spark::line(ui.painter(), line, &values);
    let currency = symbol.country().currency();
    let price = format::money(currency, quote.price);
    let right = Align2::RIGHT_CENTER;
    let room = rect.right() - line.right() - 12.0;
    let galley = text::fitted_number(ui, &price, theme::semibold, 14.0, 10.0, room);
    text::put(
        ui.painter(),
        pos2(rect.right(), first),
        right,
        galley,
        theme::TEXT,
    );
    let text = rate.map_or(format::UNKNOWN.into(), format::signed_percent);
    paint_change(ui, pos2(rect.right(), second), right, &text, trend, 12.5);
}
