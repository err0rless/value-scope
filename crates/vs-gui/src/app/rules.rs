//! The form for a new rule, and what a rule for real money is confirmed with. The form only
//! makes a draft, and nothing trades before it is created.

use std::time::Duration;

use eframe::egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, Id, Key, Layout, Pos2, Rect, RectAlign,
    Sense, Shape, Stroke, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::chrono::{Datelike, Months, NaiveDate};
use vs_core::{
    AiState, AiTask, AiTool, Command, Country, Currency, Decimal, OrderPrice, RuleDraft,
    RuleTicket, Side, Store, Symbol, TradeMode, Trigger,
};

use super::ticket::{Note, head, note};
use super::{Act, Cx, ai, order_name};
use crate::format::{self, particle};
use crate::theme;
use crate::ui::chrome;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::inside;
use crate::ui::menus;
use crate::ui::motion::{self, Spring};
use crate::ui::page;
use crate::ui::sheet::{self, Sheet};
use crate::ui::text;
use crate::ui::widgets::{
    Button, Choice, Emphasis, Field, Touch, focus_ring, segmented, slide_to_confirm,
};

/// Seconds after which an answer doesn't come any more.
const PATIENCE: f64 = 10.0;

/// What can start an order, in everyday words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Template {
    Fall,
    Rise,
    Bracket,
    Golden,
    Dead,
    RsiLow,
    RsiHigh,
}

use Template::*;

const BY_PRICE: [Template; 3] = [Fall, Rise, Bracket];
const DAILY: [Template; 4] = [Golden, Dead, RsiLow, RsiHigh];

impl Template {
    fn title(self) -> &'static str {
        match self {
            Fall => "가격이 내려오면",
            Rise => "가격이 오르면",
            Bracket => "손절·익절",
            Golden => "골든크로스",
            Dead => "데드크로스",
            RsiLow => "RSI가 낮아지면",
            RsiHigh => "RSI가 높아지면",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Fall => "정한 가격 이하에서 주문",
            Rise => "정한 가격 이상에서 주문",
            Bracket => "먼저 닿는 쪽에서 매도",
            Golden => "짧은 평균이 위로 지날 때",
            Dead => "짧은 평균이 아래로 지날 때",
            RsiLow => "정한 값 이하일 때",
            RsiHigh => "정한 값 이상일 때",
        }
    }

    fn of(trigger: Trigger) -> Self {
        match trigger {
            Trigger::PriceAtMost(_) => Fall,
            Trigger::PriceAtLeast(_) => Rise,
            Trigger::Bracket { .. } => Bracket,
            Trigger::GoldenCross { .. } => Golden,
            Trigger::DeadCross { .. } => Dead,
            Trigger::RsiAtMost { .. } => RsiLow,
            Trigger::RsiAtLeast { .. } => RsiHigh,
        }
    }
}

/// How long the rule waits.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Until {
    Months(u32),
    /// From a draft that somebody else has made.
    Day(NaiveDate),
}

impl Until {
    fn day(self, today: NaiveDate) -> NaiveDate {
        match self {
            Self::Months(count) => today
                .checked_add_months(Months::new(count))
                .unwrap_or(today),
            Self::Day(day) => day,
        }
    }
}

pub(crate) struct Editor {
    symbol: Symbol,
    template: Template,
    price: String,
    stop: String,
    take: String,
    averages: (u16, u16),
    period: u16,
    rsi: String,
    side: Side,
    shares: String,
    is_market: bool,
    limit: String,
    /// The limits of the two orders of a bracket. An empty one is the price that is waited for.
    loss: String,
    profit: String,
    until: Until,
    /// Empty as long as the user hasn't typed one. The rule then gets a fitting one.
    name: String,
    /// A rule for real money is confirmed on a page of its own.
    confirming: Option<Proposal>,
    wish: Wish,
}

/// A rule for real money that waits for a pull. What is shown with it is what starts, whatever
/// happens to the form, and only after it was checked.
pub(crate) struct Proposal {
    draft: RuleDraft,
    /// When it was asked for, in seconds.
    asked_at: Option<f64>,
    ticket: Option<RuleTicket>,
}

impl Proposal {
    pub fn new(draft: RuleDraft) -> Self {
        Self {
            draft,
            asked_at: None,
            ticket: None,
        }
    }

    /// The answer may be to a question that nobody asks any more.
    pub fn take(&mut self, ticket: RuleTicket) {
        if self.ticket.is_none() && ticket.draft == self.draft {
            self.ticket = Some(ticket);
        }
    }

    /// Asks once what there is to know. Returns whether the answer doesn't come any more.
    fn ask(&mut self, ui: &Ui, cx: &mut Cx) -> bool {
        let now = ui.input(|i| i.time);
        if self.ticket.is_some() {
            return false;
        }
        let asked_at = *self.asked_at.get_or_insert_with(|| {
            cx.send(Command::CheckRule(self.draft.clone()));
            now
        });
        let left = asked_at + PATIENCE - now;
        if left > 0.0 {
            let wait = Duration::from_secs_f64(left + 0.01);
            ui.ctx().request_repaint_after(wait);
        }
        left <= 0.0
    }
}

/// What the user has written in their own words, for an assistant that fills in the form.
#[derive(Default)]
struct Wish {
    text: String,
    /// What the assistant is working on.
    asked: Option<AiTask>,
    /// Whose values are in the form.
    filled_by: Option<AiTool>,
    /// What it could not do, or needs to know.
    problem: Option<String>,
}

impl Editor {
    /// What the user is asked about, after the form.
    pub fn proposal(&mut self) -> Option<&mut Proposal> {
        self.confirming.as_mut()
    }

    /// With values near the present price, so the form is never empty.
    pub fn new(store: &Store, symbol: &Symbol) -> Self {
        let held = store.holding(symbol, store.mode);
        let is_etf = store.stocks.get(symbol).is_some_and(|s| s.is_etf);
        let now = store.quotes.get(symbol).map(|q| q.price);
        let near = |percent: i64| {
            let Some(now) = now else {
                return String::new();
            };
            let price = now * Decimal::new(100 + percent, 2);
            let price = format::on_tick(symbol, is_etf, price);
            format::price(symbol.country().currency(), price)
        };
        let whole = held.map(|h| h.quantity.floor());
        let shares = whole.filter(|q| !q.is_zero()).unwrap_or(Decimal::ONE);
        Self {
            symbol: symbol.clone(),
            template: if whole.is_some() { Bracket } else { Fall },
            price: near(-5),
            stop: near(-8),
            take: near(15),
            averages: (20, 60),
            period: 14,
            rsi: "30".into(),
            side: if whole.is_some() {
                Side::Sell
            } else {
                Side::Buy
            },
            shares: format::quantity(shares),
            is_market: true,
            limit: near(0),
            loss: String::new(),
            profit: String::new(),
            until: Until::Months(3),
            name: String::new(),
            confirming: None,
            wish: Wish::default(),
        }
    }

