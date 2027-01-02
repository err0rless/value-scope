//! The logo: a V of glass on porcelain, with ink in it. Drawn here, so every size is sharp. The
//! build script uses this file, too, so it stands by itself.

type Color = [f32; 3];

const fn rgb(hex: u32) -> Color {
    [
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
    ]
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A tube bent to a V, in places of a square of 256. Ink stands higher in one arm than in the
/// other, as a price and a value do.
struct Tube {
    /// The middle of the left end and of the bend. The right end mirrors the left one.
    end: [f32; 2],
    bend: [f32; 2],
    /// The outside of the glass, and the ink in it.
    outside: f32,
    inside: f32,
    /// How high the ink stands on the left and on the right.
    levels: [f32; 2],
}

const LARGE: Tube = Tube {
    end: [64.0, 66.0],
    bend: [128.0, 194.0],
    outside: 29.0,
    inside: 20.0,
    levels: [134.0, 90.0],
};
/// With thicker walls and nothing on them, as they would be thinner than a pixel here.
const SMALL: Tube = Tube {
    end: [60.0, 62.0],
    bend: [128.0, 198.0],
    outside: 31.0,
    inside: 19.0,
    levels: [136.0, 88.0],
};
/// The largest icon in pixels that shows the small drawing.
const SMALL_UP_TO: usize = 32;
/// The largest one whose empty glass is gray, as white between such thin walls falls apart.
const TINY_UP_TO: usize = 20;

const WHITE: Color = rgb(0xffffff);
const INK: Color = rgb(0x1c1c1e);
/// The glass seen from the side. Dark, or the empty part of the V is lost on the porcelain.
const WALL: Color = rgb(0x3a3a3e);

impl Tube {
    /// How far a place is from the middle of the tube, and whether it is on the outer side.
    fn away(&self, [x, y]: [f32; 2]) -> (f32, bool) {
        // Both arms are the same, seen in a mirror.
        let x = 128.0 - (x - 128.0).abs();
        let along = [self.bend[0] - self.end[0], self.bend[1] - self.end[1]];
        let from = [x - self.end[0], y - self.end[1]];
        let length = along[0].hypot(along[1]);
        let t = (from[0] * along[0] + from[1] * along[1]) / (length * length);
        let side = from[0] * along[1] - from[1] * along[0];
        let t = t.clamp(0.0, 1.0);
        let away = (from[0] - along[0] * t).hypot(from[1] - along[1] * t);
        (away, side < 0.0)
    }

    fn is_ink(&self, [x, y]: [f32; 2], away: f32) -> bool {
        away <= self.inside && y >= self.levels[usize::from(x >= 128.0)]
    }
}

/// Between the colors at some heights.
fn fade(stops: &[(f32, Color)], y: f32) -> Color {
    let after = stops.partition_point(|(at, _)| *at < y);
    match (after.checked_sub(1).map(|i| stops[i]), stops.get(after)) {
        (Some((from, a)), Some((to, b))) => mix(a, *b, (y - from) / (to - from)),
        (Some((_, color)), None) | (None, Some(&(_, color))) => color,
        (None, None) => INK,
    }
}

/// The same for a number.
fn slope(stops: &[(f32, f32)], y: f32) -> f32 {
    let after = stops.partition_point(|(at, _)| *at < y);
    match (after.checked_sub(1).map(|i| stops[i]), stops.get(after)) {
        (Some((from, a)), Some((to, b))) => a + (b - a) * (y - from) / (to - from),
        (Some((_, value)), None) | (None, Some(&(_, value))) => value,
        (None, None) => 0.0,
    }
}

/// The color at a place of the square of 256. Nothing outside of its soft corners.
fn color_at(at: [f32; 2], size: usize) -> Option<Color> {
    let [x, y] = at;
    let (dx, dy) = ((x - 128.0).abs() / 128.0, (y - 128.0).abs() / 128.0);
    let out = (dx.powi(5) + dy.powi(5)).powf(0.2);
    if out > 1.0 {
        return None;
    }
    let height = y / 256.0;
    let ground = [
        (0.0, rgb(0xf2f0ed)),
        (0.55, rgb(0xe3e1dd)),
        (1.0, rgb(0xcdcbc7)),
    ];
    let mut color = fade(&ground, height);
    color = if size <= SMALL_UP_TO {
        let empty = if size <= TINY_UP_TO {
            rgb(0x8e8e93)
        } else {
            mix(color, WHITE, 0.6)
        };
        small_tube(at, color, empty)
    } else {
        large_tube(at, color)
    };
    // Light falls in from above, and the lower edge turns away from it.
    let steep = (dx.powi(8) + dy.powi(8)).sqrt() / out.max(1e-3).powi(4);
    let depth = (1.0 - out) * 128.0 / steep.max(1e-3);
    if depth < 2.5 {
        let light = [(0.0, 1.0), (0.18, 0.75), (0.42, 0.0)];
        let shade = [(0.5, 0.0), (0.85, 0.12), (1.0, 0.3)];
        color = mix(color, WHITE, slope(&light, height));
        color = mix(color, INK, slope(&shade, height));
    }
    if depth < 1.0 {
        color = mix(color, INK, 0.15);
    }
    Some(color)
}

fn small_tube(at: [f32; 2], ground: Color, empty: Color) -> Color {
    let (away, _) = SMALL.away(at);
    if SMALL.is_ink(at, away) {
        INK
    } else if away <= SMALL.inside {
        empty
    } else if away <= SMALL.outside {
        WALL
    } else {
        ground
    }
}

fn large_tube(at: [f32; 2], ground: Color) -> Color {
    let tube = &LARGE;
    let [x, y] = at;
    let (away, is_outer) = tube.away(at);
    // The tube stands a little above the ground.
    let (below, _) = tube.away([x, y - 8.0]);
    let shade = 1.0 - smooth(tube.outside - 14.0, tube.outside + 14.0, below);
    let mut color = mix(ground, INK, 0.34 * shade);
    let top = tube.end[1] - tube.outside;
    let height = (y - top) / (tube.bend[1] + tube.outside - top);
    if away <= tube.outside {
        color = mix(
            color,
            WHITE,
            slope(&[(0.0, 0.95), (0.5, 0.7), (1.0, 0.35)], height),
        );
        if away > tube.inside {
            color = WALL;
        }
    }
    if tube.is_ink(at, away) {
        let ink = [
            (84.0, rgb(0x47474b)),
            (149.0, rgb(0x29292c)),
            (214.0, rgb(0x151517)),
        ];
        color = fade(&ink, y);
        if is_outer && away > tube.inside - 2.5 {
            color = mix(color, WHITE, 0.16);
        }
    }
    // The surface of the ink, seen a little from above.
    for (middle, level) in [98.0, 180.0].into_iter().zip(tube.levels) {
        if ((x - middle) / 22.36).hypot((y - level) / 4.2) <= 1.0 {
            let down = (y - level) / 8.4 + 0.5;
            color = mix(rgb(0x7b7b81), rgb(0x55555a), down);
        }
    }
    // Light on the edge of the glass, longest on the inner side, and the edge itself.
    let edge = tube.outside - away;
    if (0.0..2.4).contains(&edge) {
        color = mix(color, WHITE, slope(&[(42.0, 0.35), (120.0, 0.0)], y));
        if !is_outer && y > tube.end[1] - 12.0 {
            color = mix(color, WHITE, slope(&[(42.0, 0.35), (142.0, 0.3)], y));
        }
    }
    if edge.abs() < 0.6 {
        color = mix(color, INK, 0.5 + 0.12 * height);
    }
    color
}

/// The logo as rows of RGBA pixels.
pub fn paint(size: usize) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(size * size * 4);
    // Samples per pixel in each direction. The thinnest lines need them in a small icon.
    let fine = (320 / size.max(1)).clamp(4, 10);
    let step = 256.0 / (size * fine) as f32;
    for row in 0..size {
        for column in 0..size {
            let mut sum = [0.0f32; 3];
            let mut count = 0;
            for i in 0..fine * fine {
                let x = (column * fine + i % fine) as f32 + 0.5;
                let y = (row * fine + i / fine) as f32 + 0.5;
                if let Some(color) = color_at([x * step, y * step], size) {
                    count += 1;
                    for (sum, part) in sum.iter_mut().zip(color) {
                        *sum += part;
                    }
                }
            }
            let share = |sum: f32| (sum / count.max(1) as f32 * 255.0).round() as u8;
            pixels.extend(sum.map(share));
            pixels.push((count * 255 / (fine * fine)) as u8);
        }
    }
    pixels
}
