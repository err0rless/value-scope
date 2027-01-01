//! Pictures of the screen and the time it takes to draw it. Nothing is checked here. It is a
//! look at any state without a window: see `docs/design.md`.

use std::path::{Path, PathBuf};
use std::time::Instant;

use eframe::egui::epaint::Primitive;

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

/// `VS_SHOTS` is the folder, `VS_SCRIPT` what to do.
#[test]
#[ignore = "writes pictures, for people"]
fn pictures() {
    let folder = PathBuf::from(variable("VS_SHOTS").expect("VS_SHOTS"));
    std::fs::create_dir_all(&folder).unwrap();
    let script = variable("VS_SCRIPT").expect("VS_SCRIPT");
    let size = variable("VS_SIZE").unwrap_or("1360x860".into());
    let size = size.split_once('x').expect("WIDTHxHEIGHT");
    let size: [f32; 2] = [size.0, size.1].map(|n| n.parse().unwrap());
    let scale: f32 = variable("VS_SCALE").map_or(1.5, |s| s.parse().unwrap());
    let world = world(&variable("VS_WORLD").unwrap_or_default());
    let pixels = size.map(|n| (n * scale).round() as u32);
    let screen = Screen::new(pixels).expect("no EGL");
    let mut hand = Hand::with(world, size, scale, Some(&screen));
    hand.rest();
    hand.play_with(&script, |hand, name, rest| {
        draw(hand, &screen, &folder, name, rest)
    });
    assert!(hand.glass.unwrap().works());
}

/// Time of the processor for a frame with everything that egui does.
#[test]
#[ignore = "a measurement"]
fn time_for_a_frame() {
    const FRAMES: u32 = 400;
    for world in [World::Sample, World::Extreme] {
        for (page, _, name) in PAGES {
            let mut hand = Hand::with(world, [1360.0, 860.0], 1.5, None);
            hand.app().go(page);
            hand.rest();
            let start = Instant::now();
            let mut vertices = 0;
            for _ in 0..FRAMES {
                hand.harness.step();
                let output = hand.harness.output();
                let shapes = output.shapes.clone();
                let shapes = hand.harness.ctx.tessellate(shapes, 1.5);
                vertices = shapes.iter().fold(0, |sum, shape| match &shape.primitive {
                    Primitive::Mesh(mesh) => sum + mesh.vertices.len(),
                    Primitive::Callback(_) => sum,
                });
            }
            let time = start.elapsed() / FRAMES;
            println!("{world:?} {name}: {time:?} for a frame, {vertices} vertices");
        }
    }
}

/// The logo in the sizes of the icon.
#[test]
#[ignore = "writes pictures, for people"]
fn logo() {
    let folder = PathBuf::from(variable("VS_SHOTS").expect("VS_SHOTS"));
    for size in [16, 24, 32, 48, 256] {
        let file = std::fs::File::create(folder.join(format!("logo-{size}.png"))).unwrap();
        let mut encoder = png::Encoder::new(file, size as u32, size as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&crate::logo::paint(size)).unwrap();
    }
}
