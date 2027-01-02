//! The whole screen with made-up data and without a window.

mod account;
mod appearance;
mod assistant;
mod contrast;
mod detail;
mod dividends;
mod english;
mod english_detail;
mod find;
mod glass;
mod hidden;
mod home;
mod income;
mod jump;
mod lists;
mod news;
mod orders;
mod pages;
mod pictures;
mod places;
mod refresh;
mod rest;
mod screen;
mod script;
mod stock;
mod tour;
mod update;
mod words;
mod world;

use std::time::Duration;

use eframe::egui::accesskit::{Action, Role};
use eframe::egui::{
    Color32, Event, Key, Modifiers, MouseWheelUnit, OutputCommand, PointerButton, Pos2, Rect,
    Shape, Vec2, ViewportId,
};
use egui_kittest::Harness;
use egui_kittest::kittest::{AccessKitNode, NodeT as _, Queryable as _};
use vs_core::Command;

use super::*;
use crate::choices::Appearance;
use crate::ui::glass::Glass;
use screen::Screen;
use world::{Engine, World};

const SECOND: usize = 60;

/// Light or dark, and otherwise as at first.
fn in_look(appearance: Appearance) -> Choices {
    Choices {
        appearance,
        ..Choices::default()
    }
}

/// What screen readers say. Plain text has its words as a value.
fn name_of(node: &AccessKitNode) -> Option<String> {
    let name = node.label();
    name.or_else(|| (node.role() == Role::Label).then(|| node.value())?)
}

/// Every text in a shape that can be seen, with where it stands.
fn find_words(shape: &Shape, clip: Rect, found: &mut Vec<(String, Pos2)>) {
    match shape {
        Shape::Vec(list) => list.iter().for_each(|shape| find_words(shape, clip, found)),
        Shape::Text(text) if text.visual_bounding_rect().intersects(clip) => {
            found.push((text.galley.text().to_owned(), text.pos));
        }
        _ => {}
    }
}

/// The app in a window that nobody sees, and who uses it.
struct Hand {
    harness: Harness<'static, App>,
    engine: Engine,
    /// Missing without a screen.
    glass: Option<Arc<Glass>>,
}

impl Hand {
    fn new(world: World) -> Self {
        Self::with(world, crate::LEAST, 1.0, None)
    }

    fn with(world: World, size: [f32; 2], scale: f32, screen: Option<&Screen>) -> Self {
        let engine = Engine::new(world);
        let app = App::with_service(Box::new(engine.clone()));
        let mut builder = Harness::builder()
            .with_size(size)
            .with_pixels_per_point(scale)
            .with_step_dt(1.0 / SECOND as f32);
        if let Some(screen) = screen {
            builder = builder.renderer(screen.clone());
        }
        let mut is_new = true;
        let show = move |ctx: &Context, app: &mut App| {
            // Fonts are there from the second frame on.
            if std::mem::take(&mut is_new) {
                prepare(ctx);
            } else {
                app.show(ctx);
            }
        };
        let harness = builder.build_state(show, app);
        let glass = screen.map(|screen| {
            let glass = Glass::install(&harness.ctx, ViewportId::ROOT, &screen.gl());
            glass.expect("shaders that compile")
        });
        let mut hand = Self {
            harness,
            engine,
            glass,
        };
        hand.steps(3);
        hand
    }

    /// Like that from the next frame on.
    fn arrange(&mut self, choices: Choices) {
        self.app().choices = choices;
        self.rest();
    }

    fn app(&mut self) -> &mut App {
        self.harness.state_mut()
    }

    fn steps(&mut self, count: usize) {
        self.harness.run_steps(count);
    }

    /// Long enough for everything to come to rest.
    fn rest(&mut self) {
        self.steps(SECOND * 3 / 2);
    }

    /// As if animations were off in Windows.
    fn hold_still(&mut self) {
        self.app().still = Some(true);
        self.rest();
    }

    fn event(&mut self, event: Event) {
        self.harness.event(event);
        self.harness.step();
    }

    /// The places of everything with that name, or with a name that contains it.
    fn places(&self, label: &str) -> Vec<Rect> {
        let scale = self.harness.ctx.pixels_per_point();
        let of = |is_wanted: &dyn Fn(&str) -> bool| -> Vec<Rect> {
            let nodes = self
                .harness
                .query_all_by(|node| name_of(node).is_some_and(|name| is_wanted(&name)));
            nodes.map(|node| node.rect() / scale).collect()
        };
        let same = of(&|name| name == label);
        if same.is_empty() {
            of(&|name| name.contains(label))
        } else {
            same
        }
    }

    /// The places of everything that is a button or the like.
    fn controls(&self) -> Vec<Rect> {
        let scale = self.harness.ctx.pixels_per_point();
        let is_control = |role| matches!(role, Role::Button | Role::CheckBox | Role::RadioButton);
        let nodes = self.harness.query_all_by(|n| is_control(n.role()));
        nodes.map(|node| node.rect() / scale).collect()
    }

