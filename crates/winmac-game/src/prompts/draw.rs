//! The button pictures as drawings of our own: a PlayStation controller's signs, and key caps.
//!
//! A drawing is a few strokes and rounded blobs. What they cover together is traced once into closed outlines, so nothing
//! overlaps in the movie and no font is needed. Lengths are in parts of the disc of a face button, around its middle, y down.

use super::Control;
use super::shape::{Outline, Spot};

type Point = [f64; 2];

/// Strokes and blobs; each `Part` covers what is nearer to it than its last number.
#[derive(Clone, Debug)]
enum Part {
    Line(Point, Point, f64),
    /// A polygon without crossings, grown by round corners.
    Blob(Vec<Point>, f64),
}

/// What one colour covers: everything added, less everything cut.
#[derive(Clone, Debug, Default)]
pub(super) struct Ink {
    add: Vec<Part>,
    cut: Vec<Part>,
}

/// A button's picture. Without a `base` the title's own disc stays under the sign.
#[derive(Clone, Debug, Default)]
pub(super) struct Picture {
    pub(super) base: Option<Ink>,
    /// In the colour of the title's letters.
    pub(super) sign: Ink,
    /// In the same colour, half as strong.
    pub(super) edge: Ink,
}

/// How finely outlines are traced, and how far a corner may move when points are left out.
const STEP: f64 = 1.0 / 80.0;
const SLACK: f64 = 0.0012;
const BLOCK: usize = 6;

fn away(a: Point, b: Point, p: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let long = dx * dx + dy * dy;
    let t = if long > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// A closed polygon's sides.
fn sides(corners: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    corners.iter().copied().zip(corners.iter().copied().cycle().skip(1))
}

impl Part {
    /// How far a point is outside; below zero inside.
    fn distance(&self, p: Point) -> f64 {
        match self {
            Self::Line(a, b, half) => away(*a, *b, p) - half,
            Self::Blob(corners, grow) => {
                let near = sides(corners).map(|(a, b)| away(a, b, p)).fold(f64::MAX, f64::min);
                let crossed = sides(corners)
                    .filter(|(a, b)| (a[1] > p[1]) != (b[1] > p[1]))
                    .filter(|(a, b)| p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0])
                    .count();
                if crossed % 2 == 1 { -near - grow } else { near - grow }
            }
        }
    }

    fn reach(&self) -> [f64; 4] {
        let (points, grow) = match self {
            Self::Line(a, b, half) => (vec![*a, *b], *half),
            Self::Blob(corners, grow) => (corners.clone(), *grow),
        };
        points.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, p| {
            [r[0].min(p[0] - grow), r[1].min(p[1] - grow), r[2].max(p[0] + grow), r[3].max(p[1] + grow)]
        })
    }
}

impl Ink {
    #[cfg(test)]
    pub(super) fn distance(&self, p: Point) -> f64 {
        let nearest = |parts: &[Part]| parts.iter().map(|part| part.distance(p)).fold(f64::MAX, f64::min);
        nearest(&self.add).max(-nearest(&self.cut))
    }

    fn of(add: Vec<Part>) -> Self {
        Self { add, cut: Vec::new() }
    }

