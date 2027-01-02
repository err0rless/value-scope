//! One thread owns all state and tells the screen about it. Requests run on other threads
//! and come back as messages, so nothing in here ever waits for the network.

mod detail;
mod elsewhere;
mod income;
mod link;
mod look;
mod market;
mod recall;
mod rules;
mod samples;
mod trade;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::File;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use vs_core::{
    Account, Command, Elsewhere, Event, Limits, Link, MarketHours, Order, Portfolio, Rule, Symbol,
    Time, Tone, TradeMode, sample, tr, trf,
};

use crate::client::{Addresses, Call, Client, Keys, Pace};
use crate::deliver::{Outcome, Start, deliver};
use crate::disk::{self, Folder, Found};
use crate::failure::Failure;
use crate::journal::Journal;
use crate::paper::Ledger;
use crate::socket::{News, Socket, Topics};

use self::market::Market;
use self::recall::{Attempt, Parted, Parting, Undone};
use self::rules::{Kept, Registry};
use self::trade::{Desk, Real};

pub type Emit = Arc<dyn Fn(Event) + Send + Sync>;
type Then = Box<dyn FnOnce(&mut Core) + Send>;
/// Asks the broker for something, and returns what has to be done with the answer.
type Reading = Box<dyn FnOnce(&Client) -> Result<Then, Failure> + Send>;
type Job = Box<dyn FnOnce() + Send>;

const SETTINGS: &str = "settings.json";
/// Orders on paper with real prices and those with samples never touch each other, so the
/// prices of one can't spoil the other.
const PAPER: &str = "paper-live.json";
const SAMPLES: &str = "paper-sample.json";
const RULES: &str = "rules.json";

/// How long orders on their way get when the app closes.
const LAST_WAIT: Duration = Duration::from_millis(1500);
/// The screen can't show more than this anyway.
const CALM: Duration = Duration::from_millis(50);
/// A longer pause between two looks at the clock means that the computer has slept.
const SLEEP: Duration = Duration::from_secs(20);
/// Seconds after which the screen hears of an account again in which nothing has changed.
const RENEWAL: u32 = 30;

pub struct Setup {
    pub dir: PathBuf,
    /// `None` in programs that were built for a test: there is nothing to connect to.
    pub addresses: Option<Addresses>,
    pub pace: Pace,
    /// Where the keys are in the credential store.
    pub vault: String,
    /// Whether anything can be ordered, on paper or for real. Without it the account is only read,
    /// and what is on paper stays as it is. Stopping what is left from before always works.
    pub trades: bool,
}

pub enum Input {
    Command(Command),
    /// The end of some work, for nobody if the connection or the account has changed since.
    Done(u64, Then),
    /// The end of something that has to be written down in any case.
    Always(Then),
    Live(u64, News),
    Stop,
}

/// Threads that take one job after the other.
struct Lane(Sender<Job>);

impl Lane {
    fn new(name: &str, size: usize) -> Self {
        let (sender, jobs) = channel::<Job>();
        let jobs = Arc::new(Mutex::new(jobs));
        for i in 0..size {
            let jobs = jobs.clone();
            let thread = std::thread::Builder::new().name(format!("toss-{name}-{i}"));
            let _ = thread.spawn(move || {
                loop {
                    let job = jobs.lock().unwrap_or_else(PoisonError::into_inner).recv();
                    let Ok(job) = job else { return };
                    let _ = catch_unwind(AssertUnwindSafe(job));
                }
            });
        }
        Self(sender)
    }

    fn run(&self, job: impl FnOnce() + Send + 'static) {
        let _ = self.0.send(Box::new(job));
    }
}

/// With the time it was learned, by both clocks, as one of them stands still while the
/// computer sleeps.
struct Known<T> {
    value: T,
    at: (Instant, SystemTime),
}

impl<T> Known<T> {
    fn new(value: T) -> Self {
        Self {
            value,
            at: (Instant::now(), SystemTime::now()),
        }
    }