    /// Takes a draft over that comes from somewhere else. The user still has to create it.
    fn fill(&mut self, draft: &RuleDraft) {
        let currency = self.currency();
        let price = |value| format::price(currency, value);
        self.template = Template::of(draft.trigger);
        match draft.trigger {
            Trigger::PriceAtMost(value) | Trigger::PriceAtLeast(value) => self.price = price(value),
            Trigger::Bracket {
                stop_loss,
                take_profit,
            } => {
                self.stop = price(stop_loss);
                self.take = price(take_profit);
            }
            Trigger::GoldenCross { short, long } | Trigger::DeadCross { short, long } => {
                self.averages = (short, long);
            }
            Trigger::RsiAtMost { period, value } | Trigger::RsiAtLeast { period, value } => {
                self.period = period;
                self.rsi = format::quantity(value);
            }
        }
        self.side = draft.side;
        self.shares = format::quantity(draft.quantity);
        self.is_market = matches!(draft.price, OrderPrice::Market);
        self.loss.clear();
        self.profit = draft.profit_limit.map(price).unwrap_or_default();
        if let OrderPrice::Limit(value) = draft.price {
            match self.template {
                Bracket => self.loss = price(value),
                _ => self.limit = price(value),
            }
        }
        self.until = Until::Day(draft.until);
        self.name = draft.name.clone();
    }

    /// Takes over what the assistant has answered, once.
    fn take_answer(&mut self, store: &Store) {
        let Some(task) = &self.wish.asked else {
            return;
        };
        let state = ai::find(store, task).map(|job| &job.state);
        match state {
            Some(AiState::Working) => return,
            Some(AiState::Done(answer)) => match &answer.rule {
                // Another stock has other prices.
                Some(rule) if rule.symbol == self.symbol => {
                    self.fill(rule);
                    self.wish.filled_by = Some(answer.tool);
                }
                _ => self.wish.problem = Some("이 종목의 규칙으로 옮기지 못했습니다.".into()),
            },
            Some(AiState::Failed(why)) => self.wish.problem = Some(why.clone()),
            // It was canceled.
            Some(AiState::Canceled) | None => {}
        }
        self.wish.asked = None;
    }

    /// Nobody needs an answer any more when the form is gone.
    fn cancel(&mut self, cx: &mut Cx) {
        let task = self.wish.asked.take();
        let job = task.and_then(|task| ai::find(cx.store, &task));
        if let Some(job) = job.filter(|job| job.state == AiState::Working) {
            cx.send(Command::CancelAi(job.id));
        }
    }

    fn currency(&self) -> Currency {
        self.symbol.country().currency()
    }

    fn choose(&mut self, template: Template) {
        self.template = template;
        // Values of the other direction would be reached at once.
        match template {
            Bracket => self.side = Side::Sell,
            RsiLow if self.rsi == "70" => self.rsi = "30".into(),
            RsiHigh if self.rsi == "30" => self.rsi = "70".into(),
            _ => {}
        }
    }

    /// The broker takes the two orders of a bracket only with limits.
    fn is_limit_only(&self, store: &Store) -> bool {
        self.template == Bracket && store.mode == TradeMode::Live
    }

    /// What the order is made for, and the one that takes a profit if that is another one.
    fn prices(
        &self,
        trigger: Trigger,
        is_market: bool,
    ) -> Result<(OrderPrice, Option<Decimal>), &'static str> {
        let known = |text: &str| format::parse(text).filter(|v| *v > Decimal::ZERO);
        if is_market {
            return Ok((OrderPrice::Market, None));
        }
        let Trigger::Bracket {
            stop_loss,
            take_profit,
        } = trigger
        else {
            let limit = known(&self.limit).ok_or("주문 가격을 입력해 주세요.")?;
            return Ok((OrderPrice::Limit(limit), None));
        };
        // Above the price that starts it an order would wait, and the other one is gone.
        let limit = |text: &str, at: Decimal, wrong| match text.trim() {
            "" => Ok(at),
            text => known(text).filter(|price| *price <= at).ok_or(wrong),
        };
        let wrong = "손절 주문 가격은 손절 가격과 같거나 낮아야 합니다.";
        let loss = limit(&self.loss, stop_loss, wrong)?;
        let wrong = "익절 주문 가격은 익절 가격과 같거나 낮아야 합니다.";
        let profit = limit(&self.profit, take_profit, wrong)?;
        Ok((OrderPrice::Limit(loss), Some(profit)))
    }

    fn trigger(&self) -> Result<Trigger, &'static str> {
        let known = |text: &str| format::parse(text).filter(|v| *v > Decimal::ZERO);
        let price = || known(&self.price).ok_or("기준 가격을 입력해 주세요.");
        let (short, long) = self.averages;
        let period = self.period;
        let rsi = || {
            let value = known(&self.rsi).ok_or("RSI 값을 입력해 주세요.")?;
            if value < Decimal::ONE_HUNDRED {
                Ok(value)
            } else {
                Err("RSI는 0에서 100 사이입니다.")
            }
        };
        Ok(match self.template {
            Fall => Trigger::PriceAtMost(price()?),
            Rise => Trigger::PriceAtLeast(price()?),
            Bracket => {
                let stop_loss = known(&self.stop).ok_or("손절 가격을 입력해 주세요.")?;
                let take_profit = known(&self.take).ok_or("익절 가격을 입력해 주세요.")?;
                if stop_loss >= take_profit {
                    return Err("손절 가격은 익절 가격보다 낮아야 합니다.");
                }
                Trigger::Bracket {
                    stop_loss,
                    take_profit,
                }
            }
            Golden => Trigger::GoldenCross { short, long },
            Dead => Trigger::DeadCross { short, long },
            RsiLow => Trigger::RsiAtMost {
                period,
                value: rsi()?,
            },
            RsiHigh => Trigger::RsiAtLeast {
                period,
                value: rsi()?,
            },
        })
    }

    fn draft(&self, store: &Store, today: NaiveDate) -> Result<RuleDraft, &'static str> {
        let known = |text: &str| format::parse(text).filter(|v| *v > Decimal::ZERO);
        let trigger = self.trigger()?;
        let quantity = known(&self.shares).ok_or("수량을 입력해 주세요.")?;
        if !quantity.fract().is_zero() {
            return Err("규칙은 1주 단위로만 주문합니다.");
        }
        let is_market = self.is_market && !self.is_limit_only(store);
        let (price, profit_limit) = self.prices(trigger, is_market)?;
        let until = self.until.day(today);
        if until < today {
            return Err("기간이 이미 지났습니다.");
        }
        let name = match self.name.trim() {
            "" => self.fitting_name(store.name(&self.symbol), trigger),
            name => name.into(),
        };
        Ok(RuleDraft {
            name,
            symbol: self.symbol.clone(),
            trigger,
            side: self.side,
            quantity,
            price,
            profit_limit,
            until,
        })
    }

    fn fitting_name(&self, name: &str, trigger: Trigger) -> String {
        let side = format::side(self.side);
        let money = |value| format::money(self.currency(), value);
        match trigger {
            Trigger::PriceAtMost(price) => format!("{name} {} 이하 {side}", money(price)),
            Trigger::PriceAtLeast(price) => format!("{name} {} 이상 {side}", money(price)),
            Trigger::Bracket { .. } => format!("{name} 손절·익절"),
            Trigger::GoldenCross { .. } => format!("{name} 골든크로스 {side}"),
            Trigger::DeadCross { .. } => format!("{name} 데드크로스 {side}"),
            Trigger::RsiAtMost { value, .. } => {
                format!("{name} RSI {} 이하 {side}", format::quantity(value))
            }
            Trigger::RsiAtLeast { value, .. } => {
                format!("{name} RSI {} 이상 {side}", format::quantity(value))
            }
        }
    }
}

