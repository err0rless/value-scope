//! The shaders, and the surfaces that take their place where they don't work. Needs a system
//! that can draw without a window.

use eframe::egui::{Color32, CornerRadius, Painter, Rect, Shape, Stroke, vec2};
use eframe::glow::{self, HasContext};

use super::contrast::contrast;
use super::*;
use crate::ui::glass::{self, Look};

const SIDE: f32 = 240.0;

/// What may be behind glass: everything dark that this app has, and the darkest there is.
const DARK: [Color32; 7] = [
    Color32::BLACK,
    theme::TEXT,
    theme::SOLID,
    theme::UP_FILL,
    theme::DOWN_FILL,
    theme::UP_MARK,
    theme::CANVAS[2],
];
/// The same for glass that is full of ink.
const BRIGHT: [Color32; 4] = [
    Color32::WHITE,
    theme::KNOB,
    theme::CANVAS[0],
    theme::UP_MARK,
];

/// Paints on that color. Returns the pixels in rows.
fn painted_on(
    color: Color32,
    has_shaders: bool,
    paint: impl Fn(&Painter, Rect) + 'static,
) -> Option<Vec<Color32>> {
    let screen = Screen::new([SIDE as u32; 2])?;
    let mut harness = Harness::builder()
        .with_size([SIDE; 2])
        .renderer(screen.clone())
        .build(move |ctx| {
            let frame = Frame::NONE.fill(color);
            CentralPanel::default().frame(frame).show(ctx, |ui| {
                paint(ui.painter(), ui.max_rect());
            });
        });
    let glass = Glass::install(&harness.ctx, ViewportId::ROOT, &screen.gl());
    let glass = glass.expect("shaders that compile");
    if !has_shaders {
        glass.destroy(&screen.gl());
    }
    harness.run_steps(2);
    let pixels = screen.draw(&harness.ctx, harness.output());
    assert_eq!(glass.works(), has_shaders);
    let pixels = pixels.chunks_exact(4);
    let color = |p: &[u8]| Color32::from_rgb(p[0], p[1], p[2]);
    Some(pixels.map(color).collect())
}

/// The colors in the middle of a panel and close to its upper edge, with something on it.
fn panel_on(
    behind: Color32,
    look: Look,
    has_shaders: bool,
    above: &[Color32],
) -> Option<[Color32; 2]> {
    let above = above.to_vec();
    let pixels = painted_on(behind, has_shaders, move |painter, window| {
        let place = window.shrink(40.0);
        glass::capture(painter);
        glass::panel(painter, place, look);
        for color in &above {
            painter.rect_filled(place, CornerRadius::from(look.radius), *color);
        }
    })?;
    let side = SIDE as usize;
    Some([120, 50].map(|y| pixels[y * side + side / 2]))
}

/// What is written on it, and how well it has to be readable.
type Words = &'static [(Color32, f32)];

const ON_BARS: Words = &[(theme::TEXT, 7.0), (theme::MUTED, 4.5)];
const ON_SHEETS: Words = &[
    (theme::TEXT, 7.0),
    (theme::MUTED, 4.5),
    (theme::UP, 4.5),
    (theme::DOWN, 4.5),
];
const ON_INK: Words = &[(theme::ON_INK, 7.0)];

const LOOKS: [(&str, Look, &[Color32], Words); 5] = [
    ("a bar", Look::BAR, &DARK, ON_BARS),
    ("a panel", Look::PANEL, &DARK, ON_SHEETS),
    ("a sheet", Look::SHEET, &DARK, ON_SHEETS),
    ("a menu", Look::MENU, &DARK, ON_SHEETS),
    ("real money", Look::INK, &BRIGHT, ON_INK),
];

/// Returns whether this system can draw.
fn check(
    what: &str,
    look: Look,
    has_shaders: bool,
    above: &[Color32],
    behind: &[Color32],
    text: Words,
) -> bool {
    for behind in behind {
        let Some(colors) = panel_on(*behind, look, has_shaders, above) else {
            eprintln!("skipped, there is no EGL");
            return false;
        };
        for (words, needed) in text {
            for color in colors {
                let found = contrast(*words, color);
                assert!(
                    found >= *needed,
                    "{what}: {found:.2} for {words:?} on {color:?} before {behind:?}"
                );
            }
        }
    }
    true
}

#[test]
fn text_can_be_read_on_glass_before_anything() {
    for (what, look, behind, text) in LOOKS {
        if !check(what, look, true, &[], behind, text) {
            return;
        }
    }
}

#[test]
fn panels_are_plain_without_shaders() {
    for (what, look, behind, text) in LOOKS {
        if !check(what, look, false, &[], behind, text) {
            return;
        }
    }
}

/// The drop under the chosen tab, and the button that ends everything.
#[test]
fn text_can_be_read_on_what_lies_on_the_bars() {
    let ink: Words = &[(theme::TEXT, 4.5)];
    let light: Words = &[(theme::ON_INK, 4.5)];
    for has_shaders in [true, false] {
        for (what, look, above, behind, words) in [
            ("the chosen tab", Look::BAR, theme::FILL, &DARK[..], ink),
            (
                "stop, in paper mode",
                Look::BAR,
                theme::FILL_HOVER,
                &DARK,
                ink,
            ),
            ("stop", Look::INK, theme::INK_FILL_HOVER, &BRIGHT, light),
        ] {
            if !check(what, look, has_shaders, &[above], behind, words) {
                return;
            }
        }
    }
}