    fn age(&self) -> Duration {
        let by_wall = self.at.1.elapsed().unwrap_or_default();
        self.at.0.elapsed().max(by_wall)
    }
}

/// What is asked again and again while there is a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Task {
    /// Whether the connection works, and which accounts there are.
    Probe,
    Calendars,
    Rate,
    Holdings,
    Cash,
    Orders,
    Prices,
    Listings,
    Charts,
    Book,
    Bases,
    Commissions,
    Conditionals,
    Strategies,
    /// The orders and rules of the accounts that aren't on screen.
    Elsewhere,
    Rankings,
    Indices,
    Trends,
    Flows,
    Notices,
    Stocks,
    English,
}

impl Task {
    /// The more important ones first, as they share the threads.
    const ALL: [Self; 22] = [
        Self::Probe,
        Self::Calendars,
        Self::Rate,
        Self::Holdings,
        Self::Cash,
        Self::Orders,
        Self::Prices,
        Self::Listings,
        Self::Charts,
        Self::Book,
        Self::Bases,
        Self::Commissions,
        Self::Conditionals,
        Self::Strategies,
        Self::Elsewhere,
        Self::Rankings,
        Self::Indices,
        Self::Trends,
        Self::Flows,
        Self::Notices,
        Self::Stocks,
        Self::English,
    ];
    /// What the user wants to see new when they ask for it.
    const SHOWN: [Self; 16] = [
        Self::Calendars,
        Self::Rate,
        Self::Holdings,
        Self::Cash,
        Self::Orders,
        Self::Prices,
        Self::Charts,
        Self::Book,
        Self::Conditionals,
        Self::Strategies,
        Self::Elsewhere,
        Self::Rankings,
        Self::Indices,
        Self::Trends,
        Self::Flows,
        Self::Notices,
    ];

    /// Seconds until it is done again.
    fn pause(self) -> u32 {
        match self {
            Self::Prices | Self::Book | Self::Listings | Self::Charts | Self::English => 2,
            Self::Holdings | Self::Bases | Self::Notices => 5,
            Self::Orders => 10,
            Self::Cash | Self::Indices => 15,
            Self::Conditionals | Self::Elsewhere => 30,
            Self::Rate | Self::Strategies | Self::Rankings => 60,
            Self::Trends => 300,
            Self::Flows => 600,
            Self::Probe | Self::Calendars | Self::Stocks => 3600,
            Self::Commissions => 6 * 3600,
        }
    }
}

struct Plan {
    due: Instant,
    is_busy: bool,
    /// Asked for again while it was busy, as the answer may already be old.
    is_again: bool,
    failures: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// There is no connection, and nothing tries to get one.
    Idle,
    Connecting,
    Up,
    Down,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    limits: Limits,
    /// `None` until the user changes the list.
    watched: Option<Vec<Symbol>>,
    account: Option<i64>,
}

/// What has to be worked out again before it is shown.
#[derive(Default)]
struct Stale {
    orders: bool,
    rules: bool,
    paper: bool,
    real: bool,
    indicators: bool,
    notable: bool,
    /// The file of the ledger on paper.
    ledger: bool,
}

/// What the screen knows, so that it only hears about changes.
#[derive(Default)]
struct Shown {
    orders: Option<Vec<Order>>,
    rules: Option<Vec<Rule>>,
    elsewhere: Option<Vec<Elsewhere>>,
    paper: Option<Portfolio>,
    real: Option<Portfolio>,
    hours: Vec<MarketHours>,
}

pub struct Core {
    setup: Setup,
    folder: Folder,
    /// Held as long as this runs. `None` if another instance has it.
    lock: Option<File>,
    emit: Emit,
    inbox: Sender<Input>,
    readers: Lane,
    /// Apart from the others, so that a ticket never waits for charts.
    lookers: Lane,
    traders: Lane,

