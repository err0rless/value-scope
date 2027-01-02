//! The shaders, and the surfaces that take their place where they don't work. Needs a system
//! that can draw without a window.

use std::cell::Cell;
use std::rc::Rc;

use eframe::egui::{Color32, CornerRadius, Painter, Rect, Shape, Stroke, vec2};
use eframe::glow::{self, HasContext};

use super::contrast::contrast;
use super::*;
use crate::theme::Palette;
use crate::ui::glass::{self, Look};

const SIDE: f32 = 240.0;

const BOTH: [Palette; 2] = [theme::LIGHT, theme::DARK];

/// What may be behind glass: the darkest and the brightest there is, and everything that this
/// app has in both modes, as one can still be there while the other comes.
fn everything() -> Vec<Color32> {
    let of = |p: Palette| {
        let [light, _, deep] = p.canvas;
        let solid = [p.text, p.solid, p.knob, light, deep];
        solid
            .into_iter()
            .chain([p.up_fill, p.down_fill, p.up_mark, p.down_mark])
    };
    let ends = [Color32::BLACK, Color32::WHITE];
    ends.into_iter()
        .chain(BOTH.into_iter().flat_map(of))
        .collect()
}

/// Paints on one color after the other with the palette. Returns the pixels of each in rows.
fn painted_on(
    palette: Palette,
    colors: &[Color32],
    has_shaders: bool,
    paint: impl Fn(&Painter, Rect) + 'static,
) -> Option<Vec<Vec<Color32>>> {
    let screen = Screen::new([SIDE as u32; 2])?;
    let color = Rc::new(Cell::new(Color32::BLACK));
    let behind = color.clone();
    let mut harness = Harness::builder()
        .with_size([SIDE; 2])
        .renderer(screen.clone())
        .build(move |ctx| {
            theme::wear(ctx, palette);
            let frame = Frame::NONE.fill(behind.get());
            CentralPanel::default().frame(frame).show(ctx, |ui| {
                paint(ui.painter(), ui.max_rect());
            });
        });
    let glass = Glass::install(&harness.ctx, ViewportId::ROOT, &screen.gl());
    let glass = glass.expect("shaders that compile");
    if !has_shaders {
        glass.destroy(&screen.gl());
    }
    let pictures = colors.iter().map(|next| {
        color.set(*next);
        harness.run_steps(2);
        let pixels = screen.draw(&harness.ctx, harness.output());
        let color = |p: &[u8]| Color32::from_rgb(p[0], p[1], p[2]);
        pixels.chunks_exact(4).map(color).collect()
    });
    let pictures = pictures.collect();
    assert_eq!(glass.works(), has_shaders);
    Some(pictures)
}

/// The colors in the middle of a panel and close to its upper edge, with something on it, before
/// each of the colors.
fn panel_on(
    palette: Palette,
    behind: &[Color32],
    look: Look,
    has_shaders: bool,
    above: &[Color32],
) -> Option<Vec<[Color32; 2]>> {
    let above = above.to_vec();
    let pictures = painted_on(palette, behind, has_shaders, move |painter, window| {
        let place = window.shrink(40.0);
        glass::capture(painter);
        glass::panel(painter, place, look);
        for color in &above {
            painter.rect_filled(place, CornerRadius::from(look.radius), *color);
        }
    })?;
    let side = SIDE as usize;
    let seen = |pixels: &Vec<Color32>| [120, 50].map(|y| pixels[y * side + side / 2]);
    Some(pictures.iter().map(seen).collect())
}

/// What is written on a surface, and how well it has to be readable.
type Words = Vec<(Color32, f32)>;

/// Every kind of glass with what is written on it.
fn looks(p: Palette) -> [(&'static str, Look, Words); 5] {
    let on_bars = vec![(p.text, 7.0), (p.muted, 4.5)];
    let trends = [(p.up, 4.5), (p.down, 4.5)];
    let on_sheets: Words = on_bars.iter().copied().chain(trends).collect();
    [
        ("a bar", Look::BAR, on_bars),
        ("a panel", Look::PANEL, on_sheets.clone()),
        ("a sheet", Look::SHEET, on_sheets.clone()),
        ("a menu", Look::MENU, on_sheets),
        ("real money", Look::SOLID, vec![(p.on_solid, 7.0)]),
    ]
}

fn name(palette: Palette) -> &'static str {
    if palette == theme::DARK {
        "at night"
    } else {
        "by day"
    }
}

