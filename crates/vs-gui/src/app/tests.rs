//! The whole screen with made-up data and without a window.

#![allow(dead_code)]

mod pictures;
mod screen;
mod world;

use eframe::egui::{
    Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Vec2, ViewportId,
};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use vs_core::Command;

use super::*;
use crate::ui::glass::Glass;
use screen::Screen;
use world::{Engine, World};

const SECOND: usize = 60;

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
                theme::apply(ctx);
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

    fn event(&mut self, event: Event) {
        self.harness.event(event);
        self.harness.step();
    }

    /// The places of everything with that name, or with a name that contains it.
    fn places(&self, label: &str) -> Vec<Rect> {
        let scale = self.harness.ctx.pixels_per_point();
        let of = |is_wanted: &dyn Fn(&str) -> bool| -> Vec<Rect> {
            let nodes = self.harness.query_all_by(|node| {
                let label: Option<String> = node.label();
                label.is_some_and(|label| is_wanted(&label))
            });
            nodes.map(|node| node.rect() / scale).collect()
        };
        let same = of(&|name| name == label);
        if same.is_empty() {
            of(&|name| name.contains(label))
        } else {
            same
        }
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

    fn drag(&mut self, from: Pos2, way: Vec2) {
        self.point(from);
        self.button(from, true);
        for i in 1..=12 {
            self.point(from + way * (i as f32 / 12.0));
        }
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

    fn write(&mut self, text: &str) {
        self.event(Event::Text(text.into()));
    }

    fn sent(&self) -> Vec<Command> {
        self.engine.sent()
    }
}
