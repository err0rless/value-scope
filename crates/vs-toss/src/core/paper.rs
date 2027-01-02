//! Rules on paper. They are watched here, so they only work as long as the app runs.

use std::time::Instant;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use vs_core::{
    Country, Interval, OrderDraft, OrderPrice, OrderSize, Rule, RuleDraft, RuleState, Symbol, Time,
    TradeMode, tr, trf,
};

use super::Core;
use super::market::read_candles;
use super::rules::{NOT_MADE, note, title};
use crate::auto::{action, is_over, met, met_daily, needed, order_price};
use crate::hours::trading_date;
use crate::paper::Ledger;
use crate::wire;

pub fn pause_all(ledger: &mut Ledger, now: Time, why: &str) {
    let rules = ledger.rules.iter_mut();
    for rule in rules.filter(|r| r.state == RuleState::Watching) {
        rule.state = RuleState::Paused;
        note(rule, now, why);
    }
}

impl Core {
    pub(super) fn start_on_paper(&mut self, draft: RuleDraft, old: Option<String>) {
        let held = self.ledger().held(&draft.symbol);
        if let Some(why) = self.bad_start(&draft, Some(held), false) {
            return self.problem(&NOT_MADE, &why);
        }
        let now = self.now();
        let (ledger, _, stale) = self.paper_parts();
        let text = format!("{}: {}", title(&draft), action(&draft));
        match old {
            Some(id) => {
                let rule = ledger.rules.iter_mut().find(|r| r.id == id);
                // Started by another request or deleted meanwhile.
                let Some(rule) = rule.filter(|r| r.state != RuleState::Watching) else {
                    return;
                };
                rule.state = RuleState::Watching;
                note(rule, now, tr!("다시 시작했습니다."));
            }
            None => {
                let mut rule = Rule {
                    id: ledger.next_id('r'),
                    mode: TradeMode::Paper,
                    draft,
                    state: RuleState::Watching,
                    is_registered: false,
                    created: now,
                    history: Vec::new(),
                };
                note(&mut rule, now, tr!("시작했습니다."));
                ledger.rules.insert(0, rule);
            }
        }
        stale.rules = true;
        stale.ledger = true;
        let text = trf!("{text}. 이 규칙은 앱이 켜져 있는 동안에만 작동합니다.");
        self.done(tr!("모의 규칙 시작"), &text);
    }

    /// Whether an order of a rule would be taken at this moment.
    fn may_run(&self, draft: &RuleDraft, at: Time) -> bool {
        if self.is_sample {
            return true;
        }
        let country = draft.symbol.country();
        let Some(calendar) = self.market.calendar(country, at) else {
            return false;
        };
        match (country, draft.price) {
            (Country::Us, OrderPrice::Limit(_)) => calendar.part(at).is_some(),
            _ => calendar.is_regular(at),
        }
    }

    /// Rules about the price that the last trade of a stock has met.
    pub(super) fn run_price_rules(&mut self, symbol: &Symbol) {
        let Some(quote) = self.market.quotes.get(symbol) else {
            return;
        };
        let (price, at) = (quote.price, quote.at);
        let currency = symbol.country().currency();
        let rules = self.ledger().rules.iter();
        let rules = rules.filter(|r| r.state == RuleState::Watching && r.draft.symbol == *symbol);
        let due = rules.filter_map(|r| {
            let why = met(r.draft.trigger, price, currency)?;
            // A trade of the last session says nothing about this one.
            let may_run = at.is_some_and(|at| self.may_run(&r.draft, at));
            (may_run && self.may_run(&r.draft, self.now())).then(|| (r.id.clone(), why))
        });
        for (id, why) in due.collect::<Vec<_>>() {
            self.fire(&id, &why);
        }
    }

    /// Daily rules, once in the last part of a regular session, as the broker does it.
    pub(super) fn run_daily_rules(&mut self, now: Time) {
        let pause = self.setup.pace.second * 60;
        let ledger = self.ledger();
        let daily = ledger.rules.iter();
        let daily = daily.filter(|r| r.state == RuleState::Watching && r.draft.trigger.is_daily());
        let due = daily.filter_map(|r| {
            let country = r.draft.symbol.country();
            let day = match self.is_sample {
                true => now.date_naive(),
                false => self.market.calendar(country, now)?.daily_rules(now)?,
            };
            let is_new = ledger.looked.get(&r.id) != Some(&day);
            let tried = self.registry.tried.get(&r.id);
            let is_time = tried.is_none_or(|at| at.elapsed() > pause);
            (is_new && is_time).then(|| (r.id.clone(), r.draft.clone(), day))
        });
        for (id, draft, day) in due.collect::<Vec<_>>() {
            self.registry.tried.insert(id.clone(), Instant::now());
            if self.is_sample {
                let closes = self.market.closes_before(&draft.symbol, day);
                self.judge_daily(&id, day, closes);
                continue;
            }
            let (symbol, count) = (draft.symbol, needed(draft.trigger) + 1);
            self.work(
                move |client| read_candles(client, &symbol, Interval::Day, count),
                move |core, candles| {
                    let Ok(candles) = candles else { return };
                    let before = candles.iter().filter(|c| c.at.date_naive() < day);
                    core.judge_daily(&id, day, before.map(|c| c.close).collect());
                },
            );
        }
    }

