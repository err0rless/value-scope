//! Short scripts that bring the screen into any state, for tests and for pictures.

use eframe::egui::{TextureId, epaint::Primitive, pos2, vec2};

use super::*;

/// `company NVDA`, `filing NVDA 3`, `briefing`, `ask NVDA what?`, `rule NVDA sentence`,
/// `screen sentence`
fn task(text: &str) -> AiTask {
    let (kind, rest) = text.split_once(' ').unwrap_or((text, ""));
    if kind == "screen" {
        return AiTask::Screen(rest.into());
    }
    let (symbol, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    let symbol = Symbol::new(symbol);
    match kind {
        "company" => AiTask::Company(symbol),
        "filing" => {
            let filings = vs_core::sample::filings(&symbol);
            let index: usize = rest.parse().unwrap_or(0);
            AiTask::Filing(symbol, filings[index].id.clone())
        }
        "briefing" => AiTask::Briefing,
        "ask" => AiTask::Ask(Some(symbol), None, rest.into()),
        "rule" => AiTask::Rule(symbol, rest.into()),
        other => panic!("unknown task: {other}"),
    }
}

impl Hand {
    /// Runs commands that are separated by `;`.
    pub fn play(&mut self, script: &str) {
        self.play_with(script, |_, name, _| panic!("unknown command: {name}"));
    }

    /// The same with commands that only `other` knows.
    pub fn play_with(&mut self, script: &str, mut other: impl FnMut(&mut Self, &str, &str)) {
        for command in script.split(';').map(str::trim).filter(|c| !c.is_empty()) {
            let (name, rest) = command.split_once(' ').unwrap_or((command, ""));
            let rest = rest.trim();
            let numbers: Vec<f32> = rest.split(' ').filter_map(|n| n.parse().ok()).collect();
            let at = |i: usize| pos2(numbers[i], numbers[i + 1]);
            match name {
                "page" => {
                    let page = PAGES.iter().find(|(.., name)| name.korean == rest);
                    let page = page.expect("a page").0;
                    self.app().go(page);
                    self.rest();
                }
                "open" => {
                    self.app().choose(Symbol::new(rest));
                    self.app().page = Page::Stock;
                    self.rest();
                }
                "choose" => {
                    self.app().choose(Symbol::new(rest));
                    self.rest();
                }
                // One level deeper.
                "detail" => {
                    self.app().choose(Symbol::new(rest));
                    self.app().page = Page::Detail;
                    self.rest();
                }
                // The same below the account.
                "income" => {
                    self.app().page = Page::Income;
                    self.rest();
                }
                // Where orders for it are made.
                "trade" => {
                    self.app().choose(Symbol::new(rest));
                    self.app().page = Page::Trade;
                    self.rest();
                }
                "click" => self.click(rest),
                // The same by way of the keyboard, also for what has to be scrolled to.
                "enter" => {
                    self.focus(rest);
                    self.key(Modifiers::NONE, Key::Enter);
                }
                "hover" => {
                    let at = self.place(rest).center();
                    self.point(at);
                }
                "focus" => self.focus(rest),
                "move" => self.point(at(0)),
                "press" => {
                    self.point(at(0));
                    self.button(at(0), true);
                }
                "release" => self.button(at(0), false),
                "drag" => self.drag(at(0), at(2) - at(0)),
                // Takes something by its name and pulls it down that far: `pull 46 애플 상세 보기`.
                "pull" => {
                    let (_, name) = rest.split_once(' ').expect("how far, and what");
                    let from = self.place(name).center();
                    self.take(from, vec2(0.0, numbers[0]));
                }
                // Lets it go where it is.
                "drop" => {
                    let at = self.harness.ctx.pointer_latest_pos().expect("a pointer");
                    self.button(at, false);
                }
                "wheel" => self.wheel(numbers[0]),
                // The page, from where there is nothing else that the wheel could scroll.
                "scroll" => {
                    let window = self.harness.ctx.content_rect();
                    let at = pos2(window.left() + 1.0, window.center().y);
                    let has_turned = self.turns(at, numbers[0]);
                    // A larger window may have room for all of it.
                    let must = window.size() == crate::LEAST.into();
                    assert!(has_turned || !must, "nothing scrolls: {script}");
                }
                "text" => self.write(rest),
                "key" => {
                    let (modifiers, key) = match rest.split_once('+') {
                        Some(("ctrl", key)) => (Modifiers::COMMAND | Modifiers::CTRL, key),
                        Some(("alt", key)) => (Modifiers::ALT, key),
                        _ => (Modifiers::NONE, rest),
                    };
                    self.key(modifiers, Key::from_name(key).expect("a key"));
                }
                "gone" => self.event(Event::PointerGone),
                // How the next tickets are.
                "tickets" => self.engine.change_tickets(match rest {
                    "blocked" => world::block,
                    "over" => world::expire,
                    other => panic!("unknown kind of ticket: {other}"),
                }),
                "say" => {
                    let ctx = self.harness.ctx.clone();
                    let (title, detail) = rest.split_once('/').unwrap_or((rest, ""));
                    let (tone, title) = match title.strip_prefix('!') {
                        Some(title) => (Tone::Problem, title),
                        None => (Tone::Done, title),
                    };
                    let notices = &mut self.app().notices;
                    notices.add(&ctx, tone, title.into(), detail.into());
                }
                // A stock that has a price but no financial statements, like a fund.
                "fund" => {
                    self.engine.push(world::fund(&Symbol::new(rest)));
                    self.steps(2);
                }
                // The same with what it pays: `pays NVDA 5 3` for five years, every three months.
                "pays" => {
                    let mut words = rest.split(' ');
                    let symbol = Symbol::new(words.next().unwrap());
                    let mut number = || words.next().unwrap().parse().unwrap();
                    self.engine.push(world::paying(&symbol, number(), number()));
                    self.steps(2);
                }
                // What the stock on the page has paid: `dividends once KO`.
                "dividends" => {
                    let (which, symbol) = rest.split_once(' ').expect("what, and of which stock");
                    self.engine
                        .push(world::payouts(which, &Symbol::new(symbol)));
                    self.rest();
                }
                // What has come into the account, and is expected.
                "receives" => {
                    let events = world::income(rest);
                    events.into_iter().for_each(|e| self.engine.push(e));
                    self.rest();
                }
                // From now on nobody tells what stocks pay.
                "stall" => self.engine.stall(),
                // A company with losses.
                "loses" => {
                    let events = world::losing(&Symbol::new(rest));
                    events.into_iter().for_each(|e| self.engine.push(e));
                    self.rest();
                }
                // What is known of the others in the business of a stock: `companies few NVDA`.
                "companies" => {
                    let (which, symbol) = rest.split_once(' ').unwrap_or((rest, "NVDA"));
                    let events = world::companies(which, &Symbol::new(symbol));
                    events.into_iter().for_each(|e| self.engine.push(e));
                    self.rest();
                }
                // A source that works: `linked Tiingo`.
                "linked" => {
                    let all = [vs_core::Source::Dart, vs_core::Source::Tiingo];
                    let source = all.into_iter().find(|s| format!("{s:?}") == rest);
                    let source = source.expect("a source");
                    self.engine
                        .push(vs_core::Event::Link(source, vs_core::Link::Connected));
                    self.rest();
                }
                // Which news there are.
                "news" => {
                    world::news(rest)
                        .into_iter()
                        .for_each(|e| self.engine.push(e));
                    self.rest();
                }
                "without" => {
                    assert_eq!(rest, "stocks", "what the user doesn't have");
                    let events = world::without_stocks();
                    events.into_iter().for_each(|e| self.engine.push(e));
                    self.rest();
                }
                // How much is known about the markets, and of which day.
                "markets" => {
                    let events = match rest {
                        "closed" => world::closed(),
                        "awaited" => world::awaited(),
                        other => panic!("unknown state of the markets: {other}"),
                    };
                    events.into_iter().for_each(|e| self.engine.push(e));
                    self.rest();
                }
                // How far the figures of all stocks are.
                "figures" => {
                    self.engine
                        .push(vs_core::Event::Screening(world::screening(rest)));
                    self.rest();
                }
                // From now on the assistant only thinks.
                "think" => self.engine.think(),
                // What goes on in the accounts that aren't on screen.
                "elsewhere" => {
                    self.engine.push(world::elsewhere());
                    self.steps(2);
                }
                // What the assistant does, after that many seconds: `working 12 company NVDA`.
                "working" | "failed" | "answer" | "endless" | "bare" => {
                    let (seconds, rest) = rest.split_once(' ').unwrap_or((rest, ""));
                    let passed = vs_core::chrono::Duration::seconds(seconds.parse().unwrap());
                    let task = task(rest);
                    let state = match name {
                        "working" => AiState::Working,
                        "failed" => AiState::Failed(world::REFUSED.into()),
                        "endless" => AiState::Done(Box::new(world::endless_answer())),
                        "bare" => AiState::Done(Box::new(world::bare_answer())),
                        _ => AiState::Done(Box::new(world::long_answer())),
                    };
                    let app = self.app();
                    let is_open = |job: &&AiJob| job.task == task && job.state == AiState::Working;
                    // It is about what was asked for before, or about something new.
                    let id = app.store.ai_jobs.iter().find(is_open).map(|job| job.id);
                    let id = id.unwrap_or_else(|| {
                        app.asked += 1;
                        let request = ai::Request::new(&app.store, app.asked, &task);
                        app.requests.push(request);
                        app.asked
                    });
                    let asked = crate::now() - passed;
                    self.engine.push(vs_core::Event::Ai(AiJob {
                        id,
                        task,
                        asked,
                        state,
                    }));
                    self.steps(2);
                }
                "read" => {
                    let task = task(rest);
                    self.app().read(task);
                    self.rest();
                }
                "run" => self.steps(numbers[0] as usize),
                "rest" => self.rest(),
                name => other(self, name, rest),
            }
        }
    }

    /// Of something with that name, or else with one that contains it.
    pub fn focus(&mut self, label: &str) {
        match self.harness.query_all_by_label(label).next() {
            Some(node) => node.focus(),
            None => self.harness.get_by_label_contains(label).focus(),
        }
        self.steps(2);
    }

    /// How long the app sleeps after the last frame.
    pub fn pause(&self) -> Duration {
        self.harness.output().viewport_output[&ViewportId::ROOT].repaint_delay
    }

    /// Everything that was painted in the last frame.
    pub fn painted(&self) -> Vec<(Pos2, Color32)> {
        let shapes = self.harness.output().shapes.clone();
        let parts = self.harness.ctx.tessellate(shapes, 1.0).into_iter();
        parts
            .flat_map(|part| match part.primitive {
                // A picture that is painted as it is has no color of its own here.
                Primitive::Mesh(mesh) => {
                    let is_picture = mesh.texture_id != TextureId::default();
                    let mut vertices = mesh.vertices;
                    vertices.retain(|v| !is_picture || v.color != Color32::WHITE);
                    vertices
                }
                Primitive::Callback(_) => Vec::new(),
            })
            .map(|vertex| (vertex.pos, vertex.color))
            .collect()
    }
}
