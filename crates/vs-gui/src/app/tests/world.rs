//! Engines for the tests: with samples, with nothing at all, with the strangest data, and
//! with a real account that isn't one.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use vs_core::chrono::{Datelike, Days, Duration, NaiveDate};
use vs_core::rust_decimal::dec;
use vs_core::sample::{self, SampleService};
use vs_core::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum World {
    Sample,
    /// Nothing has answered yet.
    Empty,
    /// Long names, huge and tiny numbers, losses, gaps and endless lists.
    Extreme,
    /// Connected to an account, which is made up as well.
    Live,
    /// The sources can't be reached.
    Broken,
}

/// The test keeps one handle, the app has the other.
#[derive(Clone)]
pub struct Engine(Rc<State>);

struct State {
    world: World,
    sample: SampleService,
    pushed: RefCell<Vec<Event>>,
    sent: RefCell<Vec<Command>>,
    tickets: RefCell<u64>,
    change: Cell<Option<fn(&mut Ticket)>>,
    is_live: Cell<bool>,
    /// What is asked isn't answered yet.
    is_thinking: Cell<bool>,
    /// What stocks pay isn't told yet.
    is_stalled: Cell<bool>,
    /// Those of [`World::Live`].
    rules: RefCell<Vec<Rule>>,
}

impl Engine {
    pub fn new(world: World) -> Self {
        let engine = Self(Rc::new(State {
            world,
            sample: SampleService::new(),
            pushed: RefCell::default(),
            sent: RefCell::default(),
            tickets: RefCell::new(1000),
            change: Cell::default(),
            is_live: Cell::new(world == World::Live),
            is_thinking: Cell::default(),
            is_stalled: Cell::default(),
            rules: RefCell::new(rules()),
        }));
        match world {
            World::Empty => drop(engine.0.sample.poll()),
            World::Sample => engine.push(Event::Hours(hours())),
            World::Live => live().into_iter().for_each(|e| engine.push(e)),
            World::Extreme => extreme().into_iter().for_each(|e| engine.push(e)),
            World::Broken => {
                drop(engine.0.sample.poll());
                broken().into_iter().for_each(|e| engine.push(e));
            }
        }
        engine
    }

    pub fn push(&self, event: Event) {
        self.0.pushed.borrow_mut().push(event);
    }

    pub fn sent(&self) -> Vec<Command> {
        self.0.sent.borrow().clone()
    }

    pub fn forget(&self) {
        self.0.sent.borrow_mut().clear();
    }

    /// From now on questions to the assistant and about orders and rules stay without an
    /// answer, and so does a new order of what is watched.
    pub fn think(&self) {
        self.0.is_thinking.set(true);
    }

    /// From now on nobody tells what stocks pay, as if all of it were on its way.
    pub fn stall(&self) {
        self.0.is_stalled.set(true);
    }

    /// From now on tickets come like that, for example with a block.
    pub fn change_tickets(&self, change: fn(&mut Ticket)) {
        self.0.change.set(Some(change));
    }

    fn change_rules(&self, change: impl FnOnce(&mut Vec<Rule>)) {
        let mut rules = self.0.rules.borrow_mut();
        change(&mut rules);
        self.push(Event::Rules(rules.clone()));
    }

    /// A ticket for real money. Nothing here can spend any.
    pub fn live_ticket(&self, draft: &OrderDraft) -> Ticket {
        let mut id = self.0.tickets.borrow_mut();
        *id += 1;
        let stock = sample::stock(&draft.symbol).unwrap();
        let price = match draft.price {
            OrderPrice::Limit(price) => price,
            OrderPrice::Market => sample::quote(&draft.symbol).unwrap().price,
        };
        let amount = match draft.size {
            OrderSize::Shares(shares) => shares * price,
            OrderSize::Amount(amount) => amount,
        };
        Ticket {
            id: *id,
            mode: TradeMode::Live,
            draft: draft.clone(),
            name: stock.name,
            currency: stock.currency,
            amount,
            fee: Some((amount * dec!(0.001)).round_dp(2)),
            available: Some(dec!(1_840.55)),
            warnings: vec![
                tr!(
                    "지금은 프리마켓이라 체결 가격이 크게 움직일 수 있습니다.",
                    "The pre-market is open, so prices may move a lot."
                )
                .into(),
            ],
            blocks: Vec::new(),
            expires: sample::now() + Duration::seconds(30),
        }
    }
}

impl Engine {
    /// The same for a rule.
    pub fn live_rule_ticket(&self, draft: &RuleDraft) -> RuleTicket {
        let now = sample::quote(&draft.symbol).map(|q| q.price);
        let (amount, profit_amount) = draft.amounts(now);
        RuleTicket {
            mode: TradeMode::Live,
            draft: draft.clone(),
            price: draft.price,
            currency: draft.symbol.country().currency(),
            amount,
            profit_amount,
            warnings: vec![
                tr!(
                    "투자 유의 사항: 단기과열 종목 지정",
                    "Investment warning: short-term overheating"
                )
                .into(),
            ],
            blocks: Vec::new(),
        }
    }
}

