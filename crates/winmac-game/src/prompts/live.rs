//! A copy of the movie whose pictures change while they are on the screen.
//!
//! The interface loads the movie once for each of its own movies and keeps it for hours: what is drawn into a copy stays what
//! it is. So this copy carries every sign there is ([`super::sign::all`]), each as a class of its own, and in the place of
//! what a button's picture showed lies one more picture that asks, a few times a second, for the class it should show
//! ([`super::script`]). Its question is a class name of ours ([`ASKS`] and the picture's number), and the layer's answer is the
//! name in [`Live::classes`] that counts now ([`Live::now`]).
//!
//! The title's own classes stay as they are, with their own code. Until somebody answers, a picture shows what was right when
//! the movie was made.

use std::collections::HashMap;

use super::script::{self, Class, PACKAGE};
use super::sign::{self, Drawing, Hands, Sign};
use super::{Control, Icons, Look, One, Read, draw, movie, soft, upper};

/// What a picture asks for: this and its number in the notes.
pub const ASKS: &str = "winmac.Now";

/// The copy, and what its pictures can show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Live {
    pub movie: Vec<u8>,
    /// The names of the classes that a picture can be told, as they are asked for.
    pub classes: Vec<String>,
    /// The title's names of the pictures that ask.
    pub names: Vec<String>,
    pictures: Vec<Asking>,
    /// For each sign of [`sign::all`] its place in `classes`.
    signs: Vec<Option<usize>>,
}

/// A picture that asks: its places in [`Live::classes`].
#[derive(Clone, Debug, PartialEq, Eq)]
struct Asking {
    number: u32,
    control: Control,
    /// The title's own picture.
    title: usize,
    /// This button on a PlayStation controller, drawn as this picture needs it.
    playstation: Option<usize>,
    /// The key that it had when the movie was made, drawn the same way.
    key: Option<(String, usize)>,
}

impl Live {
    /// For the number of every picture that asks the place in `classes` of what it shows now.
    #[must_use]
    pub fn now(&self, hands: &Hands) -> Vec<(u32, usize)> {
        self.pictures.iter().map(|picture| (picture.number, self.class(picture, &hands.sign(picture.control)))).collect()
    }

    fn class(&self, picture: &Asking, sign: &Sign) -> usize {
        let of = |control: Control| self.pictures.iter().find(|p| p.control == control);
        let known = |sign: &Sign| sign::number_of(sign).and_then(|n| *self.signs.get(n)?);
        let found = match sign {
            Sign::Title(control) if *control == picture.control => Some(picture.title),
            Sign::Title(control) => of(*control).map(|p| p.title).or_else(|| known(sign)),
            Sign::Key(name) => {
                picture.key.as_ref().filter(|(key, _)| sign::plain(key) == sign::plain(name)).map(|k| k.1).or_else(|| known(sign))
            }
            Sign::Pad(_, spot) => known(sign).or_else(|| of(spot.home()?)?.playstation),
            Sign::Nothing => known(sign),
        };
        found.unwrap_or(picture.title)
    }
}

/// Traces all drawings, so that [`live`] only has to write them down. Takes some tenths of a second, once.
pub fn prepare() {
    let _ = sign::drawings();
}

/// The parts that are added to a movie.
struct Parts {
    /// The highest number given so far.
    last: u16,
    tags: Vec<u8>,
    /// The shapes that are there already, by what they are made of: most keys have the same cap.
    written: HashMap<Vec<u8>, u16>,
    /// The number of each class's sprite, and the class.
    classes: Vec<(u16, Class)>,
}

impl Parts {
    fn number(&mut self) -> Option<u16> {
        self.last = self.last.checked_add(1)?;
        Some(self.last)
    }

    /// Shapes, and where each lies.
    fn shapes(&mut self, shapes: &[super::NewShape]) -> Option<Vec<(u16, u16)>> {
        shapes
            .iter()
            .map(|shape| {
                let number = self.last.checked_add(1)?;
                let body = (shape.body)(number)?;
                let made_of = body.get(2..)?;
                let number = match self.written.get(made_of) {
                    Some(&number) => number,
                    None => {
                        self.last = number;
                        self.tags.extend(movie::shape_tag(&body));
                        self.written.insert(made_of.to_vec(), number);
                        number
                    }
                };
                Some((shape.depth, number))
            })
            .collect()
    }

    /// A sprite with a class: its place among them.
    fn class(&mut self, number: u16, sprite: Vec<u8>, name: String) -> usize {
        self.tags.extend(sprite);
        self.classes.push((number, Class::Still(name)));
        self.classes.len() - 1
    }
}

/// The copy of the movie whose pictures follow what [`Live::now`] says. It starts with what is right for `start`. An error
/// says in plain words why there is none. `signs`: what this keyboard has on its keys besides letters, digits and the signs of
/// a US one; every other sign is left out, or the movie would get much longer for nothing.
pub fn live(movie: &[u8], icons: &Icons, start: &Hands, signs: &str) -> Result<Live, &'static str> {
    made(movie, icons, start, Some(signs))
}

/// A copy for `hands` alone, for a layer that cannot answer: what is loaded from now on is right, and stays so. When every
/// picture would be the title's own it is an error, as in [`super::redraw`].
pub fn fixed(movie: &[u8], icons: &Icons, hands: &Hands) -> Result<Vec<u8>, &'static str> {
    // As it comes it is what `redraw` makes, byte for byte.
    match hands {
        Hands::Keys(keys) => super::redraw(movie, icons, &Look::Keyboard(keys.clone())),
        Hands::Pad(sign::Family::PlayStation, _) if hands.as_it_comes() => super::redraw(movie, icons, &Look::PlayStation),
        Hands::Pad(..) => made(movie, icons, hands, None).map(|made| made.movie),
    }
}