    /// The outlines of what is covered, as fill number `fill`: `size` twips to one, around `middle`.
    pub(super) fn outlines<'a>(&'a self, fill: usize, size: f64, middle: Point) -> Vec<Outline> {
        let Some(reach) = self.add.iter().map(Part::reach).reduce(|a, b| {
            [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
        }) else {
            return Vec::new();
        };
        let (left, top) = (reach[0] - 1.5 * STEP, reach[1] - 1.5 * STEP);
        let across = ((reach[2] - left) / STEP) as usize + 3;
        let down = ((reach[3] - top) / STEP) as usize + 3;
        let place = |x: usize, y: usize| [left + x as f64 * STEP, top + y as f64 * STEP];
        // A distance cannot change faster than the place does: a whole block far from any outline is asked once, and in the
        // others only the parts count that can be the nearest somewhere in the block.
        let reach = 0.75 * BLOCK as f64 * STEP;
        let nearest = |parts: &[&Part], p: Point| parts.iter().map(|part| part.distance(p)).fold(f64::MAX, f64::min);
        let mut depth = vec![0.0; across * down];
        for (y0, x0) in (0..down).step_by(BLOCK).flat_map(|y| (0..across).step_by(BLOCK).map(move |x| (y, x))) {
            let centre = place(x0 + BLOCK / 2, y0 + BLOCK / 2);
            let near = |parts: &'a [Part]| -> (f64, Vec<&'a Part>) {
                let far: Vec<(f64, &Part)> = parts.iter().map(|part| (part.distance(centre), part)).collect();
                let least = far.iter().map(|f| f.0).fold(f64::MAX, f64::min);
                (least, far.into_iter().filter(|f| f.0 <= least + 2.0 * reach).map(|f| f.1).collect())
            };
            let ((added, add), (left_out, cut)) = (near(&self.add), near(&self.cut));
            let whole = added.max(-left_out);
            let far = whole.abs() > reach;
            for y in y0..(y0 + BLOCK).min(down) {
                for x in x0..(x0 + BLOCK).min(across) {
                    depth[y * across + x] = if far {
                        whole
                    } else {
                        let p = place(x, y);
                        nearest(&add, p).max(-nearest(&cut, p))
                    };
                }
            }
        }

        // Every side of a cell that the outline crosses, and the one it goes to next, with the inside on its right. A side is
        // twice the number of its left or upper corner, and one more when it is upright.
        const NONE: usize = usize::MAX;
        let mut next = vec![NONE; 2 * depth.len()];
        let mut starts = Vec::new();
        for y in 0..down - 1 {
            for corner in y * across..y * across + across - 1 {
                // Clockwise from the upper left: each corner, and the side after it.
                let corners = [corner, corner + 1, corner + 1 + across, corner + across];
                let inside = corners.map(|n| depth[n] < 0.0);
                if inside == [inside[0]; 4] {
                    continue;
                }
                let sides = [2 * corner, 2 * (corner + 1) + 1, 2 * (corner + across), 2 * corner + 1];
                for n in (0..4).filter(|&n| inside[n] && !inside[(n + 1) % 4]) {
                    if let Some(back) = (n + 1..n + 4).find(|m| !inside[m % 4] && inside[(m + 1) % 4]) {
                        next[sides[n]] = sides[back % 4];
                        starts.push(sides[n]);
                    }
                }
            }
        }
        let crossing = |side: usize| {
            let (corner, upright) = (side / 2, side % 2 == 1);
            let (a, b) = (depth[corner], depth[corner + if upright { across } else { 1 }]);
            let t = a / (a - b) * STEP;
            let p = place(corner % across, corner / across);
            if upright { [p[0], p[1] + t] } else { [p[0] + t, p[1]] }
        };
        let mut outlines = Vec::new();
        for start in starts {
            let mut points = Vec::new();
            let mut at = start;
            while next[at] != NONE {
                points.push(crossing(at));
                at = std::mem::replace(&mut next[at], NONE);
            }
            let mut corners: Vec<Spot> = simpler(&points)
                .into_iter()
                .map(|p| ((middle[0] + p[0] * size).round() as i32, (middle[1] + p[1] * size).round() as i32))
                .collect();
            corners.dedup();
            if corners.len() > 1 && corners.first() == corners.last() {
                corners.pop();
            }
            if corners.len() > 2 {
                outlines.push(Outline { corners, fill });
            }
        }
        outlines
    }
}