impl Service for Engine {
    fn send(&self, command: Command) {
        self.0.sent.borrow_mut().push(command.clone());
        match (self.0.world, &command) {
            (World::Broken, Command::SetAi(settings)) => self.push(Event::AiSettings(*settings)),
            (World::Broken, Command::Open(symbol)) => {
                self.push(Event::NoFundamentals(symbol.clone(), OFFLINE.into()));
                self.push(Event::Filings(symbol.clone(), Vec::new()));
            }
            (World::Broken, Command::LoadScreening) => {
                self.push(Event::Screening(screening("failed")));
            }
            (World::Empty | World::Broken, _) => {}
            (_, Command::LoadPayouts(Some(_)) | Command::LoadIncome(Some(_)))
                if self.0.is_stalled.get() => {}
            (World::Extreme, Command::LoadPayouts(Some(symbol))) => {
                self.push(payouts("strange", symbol));
            }
            (World::Extreme, Command::LoadIncome(Some(_))) => {
                income("strange").into_iter().for_each(|e| self.push(e));
            }
            (World::Extreme, Command::LoadScreening) => {
                self.push(Event::Screening(screening("strange")));
            }
            (World::Live, Command::LoadScreening) => {
                self.push(Event::Screening(screening("live")));
            }
            (_, Command::CheckOrder(_) | Command::CheckRule(_) | Command::SortWatched(_))
                if self.0.is_thinking.get() => {}
            (World::Live, Command::CheckRule(draft)) => {
                let ticket = self.live_rule_ticket(draft);
                self.push(Event::RuleTicket(Box::new(ticket)));
            }
            (_, Command::AskAi(id, task)) if self.0.is_thinking.get() => {
                self.push(Event::Ai(AiJob {
                    id: *id,
                    task: task.clone(),
                    asked: sample::now(),
                    state: AiState::Working,
                }));
            }
            (World::Extreme, Command::Open(_)) => {
                // What is strange comes after what the sample says.
                self.0.sample.send(command);
                extreme().into_iter().for_each(|event| self.push(event));
            }
            (World::Live, Command::SetMode(mode)) => {
                self.0.is_live.set(*mode == TradeMode::Live);
                self.push(Event::Mode(*mode));
            }
            (World::Live, Command::StopAll) => {
                self.0.is_live.set(false);
                self.push(Event::Mode(TradeMode::Paper));
                self.change_rules(|rules| {
                    for rule in rules {
                        rule.state = RuleState::Paused;
                        rule.is_registered = false;
                    }
                });
                self.push(Event::Orders(sample::orders()));
                self.push(Event::Elsewhere(Vec::new()));
            }
            (World::Live, Command::CreateRule(draft)) => self.change_rules(|rules| {
                let rule = Rule {
                    id: format!("l-{}", rules.len()),
                    mode: TradeMode::Live,
                    draft: draft.clone(),
                    state: RuleState::Watching,
                    is_registered: true,
                    created: sample::now(),
                    history: Vec::new(),
                };
                rules.push(rule);
            }),
            (World::Live, Command::SetRuleActive(id, is_active)) => self.change_rules(|rules| {
                if let Some(rule) = rules.iter_mut().find(|r| r.id == *id) {
                    rule.state = match is_active {
                        true => RuleState::Watching,
                        false => RuleState::Paused,
                    };
                    rule.is_registered = *is_active;
                }
            }),
            (World::Live, Command::DeleteRule(id)) => {
                self.change_rules(|rules| rules.retain(|r| r.id != *id));
            }
            (World::Live, Command::CheckOrder(draft)) => {
                if self.0.is_live.get() {
                    self.push(Event::Ticket(Box::new(self.live_ticket(draft))));
                } else {
                    self.0.sample.send(command);
                }
            }
            _ => self.0.sample.send(command),
        }
    }

    fn poll(&self) -> Vec<Event> {
        let mut events = self.0.sample.poll();
        events.append(&mut self.0.pushed.borrow_mut());
        if let Some(change) = self.0.change.get() {
            for event in &mut events {
                if let Event::Ticket(ticket) = event {
                    change(ticket);
                }
            }
        }
        events
    }
}

fn hours() -> Vec<MarketHours> {
    let now = sample::now();
    vec![
        MarketHours {
            country: Country::Us,
            session: Session::Pre,
            until: Some(now + Duration::minutes(95)),
        },
        MarketHours {
            country: Country::Kr,
            session: Session::Closed,
            until: Some(now + Duration::hours(14)),
        },
    ]
}

/// No market trades, and everything is as it was when the last day ended.
pub fn closed() -> Vec<Event> {
    let now = sample::now();
    let hours = [(Country::Us, 53), (Country::Kr, 44)];
    let hours = hours.map(|(country, hours)| MarketHours {
        country,
        session: Session::Closed,
        until: Some(now + Duration::hours(hours)),
    });
    let days = (1..).map(|days| now.date_naive() - Days::new(days));
    let last = { days }.find(|day| day.weekday().number_from_monday() < 6);
    let mut indicators = sample::indicators();
    // The broker tells the price of a dollar on every day.
    for indicator in &mut indicators {
        let is_dollar = indicator.id == "USDKRW";
        indicator.date = if is_dollar {
            Some(now.date_naive())
        } else {
            last
        };
    }
    vec![Event::Hours(hours.into()), Event::Indicators(indicators)]
}

/// Not the usual news.
pub fn news(which: &str) -> Vec<Event> {
    let mut news = sample::news();
    match which {
        "none" => news.clear(),
        "one" => news.truncate(1),
        // None is about a field or names a stock.
        "market" => news.retain(|n| n.scope == Scope::Market && n.symbols.is_empty()),
        // Those from before are still there.
        "lost" => return vec![Event::Link(Source::News, Link::Failed(OFFLINE.into()))],
        other => panic!("unknown news: {other}"),
    }
    vec![Event::News(news)]
}

/// The user neither has a stock nor watches one.
pub fn without_stocks() -> Vec<Event> {
    let mut portfolio = sample::portfolio(&std::collections::HashMap::new());
    portfolio.holdings.clear();
    vec![Event::Portfolio(portfolio), Event::Watched(Vec::new())]
}

/// The app has just been started, and the answers are still on their way. For [`World::Empty`].
pub fn awaited() -> Vec<Event> {
    vec![
        Event::Link(Source::Toss, Link::Connecting),
        Event::Watched(sample::watched()),
    ]
}

