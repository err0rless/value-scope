//! The connection: keys, the account, and what happens when one of them changes.

use std::sync::Arc;
use std::time::Instant;

use vs_core::{Account, Event, Link, Phrase, Secret, Source, TradeMode, phrase, tr, trf};

use super::{Core, Input, Market, Phase, Real, Shown, Task};
use crate::client::{Call, Client, Keys};
use crate::failure::Failure;
use crate::limiter::Group;
use crate::socket::{News, Socket, Topics};
use crate::{vault, wire};

const ANOTHER: Phrase = phrase!("ValueScope가 이미 실행 중입니다. 먼저 연 창을 사용해 주세요.",);
const BUSY: Phrase =
    phrase!("토스증권으로 보낸 주문을 아직 처리하고 있습니다. 잠시 후 다시 시도해 주세요.",);
/// Seconds between attempts to connect again.
const PAUSES: [u32; 4] = [5, 10, 30, 60];
/// As only the user can allow an address, asking often is of no use.
const ADDRESS_PAUSE: u32 = 300;

impl Core {
    fn set_link(&mut self, link: Link) {
        if self.link.as_ref() != Some(&link) {
            self.link = Some(link.clone());
            self.tell(Event::Link(Source::Toss, link));
        }
    }

    fn stored(&self) -> Option<Keys> {
        Keys::split(&vault::get(&self.setup.vault)?)
    }

    pub(super) fn connect_stored(&mut self) {
        if self.lock.is_none() {
            return self.enter_samples(Link::Failed(ANOTHER.into()));
        }
        match self.stored() {
            Some(keys) => {
                self.enter_live();
                self.connect(keys);
            }
            None => self.enter_samples(Link::Missing),
        }
    }

    fn connect(&mut self, keys: Keys) {
        self.leave();
        let addresses = self.setup.addresses.clone();
        let client = addresses.and_then(|a| Client::new(a, keys, self.setup.pace.clone()));
        let Some(client) = client else {
            let why = tr!("이 프로그램은 토스증권에 연결하지 않습니다.");
            return self.set_link(Link::Failed(why.into()));
        };
        self.client = Some(Arc::new(client));
        self.phase = Phase::Connecting;
        self.set_link(Link::Connecting);
        self.hurry(&[Task::Probe]);
    }

    /// Ends the connection.
    fn leave(&mut self) {
        self.drop_answers();
        self.line += 1;
        self.socket = None;
        self.heard = None;
        self.phase = Phase::Idle;
        if let Some(client) = self.client.take() {
            client.close();
        }
    }

    /// Nothing comes back of what was asked for until now, so it may all be asked for again.
    fn drop_answers(&mut self) {
        self.epoch += 1;
        self.tasks.clear();
        self.desk.void();
        self.market.forget_questions();
        self.details.forget_questions();
        self.income = Default::default();
    }

    /// Made-up prices, and made-up money that only belongs to them.
    fn enter_samples(&mut self, link: Link) {
        self.leave();
        self.keep_ledger();
        self.is_sample = true;
        self.go_paper();
        self.accounts.clear();
        self.account = None;
        self.real = Real::default();
        self.canceling.clear();
        self.forget_registry();
        self.tell(Event::NoAccount);
        self.set_link(link);
        self.change_world();
        self.show_samples();
    }

    /// From now on nothing on screen is made up any more.
    fn enter_live(&mut self) {
        self.keep_ledger();
        self.is_sample = false;
        // Who buys and sells doesn't say of itself that it is made up.
        for (symbol, _) in std::mem::take(&mut self.market.samples) {
            self.tell(Event::Flows(symbol, Vec::new()));
        }
        self.change_world();
        // That ends what is held in the samples, too. Nothing else would take its place as long as
        // the account can't be read and nobody trades on paper.
        self.tell(Event::NoAccount);
        self.tell(Event::Indicators(Vec::new()));
        self.tell(Event::Notable(Vec::new()));
        self.tell_watched();
        self.load_directory();
    }

    /// Nothing that was known is true any more, except which stock is on screen.
    fn change_world(&mut self) {
        let open = self.market.open.take();
        self.market = Market::default();
        self.market.open = open;
        self.shown = Shown::default();
        self.tell(Event::Hours(Vec::new()));
        self.stale.orders = true;
        self.stale.rules = true;
        self.stale.paper = true;
    }