/// A closed outline with the points left out that lie on the way anyway.
fn simpler(points: &[Point]) -> Vec<Point> {
    fn between(points: &[Point], out: &mut Vec<Point>) {
        let (Some(&a), Some(&b)) = (points.first(), points.last()) else { return };
        let far = (1..points.len().saturating_sub(1)).max_by(|&m, &n| away(a, b, points[m]).total_cmp(&away(a, b, points[n])));
        match far {
            Some(far) if away(a, b, points[far]) > SLACK => {
                between(&points[..=far], out);
                between(&points[far..], out);
            }
            _ => out.push(a),
        }
    }
    let Some(&first) = points.first() else { return Vec::new() };
    let apart = |p: &Point| (p[0] - first[0]).hypot(p[1] - first[1]);
    let far = (0..points.len()).max_by(|&m, &n| apart(&points[m]).total_cmp(&apart(&points[n]))).unwrap_or(0);
    let mut out = Vec::new();
    between(&points[..=far], &mut out);
    between(&[&points[far..], &[first]].concat(), &mut out);
    out
}

/// A curve as short lines: around `middle`, from one angle to another (degrees, clockwise from the right).
fn arc(middle: Point, radius: Point, from: f64, to: f64) -> Vec<Point> {
    let steps = ((to - from).abs() / 18.0).ceil().max(1.0) as u32;
    (0..=steps)
        .map(|n| (from + (to - from) * f64::from(n) / f64::from(steps)).to_radians())
        .map(|a| [middle[0] + radius[0] * a.cos(), middle[1] + radius[1] * a.sin()])
        .collect()
}

fn joined(parts: &[&[Point]]) -> Vec<Point> {
    parts.concat()
}

