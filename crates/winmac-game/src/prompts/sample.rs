//! Movies made for the tests: button pictures of our own, built the way a drawing program writes them (curves, two colours
//! that share an edge, a shape placed away from its corner, animated sprites). Numbers and names are made up.
//!
//! The bits are put together here a second time, on purpose not with the writer of `shape.rs`.

use super::movie::tag;
use super::{Control, Icons};

/// A string of ones and zeros.
#[derive(Default)]
struct Row(Vec<bool>);

impl Row {
    fn number(&mut self, value: i64, count: usize) -> &mut Self {
        self.0.extend((0..count).rev().map(|bit| value >> bit & 1 == 1));
        self
    }

    fn bytes(&self) -> Vec<u8> {
        self.0.chunks(8).map(|c| c.iter().enumerate().map(|(n, &b)| u8::from(b) << (7 - n)).sum()).collect()
    }

    fn rectangle(&mut self, [left, top, right, bottom]: [i32; 4]) -> &mut Self {
        self.number(20, 5);
        for v in [left, right, top, bottom] {
            self.number(i64::from(v), 20);
        }
        self
    }
}

/// A closed way: its start, then straight (two numbers alike) or curved pieces, as control and end.
pub struct Way {
    pub start: (i32, i32),
    pub pieces: Vec<[(i32, i32); 2]>,
    /// The fill numbers on the two sides, from 1.
    pub sides: [u16; 2],
}

pub fn lines(points: &[(i32, i32)], sides: [u16; 2]) -> Way {
    Way { start: points[0], pieces: points[1..].iter().chain(&points[..1]).map(|&p| [p, p]).collect(), sides }
}

/// Clockwise on the screen.
pub fn round(x: i32, y: i32, r: i32, sides: [u16; 2]) -> Way {
    let at = |n: i32, r: f64| {
        let a = f64::from(n) * std::f64::consts::PI / 8.0;
        (x + (r * a.cos()).round() as i32, y + (r * a.sin()).round() as i32)
    };
    let out = f64::from(r) / (std::f64::consts::PI / 8.0).cos();
    let pieces = (0..8).map(|n| [at(2 * n + 1, out), at(2 * n + 2, f64::from(r))]).collect();
    Way { start: at(0, f64::from(r)), pieces, sides }
}

/// A `DefineShape3` tag as a drawing program would write it.
pub fn shape(id: u16, fills: &[[u8; 4]], ways: &[Way]) -> Vec<u8> {
    let mut row = Row::default();
    row.rectangle([0, 0, 1280, 1280]);
    let mut body = id.to_le_bytes().to_vec();
    body.extend(row.bytes());
    body.push(fills.len() as u8);
    for fill in fills {
        body.push(0);
        body.extend(fill);
    }
    body.push(0);
    let mut row = Row::default();
    row.number(3, 4).number(0, 4);
    for way in ways {
        row.number(0b0_00111, 6).number(18, 5);
        row.number(i64::from(way.start.0), 18).number(i64::from(way.start.1), 18);
        row.number(i64::from(way.sides[0]), 3).number(i64::from(way.sides[1]), 3);
        let mut at = way.start;
        for &[c, to] in &way.pieces {
            let from = |p: (i32, i32), q: (i32, i32)| (i64::from(p.0 - q.0), i64::from(p.1 - q.1));
            if c == to {
                let (x, y) = from(to, at);
                match (x, y) {
                    (0, y) => row.number(0b11, 2).number(13, 4).number(0b01, 2).number(y, 15),
                    (x, 0) => row.number(0b11, 2).number(13, 4).number(0b00, 2).number(x, 15),
                    (x, y) => row.number(0b11, 2).number(13, 4).number(1, 1).number(x, 15).number(y, 15),
                };
            } else {
                let ((a, b), (x, y)) = (from(c, at), from(to, c));
                row.number(0b10, 2).number(13, 4).number(a, 15).number(b, 15).number(x, 15).number(y, 15);
            }
            at = to;
        }
    }
    row.number(0, 6);
    body.extend(row.bytes());
    tag(32, &body)
}