/// What the rule does, in one sentence.
pub(super) fn sentence(draft: &RuleDraft, name: &str) -> String {
    let currency = draft.symbol.country().currency();
    let money = |value| format::money(currency, value);
    let when = match draft.trigger {
        Trigger::PriceAtMost(price) => {
            format!("{name} 현재가가 {} 이하가 되면", money(price))
        }
        Trigger::PriceAtLeast(price) => {
            format!("{name} 현재가가 {} 이상이 되면", money(price))
        }
        Trigger::Bracket {
            stop_loss,
            take_profit,
        } => format!(
            "{name} 현재가가 {} 이하로 내려가거나 {} 이상으로 오르면",
            money(stop_loss),
            money(take_profit)
        ),
        Trigger::GoldenCross { short, long } => {
            format!("{name}의 {short}일 평균선이 {long}일 평균선을 위로 지나면")
        }
        Trigger::DeadCross { short, long } => {
            format!("{name}의 {short}일 평균선이 {long}일 평균선을 아래로 지나면")
        }
        Trigger::RsiAtMost { period, value } => {
            let value = format::quantity(value);
            format!("{name}의 {period}일 RSI가 {value} 이하가 되면")
        }
        Trigger::RsiAtLeast { period, value } => {
            let value = format::quantity(value);
            format!("{name}의 {period}일 RSI가 {value} 이상이 되면")
        }
    };
    let shares = format::shares(draft.quantity);
    let object = particle(&shares, "을", "를");
    let how = match (draft.trigger, draft.price, draft.profit_price()) {
        (Trigger::Bracket { .. }, OrderPrice::Limit(loss), OrderPrice::Limit(profit)) => format!(
            "손절은 {}, 익절은 {}에 지정가로",
            money(loss),
            money(profit)
        ),
        (_, OrderPrice::Market, _) => "시장가로".into(),
        (_, OrderPrice::Limit(price), _) => format!("{}에 지정가로", money(price)),
    };
    let side = format::side(draft.side);
    format!("{when} {shares}{object} {how} {side}합니다.")
}

/// Returns whether the sheet stays.
pub(super) fn edit(
    ctx: &Context,
    cx: &mut Cx,
    editor: &mut Editor,
    is_new: bool,
    from: Option<Rect>,
) -> bool {
    let sheet = Sheet {
        width: if editor.confirming.is_some() {
            480.0
        } else {
            860.0
        },
        from,
        is_new,
        keeps_input: true,
        top: None,
    };
    editor.take_answer(cx.store);
    let shown = sheet::show(ctx, "rule", sheet, |ui| {
        let is_confirming = editor.confirming.is_some();
        sheet::scroll(ui, is_confirming, sheet::room(ctx), |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
            match editor.confirming.take() {
                Some(proposal) => confirm(ui, cx, editor, proposal),
                None => form(ui, cx, editor),
            }
        })
    });
    let stays = shown.inner && !shown.is_left;
    if !stays {
        editor.cancel(cx);
    }
    stays
}

fn form(ui: &mut Ui, cx: &mut Cx, editor: &mut Editor) -> bool {
    let store = cx.store;
    let is_live = store.mode == TradeMode::Live;
    let stays = !head(ui, "새 자동매매 규칙");
    let about = if is_live {
        "실제 돈으로 주문하고, 앱을 꺼도 계속 작동합니다"
    } else {
        "실제 주문이 아니며, 앱이 켜져 있는 동안만 작동합니다"
    };
    chrome::mode_line(ui, is_live, about);
    // What to wait for on the left, its values and the button on the right.
    let whole = ui.available_rect_before_wrap();
    let id = ui.id().with("height");
    let known: Option<f32> = ui.ctx().data(|data| data.get_temp(id));
    let left = Rect::from_min_size(whole.min, vec2(TEMPLATES, known.unwrap_or(0.0)));
    templates(ui, left, editor);
    let right = whole.with_min_x(left.right() + 24.0);
    let (height, is_made) = inside(ui, "values", right, Layout::default(), |ui| {
        let is_made = fields(ui, cx, editor);
        (ui.min_rect().height(), is_made)
    });
    if known.is_none_or(|known| (known - height).abs() > 0.5) {
        ui.ctx().data_mut(|data| data.insert_temp(id, height));
        ui.ctx().request_repaint();
    }
    ui.allocate_exact_size(vec2(whole.width(), height), Sense::hover());
    stays && !is_made
}

/// Returns whether the rule has been created.
fn fields(ui: &mut Ui, cx: &mut Cx, editor: &mut Editor) -> bool {
    let store = cx.store;
    let today = cx.now.date_naive();
    stock(ui, store, editor);
    if ai::is_on(store) {
        wish(ui, cx, editor);
    }
    values(ui, store, editor, today);
    let draft = editor.draft(store, today);
    preview(ui, store, editor, draft.as_ref().map_err(|e| *e));
    let is_live = store.mode == TradeMode::Live;
    let (text, emphasis) = match is_live {
        true => ("다음: 실거래 규칙 확인", Emphasis::Normal),
        false => ("모의 규칙 만들기", Emphasis::Primary),
    };
    let button = Button::new(text)
        .emphasis(emphasis)
        .enabled(draft.is_ok())
        .large()
        .width(ui.available_width());
    let (true, Ok(draft)) = (button.show(ui).clicked(), draft) else {
        return false;
    };
    if is_live {
        // An answer that comes from now on has nothing to fill in any more.
        editor.cancel(cx);
        editor.confirming = Some(Proposal::new(draft));
        return false;
    }
    cx.send(Command::CreateRule(draft));
    true
}

