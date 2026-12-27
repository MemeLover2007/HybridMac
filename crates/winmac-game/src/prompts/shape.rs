//! The vector shapes of a small UI movie (`DefineShape` 1 to 4): read whole, written with solid colours.
//!
//! Everything read is checked against the end of the data. A shape that is cut short or crooked is `None`, never a panic.

/// Red, green, blue, alpha.
pub type Colour = [u8; 4];
/// A place in twips (a twentieth of a pixel), y down.
pub type Spot = (i32, i32);

/// No coordinate of a small picture is further out, so sums of a few of them always fit.
const FAR: i32 = 1 << 24;

/// Bits, the highest of each byte first.
pub(super) struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Bits<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    pub(super) fn get(&mut self, count: u32) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..count.min(32) {
            let byte = *self.bytes.get(self.at / 8)?;
            value = value << 1 | u32::from(byte >> (7 - self.at % 8) & 1);
            self.at += 1;
        }
        Some(value)
    }

    pub(super) fn signed(&mut self, count: u32) -> Option<i32> {
        if count == 0 {
            return Some(0);
        }
        let shift = 32 - count.min(32);
        Some((self.get(count)? << shift).cast_signed() >> shift)
    }

    fn near(&mut self, count: u32) -> Option<i32> {
        self.signed(count).filter(|v| (-FAR..FAR).contains(v))
    }

    pub(super) fn byte(&mut self) -> Option<u8> {
        self.align();
        self.get(8).and_then(|v| u8::try_from(v).ok())
    }

    fn word(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes([self.byte()?, self.byte()?]))
    }

    /// To the start of the next byte.
    pub(super) fn align(&mut self) {
        self.at = self.at.next_multiple_of(8);
    }

    /// How many whole bytes are used up.
    pub(super) fn used(&self) -> usize {
        self.at.div_ceil(8)
    }

    /// Left, top, right, bottom (the file has them as x min, x max, y min, y max).
    pub(super) fn rectangle(&mut self) -> Option<[i32; 4]> {
        self.align();
        let n = self.get(5)?;
        let (left, right, top, bottom) = (self.near(n)?, self.near(n)?, self.near(n)?, self.near(n)?);
        self.align();
        Some([left, top, right, bottom])
    }

    /// `x' = a x + c y + e`, `y' = b x + d y + f`, as `[a, b, c, d, e, f]`.
    pub(super) fn matrix(&mut self) -> Option<[f64; 6]> {
        self.align();
        let mut pair = |rest: f64| -> Option<[f64; 2]> {
            if self.get(1)? == 0 {
                return Some([rest; 2]);
            }
            let n = self.get(5)?;
            Some([f64::from(self.signed(n)?) / 65536.0, f64::from(self.signed(n)?) / 65536.0])
        };
        let [a, d] = pair(1.0)?;
        let [b, c] = pair(0.0)?;
        let n = self.get(5)?;
        let (e, f) = (self.near(n)?, self.near(n)?);
        self.align();
        Some([a, b, c, d, f64::from(e), f64::from(f)])
    }
}

/// One edge with the colours on its two sides, as places in [`Shape::fills`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub from: Spot,
    /// A curve's control point.
    pub control: Option<Spot>,
    pub to: Spot,
    /// The file's two fill numbers of the edge ("0" and "1").
    pub sides: [Option<usize>; 2],
}

/// A shape as it is drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    pub fills: Vec<Colour>,
    pub edges: Vec<Edge>,
}

/// What one fill of a shape covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    pub colour: Colour,
    /// Square twips.
    pub area: f64,
    /// Left, top, right, bottom.
    pub bounds: [f64; 4],
}