/// Places a character, moved by some twips.
pub fn place(depth: u16, id: u16, by: (i32, i32)) -> Vec<u8> {
    let mut body = vec![if by == (0, 0) { 2 } else { 6 }];
    body.extend(depth.to_le_bytes());
    body.extend(id.to_le_bytes());
    if by != (0, 0) {
        let mut row = Row::default();
        row.number(0, 2).number(15, 5).number(i64::from(by.0), 15).number(i64::from(by.1), 15);
        body.extend(row.bytes());
    }
    tag(26, &body)
}

pub fn sprite(id: u16, frames: u16, tags: &[Vec<u8>]) -> Vec<u8> {
    let mut body = [id.to_le_bytes(), frames.to_le_bytes()].concat();
    body.extend(tags.concat());
    body.extend([0, 0]);
    tag(39, &body)
}

pub fn show() -> Vec<u8> {
    tag(1, &[])
}

pub fn names(names: &[(u16, String)]) -> Vec<u8> {
    let mut body = (names.len() as u16).to_le_bytes().to_vec();
    for (id, name) in names {
        body.extend(id.to_le_bytes());
        body.extend(name.as_bytes());
        body.push(0);
    }
    tag(76, &body)
}

pub fn movie(tags: &[Vec<u8>]) -> Vec<u8> {
    let mut row = Row::default();
    row.rectangle([0, 0, 25600, 14400]);
    let mut bytes = b"GFX\x0b\0\0\0\0".to_vec();
    bytes.extend(row.bytes());
    bytes.extend([0, 30, 1, 0]);
    bytes.extend(tags.concat());
    bytes.extend([0, 0]);
    let size = (bytes.len() as u32).to_le_bytes();
    bytes[4..8].copy_from_slice(&size);
    bytes
}

const LIGHT: [u8; 4] = [0xF2, 0xF2, 0xF2, 0xFF];
const DARK: [u8; 4] = [0x16, 0x16, 0x16, 0xFF];
const RIM: [u8; 4] = [0, 0, 0, 0x90];

fn bar(l: i32, t: i32, r: i32, b: i32, sides: [u16; 2]) -> Way {
    lines(&[(l, t), (r, t), (r, b), (l, b)], sides)
}

/// The numbers the sample gives its pictures.
pub fn icons() -> Icons {
    use Control as C;
    let known = [C::A, C::B, C::X, C::Y, C::Lb, C::Rb, C::Lt, C::Rt, C::Ls, C::Rs, C::View, C::Menu, C::Other, C::Other];
    Icons((201..).zip(known).collect())
}

/// The same with the four ways of the direction pad.
pub fn icons_with_ways() -> Icons {
    let mut icons = icons();
    icons.0.extend((215..).zip([Control::Up, Control::Down, Control::Left, Control::Right]));
    icons
}

/// Button pictures as a console might show them. `right`: on which side of an edge the fill numbered "1" lies.
pub fn buttons(right: bool) -> Vec<u8> {
    console(right, &icons(), &[])
}

/// The code of a made-up movie: nobody here reads it.
pub const CODE: &[u8] = b"\x01\0\0\0made up\0\x10\0\x2e\0...";