/// A sentence that the assistant turns into values of the form below. It creates nothing.
fn wish(ui: &mut Ui, cx: &mut Cx, editor: &mut Editor) {
    const BUTTON: f32 = 104.0;
    let store = cx.store;
    let size = vec2(ui.available_width(), 38.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let job = editor.wish.asked.as_ref();
    let job = job.and_then(|task| ai::find(store, task));
    let passed = job.map(|job| ai::duration(ai::seconds(ui.ctx(), cx.now, job)));
    let place = rect.with_max_x(rect.right() - BUTTON - 8.0);
    let field = Field {
        hint: match editor.currency() {
            Currency::Usd => "말로 적기: 150달러까지 떨어지면 10주 매수",
            Currency::Krw => "말로 적기: 7만원까지 떨어지면 10주 매수",
        },
        unit: passed.as_deref().unwrap_or_default(),
        inset: [38.0, 12.0],
        ..Field::new("규칙을 말로 적기", place.width())
    };
    let response = field.put(ui, Id::new("rule wish"), place, &mut editor.wish.text);
    let is_entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let at = pos2(place.left() + 20.0, place.center().y);
    let color = match job {
        Some(_) => theme::TEXT,
        None => theme::MUTED,
    };
    paint_icon(ui.painter(), at, 16.0, Icon::Sparkle, color);
    let text = editor.wish.text.trim().to_owned();
    let is_ready = job.is_some() || !text.is_empty();
    let place = rect.with_min_x(rect.right() - BUTTON);
    let place = Align2::CENTER_CENTER.align_size_within_rect(vec2(BUTTON, 34.0), place);
    let is_clicked = inside(ui, "fill in", place, Layout::default(), |ui| {
        let (text, name) = match job {
            Some(_) => ("취소", "양식 채우기 취소"),
            None => ("양식 채우기", "AI로 양식 채우기"),
        };
        let button = Button::new(text).named(name).width(BUTTON);
        button.enabled(is_ready).show(ui).clicked()
    });
    match job {
        Some(_) if is_clicked => editor.cancel(cx),
        None if is_ready && (is_clicked || is_entered) => {
            let task = AiTask::Rule(editor.symbol.clone(), text);
            cx.act(Act::Explain(task.clone()));
            editor.wish = Wish {
                text: std::mem::take(&mut editor.wish.text),
                asked: Some(task),
                ..Wish::default()
            };
        }
        _ => {}
    }
    if let Some(problem) = &editor.wish.problem {
        note(ui, problem, Note::Problem);
    } else if let Some(tool) = editor.wish.filled_by {
        let text = format!(
            "AI({})가 아래 양식을 채웠습니다. 값이 맞는지 확인한 뒤 만들어 주세요.",
            tool.name()
        );
        point(ui, Icon::Check, &text);
    }
}

/// What a rule for real money means, and the slide that creates it.
fn confirm(ui: &mut Ui, cx: &mut Cx, editor: &mut Editor, mut proposal: Proposal) -> bool {
    let stays = !head(ui, "실거래 규칙 확인");
    let draft = &proposal.draft;
    well(ui, &sentence(draft, cx.store.name(&draft.symbol)), 17.0);
    amounts(ui, cx.store, &proposal);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        let until = format::full_day(draft.until);
        for (icon, text) in [
            (
                Icon::Bolt,
                "앱을 닫거나 컴퓨터를 꺼도 계속 실행됩니다. 규칙은 토스증권에 등록됩니다.".into(),
            ),
            (
                Icon::Warning,
                "조건이 맞으면 다시 묻지 않고 실제 돈으로 주문합니다.".into(),
            ),
            (
                Icon::Clock,
                format!("{until}까지 기다리며, 한 번 주문하면 끝납니다."),
            ),
            (
                Icon::Stop,
                "'모두 중지'를 누르면 이 규칙도 멈춥니다.".into(),
            ),
        ] {
            point(ui, icon, &text);
        }
        // The broker waits for the price at any time, but not with this kind of order.
        let is_american = draft.symbol.country() == Country::Us;
        if is_american && !draft.trigger.is_daily() && draft.price == OrderPrice::Market {
            let text = "정규장이 아닐 때 조건이 맞으면 시장가 주문이 거부될 수 있습니다.";
            point(ui, Icon::Info, text);
        }
    });
    let text = format!(
        "밀어서 {} 규칙 시작",
        order_name(TradeMode::Live, draft.side)
    );
    if start(ui, cx, &mut proposal, &text) {
        cx.send(Command::CreateRule(proposal.draft));
        return false;
    }
    let back = Button::new("뒤로").width(ui.available_width());
    if !back.show(ui).clicked() {
        editor.confirming = Some(proposal);
    }
    stays
}

/// A paused rule for real money goes on, which is as serious as a new one. Returns whether the
/// sheet stays.
pub(super) fn resume(
    ctx: &Context,
    cx: &mut Cx,
    (id, proposal): (&str, &mut Proposal),
    is_new: bool,
    from: Option<Rect>,
) -> bool {
    let sheet = Sheet {
        width: 440.0,
        from,
        is_new,
        keeps_input: false,
        top: None,
    };
    let shown = sheet::show(ctx, "resume", sheet, |ui| {
        sheet::scroll(ui, "contents", sheet::room(ctx), |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 14.0);
            let stays = !head(ui, "실거래 규칙을 다시 시작할까요?");
            let draft = &proposal.draft;
            well(ui, &sentence(draft, cx.store.name(&draft.symbol)), 15.0);
            amounts(ui, cx.store, proposal);
            let about =
                "앱을 닫아도 계속 실행되고, 조건이 맞으면 다시 묻지 않고 실제 돈으로 주문합니다.";
            point(ui, Icon::Bolt, about);
            if start(ui, cx, proposal, "밀어서 실거래 규칙 시작") {
                cx.send(Command::SetRuleActive(id.to_owned(), true));
                return false;
            }
            stays
        })
    });
    shown.inner && !shown.is_left
}

