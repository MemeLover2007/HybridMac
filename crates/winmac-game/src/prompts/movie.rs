//! The container of a small UI movie: `GFX`, a version, the length, then tags. Only what the button pictures need.
//!
//! No tag is trusted: every length and every place is checked, and a movie that is cut short is `None`.

use std::ops::Range;

use super::shape::{Bits, Colour, Shape};

/// The largest movie looked at. The one with the button pictures is far smaller.
const LARGEST: usize = 1 << 20;
const HEAD: usize = 8;

const END: u16 = 0;
const SHOW_FRAME: u16 = 1;
const EXPORT_ASSETS: u16 = 56;
const SYMBOL_CLASS: u16 = 76;
const DEFINE_SPRITE: u16 = 39;
const DEFINE_SHAPE_3: u16 = 32;
/// A movie's own code.
const CODE: u16 = 82;
const PLACE: [u16; 3] = [4, 26, 70];
const REMOVE: [u16; 2] = [5, 28];
/// Tags that start with the number of what they define: shapes, pictures, fonts, texts, sounds, buttons, sprites, and the
/// kinds the UI runtime adds.
const DEFINE: [u16; 29] = [
    2, 6, 7, 10, 11, 14, 20, 21, 22, 32, 33, 34, 35, 36, 37, 39, 46, 48, 60, 75, 83, 84, 87, 90, 91, 1001, 1005, 1008, 1009,
];
/// Tables of what comes from other movies.
const IMPORT: [u16; 2] = [57, 71];

/// The whole length of an uncompressed movie, from its first bytes. `None` when it is none, or one over 1 MiB.
#[must_use]
pub fn length(head: &[u8]) -> Option<usize> {
    let head = head.get(..HEAD)?;
    if !head.starts_with(b"GFX") {
        return None;
    }
    let length = u32::from_le_bytes(head[4..8].try_into().ok()?) as usize;
    (HEAD..=LARGEST).contains(&length).then_some(length)
}

/// One tag: its code, where it starts, and its content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub code: u16,
    pub start: usize,
    pub body: Range<usize>,
}

/// The tags of `range` up to the end tag (which is not among them).
fn tags(bytes: &[u8], range: Range<usize>) -> Option<Vec<Tag>> {
    let bytes = bytes.get(..range.end)?;
    let mut found = Vec::new();
    let mut at = range.start;
    loop {
        let start = at;
        let head = word(bytes, at)?;
        at += 2;
        let mut size = usize::from(head & 0x3F);
        if size == 0x3F {
            size = u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize;
            at += 4;
        }
        if size > bytes.len() - at {
            return None;
        }
        if head >> 6 == END {
            return Some(found);
        }
        found.push(Tag { code: head >> 6, start, body: at..at + size });
        at += size;
    }
}

