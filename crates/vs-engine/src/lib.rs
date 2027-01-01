//! Joins the broker and the research into the one service behind the screen.

mod merge;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use vs_core::{Command, Event, Service};
use vs_data::{Emit, Research, Settings};

use merge::Merge;

/// Takes the commands for the broker.
pub type Trade = Box<dyn Fn(Command)>;

pub struct Engine {
    trade: Trade,
    research: Arc<Research>,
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
        let tell = Arc::new(Teller {
            merge: Mutex::default(),
            sender,
            wake,
        });
        let teller = tell.clone();
        let research = Arc::new(Research::start(
            settings,
            Arc::new(move |event| teller.tell(event, Merge::research)),
        ));
        let observer = research.clone();
        let trade = broker(Arc::new(move |event| {
            observer.observe(&event);
            tell.tell(event, Merge::broker);
        }));
        Self {
            trade,
            research,
            events,
        }
    }
}

struct Teller<W> {
    merge: Mutex<Merge>,
    sender: Sender<Event>,
    wake: W,
}

impl<W: Fn()> Teller<W> {
    fn tell(&self, event: Event, merged: fn(&mut Merge, Event) -> Vec<Event>) {
        {
            // Sent under the lock, so that what was merged later also arrives later.
            let mut merge = self.merge.lock().unwrap_or_else(|e| e.into_inner());
            for event in merged(&mut merge, event) {
                // Nobody listens any more when the app closes.
                let _ = self.sender.send(event);
            }
        }
        (self.wake)();
    }
}

impl Service for Engine {
    fn send(&self, command: Command) {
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