/// A letter one high: how wide it is, and its strokes.
fn letter(sign: char) -> Option<(f64, Vec<Vec<Point>>)> {
    let bowl = |x: f64, y: f64, rx: f64, ry: f64| arc([x, y], [rx, ry], -90.0, 90.0);
    let ring = |x: f64, y: f64, rx: f64, ry: f64| arc([x, y], [rx, ry], 0.0, 360.0);
    Some(match sign.to_ascii_uppercase() {
        'A' => (0.74, vec![vec![[0.0, 1.0], [0.37, 0.0], [0.74, 1.0]], vec![[0.13, 0.68], [0.61, 0.68]]]),
        'B' => (
            0.62,
            vec![
                joined(&[&[[0.0, 0.0]], &bowl(0.32, 0.24, 0.24, 0.24), &[[0.0, 0.48]]]),
                joined(&[&[[0.0, 0.48]], &bowl(0.36, 0.74, 0.26, 0.26), &[[0.0, 1.0], [0.0, 0.0]]]),
            ],
        ),
        'C' => (0.68, vec![arc([0.38, 0.5], [0.38, 0.5], -45.0, -315.0)]),
        'D' => (0.68, vec![joined(&[&[[0.0, 0.0]], &bowl(0.26, 0.5, 0.42, 0.5), &[[0.0, 1.0], [0.0, 0.0]]])]),
        'E' => (0.54, vec![vec![[0.54, 0.0], [0.0, 0.0], [0.0, 1.0], [0.54, 1.0]], vec![[0.0, 0.49], [0.46, 0.49]]]),
        'F' => (0.54, vec![vec![[0.54, 0.0], [0.0, 0.0], [0.0, 1.0]], vec![[0.0, 0.5], [0.46, 0.5]]]),
        'G' => (0.74, vec![joined(&[&arc([0.38, 0.5], [0.38, 0.5], -45.0, -355.0), &[[0.44, 0.54]]])]),
        'H' => (0.62, vec![vec![[0.0, 0.0], [0.0, 1.0]], vec![[0.62, 0.0], [0.62, 1.0]], vec![[0.0, 0.5], [0.62, 0.5]]]),
        'I' => (0.0, vec![vec![[0.0, 0.0], [0.0, 1.0]]]),
        'J' => (0.46, vec![joined(&[&[[0.46, 0.0]], &arc([0.23, 0.74], [0.23, 0.26], 0.0, 160.0)])]),
        'K' => (0.6, vec![vec![[0.0, 0.0], [0.0, 1.0]], vec![[0.56, 0.0], [0.0, 0.6]], vec![[0.2, 0.4], [0.6, 1.0]]]),
        'L' => (0.52, vec![vec![[0.0, 0.0], [0.0, 1.0], [0.52, 1.0]]]),
        'M' => (0.84, vec![vec![[0.0, 1.0], [0.0, 0.0], [0.42, 0.62], [0.84, 0.0], [0.84, 1.0]]]),
        'N' => (0.64, vec![vec![[0.0, 1.0], [0.0, 0.0], [0.64, 1.0], [0.64, 0.0]]]),
        'O' => (0.8, vec![ring(0.4, 0.5, 0.4, 0.5)]),
        'P' => (0.6, vec![joined(&[&[[0.0, 1.0], [0.0, 0.0]], &bowl(0.31, 0.29, 0.29, 0.29), &[[0.0, 0.58]]])]),
        'Q' => (0.8, vec![ring(0.4, 0.5, 0.4, 0.5), vec![[0.5, 0.72], [0.8, 1.04]]]),
        'R' => (
            0.62,
            vec![
                joined(&[&[[0.0, 1.0], [0.0, 0.0]], &bowl(0.31, 0.28, 0.29, 0.28), &[[0.0, 0.56]]]),
                vec![[0.3, 0.56], [0.62, 1.0]],
            ],
        ),
        'S' => (
            0.6,
            vec![joined(&[
                &arc([0.3, 0.245], [0.28, 0.245], -25.0, -270.0),
                &arc([0.3, 0.745], [0.3, 0.255], -90.0, 155.0),
            ])],
        ),
        'T' => (0.66, vec![vec![[0.0, 0.0], [0.66, 0.0]], vec![[0.33, 0.0], [0.33, 1.0]]]),
        'U' => (0.64, vec![joined(&[&[[0.0, 0.0]], &arc([0.32, 0.67], [0.32, 0.33], 180.0, 0.0), &[[0.64, 0.0]]])]),
        'V' => (0.72, vec![vec![[0.0, 0.0], [0.36, 1.0], [0.72, 0.0]]]),
        'W' => (1.0, vec![vec![[0.0, 0.0], [0.25, 1.0], [0.5, 0.15], [0.75, 1.0], [1.0, 0.0]]]),
        'X' => (0.66, vec![vec![[0.0, 0.0], [0.66, 1.0]], vec![[0.66, 0.0], [0.0, 1.0]]]),
        'Y' => (0.7, vec![vec![[0.0, 0.0], [0.35, 0.52], [0.7, 0.0]], vec![[0.35, 0.52], [0.35, 1.0]]]),
        'Z' => (0.62, vec![vec![[0.0, 0.0], [0.62, 0.0], [0.0, 1.0], [0.62, 1.0]]]),
        '0' => (0.64, vec![ring(0.32, 0.5, 0.32, 0.5)]),
        '1' => (0.26, vec![vec![[0.0, 0.2], [0.26, 0.0], [0.26, 1.0]]]),
        '2' => (0.6, vec![joined(&[&arc([0.3, 0.29], [0.29, 0.29], -165.0, 28.0), &[[0.0, 1.0], [0.6, 1.0]]])]),
        '3' => (
            0.6,
            vec![arc([0.28, 0.245], [0.27, 0.245], -150.0, 90.0), arc([0.28, 0.745], [0.31, 0.255], -90.0, 150.0)],
        ),
        '4' => (0.64, vec![vec![[0.47, 1.0], [0.47, 0.0], [0.0, 0.7], [0.64, 0.7]]]),
        '5' => (0.58, vec![joined(&[&[[0.53, 0.0], [0.08, 0.0], [0.05, 0.42]], &arc([0.27, 0.67], [0.31, 0.33], -115.0, 145.0)])]),
        '6' => (0.62, vec![ring(0.31, 0.68, 0.31, 0.32), vec![[0.46, 0.0], [0.04, 0.56]]]),
        '7' => (0.6, vec![vec![[0.0, 0.0], [0.6, 0.0], [0.2, 1.0]]]),
        '8' => (0.6, vec![ring(0.3, 0.245, 0.26, 0.245), ring(0.3, 0.745, 0.3, 0.255)]),
        '9' => (0.62, vec![ring(0.31, 0.32, 0.31, 0.32), vec![[0.58, 0.44], [0.16, 1.0]]]),
        '-' => (0.44, vec![vec![[0.0, 0.52], [0.44, 0.52]]]),
        '+' => (0.6, vec![vec![[0.0, 0.52], [0.6, 0.52]], vec![[0.3, 0.22], [0.3, 0.82]]]),
        '=' => (0.56, vec![vec![[0.0, 0.36], [0.56, 0.36]], vec![[0.0, 0.68], [0.56, 0.68]]]),
        '/' => (0.44, vec![vec![[0.44, -0.05], [0.0, 1.05]]]),
        '\\' => (0.44, vec![vec![[0.0, -0.05], [0.44, 1.05]]]),
        '[' => (0.26, vec![vec![[0.26, 0.0], [0.0, 0.0], [0.0, 1.0], [0.26, 1.0]]]),
        ']' => (0.26, vec![vec![[0.0, 0.0], [0.26, 0.0], [0.26, 1.0], [0.0, 1.0]]]),
        '.' => (0.0, vec![vec![[0.0, 1.0], [0.0, 1.0]]]),
        ',' => (0.1, vec![vec![[0.1, 0.9], [0.0, 1.1]]]),
        ';' => (0.1, vec![vec![[0.1, 0.45], [0.1, 0.45]], vec![[0.1, 0.9], [0.0, 1.1]]]),
        '\'' => (0.0, vec![vec![[0.0, 0.0], [0.0, 0.26]]]),
        '`' => (0.14, vec![vec![[0.0, 0.0], [0.14, 0.2]]]),
        '#' => (
            0.64,
            vec![
                vec![[0.22, 0.05], [0.14, 0.95]],
                vec![[0.52, 0.05], [0.44, 0.95]],
                vec![[0.02, 0.34], [0.64, 0.34]],
                vec![[0.0, 0.67], [0.62, 0.67]],
            ],
        ),
        _ => return None,
    })
}