fn word(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

/// A count, then a number and a name (ended by a zero) each.
fn table(body: &[u8]) -> Option<Vec<(u16, &[u8])>> {
    let mut names = Vec::new();
    let mut at = 2;
    for _ in 0..word(body, 0)? {
        let id = word(body, at)?;
        let name = body.get(at + 2..)?;
        let name = &name[..name.iter().position(|&b| b == 0)?];
        at += 2 + name.len() + 1;
        names.push((id, name));
    }
    Some(names)
}

/// A whole tag with this content.
#[must_use]
pub fn tag(code: u16, body: &[u8]) -> Vec<u8> {
    let mut bytes = (code << 6 | 0x3F).to_le_bytes().to_vec();
    if let (true, Ok(size)) = (body.len() < 0x3F, u16::try_from(body.len())) {
        bytes = (code << 6 | size).to_le_bytes().to_vec();
    } else {
        // Longer than 4 GiB cannot happen: the movies here end at 1 MiB.
        bytes.extend(u32::try_from(body.len()).unwrap_or(u32::MAX).to_le_bytes());
    }
    bytes.extend(body);
    bytes
}

/// Puts something on the screen, in its own twips.
fn place_tag(depth: u16, id: u16) -> Vec<u8> {
    // "A character is named", nothing else.
    let [a, b] = depth.to_le_bytes();
    let [c, d] = id.to_le_bytes();
    tag(PLACE[1], &[2, a, b, c, d])
}

/// A shape's tag, from its content.
pub(super) fn shape_tag(body: &[u8]) -> Vec<u8> {
    tag(DEFINE_SHAPE_3, body)
}

/// A sprite of one still picture: each of its layers a depth and a number.
pub(super) fn sprite_tag(number: u16, layers: &[(u16, u16)]) -> Vec<u8> {
    let mut body = number.to_le_bytes().to_vec();
    body.extend([1, 0]);
    body.extend(layers.iter().flat_map(|&(depth, id)| place_tag(depth, id)));
    body.extend(tag(SHOW_FRAME, &[]));
    body.extend([0, 0]);
    tag(DEFINE_SPRITE, &body)
}

/// A table of numbers and names with more of them.
fn longer_table(code: u16, body: &[u8], names: &[(u16, String)]) -> Option<Vec<u8>> {
    let count = word(body, 0)?.checked_add(u16::try_from(names.len()).ok()?)?;
    let mut longer = count.to_le_bytes().to_vec();
    longer.extend(body.get(2..)?);
    for (id, name) in names {
        longer.extend(id.to_le_bytes());
        longer.extend(name.as_bytes());
        longer.push(0);
    }
    Some(tag(code, &longer))
}

/// The end of a movie, and its length at the start.
fn ended(copy: &mut Vec<u8>) -> Option<()> {
    copy.extend([0, 0]);
    let size = u32::try_from(copy.len()).ok()?;
    copy.get_mut(4..HEAD)?.copy_from_slice(&size.to_le_bytes());
    // Whoever reads it goes by the same limit.
    (copy.len() <= LARGEST).then_some(())
}

/// One shape that a sprite shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub depth: u16,
    /// Its colours are those the sprite shows it in.
    pub shape: Shape,
    /// From the shape's own twips to the sprite's.
    pub matrix: [f64; 6],
    /// Which tag of the sprite places it.
    place: usize,
}

/// A sprite that is one still picture made of shapes, the lowest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Sprite {
    /// Which tag of the movie it is.
    tag: usize,
    pub layers: Vec<Layer>,
}

/// A sprite's new layers: the lowest `keep` of the old ones stay, then these come, each a depth and a shape.
pub struct Change {
    pub sprite: Sprite,
    pub keep: usize,
    pub shapes: Vec<NewShape>,
}

/// A shape to add: how deep it lies, and the rest of its tag for a number.
pub struct NewShape {
    pub depth: u16,
    pub body: Box<dyn Fn(u16) -> Option<Vec<u8>>>,
}

/// A movie with its tags listed.
pub struct Movie<'a> {
    bytes: &'a [u8],
    tags: Vec<Tag>,
}

impl<'a> Movie<'a> {
    #[must_use]
    pub fn read(bytes: &'a [u8]) -> Option<Self> {
        let bytes = bytes.get(..length(bytes)?)?;
        let mut bits = Bits::new(&bytes[HEAD..]);
        bits.rectangle()?;
        // The frame rate and the number of frames.
        let first = HEAD + bits.used() + 4;
        Some(Self { bytes, tags: tags(bytes, first..bytes.len())? })
    }