/// What the order comes to, or both orders of a bracket.
fn amounts(ui: &mut Ui, store: &Store, proposal: &Proposal) {
    let rate = store.portfolio_of(TradeMode::Live).and_then(|p| p.usd_krw);
    let text = |ticket: &RuleTicket, amount: Option<Decimal>| {
        let amount = amount?;
        let text = format::sum(ticket.currency, amount);
        let won = match ticket.currency {
            Currency::Usd => rate.and_then(|rate| amount.checked_mul(rate)),
            Currency::Krw => None,
        };
        Some(match won {
            Some(won) => format!("{text} · {}", format::sum(Currency::Krw, won.round())),
            None => text,
        })
    };
    let row = |ui: &mut Ui, label: &str, amount: fn(&RuleTicket) -> Option<Decimal>| {
        let ticket = proposal.ticket.as_ref();
        match ticket.map(|ticket| text(ticket, amount(ticket))) {
            Some(Some(text)) => page::fact(ui, label, &text, theme::TEXT),
            Some(None) => page::fact(ui, label, "알 수 없음", theme::QUIET),
            None => page::fact(ui, label, "확인하는 중", theme::QUIET),
        };
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if let Trigger::Bracket { .. } = proposal.draft.trigger {
            row(ui, "손절 예상 금액 (수수료·세금 제외)", |t| {
                t.amount
            });
            row(ui, "익절 예상 금액 (수수료·세금 제외)", |t| {
                t.profit_amount
            });
        } else {
            row(ui, "예상 금액 (수수료·세금 제외)", |t| t.amount);
        }
    });
}

/// What speaks against the rule and what to know about it, and the slide that starts it if it
/// can start. Returns whether it was pulled.
fn start(ui: &mut Ui, cx: &mut Cx, proposal: &mut Proposal, text: &str) -> bool {
    let is_late = proposal.ask(ui, cx);
    let blocks = proposal.ticket.iter().flat_map(|t| &t.blocks);
    for text in blocks {
        note(ui, text, Note::Block);
    }
    let warnings = proposal.ticket.iter().flat_map(|t| &t.warnings);
    for text in warnings {
        note(ui, text, Note::Warning);
    }
    if is_late {
        let text = "규칙을 확인하지 못했습니다. 확인한 뒤에 시작할 수 있습니다.";
        note(ui, text, Note::Problem);
        let button = Button::new("다시 확인하기").icon(Icon::Refresh).large();
        if button.width(ui.available_width()).show(ui).clicked() {
            proposal.asked_at = None;
        }
        return false;
    }
    if proposal
        .ticket
        .as_ref()
        .is_some_and(|t| !t.blocks.is_empty())
    {
        return false;
    }
    // A pull belongs to the rule that it was begun for.
    let slide = ui.push_id(format!("{:?}", proposal.draft), |ui| {
        let is_checked = proposal.ticket.is_some();
        slide_to_confirm(ui, text, ui.available_width(), is_checked)
    });
    slide.inner
}