/// The figures of all stocks: on their way, or without everything that belongs to them.
pub fn screening(which: &str) -> Screening {
    let all = sample::screening();
    let of = |state, rows: Vec<Row>| Screening {
        state,
        rows: rows.into(),
        origin: Origin::Live,
        ..Screening::default()
    };
    let rows = || all.rows.to_vec();
    let american = || {
        rows()
            .into_iter()
            .filter(|r| r.symbol.country() == Country::Us)
    };
    match which {
        "live" => of(ScreenState::Ready, rows()),
        "loading" => of(ScreenState::Loading(0.42), Vec::new()),
        "partial" => of(ScreenState::Loading(0.42), american().take(300).collect()),
        "failed" => of(ScreenState::Failed(OFFLINE.into()), Vec::new()),
        "stale" => of(ScreenState::Failed(OFFLINE.into()), rows()),
        "without Korea" => Screening {
            notes: vec![
                tr!("국내 기업의 재무 정보는 OpenDART 키를 등록하면 볼 수 있습니다. 설정에서 등록해 주세요.", "Financials of Korean companies need an OpenDART key. Enter it in settings.")
                    .into(),
            ],
            ..of(ScreenState::Ready, american().collect())
        },
        "none" => of(ScreenState::Ready, Vec::new()),
        "strange" => Screening {
            notes: vec![LONG.repeat(2), tr!("환율을 몰라 시가총액을 비워 두었습니다.", "Market caps are blank, as the exchange rate is unknown.").into()],
            ..of(ScreenState::Ready, strange(rows()))
        },
        // As many as there really are.
        "large" => {
            let rows = rows();
            let copies = (0..8).flat_map(|copy| {
                rows.iter().map(move |row| Row {
                    symbol: Symbol::new(format!("{}{copy}", row.symbol)),
                    ..row.clone()
                })
            });
            of(ScreenState::Ready, copies.collect())
        }
        other => panic!("unknown state of the figures: {other}"),
    }
}

/// Everything that a figure can be.
fn strange(mut rows: Vec<Row>) -> Vec<Row> {
    const VALUES: [Option<f64>; 7] = [
        Some(1e300),
        Some(-1e300),
        None,
        Some(0.0),
        Some(-0.000001),
        Some(123_456.789),
        Some(f64::MIN_POSITIVE),
    ];
    for (i, row) in rows.iter_mut().enumerate() {
        row.name = match i % 3 {
            0 => format!("{LONG} {i}"),
            1 => format!("i{i}"),
            _ => continue,
        };
        row.price = [dec!(987_654_321_012), dec!(0.000123), Decimal::ZERO][i % 7 % 3];
        for (j, metric) in Metric::ALL.into_iter().enumerate() {
            row.values.set(metric, VALUES[(i + j) % VALUES.len()]);
        }
        row.as_of = None;
    }
    rows
}

/// One of them trades with real money.
fn rules() -> Vec<Rule> {
    let mut rules = sample::rules();
    rules.push(Rule {
        id: "l-r".into(),
        mode: TradeMode::Live,
        draft: RuleDraft {
            name: tr!("애플 손절·익절", "Apple stop-loss and take-profit").into(),
            symbol: Symbol::new("AAPL"),
            trigger: Trigger::Bracket {
                stop_loss: dec!(210),
                take_profit: dec!(260),
            },
            side: Side::Sell,
            quantity: dec!(12),
            price: OrderPrice::Limit(dec!(209)),
            profit_limit: Some(dec!(260)),
            until: sample::now().date_naive() + Duration::days(80),
        },
        state: RuleState::Watching,
        is_registered: true,
        created: sample::now() - Duration::days(2),
        history: Vec::new(),
    });
    rules
}

/// What the app gets with keys. The numbers are samples with another origin.
fn live() -> Vec<Event> {
    let quotes = sample::stocks()
        .iter()
        .filter_map(|s| Some((s.symbol.clone(), sample::quote(&s.symbol)?)))
        .map(|(symbol, quote)| {
            let quote = Quote {
                origin: Origin::Live,
                ..quote
            };
            (symbol, quote)
        })
        .collect();
    let paper = Portfolio {
        origin: Origin::Live,
        ..sample::portfolio(&quotes)
    };
    let real = Portfolio {
        mode: TradeMode::Live,
        ..paper.clone()
    };
    let mut orders = sample::orders();
    orders.insert(
        0,
        Order {
            id: "l-1".into(),
            mode: TradeMode::Live,
            symbol: Symbol::new("NVDA"),
            name: tr!("엔비디아", "NVIDIA").into(),
            side: Side::Buy,
            price: OrderPrice::Limit(dec!(165.50)),
            size: OrderSize::Shares(dec!(3)),
            currency: Currency::Usd,
            state: OrderState::Partial,
            filled: dec!(1),
            average_fill: Some(dec!(165.48)),
            at: sample::now() - Duration::minutes(7),
            rule: None,
            note: None,
        },
    );
    orders.insert(
        1,
        Order {
            id: "l-2".into(),
            mode: TradeMode::Live,
            symbol: Symbol::new("TSLA"),
            name: tr!("테슬라", "Tesla").into(),
            side: Side::Sell,
            price: OrderPrice::Market,
            size: OrderSize::Shares(dec!(0.25)),
            currency: Currency::Usd,
            state: OrderState::Unknown,
            filled: dec!(0),
            average_fill: None,
            at: sample::now() - Duration::minutes(2),
            rule: None,
            note: None,
        },
    );
    let mut events = vec![
        Event::Link(Source::Toss, Link::Connected),
        Event::Link(Source::Dart, Link::Connected),
        Event::Link(Source::Sec, Link::Connected),
        Event::Accounts(
            vec![Account {
                id: 1,
                label: "···· 0000".into(),
                kind: tr!("종합매매", "Brokerage").into(),
            }],
            Some(1),
        ),
        Event::Portfolio(paper),
        Event::Portfolio(real),
        Event::Orders(orders),
        Event::Rules(rules()),
        Event::Hours(hours()),
        Event::Mode(TradeMode::Live),
    ];
    events.extend(quotes.into_values().map(Event::Quote));
    events
}