    fn body(&self, tag: &Tag) -> &'a [u8] {
        self.bytes.get(tag.body.clone()).unwrap_or_default()
    }

    /// The names under which the movie's parts can be asked for: a number and a name each.
    #[must_use]
    pub fn names(&self) -> Option<Vec<(u16, &'a [u8])>> {
        let mut names = Vec::new();
        for tag in self.tags.iter().filter(|t| [EXPORT_ASSETS, SYMBOL_CLASS].contains(&t.code)) {
            names.extend(table(self.body(tag))?);
        }
        Some(names)
    }

    /// The highest number a part of the movie has.
    pub(super) fn highest(&self) -> Option<u16> {
        let mut highest = self.names()?.into_iter().map(|(id, _)| id).max();
        for tag in &self.tags {
            let body = self.body(tag);
            if DEFINE.contains(&tag.code) {
                highest = highest.max(Some(word(body, 0)?));
            } else if IMPORT.contains(&tag.code) {
                // The other movie's address comes first, in the later tag with two bytes after it.
                let after = body.iter().position(|&b| b == 0)? + if tag.code == IMPORT[1] { 3 } else { 1 };
                highest = highest.max(table(body.get(after..)?)?.into_iter().map(|(id, _)| id).max());
            }
        }
        highest
    }

    /// A sprite's number.
    pub(super) fn id(&self, sprite: &Sprite) -> Option<u16> {
        word(self.body(self.tags.get(sprite.tag)?), 0)
    }

    /// The names that a sprite can be asked for by.
    pub(super) fn names_of(&self, sprite: &Sprite) -> Vec<String> {
        let id = self.id(sprite);
        let mut names: Vec<String> = Vec::new();
        for (_, name) in self.names().unwrap_or_default().into_iter().filter(|(of, _)| Some(*of) == id) {
            if let Some(name) = std::str::from_utf8(name).ok().filter(|name| !names.iter().any(|n| n == name)) {
                names.push(name.to_owned());
            }
        }
        names
    }

    fn defined(&self, id: u16) -> Option<(usize, &Tag)> {
        self.tags.iter().enumerate().find(|(_, t)| DEFINE.contains(&t.code) && word(self.body(t), 0) == Some(id))
    }

    /// The shape with this number.
    #[must_use]
    pub fn shape(&self, id: u16) -> Option<Shape> {
        let (_, tag) = self.defined(id)?;
        let version = match tag.code {
            2 => 1,
            22 => 2,
            32 => 3,
            83 => 4,
            _ => return None,
        };
        Shape::read(self.body(tag), version)
    }

    /// Whether the number is a sprite's.
    #[must_use]
    pub fn is_sprite(&self, id: u16) -> bool {
        self.defined(id).is_some_and(|(_, tag)| tag.code == DEFINE_SPRITE)
    }

    /// The sprite with this number, when it is one still picture of plain shapes: nothing moves or masks.
    #[must_use]
    pub fn sprite(&self, id: u16) -> Option<Sprite> {
        let (tag, define) = self.defined(id).filter(|(_, t)| t.code == DEFINE_SPRITE)?;
        let mut layers: Vec<Layer> = Vec::new();
        let mut shown = false;
        for (place, tag) in tags(self.bytes, define.body.start + 4..define.body.end)?.iter().enumerate() {
            if REMOVE.contains(&tag.code) || (shown && PLACE.contains(&tag.code)) {
                return None;
            }
            shown |= tag.code == SHOW_FRAME;
            if PLACE.contains(&tag.code) {
                let (depth, character, matrix, tint) = placed(tag.code, self.body(tag))?;
                if layers.iter().any(|l| l.depth == depth) {
                    return None;
                }
                let mut shape = self.shape(character)?;
                shape.fills.iter_mut().for_each(|fill| *fill = tint.of(*fill));
                layers.push(Layer { depth, shape, matrix, place });
            }
        }
        layers.sort_by_key(|l| l.depth);
        (!layers.is_empty()).then_some(Sprite { tag, layers })
    }

    /// A copy of the movie in which some sprites show other shapes. The new shapes get numbers of their own and stand right
    /// before their sprite; everything else is byte for byte as it was.
    #[must_use]
    pub fn with(&self, changes: &[Change]) -> Option<Vec<u8>> {
        let mut free = self.highest()?;
        let mut copy = self.bytes.get(..self.tags.first()?.start)?.to_vec();
        let mut done = 0;
        for (number, tag_) in self.tags.iter().enumerate() {
            let Some(change) = changes.iter().find(|c| c.sprite.tag == number) else {
                copy.extend(self.bytes.get(tag_.start..tag_.body.end)?);
                continue;
            };
            done += 1;
            let mut places = Vec::new();
            for shape in &change.shapes {
                free = free.checked_add(1)?;
                copy.extend(tag(DEFINE_SHAPE_3, &(shape.body)(free)?));
                places.extend(place_tag(shape.depth, free));
            }
            copy.extend(self.sprite_body(change, places).map(|body| tag(DEFINE_SPRITE, &body))?);
        }
        ended(&mut copy)?;
        (done == changes.len()).then_some(copy)
    }

    /// The content of a changed sprite: `places` instead of the layers that go.
    fn sprite_body(&self, change: &Change, mut places: Vec<u8>) -> Option<Vec<u8>> {
        let whole = self.tags.get(change.sprite.tag)?;
        let gone: Vec<usize> = change.sprite.layers.iter().skip(change.keep).map(|l| l.place).collect();
        let inside = whole.body.start + 4;
        let mut body = self.bytes.get(whole.body.start..inside)?.to_vec();
        for (place, part) in tags(self.bytes, inside..whole.body.end)?.iter().enumerate() {
            if part.code == SHOW_FRAME {
                body.append(&mut places);
            }
            if !gone.contains(&place) {
                body.extend(self.bytes.get(part.start..part.body.end)?);
            }
        }
        body.append(&mut places);
        body.extend([0, 0]);
        Some(body)
    }

    /// The sprite with other layers (each a depth and a number that is there already) under another number.
    pub(super) fn sprite_with(&self, change: &Change, layers: &[(u16, u16)], number: u16) -> Option<Vec<u8>> {
        let places = layers.iter().flat_map(|&(depth, id)| place_tag(depth, id)).collect();
        let mut body = self.sprite_body(change, places)?;
        body.get_mut(..2)?.copy_from_slice(&number.to_le_bytes());
        Some(tag(DEFINE_SPRITE, &body))
    }

    /// The same sprite once more under another number.
    pub(super) fn sprite_again(&self, sprite: &Sprite, number: u16) -> Option<Vec<u8>> {
        let mut body = self.body(self.tags.get(sprite.tag)?).to_vec();
        body.get_mut(..2)?.copy_from_slice(&number.to_le_bytes());
        Some(tag(DEFINE_SPRITE, &body))
    }

    /// Whether the movie or a sprite in it shows one of these.
    fn shows(&self, ids: &[u16]) -> Option<bool> {
        let shown = |body: &[u8], code: u16| {
            let at = match code {
                4 => 0,
                // Only a tag that names a character: another one moves what is there.
                26 if body.first()? & 2 != 0 => 3,
                70 if body.first()? & 2 != 0 => 4,
                26 | 70 => return Some(false),
                _ => return Some(false),
            };
            Some(ids.contains(&word(body, at)?))
        };
        for tag in &self.tags {
            if shown(self.body(tag), tag.code)? {
                return Some(true);
            }
            if tag.code == DEFINE_SPRITE {
                for part in tags(self.bytes, tag.body.start + 4..tag.body.end)? {
                    if shown(self.body(&part), part.code)? {
                        return Some(true);
                    }
                }
            }
        }
        Some(false)
    }

    /// A copy without the sprites `remade`: `more`, which has them again, stands before the movie's code and its tables of
    /// names, and these have `names` too. `code` comes after the movie's own.
    pub(super) fn with_classes(&self, remade: &[&Sprite], more: &[u8], code: Option<&[u8]>, names: &[(u16, String)]) -> Result<Vec<u8>, &'static str> {
        const TABLES: &str = "the movie has its code and its names in another order";
        const CUT: &str = "the new pictures do not fit into the movie";
        let first = self.tags.iter().position(|t| [EXPORT_ASSETS, SYMBOL_CLASS, CODE, SHOW_FRAME].contains(&t.code)).ok_or(TABLES)?;
        let codes = self.tags.iter().rposition(|t| t.code == CODE);
        let classes = self.tags.iter().position(|t| t.code == SYMBOL_CLASS);
        if remade.iter().any(|s| s.tag >= first) || (code.is_some() && !(codes.is_some() && classes > codes)) {
            return Err(TABLES);
        }
        let ids: Option<Vec<u16>> = remade.iter().map(|s| self.id(s)).collect();
        if self.shows(&ids.ok_or(CUT)?) != Some(false) {
            return Err("the movie shows a button's picture by itself");
        }
        let mut copy = self.tags.first().and_then(|t| self.bytes.get(..t.start)).ok_or(CUT)?.to_vec();
        for (n, part) in self.tags.iter().enumerate() {
            if n == first {
                copy.extend(more);
            }
            if remade.iter().any(|s| s.tag == n) {
                continue;
            }
            if [EXPORT_ASSETS, SYMBOL_CLASS].contains(&part.code) && !names.is_empty() {
                copy.extend(longer_table(part.code, self.body(part), names).ok_or(CUT)?);
            } else {
                copy.extend(self.bytes.get(part.start..part.body.end).ok_or(CUT)?);
            }
            if let Some(code) = code.filter(|_| Some(n) == codes) {
                copy.extend(tag(CODE, code));
            }
        }
        ended(&mut copy).ok_or(CUT)?;
        Ok(copy)
    }
}