fn made(movie: &[u8], icons: &Icons, start: &Hands, keyboard: Option<&str>) -> Result<Live, &'static str> {
    const FULL: &str = "the new pictures do not fit into the movie";
    let asks = keyboard.is_some();
    let read = Read::new(movie, icons)?;
    let (pictures, away): (Vec<&One>, Vec<&One>) = read.pictures.iter().partition(|p| read.near(&p.made));
    if away.iter().any(|p| super::FACES.contains(&p.control)) {
        return Err("the pictures do not lie in the same place");
    }
    if !asks && pictures.iter().all(|p| start.sign(p.control) == Sign::Title(p.control)) {
        return Err("every picture is the title's own");
    }
    let mut parts = Parts { last: read.movie.highest().ok_or(FULL)?, tags: Vec::new(), written: HashMap::new(), classes: Vec::new() };
    let first: Vec<_> = pictures.iter().filter_map(|p| sign::number_of(&start.sign(p.control))).collect();
    let mut signs = Vec::new();
    for (n, (sign, picture)) in sign::all().iter().enumerate() {
        let wanted = first.contains(&n) || keyboard.is_some_and(|signs| sign::rare(sign).is_none_or(|c| signs.contains(c)));
        signs.push(match (wanted, asks) {
            (false, _) => None,
            // Traced early, on another thread; one alone is quickly done.
            (true, true) => Some(still(&mut parts, &read, &sign::drawings()[n], format!("Sign{n}")).ok_or(FULL)?),
            (true, false) => Some(still(&mut parts, &read, &picture.into(), format!("Sign{n}")).ok_or(FULL)?),
        });
    }
    let asking = pictures.iter().map(|picture| variants(&mut parts, &read, picture, start)).collect::<Option<Vec<_>>>().ok_or(FULL)?;
    let mut live = Live { movie: Vec::new(), classes: Vec::new(), names: Vec::new(), pictures: asking, signs };
    // The pictures themselves: the title's sprites, with nothing in them but one that asks, or one that stays.
    let mut remade = Vec::new();
    for (picture, asking) in pictures.iter().zip(&live.pictures) {
        let own = read.movie.id(&picture.sprite).ok_or(FULL)?;
        let (mut inside, _) = parts.classes[live.class(asking, &start.sign(picture.control))];
        if asks {
            let number = parts.number().ok_or(FULL)?;
            parts.tags.extend(movie::sprite_tag(number, &[(1, inside)]));
            inside = number;
            let class = Class::Live { name: format!("Live{}", picture.number), asked: format!("{ASKS}{}", picture.number) };
            parts.classes.push((number, class));
        }
        parts.tags.extend(movie::sprite_tag(own, &[(1, inside)]));
        remade.push(&picture.sprite);
    }
    let classes: Vec<Class> = parts.classes.iter().map(|(_, class)| class.clone()).collect();
    let mut names: Vec<(u16, String)> = parts.classes.iter().map(|(number, class)| (*number, format!("{PACKAGE}.{}", class.name()))).collect();
    let code = asks.then(|| script::code(&classes));
    live.classes = classes.iter().zip(&names).filter(|(class, _)| matches!(class, Class::Still(_))).map(|(_, (_, name))| name.clone()).collect();
    live.names = pictures.iter().flat_map(|picture| read.movie.names_of(&picture.sprite)).collect();
    if !asks {
        names.clear();
    }
    live.movie = read.movie.with_classes(&remade, &parts.tags, code.as_deref(), &names)?;
    Ok(live)
}

/// A drawing in the colours, the size and the place that all pictures share.
fn still(parts: &mut Parts, read: &Read, drawing: &Drawing, name: String) -> Option<usize> {
    let (ground, sign) = read.like;
    let mut shapes = Vec::new();
    if let Some(base) = &drawing.base {
        shapes.push(super::new_shape(1, vec![ground], base.outlines(0, read.disc, read.centre), read.right));
    }
    let upper = upper(drawing, read.disc, read.centre);
    if !upper.is_empty() {
        shapes.push(super::new_shape(2, vec![sign, soft(sign)], upper, read.right));
    }
    let shapes = parts.shapes(&shapes)?;
    let number = parts.number()?;
    Some(parts.class(number, movie::sprite_tag(number, &shapes), name))
}

/// What a picture can show that is made for it alone.
fn variants(parts: &mut Parts, read: &Read, picture: &One, start: &Hands) -> Option<Asking> {
    let n = picture.number;
    let own = parts.number()?;
    let title = parts.class(own, read.movie.sprite_again(&picture.sprite, own)?, format!("Title{n}"));
    let widest = (picture.made.bounds[2] - picture.made.bounds[0]) / read.disc;
    let mut drawn = |drawing: &draw::Picture, name: String| {
        let change = read.change(picture, &drawing.into());
        let shapes = parts.shapes(&change.shapes)?;
        let number = parts.number()?;
        Some(parts.class(number, read.movie.sprite_with(&change, &shapes, number)?, name))
    };
    let playstation = match draw::playstation(picture.control, widest) {
        Some(drawing) => Some(drawn(&drawing, format!("Pad{n}"))?),
        None => None,
    };
    let key = match start {
        Hands::Keys(keys) => keys.get(&picture.control).and_then(|name| Some((name.clone(), draw::key(name, widest)?))),
        Hands::Pad(..) => None,
    };
    let key = match key {
        Some((name, drawing)) => Some((name, drawn(&drawing, format!("Key{n}"))?)),
        None => None,
    };
    Some(Asking { number: n, control: picture.control, title, playstation, key })
}