impl Shape {
    /// The body of a `DefineShape` tag, `version` 1 to 4.
    #[must_use]
    pub fn read(body: &[u8], version: u8) -> Option<Self> {
        let mut bits = Bits::new(body.get(2..)?);
        bits.rectangle()?;
        if version == 4 {
            bits.rectangle()?;
            bits.byte()?;
        }
        let mut shape = Self::default();
        let mut base = 0;
        let (mut fill_bits, mut line_bits) = shape.styles(&mut bits, version)?;
        let mut pen: Spot = (0, 0);
        let mut sides = [None; 2];
        loop {
            if bits.get(1)? == 0 {
                let flags = bits.get(5)?;
                if flags == 0 {
                    return Some(shape);
                }
                if flags & 1 != 0 {
                    let n = bits.get(5)?;
                    pen = (bits.near(n)?, bits.near(n)?);
                }
                for (side, flag) in [(0, 2), (1, 4)] {
                    if flags & flag != 0 {
                        let number = bits.get(fill_bits)? as usize;
                        sides[side] = (number > 0).then(|| base + number - 1);
                    }
                }
                if flags & 8 != 0 {
                    bits.get(line_bits)?;
                }
                if flags & 16 != 0 {
                    base = shape.fills.len();
                    (fill_bits, line_bits) = shape.styles(&mut bits, version)?;
                    sides = [None; 2];
                }
                if sides.iter().flatten().any(|&fill| fill >= shape.fills.len()) {
                    return None;
                }
                continue;
            }
            let straight = bits.get(1)? == 1;
            let n = bits.get(4)? + 2;
            let from = pen;
            let control = if straight {
                let (x, y) = if bits.get(1)? == 1 {
                    (bits.signed(n)?, bits.signed(n)?)
                } else if bits.get(1)? == 1 {
                    (0, bits.signed(n)?)
                } else {
                    (bits.signed(n)?, 0)
                };
                pen = step(pen, x, y)?;
                None
            } else {
                let control = step(pen, bits.signed(n)?, bits.signed(n)?)?;
                pen = step(control, bits.signed(n)?, bits.signed(n)?)?;
                Some(control)
            };
            shape.edges.push(Edge { from, control, to: pen, sides });
        }
    }

    /// The fill and line styles, then how many bits their numbers take.
    fn styles(&mut self, bits: &mut Bits, version: u8) -> Option<(u32, u32)> {
        let count = |bits: &mut Bits| -> Option<u16> {
            let short = bits.byte()?;
            if short == 0xFF && version > 1 { bits.word() } else { Some(u16::from(short)) }
        };
        for _ in 0..count(bits)? {
            let colour = fill(bits, version)?;
            self.fills.push(colour);
        }
        for _ in 0..count(bits)? {
            bits.word()?;
            if version < 4 {
                colour(bits, version)?;
                continue;
            }
            let flags = bits.word()?;
            if flags >> 4 & 3 == 2 {
                bits.word()?;
            }
            if flags & 8 != 0 { fill(bits, version)? } else { colour(bits, version)? };
        }
        bits.align();
        Some((bits.get(4)?, bits.get(4)?))
    }

    /// What each fill covers, the largest first; fills that cover nothing are left out.
    #[must_use]
    pub fn patches(&self) -> Vec<Patch> {
        let mut patches: Vec<Patch> = self
            .fills
            .iter()
            .enumerate()
            .filter_map(|(number, &colour)| {
                let mut area = 0.0;
                let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
                for edge in self.edges.iter().filter(|e| e.sides[0] != e.sides[1] && e.sides.contains(&Some(number))) {
                    area += if edge.sides[1] == Some(number) { sweep(edge) } else { -sweep(edge) };
                    for (x, y) in [edge.from, edge.to] {
                        let (x, y) = (f64::from(x), f64::from(y));
                        bounds = [bounds[0].min(x), bounds[1].min(y), bounds[2].max(x), bounds[3].max(y)];
                    }
                }
                (area != 0.0).then_some(Patch { colour, area: area.abs(), bounds })
            })
            .collect();
        patches.sort_by(|a, b| b.area.total_cmp(&a.area));
        patches
    }

    /// Whether the fill numbered "1" lies to the right of its edges (`Some(true)`) or to their left; `None` when the shape
    /// does not show it.
    #[must_use]
    pub fn fills_right(&self) -> Option<bool> {
        let turn: f64 = self
            .edges
            .iter()
            .filter(|e| e.sides[0].is_none() != e.sides[1].is_none())
            .map(|e| if e.sides[1].is_some() { sweep(e) } else { -sweep(e) })
            .sum();
        (turn != 0.0).then_some(turn > 0.0)
    }
}

fn step(from: Spot, x: i32, y: i32) -> Option<Spot> {
    let near = |v: i32| (-FAR..FAR).contains(&v).then_some(v);
    Some((near(from.0 + x)?, near(from.1 + y)?))
}

/// The area between an edge and the origin; above zero when it turns clockwise on the screen.
fn sweep(edge: &Edge) -> f64 {
    let cross = |a: Spot, b: Spot| f64::from(a.0) * f64::from(b.1) - f64::from(b.0) * f64::from(a.1);
    match edge.control {
        None => cross(edge.from, edge.to) / 2.0,
        Some(c) => (2.0 * cross(edge.from, c) + 2.0 * cross(c, edge.to) + cross(edge.from, edge.to)) / 6.0,
    }
}

fn colour(bits: &mut Bits, version: u8) -> Option<Colour> {
    Some([bits.byte()?, bits.byte()?, bits.byte()?, if version > 2 { bits.byte()? } else { 0xFF }])
}