/// What a placing tag does to the colours: each times the first number (256 is one), plus the second.
struct Tint([(i32, i32); 4]);

impl Tint {
    const NONE: Self = Self([(256, 0); 4]);

    fn read(bits: &mut Bits) -> Option<Self> {
        bits.align();
        let (adds, times) = (bits.get(1)? == 1, bits.get(1)? == 1);
        let n = bits.get(4)?;
        let mut tint = Self::NONE;
        if times {
            for part in &mut tint.0 {
                part.0 = bits.signed(n)?;
            }
        }
        if adds {
            for part in &mut tint.0 {
                part.1 = bits.signed(n)?;
            }
        }
        Some(tint)
    }

    fn of(&self, colour: Colour) -> Colour {
        let mut out = colour;
        for (value, (times, add)) in out.iter_mut().zip(self.0) {
            *value = (i32::from(*value) * times / 256 + add).clamp(0, 255) as u8;
        }
        out
    }
}

/// How deep, which character, where and in what colours a placing tag puts it. `None` when it does more than that.
fn placed(code: u16, body: &[u8]) -> Option<(u16, u16, [f64; 6], Tint)> {
    const CHARACTER: u8 = 2;
    const MATRIX: u8 = 4;
    const TINT: u8 = 8;
    const RATIO: u8 = 0x10;
    const NAME: u8 = 0x20;
    /// Of the later tag's own flags: a hint how to keep the picture, nothing that is seen.
    const KEPT: u8 = 4;
    if code == PLACE[0] {
        // This one's colours would follow without a flag; no still picture of the kind has them.
        return Some((word(body, 2)?, word(body, 0)?, Bits::new(body.get(4..)?).matrix()?, Tint::NONE));
    }
    let flags = *body.first()?;
    if flags & !(MATRIX | TINT | RATIO | NAME) != CHARACTER || (code == PLACE[2] && *body.get(1)? & !KEPT != 0) {
        return None;
    }
    let from = if code == PLACE[2] { 2 } else { 1 };
    let mut bits = Bits::new(body.get(from + 4..)?);
    let matrix = if flags & MATRIX != 0 { bits.matrix()? } else { [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
    let tint = if flags & TINT != 0 { Tint::read(&mut bits)? } else { Tint::NONE };
    Some((word(body, from)?, word(body, from + 2)?, matrix, tint))
}