/// A line of an explanation.
pub(super) fn point(ui: &mut Ui, icon: Icon, text: &str) {
    let width = ui.available_width();
    let galley = text::wrapped(ui, text, theme::regular(14.0), width - 30.0, 6);
    let size = vec2(width, galley.size().y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    let at = pos2(rect.left() + 9.0, rect.top() + 9.0);
    paint_icon(ui.painter(), at, 16.0, icon, theme::MUTED);
    let at = pos2(rect.left() + 30.0, rect.top());
    ui.painter().galley(at, galley, theme::TEXT);
}

/// A sentence that stands out.
pub(super) fn well(ui: &mut Ui, text: &str, size: f32) -> Rect {
    let width = ui.available_width();
    let galley = text::wrapped(ui, text, theme::semibold(size), width - 32.0, 6);
    let size = vec2(width, galley.size().y + 26.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    let round = CornerRadius::from(14.0);
    ui.painter().rect_filled(rect, round, theme::WELL);
    let at = rect.min + vec2(16.0, 13.0);
    ui.painter().galley(at, galley, theme::TEXT);
    rect
}

/// Which stock the rule is about. Only those that the user has to do with are offered, as
/// any other one can be chosen on the page below.
fn stock(ui: &mut Ui, store: &Store, editor: &mut Editor) {
    let size = vec2(ui.available_width(), 42.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let name = store.name(&editor.symbol);
    response.widget_info(|| {
        let text = format!("규칙의 종목: {name}");
        WidgetInfo::labeled(WidgetType::Button, true, text)
    });
    let touch = Touch::of(ui, &response);
    let round = CornerRadius::from(theme::RADIUS + 1.0);
    ui.painter().rect_filled(rect, round, touch.fill());
    let inner = rect.shrink2(vec2(14.0, 0.0));
    let left = Align2::LEFT_CENTER;
    let at = inner.left_center();
    let galley = text::elided(ui, name, theme::semibold(15.0), inner.width() * 0.5);
    let end = text::put(ui.painter(), at, left, galley, theme::TEXT);
    let at = pos2(end.right() + 8.0, rect.center().y);
    let font = theme::regular(13.0);
    text::paint(ui, at, left, editor.symbol.as_str(), font, theme::MUTED);
    let at = pos2(inner.right() - 4.0, rect.center().y);
    paint_icon(ui.painter(), at, 11.0, Icon::Choose, theme::MUTED);
    if let Some(quote) = store.quotes.get(&editor.symbol) {
        let price = format::money(editor.currency(), quote.price);
        let text = format!("지금 {price}");
        let at = pos2(inner.right() - 20.0, rect.center().y);
        let font = theme::semibold(14.0);
        text::paint_number(ui, at, Align2::RIGHT_CENTER, &text, font, theme::TEXT);
    }
    focus_ring(ui, &response, rect, theme::RADIUS);
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let held = store.portfolio_of(store.mode);
    let held = held.into_iter().flat_map(|p| &p.holdings);
    let mut all: Vec<(&Symbol, &str)> = held.map(|h| (&h.symbol, "보유")).collect();
    for symbol in &store.watched {
        if all.iter().all(|(known, _)| *known != symbol) {
            all.push((symbol, "관심"));
        }
    }
    all.sort_by_key(|(symbol, _)| symbol.country() == Country::Kr);
    menus::menu(&response, RectAlign::BOTTOM_START, |ui| {
        for (symbol, note) in all {
            let is_chosen = *symbol == editor.symbol;
            if menus::choice(ui, store.name(symbol), note, is_chosen).clicked() && !is_chosen {
                let template = editor.template;
                let text = std::mem::take(&mut editor.wish.text);
                *editor = Editor::new(store, symbol);
                editor.choose(template);
                editor.wish.text = text;
            }
        }
    });
}

/// The width of the list of templates.
const TEMPLATES: f32 = 268.0;

/// Those that follow the price, and below them those that are checked once a day.
fn templates(ui: &mut Ui, rect: Rect, editor: &mut Editor) {
    const SPACE: f32 = 6.0;
    const BETWEEN: f32 = 14.0;
    let count = (BY_PRICE.len() + DAILY.len()) as f32;
    let height = (rect.height() - (count - 2.0) * SPACE - BETWEEN) / count;
    let mut top = rect.top();
    for list in [&BY_PRICE[..], &DAILY[..]] {
        for template in list {
            let size = vec2(rect.width(), height.max(1.0));
            let place = Rect::from_min_size(pos2(rect.left(), top), size);
            if card(ui, place, *template, editor.template == *template) {
                editor.choose(*template);
            }
            top += height + SPACE;
        }
        top += BETWEEN - SPACE;
    }
}

fn card(ui: &mut Ui, rect: Rect, template: Template, is_chosen: bool) -> bool {
    let id = ui.id().with(("template", template));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| {
        let name = format!("{}: {}", template.title(), template.about());
        WidgetInfo::selected(WidgetType::RadioButton, true, is_chosen, name)
    });
    let touch = Touch::of(ui, &response);
    let on = motion::on(ui.ctx(), id.with("on"), is_chosen, Spring::QUICK);
    let round = CornerRadius::from(14.0);
    let painter = ui.painter();
    // The chosen one is pressed in and stays there.
    let on = on.clamp(0.0, 1.0);
    let fill = touch.fill().lerp_to_gamma(theme::WELL, on);
    painter.rect_filled(rect, round, fill);
    let at = rect.left_center() + vec2(14.0, 0.0);
    let sketch = Align2::LEFT_CENTER.anchor_size(at, vec2(46.0, 27.0));
    let color = theme::QUIET.lerp_to_gamma(theme::TEXT, on);
    self::sketch(ui, sketch, template, color);
    let at = pos2(rect.right() - 20.0, rect.center().y);
    let color = theme::TEXT.gamma_multiply(on);
    paint_icon(ui.painter(), at, 14.0, Icon::Check, color);
    let left = sketch.right() + 14.0;
    let room = at.x - 14.0 - left;
    let at = pos2(left, rect.center().y - 9.0);
    let font = theme::semibold(13.5);
    text::paint_elided(ui, at, room, template.title(), font, theme::TEXT);
    let at = pos2(left, rect.center().y + 9.5);
    let font = theme::regular(12.5);
    text::paint_elided(ui, at, room, template.about(), font, theme::MUTED);
    focus_ring(ui, &response, rect, 14.0);
    let is_clicked = response.clicked();
    response.on_hover_cursor(CursorIcon::PointingHand);
    is_clicked
}

/// A small drawing of what the rule waits for. Shares of the place, from the lower left.
fn sketch(ui: &Ui, rect: Rect, template: Template, color: Color32) {
    let painter = ui.painter();
    let at = |[x, y]: [f32; 2]| {
        pos2(
            rect.left() + x * rect.width(),
            rect.bottom() - y * rect.height(),
        )
    };
    let curve = |points: &[[f32; 2]], strength: f32| {
        let points: Vec<Pos2> = points.iter().map(|p| at(*p)).collect();
        painter.add(Shape::line(
            points,
            Stroke::new(1.75, color.gamma_multiply(strength)),
        ));
    };
    let level = |y: f32| {
        let ends = [at([0.0, y]), at([1.0, y])];
        let line = Stroke::new(1.0, theme::MUTED.gamma_multiply(0.8));
        painter.extend(Shape::dashed_line(&ends, line, 3.0, 3.0));
    };
    let dot = |place: [f32; 2]| {
        painter.circle_filled(at(place), 3.2, color);
    };
    match template {
        Fall => {
            level(0.25);
            curve(
                &[
                    [0.0, 0.85],
                    [0.2, 0.95],
                    [0.42, 0.55],
                    [0.58, 0.68],
                    [0.85, 0.25],
                ],
                1.0,
            );
            dot([0.85, 0.25]);
        }
        Rise => {
            level(0.78);
            curve(
                &[
                    [0.0, 0.15],
                    [0.2, 0.05],
                    [0.42, 0.45],
                    [0.58, 0.32],
                    [0.85, 0.78],
                ],
                1.0,
            );
            dot([0.85, 0.78]);
        }
        Bracket => {
            level(0.95);
            level(0.05);
            curve(
                &[
                    [0.0, 0.45],
                    [0.18, 0.62],
                    [0.36, 0.36],
                    [0.56, 0.66],
                    [0.8, 0.95],
                ],
                1.0,
            );
            curve(&[[0.56, 0.66], [0.66, 0.36], [0.84, 0.05]], 0.5);
            dot([0.8, 0.95]);
            dot([0.84, 0.05]);
        }
        Golden => {
            curve(&[[0.0, 0.62], [0.5, 0.48], [1.0, 0.52]], 0.5);
            curve(&[[0.0, 0.2], [0.3, 0.14], [0.58, 0.49], [1.0, 0.98]], 1.0);
            dot([0.58, 0.49]);
        }
        Dead => {
            curve(&[[0.0, 0.38], [0.5, 0.52], [1.0, 0.48]], 0.5);
            curve(&[[0.0, 0.8], [0.3, 0.86], [0.58, 0.51], [1.0, 0.02]], 1.0);
            dot([0.58, 0.51]);
        }
        RsiLow => {
            level(0.3);
            curve(
                &[
                    [0.0, 0.6],
                    [0.2, 0.86],
                    [0.45, 0.45],
                    [0.7, 0.12],
                    [1.0, 0.42],
                ],
                1.0,
            );
            dot([0.57, 0.3]);
        }
        RsiHigh => {
            level(0.7);
            curve(
                &[
                    [0.0, 0.4],
                    [0.2, 0.14],
                    [0.45, 0.55],
                    [0.7, 0.88],
                    [1.0, 0.58],
                ],
                1.0,
            );
            dot([0.57, 0.7]);
        }
    }
}

const LABEL: f32 = 22.0;
const FIELD: f32 = 38.0;

/// Fields next to each other with their names above. `widths` are shares of the room.
fn labeled(ui: &mut Ui, names: &[&str], widths: &[f32], mut add: impl FnMut(&mut Ui, usize, Rect)) {
    const SPACE: f32 = 12.0;
    let size = vec2(ui.available_width(), LABEL + FIELD);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let whole: f32 = widths.iter().sum();
    let room = rect.width() - (widths.len() - 1) as f32 * SPACE;
    let mut left = rect.left();
    for (i, (name, width)) in names.iter().zip(widths).enumerate() {
        let width = room * width / whole;
        let at = pos2(left + 2.0, rect.top() + 8.0);
        let font = theme::regular(12.5);
        text::paint_elided(ui, at, width, name, font, theme::MUTED);
        let place = Rect::from_min_size(pos2(left, rect.top() + LABEL), vec2(width, FIELD));
        add(ui, i, place);
        left += width + SPACE;
    }
}

fn put_segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    rect: Rect,
    value: &mut T,
    choices: &[Choice<T>],
) {
    let salt = ("segments", rect.left() as i32, rect.top() as i32);
    inside(ui, salt, rect, Layout::default(), |ui| {
        segmented(ui, value, choices, FIELD, Some(rect.width()));
    });
}

/// How far a price is from the present one.
fn distance(store: &Store, editor: &Editor, text: &str) -> String {
    let now = store.quotes.get(&editor.symbol).map(|q| q.price);
    let rate = format::parse(text)
        .filter(|v| !v.is_zero())
        .zip(now)
        .and_then(|(price, now)| (price - now).checked_div(now));
    match rate {
        Some(rate) if !rate.round_dp(4).is_zero() => {
            format!(" (지금보다 {})", format::signed_percent(rate))
        }
        Some(_) => " (지금과 같음)".into(),
        None => String::new(),
    }
}

fn money_field<'a>(name: &'a str, currency: Currency, width: f32) -> Field<'a> {
    Field {
        is_number: true,
        unit: match currency {
            Currency::Krw => "원",
            Currency::Usd => "$",
        },
        ..Field::new(name, width)
    }
}