    /// The names of everything that is clicked or pulled.
    fn names(&self) -> Vec<String> {
        let is_control = |role| matches!(role, Role::Button | Role::Slider);
        let nodes = self.harness.query_all_by(|n| is_control(n.role()));
        nodes
            .filter_map(|node| node.accesskit_node().label())
            .collect()
    }

    /// Whether there is a control whose name contains that. Plain text doesn't count.
    fn has_control(&self, name: &str) -> bool {
        self.names().iter().any(|other| other.contains(name))
    }

    /// The addresses that the last frame has opened in the browser.
    fn opened(&self) -> Vec<String> {
        let commands = self.harness.output().platform_output.commands.iter();
        commands
            .filter_map(|command| match command {
                OutputCommand::OpenUrl(open) => Some(open.url.clone()),
                _ => None,
            })
            .collect()
    }

    /// The name of what has the focus.
    fn focused(&self) -> String {
        let mut nodes = self.harness.query_all_by(|node| node.is_focused());
        let node = nodes.next().map(|node| node.accesskit_node());
        node.and_then(|node| name_of(&node)).unwrap_or_default()
    }

    /// Where the keyboard goes without hearing what is there.
    fn unnamed(&self) -> Vec<Rect> {
        let scale = self.harness.ctx.pixels_per_point();
        let nodes = self.harness.query_all_by(|node| {
            let is_named = name_of(node).is_some_and(|name| !name.trim().is_empty());
            node.data().supports_action(Action::Focus) && !is_named
        });
        nodes.map(|node| node.rect() / scale).collect()
    }

    /// Every text that was painted in the last frame.
    fn texts(&self) -> Vec<String> {
        self.words().into_iter().map(|(text, _)| text).collect()
    }

    /// The same with where it stands.
    fn words(&self) -> Vec<(String, Pos2)> {
        let mut found = Vec::new();
        for clipped in &self.harness.output().shapes {
            find_words(&clipped.shape, clipped.clip_rect, &mut found);
        }
        found
    }

    fn has(&self, label: &str) -> bool {
        !self.places(label).is_empty()
    }

    /// `name#2` is the second one with that name.
    fn place(&self, label: &str) -> Rect {
        let (name, index) = match label.rsplit_once('#') {
            Some((name, index)) => (name, index.parse::<usize>().unwrap() - 1),
            None => (label, 0),
        };
        let places = self.places(name);
        *places
            .get(index)
            .unwrap_or_else(|| panic!("nothing is called {label}"))
    }

    fn point(&mut self, at: Pos2) {
        self.event(Event::PointerMoved(at));
    }

    fn button(&mut self, at: Pos2, pressed: bool) {
        self.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }

    fn click_at(&mut self, at: Pos2) {
        self.point(at);
        self.button(at, true);
        self.button(at, false);
    }

    fn click(&mut self, label: &str) {
        let at = self.place(label).center();
        self.click_at(at);
    }

    /// Takes what is there that far, without letting it go.
    fn take(&mut self, from: Pos2, way: Vec2) {
        self.point(from);
        self.button(from, true);
        for i in 1..=12 {
            self.point(from + way * (i as f32 / 12.0));
        }
    }

    fn drag(&mut self, from: Pos2, way: Vec2) {
        self.take(from, way);
        self.button(from + way, false);
    }

    fn key(&mut self, modifiers: Modifiers, key: Key) {
        for pressed in [true, false] {
            self.event(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            });
        }
    }

    fn wheel(&mut self, lines: f32) {
        self.event(Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: eframe::egui::vec2(0.0, lines),
            modifiers: Modifiers::NONE,
        });
    }

    /// Whether the page is somewhere else after the wheel was used at that place.
    fn turns(&mut self, at: Pos2, lines: f32) -> bool {
        self.point(at);
        self.rest();
        let before = self.words();
        self.wheel(lines);
        self.rest();
        let after = self.words();
        // By what is there only once in both. What tells the time may change by itself.
        let height = |words: &[(String, Pos2)], text: &str| {
            let mut same = words.iter().filter(|(other, _)| other == text);
            let (_, at) = same.next()?;
            same.next().is_none().then_some(at.y)
        };
        // Far away there may be nothing left of it.
        let is_gone = |text: &str| after.iter().all(|(other, _)| other != text);
        let has_digits = |text: &str| text.contains(|c: char| c.is_ascii_digit());
        let gone = before.iter().filter(|(t, _)| !has_digits(t) && is_gone(t));
        if gone.count() > 2 {
            return true;
        }
        before.iter().any(|(text, _)| {
            let heights = height(&before, text).zip(height(&after, text));
            heights.is_some_and(|(before, after)| (before - after).abs() > 0.5)
        })
    }

    fn write(&mut self, text: &str) {
        self.event(Event::Text(text.into()));
    }

    fn sent(&self) -> Vec<Command> {
        self.engine.sent()
    }
}
