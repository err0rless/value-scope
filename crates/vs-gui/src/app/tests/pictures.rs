//! Pictures of the screen and the time it takes to draw it. Nothing is checked here. It is a
//! look at any state without a window: see `docs/design.md`.

use std::path::{Path, PathBuf};
use std::time::Instant;

use eframe::egui::{epaint::Primitive, pos2};

use super::tour::tour;
use super::*;

fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn world(name: &str) -> World {
    match name {
        "" | "sample" => World::Sample,
        "empty" => World::Empty,
        "extreme" => World::Extreme,
        "live" => World::Live,
        "broken" => World::Broken,
        other => panic!("unknown world: {other}"),
    }
}

/// The commands that draw, for [`Hand::play_with`].
fn draw(hand: &mut Hand, screen: &Screen, folder: &Path, name: &str, rest: &str) {
    let numbers: Vec<f32> = rest.split(' ').filter_map(|n| n.parse().ok()).collect();
    let (ctx, output) = (&hand.harness.ctx, hand.harness.output());
    let scale = ctx.pixels_per_point();
    match name {
        "labels" => {
            for node in hand.harness.query_all_by(|n| name_of(n).is_some()) {
                let (place, node) = (node.rect() / scale, node.accesskit_node());
                let name = name_of(&node).unwrap_or_default();
                println!("{place:?} {:?}: {name}", node.role());
            }
        }
        "shot" => screen.save(ctx, output, &folder.join(format!("{rest}.png"))),
        // Name, left, top, width, height in points, and how much larger.
        "part" => {
            let (name, _) = rest.split_once(' ').expect("a name and its place");
            let path = folder.join(format!("{name}.png"));
            let zoom = numbers.get(4).copied().unwrap_or(1.0) as u32;
            let [x, y, w, h] = [0, 1, 2, 3].map(|i| (numbers[i] * scale) as u32);
            screen.save_part(ctx, output, &path, [x, y, w, h, zoom]);
        }
        other => panic!("unknown command: {other}"),
    }
}