fn values(ui: &mut Ui, store: &Store, editor: &mut Editor, today: NaiveDate) {
    let currency = editor.currency();
    let id = Id::new("rule form");
    match editor.template {
        Fall | Rise => {
            let name = format!("기준 가격{}", distance(store, editor, &editor.price));
            labeled(
                ui,
                &[&name, "언제 확인하나"],
                &[1.0, 1.0],
                |ui, i, rect| match i {
                    0 => {
                        let field = money_field("기준 가격", currency, rect.width());
                        field.put(ui, id.with("price"), rect, &mut editor.price);
                    }
                    _ => still(ui, rect, "장이 열려 있는 동안 계속"),
                },
            );
        }
        Bracket => {
            let stop = format!("손절 가격{}", distance(store, editor, &editor.stop));
            let take = format!("익절 가격{}", distance(store, editor, &editor.take));
            labeled(ui, &[&stop, &take], &[1.0, 1.0], |ui, i, rect| match i {
                0 => {
                    let field = money_field("손절 가격", currency, rect.width());
                    field.put(ui, id.with("stop"), rect, &mut editor.stop);
                }
                _ => {
                    let field = money_field("익절 가격", currency, rect.width());
                    field.put(ui, id.with("take"), rect, &mut editor.take);
                }
            });
        }
        Golden | Dead => averages(ui, editor),
        RsiLow | RsiHigh => {
            let names = ["RSI 기준값 (0~100)", "RSI 기간", "언제 확인하나"];
            labeled(ui, &names, &[0.8, 1.2, 1.2], |ui, i, rect| match i {
                0 => {
                    let field = Field {
                        is_number: true,
                        ..Field::new("RSI 기준값", rect.width())
                    };
                    field.put(ui, id.with("rsi"), rect, &mut editor.rsi);
                }
                1 => {
                    let mut choices = vec![
                        Choice::new(9, "9일"),
                        Choice::new(14, "14일"),
                        Choice::new(21, "21일"),
                    ];
                    let other = format!("{}일", editor.period);
                    if choices.iter().all(|c| c.value != editor.period) {
                        choices.push(Choice::new(editor.period, &other));
                    }
                    put_segmented(ui, rect, &mut editor.period, &choices);
                }
                _ => still(ui, rect, "하루 한 번, 장 마감 전"),
            });
        }
    }
    match editor.template {
        Bracket => sales(ui, editor, currency, !editor.is_limit_only(store)),
        _ => order(ui, editor, currency),
    }
    ending(ui, editor, today);
}

fn averages(ui: &mut Ui, editor: &mut Editor) {
    let names = ["짧은 평균선과 긴 평균선", "언제 확인하나"];
    labeled(ui, &names, &[1.7, 1.0], |ui, i, rect| match i {
        0 => {
            let mut choices = vec![
                Choice::new((5, 20), "5일·20일"),
                Choice::new((20, 60), "20일·60일"),
                Choice::new((60, 120), "60일·120일"),
            ];
            let (short, long) = editor.averages;
            let other = format!("{short}일·{long}일");
            if choices.iter().all(|c| c.value != editor.averages) {
                choices.push(Choice::new(editor.averages, &other));
            }
            put_segmented(ui, rect, &mut editor.averages, &choices);
        }
        _ => still(ui, rect, "하루 한 번, 장 마감 전"),
    });
}

/// What can't be chosen, at the place where a field would be.
fn still(ui: &Ui, rect: Rect, text: &str) {
    let round = CornerRadius::from(theme::RADIUS);
    ui.painter()
        .rect_filled(rect, round, theme::SUNK.gamma_multiply(0.5));
    let at = rect.left_center() + vec2(12.0, 0.0);
    let font = theme::regular(13.5);
    text::paint_elided(ui, at, rect.width() - 20.0, text, font, theme::MUTED);
}

fn order(ui: &mut Ui, editor: &mut Editor, currency: Currency) {
    let id = Id::new("rule form");
    let names = ["무엇을 하나", "수량", "주문 방식", "주문 가격"];
    labeled(ui, &names, &[1.0, 0.8, 1.1, 1.0], |ui, i, rect| match i {
        0 if editor.template == Bracket => still(ui, rect, "매도"),
        0 => {
            let sides = [
                Choice::new(Side::Buy, "매수").fill(theme::UP_FILL),
                Choice::new(Side::Sell, "매도").fill(theme::DOWN_FILL),
            ];
            put_segmented(ui, rect, &mut editor.side, &sides);
        }
        1 => shares(ui, rect, editor),
        2 => kind(ui, rect, editor),
        _ if editor.is_market => still(ui, rect, "그때의 가격"),
        _ => {
            let field = money_field("규칙 주문 가격", currency, rect.width());
            field.put(ui, id.with("limit"), rect, &mut editor.limit);
        }
    });
}

fn shares(ui: &mut Ui, rect: Rect, editor: &mut Editor) {
    let field = Field {
        is_number: true,
        unit: "주",
        ..Field::new("규칙 수량", rect.width())
    };
    let id = Id::new("rule form").with("shares");
    field.put(ui, id, rect, &mut editor.shares);
}

fn kind(ui: &mut Ui, rect: Rect, editor: &mut Editor) {
    let kinds = [Choice::new(true, "시장가"), Choice::new(false, "지정가")];
    put_segmented(ui, rect, &mut editor.is_market, &kinds);
}