    /// Everything on screen is made up.
    is_sample: bool,
    phase: Phase,
    link: Option<Link>,
    client: Option<Arc<Client>>,
    /// New keys. They are only stored once they have worked.
    trial: Option<Keys>,
    /// Counts connections and accounts. Answers to older ones are dropped.
    epoch: u64,
    socket: Option<Socket>,
    /// Counts sockets, for the same reason.
    line: u64,
    /// What the socket tells everything about.
    heard: Option<Topics>,
    accounts: Vec<Account>,
    account: Option<i64>,
    tasks: HashMap<Task, Plan>,
    looked: (Instant, SystemTime),

    settings: Settings,
    market: Market,
    details: detail::Details,
    income: income::Income,
    real: Real,
    mode: TradeMode,
    desk: Desk,
    journal: Journal,
    samples: Ledger,
    paper: Ledger,
    kept: Vec<Kept>,
    registry: Registry,

    /// Goes up when nothing may leave any more. An order only does if it is still the same.
    halts: Arc<AtomicU64>,
    /// Orders that the broker has been asked to cancel, each with its account and since when the
    /// broker has the request. The exchange can still refuse it.
    canceling: HashMap<String, (i64, Option<Time>)>,
    /// What a stop has tried, by the key of an order or the id of a rule.
    attempts: HashMap<String, Attempt>,
    /// What comes after a rule has gone, by its id, once it is known what it has ordered before.
    parted: HashMap<String, Parted>,
    /// Rules that have gone a moment ago without an order, as far as the lists could tell.
    late: Vec<Kept>,
    /// The user has stopped everything since the start, or was told that an earlier stop goes on.
    knows_stop: bool,
    /// Orders, rules and cancellations on their way to the broker.
    sending: usize,
    stale: Stale,
    /// Messages that wait for their turn.
    words: RefCell<Vec<Event>>,
    shown: Shown,
    quoted: Instant,
    clocked: Instant,
    crashed: Option<Instant>,
}

impl Core {
    pub fn new(setup: Setup, emit: Emit, inbox: Sender<Input>) -> Self {
        let lock = disk::lock(&setup.dir);
        // Another instance owns the files, so this one leaves them alone.
        let folder = Folder(lock.is_some().then(|| setup.dir.clone()));
        let (journal, is_lost) = Journal::load(folder.clone(), sample::now());
        let now = Instant::now();
        let mut core = Self {
            lock,
            emit,
            inbox,
            readers: Lane::new("read", 6),
            lookers: Lane::new("look", 2),
            traders: Lane::new("trade", 4),
            is_sample: true,
            phase: Phase::Idle,
            link: None,
            client: None,
            trial: None,
            epoch: 0,
            socket: None,
            line: 0,
            heard: None,
            accounts: Vec::new(),
            account: None,
            tasks: HashMap::new(),
            looked: (now, SystemTime::now()),
            settings: Settings::default(),
            market: Market::default(),
            details: detail::Details::default(),
            income: income::Income::default(),
            real: Real::default(),
            mode: TradeMode::Paper,
            desk: Desk::default(),
            journal,
            samples: Ledger::sample(),
            paper: Ledger::new(),
            kept: Vec::new(),
            registry: Registry::default(),
            halts: Arc::default(),
            canceling: HashMap::new(),
            attempts: HashMap::new(),
            parted: HashMap::new(),
            late: Vec::new(),
            knows_stop: false,
            sending: 0,
            stale: Stale::default(),
            words: RefCell::default(),
            shown: Shown::default(),
            quoted: now,
            clocked: now,
            crashed: None,
            folder,
            setup,
        };
        core.settings = core
            .load(SETTINGS, tr!("설정", "settings"))
            .unwrap_or_default();
        if let Some(ledger) = core.load(SAMPLES, tr!("예시 모의투자", "sample paper trading"))
        {
            core.samples = ledger;
        }
        if let Some(ledger) = core.load::<Ledger>(PAPER, tr!("모의투자", "paper trading")) {
            core.paper = ledger;
            // Those of older versions don't say what a profit is taken for.
            let rules = core.paper.rules.iter_mut();
            rules.for_each(|rule| rule.draft.add_profit_limit());
        }
        core.kept = core
            .load(RULES, tr!("자동매매 규칙", "rules"))
            .unwrap_or_default();
        core.mend_rules();
        if is_lost {
            core.problem(
                tr!("주문 기록이 손상됨", "The order record is damaged"),
                tr!("오늘 보낸 주문을 모두 알 수 없어 다음 오전 8시까지 실거래를 막습니다. 토스증권 \
                 앱에서 주문 내역을 확인해 주세요. 손상된 파일은 데이터 폴더에 남겨 두었습니다.", "Not all orders sent today are known, so live trading is blocked \
                     until the next 8:00 AM. Check the order history in the Toss \
                     Securities app. The damaged file was kept in the data folder."),
            );
        }
        core
    }