/// What the source says about a stock that isn't a company.
pub fn fund(symbol: &Symbol) -> Event {
    let why = tr!(
        "ETF는 기업이 아니라서 재무제표가 없습니다.",
        "An ETF is not a company and has no financial statements."
    );
    Event::NoFundamentals(symbol.clone(), why.into())
}

/// What a fund has paid in the last `years` years, every so many months.
pub fn paying(symbol: &Symbol, years: i32, months: i32) -> Event {
    let today = sample::now().date_naive();
    let count = 12 * years / months.max(1);
    let paid = (0..count).rev().map(|i| vs_core::Payout {
        day: today - Duration::days(10 + i64::from(i * months) * 365 / 12),
        paid_on: None,
        amount: dec!(1.2345) - Decimal::new(i.into(), 2),
    });
    Event::Fund(Box::new(vs_core::Payouts {
        symbol: symbol.clone(),
        since: today - Duration::days(i64::from(years) * 365 + 1),
        paid: paid.collect(),
        source: "Tiingo".into(),
        origin: vs_core::Origin::Sample,
    }))
}

/// Why nobody knows what American stocks pay without a key of Tiingo.
pub const KEYLESS: Phrase = phrase(
    "배당락일과 지난 배당금을 보려면 설정에서 Tiingo 토큰을 입력해 주세요. 토큰은 tiingo.com에서 무료로 발급됩니다.",
    "For ex-dates and past dividends, enter a Tiingo token in settings. It is free at tiingo.com.",
);

/// What a stock has paid that isn't like the samples.
pub fn payouts(which: &str, symbol: &Symbol) -> Event {
    let today = sample::now().date_naive();
    let day = |year: i32, month: u32, day: u32| NaiveDate::from_ymd_opt(year, month, day).unwrap();
    let mut paid: Vec<Payout> = Vec::new();
    // So many times a year, up to now or to the end of a year.
    let mut pay = |from: i32, to: i32, times: u32, each: &dyn Fn(i32, u32) -> Decimal| {
        for year in from..=to {
            for i in 0..times {
                let day = day(year, 12 / times * (i + 1), 14);
                if day <= today {
                    let amount = each(year, i);
                    paid.push(Payout {
                        day,
                        paid_on: None,
                        amount,
                    });
                }
            }
        }
    };
    let now = today.year();
    let grown = |year: i32| Decimal::from(year - 1990) / dec!(40);
    match which {
        "keyless" => {
            return Event::Payouts(Some((symbol.clone(), Err(KEYLESS.into()))));
        }
        "never" => {}
        "stopped" => pay(1997, now - 3, 4, &|year, _| grown(year)),
        "monthly" => pay(1997, now, 12, &|year, _| {
            (grown(year) / dec!(3)).round_dp(4)
        }),
        // Once there was much more, beside what always comes.
        "once" => {
            pay(2010, now, 4, &|year, _| grown(year));
            paid.push(Payout {
                day: day(now - 3, 12, 27),
                paid_on: None,
                amount: dec!(15),
            });
            paid.sort_by_key(|payment| payment.day);
        }
        "strange" => pay(1900, now, 4, &|year, i| match (year % 7, i) {
            (0, 2) => dec!(987_654_321_012_345),
            (3, _) => dec!(0.000001),
            (5, _) => Decimal::ZERO,
            _ => dec!(12_345.678901),
        }),
        other => panic!("unknown payments: {other}"),
    }
    let payouts = Payouts {
        symbol: symbol.clone(),
        since: day(if which == "strange" { 1900 } else { 1997 }, 1, 2),
        paid,
        source: "Tiingo".into(),
        origin: Origin::Sample,
    };
    Event::Payouts(Some((symbol.clone(), Ok(Box::new(payouts)))))
}