    /// Why keys and accounts can't be changed now.
    fn hindrance(&self) -> Option<&'static str> {
        if self.lock.is_none() {
            return Some(ANOTHER.get());
        }
        (self.sending > 0).then_some(BUSY.get())
    }

    pub(super) fn try_keys(&mut self, id: &Secret, secret: &Secret) {
        const TITLE: Phrase = phrase!("키를 저장하지 않음");
        if let Some(why) = self.hindrance() {
            return self.problem(&TITLE, why);
        }
        let keys = Keys::new(id, secret);
        if !keys.is_plausible() {
            let why = tr!("client_id와 client_secret을 빠짐없이 붙여 넣어 주세요.");
            return self.problem(&TITLE, why);
        }
        // They may belong to another account.
        self.go_paper();
        self.trial = Some(keys.clone());
        // Also if it is the same key again: its new token ends the one before.
        self.connect(keys);
    }

    pub(super) fn forget_keys(&mut self) {
        if let Some(why) = self.hindrance() {
            return self.problem(tr!("키를 삭제하지 않음"), why);
        }
        if let Err(why) = vault::delete(&self.setup.vault) {
            return self.problem(tr!("키를 삭제하지 못함"), &why);
        }
        self.trial = None;
        let orders = self.journal.open_orders(self.now()).count();
        let rules = self.open_rules().count();
        self.enter_samples(Link::Missing);
        let left = [
            (tr!("미체결 주문" as count), orders, tr!("건" as count)),
            (tr!("규칙" as count), rules, tr!("개" as count)),
        ];
        let left = left.iter().filter(|(_, count, _)| *count > 0);
        let left: Vec<String> = left
            .map(|(what, count, unit)| format!("{what} {count}{unit}"))
            .collect();
        if !left.is_empty() {
            let text = trf!(
                "{}. 키를 삭제해도 토스증권에서 계속 작동합니다. 멈추려면 토스증권 앱에서 취소해 \
                 주세요.",
                left.join(", ")
            );
            self.problem(tr!("실거래가 남아 있음"), &text);
        }
    }

    pub(super) fn reconnect(&mut self) {
        const TITLE: Phrase = phrase!("다시 연결하지 않음");
        if let Some(why) = self.hindrance() {
            return self.problem(&TITLE, why);
        }
        match self.trial.clone().or_else(|| self.stored()) {
            Some(keys) => self.connect(keys),
            None => self.problem(&TITLE, tr!("설정에서 토스증권 키를 먼저 입력해 주세요.")),
        }
    }

    pub(super) fn probe(&mut self) {
        let call = Call::get(Group::Account, "/api/v1/accounts");
        self.work(
            move |client| client.read(&call).map(|v| wire::accounts(&v)),
            |core, accounts| match accounts {
                Ok(accounts) => core.come_up(accounts),
                Err(failure) => core.go_down(&failure),
            },
        );
    }

    fn come_up(&mut self, accounts: Vec<Account>) {
        self.settle(Task::Probe);
        if let Some(keys) = self.trial.take()
            && let Err(why) = vault::set(&self.setup.vault, &keys.joined())
        {
            let text = trf!("{why} 앱을 다시 열면 키를 다시 입력해야 합니다.");
            self.problem(tr!("키를 저장하지 못함"), &text);
        }
        if self.is_sample {
            self.enter_live();
        }
        self.journal.date_gap(self.now());
        self.journal.give_up(self.now());
        let was_up = self.phase == Phase::Up;
        self.phase = Phase::Up;
        self.set_link(Link::Connected);
        self.take_accounts(accounts);
        // By the clock of the broker there may be orders that seemed to be over.
        self.tell_unstopped();
        if !was_up {
            self.hurry(&Task::ALL[1..]);
            self.listen();
        }
    }

    fn go_down(&mut self, failure: &Failure) {
        let text = failure.text();
        if self.trial.is_some() {
            let stored = self.stored();
            if stored.is_some() || failure.is_lasting() {
                self.trial = None;
                self.problem(tr!("키를 저장하지 않음"), &text);
                return match stored {
                    Some(keys) => self.connect(keys),
                    None => {
                        self.leave();
                        self.set_link(Link::Failed(text));
                    }
                };
            }
            if self.phase == Phase::Connecting {
                let text = trf!("{text} 연결되면 키를 저장합니다.");
                self.problem(tr!("아직 연결하지 못함"), &text);
            }
        }
        self.phase = Phase::Down;
        self.stale.paper = true;
        self.set_link(Link::Failed(text));
        if failure.is_lasting() {
            // Until the user does something about it.
            self.tasks.remove(&Task::Probe);
            self.line += 1;
            self.socket = None;
            if self.mode == TradeMode::Live {
                self.go_paper();
                let text = tr!("토스증권 연결이 끊겨 모의투자로 전환했습니다.");
                self.problem(tr!("실거래 모드 꺼짐"), text);
            }
            return;
        }
        let second = self.setup.pace.second;
        if let Some(plan) = self.tasks.get_mut(&Task::Probe) {
            let is_address = failure.is("access_denied") || failure.is("ip-not-allowed");
            let pause = match is_address {
                true => ADDRESS_PAUSE,
                false => PAUSES[(plan.failures as usize).min(PAUSES.len() - 1)],
            };
            plan.failures += 1;
            plan.is_busy = false;
            plan.is_again = false;
            plan.due = Instant::now() + second * pause;
        }
    }

    fn take_accounts(&mut self, accounts: Vec<Account>) {
        if self.accounts == accounts && !accounts.is_empty() {
            return;
        }
        if accounts.is_empty() {
            let text = tr!(
                "연결되었지만 사용할 수 있는 계좌가 없습니다. 토스증권 앱에서 종합매매 \
                        계좌를 확인해 주세요."
            );
            self.problem(tr!("계좌 없음"), text);
        }
        let is_known = |id: &i64| accounts.iter().any(|a| a.id == *id);
        let usual = accounts.iter().find(|a| a.kind == wire::BROKERAGE.get());
        let chosen = self.settings.account.filter(is_known);
        let chosen = chosen.or(usual.or(accounts.first()).map(|a| a.id));
        // With other keys the same id can stand for the account of somebody else.
        let number = |accounts: &[Account], id: Option<i64>| {
            let account = accounts.iter().find(|a| Some(a.id) == id);
            account.map(|a| (a.id, a.label.clone()))
        };
        let is_same = number(&self.accounts, self.account) == number(&accounts, chosen);
        self.accounts = accounts;
        if self.account.is_some() && !is_same {
            self.change_account(chosen);
        } else {
            self.account = chosen;
            self.stale.orders = true;
            self.stale.rules = true;
            self.tell(Event::Accounts(self.accounts.clone(), chosen));
        }
    }

    pub(super) fn select_account(&mut self, id: i64) {
        const TITLE: Phrase = phrase!("계좌를 바꾸지 않음");
        if self.account == Some(id) {
            return;
        }
        if let Some(why) = self.hindrance() {
            return self.problem(&TITLE, why);
        }
        if !self.accounts.iter().any(|a| a.id == id) {
            return self.problem(&TITLE, tr!("없는 계좌입니다. 다시 연결해 주세요."));
        }
        self.settings.account = Some(id);
        self.save_settings();
        self.change_account(Some(id));
    }

    /// What is on screen of the account before is forgotten, and no order meant for it is sent.
    fn change_account(&mut self, account: Option<i64>) {
        self.account = account;
        if self.mode == TradeMode::Live {
            self.go_paper();
            self.inform(
                tr!("실거래 모드 꺼짐"),
                tr!("계좌가 바뀌어 모의투자로 전환했습니다."),
            );
        }
        self.drop_answers();
        self.real = Real::default();
        self.forget_registry();
        self.shown.real = None;
        self.stale.orders = true;
        self.stale.rules = true;
        self.tell(Event::NoAccount);
        self.tell(Event::Accounts(self.accounts.clone(), account));
        self.hurry(&Task::ALL);
        self.follow();
    }

    /// Opens the connection for prices.
    fn listen(&mut self) {
        let Some(client) = self.client.clone() else {
            return;
        };
        self.line += 1;
        self.heard = None;
        let (inbox, line) = (self.inbox.clone(), self.line);
        let socket = Socket::open(client, move |news| {
            let _ = inbox.send(Input::Live(line, news));
        });
        self.socket = Some(socket);
        self.follow();
    }

    /// Says what the socket should tell about.
    pub(super) fn follow(&self) {
        if let Some(socket) = &self.socket {
            socket.follow(Topics {
                symbol: self.market.open.clone(),
                account: self.account,
            });
        }
    }

    pub(super) fn hear(&mut self, news: News) {
        match news {
            News::Up(topics) => {
                self.heard = Some((topics, Instant::now()));
                // Whatever has happened before isn't told.
                self.hurry(&[Task::Prices, Task::Book, Task::Orders, Task::Conditionals]);
                if self.phase == Phase::Down {
                    self.hurry(&[Task::Probe]);
                }
            }
            News::Down => {
                self.heard = None;
                self.hurry(&[Task::Book]);
            }
            News::Price(symbol, price, at) => self.see(&symbol, price, at),
            News::Book(book) => self.see_book(book, None),
            News::Order => self.hurry(&[Task::Orders, Task::Holdings, Task::Cash]),
            News::Rule => self.hurry(&[Task::Conditionals, Task::Orders]),
        }
    }

    pub(super) fn save_settings(&self) {
        self.save(super::SETTINGS, &self.settings);
    }
}
