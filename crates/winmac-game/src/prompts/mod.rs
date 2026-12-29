//! The title's button pictures as a PlayStation controller's signs or as keys.
//!
//! The title draws every button it names from one small UI movie of vector shapes, a sprite for each picture. This module
//! knows that movie by how it is made, and builds a copy in which the sprites show drawings of our own ([`draw`]), in the
//! colours and the size of the title's. Which picture is which button is not known here: the title notes on the player's
//! own Mac say it ([`Icons`]). A picture that cannot be read for certain stays as it is.

use std::collections::{BTreeMap, HashMap};

mod draw;
mod live;
#[cfg(test)]
mod live_tests;
pub mod movie;
#[cfg(test)]
mod sample;
mod script;
pub mod shape;
mod sign;
#[cfg(test)]
mod tests;

pub use live::{ASKS, Live, fixed, live, prepare};
pub use movie::length;
pub use sign::{Button, Family, Hands, Sign};
use movie::{Change, Movie, NewShape, Sprite};
use shape::{Colour, Outline, Patch};
use sign::Drawing;

/// A button of the console's controller.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Control {
    A,
    B,
    X,
    Y,
    Lb,
    Rb,
    Lt,
    Rt,
    /// The sticks pressed down.
    Ls,
    Rs,
    View,
    Menu,
    /// The direction pad, one way alone.
    Up,
    Down,
    Left,
    Right,
    /// Anything else: the title's picture stays.
    Other,
}

impl Control {
    /// The word of the title notes for a button.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Some(match word {
            "a" => Self::A,
            "b" => Self::B,
            "x" => Self::X,
            "y" => Self::Y,
            "lb" => Self::Lb,
            "rb" => Self::Rb,
            "lt" => Self::Lt,
            "rt" => Self::Rt,
            "ls" => Self::Ls,
            "rs" => Self::Rs,
            "view" => Self::View,
            "menu" => Self::Menu,
            "up" => Self::Up,
            "down" => Self::Down,
            "left" => Self::Left,
            "right" => Self::Right,
            "other" => Self::Other,
            _ => return None,
        })
    }
}

/// The numbers of the title's pictures and the button on each, from the title notes. A picture's number is what its
/// sprite's name ends with, after the last `_`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Icons(pub Vec<(u32, Control)>);

/// What the pictures become.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    PlayStation,
    /// Key caps. For each button what stands on its key: a letter, a digit or a short word. Drawn as signs: "Space",
    /// "Shift", "Enter", "Backspace", "Up", "Down", "Left", "Right", "Left mouse", "Right mouse", "Middle mouse". A button
    /// without a key keeps the title's picture.
    Keyboard(BTreeMap<Control, String>),
}

const FACES: [Control; 4] = [Control::A, Control::B, Control::X, Control::Y];
/// The sprite of each picture that the notes name.
fn sprites(movie: &Movie, icons: &Icons) -> Option<HashMap<u32, u16>> {
    let mut found = HashMap::new();
    for (id, name) in movie.names()? {
        let Some(cut) = name.iter().rposition(|&b| b == b'_') else { continue };
        let digits = &name[cut + 1..];
        if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
            continue;
        }
        let number = std::str::from_utf8(digits).ok().and_then(|d| d.parse().ok());
        if let Some(number) = number.filter(|n| icons.0.iter().any(|(known, _)| known == n)) {
            found.entry(number).or_insert(id);
        }
    }
    Some(found)
}

/// A picture's button, its number in the notes, and its sprite's number in the movie.
type Named = (Control, u32, u16);

/// The movie read as the one with the button pictures: at least half of those the notes name, and all four face buttons.
fn pictures<'a>(movie: &'a [u8], icons: &Icons) -> Option<(Movie<'a>, Vec<Named>)> {
    let movie = Movie::read(movie)?;
    let found = sprites(&movie, icons)?;
    if found.is_empty() || found.len() * 2 < icons.0.len() {
        return None;
    }
    let list: Vec<_> =
        icons.0.iter().filter_map(|&(number, control)| Some((control, number, *found.get(&number)?))).collect();
    let face = |face: &Control| list.iter().any(|(control, _, id)| control == face && movie.is_sprite(*id));
    FACES.iter().all(face).then_some((movie, list))
}

/// Whether this is the movie with the button pictures: it has the pictures the notes name, and sprites for A, B, X and Y.
#[must_use]
pub fn is_icon_movie(movie: &[u8], icons: &Icons) -> bool {
    pictures(movie, icons).is_some()
}

/// How a picture of the title's is made: what lies under its sign, and the sign's colour.
#[derive(Clone, Copy, Debug)]
struct Made {
    /// Left, top, right, bottom of all of it.
    bounds: [f64; 4],
    /// The surface the sign stands on.
    ground: Patch,
    /// The sign, when it is a shape of its own.
    sign: Option<Patch>,
}

fn brightness([r, g, b, a]: Colour) -> f64 {
    (f64::from(r) * 0.3 + f64::from(g) * 0.59 + f64::from(b) * 0.11) * f64::from(a) / (255.0 * 255.0)
}