/// The two orders of a bracket, each with a price of its own. That both sell is in its name.
fn sales(ui: &mut Ui, editor: &mut Editor, currency: Currency, can_be_market: bool) {
    let id = Id::new("rule form");
    let names = ["수량", "주문 방식", "손절 주문 가격", "익절 주문 가격"];
    labeled(ui, &names, &[0.8, 1.1, 1.0, 1.0], |ui, i, rect| match i {
        0 => shares(ui, rect, editor),
        1 if !can_be_market => still(ui, rect, "지정가"),
        1 => kind(ui, rect, editor),
        _ if can_be_market && editor.is_market => still(ui, rect, "그때의 가격"),
        i => {
            // Empty it is the price that is waited for.
            let (name, hint, text) = match i {
                2 => ("손절 주문 가격", &editor.stop, &mut editor.loss),
                _ => ("익절 주문 가격", &editor.take, &mut editor.profit),
            };
            let field = Field {
                hint,
                ..money_field(name, currency, rect.width())
            };
            field.put(ui, id.with(name), rect, text);
        }
    });
}

fn ending(ui: &mut Ui, editor: &mut Editor, today: NaiveDate) {
    let until = editor.until.day(today);
    let term = format!("기간 ({}까지)", format::short_day(until));
    labeled(
        ui,
        &[&term, "이름 (비워 두면 자동)"],
        &[1.9, 1.0],
        |ui, i, rect| {
            if i == 1 {
                let field = Field::new("규칙 이름", rect.width());
                field.put(ui, Id::new("rule name"), rect, &mut editor.name);
                return;
            }
            let mut choices: Vec<Choice<Until>> =
                [(1, "1개월"), (3, "3개월"), (6, "6개월"), (12, "1년")]
                    .map(|(count, text)| Choice::new(Until::Months(count), text))
                    .into();
            let text;
            if let Until::Day(day) = editor.until {
                // The whole date is in the label above.
                text = format!("{}.{}까지", day.month(), day.day());
                choices.push(Choice::new(editor.until, &text));
            }
            put_segmented(ui, rect, &mut editor.until, &choices);
        },
    );
}

fn preview(ui: &mut Ui, store: &Store, editor: &Editor, draft: Result<&RuleDraft, &'static str>) {
    match draft {
        Ok(draft) => {
            well(ui, &sentence(draft, store.name(&editor.symbol)), 14.5);
        }
        Err(missing) => note(ui, missing, Note::Hint),
    }
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;
    use vs_core::sample::{self, SampleService};
    use vs_core::{OrderPrice, Service};

    use super::*;

    fn store() -> Store {
        let mut store = Store::default();
        for event in SampleService::new().poll() {
            store.apply(event);
        }
        store
    }

    #[test]
    fn every_template_makes_a_rule() {
        let store = store();
        let today = sample::now().date_naive();
        let mut editor = Editor::new(&store, &Symbol::new("NVDA"));
        for template in BY_PRICE.into_iter().chain(DAILY) {
            editor.choose(template);
            let draft = editor.draft(&store, today).unwrap();
            assert_eq!(Template::of(draft.trigger), template);
            assert!(sentence(&draft, "엔비디아").contains("합니다."));
            assert!(draft.until > today);
        }
    }

    #[test]
    fn a_rule_reads_like_a_sentence() {
        let draft = RuleDraft {
            name: String::new(),
            symbol: Symbol::new("NVDA"),
            trigger: Trigger::PriceAtMost(dec!(150)),
            side: Side::Buy,
            quantity: dec!(10),
            price: OrderPrice::Market,
            profit_limit: None,
            until: sample::now().date_naive(),
        };
        assert_eq!(
            sentence(&draft, "엔비디아"),
            "엔비디아 현재가가 $150.00 이하가 되면 10주를 시장가로 매수합니다."
        );
        let bracket = RuleDraft {
            trigger: Trigger::Bracket {
                stop_loss: dec!(150),
                take_profit: dec!(200),
            },
            side: Side::Sell,
            price: OrderPrice::Limit(dec!(149)),
            profit_limit: Some(dec!(199.5)),
            ..draft
        };
        assert_eq!(
            sentence(&bracket, "엔비디아"),
            "엔비디아 현재가가 $150.00 이하로 내려가거나 $200.00 이상으로 오르면 10주를 손절은 \
             $149.00, 익절은 $199.50에 지정가로 매도합니다."
        );
    }

    #[test]
    fn a_stop_above_the_target_is_refused() {
        let store = store();
        let mut editor = Editor::new(&store, &Symbol::new("AAPL"));
        editor.choose(Bracket);
        editor.stop = "300".into();
        assert!(editor.draft(&store, sample::now().date_naive()).is_err());
    }

    #[test]
    fn a_draft_from_elsewhere_fills_the_form() {
        let store = store();
        let today = sample::now().date_naive();
        let mut editor = Editor::new(&store, &Symbol::new("AAPL"));
        let draft = RuleDraft {
            name: "하락 시 매수".into(),
            symbol: Symbol::new("AAPL"),
            trigger: Trigger::RsiAtMost {
                period: 10,
                value: dec!(25),
            },
            side: Side::Buy,
            quantity: dec!(3),
            price: OrderPrice::Limit(dec!(200)),
            profit_limit: None,
            until: today + vs_core::chrono::Duration::days(45),
        };
        editor.fill(&draft);
        assert_eq!(editor.draft(&store, today), Ok(draft.clone()));
        let bracket = RuleDraft {
            trigger: Trigger::Bracket {
                stop_loss: dec!(210),
                take_profit: dec!(260),
            },
            side: Side::Sell,
            price: OrderPrice::Limit(dec!(209)),
            profit_limit: Some(dec!(259)),
            ..draft
        };
        editor.fill(&bracket);
        assert_eq!(editor.draft(&store, today), Ok(bracket));
    }

    #[test]
    fn no_order_of_a_bracket_waits_above_the_price_that_starts_it() {
        let store = store();
        let today = sample::now().date_naive();
        let mut editor = Editor::new(&store, &Symbol::new("AAPL"));
        editor.choose(Bracket);
        editor.is_market = false;
        (editor.stop, editor.take) = ("210".into(), "260".into());
        for (loss, profit, is_right) in [
            ("", "", true),
            ("209", "259", true),
            ("211", "", false),
            ("", "261", false),
            ("0", "", false),
        ] {
            (editor.loss, editor.profit) = (loss.into(), profit.into());
            assert_eq!(
                editor.draft(&store, today).is_ok(),
                is_right,
                "{loss} {profit}"
            );
        }
    }
}