    fn load<T: DeserializeOwned>(&self, name: &str, what: &str) -> Option<T> {
        let found = self.folder.load(name);
        let detail = match &found {
            Found::Older(_) => {
                tr!(
                    "바로 전 상태로 되돌렸습니다. 마지막 변경이 빠졌을 수 있으니 확인해 주세요.",
                    "The state from just before was restored. The last change may be \
                     missing, so check it."
                )
            }
            Found::Damaged => {
                tr!(
                    "읽을 수 없어 처음 상태로 시작합니다. 손상된 파일은 데이터 폴더에 남겨 두었습니다.",
                    "It can't be read, so the app starts from the initial state. The \
                     damaged file was kept in the data folder."
                )
            }
            Found::Whole(_) | Found::Nothing => "",
        };
        if !detail.is_empty() {
            self.problem(
                &trf!("{what} 파일이 손상됨", "Damaged file: {what}"),
                detail,
            );
        }
        found.value()
    }

    fn save(&self, name: &str, value: &impl Serialize) {
        if let Err(e) = self.folder.save(name, value) {
            let detail = trf!(
                "변경한 내용이 다음 실행 때 사라질 수 있습니다 ({e}).",
                "Changes may be lost at the next start ({e})."
            );
            self.problem(tr!("저장하지 못함", "Couldn't save"), &detail);
        }
    }

    /// Until the app closes.
    pub fn run(mut self, inbox: &Receiver<Input>) {
        self.guard(Self::begin);
        loop {
            self.guard(Self::tick);
            self.guard(Self::show);
            self.guard(Self::speak);
            let mut next = match inbox.recv_timeout(self.patience()) {
                Ok(input) => Some(input),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => Some(Input::Stop),
            };
            // Everything that waits at once, as a busy market sends a lot.
            for _ in 0..500 {
                let Some(input) = next else { break };
                if matches!(input, Input::Stop) {
                    return self.finish(inbox);
                }
                self.guard(|core| core.take(input));
                next = inbox.try_recv().ok();
            }
        }
    }

    /// A mistake in here must not end with real orders that nobody looks after.
    fn guard(&mut self, act: impl FnOnce(&mut Self)) {
        if catch_unwind(AssertUnwindSafe(|| act(self))).is_ok() {
            return;
        }
        let minute = Duration::from_secs(60);
        let is_new = self.crashed.is_none_or(|at| at.elapsed() > minute);
        self.crashed = Some(Instant::now());
        self.halts.fetch_add(1, Ordering::SeqCst);
        self.go_paper();
        if is_new {
            self.problem(
                tr!("내부 오류", "Internal error"),
                tr!(
                    "예상하지 못한 오류가 발생해 모의투자로 전환했습니다. 앱을 다시 시작해 주세요.",
                    "An unexpected error occurred, so the app switched to paper trading. \
                     Restart the app."
                ),
            );
        }
    }

    fn take(&mut self, input: Input) {
        match input {
            Input::Command(command) => self.obey(command),
            Input::Done(epoch, then) if epoch == self.epoch => then(self),
            Input::Always(then) => then(self),
            Input::Live(line, news) if line == self.line => self.hear(news),
            Input::Done(..) | Input::Live(..) | Input::Stop => {}
        }
    }