fn stroke(points: &[Point], half: f64) -> impl Iterator<Item = Part> + '_ {
    points.windows(2).map(move |p| Part::Line(p[0], p[1], half))
}

/// Text in the middle of `room` (width and height) around `middle`; `heavy` is a stroke's part of the letters' height.
fn text(words: &str, room: Point, middle: Point, heavy: f64) -> Option<Vec<Part>> {
    let letters: Vec<_> = words.chars().map(letter).collect::<Option<_>>()?;
    let gap = heavy + 0.17;
    let wide = letters.iter().map(|l| l.0).sum::<f64>() + gap * (letters.len().checked_sub(1)? as f64);
    let scale = (room[1] / (1.0 + heavy)).min(room[0] / (wide + heavy));
    let mut left = middle[0] - wide * scale / 2.0;
    let mut parts = Vec::new();
    for (width, strokes) in letters {
        for points in strokes {
            let points: Vec<Point> =
                points.iter().map(|p| [left + p[0] * scale, middle[1] + (p[1] - 0.5) * scale]).collect();
            parts.extend(stroke(&points, heavy * scale / 2.0));
        }
        left += (width + gap) * scale;
    }
    Some(parts)
}

/// A box with round corners: half its width and height.
fn slab(middle: Point, half: Point, round: f64) -> Part {
    let (x, y) = (half[0] - round, half[1] - round);
    Part::Blob([[-x, -y], [x, -y], [x, y], [-x, y]].map(|p| [middle[0] + p[0], middle[1] + p[1]]).to_vec(), round)
}

