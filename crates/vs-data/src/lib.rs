//! News, filings and figures of companies.
//!
//! [`Research`] does all of it in threads of its own and tells the outcome with events.

mod census;
mod ciks;
mod company;
mod dart;
mod document;
mod economy;
mod english;
mod fund;
mod http;
mod instance;
mod news;
mod newsroom;
mod quarterly;
mod sec;
pub mod statements;
mod subject;
mod update;
mod xbrl;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

use vs_core::{Command, Event, Filing, Link, Listed, Secret, Source, Symbol, tr};

pub type Emit = Arc<dyn Fn(Event) + Send + Sync>;
/// Keeps the key of a source in a safe place, or forgets it.
pub type KeepKey = Box<dyn Fn(Source, Option<&Secret>) -> Result<(), String> + Send>;

pub struct Settings {
    /// For caches and the contact address. Nothing secret.
    pub dir: PathBuf,
    pub dart_key: Option<Secret>,
    /// The token of Tiingo.
    pub fund_key: Option<Secret>,
    pub keep_key: KeepKey,
    /// The file of the app, which an update replaces. `None` for a build that doesn't.
    pub exe: Option<PathBuf>,
}

enum Input {
    Command(Command),
    /// What the broker said.
    Seen(Event),
    /// What the page of a stock knows about the company, which may be newer than what all are
    /// compared by.
    Measured(Symbol, census::Measured),
    /// Asks for the text of a filing, up to a number of letters.
    Read(Box<Filing>, usize, Sender<Result<String, String>>),
}

/// Ends its threads when dropped.
pub struct Research {
    company: Sender<Input>,
    news: Sender<Input>,
    economy: Sender<Input>,
    census: Sender<Input>,
    update: Sender<Command>,
}

impl Research {
    pub fn start(settings: Settings, emit: Emit) -> Self {
        let cache = company::Cache::new(&settings.dir);
        let (update, inbox) = channel();
        if let Some(exe) = settings.exe.clone() {
            let teller = emit.clone();
            std::thread::spawn(move || update::run(&exe, &inbox, &teller));
        }
        let (census, inbox) = channel();
        let (setup, teller) = (census::Setup::of(&settings), emit.clone());
        std::thread::spawn(move || census::run(setup, &inbox, &teller));
        let (company, inbox) = channel();
        let (teller, others) = (emit.clone(), census.clone());
        std::thread::spawn(move || company::run(settings, &inbox, &others, &teller));
        let (news, inbox) = channel();
        let teller = emit.clone();
        std::thread::spawn(move || newsroom::run(&inbox, &teller));
        let (economy, inbox) = channel();
        std::thread::spawn(move || economy::run(&cache, &inbox, &emit));
        Self {
            company,
            news,
            economy,
            census,
            update,
        }
    }

    /// Ignores what isn't about research.
    pub fn send(&self, command: &Command) {
        let (company, news) = match command {
            Command::Open(_) | Command::Refresh => (true, true),
            Command::SaveDartKey(_)
            | Command::DeleteDartKey
            | Command::SaveFundKey(_)
            | Command::DeleteFundKey
            | Command::SetSecContact(_)
            | Command::LoadPayouts(_)
            | Command::LoadIncome(_) => (true, false),
            _ => (false, false),
        };
        if matches!(
            command,
            Command::SaveDartKey(_) | Command::DeleteDartKey | Command::SetSecContact(_)
        ) {
            let _ = self.census.send(Input::Command(command.clone()));
        }
        if matches!(command, Command::LookForUpdate | Command::InstallUpdate) {
            let _ = self.update.send(command.clone());
        }
        if *command == Command::Refresh {
            let _ = self.economy.send(Input::Command(Command::Refresh));
        }
        if company {
            let _ = self.company.send(Input::Command(command.clone()));
        }
        if news {
            let _ = self.news.send(Input::Command(command.clone()));
        }
    }

    /// The text of a filing, for the assistant, with at most about so many letters. Waits for
    /// the network.
    pub fn read_filing(&self, filing: &Filing, most: usize) -> Result<String, String> {
        let (sender, answer) = channel();
        let _ = self
            .company
            .send(Input::Read(Box::new(filing.clone()), most, sender));
        // The thread may be busy with the figures of another company.
        let waited = answer.recv_timeout(std::time::Duration::from_secs(120));
        waited.unwrap_or_else(|_| Err(tr!("공시 원문을 제시간에 받지 못했습니다.").into()))
    }

    /// Takes what the broker says: names, prices and which stocks count.
    pub fn observe(&self, event: &Event) {
        let is_connected = matches!(event, Event::Link(Source::Toss, Link::Connected));
        if is_connected || matches!(event, Event::Listed(..)) {
            let _ = self.census.send(Input::Seen(event.clone()));
        }
        if let Event::Listed(all, _) = event {
            // The page of one of these needs both. Others tell how many shares there are in all.
            let is_wanted = |stock: &&Listed| company::BERKSHIRE.contains(&stock.symbol.as_str());
            let both = all.iter().filter(is_wanted).cloned().collect();
            let both = Event::Listed(both, None);
            let _ = self.company.send(Input::Seen(both));
        }
        let (company, news) = match event {
            Event::Stock(_) => (true, true),
            Event::Quote(_) => (true, false),
            Event::Portfolio(_) | Event::NoAccount | Event::Watched(_) | Event::Notable(_) => {
                (false, true)
            }
            _ => (false, false),
        };
        if company {
            let _ = self.company.send(Input::Seen(event.clone()));
        }
        if news {
            let _ = self.news.send(Input::Seen(event.clone()));
        }
    }
}
