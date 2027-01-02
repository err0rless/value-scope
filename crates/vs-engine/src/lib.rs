//! Joins the broker and the research into the one service behind the screen.

mod merge;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use vs_ai::Assistant;
use vs_core::{Command, Event, Service, tr};
use vs_data::{Emit, Research, Settings};

use merge::Merge;

/// Takes the commands for the broker.
pub type Trade = Box<dyn Fn(Command)>;

pub struct Engine {
    trade: Trade,
    research: Arc<Research>,
    teller: Arc<Teller>,
    events: Receiver<Event>,
}

impl Engine {
    /// `broker` gets where to send its events and returns where to send commands. `wake`
    /// is called for every event, so that the screen looks.
    pub fn start(
        settings: Settings,
        broker: impl FnOnce(Emit) -> Trade,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (sender, events) = channel();
        let wake = Arc::new(wake);
        // The assistant reads filings through the research, which starts after it.
        let library: Arc<OnceLock<Weak<Research>>> = Arc::default();
        let assistant = {
            let (library, sender, wake) = (library.clone(), sender.clone(), wake.clone());
            Assistant::start(
                settings.dir.clone(),
                Arc::new(move |filing, most| {
                    let research = library.get().and_then(Weak::upgrade);
                    let research = research.ok_or(tr!("앱을 시작하는 중입니다."))?;
                    research.read_filing(filing, most)
                }),
                Arc::new(move |event| {
                    let _ = sender.send(event);
                    wake();
                }),
            )
        };
        let teller = Arc::new(Teller {
            merge: Mutex::default(),
            assistant,
            sender,
            wake,
        });
        let tell = teller.clone();
        let research = Arc::new(Research::start(
            settings,
            Arc::new(move |event| tell.tell(event, Merge::research)),
        ));
        let _ = library.set(Arc::downgrade(&research));
        let (observer, tell) = (research.clone(), teller.clone());
        let trade = broker(Arc::new(move |event| {
            observer.observe(&event);
            tell.tell(event, Merge::broker);
        }));
        Self {
            trade,
            research,
            teller,
            events,
        }
    }
}

impl Drop for Engine {
    /// The threads of the research hold the teller longer than this, and the tools of the
    /// assistant would go on without the app.
    fn drop(&mut self) {
        self.teller.assistant.close();
    }
}

struct Teller {
    merge: Mutex<Merge>,
    /// Sees what the screen sees, and nothing of it goes back to the broker.
    assistant: Assistant,
    sender: Sender<Event>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Teller {
    fn tell(&self, event: Event, merged: fn(&mut Merge, Event) -> Vec<Event>) {
        {
            // Sent under the lock, so that what was merged later also arrives later.
            let mut merge = self.merge.lock().unwrap_or_else(|e| e.into_inner());
            for event in merged(&mut merge, event) {
                self.assistant.observe(&event);
                // Nobody listens any more when the app closes.
                let _ = self.sender.send(event);
            }
        }
        (self.wake)();
    }
}

impl Service for Engine {
    fn send(&self, command: Command) {
        if self.teller.assistant.send(&command) {
            return;
        }
        self.research.send(&command);
        if !matches!(
            command,
            Command::SaveDartKey(_)
                | Command::DeleteDartKey
                | Command::SaveFundKey(_)
                | Command::DeleteFundKey
                | Command::SetSecContact(_)
                | Command::LoadPayouts(_)
                | Command::LookForUpdate
                | Command::InstallUpdate
        ) {
            (self.trade)(command);
        }
    }