    /// `closes` are those before this day. The price of now stands for the one of today.
    fn judge_daily(&mut self, id: &str, day: NaiveDate, mut closes: Vec<Decimal>) {
        let now = self.now();
        let rules = self.ledger().rules.iter();
        let rule = rules.filter(|r| r.state == RuleState::Watching);
        let Some(draft) = rule
            .into_iter()
            .find(|r| r.id == id)
            .map(|r| r.draft.clone())
        else {
            return;
        };
        let country = draft.symbol.country();
        let quote = self.market.quotes.get(&draft.symbol);
        let today = quote
            .filter(|q| self.is_sample || q.at.is_some_and(|at| trading_date(country, at) == day));
        // It is tried again in a while, as long as the session goes on.
        let Some(today) = today.map(|q| q.price) else {
            return;
        };
        closes.push(today);
        let seen = met_daily(draft.trigger, &closes);
        let (ledger, _, stale) = self.paper_parts();
        ledger.looked.insert(id.into(), day);
        stale.ledger = true;
        match seen {
            Some((true, why)) => self.fire(id, &why),
            other => {
                let text = other.map_or_else(
                    || tr!("지표를 계산할 일봉이 부족합니다.").into(),
                    |(_, text)| trf!("조건 미충족: {text}"),
                );
                let rules = ledger.rules.iter_mut();
                for rule in rules.filter(|r| r.id == id) {
                    note(rule, now, text.clone());
                }
                stale.rules = true;
            }
        }
    }

    /// Orders on paper what a rule says, and ends it.
    fn fire(&mut self, id: &str, why: &str) {
        let now = self.now();
        let (ledger, market, stale) = self.paper_parts();
        let rule = ledger.rules.iter().find(|r| r.id == id);
        let Some(draft) = rule.map(|r| r.draft.clone()) else {
            return;
        };
        let Some(offer) = market.offer(&draft.symbol) else {
            return;
        };
        let mut quantity = draft.quantity;
        if draft.trigger.is_daily() {
            // Strategies of the broker order what is possible if not all of it is.
            quantity = quantity.min(ledger.possible(&draft, &offer)).floor();
        }
        let (mut trouble, mut fill) = (None, None);
        if quantity <= Decimal::ZERO {
            trouble = Some(tr!("주문할 수 있는 돈이나 수량이 없습니다.").to_owned());
        } else if draft.trigger.is_daily() && ledger.has_open(&draft.symbol, draft.side.other()) {
            // The broker refuses that to strategies, but not to conditional orders.
            trouble = Some(tr!("반대 방향의 미체결 주문이 있습니다.").to_owned());
        } else {
            let order = OrderDraft {
                symbol: draft.symbol.clone(),
                side: draft.side,
                price: order_price(&draft, offer.price),
                size: OrderSize::Shares(quantity),
            };
            let (name, rule) = (market.name(&draft.symbol), draft.name.trim());
            let (order, filled) = ledger.place(&order, &name, Some(rule), now, &offer);
            trouble = trouble.or(ledger.refusal(&order));
            fill = filled;
        }
        let order = trf!(
            "모의 {} {}",
            wire::side_word(draft.side),
            wire::shares(quantity)
        );
        let text = match &trouble {
            Some(trouble) => trf!("{why}. 주문하지 못했습니다: {trouble}"),
            None if fill.is_some() => trf!("{why}. {order} 체결"),
            None => trf!("{why}. {order} 접수"),
        };
        for rule in ledger.rules.iter_mut().filter(|r| r.id == id) {
            rule.state = match trouble {
                Some(_) => RuleState::Failed,
                None => RuleState::Done,
            };
            note(rule, now, text.clone());
        }
        stale.rules = true;
        stale.orders = true;
        stale.paper = true;
        stale.ledger = true;
        let text = format!("{}: {text}", title(&draft));
        match trouble {
            Some(_) => self.problem(tr!("모의 규칙 실행 실패"), &text),
            None => self.done(tr!("모의 규칙 실행"), &text),
        }
    }

    /// Rules on paper whose last day has passed.
    pub(super) fn end_rules(&mut self, now: Time) {
        let (ledger, _, stale) = self.paper_parts();
        for rule in &mut ledger.rules {
            let is_waiting = matches!(rule.state, RuleState::Watching | RuleState::Paused);
            let today = trading_date(rule.draft.symbol.country(), now);
            if is_waiting && is_over(&rule.draft, today) {
                rule.state = RuleState::Expired;
                note(rule, now, tr!("기한이 지났습니다."));
                stale.rules = true;
                stale.ledger = true;
            }
        }
    }
}