/// A PlayStation controller's sign for a button; `wide` is the room to both sides, in discs.
pub(super) fn playstation(control: Control, wide: f64) -> Option<Picture> {
    const HALF: f64 = 0.052;
    let sign = |points: &[Point]| Picture { sign: Ink::of(stroke(points, HALF).collect()), ..Picture::default() };
    let named = |words: &str, base: Part, room: Point, y: f64| {
        Some(Picture {
            base: Some(Ink::of(vec![base])),
            sign: Ink::of(text(words, room, [0.0, y], 0.2)?),
            edge: Ink::default(),
        })
    };
    let wide = wide.clamp(1.0, 1.2) / 2.0;
    match control {
        Control::A => {
            const D: f64 = 0.225;
            let mut cross = sign(&[[-D, -D], [D, D]]);
            cross.sign.add.extend(stroke(&[[-D, D], [D, -D]], HALF));
            Some(cross)
        }
        Control::B => Some(sign(&arc([0.0; 2], [0.265; 2], 0.0, 360.0))),
        Control::X => {
            const D: f64 = 0.225;
            Some(sign(&[[-D, -D], [D, -D], [D, D], [-D, D], [-D, -D]]))
        }
        Control::Y => Some(sign(&[[0.0, -0.31], [0.285, 0.185], [-0.285, 0.185], [0.0, -0.31]])),
        // Shoulder buttons are low and wide, triggers tall with a round top, as on the controller.
        Control::Lb | Control::Rb => {
            let words = if control == Control::Lb { "L1" } else { "R1" };
            named(words, slab([0.0; 2], [wide, 0.36], 0.17), [0.8, 0.46], 0.0)
        }
        Control::Lt | Control::Rt => {
            let words = if control == Control::Lt { "L2" } else { "R2" };
            let (x, r) = (wide - 0.07, 0.1);
            let top = arc([0.0, -0.12], [x - r, 0.36 - r], 180.0, 360.0);
            named(words, Part::Blob(joined(&[&top, &[[x - r, 0.46 - r], [r - x, 0.46 - r]]]), r), [0.8, 0.46], 0.06)
        }
        Control::Ls | Control::Rs => {
            let words = if control == Control::Ls { "L3" } else { "R3" };
            named(words, Part::Line([0.0; 2], [0.0; 2], 0.5), [0.7, 0.46], 0.0)
        }
        // The touchpad: a wide plate, narrower at its lower edge, with a line along its inside.
        Control::View => {
            let plate = |by: f64| {
                let (x, y) = (wide - 0.1 - by, 0.31 - 0.1 - by);
                Part::Blob(vec![[-x, -y], [x, -y], [x - 0.09, y], [0.09 - x, y]], 0.1)
            };
            Some(Picture {
                base: Some(Ink::of(vec![plate(0.0)])),
                sign: Ink { add: vec![plate(0.07)], cut: vec![plate(0.125)] },
                edge: Ink::default(),
            })
        }
        // The options button: a small upright pill with three lines above it.
        Control::Menu => {
            let line = |y: f64| Part::Line([-0.17, y], [0.17, y], 0.042);
            let pill = Part::Line([0.0, 0.14], [0.0, 0.28], 0.2);
            Some(Picture { base: Some(Ink::of(vec![line(-0.44), line(-0.305), line(-0.17), pill])), ..Picture::default() })
        }
        Control::Other => None,
    }
}

/// Half a cap's height, and how round its corners are: they stay inside the ring that the title puts around a button that
/// has to be held.
const TALL: f64 = 0.45;
const ROUND: f64 = 0.165;