    /// Whether that would lead to an order, which nobody may make while trading is off.
    fn is_off(&self, command: &Command) -> bool {
        let trades = matches!(
            command,
            Command::CheckOrder(_)
                | Command::ConfirmOrder(_)
                | Command::SetMode(TradeMode::Live)
                | Command::CheckRule(_)
                | Command::CreateRule(_)
                | Command::SetRuleActive(_, true)
                | Command::ResetPaper
        );
        trades && !self.setup.trades
    }

    fn obey(&mut self, command: Command) {
        if self.is_off(&command) {
            return self.problem(
                tr!("매매가 꺼져 있음", "Trading is off"),
                tr!(
                    "지금은 주문과 자동매매를 쓸 수 없습니다.",
                    "Orders and rules can't be used now."
                ),
            );
        }
        match command {
            Command::SaveTossKeys { id, secret } => self.try_keys(&id, &secret),
            Command::DeleteTossKeys => self.forget_keys(),
            Command::Reconnect => self.reconnect(),
            Command::SelectAccount(id) => self.select_account(id),
            Command::Open(symbol) => self.open(symbol),
            Command::LoadCandles(symbol, interval) => self.load_candles(symbol, interval),
            Command::Search(text) => self.search(text),
            Command::LoadScreening => self.list_all(),
            Command::LoadDetail(symbol) => self.load_detail(symbol),
            Command::LoadIncome(Some(_)) => self.load_income(),
            // It comes from the broker, and may stay.
            Command::LoadIncome(None) => {}
            Command::Watch(symbol, is_on) => self.watch(symbol, is_on),
            Command::SortWatched(order) => self.sort_watched(&order),
            Command::Refresh => self.refresh(),
            Command::CheckOrder(draft) => self.check(draft),
            Command::ConfirmOrder(id) => self.confirm(id),
            Command::CancelOrder(id) => self.cancel(&id),
            Command::SetMode(mode) => self.choose_mode(mode),
            Command::SetLimits(limits) => self.set_limits(limits),
            Command::StopAll => self.stop_all(),
            Command::CheckRule(draft) => self.check_rule(draft),
            Command::CreateRule(draft) => self.create_rule(draft),
            Command::SetRuleActive(id, is_on) => self.switch_rule(&id, is_on),
            Command::DeleteRule(id) => self.delete_rule(&id),
            Command::ResetPaper => self.reset_paper(),
            // Of others.
            Command::LoadPayouts(_)
            | Command::SaveDartKey(_)
            | Command::DeleteDartKey
            | Command::SaveFundKey(_)
            | Command::DeleteFundKey
            | Command::SetSecContact(_)
            | Command::AskAi(..)
            | Command::CancelAi(_)
            | Command::SetAi(_)
            | Command::SetAiModel(..)
            | Command::SetAiEffort(..) => {}
        }
    }

    fn begin(&mut self) {
        self.tell(Event::Mode(TradeMode::Paper));
        self.tell(Event::Limits(self.settings.limits.clone()));
        self.connect_stored();
        self.tell_unstopped();
    }

    fn tick(&mut self) {
        let now = (Instant::now(), SystemTime::now());
        let passed = now.0.saturating_duration_since(self.looked.0);
        let by_wall = now.1.duration_since(self.looked.1).unwrap_or_default();
        self.looked = now;
        if passed.max(by_wall) > SLEEP {
            self.hurry(&Task::ALL);
        }
        for task in Task::ALL {
            // Without a connection only the connection itself matters.
            let is_possible = self.phase == Phase::Up || task == Task::Probe;
            if let Some(plan) = self.tasks.get_mut(&task)
                && is_possible
                && !plan.is_busy
                && plan.due <= now.0
            {
                plan.is_busy = true;
                self.start(task);
            }
        }
        if self.clocked.elapsed() >= self.setup.pace.second {
            self.clocked = now.0;
            if self.is_sample {
                self.drift();
            }
            self.look_at_the_clock();
        }
    }