/// Nobody should have to look into a lamp at night.
#[test]
fn no_glass_is_nearly_white() {
    for (what, look, ..) in LOOKS {
        let Some(colors) = panel_on(theme::CANVAS[0], look, true, &[]) else {
            return eprintln!("skipped, there is no EGL");
        };
        let [middle, _] = colors;
        assert!(middle.g() <= 0xea, "{what} is {middle:?}");
    }
}

#[test]
fn glass_shows_what_is_behind_it() {
    let light = panel_on(theme::CANVAS[1], Look::BAR, true, &[]);
    let red = panel_on(theme::UP_MARK, Look::BAR, true, &[]);
    let (Some([light, _]), Some([red, _])) = (light, red) else {
        return eprintln!("skipped, there is no EGL");
    };
    assert!(red.g() + 8 < light.g(), "{red:?} instead of {light:?}");
    assert!(red.r() > red.b() + 12, "{red:?} has lost its color");
}

#[test]
fn a_lens_shows_everything_only_once() {
    let mut places = Vec::new();
    for strength in [0.02, 0.2, 0.4, 0.6, 0.8, 1.0] {
        let pixels = painted_on(theme::CANVAS[2], true, move |painter, window| {
            let middle = window.center();
            let line = Stroke::new(1.0, Color32::BLACK);
            painter.vline(middle.x + 20.5, window.y_range(), line);
            let place = Rect::from_center_size(middle, vec2(100.0, 80.0));
            glass::lens(painter, place, 40.0, strength);
        });
        let Some(pixels) = pixels else {
            return eprintln!("skipped, there is no EGL");
        };
        // From the middle to where the edge of the lens begins to shine.
        let side = SIDE as usize;
        let row = &pixels[side * side / 2 + side / 2..][..42];
        let is_dark: Vec<bool> = row.iter().map(|color| color.g() < 110).collect();
        let lines = is_dark.windows(2).filter(|pair| !pair[0] && pair[1]);
        assert_eq!(lines.count(), 1, "with a strength of {strength}: {row:?}");
        places.push(is_dark.iter().position(|is_dark| *is_dark).unwrap());
    }
    let has_moved = places[0] == 20 && places[5] > 22;
    assert!(
        has_moved && places.is_sorted(),
        "it moves with the strength: {places:?}"
    );
}

#[test]
fn glass_is_back_after_the_window_was_minimized() {
    let Some(screen) = Screen::new([SIDE as u32; 2]) else {
        return eprintln!("skipped, there is no EGL");
    };
    let mut hand = Hand::with(World::Sample, [SIDE; 2], 1.0, Some(&screen));
    hand.steps(2);
    let (ctx, output) = (&hand.harness.ctx, hand.harness.output());
    screen.draw_minimized(ctx, output);
    screen.draw(ctx, output);
    assert!(hand.glass.unwrap().works());
}

/// egui paints with the same context, before and after every panel.
#[test]
fn glass_leaves_opengl_as_it_was() {
    let size = crate::LEAST;
    let Some(screen) = Screen::new(size.map(|n| n as u32)) else {
        return eprintln!("skipped, there is no EGL");
    };
    let gl = screen.gl();
    let mut hand = Hand::with(World::Sample, size, 1.0, Some(&screen));
    let draw = |hand: &mut Hand, what: &str| {
        hand.steps(1);
        let pixels = screen.draw(&hand.harness.ctx, hand.harness.output());
        // SAFETY: plain questions to the context of this thread.
        let (error, target, points) = unsafe {
            (
                gl.get_error(),
                gl.get_parameter_i32(glow::FRAMEBUFFER_BINDING),
                gl.get_parameter_i32(glow::VERTEX_ARRAY_BINDING),
            )
        };
        assert_eq!((error, target, points), (glow::NO_ERROR, 0, 0), "{what}");
        // In the upper left corner there is nothing but the canvas.
        Color32::from_rgb(pixels[0], pixels[1], pixels[2])
    };
    for (page, _, name) in PAGES {
        hand.app().go(page);
        for _ in 0..4 {
            assert_eq!(draw(&mut hand, name), theme::CANVAS_TOP, "{name}");
        }
    }
    hand.key(Modifiers::COMMAND, Key::K);
    for _ in 0..20 {
        draw(&mut hand, "a sheet");
    }
    hand.key(Modifiers::NONE, Key::Escape);
    for _ in 0..90 {
        draw(&mut hand, "the end of a sheet");
    }
    // Afterwards nothing is left that could be painted, and the window is still whole.
    let glass = hand.glass.clone();
    hand.app().glass = glass;
    eframe::App::on_exit(hand.app(), Some(&gl));
    assert_eq!(draw(&mut hand, "the end"), theme::CANVAS_TOP);
    let is_callback =
        |clipped: &eframe::egui::epaint::ClippedShape| matches!(clipped.shape, Shape::Callback(_));
    assert!(!hand.harness.output().shapes.iter().any(is_callback));
}
