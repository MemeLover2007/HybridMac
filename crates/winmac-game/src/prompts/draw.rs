//! The button pictures as drawings of our own: the signs of the other controllers, and key caps.
//!
//! A drawing is a few strokes and rounded blobs. What they cover together is traced once into closed outlines, so nothing
//! overlaps in the movie and no font is needed. Lengths are in parts of the disc of a face button, around its middle, y down.

use super::sign::{Button, Family};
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
    #[cfg(test)]
    pub(super) fn outlines(&self, fill: usize, size: f64, middle: Point) -> Vec<Outline> {
        self.traced().outlines(fill, size, middle)
    }

    /// The outlines of what is covered, in parts of a disc. This is what takes time.
    pub(super) fn traced<'a>(&'a self) -> Trace {
        let Some(reach) = self.add.iter().map(Part::reach).reduce(|a, b| {
            [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
        }) else {
            return Trace::default();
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
            outlines.push(simpler(&points));
        }
        Trace(outlines)
    }
}

/// Closed outlines in parts of a disc, around its middle.
#[derive(Clone, Debug, Default)]
pub(super) struct Trace(Vec<Vec<Point>>);

impl Trace {
    pub(super) fn outlines(&self, fill: usize, size: f64, middle: Point) -> Vec<Outline> {
        let mut outlines = Vec::new();
        for points in &self.0 {
            let mut corners: Vec<Spot> = points
                .iter()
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

/// The capital letter, where that is one letter: a key with \u{df} on it is not one with S.
pub(super) fn upper(sign: char) -> char {
    let mut capital = sign.to_uppercase();
    match (capital.next(), capital.next()) {
        (Some(capital), None) => capital,
        _ => sign,
    }
}

/// A letter one high: how wide it is, and its strokes.
fn letter(sign: char) -> Option<(f64, Vec<Vec<Point>>)> {
    let bowl = |x: f64, y: f64, rx: f64, ry: f64| arc([x, y], [rx, ry], -90.0, 90.0);
    let ring = |x: f64, y: f64, rx: f64, ry: f64| arc([x, y], [rx, ry], 0.0, 360.0);
    Some(match upper(sign) {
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
        '*' => (
            0.44,
            vec![vec![[0.22, 0.2], [0.22, 0.7]], vec![[0.0, 0.32], [0.44, 0.58]], vec![[0.44, 0.32], [0.0, 0.58]]],
        ),
        '<' => (0.5, vec![vec![[0.5, 0.16], [0.0, 0.52], [0.5, 0.88]]]),
        '>' => (0.5, vec![vec![[0.0, 0.16], [0.5, 0.52], [0.0, 0.88]]]),
        ':' => (0.0, vec![vec![[0.0, 0.3], [0.0, 0.3]], vec![[0.0, 0.85], [0.0, 0.85]]]),
        '_' => (0.56, vec![vec![[0.0, 1.0], [0.56, 1.0]]]),
        '|' => (0.0, vec![vec![[0.0, -0.05], [0.0, 1.05]]]),
        '!' => (0.0, vec![vec![[0.0, 0.0], [0.0, 0.64]], vec![[0.0, 1.0], [0.0, 1.0]]]),
        '?' => (
            0.54,
            vec![joined(&[&arc([0.27, 0.27], [0.27, 0.27], -170.0, 60.0), &[[0.27, 0.6], [0.27, 0.68]]]), vec![[0.27, 1.0], [0.27, 1.0]]],
        ),
        '"' => (0.24, vec![vec![[0.0, 0.0], [0.0, 0.26]], vec![[0.24, 0.0], [0.24, 0.26]]]),
        '(' => (0.2, vec![arc([0.42, 0.5], [0.42, 0.62], 240.0, 120.0)]),
        ')' => (0.2, vec![arc([-0.22, 0.5], [0.42, 0.62], -60.0, 60.0)]),
        '$' => (
            0.6,
            vec![
                joined(&[
                    &arc([0.3, 0.3], [0.27, 0.2], -25.0, -270.0),
                    &arc([0.3, 0.7], [0.29, 0.2], -90.0, 155.0),
                ]),
                vec![[0.3, -0.05], [0.3, 1.05]],
            ],
        ),
        '&' => (
            0.74,
            vec![vec![
                [0.74, 1.0], [0.16, 0.34], [0.14, 0.16], [0.28, 0.0], [0.44, 0.06], [0.48, 0.2], [0.38, 0.36], [0.1, 0.58], [0.0, 0.76], [0.1, 0.94],
                [0.28, 1.0], [0.48, 0.92], [0.7, 0.54],
            ]],
        ),
        '\u{a7}' => (
            0.5,
            vec![
                arc([0.25, 0.17], [0.22, 0.17], -20.0, -250.0),
                arc([0.25, 0.5], [0.25, 0.19], 0.0, 360.0),
                arc([0.25, 0.83], [0.22, 0.17], -70.0, 160.0),
            ],
        ),
        '\u{b2}' => (0.38, vec![joined(&[&arc([0.19, 0.17], [0.18, 0.17], -165.0, 28.0), &[[0.0, 0.58], [0.38, 0.58]]])]),
        '\u{ab}' => (0.56, vec![vec![[0.26, 0.24], [0.0, 0.52], [0.26, 0.8]], vec![[0.56, 0.24], [0.3, 0.52], [0.56, 0.8]]]),
        '\u{ba}' | '\u{b0}' => (0.36, vec![ring(0.18, 0.18, 0.18, 0.18)]),
        '~' => (0.6, vec![vec![[0.0, 0.6], [0.1, 0.46], [0.22, 0.44], [0.38, 0.58], [0.5, 0.56], [0.6, 0.42]]]),
        '^' => (0.44, vec![vec![[0.0, 0.34], [0.22, 0.0], [0.44, 0.34]]]),
        '\u{b4}' => (0.16, vec![vec![[0.16, 0.0], [0.0, 0.22]]]),
        '\u{a8}' => (0.34, vec![vec![[0.0, 0.08], [0.0, 0.08]], vec![[0.34, 0.08], [0.34, 0.08]]]),
        '\u{df}' => (
            0.6,
            vec![joined(&[
                &[[0.0, 1.0], [0.0, 0.27]],
                &arc([0.27, 0.25], [0.27, 0.25], 180.0, 360.0 + 60.0),
                &arc([0.31, 0.74], [0.29, 0.26], -90.0, 120.0),
            ])],
        ),
        '\u{c6}' => (
            0.98,
            vec![vec![[0.0, 1.0], [0.44, 0.0], [0.98, 0.0]], vec![[0.5, 0.0], [0.5, 1.0], [0.98, 1.0]], vec![[0.5, 0.49], [0.9, 0.49]], vec![[0.15, 0.68], [0.5, 0.68]]],
        ),
        // Cyrillic letters that lie on a key with a sign: the others are on keys with a Latin one.
        '\u{425}' => return letter('X'),
        '\u{42a}' => (0.7, vec![joined(&[&[[0.0, 0.0], [0.16, 0.0], [0.16, 0.46]], &bowl(0.42, 0.73, 0.27, 0.27), &[[0.16, 1.0], [0.16, 0.46]]])]),
        '\u{416}' => (
            0.94,
            vec![
                vec![[0.47, 0.0], [0.47, 1.0]],
                vec![[0.02, 0.0], [0.47, 0.54], [0.92, 0.0]],
                vec![[0.0, 1.0], [0.34, 0.4]],
                vec![[0.94, 1.0], [0.6, 0.4]],
            ],
        ),
        '\u{42d}' => (0.68, vec![arc([0.3, 0.5], [0.38, 0.5], -135.0, 135.0), vec![[0.22, 0.5], [0.66, 0.5]]]),
        '\u{411}' => (0.62, vec![joined(&[&[[0.54, 0.0], [0.0, 0.0], [0.0, 0.46]], &bowl(0.34, 0.73, 0.27, 0.27), &[[0.0, 1.0], [0.0, 0.46]]])]),
        '\u{42e}' => (1.0, vec![vec![[0.0, 0.0], [0.0, 1.0]], vec![[0.0, 0.5], [0.28, 0.5]], ring(0.64, 0.5, 0.36, 0.5)]),
        '\u{404}' => (0.68, vec![arc([0.38, 0.5], [0.38, 0.5], -45.0, -315.0), vec![[0.02, 0.5], [0.46, 0.5]]]),
        '\u{490}' => (0.54, vec![vec![[0.54, -0.12], [0.54, 0.0], [0.0, 0.0], [0.0, 1.0]]]),
        '#' => (
            0.64,
            vec![
                vec![[0.22, 0.05], [0.14, 0.95]],
                vec![[0.52, 0.05], [0.44, 0.95]],
                vec![[0.02, 0.34], [0.64, 0.34]],
                vec![[0.0, 0.67], [0.62, 0.67]],
            ],
        ),
        other => return accented(other),
    })
}

/// A letter with a mark: the letter gets lower, and the mark stands over it, under it or on it.
fn accented(sign: char) -> Option<(f64, Vec<Vec<Point>>)> {
    let (plain, mark) = MARKED.iter().find_map(|(mark, pairs)| {
        let mut pairs = pairs.chars();
        while let (Some(with), Some(plain)) = (pairs.next(), pairs.next()) {
            if with == sign {
                return Some((plain, *mark));
            }
        }
        None
    })?;
    let (width, mut strokes) = letter(plain)?;
    let middle = width / 2.0;
    let over = !matches!(mark, Mark::Stroke | Mark::Bar | Mark::Below | Mark::Tail);
    let (top, high) = if over { (0.3, 0.7) } else if mark == Mark::Stroke || mark == Mark::Bar { (0.0, 1.0) } else { (0.0, 0.82) };
    for p in strokes.iter_mut().flatten() {
        p[1] = top + p[1] * high;
    }
    let dot = |x: f64| vec![[middle + x, 0.05], [middle + x, 0.05]];
    match mark {
        Mark::Acute => strokes.push(vec![[middle + 0.12, -0.03], [middle - 0.06, 0.13]]),
        Mark::Grave => strokes.push(vec![[middle - 0.12, -0.03], [middle + 0.06, 0.13]]),
        Mark::Double => strokes.extend([-0.12, 0.12].map(|x| vec![[middle + x + 0.08, -0.03], [middle + x - 0.04, 0.13]])),
        Mark::Roof => strokes.push(vec![[middle - 0.17, 0.13], [middle, -0.03], [middle + 0.17, 0.13]]),
        Mark::Hook => strokes.push(vec![[middle - 0.17, -0.03], [middle, 0.13], [middle + 0.17, -0.03]]),
        Mark::Bow => strokes.push(arc([middle, -0.05], [0.17, 0.16], 170.0, 10.0)),
        Mark::Dots => strokes.extend([dot(-0.17), dot(0.17)]),
        Mark::Dot => strokes.push(dot(0.0)),
        Mark::Ring => strokes.push(arc([middle, 0.07], [0.12, 0.12], 0.0, 360.0)),
        Mark::Wave => strokes.push(vec![[middle - 0.2, 0.12], [middle - 0.1, 0.0], [middle + 0.08, 0.1], [middle + 0.2, -0.02]]),
        Mark::Below => strokes.push(vec![[middle + 0.02, 0.92], [middle + 0.1, 1.02], [middle - 0.06, 1.12]]),
        Mark::Tail => strokes.push(vec![[width - 0.02, 0.84], [width - 0.12, 1.02], [width + 0.02, 1.1]]),
        Mark::Stroke => strokes.push(vec![[middle + 0.34, -0.06], [middle - 0.34, 1.06]]),
        Mark::Bar => strokes.push(vec![[-0.14, 0.5], [0.24, 0.5]]),
    }
    Some((width, strokes))
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Acute,
    Grave,
    Double,
    Roof,
    Hook,
    Bow,
    Dots,
    Dot,
    Ring,
    Wave,
    Below,
    Tail,
    Stroke,
    Bar,
}

/// The letters that keyboards have on a key of their own besides A to Z, each before the one it is made of.
const MARKED: [(Mark, &str); 14] = [
    (Mark::Acute, "\u{c1}A\u{c9}E\u{cd}I\u{d3}O\u{da}U\u{dd}Y\u{106}C\u{143}N\u{15a}S\u{179}Z"),
    (Mark::Grave, "\u{c0}A\u{c8}E\u{cc}I\u{d2}O\u{d9}U"),
    (Mark::Double, "\u{150}O\u{170}U"),
    (Mark::Roof, "\u{c2}A\u{ca}E\u{ce}I\u{d4}O\u{db}U"),
    (Mark::Hook, "\u{10c}C\u{10e}D\u{11a}E\u{147}N\u{158}R\u{160}S\u{164}T\u{17d}Z\u{13d}L"),
    (Mark::Bow, "\u{102}A\u{11e}G\u{40e}Y"),
    (Mark::Dots, "\u{c4}A\u{cb}E\u{cf}I\u{d6}O\u{dc}U\u{401}E\u{407}I"),
    (Mark::Dot, "\u{130}I\u{17b}Z\u{116}E"),
    (Mark::Ring, "\u{c5}A\u{16e}U"),
    (Mark::Wave, "\u{c3}A\u{d1}N\u{d5}O"),
    (Mark::Below, "\u{c7}C\u{15e}S\u{218}S\u{21a}T\u{162}T"),
    (Mark::Tail, "\u{104}A\u{118}E\u{12e}I\u{172}U"),
    (Mark::Stroke, "\u{d8}O"),
    (Mark::Bar, "\u{110}D\u{141}L"),
];

/// Every single sign that a cap can have, for [`super::sign::all`].
pub(super) fn written() -> impl Iterator<Item = char> {
    const OTHERS: &str = "-=[]\\;'`,./<>+*#:_|!?\"()$&\u{a7}\u{b2}\u{ab}\u{ba}\u{b0}~^\u{b4}\u{a8}\u{df}\u{c6}\u{425}\u{42a}\u{416}\u{42d}\u{411}\u{42e}\u{404}\u{490}";
    ('A'..='Z').chain('0'..='9').chain(OTHERS.chars()).chain(MARKED.iter().flat_map(|(_, pairs)| pairs.chars().step_by(2)))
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
        Control::Up | Control::Down | Control::Left | Control::Right | Control::Other => None,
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
        "m4" | "m5" => return mouse_with(&word[1..], None),
        "wheel up" => return mouse_with("", Some(-1.0)),
        "wheel down" => return mouse_with("", Some(1.0)),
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
                // "Num7" and the like are said in two lines: in one they are too small to read.
                _ if short.len() > 3 && short.to_ascii_lowercase().starts_with("num") => {
                    let mut parts = text("Num", [0.7, 0.24], [0.0, -0.21], 0.2)?;
                    parts.extend(text(&short[3..], [0.5, 0.36], [0.0, 0.12], 0.2)?);
                    return Some(Picture { base: Some(cap(half)), sign: Ink::of(parts), edge: lip(half) });
                }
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

/// A mouse with what is no button on its top: a number (a button at its side), or the wheel turned up (`-1.0`) or down.
fn mouse_with(number: &str, turned: Option<f64>) -> Option<Picture> {
    let mut picture = mouse(0.0);
    let mut sign: Vec<Part> = match turned {
        None => text(number, [0.4, 0.36], [0.0, 0.2], 0.2)?,
        Some(way) => stroke(&[[-0.15, 0.19 - way * 0.085], [0.0, 0.19 + way * 0.085], [0.15, 0.19 - way * 0.085]], 0.05).collect(),
    };
    if turned.is_none() {
        // The button at its side stands out a little, to the left.
        picture.base.as_mut()?.add.push(slab([-0.35, 0.0], [0.09, 0.16], 0.06));
        sign.extend(stroke(&[[-0.27, -0.03], [0.27, -0.03]], 0.028));
        sign.extend(stroke(&[[0.0, -0.4], [0.0, -0.03]], 0.028));
        picture.sign.add.clear();
    }
    picture.sign.add.extend(sign);
    Some(picture)
}

/// A plain plate or disc with a word on it.
fn plate(words: &str, base: Part, room: Point, y: f64) -> Option<Picture> {
    Some(Picture { base: Some(Ink::of(vec![base])), sign: Ink::of(text(words, room, [0.0, y], 0.2)?), edge: Ink::default() })
}

fn round() -> Part {
    Part::Line([0.0; 2], [0.0; 2], 0.5)
}

/// What a controller has besides the buttons that the title knows, and all of a Nintendo one's: each is drawn whole.
pub(super) fn other(family: Family, spot: Button) -> Option<Picture> {
    let on_disc = |sign: Vec<Part>| Some(Picture { base: Some(disc()), sign: Ink::of(sign), edge: Ink::default() });
    match (family, spot) {
        (_, Button::Up | Button::Down | Button::Left | Button::Right) => {
            // A cross on a disc, and the arm that is meant filled.
            let arm = |[x, y]: Point| Part::Line([x * 0.14, y * 0.14], [x * 0.3, y * 0.3], 0.085);
            let ways = [(Button::Up, [0.0, -1.0]), (Button::Down, [0.0, 1.0]), (Button::Left, [-1.0, 0.0]), (Button::Right, [1.0, 0.0])];
            let mut sign = Ink::default();
            for (way, to) in ways {
                sign.add.push(arm(to));
                if way != spot {
                    sign.cut.push(Part::Line([to[0] * 0.14, to[1] * 0.14], [to[0] * 0.3, to[1] * 0.3], 0.045));
                }
            }
            Some(Picture { base: Some(disc()), sign, edge: Ink::default() })
        }
        // Three rays over a small upright pill: the other one has three lines (`playstation`, `Menu`).
        (Family::PlayStation, Button::Create) => {
            let ray = |x: f64| Part::Line([x * 0.55, -0.2], [x, -0.42], 0.042);
            let pill = Part::Line([0.0, 0.14], [0.0, 0.28], 0.2);
            Some(Picture { base: Some(Ink::of(vec![ray(-0.2), ray(0.0), ray(0.2), pill])), ..Picture::default() })
        }
        (Family::Nintendo, Button::South) => plate("B", round(), [0.5, 0.5], 0.0),
        (Family::Nintendo, Button::East) => plate("A", round(), [0.5, 0.5], 0.0),
        (Family::Nintendo, Button::West) => plate("Y", round(), [0.5, 0.5], 0.0),
        (Family::Nintendo, Button::North) => plate("X", round(), [0.5, 0.5], 0.0),
        (Family::Nintendo, Button::L1 | Button::R1) => {
            plate(if spot == Button::L1 { "L" } else { "R" }, slab([0.0; 2], [0.5, 0.36], 0.17), [0.8, 0.46], 0.0)
        }
        (Family::Nintendo, Button::L2 | Button::R2) => {
            plate(if spot == Button::L2 { "ZL" } else { "ZR" }, slab([0.0; 2], [0.5, 0.46], 0.2), [0.8, 0.46], 0.0)
        }
        (Family::Nintendo, Button::Create) => on_disc(stroke(&[[-0.22, 0.0], [0.22, 0.0]], 0.06).collect()),
        (Family::Nintendo, Button::Options) => {
            on_disc(stroke(&[[-0.22, 0.0], [0.22, 0.0]], 0.06).chain(stroke(&[[0.0, -0.22], [0.0, 0.22]], 0.06)).collect())
        }
        // The button for a picture of the screen: a dot in a square, or an arrow out of a tray.
        (Family::Nintendo, Button::Share) => {
            let mut sign: Vec<Part> = stroke(&[[-0.24, -0.24], [0.24, -0.24], [0.24, 0.24], [-0.24, 0.24], [-0.24, -0.24]], 0.045).collect();
            sign.push(Part::Line([0.0; 2], [0.0; 2], 0.11));
            on_disc(sign)
        }
        (_, Button::Share) => {
            let mut sign: Vec<Part> = stroke(&[[-0.14, -0.14], [0.0, -0.28], [0.14, -0.14]], 0.045).collect();
            sign.extend(stroke(&[[0.0, -0.26], [0.0, 0.08]], 0.045));
            sign.extend(stroke(&[[-0.24, 0.0], [-0.24, 0.24], [0.24, 0.24], [0.24, 0.0]], 0.045));
            on_disc(sign)
        }
        (_, Button::Paddle1 | Button::Paddle2 | Button::Paddle3 | Button::Paddle4) => {
            let words = match spot {
                Button::Paddle1 => "P1",
                Button::Paddle2 => "P2",
                Button::Paddle3 => "P3",
                _ => "P4",
            };
            plate(words, slab([0.0; 2], [0.5, 0.36], 0.17), [0.8, 0.46], 0.0)
        }
        _ => None,
    }
}

/// For a button of the game that is on nothing at all.
pub(super) fn nothing() -> Option<Picture> {
    plate("none", slab([0.0; 2], [0.5, 0.3], 0.13), [0.8, 0.3], 0.0)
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