/// How far apart two colours are: 1 for black and white. A red letter on black counts although both are dark.
fn contrast(a: Colour, b: Colour) -> f64 {
    let part = |c: Colour, n: usize| f64::from(c[n]) * f64::from(c[3]) / (255.0 * 255.0);
    ((0..3).map(|n| (part(a, n) - part(b, n)).powi(2)).sum::<f64>() / 3.0).sqrt()
}

/// Colours nearer to each other than this cannot be told apart at a button's size.
const APART: f64 = 0.3;

fn made(sprite: &Sprite) -> Option<Made> {
    // Each fill of each shape where the sprite shows it, the lowest first.
    let mut patches: Vec<(usize, Patch)> = Vec::new();
    for (number, layer) in sprite.layers.iter().enumerate() {
        let [a, b, c, d, e, f] = layer.matrix;
        for patch in layer.shape.patches() {
            let [l, t, r, u] = patch.bounds;
            let corners = [[l, t], [r, t], [r, u], [l, u]].map(|[x, y]| [a * x + c * y + e, b * x + d * y + f]);
            let bounds = corners.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |q, p| {
                [q[0].min(p[0]), q[1].min(p[1]), q[2].max(p[0]), q[3].max(p[1])]
            });
            patches.push((number, Patch { colour: patch.colour, area: patch.area * (a * d - b * c).abs(), bounds }));
        }
    }
    let bounds = patches.iter().map(|(_, p)| p.bounds).reduce(|a, b| {
        [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
    })?;
    let last = sprite.layers.len() - 1;
    // The sign is the uppermost shape; in a picture of one shape, its second largest colour.
    let sign = if last > 0 {
        patches.iter().find(|(n, _)| *n == last).map(|(_, p)| *p)
    } else {
        patches.get(1).map(|(_, p)| *p)
    };
    let below: Vec<Patch> = if last > 0 {
        patches.iter().filter(|(n, _)| *n < last).map(|(_, p)| *p).collect()
    } else {
        patches.iter().take(1).map(|(_, p)| *p).collect()
    };
    let largest = below.iter().map(|p| p.area).fold(0.0, f64::max);
    // A rim or a shadow may be larger than the surface: what the sign can be read on counts.
    let ground = below.into_iter().filter(|p| p.area > largest * 0.4).max_by(|p, q| {
        let clear = |p: &Patch| sign.map_or(p.area / largest, |s| contrast(p.colour, s.colour));
        clear(p).total_cmp(&clear(q))
    })?;
    (ground.bounds[2] > ground.bounds[0] && ground.bounds[3] > ground.bounds[1]).then_some(Made { bounds, ground, sign })
}

fn middle(b: [f64; 4]) -> [f64; 2] {
    [f64::midpoint(b[0], b[2]), f64::midpoint(b[1], b[3])]
}

/// The two colours of a picture that can be told apart, else those of `like`, else its own ground with black or white.
fn colours(made: &Made, like: Option<(Colour, Colour)>) -> (Colour, Colour) {
    if let Some(sign) = made.sign.filter(|s| contrast(s.colour, made.ground.colour) > APART) {
        return (made.ground.colour, sign.colour);
    }
    like.unwrap_or_else(|| {
        let ground = made.ground.colour;
        (ground, if brightness(ground) > 0.5 { [0, 0, 0, 0xFF] } else { [0xFF; 4] })
    })
}

/// One picture that can be read: its button, its number in the notes and how it is made.
struct One {
    control: Control,
    number: u32,
    sprite: Sprite,
    made: Made,
}

/// The movie with its pictures read, and what they have in common.
struct Read<'a> {
    movie: Movie<'a>,
    pictures: Vec<One>,
    /// How large a button is, where its middle lies and which colours it has: the face buttons say it.
    disc: f64,
    centre: [f64; 2],
    like: (Colour, Colour),
    /// On which side of an edge this movie has the fill numbered "1".
    right: bool,
}

fn across(b: [f64; 4]) -> f64 {
    (b[2] - b[0]).min(b[3] - b[1])
}

