//! Joins the broker and the research into the one service behind the screen.

mod merge;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use vs_ai::Assistant;
use vs_core::{Command, Event, Service};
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
                Arc::new(move |filing| {
                    let research = library.get().and_then(Weak::upgrade);
                    let research = research.ok_or("앱을 시작하는 중입니다.")?;
                    research.read_filing(filing)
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
            Command::SaveDartKey(_) | Command::DeleteDartKey | Command::SetSecContact(_)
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

    use vs_core::{AiState, AiTask, sample};

    use super::*;

    #[test]
    fn commands_reach_the_right_side_and_everything_ends() {
        let dir = std::env::temp_dir().join(format!("value-scope-engine-{}", std::process::id()));
        let settings = Settings {
            dir: dir.clone(),
            dart_key: None,
            keep_key: Box::new(|_| Ok(())),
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
        engine.send(Command::StopAll);
        engine.send(Command::SaveDartKey(vs_core::Secret("x".into())));
        engine.send(Command::AskAi(1, AiTask::Briefing));
        // Neither a key for somebody else nor a question is any business of the broker.
        assert_eq!(*got.lock().unwrap(), [Command::StopAll]);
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
}