/// Where the pictures go.
fn folder() -> PathBuf {
    let folder = PathBuf::from(variable("VS_SHOTS").expect("VS_SHOTS"));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// `VS_APPEARANCE` is `light`, which is also what it is without it, or `dark`. With `VS_HIDDEN`
/// nobody can see how much the user has. `VS_LANGUAGE=english` is the other language. With `VS_TRADES=0` nothing can be ordered.
fn choices() -> Choices {
    let appearance = match variable("VS_APPEARANCE").as_deref() {
        None | Some("light") => Appearance::Light,
        Some("dark") => Appearance::Dark,
        Some(other) => panic!("neither light nor dark: {other}"),
    };
    Choices {
        appearance,
        language: match variable("VS_LANGUAGE").as_deref() {
            Some("english") => vs_core::Language::English,
            _ => vs_core::Language::Korean,
        },
        hides_money: variable("VS_HIDDEN").is_some(),
        ..Choices::default()
    }
}

/// `VS_SHOTS` is the folder, `VS_SCRIPT` what to do.
#[test]
#[ignore = "writes pictures, for people"]
fn pictures() {
    let folder = folder();
    let language = choices().language;
    vs_core::speak_here(language);
    let script = variable("VS_SCRIPT").expect("VS_SCRIPT");
    let size = variable("VS_SIZE").unwrap_or("1360x860".into());
    let size = size.split_once('x').expect("WIDTHxHEIGHT");
    let size: [f32; 2] = [size.0, size.1].map(|n| n.parse().unwrap());
    let scale: f32 = variable("VS_SCALE").map_or(1.5, |s| s.parse().unwrap());
    let world = world(&variable("VS_WORLD").unwrap_or_default());
    let pixels = size.map(|n| (n * scale).round() as u32);
    let screen = Screen::new(pixels).expect("no EGL");
    let mut hand = Hand::with(world, size, scale, Some(&screen));
    hand.arrange(choices());
    hand.app().trades = variable("VS_TRADES").as_deref() != Some("0");
    hand.play_with(&script, |hand, name, rest| {
        draw(hand, &screen, &folder, name, rest)
    });
    assert!(hand.glass.unwrap().works());
}

/// Every stop of the tour. Those of two versions tell what has changed in between.
#[test]
#[ignore = "writes pictures, for people"]
fn everything() {
    let folder = folder();
    tour(choices(), crate::LEAST, true, |name, hand, screen| {
        let (ctx, output) = (&hand.harness.ctx, hand.harness.output());
        let path = folder.join(format!("{name}.png"));
        screen.expect("no EGL").save(ctx, output, &path);
        Vec::new()
    });
}

/// Time of the processor for a frame with everything that egui does, at rest and while the
/// wheel turns the page.
#[test]
#[ignore = "a measurement"]
fn time_for_a_frame() {
    const FRAMES: usize = 400;
    for world in [World::Sample, World::Extreme] {
        let pages = PAGES.map(|(page, _, name)| (page, name.get()));
        for (page, name) in pages.into_iter().chain([(Page::Detail, "상세")]) {
            let mut hand = Hand::with(world, [1360.0, 860.0], 1.5, None);
            hand.app().go(page);
            hand.point(pos2(1.0, 430.0));
            hand.rest();
            let mut vertices = 0;
            let mut measure = |turn: &dyn Fn(usize) -> f32| {
                let start = Instant::now();
                for i in 0..FRAMES {
                    hand.wheel(turn(i));
                    let shapes = hand.harness.output().shapes.clone();
                    let shapes = hand.harness.ctx.tessellate(shapes, 1.5);
                    vertices = shapes.iter().fold(0, |sum, shape| match &shape.primitive {
                        Primitive::Mesh(mesh) => sum + mesh.vertices.len(),
                        Primitive::Callback(_) => sum,
                    });
                }
                start.elapsed() / FRAMES as u32
            };
            let still = measure(&|_| 0.0);
            let moving = measure(&|i| if i % 100 < 50 { -2.0 } else { 2.0 });
            println!("{world:?} {name}: {still:?}, {moving:?} moving, {vertices} vertices");
        }
    }
}

/// The same among as many stocks as there really are, with many conditions: at rest, while the
/// list scrolls, and while a limit follows the pointer, so each frame looks for them again.
#[test]
#[ignore = "a measurement"]
fn time_to_find_stocks() {
    const FRAMES: usize = 200;
    fn measure(hand: &mut Hand, what: &str, act: impl Fn(&mut Hand, usize)) {
        let times = (0..FRAMES).map(|i| {
            let start = Instant::now();
            act(hand, i);
            start.elapsed()
        });
        let mut times: Vec<_> = times.collect();
        times.sort_unstable();
        let (usual, most) = (times[FRAMES / 2], times[FRAMES - 1]);
        println!("{what}: {usual:?}, {most:?} at most");
    }
    let many = "click PBR 조건; click PSR 조건; click EV/EBITDA 조건; click 영업이익률 조건; \
                click 부채비율 조건; click 유동비율 조건; rest";
    for (name, script) in [("one condition", ""), ("seven conditions", many)] {
        let mut hand = Hand::with(World::Sample, [1360.0, 860.0], 1.5, None);
        hand.play("page 시장; click 종목 찾기; rest; figures large; click 시가총액 조건; rest");
        hand.play(script);
        let knobs = ["최소", "최대"].map(|end| hand.place(&format!("시가총액 {end}")).center());
        measure(&mut hand, &format!("{name}, at rest"), |hand, _| {
            hand.steps(1);
        });
        measure(&mut hand, &format!("{name}, scrolling"), |hand, i| {
            hand.point(pos2(300.0, 600.0));
            hand.wheel(if i % 100 < 50 { -9.0 } else { 9.0 });
        });
        hand.point(knobs[0]);
        hand.button(knobs[0], true);
        measure(&mut hand, &format!("{name}, pulled"), |hand, i| {
            let way = (i % 50) as f32 / 50.0;
            hand.point(knobs[0] + way * (knobs[1] - knobs[0]));
        });
    }
}

/// The logo in the sizes of the icon.
#[test]
#[ignore = "writes pictures, for people"]
fn logo() {
    let folder = folder();
    for size in [16, 24, 32, 48, 256] {
        let file = std::fs::File::create(folder.join(format!("logo-{size}.png"))).unwrap();
        let mut encoder = png::Encoder::new(file, size as u32, size as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&crate::logo::paint(size)).unwrap();
    }
}

/// Every icon, large and below it as large as on a button.
#[test]
#[ignore = "writes pictures, for people"]
fn icons() {
    use crate::ui::icons::{Icon::*, paint_eye, paint_icon};
    use eframe::egui::{CentralPanel, Frame, vec2};
    const ALL: [crate::ui::icons::Icon; 35] = [
        Home, Account, Stock, Trade, Market, News, Gear, Search, Star, StarFilled, Close, Check,
        Warning, Info, Plus, Minus, Back, Forward, Choose, Out, Refresh, Play, Pause, Stop,
        Blocked, Trash, Bolt, Key, Clock, Expand, Shrink, Report, Sparkle, Send, Grip,
    ];
    let folder = folder();
    let screen = Screen::new([1000, 560]).expect("no EGL");
    let mut harness = egui_kittest::Harness::builder()
        .with_size([1000.0, 560.0])
        .renderer(screen.clone())
        .build(|ctx| {
            let frame = Frame::NONE.fill(crate::theme::canvas()[1]);
            CentralPanel::default().frame(frame).show(ctx, |ui| {
                let (painter, color) = (ui.painter(), crate::theme::text());
                let show = |i: usize, paint: &dyn Fn(Pos2, f32)| {
                    let column = vec2(50.0 + (i % 10) as f32 * 100.0, 50.0);
                    let at = column.to_pos2() + vec2(0.0, (i / 10) as f32 * 140.0);
                    paint(at, 64.0);
                    paint(at + vec2(0.0, 56.0), 17.0);
                };
                for (i, icon) in ALL.into_iter().enumerate() {
                    show(i, &|at, size| paint_icon(painter, at, size, icon, color));
                }
                for (i, crossed) in [0.0, 1.0].into_iter().enumerate() {
                    let paint = |at, size| paint_eye(painter, at, size, crossed, color);
                    show(ALL.len() + i, &paint);
                }
            });
        });
    harness.run_steps(2);
    screen.save(&harness.ctx, harness.output(), &folder.join("icons.png"));
}
