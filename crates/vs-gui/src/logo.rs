//! The logo: a lens of glass on porcelain. What it shows of the rising columns is larger and
//! full of ink. Drawn here, so every size is sharp. The build script uses this file, too, so
//! it stands by itself.

/// Samples per pixel in each direction.
const FINE: usize = 5;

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

/// Center and radius of the lens, in shares of the size.
const LENS: ([f32; 2], f32) = ([0.565, 0.450], 0.300);
/// Left edge, upper edge and width of the columns.
const COLUMNS: [[f32; 3]; 3] = [
    [0.175, 0.625, 0.135],
    [0.395, 0.50, 0.135],
    [0.615, 0.325, 0.135],
];
const FLOOR: f32 = 0.815;

/// Whether a place lies on a column. Their upper ends are round.
fn on_column([x, y]: [f32; 2]) -> bool {
    COLUMNS.iter().any(|[left, top, width]| {
        let radius = width / 2.0;
        let middle = left + radius;
        let along = (x - middle).abs() <= radius;
        let foot = FLOOR - radius * 0.35;
        let inside = along && (top + radius..=foot).contains(&y);
        let head = (x - middle).hypot(y - top - radius) <= radius && y < top + radius;
        let base = along && y > foot && y <= FLOOR;
        inside || head || base
    })
}

/// The color at a place of the unit square, and how much of the icon is there.
fn color_at(at: [f32; 2]) -> Option<Color> {
    let [x, y] = at;
    // A square with soft corners.
    let (dx, dy) = ((x - 0.5).abs() / 0.5, (y - 0.5).abs() / 0.5);
    if dx.powf(5.0) + dy.powf(5.0) > 1.0 {
        return None;
    }
    // Light falls in from above. The lower edge turns away from it, which also sets the icon
    // apart from a bright title bar.
    let ground = mix(rgb(0xf0eeea), rgb(0xc3c1bc), y);
    let inside = (1.0 - (dx.powf(5.0) + dy.powf(5.0))).clamp(0.0, 1.0);
    let edge = 1.0 - smooth(0.0, 0.20, inside);
    let ground = mix(ground, rgb(0xffffff), 0.75 * edge * (1.0 - y));
    let ground = mix(ground, rgb(0x6f6e6c), 0.50 * edge * y);
    let ([cx, cy], radius) = LENS;
    let (ox, oy) = (x - cx, y - cy);
    let away = ox.hypot(oy) / radius;
    if away > 1.0 {
        let color = if on_column(at) {
            mix(rgb(0x9b9b9e), rgb(0x808084), y)
        } else {
            ground
        };
        // The lens floats: shade lies below it, a little to the lower side.
        let shade = (ox.hypot(oy - 0.035) / radius - 0.92) / 0.34;
        let shade = 1.0 - smooth(0.0, 1.0, shade);
        return Some(mix(color, rgb(0x1c1c1e), 0.38 * shade));
    }
    // Glass shows what is below it larger, and bends it at the edge.
    let depth = (1.0 - away * away).sqrt();
    let scale = 0.74 + 0.26 * (1.0 - depth).powf(2.4);
    let seen = [cx + ox * scale, cy + oy * scale];
    let down = (y - cy) / radius * 0.5 + 0.5;
    let mut color = if on_column(seen) {
        mix(rgb(0x3a3a3e), rgb(0x161618), down)
    } else {
        mix(rgb(0xdddbd7), rgb(0xf4f3f0), down)
    };
    // Light from above on the rim, and where it leaves the glass below.
    let angle = (-oy / radius) / away.max(1e-3);
    let rim = smooth(0.86, 0.97, away);
    let bright = 0.85 * angle.max(0.0).powf(1.2) + 0.60 * (-angle).max(0.0).powf(2.0) + 0.30;
    color = mix(color, rgb(0xffffff), rim * bright);
    let gleam = 1.0
        - smooth(
            0.0,
            0.5,
            (ox + 0.30 * radius).hypot((oy + 0.52 * radius) * 1.7) / radius,
        );
    Some(mix(color, rgb(0xffffff), 0.45 * gleam))
}

/// The logo as rows of RGBA pixels.
pub fn paint(size: usize) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(size * size * 4);
    let step = 1.0 / (size * FINE) as f32;
    for row in 0..size {
        for column in 0..size {
            let mut sum = [0.0f32; 3];
            let mut count = 0;
            for i in 0..FINE * FINE {
                let x = (column * FINE + i % FINE) as f32 + 0.5;
                let y = (row * FINE + i / FINE) as f32 + 0.5;
                if let Some(color) = color_at([x * step, y * step]) {
                    count += 1;
                    for (sum, part) in sum.iter_mut().zip(color) {
                        *sum += part;
                    }
                }
            }
            let share = |sum: f32| (sum / count.max(1) as f32 * 255.0).round() as u8;
            pixels.extend(sum.map(share));
            pixels.push((count * 255 / (FINE * FINE)) as u8);
        }
    }
    pixels
}