/// A movie with the pictures of `icons`, and `code` before the names of its parts.
pub fn console(right: bool, icons: &Icons, code: &[&[u8]]) -> Vec<u8> {
    let side = |n: u16| if right { [0, n] } else { [n, 0] };
    let both = |over: u16, under: u16| if right { [under, over] } else { [over, under] };
    let mut tags = vec![tag(69, &[8, 0, 0, 0]), tag(9, &[0, 0, 0])];
    let mut listed = Vec::new();
    for &(number, control) in &icons.0 {
        let first = (number as u16 - 200) * 10;
        let mut at = (0, 0);
        let shapes: Vec<Vec<u8>> = match control {
            // A rim, the disc, the letter.
            Control::A | Control::Y => {
                let letter = if control == Control::A {
                    vec![
                        lines(&[(640, 340), (900, 940), (780, 940), (640, 600), (500, 940), (380, 940)], side(1)),
                        bar(540, 760, 740, 830, side(1)),
                    ]
                } else {
                    vec![lines(
                        &[(400, 340), (530, 340), (640, 560), (750, 340), (880, 340), (700, 680), (700, 940), (580, 940), (580, 680)],
                        side(1),
                    )]
                };
                vec![
                    shape(first, &[RIM], &[round(640, 640, 620, side(1))]),
                    shape(first + 1, &[LIGHT], &[round(640, 640, 570, side(1))]),
                    shape(first + 2, &[DARK], &letter),
                ]
            }
            // Two shapes, moved into place.
            Control::B => {
                at = (640, 640);
                vec![
                    shape(first, &[LIGHT], &[round(0, 0, 570, side(1))]),
                    shape(
                        first + 1,
                        &[DARK],
                        &[bar(-200, -300, 200, 300, side(1)), bar(90, -200, -90, -50, side(1)), bar(90, 50, -90, 200, side(1))],
                    ),
                ]
            }
            // One shape, the letter in it sharing its edges with the disc.
            Control::X => vec![shape(
                first,
                &[LIGHT, DARK],
                &[
                    round(640, 640, 570, side(1)),
                    lines(
                        &[
                            (400, 340), (530, 340), (640, 540), (750, 340), (880, 340), (710, 640), (880, 940), (750, 940),
                            (640, 740), (530, 940), (400, 940), (570, 640),
                        ],
                        both(2, 1),
                    ),
                ],
            )],
            Control::Lb | Control::Rb | Control::Lt | Control::Rt => {
                let top = if matches!(control, Control::Lb | Control::Rb) { 300 } else { 120 };
                vec![
                    shape(first, &[LIGHT], &[lines(&[(60, top + 160), (300, top), (1220, top), (1220, 980), (60, 980)], side(1))]),
                    shape(first + 1, &[DARK], &[lines(&[(330, 430), (430, 430), (430, 800), (600, 800), (600, 880), (330, 880)], side(1))]),
                    shape(first + 2, &[DARK], &[bar(700, 430, 960, 880, side(1))]),
                ]
            }
            Control::Ls | Control::Rs => vec![
                shape(first, &[LIGHT], &[round(640, 640, 570, side(1))]),
                shape(first + 1, &[LIGHT], &[lines(&[(540, 60), (740, 60), (640, 160)], side(1))]),
                shape(first + 2, &[DARK], &[bar(480, 400, 800, 880, side(1))]),
            ],
            Control::View => vec![
                shape(first, &[LIGHT], &[round(640, 640, 570, side(1))]),
                shape(first + 1, &[DARK], &[bar(380, 420, 760, 700, side(1)), bar(800, 560, 900, 860, side(1))]),
            ],
            Control::Menu => vec![
                shape(first, &[LIGHT], &[round(640, 640, 570, side(1))]),
                shape(first + 1, &[DARK], &(0..3).map(|n| bar(380, 440 + 160 * n, 900, 520 + 160 * n, side(1))).collect::<Vec<_>>()),
            ],
            Control::Up | Control::Down | Control::Left | Control::Right | Control::Other => vec![
                shape(first, &[LIGHT], &[bar(480, 120, 800, 1160, side(1))]),
                shape(first + 1, &[DARK], &[lines(&[(640, 200), (740, 400), (540, 400)], side(1))]),
            ],
        };
        let mut inside: Vec<Vec<u8>> =
            (0..shapes.len() as u16).map(|n| place(n + 1, first + n, at)).collect();
        inside.push(show());
        tags.extend(shapes);
        tags.push(sprite(first + 9, 1, &inside));
        listed.push((first + 9, format!("Made.up.Sign_{number}")));
    }
    // Something that moves, and a class for the whole movie.
    tags.push(shape(900, &[DARK], &[bar(0, 0, 100, 100, side(1))]));
    tags.push(sprite(901, 2, &[place(1, 900, (0, 0)), show(), tag(28, &[1, 0]), show()]));
    listed.push((901, "Made.up.Moving".into()));
    listed.push((0, "Made.up.Whole".into()));
    tags.extend(code.iter().map(|code| tag(82, code)));
    tags.push(names(&listed));
    tags.push(place(1, 901, (0, 0)));
    tags.push(show());
    movie(&tags)
}