    fn start(&mut self, task: Task) {
        match task {
            Task::Probe => self.probe(),
            Task::Calendars => self.ask_calendars(),
            Task::Rate => self.ask_rate(),
            Task::Holdings => self.ask_holdings(),
            Task::Cash => self.ask_cash(),
            Task::Orders => self.ask_here(task, Self::reading_of_orders),
            Task::Prices => self.ask_prices(),
            Task::Listings => self.ask_listings(),
            Task::Charts => self.ask_charts(),
            Task::Book => self.ask_book(),
            Task::Bases => self.ask_bases(),
            Task::Commissions => self.ask_commissions(),
            Task::Conditionals => self.ask_here(task, Self::reading_of_conditionals),
            Task::Strategies => self.ask_here(task, Self::reading_of_strategies),
            Task::Elsewhere => self.ask_elsewhere(),
            Task::Rankings => self.ask_rankings(),
            Task::Indices => self.ask_indices(),
            Task::Trends => self.ask_trends(),
            Task::Flows => self.ask_flows(),
            Task::Notices => self.ask_notices(),
            Task::Stocks => self.ask_stocks(),
            Task::English => self.ask_english(),
        }
    }

    /// Time until something is due.
    fn patience(&self) -> Duration {
        let second = self.setup.pace.second;
        let now = Instant::now();
        let waiting = self.tasks.iter().filter(|(task, plan)| {
            !plan.is_busy && (self.phase == Phase::Up || **task == Task::Probe)
        });
        let next = waiting.map(|(_, plan)| plan.due.saturating_duration_since(now));
        let mut next = next.min().unwrap_or(second).min(second);
        if self.market.has_news() {
            next = next.min(CALM.saturating_sub(self.quoted.elapsed()));
        }
        next.max(Duration::from_millis(1))
    }

    /// Does these as soon as possible.
    fn hurry(&mut self, tasks: &[Task]) {
        if self.client.is_none() {
            return;
        }
        for task in tasks {
            let plan = self.tasks.entry(*task).or_insert(Plan {
                due: Instant::now(),
                is_busy: false,
                is_again: false,
                failures: 0,
            });
            plan.due = Instant::now();
            plan.is_again = plan.is_busy;
            plan.failures = 0;
        }
    }

    /// Does this after so much time if it isn't due before.
    fn hasten(&mut self, task: Task, wait: Duration) {
        if let Some(plan) = self.tasks.get_mut(&task) {
            plan.due = plan.due.min(Instant::now() + wait);
        }
    }

    fn settle(&mut self, task: Task) {
        self.settle_for(task, task.pause());
    }

    fn settle_for(&mut self, task: Task, seconds: u32) {
        let pause = self.setup.pace.second * seconds;
        if let Some(plan) = self.tasks.get_mut(&task) {
            let is_again = std::mem::take(&mut plan.is_again);
            let pause = if is_again { Duration::ZERO } else { pause };
            plan.due = Instant::now() + pause;
            plan.is_busy = false;
            plan.failures = 0;
        }
    }

    fn fail(&mut self, task: Task, failure: &Failure) {
        let second = self.setup.pace.second;
        if let Some(plan) = self.tasks.get_mut(&task) {
            plan.failures += 1;
            let wait = 2_u32.saturating_pow(plan.failures).min(60);
            plan.due = Instant::now() + second * wait.max(task.pause().min(60));
            plan.is_busy = false;
            plan.is_again = false;
        }
        // Whether that was about this request or about everything.
        if failure.is_general() && self.phase == Phase::Up {
            self.hurry(&[Task::Probe]);
        }
    }