/// What has come into the account, and what would come in a year, if that isn't like the samples.
pub fn income(which: &str) -> Vec<Event> {
    let owned = sample::portfolio(&std::collections::HashMap::new()).holdings;
    let known = owned.iter().filter_map(|h| {
        let yearly = sample::yearly(&h.symbol)?;
        Some((h.symbol.clone(), Ok(yearly)))
    });
    let mut yearly: std::collections::HashMap<Symbol, Result<Yearly, String>> = known.collect();
    let mut received = Ok(sample::received());
    let mut each = |symbol: &str, per_share: Decimal| {
        let yearly = yearly.get_mut(&Symbol::new(symbol)).unwrap();
        yearly.as_mut().unwrap().per_share = per_share;
    };
    match which {
        // Nothing has ever come, and nothing will.
        "none" => {
            owned.iter().for_each(|h| each(h.symbol.as_str(), dec!(0)));
            received = Ok(Vec::new());
        }
        "failed" => received = Err(OFFLINE.into()),
        // Some of it nobody knows, and one pays nothing.
        "partly" => {
            each("AAPL", dec!(0));
            yearly.insert(Symbol::new("MSFT"), Err(KEYLESS.into()));
            yearly.insert(Symbol::new("KO"), Err(KEYLESS.into()));
            let why = tr!(
                "공시에서 배당을 찾지 못했습니다.",
                "No dividend was found in the filings."
            );
            yearly.insert(Symbol::new("000660"), Err(why.into()));
        }
        // The answers for two stocks are still on their way.
        "coming" => {
            yearly.remove(&Symbol::new("AAPL"));
            yearly.remove(&Symbol::new("000660"));
        }
        // The broker tells no taxes, and whose dividend one of them was.
        "untaxed" => {
            for (i, r) in received.iter_mut().flatten().enumerate() {
                r.tax = Decimal::ZERO;
                r.net = r.amount;
                if i == 1 {
                    r.symbol = None;
                }
            }
        }
        "strange" => {
            let huge = dec!(987_654_321_012_345);
            for i in 0..300 {
                let symbol = Symbol::new(format!("TEST{i}"));
                let per_share = [huge, dec!(0.000001), dec!(0)][i % 7 % 3];
                let found = match i % 5 {
                    0 => Err(format!("{LONG} {}", i % 4)),
                    _ => Ok(Yearly {
                        per_share,
                        until: sample::now().date_naive(),
                        source: LONG.into(),
                        origin: Origin::Sample,
                    }),
                };
                // Some never answer.
                if i % 11 != 0 {
                    yearly.insert(symbol, found);
                }
            }
            let today = sample::now().date_naive();
            let many = (0..1500).map(|i| Received {
                symbol: (i % 9 != 0).then(|| Symbol::new(format!("TEST{}", i % 320))),
                day: today - Duration::days(i * 5),
                currency: [Currency::Usd, Currency::Krw][(i % 2) as usize],
                amount: [huge, dec!(0.01), dec!(1)][(i % 3) as usize],
                tax: [dec!(0), dec!(0.01)][(i % 2) as usize],
                net: [huge, dec!(0.01), dec!(-1)][(i % 3) as usize],
                usd_krw: [None, Some(dec!(0)), Some(huge)][(i % 3) as usize],
            });
            received = Ok(many.collect());
        }
        other => panic!("unknown income: {other}"),
    }
    vec![Event::Yearly(yearly), Event::Received(received)]
}

/// A young company that sells more every year, loses less with that, and lives on the money that
/// new shares bring.
pub fn losing(symbol: &Symbol) -> Vec<Event> {
    let mut f = sample::fundamentals(symbol).unwrap();
    let lose = |figures: &mut Figures, part: Decimal| {
        let of_sales = |part: Decimal| figures.revenue.map(|sales| (sales * part).round());
        *figures = Figures {
            operating_income: of_sales(-part),
            net_income: of_sales(-part * dec!(1.1)),
            ebitda: of_sales(dec!(0.05) - part),
            free_cash_flow: of_sales(-part * dec!(0.8)),
            interest: None,
            dividends: Some(Decimal::ZERO),
            dividend_per_share: Some(Decimal::ZERO),
            buybacks: Some(Decimal::ZERO),
            ..figures.clone()
        };
    };
    for (i, year) in f.years.iter_mut().enumerate() {
        year.revenue = year
            .revenue
            .map(|sales| sales * Decimal::new(4 + 2 * i as i64, 1));
        year.shares = year
            .shares
            .map(|all| all * Decimal::new(900 + 24 * i as i64, 3));
        lose(year, Decimal::new(62 - 9 * i as i64, 2));
    }
    for (i, quarter) in f.quarters.iter_mut().enumerate() {
        lose(quarter, Decimal::new(34 - 2 * i as i64, 2));
    }
    lose(&mut f.latest, dec!(0.21));
    for (i, basis) in f.history.iter_mut().rev().enumerate() {
        basis.net_income = basis.net_income.map(|sum| -sum);
        basis.ebitda = basis.ebitda.map(|sum| -sum);
        basis.dividends = Some(Decimal::ZERO);
        basis.shares = basis
            .shares
            .map(|all| all / (Decimal::ONE + Decimal::new(i as i64, 2)));
    }
    let latest = &f.latest;
    f.operating_margin = latest.margin(|f| f.operating_income);
    f.net_margin = latest.margin(|f| f.net_income);
    f.roe = latest.net_income.and_then(|sum| sum.checked_div(f.equity?));
    (f.per, f.peg, f.ev_ebitda) = (None, None, None);
    f.dividend_yield = Some(Decimal::ZERO);
    f.cash = f.debt.map(|debt| debt * dec!(2.5));
    let mut all = sample::screening();
    let rows = Arc::make_mut(&mut all.rows);
    let own = rows.iter_mut().find(|row| row.symbol == *symbol).unwrap();
    for (metric, value) in [
        (Metric::Per, None),
        (Metric::Roe, Some(-0.27)),
        (Metric::OperatingMargin, Some(-0.21)),
        (Metric::RevenueGrowth, Some(0.31)),
        (Metric::DividendYield, Some(0.0)),
    ] {
        own.values.set(metric, value);
    }
    vec![
        Event::Fundamentals(Box::new(f)),
        Event::Screening(all),
        payouts("never", symbol),
    ]
}

/// What is known of the other companies in the business of a stock.
pub fn companies(which: &str, symbol: &Symbol) -> Vec<Event> {
    let all = sample::screening();
    let with = |state, count: usize| {
        let rows: Vec<screen::Row> = all.rows.iter().take(count).cloned().collect();
        let notes = vec![
            tr!(
                "국내 종목의 재무 지표를 보려면 설정에서 OpenDART 인증키를 입력해 주세요.",
                "For figures of Korean stocks, enter an OpenDART key in settings."
            )
            .into(),
        ];
        vec![Event::Screening(Screening {
            state,
            rows: rows.into(),
            notes,
            ..all.clone()
        })]
    };
    match which {
        "awaited" => with(ScreenState::Loading(0.42), 0),
        "more" => with(ScreenState::Loading(0.42), usize::MAX),
        "failed" => with(ScreenState::Failed(OFFLINE.into()), 0),
        "few" => with(ScreenState::Ready, 3),
        // The broker doesn't know what the company does.
        "unsorted" => vec![Event::Sectors(symbol.clone(), Vec::new())],
        "strange" => strange_companies(symbol),
        other => panic!("unknown state of the companies: {other}"),
    }
}