impl<'a> Read<'a> {
    fn new(movie: &'a [u8], icons: &Icons) -> Result<Self, &'static str> {
        let (movie, list) = pictures(movie, icons).ok_or("this is not the movie with the button pictures")?;
        let pictures: Vec<One> = list
            .iter()
            .filter(|(control, ..)| *control != Control::Other)
            .filter_map(|&(control, number, id)| {
                let sprite = movie.sprite(id)?;
                let made = made(&sprite)?;
                Some(One { control, number, sprite, made })
            })
            .collect();
        let face = pictures.iter().filter(|p| FACES.contains(&p.control)).min_by_key(|p| p.control)
            .ok_or("no picture of a face button can be read")?;
        let (disc, centre, like) = (across(face.made.ground.bounds), middle(face.made.ground.bounds), colours(&face.made, None));
        // Without the ways of the direction pad: older notes do not name them, and the copy is to be the same with both.
        let ways = [Control::Up, Control::Down, Control::Left, Control::Right];
        let mut layers = pictures.iter().filter(|p| !ways.contains(&p.control)).flat_map(|p| &p.sprite.layers);
        let right = layers.find_map(|l| l.shape.fills_right()).unwrap_or(true);
        Ok(Self { movie, pictures, disc, centre, like, right })
    }

    /// Whether a picture lies where the face buttons lie.
    fn near(&self, made: &Made) -> bool {
        let own = middle(made.bounds);
        (own[0] - self.centre[0]).hypot(own[1] - self.centre[1]) < self.disc * 0.2
    }

    /// `picture` as a drawing of ours, in its own colours and place.
    fn change(&self, picture: &One, drawing: &Drawing) -> Change {
        let One { sprite, made, .. } = picture;
        let last = sprite.layers.len() - 1;
        let mut centre = if self.near(made) { self.centre } else { middle(made.bounds) };
        let mut size = self.disc;
        // A face button keeps the title's disc when its letter is a shape of its own that lies on it.
        let mut keep = 0;
        let mut base = drawing.base.clone();
        let (mut ground, mut sign) = colours(made, Some(self.like));
        if base.is_none() {
            let letter = made.sign.filter(|s| {
                let part = (s.bounds[3] - s.bounds[1]) / across(made.ground.bounds);
                last > 0 && (0.2..0.8).contains(&part)
            });
            (centre, size) = (middle(made.ground.bounds), across(made.ground.bounds));
            if let Some(letter) = letter {
                (keep, sign) = (last, letter.colour);
            } else {
                base = Some(draw::disc().traced());
                (ground, sign) = colours(made, None);
            }
        }
        let mut shapes = Vec::new();
        if let Some(base) = base {
            shapes.push(new_shape(sprite.layers[0].depth, vec![ground], base.outlines(0, size, centre), self.right));
        }
        let upper = upper(drawing, size, centre);
        if !upper.is_empty() {
            let depth = sprite.layers[last].depth.max(sprite.layers[0].depth.saturating_add(u16::from(keep == 0)));
            shapes.push(new_shape(depth, vec![sign, soft(sign)], upper, self.right));
        }
        Change { sprite: sprite.clone(), keep, shapes }
    }
}

/// What lies on the ground of a drawing: the sign, and the edge in half its colour.
fn upper(drawing: &Drawing, size: f64, centre: [f64; 2]) -> Vec<Outline> {
    let mut upper = drawing.sign.outlines(0, size, centre);
    upper.extend(drawing.edge.outlines(1, size, centre));
    upper
}

fn soft(sign: Colour) -> Colour {
    [sign[0], sign[1], sign[2], sign[3] / 2]
}

/// A whole new copy of the movie with the pictures in the other look; the original is not touched. An error says in plain
/// words why nothing was drawn; then the title's own movie is the right one.
pub fn redraw(movie: &[u8], icons: &Icons, look: &Look) -> Result<Vec<u8>, &'static str> {
    let read = Read::new(movie, icons)?;
    let mut changes = Vec::new();
    for picture in &read.pictures {
        let widest = (picture.made.bounds[2] - picture.made.bounds[0]) / read.disc;
        let drawing = match look {
            Look::PlayStation => draw::playstation(picture.control, widest),
            Look::Keyboard(keys) => keys.get(&picture.control).and_then(|name| draw::key(name, widest)),
        };
        if let Some(drawing) = drawing {
            changes.push(read.change(picture, &(&drawing).into()));
        }
    }
    if changes.is_empty() {
        return Err("none of the pictures has a drawing");
    }
    read.movie.with(&changes).ok_or("the new pictures do not fit into the movie")
}

fn new_shape(depth: u16, fills: Vec<Colour>, outlines: Vec<Outline>, right: bool) -> NewShape {
    NewShape { depth, body: Box::new(move |id| shape::write(id, &fills, &outlines, right)) }
}

/// How the movie's pictures are made, a line each, for a look at a movie that was put aside (`WINMAC_PROMPTS_DUMP`).
#[must_use]
pub fn describe(movie: &[u8], icons: &Icons) -> Vec<String> {
    let Some((movie, list)) = pictures(movie, icons) else {
        return vec!["this is not the movie with the button pictures".into()];
    };
    list.into_iter()
        .map(|(control, number, id)| {
            let Some(sprite) = movie.sprite(id) else {
                return format!("{number} {control:?}: not a still picture of plain shapes");
            };
            let layers: Vec<String> = sprite
                .layers
                .iter()
                .map(|l| {
                    let fills: Vec<String> = l
                        .shape
                        .patches()
                        .iter()
                        .map(|p| format!("{:02x?} area {:.0} at {:.0?}", p.colour, p.area, p.bounds))
                        .collect();
                    format!("depth {} matrix {:?}: {}", l.depth, l.matrix, fills.join(", "))
                })
                .collect();
            format!("{number} {control:?}: {}", layers.join(" | "))
        })
        .collect()
}