/// A key cap with the key's name on it. `None` when the name is empty or has a sign that is not drawn here.
pub(super) fn key(name: &str, wide: f64) -> Option<Picture> {
    /// The middle of the upper face: a key's front is seen a little from above.
    const FACE: Point = [0.0, -0.045];
    let line = |points: &[Point]| stroke(points, 0.055).collect::<Vec<_>>();
    let word = name.trim().to_ascii_lowercase();
    let mut half = TALL;
    let arrow = |turn: u32| {
        let turned = |[x, y]: Point| match turn {
            0 => [x, y],
            1 => [-y, x],
            2 => [-x, -y],
            _ => [y, -x],
        };
        let points = [[0.0, -0.21], [0.21, 0.02], [0.0, 0.21], [-0.21, 0.02]].map(turned).map(|p| [p[0] + FACE[0], p[1] + FACE[1]]);
        [line(&[points[2], points[0], points[1]]), line(&[points[0], points[3]])].concat()
    };
    let sign = match word.as_str() {
        "" => return None,
        "space" | "spacebar" => {
            half = (wide / 2.0).clamp(TALL, 0.6);
            let x = half - 0.19;
            line(&[[-x, -0.06], [-x, 0.12], [x, 0.12], [x, -0.06]])
        }
        "shift" | "left shift" | "right shift" | "lshift" | "rshift" => {
            let outline = [[0.0, -0.31], [0.26, -0.03], [0.12, -0.03], [0.12, 0.2], [-0.12, 0.2], [-0.12, -0.03], [-0.26, -0.03]];
            vec![Part::Blob(outline.to_vec(), 0.03)]
        }
        "enter" | "return" => {
            let mut parts = line(&[[0.22, -0.22], [0.22, 0.06], [-0.22, 0.06]]);
            parts.extend(line(&[[-0.07, -0.1], [-0.23, 0.06], [-0.07, 0.2]]));
            parts
        }
        "up" => arrow(0),
        "right" => arrow(1),
        "down" => arrow(2),
        "left" | "backspace" => arrow(3),
        "left mouse" => return Some(mouse(-1.0)),
        "right mouse" => return Some(mouse(1.0)),
        "middle mouse" => return Some(mouse(0.0)),
        _ => {
            let short = match word.as_str() {
                "escape" => "Esc",
                "control" | "left ctrl" | "right ctrl" => "Ctrl",
                "caps lock" => "Caps",
                "left alt" | "right alt" | "option" => "Alt",
                _ => name.trim(),
            };
            let (room, heavy) = match short.chars().count() {
                1 => ([0.6, 0.6], 0.18),
                2 => ([0.66, 0.5], 0.18),
                count => {
                    half = (wide / 2.0).clamp(TALL, if count > 3 { 0.65 } else { 0.56 });
                    ([2.0 * half - 0.16, 0.46], if count > 3 { 0.21 } else { 0.19 })
                }
            };
            text(short, room, FACE, heavy)?
        }
    };
    Some(Picture { base: Some(cap(half)), sign: Ink::of(sign), edge: lip(half) })
}

/// A mouse from above, without a cap; the button that is meant is filled: `-1.0` the left one, `1.0` the right one, `0.0`
/// the wheel.
fn mouse(button: f64) -> Picture {
    const SPLIT: f64 = 0.028;
    let mut sign: Vec<Part> = stroke(&[[-0.27, -0.03], [0.27, -0.03]], SPLIT).collect();
    if button == 0.0 {
        sign.extend(stroke(&[[0.0, -0.4], [0.0, -0.03]], SPLIT));
        sign.extend(stroke(&[[0.0, -0.27], [0.0, -0.19]], 0.075));
    } else {
        let inside = [[0.05, -0.08], [0.05, -0.35], [0.1, -0.34], [0.165, -0.29], [0.215, -0.2], [0.215, -0.08]];
        sign.push(Part::Blob(inside.map(|[x, y]| [button * x, y]).to_vec(), 0.045));
        sign.extend(stroke(&[[0.0, -0.4], [0.0, -0.03]], SPLIT));
    }
    Picture {
        base: Some(Ink::of(vec![slab([0.0; 2], [0.345, 0.48], 0.3)])),
        sign: Ink::of(sign),
        edge: Ink::default(),
    }
}

fn cap(half: f64) -> Ink {
    Ink::of(vec![slab([0.0; 2], [half, TALL], ROUND)])
}

/// What of the cap is seen below its upper face, a little in from the cap's edge.
fn lip(half: f64) -> Ink {
    const IN: f64 = 0.033;
    Ink {
        add: vec![slab([0.0; 2], [half - IN, TALL - IN], ROUND - IN)],
        cut: vec![slab([0.0, -0.05], [half - IN, TALL - IN - 0.05], ROUND - IN)],
    }
}

/// The plain disc of a face button.
pub(super) fn disc() -> Ink {
    Ink::of(vec![Part::Line([0.0; 2], [0.0; 2], 0.5)])
}