/// Endless names, values beyond all others, and gaps.
fn strange_companies(symbol: &Symbol) -> Vec<Event> {
    let mut businesses = sample::sectors(symbol);
    for business in &mut businesses {
        business.name = format!("{} {LONG}", business.name);
    }
    let mut events = vec![
        Event::Screening(screening("strange")),
        Event::Sectors(symbol.clone(), businesses),
    ];
    if let Some(mut pressure) = sample::pressure(symbol) {
        pressure.sold_short.truncate(4);
        pressure
            .on_credit
            .iter_mut()
            .for_each(|(_, part)| *part = 0.0);
        pressure.lent = vec![(sample::now().date_naive(), 1e12)];
        events.push(Event::Pressure(symbol.clone(), Box::new(pressure)));
    }
    events
}

/// In an account that can be chosen, and in one of other keys.
pub fn elsewhere() -> Event {
    let all = [(Some("···· 5678"), 1, 2), (None, 0, 1)];
    let all = all.map(|(account, orders, rules)| Elsewhere {
        account: account.map(Into::into),
        orders,
        rules,
    });
    Event::Elsewhere(all.into())
}

pub const OFFLINE: Phrase = phrase(
    "인터넷에 연결할 수 없습니다. 연결을 확인한 뒤 다시 시도해 주세요.",
    "No internet connection. Check it and try again.",
);

fn broken() -> Vec<Event> {
    let mut events: Vec<Event> = [Source::Dart, Source::Sec, Source::News]
        .map(|s| Event::Link(s, Link::Failed(OFFLINE.into())))
        .into();
    events.push(Event::Link(
        Source::Toss,
        Link::Failed(
            tr!("허용되지 않은 IP입니다. 토스증권 PC의 설정 › Open API에서 이 컴퓨터의 공인 IP를 등록해 주세요.", "This IP is not allowed. Add the public IP of this computer under Settings › Open API in Toss Securities for PC.")
                .into(),
        ),
    ));
    events.push(Event::AiLink(AiTool::Claude, Link::Missing));
    events.push(Event::AiLink(
        AiTool::Codex,
        Link::Failed(
            tr!(
                "로그인이 필요합니다. 터미널에서 codex login을 실행해 주세요.",
                "Sign-in needed. Run codex login in a terminal."
            )
            .into(),
        ),
    ));
    events
}

pub const REFUSED: Phrase = phrase(
    "Claude Code에 로그인되어 있지 않습니다. 터미널에서 claude auth login을 실행한 뒤 다시 확인해 주세요.",
    "Claude Code is not signed in. Run claude auth login in a terminal and check again.",
);

/// Limits and money that don't suffice.
pub fn block(ticket: &mut Ticket) {
    ticket.blocks = vec![
        tr!(
            "주문 한 건의 한도 100,000원을 넘습니다. 한도는 설정에서 바꿀 수 있습니다.",
            "Above your limit of ₩100,000 per order. You can change it in settings."
        )
        .into(),
        tr!("주문 가능 금액이 부족합니다.", "Not enough buying power.").into(),
    ];
}

/// As if the user had waited for too long.
pub fn expire(ticket: &mut Ticket) {
    ticket.expires = sample::now() - Duration::seconds(1);
}

/// As long as one about a company usually is, with a point that nothing backs.
pub fn long_answer() -> AiAnswer {
    let point = |text: &str, sources: &[usize]| AiPoint {
        text: text.into(),
        sources: sources.into(),
    };
    let section = |title: &str, points: Vec<AiPoint>| AiSection {
        title: title.into(),
        points,
    };
    let source = |title: &str, url: Option<&str>| AiSource {
        title: title.into(),
        url: url.map(Into::into),
    };
    AiAnswer {
        tool: AiTool::Claude,
        model: Some("Sonnet 5.6".into()),
        effort: Some(vs_core::AiEffort::Medium),
        summary: "데이터센터용 GPU가 매출의 대부분을 만들고 있으며, 최근 4분기 매출과 이익이 모두 크게 늘었습니다. 고객이 몇 곳에 몰려 있는 점은 확인이 필요합니다.".into(),
        sections: vec![
            section(
                "무엇으로 돈을 버는 회사인가",
                vec![
                    point("AI 학습과 추론에 쓰는 데이터센터용 GPU와 네트워크 장비를 팝니다.", &[0, 3]),
                    point("게임용 그래픽카드, 전문가용 시각화, 자동차용 칩도 있지만 비중은 작습니다.", &[3]),
                ],
            ),
            section(
                "최근 실적의 변화와 원인",
                vec![
                    point("최근 4분기 매출이 직전 사업연도보다 57% 늘었고, 회사는 데이터센터 수요를 주된 이유로 들었습니다.", &[0, 1, 2]),
                    point("영업이익률은 60%를 넘습니다. 매출이 비용보다 빠르게 늘었기 때문입니다.", &[0]),
                    point("잉여현금흐름도 함께 늘어 이익이 실제 현금으로 이어지고 있습니다.", &[0]),
                ],
            ),
            section(
                "좋게 볼 점",
                vec![
                    point("현금이 차입금보다 많아 금리 변화에 덜 민감합니다.", &[0]),
                    point("소프트웨어 생태계 때문에 고객이 다른 칩으로 옮기기 어렵다는 평가가 많습니다.", &[]),
                ],
            ),
            section(
                "조심할 점",
                vec![
                    point("매출의 상당 부분이 소수의 대형 클라우드 회사에서 나옵니다. 이들이 투자를 줄이면 실적이 크게 흔들릴 수 있습니다.", &[1]),
                    point("중국 수출 규제가 강해지면 일부 제품을 팔지 못할 수 있습니다.", &[2, 4]),
                ],
            ),
            section(
                "다음에 확인할 것",
                vec![
                    point("다음 분기 데이터센터 매출과 회사의 매출 전망", &[1]),
                    point("대형 클라우드 회사의 설비투자 계획", &[4, 5, 6]),
                ],
            ),
        ],
        sources: vec![
            source("재무제표 (SEC 10-Q, 2026-10-26 기준)", None),
            source("분기 보고서 10-Q (2026-11-19)", Some("https://www.sec.gov/a")),
            source("실적 발표 8-K (2026-11-19)", Some("https://www.sec.gov/b")),
            source("Annual report 10-K (2026-02-25)", Some("https://www.sec.gov/c")),
            source("엔비디아, 중국 수출 규제 완화 기대에도 주문은 신중 (로이터)", Some("https://example.com/d")),
            source("빅테크 4사, 내년 설비투자 계획 발표 (블룸버그)", Some("https://example.com/e")),
            source("AI 데이터센터 전력 수요 전망 (월스트리트저널)", Some("https://example.com/f")),
            source("쓰이지 않은 자료", None),
        ],
        rule: None,
        filter: None,
        at: sample::now() - Duration::minutes(3),
    }
}

