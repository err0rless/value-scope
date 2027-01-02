//! Light and dark: who decides it, how it changes, and that it is kept.

use eframe::egui::accesskit::Toggled;
use eframe::egui::{RawInput, Theme};

use super::*;
use crate::choices::tests::Folder;

/// The color of the ground in the upper left corner, where there is never anything else.
fn ground(ctx: &Context, shapes: Vec<eframe::egui::epaint::ClippedShape>) -> Color32 {
    let parts = ctx.tessellate(shapes, 1.0).into_iter();
    let vertices = parts.flat_map(|part| match part.primitive {
        eframe::egui::epaint::Primitive::Mesh(mesh) => mesh.vertices,
        eframe::egui::epaint::Primitive::Callback(_) => Vec::new(),
    });
    let corner = vertices.into_iter().find(|vertex| vertex.pos == Pos2::ZERO);
    corner.expect("a ground").color
}

impl Hand {
    fn ground(&self) -> Color32 {
        ground(&self.harness.ctx, self.harness.output().shapes.clone())
    }

    /// Which of these options are the chosen ones, as screen readers say it.
    fn chosen(&self, names: &[&'static str]) -> Vec<&'static str> {
        let is_chosen = |name: &&str| {
            let node = self.harness.get_by_role_and_label(Role::RadioButton, name);
            node.accesskit_node().toggled() == Some(Toggled::True)
        };
        names.iter().copied().filter(is_chosen).collect()
    }

    /// Like when Windows changes.
    fn windows(&mut self, theme: Theme) {
        self.harness.input_mut().system_theme = Some(theme);
        self.steps(1);
    }

    /// As it would be after another start.
    fn kept(&mut self) -> Appearance {
        Choices::read(self.app().dir.as_deref().expect("a folder")).appearance
    }
}

/// The settings, with a folder for what is chosen there.
fn at_the_settings(folder: &Folder) -> Hand {
    let mut hand = Hand::new(World::Sample);
    hand.app().dir = Some(folder.0.clone());
    hand.play("page 설정; rest");
    hand
}

#[test]
fn a_click_makes_it_dark_and_light_again() {
    let folder = Folder::new("click");
    let mut hand = at_the_settings(&folder);
    assert_eq!(hand.ground(), theme::LIGHT.canvas_top);
    for (name, appearance, palette) in [
        ("다크", Appearance::Dark, theme::DARK),
        ("라이트", Appearance::Light, theme::LIGHT),
        ("다크", Appearance::Dark, theme::DARK),
        // Nobody knows what Windows is like here, so it is as at first.
        ("시스템 설정", Appearance::System, theme::LIGHT),
    ] {
        hand.click(name);
        // It is kept at once, not when the app ends.
        assert_eq!(hand.kept(), appearance);
        hand.rest();
        assert_eq!(hand.ground(), palette.canvas_top, "{name}");
        assert_eq!(hand.chosen(&["라이트", "다크", "시스템 설정"]), [name]);
    }
}

/// It follows while the app is running, but only if that is what the user wants.
#[test]
fn windows_decides_if_the_user_wants_that() {
    let folder = Folder::new("windows");
    let mut hand = at_the_settings(&folder);
    hand.windows(Theme::Dark);
    hand.rest();
    assert_eq!(hand.ground(), theme::LIGHT.canvas_top);
    hand.click("시스템 설정");
    hand.rest();
    for (theme, palette) in [
        (Theme::Dark, theme::DARK),
        (Theme::Light, theme::LIGHT),
        (Theme::Dark, theme::DARK),
    ] {
        hand.windows(theme);
        hand.rest();
        assert_eq!(hand.ground(), palette.canvas_top, "{theme:?}");
    }
    hand.click("라이트");
    hand.rest();
    assert_eq!(hand.ground(), theme::LIGHT.canvas_top);
}

/// Otherwise the eyes would have to get used to the other one in one moment.
#[test]
fn it_changes_softly() {
    let folder = Folder::new("softly");
    let mut hand = at_the_settings(&folder);
    hand.click("다크");
    let mut seen = vec![hand.ground().r()];
    while hand.pause() < Duration::from_millis(30) {
        hand.steps(1);
        seen.push(hand.ground().r());
        assert!(seen.len() < SECOND, "it takes too long");
    }
    assert!(seen.len() > 8, "{seen:?} is a jump");
    assert!(seen.is_sorted_by(|a, b| a >= b), "{seen:?} goes to and fro");
    assert_eq!(hand.ground(), theme::DARK.canvas_top);
}

#[test]
fn without_animations_it_changes_at_once() {
    let folder = Folder::new("at-once");
    let mut hand = at_the_settings(&folder);
    hand.app().still = Some(true);
    hand.steps(2);
    hand.click("다크");
    hand.steps(1);
    assert_eq!(hand.ground(), theme::DARK.canvas_top);
}

/// The very first thing that is painted is right, whatever Windows is like.
#[test]
fn it_starts_with_what_was_chosen() {
    let folder = Folder::new("start");
    for (appearance, windows, palette) in [
        (Appearance::Light, Theme::Dark, theme::LIGHT),
        (Appearance::Dark, Theme::Light, theme::DARK),
        (Appearance::System, Theme::Dark, theme::DARK),
        (Appearance::System, Theme::Light, theme::LIGHT),
    ] {
        let choices = in_look(appearance);
        choices.write(&folder.0).unwrap();
        // Whatever this thread has painted before.
        theme::wear(&Context::default(), theme::between(0.5));
        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let engine = Box::new(Engine::new(World::Sample));
        let mut app = App::new(&cc, engine, folder.0.clone(), true, Default::default());
        for frame in 0..3 {
            let window = Rect::from_min_size(Pos2::ZERO, crate::LEAST.into());
            let input = RawInput {
                screen_rect: Some(window),
                system_theme: Some(windows),
                time: Some(frame as f64 / 60.0),
                ..RawInput::default()
            };
            let output = ctx.run(input, |ctx| app.show(ctx));
            let found = ground(&ctx, output.shapes);
            let what = format!("frame {frame} of {appearance:?} in {windows:?}");
            assert_eq!(found, palette.canvas_top, "{what}");
        }
        // Nobody has chosen anything this time.
        assert_eq!(Choices::read(&folder.0), choices);
    }
}

#[test]
fn a_choice_that_is_lost_with_the_window_is_told() {
    let folder = Folder::new("lost");
    let mut hand = at_the_settings(&folder);
    hand.app().dir = Some(folder.0.join("missing"));
    hand.click("다크");
    hand.rest();
    // Until then it is as wanted.
    assert_eq!(hand.ground(), theme::DARK.canvas_top);
    assert!(hand.has("알림: 화면 설정을 저장하지 못했습니다"));
}