    fn poll(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use vs_core::{AiState, AiTask, Symbol, sample};

    use super::*;

    #[test]
    fn commands_reach_the_right_side_and_everything_ends() {
        let dir = std::env::temp_dir().join(format!("value-scope-engine-{}", std::process::id()));
        let settings = Settings {
            dir: dir.clone(),
            dart_key: None,
            fund_key: None,
            keep_key: Box::new(|_, _| Ok(())),
            exe: None,
        };
        let got = Arc::new(Mutex::new(Vec::new()));
        let (seen, kept) = (got.clone(), Arc::new(Mutex::new(None)));
        let alive = Arc::downgrade(&kept);
        let engine = Engine::start(
            settings,
            move |emit| {
                let quote = sample::quote(&sample::stocks()[0].symbol).unwrap();
                emit(Event::Quote(quote));
                *kept.lock().unwrap() = Some(emit);
                // Dropped together with the broker.
                Box::new(move |command| {
                    let _ = &kept;
                    seen.lock().unwrap().push(command);
                })
            },
            || {},
        );
        let sorted = Command::SortWatched(vec![Symbol::new("NVDA"), Symbol::new("005930")]);
        engine.send(Command::StopAll);
        engine.send(Command::InstallUpdate);
        engine.send(Command::SaveDartKey(vs_core::Secret("x".into())));
        engine.send(Command::AskAi(1, AiTask::Briefing));
        engine.send(sorted.clone());
        // Neither a key for somebody else nor a question nor an update is any business of the broker.
        assert_eq!(*got.lock().unwrap(), [Command::StopAll, sorted]);
        let started = Instant::now();
        let (mut has_quote, mut has_answer) = (false, false);
        while !(has_quote && has_answer) {
            assert!(started.elapsed() < Duration::from_secs(30));
            for event in engine.poll() {
                has_quote |= matches!(event, Event::Quote(_));
                // It is off.
                has_answer |=
                    matches!(event, Event::Ai(job) if matches!(job.state, AiState::Failed(_)));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(engine);
        assert!(alive.upgrade().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// What the assistant says about a company, with its newest reports:
    /// `VS_SEC_CONTACT=… VS_STOCKS=C VS_MODEL=claude-opus-5-6 cargo test -p vs-engine companies_are -- --ignored --nocapture`
    #[test]
    #[ignore = "uses the internet and the real tools"]
    fn companies_are_explained() {
        let var = |name| std::env::var(name).unwrap();
        let dir = std::env::temp_dir().join(format!("value-scope-co-{}", std::process::id()));
        let settings = Settings {
            dir: dir.clone(),
            dart_key: None,
            fund_key: None,
            keep_key: Box::new(|_, _| Ok(())),
            exe: None,
        };
        let engine = Engine::start(settings, |_| Box::new(|_| {}), || {});
        let symbol = Symbol::new(var("VS_STOCKS"));
        engine.send(Command::SetSecContact(var("VS_SEC_CONTACT")));
        engine.send(Command::SetAi(vs_core::AiSettings {
            tool: Some(vs_core::AiTool::Claude),
            shares_amounts: false,
            untrained: None,
        }));
        engine.send(Command::Open(symbol.clone()));
        let started = Instant::now();
        let mut store = vs_core::Store::default();
        let mut is_asked = false;
        let answer = loop {
            assert!(started.elapsed() < Duration::from_secs(400), "too slow");
            for event in engine.poll() {
                store.apply(event);
            }
            let models = store.ai_models.get(&vs_core::AiTool::Claude);
            let has_models = models.is_some_and(|models| !models.all.is_empty());
            if !is_asked && has_models && store.filings.contains_key(&symbol) {
                is_asked = true;
                engine.send(Command::SetAiModel(
                    vs_core::AiTool::Claude,
                    var("VS_MODEL"),
                ));
                engine.send(Command::AskAi(1, AiTask::Company(symbol.clone())));
            }
            match store.ai_jobs.first().map(|job| job.state.clone()) {
                Some(AiState::Done(answer)) => break answer,
                Some(AiState::Failed(why)) => panic!("{why}"),
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        let points = answer.sections.iter().flat_map(|section| &section.points);
        let bare = points.clone().filter(|point| point.sources.is_empty());
        println!(
            "{:?} {:?}\n{}",
            started.elapsed(),
            answer.model,
            answer.summary
        );
        for section in &answer.sections {
            println!("# {}", section.title);
            for point in &section.points {
                println!("- {} {:?}", point.text, point.sources);
            }
        }
        for (i, source) in answer.sources.iter().enumerate().take(6) {
            println!("[{i}] {}", source.title);
        }
        println!(
            "{} points, {} without a source",
            points.count(),
            bare.count()
        );
        drop(engine);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// From the SEC to an answer in Korean. Both tools use the plan of whoever runs it, and
    /// `VS_SEC_CONTACT` is the address the SEC asks for:
    /// `cargo test -p vs-engine american -- --ignored --nocapture`
    #[test]
    #[ignore = "uses the internet and the real tools"]
    fn american_filings_are_explained() {
        let contact = std::env::var("VS_SEC_CONTACT").unwrap();
        let stocks = std::env::var("VS_STOCKS").unwrap_or("AAPL NVDA KULR".into());
        let dir = std::env::temp_dir().join(format!("value-scope-us-{}", std::process::id()));
        let settings = Settings {
            dir: dir.clone(),
            dart_key: None,
            fund_key: None,
            keep_key: Box::new(|_, _| Ok(())),
            exe: None,
        };
        let engine = Engine::start(settings, |_| Box::new(|_| {}), || {});
        engine.send(Command::SetSecContact(contact));
        let wait = |done: &mut dyn FnMut(Event) -> bool| {
            let started = Instant::now();
            loop {
                assert!(started.elapsed() < Duration::from_secs(240), "too slow");
                // Not `any`, which would drop the events after the one it looks for.
                let is_done = engine.poll().into_iter().fold(false, |d, e| done(e) || d);
                if is_done {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let mut asked = Vec::new();
        for symbol in stocks.split(' ').map(Symbol::new) {
            engine.send(Command::Open(symbol.clone()));
            let mut found = Vec::new();
            wait(&mut |event| match event {
                Event::Filings(of, filings) if of == symbol => {
                    found = filings;
                    true
                }
                _ => false,
            });
            println!("{symbol}: {} filings", found.len());
            for forms in [&["10-Q", "10-K"][..], &["8-K", "6-K"]] {
                let is_wanted = |f: &&vs_core::Filing| {
                    let form = f.form.as_deref().unwrap_or_default();
                    forms.contains(&form)
                };
                if let Some(filing) = found.iter().find(is_wanted) {
                    println!("  {:?} {} {}", filing.form, filing.date, filing.title);
                    asked.push((symbol.clone(), filing.id.clone()));
                }
            }
        }
        assert!(!asked.is_empty());
        let mut failed = 0;
        for (n, tool) in vs_core::AiTool::ALL.into_iter().enumerate() {
            engine.send(Command::SetAi(vs_core::AiSettings {
                tool: Some(tool),
                shares_amounts: false,
                untrained: None,
            }));
            let started = Instant::now();
            let jobs: Vec<_> = (n as u64 * 100..).zip(&asked).collect();
            // More at once are refused.
            for jobs in jobs.chunks(3) {
                for (id, (symbol, filing)) in jobs {
                    let task = AiTask::Filing(symbol.clone(), filing.clone());
                    engine.send(Command::AskAi(*id, task));
                }
                let mut left = jobs.len();
                wait(&mut |event| {
                    if let Event::Ai(job) = event
                        && job.state != AiState::Working
                    {
                        println!("{tool:?} {:?} {job:#?}", started.elapsed());
                        failed += usize::from(!matches!(job.state, AiState::Done(_)));
                        left -= 1;
                    }
                    left == 0
                });
                // The last one has to sign off.
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        drop(engine);
        let _ = std::fs::remove_dir_all(dir);
        assert_eq!(failed, 0);
    }
}