/// Puts everything behind the glass. Returns whether this system can draw.
fn check(
    palette: Palette,
    what: &str,
    look: Look,
    has_shaders: bool,
    above: &[Color32],
    text: &Words,
) -> bool {
    let everything = everything();
    let Some(panels) = panel_on(palette, &everything, look, has_shaders, above) else {
        eprintln!("skipped, there is no EGL");
        return false;
    };
    for (behind, colors) in everything.into_iter().zip(panels) {
        for (words, needed) in text {
            for color in colors {
                let found = contrast(*words, color);
                assert!(
                    found >= *needed,
                    "{what} {}: {found:.2} for {words:?} on {color:?} before {behind:?}",
                    name(palette)
                );
            }
        }
    }
    true
}

#[test]
fn text_can_be_read_on_glass_before_anything() {
    for palette in BOTH {
        for (what, look, text) in looks(palette) {
            if !check(palette, what, look, true, &[], &text) {
                return;
            }
        }
    }
}

#[test]
fn panels_are_plain_without_shaders() {
    for palette in BOTH {
        for (what, look, text) in looks(palette) {
            if !check(palette, what, look, false, &[], &text) {
                return;
            }
        }
    }
}

/// The drop under the chosen tab, and the button that ends everything.
#[test]
fn text_can_be_read_on_what_lies_on_the_bars() {
    for p in BOTH {
        let (text, on_solid) = (vec![(p.text, 4.5)], vec![(p.on_solid, 4.5)]);
        for has_shaders in [true, false] {
            for (what, look, above, words) in [
                ("the chosen tab", Look::BAR, p.fill, &text),
                ("stop, in paper mode", Look::BAR, p.fill_hover, &text),
                ("stop", Look::SOLID, p.solid_fill_hover, &on_solid),
            ] {
                if !check(p, what, look, has_shaders, &[above], words) {
                    return;
                }
            }
        }
    }
}

/// Nobody should have to look into a lamp at night, or into a hole.
#[test]
fn no_glass_is_nearly_white_or_black() {
    for palette in BOTH {
        for (what, look, ..) in looks(palette) {
            let Some(panels) = panel_on(palette, &palette.canvas, look, true, &[]) else {
                return eprintln!("skipped, there is no EGL");
            };
            for [middle, _] in panels {
                let is_calm = (0x1c..=0xea).contains(&middle.g());
                assert!(is_calm, "{what} {} is {middle:?}", name(palette));
            }
        }
    }
}

#[test]
fn glass_shows_what_is_behind_it() {
    for p in BOTH {
        let Some(panels) = panel_on(p, &[p.canvas[1], p.up_mark], Look::BAR, true, &[]) else {
            return eprintln!("skipped, there is no EGL");
        };
        let ([ground, _], [red, _]) = (panels[0], panels[1]);
        let when = name(p);
        let change = red
            .r()
            .abs_diff(ground.r())
            .max(red.g().abs_diff(ground.g()));
        assert!(change > 8, "{when}: {red:?} instead of {ground:?}");
        assert!(red.r() > red.b() + 12, "{when}: {red:?} has lost its color");
    }
}

#[test]
fn a_lens_shows_everything_only_once() {
    let mut places = Vec::new();
    for strength in [0.02, 0.2, 0.4, 0.6, 0.8, 1.0] {
        let ground = theme::LIGHT.canvas[2];
        let pictures = painted_on(theme::LIGHT, &[ground], true, move |painter, window| {
            let middle = window.center();
            let line = Stroke::new(1.0, Color32::BLACK);
            painter.vline(middle.x + 20.5, window.y_range(), line);
            let place = Rect::from_center_size(middle, vec2(100.0, 80.0));
            glass::lens(painter, place, 40.0, strength);
        });
        let Some(pictures) = pictures else {
            return eprintln!("skipped, there is no EGL");
        };
        let pixels = &pictures[0];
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
            assert_eq!(draw(&mut hand, &name), theme::canvas_top(), "{name}");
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
    assert_eq!(draw(&mut hand, "the end"), theme::canvas_top());
    let is_callback =
        |clipped: &eframe::egui::epaint::ClippedShape| matches!(clipped.shape, Shape::Callback(_));
    assert!(!hand.harness.output().shapes.iter().any(is_callback));
}
