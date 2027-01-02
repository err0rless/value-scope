//! The name of the app in letters of its own, in two lines as high as the V of the logo. They are
//! outlines and are painted here, so every size is sharp.

const DRAWING: &str = include_str!("../assets/wordmark.svg");

/// What a point has in the drawing, where small letters are 1000 high.
const UNITS: f32 = 1000.0 / 31.0;
/// Where the first line stands in the drawing, and where beside the logo, in points.
const LINE: f32 = 1400.0;
pub const BASELINE: f32 = 45.0;
/// Room for all of it beside the logo, in points.
pub const SIZE: [f32; 2] = [148.0, 96.0];

type Point = [f32; 2];

/// The sides of all letters, each from one point to the next.
fn sides() -> Vec<[Point; 2]> {
    let paths = DRAWING.split(" d=\"").skip(1);
    let paths = paths.filter_map(|rest| rest.split('"').next());
    let mut sides = Vec::new();
    paths.for_each(|path| trace(path, &mut sides));
    sides
}

/// Reads the commands that the drawing has: `M L H V C Z`, all with absolute places.
fn trace(path: &str, sides: &mut Vec<[Point; 2]>) {
    /// Straight pieces in a curve, which is more than can be seen at this size.
    const PIECES: u8 = 16;
    let mut line: Vec<Point> = Vec::new();
    let mut rest = path;
    while let Some(command) = rest.chars().next() {
        rest = &rest[command.len_utf8()..];
        let end = rest.find(|c: char| c.is_ascii_alphabetic());
        let (numbers, next) = rest.split_at(end.unwrap_or(rest.len()));
        rest = next;
        let numbers = numbers.split_whitespace().map(str::parse);
        let numbers: Vec<f32> = numbers.collect::<Result<_, _>>().expect("numbers");
        let at = line.last().copied().unwrap_or_default();
        match (command, &numbers[..]) {
            ('M', &[x, y]) => line = vec![[x, y]],
            ('L', &[x, y]) => line.push([x, y]),
            ('H', &[x]) => line.push([x, at[1]]),
            ('V', &[y]) => line.push([at[0], y]),
            ('C', curves) => {
                for curve in curves.chunks_exact(6) {
                    let from = line.last().copied().unwrap_or_default();
                    for i in 1..=PIECES {
                        let t = f32::from(i) / f32::from(PIECES);
                        let u = 1.0 - t;
                        let parts = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                        line.push([0, 1].map(|k| {
                            parts[0] * from[k]
                                + parts[1] * curve[k]
                                + parts[2] * curve[2 + k]
                                + parts[3] * curve[4 + k]
                        }));
                    }
                }
            }
            ('Z', []) => {
                let next = line.iter().cycle().skip(1);
                sides.extend(line.iter().zip(next).map(|(a, b)| [*a, *b]));
            }
            other => panic!("the drawing has {other:?}"),
        }
    }
}

/// How much of each pixel the letters cover, in rows, for a screen with that many pixels per
/// point. Also how many pixels that are across and down.
pub fn paint(scale: f32) -> ([usize; 2], Vec<u8>) {
    /// Lines through each row of pixels. Along a line everything is exact.
    const LINES: usize = 16;
    let [width, height] = SIZE.map(|size| (size * scale).ceil() as usize);
    let sides = sides();
    // The letters stand on whole pixels, or their lower ends would be gray.
    let base = (BASELINE * scale).round();
    let mut covered = vec![0.0f32; width * height];
    for line in 0..height * LINES {
        let down = (line as f32 + 0.5) / LINES as f32;
        let y = LINE + (down - base) / scale * UNITS;
        let crossings = sides.iter().filter(|[a, b]| (a[1] <= y) != (b[1] <= y));
        let mut crossings: Vec<f32> = crossings
            .map(|[a, b]| a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]))
            .map(|x| (x / UNITS * scale).clamp(0.0, width as f32))
            .collect();
        crossings.sort_by(f32::total_cmp);
        let row = &mut covered[line / LINES * width..][..width];
        for pair in crossings.chunks_exact(2) {
            let (from, to) = (pair[0], pair[1]);
            for (x, covered) in row.iter_mut().enumerate().skip(from as usize) {
                let left = x as f32;
                if left >= to {
                    break;
                }
                *covered += (to.min(left + 1.0) - from.max(left)) / LINES as f32;
            }
        }
    }
    let shades = covered.iter().map(|part| (part * 255.0).round() as u8);
    ([width, height], shades.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sums of both lines of letters, and of the white between them.
    #[test]
    fn the_letters_fill_their_place_on_every_screen() {
        for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
            let ([width, height], shades) = paint(scale);
            assert_eq!(shades.len(), width * height);
            let column = |x: usize| (0..height).any(|y| shades[y * width + x] > 60);
            assert!(column(1) && column(width - 2), "{scale}");
            // Below the first line only the p of the second one is there, and that begins later.
            let base = (BASELINE * scale).round() as usize;
            let sum = |y: usize| {
                let row = &shades[y * width..][..width];
                row.iter().map(|shade| usize::from(*shade)).sum::<usize>()
            };
            assert!(sum(base - 1) > 100 * 255 * width / 1000, "{scale}");
            assert!(sum(base + 2) < 255 * width / 1000, "{scale}");
        }
    }

    /// The hole of an o is a hole, and its side is ink.
    #[test]
    fn holes_stay_open() {
        let ([width, _], shades) = paint(2.0);
        let at = |x: f32, y: f32| {
            let place = |v: f32| (v / UNITS * 2.0) as usize;
            let row = (place(y - LINE) as f32 + 2.0 * BASELINE) as usize;
            shades[row * width + place(x)]
        };
        assert_eq!([at(2281.0, 2126.0), at(1929.0, 2126.0)], [0, 255]);
    }
}