/// The most that the engine lets through.
pub fn endless_answer() -> AiAnswer {
    let text = |length: usize| LONG.chars().cycle().take(length).collect::<String>();
    let point = |i: usize| AiPoint {
        text: text(if i.is_multiple_of(5) { 800 } else { 40 + i * 9 }),
        sources: (0..i % 9).map(|n| n * 5).collect(),
    };
    AiAnswer {
        tool: AiTool::Codex,
        model: Some("GPT-6.3-Astra".into()),
        effort: None,
        summary: text(800),
        sections: (0..10)
            .map(|i| AiSection {
                title: text(if i == 3 { 0 } else { 60 }),
                points: (0..15).map(point).collect(),
            })
            .collect(),
        sources: (0..51)
            .map(|i| AiSource {
                title: format!("{LONG} {i}"),
                url: (i % 2 == 0).then(|| "https://example.com".into()),
            })
            .collect(),
        rule: None,
        filter: None,
        at: sample::now() - Duration::days(3),
    }
}

/// One without any source, as for a question that the figures don't cover.
pub fn bare_answer() -> AiAnswer {
    let point = AiPoint {
        text: "전달된 자료에서는 이 내용을 확인할 수 없습니다.".into(),
        sources: Vec::new(),
    };
    AiAnswer {
        tool: AiTool::Codex,
        model: Some("GPT-6.3-Astra".into()),
        effort: None,
        summary: "자료에 답이 없습니다.".into(),
        sections: vec![AiSection {
            title: "확인한 것".into(),
            points: vec![point],
        }],
        sources: Vec::new(),
        rule: None,
        filter: None,
        at: sample::now(),
    }
}

const LONG: &str = "아주 긴 이름을 가진 글로벌 인프라스트럭처 반도체 소재 부품 장비 액티브 상장지수펀드 (합성 H) 제2호 우선주";

