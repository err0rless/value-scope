//! Engines for the tests: with samples, with nothing at all, with the strangest data, and
//! with a real account that isn't one.

use std::cell::RefCell;
use std::rc::Rc;

use vs_core::chrono::Duration;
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
}

impl Engine {
    pub fn new(world: World) -> Self {
        let engine = Self(Rc::new(State {
            world,
            sample: SampleService::new(),
            pushed: RefCell::default(),
            sent: RefCell::default(),
            tickets: RefCell::new(1000),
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

    /// A ticket for real money. Nothing here can spend any.
    fn live_ticket(&self, draft: &OrderDraft) -> Ticket {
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
            warnings: vec!["지금은 프리마켓이라 체결 가격이 크게 움직일 수 있습니다.".into()],
            blocks: Vec::new(),
            expires: sample::now() + Duration::seconds(30),
        }
    }
}

impl Service for Engine {
    fn send(&self, command: Command) {
        self.0.sent.borrow_mut().push(command.clone());
        match (self.0.world, &command) {
            (World::Empty | World::Broken, _) => {}
            (World::Live, Command::SetMode(mode)) => self.push(Event::Mode(*mode)),
            (World::Live, Command::CheckOrder(draft)) => {
                let is_live = !self.0.sent.borrow().contains(&Command::StopAll);
                if is_live {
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
            name: "엔비디아".into(),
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
            name: "테슬라".into(),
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
    let mut rules = sample::rules();
    rules.push(Rule {
        id: "l-r".into(),
        mode: TradeMode::Live,
        draft: RuleDraft {
            name: "애플 손절·익절".into(),
            symbol: Symbol::new("AAPL"),
            trigger: Trigger::Bracket {
                stop_loss: dec!(210),
                take_profit: dec!(260),
            },
            side: Side::Sell,
            quantity: dec!(12),
            price: OrderPrice::Market,
            until: sample::now().date_naive() + Duration::days(80),
        },
        state: RuleState::Watching,
        created: sample::now() - Duration::days(2),
        history: Vec::new(),
    });
    let mut events = vec![
        Event::Link(Source::Toss, Link::Connected),
        Event::Link(Source::Dart, Link::Connected),
        Event::Link(Source::Sec, Link::Connected),
        Event::Accounts(
            vec![Account {
                id: 1,
                label: "···· 0000".into(),
                kind: "종합매매".into(),
            }],
            Some(1),
        ),
        Event::Portfolio(paper),
        Event::Portfolio(real),
        Event::Orders(orders),
        Event::Rules(rules),
        Event::Hours(hours()),
        Event::Mode(TradeMode::Live),
    ];
    events.extend(quotes.into_values().map(Event::Quote));
    events
}

fn broken() -> Vec<Event> {
    let why = "인터넷에 연결할 수 없습니다. 연결을 확인한 뒤 다시 시도해 주세요.";
    let mut events: Vec<Event> = [Source::Dart, Source::Sec, Source::News]
        .map(|s| Event::Link(s, Link::Failed(why.into())))
        .into();
    events.push(Event::Link(
        Source::Toss,
        Link::Failed(
            "허용되지 않은 IP입니다. 토스증권 PC의 설정 › Open API에서 이 컴퓨터의 공인 IP를 등록해 주세요."
                .into(),
        ),
    ));
    events.push(Event::AiLink(AiTool::Claude, Link::Missing));
    events.push(Event::AiLink(
        AiTool::Codex,
        Link::Failed("로그인이 필요합니다. 터미널에서 codex login을 실행해 주세요.".into()),
    ));
    events
}

const LONG: &str = "아주 긴 이름을 가진 글로벌 인프라스트럭처 반도체 소재 부품 장비 액티브 상장지수펀드 (합성 H) 제2호 우선주";

fn extreme() -> Vec<Event> {
    let huge = dec!(987_654_321_012_345_678);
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
    f.latest.net_income = Some(-huge);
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
    f.years[2].operating_income = Some(-huge);
    f.years[3].ebitda = None;
    f.quarters[4].revenue = None;
    f.quarters[5].net_income = Some(-huge);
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
    events.push(Event::News(
        (0..300)
            .map(|i| News {
                id: format!("n{i}"),
                title: format!("{LONG} {LONG} {i}"),
                publisher: LONG.into(),
                url: "https://example.com".into(),
                importance: (i % 101) as u8,
                reasons: vec![LONG.into(), "기준금리".into()],
                symbols: vec![symbol.clone(); 3],
                at: (i % 2 == 0).then(sample::now),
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
    events.push(Event::Indicators(
        (0..9)
            .map(|i| Indicator {
                id: format!("X{i}"),
                name: LONG.into(),
                value: huge,
                change_rate: (i % 2 == 0).then_some(dec!(-99)),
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