/// A fill's colour: a gradient's first one, and grey for a picture.
fn fill(bits: &mut Bits, version: u8) -> Option<Colour> {
    let kind = bits.byte()?;
    match kind {
        0 => colour(bits, version),
        0x10 | 0x12 | 0x13 => {
            bits.matrix()?;
            let stops = bits.byte()? & 15;
            let mut first = None;
            for _ in 0..stops {
                bits.byte()?;
                let stop = colour(bits, version)?;
                first.get_or_insert(stop);
            }
            if kind == 0x13 {
                bits.word()?;
            }
            first
        }
        0x40..=0x43 => {
            bits.word()?;
            bits.matrix()?;
            Some([0x80, 0x80, 0x80, 0xFF])
        }
        _ => None,
    }
}

/// A closed outline to write: its corners, the inside to the right of the way round (clockwise on the screen; a hole runs
/// the other way), and which fill it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    pub corners: Vec<Spot>,
    pub fill: usize,
}

/// The opposite of [`Bits`]: what does not fill a byte yet waits in `rest`.
#[derive(Default)]
struct Pen {
    bytes: Vec<u8>,
    rest: u64,
    /// How many bits wait, fewer than eight.
    waiting: u32,
}

impl Pen {
    /// The lowest `count` bits of a number, 32 at most.
    fn put(&mut self, value: u32, count: u32) {
        self.rest = self.rest << count | u64::from(value) & ((1 << count) - 1);
        self.waiting += count;
        while self.waiting >= 8 {
            self.waiting -= 8;
            self.bytes.push((self.rest >> self.waiting & 0xFF) as u8);
        }
    }

    fn put_signed(&mut self, value: i32, count: u32) {
        self.put(value.cast_unsigned(), count);
    }

    /// Zeros up to the next whole byte.
    fn align(&mut self) {
        self.put(0, self.waiting.next_multiple_of(8) - self.waiting);
    }
}

/// How many bits hold every value with its sign.
fn width(values: &[i32]) -> u32 {
    values.iter().map(|&v| 33 - if v < 0 { v.leading_ones() } else { v.leading_zeros() }).max().unwrap_or(0)
}

/// The body of a `DefineShape3` tag: solid colours in closed outlines. `right` says on which side of an edge this movie has
/// the fill numbered "1" ([`Shape::fills_right`]). `None` when something does not fit the format.
#[must_use]
pub fn write(id: u16, fills: &[Colour], outlines: &[Outline], right: bool) -> Option<Vec<u8>> {
    if fills.is_empty() || fills.len() > 200 || outlines.iter().any(|o| o.fill >= fills.len() || o.corners.len() < 3) {
        return None;
    }
    let all = || outlines.iter().flat_map(|o| &o.corners);
    if all().any(|&(x, y)| !(-FAR..FAR).contains(&x) || !(-FAR..FAR).contains(&y)) {
        return None;
    }
    let bounds = [
        all().map(|p| p.0).min().unwrap_or(0),
        all().map(|p| p.0).max().unwrap_or(0),
        all().map(|p| p.1).min().unwrap_or(0),
        all().map(|p| p.1).max().unwrap_or(0),
    ];
    let mut pen = Pen { bytes: id.to_le_bytes().to_vec(), ..Pen::default() };
    let n = width(&bounds);
    pen.put(n, 5);
    for value in bounds {
        pen.put_signed(value, n);
    }
    pen.align();
    pen.bytes.push(u8::try_from(fills.len()).ok()?);
    for colour in fills {
        pen.bytes.push(0);
        pen.bytes.extend(colour);
    }
    pen.bytes.push(0);
    let number_bits = u32::try_from(fills.len()).ok()?.ilog2() + 1;
    pen.put(number_bits, 4);
    pen.put(0, 4);
    for outline in outlines {
        let start = *outline.corners.first()?;
        // A style record: go there, and both fill numbers (one of them "none").
        pen.put(0b0_00111, 6);
        let n = width(&[start.0, start.1]);
        pen.put(n, 5);
        pen.put_signed(start.0, n);
        pen.put_signed(start.1, n);
        let number = u32::try_from(outline.fill).ok()? + 1;
        for side in if right { [0, number] } else { [number, 0] } {
            pen.put(side, number_bits);
        }
        let mut at = start;
        for &to in outline.corners.iter().skip(1).chain([&start]) {
            let (x, y) = (to.0 - at.0, to.1 - at.1);
            if (x, y) == (0, 0) {
                continue;
            }
            let n = width(&[x, y]).max(2);
            if n > 17 {
                return None;
            }
            pen.put(0b11, 2);
            pen.put(n - 2, 4);
            pen.put(1, 1);
            pen.put_signed(x, n);
            pen.put_signed(y, n);
            at = to;
        }
    }
    pen.put(0, 6);
    pen.align();
    Some(pen.bytes)
}