fn extreme() -> Vec<Event> {
    let huge = dec!(987_654_321_012_345_678);
    // Not the same as what somebody has, or nobody could tell whose it is.
    let loss = -dec!(976_543_210_123_456_789);
    let symbol = Symbol::new("NVDA");
    let mut events = Vec::new();
    let mut stock = sample::stock(&symbol).unwrap();
    stock.name = LONG.into();
    events.push(Event::Stock(stock));
    let mut quotes = std::collections::HashMap::new();
    for (i, stock) in sample::stocks().into_iter().enumerate() {
        let mut quote = sample::quote(&stock.symbol).unwrap();
        match i % 4 {
            0 => quote.price = huge,
            1 => {
                quote.price = dec!(0.000123);
                quote.base = Some(dec!(0.0002));
            }
            2 => {
                quote.base = None;
                quote.volume = None;
                quote.turnover = None;
            }
            _ => quote.turnover = Some(Decimal::MAX),
        }
        events.push(Event::Quote(quote.clone()));
        quotes.insert(stock.symbol, quote);
    }
    let mut portfolio = sample::portfolio(&quotes);
    let first = portfolio.holdings[0].clone();
    portfolio.holdings.extend((0..300).map(|i| Holding {
        symbol: Symbol::new(format!("TEST{i}")),
        name: format!("{LONG} {i}"),
        country: if i % 3 == 0 { Country::Kr } else { Country::Us },
        currency: if i % 3 == 0 {
            Currency::Krw
        } else {
            Currency::Usd
        },
        quantity: dec!(0.000001),
        average_price: huge,
        value: huge,
        profit: -huge,
        profit_rate: dec!(-0.999999),
        day_profit: huge,
        day_rate: dec!(123456.789),
        ..first.clone()
    }));
    portfolio.value.usd = huge;
    portfolio.profit.usd = -huge;
    portfolio.usd_krw = None;
    events.push(Event::Portfolio(portfolio));
    let mut f = sample::fundamentals(&symbol).unwrap();
    f.market_cap = Some(Decimal::MAX);
    f.per = None;
    f.peg = None;
    f.latest.net_income = Some(loss);
    f.latest.ebitda = None;
    f.latest.depreciation = None;
    f.ev_ebitda = None;
    f.equity = Some(dec!(-1));
    f.pbr = None;
    f.roe = None;
    f.debt_ratio = None;
    f.revenue_growth = Some(dec!(123456));
    f.net_margin = Some(dec!(-98.7));
    f.years[1].revenue = None;
    f.years[2].operating_income = Some(loss);
    f.years[3].ebitda = None;
    f.quarters[4].revenue = None;
    f.quarters[5].net_income = Some(loss);
    f.notes = vec![
        "감가상각비를 공시에서 찾지 못해 EBITDA를 계산하지 않았습니다.".into(),
        LONG.repeat(3),
    ];
    events.push(Event::Fundamentals(Box::new(f)));
    let filing = sample::filings(&Symbol::new("005930"))[0].clone();
    events.push(Event::Filings(
        symbol.clone(),
        (0..400)
            .map(|i| Filing {
                id: format!("f{i}"),
                title: format!("{LONG} {i}"),
                submitter: Some(LONG.into()),
                form: Some("DEFA14A".into()),
                url: Some("https://example.com".into()),
                date: filing.date - Duration::days(i * 9),
                is_critical: i % 5 == 0,
                ..filing.clone()
            })
            .collect(),
    ));
    let article = sample::news()[0].clone();
    let fields = Sector::ALL.len();
    events.push(Event::News(
        (0..300)
            .map(|i| News {
                id: format!("n{i}"),
                title: format!("{LONG} {LONG} {i}"),
                publisher: LONG.into(),
                url: "https://example.com".into(),
                importance: (i % 101) as u8,
                reasons: vec![LONG.into(), "기준금리".into()],
                symbols: vec![
                    symbol.clone(),
                    symbol.clone(),
                    Symbol::new(format!("TEST{}", i % 90)),
                ],
                at: (i % 2 == 0).then(sample::now),
                scope: [Scope::Market, Scope::Sector, Scope::Company][i % 3],
                theme: Theme::ALL.get(i % (Theme::ALL.len() + 1)).copied(),
                sectors: vec![Sector::ALL[i % fields], Sector::ALL[i / fields % fields]],
                ..article.clone()
            })
            .collect(),
    ));
    events.push(Event::Notable(
        sample::notable()
            .into_iter()
            .map(|n| Notable {
                name: LONG.into(),
                price: None,
                change_rate: None,
                reasons: vec![
                    Reason {
                        kind: ReasonKind::Gain,
                        text: LONG.into(),
                    };
                    3
                ],
                ..n
            })
            .collect(),
    ));
    let order = sample::orders()[0].clone();
    events.push(Event::Orders(
        (0..200)
            .map(|i| Order {
                id: format!("o{i}"),
                name: LONG.into(),
                size: OrderSize::Shares(huge),
                filled: dec!(0.123456),
                average_fill: Some(huge),
                state: [
                    OrderState::Pending,
                    OrderState::Partial,
                    OrderState::Filled,
                    OrderState::Canceling,
                    OrderState::Canceled,
                    OrderState::Replacing,
                    OrderState::Replaced,
                    OrderState::Rejected,
                    OrderState::Unknown,
                ][i % 9],
                note: Some(LONG.repeat(2)),
                rule: Some(LONG.into()),
                ..order.clone()
            })
            .collect(),
    ));
    let rule = sample::rules()[0].clone();
    events.push(Event::Rules(
        (0..40)
            .map(|i| Rule {
                id: format!("r{i}"),
                draft: RuleDraft {
                    name: LONG.into(),
                    symbol: symbol.clone(),
                    quantity: huge,
                    trigger: match i % 3 {
                        0 => Trigger::PriceAtMost(huge),
                        1 => Trigger::PriceAtLeast(dec!(0.0001)),
                        _ => Trigger::RsiAtLeast {
                            period: 1000,
                            value: dec!(99.999),
                        },
                    },
                    ..rule.draft.clone()
                },
                state: [
                    RuleState::Watching,
                    RuleState::Paused,
                    RuleState::Done,
                    RuleState::Expired,
                    RuleState::Failed,
                ][i % 5],
                history: vec![
                    RuleEntry {
                        at: sample::now(),
                        text: LONG.into(),
                    };
                    30
                ],
                ..rule.clone()
            })
            .collect(),
    ));
    events.push(Event::Book(OrderBook {
        symbol: symbol.clone(),
        asks: vec![
            Level {
                price: huge,
                volume: Decimal::MAX / dec!(100),
            };
            30
        ],
        bids: vec![Level {
            price: dec!(0.0001),
            volume: dec!(0),
        }],
        at: None,
        origin: Origin::Sample,
    }));
    let day = |i: u64| sample::now().date_naive() - Days::new(3 - i);
    events.push(Event::Indicators(
        (INDICATORS.iter().enumerate())
            .map(|(i, kind)| Indicator {
                id: kind.id.into(),
                name: LONG.into(),
                value: huge,
                group: kind.group,
                unit: kind.unit,
                change: (i % 2 == 0).then_some(-huge),
                change_rate: (i % 2 == 0).then_some(dec!(-99)),
                history: match i % 4 {
                    0 => vec![(day(0), f32::NAN), (day(1), 1.0), (day(2), f32::INFINITY)],
                    1 => vec![(day(0), 1e-20), (day(1), 1e30)],
                    2 => vec![(day(0), 7.0)],
                    _ => Vec::new(),
                },
                date: (i % 3 == 0).then(|| day(0)),
                source: LONG.into(),
                trend: if i % 3 == 0 {
                    vec![f32::NAN, 1.0, f32::INFINITY]
                } else {
                    Vec::new()
                },
                origin: Origin::Sample,
            })
            .collect(),
    ));
    events.push(Event::Hours(hours()));
    events
}