    /// Asks the broker on another thread. The answer is dropped if the connection changes.
    fn work<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Client) -> Result<T, Failure> + Send + 'static,
        then: impl FnOnce(&mut Self, Result<T, Failure>) + Send + 'static,
    ) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let (inbox, epoch) = (self.inbox.clone(), self.epoch);
        self.readers.run(move || {
            let result = catch_unwind(AssertUnwindSafe(|| job(&client)));
            let result = result.unwrap_or(Err(Failure::Strange(0)));
            let then: Then = Box::new(move |core| then(core, result));
            let _ = inbox.send(Input::Done(epoch, then));
        });
    }

    /// The same for something that is done again and again.
    fn ask<T: Send + 'static>(
        &self,
        task: Task,
        job: impl FnOnce(&Client) -> Result<T, Failure> + Send + 'static,
        then: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        self.work(job, move |core, result| match result {
            Ok(value) => {
                core.settle(task);
                then(core, value);
            }
            Err(failure) => core.fail(task, &failure),
        });
    }

    /// The same about the account on screen.
    fn ask_here(&mut self, task: Task, reading: fn(&Self, i64) -> Reading) {
        match self.account {
            Some(account) => self.ask(task, reading(self, account), |core, then| then(core)),
            None => self.settle(task),
        }
    }

    /// Sends an order or a rule that is in the journal. `then` always gets to know what came
    /// of it.
    fn dispatch(
        &mut self,
        client: Arc<Client>,
        call: Call,
        id: &'static str,
        then: impl FnOnce(&mut Self, Outcome) + Send + 'static,
    ) {
        let (halts, inbox) = (self.halts.clone(), self.inbox.clone());
        let (start, before) = (Start::now(), halts.load(Ordering::SeqCst));
        self.sending += 1;
        self.traders.run(move || {
            let still = || halts.load(Ordering::SeqCst) == before;
            let job = || deliver(&client, &call, id, start, &still);
            let outcome = catch_unwind(AssertUnwindSafe(job));
            // It may have left before whatever went wrong.
            let outcome = outcome.unwrap_or(Outcome::Unknown);
            let then: Then = Box::new(move |core| {
                core.sending = core.sending.saturating_sub(1);
                then(core, outcome);
            });
            let _ = inbox.send(Input::Always(then));
        });
    }

    /// Cancels or deletes something at the broker. `then` always gets to know what came of it.
    fn undo(
        &mut self,
        client: Arc<Client>,
        job: impl FnOnce(&Client) -> Parting + Send + 'static,
        then: impl FnOnce(&mut Self, Parting) + Send + 'static,
    ) {
        let inbox = self.inbox.clone();
        self.sending += 1;
        self.traders.run(move || {
            let parting = catch_unwind(AssertUnwindSafe(|| job(&client)));
            let parting = parting.unwrap_or(Undone::Failed(Failure::Strange(0)).into());
            let then: Then = Box::new(move |core| {
                core.sending = core.sending.saturating_sub(1);
                then(core, parting);
            });
            let _ = inbox.send(Input::Always(then));
        });
    }

    fn finish(mut self, inbox: &Receiver<Input>) {
        // Nothing new leaves, and nothing is repeated.
        self.halts.fetch_add(1, Ordering::SeqCst);
        let end = Instant::now() + LAST_WAIT;
        while self.sending > 0 {
            let left = end.saturating_duration_since(Instant::now());
            match inbox.recv_timeout(left) {
                Ok(Input::Always(then)) => self.guard(|core| then(core)),
                Ok(_) => {}
                // The journal says that it may exist, and the next start looks for it.
                Err(_) => break,
            }
        }
        // With the last prices.
        self.stale.ledger = true;
        self.guard(Self::show);
        self.guard(Self::speak);
        self.socket = None;
        if let Some(client) = self.client.take() {
            client.close();
        }
    }

    fn tell(&self, event: Event) {
        (self.emit)(event);
    }

    /// Something for the user to read. It waits until the screen has what it speaks of.
    fn say(&self, tone: Tone, title: &str, detail: &str) {
        self.words.borrow_mut().push(Event::Message {
            tone,
            title: title.into(),
            detail: detail.into(),
        });
    }

    fn speak(&mut self) {
        for word in self.words.take() {
            self.tell(word);
        }
    }

    fn done(&self, title: &str, detail: &str) {
        self.say(Tone::Done, title, detail);
    }

    fn inform(&self, title: &str, detail: &str) {
        self.say(Tone::Info, title, detail);
    }

    fn problem(&self, title: &str, detail: &str) {
        self.say(Tone::Problem, title, detail);
    }

    /// Korean time, by the clock of the broker if there is one.
    fn now(&self) -> Time {
        self.client.as_ref().map_or_else(sample::now, |c| c.now())
    }

    /// The client as long as there is a connection.
    fn connected_client(&self) -> Option<Arc<Client>> {
        let client = self.client.as_ref();
        client.filter(|_| self.phase == Phase::Up).cloned()
    }

    /// The one that belongs to the prices of now.
    fn ledger(&self) -> &Ledger {
        if self.is_sample {
            &self.samples
        } else {
            &self.paper
        }
    }

    /// The same to change it, next to everything else that is needed for that.
    fn paper_parts(&mut self) -> (&mut Ledger, &Market, &mut Stale) {
        let ledger = if self.is_sample {
            &mut self.samples
        } else {
            &mut self.paper
        };
        (ledger, &self.market, &mut self.stale)
    }

    fn keep_ledger(&mut self) {
        if std::mem::take(&mut self.stale.ledger) {
            let name = if self.is_sample { SAMPLES } else { PAPER };
            self.save(name, self.ledger());
        }
    }

    /// Tells the screen what is new.
    fn show(&mut self) {
        self.keep_ledger();
        if self.quoted.elapsed() >= CALM {
            self.quoted = Instant::now();
            self.show_market();
        }
        if self.stale.orders || self.stale.rules {
            let elsewhere = self.elsewhere();
            if self.shown.elsewhere.as_ref() != Some(&elsewhere) {
                self.shown.elsewhere = Some(elsewhere.clone());
                self.tell(Event::Elsewhere(elsewhere));
            }
        }
        if std::mem::take(&mut self.stale.orders) {
            let orders = self.all_orders();
            if self.shown.orders.as_ref() != Some(&orders) {
                self.shown.orders = Some(orders.clone());
                self.tell(Event::Orders(orders));
            }
        }
        if std::mem::take(&mut self.stale.rules) {
            let rules = self.all_rules();
            if self.shown.rules.as_ref() != Some(&rules) {
                self.shown.rules = Some(rules.clone());
                self.tell(Event::Rules(rules));
            }
        }
        if std::mem::take(&mut self.stale.real)
            && let Some(portfolio) = self.real_portfolio()
            && !self.is_told(self.shown.real.as_ref(), &portfolio)
        {
            self.shown.real = Some(portfolio.clone());
            self.tell(Event::Portfolio(portfolio));
        }
        // The screen shows the one on paper as long as it doesn't know the real one.
        let has_paper = self.setup.trades || self.is_sample;
        if self.stale.paper && has_paper && !self.expects_account() {
            self.stale.paper = false;
            let portfolio = self.paper_portfolio();
            if !self.is_told(self.shown.paper.as_ref(), &portfolio) {
                self.shown.paper = Some(portfolio.clone());
                self.tell(Event::Portfolio(portfolio));
            }
        }
    }

    /// Whether the screen has the same already, or only a little older. It says how old the
    /// amounts are, so it has to hear of them now and then even if they stay as they are.
    fn is_told(&self, old: Option<&Portfolio>, new: &Portfolio) -> bool {
        let most = self.setup.pace.second * RENEWAL;
        let is_recent = |old: &Portfolio| match (old.at, new.at) {
            (Some(old), Some(new)) => (new - old).to_std().is_ok_and(|age| age < most),
            (old, new) => old == new,
        };
        old.is_some_and(is_recent) && is_same(old, new)
    }

    fn expects_account(&self) -> bool {
        match self.phase {
            _ if self.is_sample => false,
            Phase::Connecting => self.shown.real.is_none(),
            Phase::Up => self.account.is_some() && !self.real.is_known,
            Phase::Idle | Phase::Down => false,
        }
    }
}

/// Whether only the time is different.
fn is_same(old: Option<&Portfolio>, new: &Portfolio) -> bool {
    old.is_some_and(|old| {
        let new = Portfolio {
            at: old.at,
            ..new.clone()
        };
        *old == new
    })
}
