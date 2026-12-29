//! The movie whose pictures ask, played by a small machine of our own: it reads the tables, the sprites and the code as they
//! are written there, a second time and by itself, and counts what the code says it needs.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use super::movie::{Movie, tag};
use super::shape::{Colour, Shape};
use super::tests::picture;
use super::{ASKS, Button, Control, Family, Hands, Icons, Live, Look, Sign, draw, fixed, is_icon_movie, live, redraw, sample, sign};

/// What the interface's own classes are, as far as the code needs them.
const KNOWN: [(&str, &str); 7] = [
    ("Object", ""),
    ("flash.events.EventDispatcher", "Object"),
    ("flash.display.DisplayObject", "flash.events.EventDispatcher"),
    ("flash.display.InteractiveObject", "flash.display.DisplayObject"),
    ("flash.display.DisplayObjectContainer", "flash.display.InteractiveObject"),
    ("flash.display.Sprite", "flash.display.DisplayObjectContainer"),
    ("flash.system.ApplicationDomain", "Object"),
];

#[derive(Clone, Debug)]
enum Value {
    Null,
    Undefined,
    Number(i64),
    Text(String),
    Class(String),
    Object(Rc<Object>),
    /// A function of an object, by its name.
    Function(Rc<Object>, String),
    /// Where a script puts its class, and the domain.
    Global,
    Domain,
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Null, Self::Null) | (Self::Undefined, Self::Undefined) => true,
            (Self::Number(a), Self::Number(b)) => a == b,
            (Self::Text(a), Self::Text(b)) | (Self::Class(a), Self::Class(b)) => a == b,
            (Self::Object(a), Self::Object(b)) => Rc::ptr_eq(a, b),
            (Self::Function(a, f), Self::Function(b, g)) => Rc::ptr_eq(a, b) && f == g,
            _ => false,
        }
    }
}

#[derive(Debug)]
struct Object {
    class: String,
    keeps: RefCell<HashMap<String, Value>>,
    inside: RefCell<Vec<Rc<Object>>>,
    hears: RefCell<Vec<(String, String)>>,
}

struct Function {
    takes: usize,
    stack: usize,
    locals: usize,
    scopes: usize,
    code: Vec<u8>,
}

struct Class {
    from: String,
    makes: usize,
    script: usize,
    keeps: Vec<String>,
    does: HashMap<String, usize>,
}

/// The movie, read.
struct Player {
    classes: HashMap<String, Class>,
    functions: Vec<Function>,
    strings: Vec<String>,
    names: Vec<String>,
    /// A class's sprite, and what lies in each sprite.
    sprites: HashMap<String, u16>,
    inside: HashMap<u16, Vec<u16>>,
    /// What the layer says to a question, and every question so far.
    answers: RefCell<HashMap<String, String>>,
    asked: RefCell<Vec<String>>,
    begun: RefCell<Vec<String>>,
}

struct Reader<'a>(&'a [u8], usize);

impl Reader<'_> {
    fn byte(&mut self) -> u8 {
        self.1 += 1;
        self.0[self.1 - 1]
    }
    fn number(&mut self) -> usize {
        let (mut value, mut shift) = (0, 0);
        loop {
            let byte = self.byte();
            value |= usize::from(byte & 0x7F) << shift;
            shift += 7;
            if byte < 0x80 {
                return value;
            }
        }
    }
    fn many(&mut self, count: usize) -> Vec<usize> {
        (0..count).map(|_| self.number()).collect()
    }
    fn text(&mut self) -> String {
        let len = self.number();
        self.1 += len;
        String::from_utf8(self.0[self.1 - len..self.1].to_vec()).unwrap()
    }
}

fn tags(bytes: &[u8]) -> Vec<(u16, &[u8])> {
    let (mut list, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        let head = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let long = head & 63 == 63;
        let size = if long { u32::from_le_bytes(bytes[at + 2..at + 6].try_into().unwrap()) as usize } else { usize::from(head & 63) };
        let start = at + if long { 6 } else { 2 };
        list.push((head >> 6, &bytes[start..start + size]));
        at = start + size;
    }
    assert_eq!(list.last().map(|t| t.0), Some(0), "it ends");
    list
}

fn word(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

impl Player {
    fn new(movie: &[u8]) -> Self {
        assert_eq!(u32::from_le_bytes(movie[4..8].try_into().unwrap()) as usize, movie.len());
        let (mut sprites, mut inside, mut given) = (HashMap::new(), HashMap::new(), Vec::new());
        let mut code = None;
        let all = tags(&movie[8 + 11 + 4..]);
        for (n, (kind, body)) in all.iter().enumerate() {
            match kind {
                32 => given.push(word(body)),
                39 => {
                    given.push(word(body));
                    let shown: Vec<u16> = tags(&body[4..]).iter().filter(|t| t.0 == 26).map(|(_, place)| word(&place[3..])).collect();
                    assert!(shown.iter().all(|id| given.contains(id)), "what a sprite shows is there before it");
                    inside.insert(word(body), shown);
                }
                82 if *body != sample::CODE => {
                    assert_eq!((all[n - 1].1, &body[..4]), (sample::CODE, &[1, 0, 0, 0][..]), "right behind the title's own");
                    assert!(code.replace(&body[4..]).is_none());
                }
                76 => {
                    let mut at = 2;
                    for _ in 0..word(body) {
                        let end = at + 2 + body[at + 2..].iter().position(|&b| b == 0).unwrap();
                        let (id, name) = (word(&body[at..]), String::from_utf8(body[at + 2..end].to_vec()).unwrap());
                        assert!(id == 0 || given.contains(&id), "{name}");
                        assert!(sprites.insert(name, id).is_none());
                        at = end + 1;
                    }
                    assert_eq!(at, body.len());
                }
                _ => {}
            }
        }
        let mut unique = given.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), given.len(), "no number twice");
        let mut player = Self {
            classes: HashMap::new(),
            functions: Vec::new(),
            strings: Vec::new(),
            names: Vec::new(),
            sprites,
            inside,
            answers: RefCell::default(),
            asked: RefCell::default(),
            begun: RefCell::default(),
        };
        if let Some(code) = code {
            player.read(&code[code.iter().position(|&b| b == 0).unwrap() + 1..]);
        }
        player
    }

    fn read(&mut self, code: &[u8]) {
        let mut r = Reader(code, 4);
        assert_eq!(&code[..4], [16, 0, 46, 0]);
        assert_eq!(r.many(3), [0; 3]);
        self.strings = vec!["*".into()];
        self.strings.extend((1..r.number()).map(|_| r.text()));
        let spaces: Vec<usize> = [0].into_iter().chain((1..r.number()).map(|_| (r.byte() == 0x16).then(|| r.number()).unwrap())).collect();
        assert_eq!(r.number(), 0);
        self.names = vec!["*".into()];
        self.names.extend((1..r.number()).map(|_| {
            assert_eq!(r.byte(), 7);
            let (space, name) = (&self.strings[spaces[r.number()]], &self.strings[r.number()]);
            if space.is_empty() { name.clone() } else { format!("{space}.{name}") }
        }));
        let takes: Vec<usize> = (0..r.number())
            .map(|_| {
                let (takes, _gives) = (r.number(), r.number());
                r.many(takes);
                assert_eq!(r.many(2), [0, 0]);
                takes
            })
            .collect();
        assert_eq!(r.number(), 0);
        let count = r.number();
        let mut list = Vec::new();
        for _ in 0..count {
            let head = r.many(5);
            assert_eq!(head[2..4], [1, 0]);
            let (mut keeps, mut does) = (Vec::new(), HashMap::new());
            for _ in 0..r.number() {
                let (name, kind) = (self.names[r.number()].clone(), r.byte());
                match kind {
                    0 => {
                        assert!(r.many(3)[2] == 0);
                        keeps.push(name);
                    }
                    1 => drop(does.insert(name, r.many(2)[1])),
                    _ => panic!("{kind}"),
                }
            }
            list.push((self.names[head[0]].clone(), Class { from: self.names[head[1]].clone(), makes: head[4], script: 0, keeps, does }));
        }
        for _ in 0..count {
            assert_eq!(r.many(2)[1], 0);
        }
        assert_eq!(r.number(), count);
        for (n, class) in list.iter_mut().enumerate() {
            let script = r.many(6);
            assert_eq!((script[1], &self.names[script[2]], &script[3..]), (1, &class.0, &[4, 0, n][..]));
            class.1.script = script[0];
        }
        assert_eq!(r.number(), takes.len());
        for (n, &takes) in takes.iter().enumerate() {
            let head = r.many(6);
            assert_eq!(head[0], n);
            let code = r.0[r.1..r.1 + head[5]].to_vec();
            r.1 += head[5];
            assert_eq!(r.many(2), [0, 0]);
            self.functions.push(Function { takes, stack: head[1], locals: head[2], scopes: head[4] - head[3], code });
        }
        assert_eq!(r.1, code.len(), "nothing is left over");
        for (name, class) in list {
            assert!(self.classes.insert(name, class).is_none());
        }
    }

    /// Whether `class` is `from` or comes from it.
    fn is(&self, class: &str, from: &str) -> bool {
        class == from || {
            let above = self.classes.get(class).map(|c| c.from.as_str()).or_else(|| KNOWN.iter().find(|k| k.0 == class).map(|k| k.1));
            above.is_some_and(|above| !above.is_empty() && self.is(above, from))
        }
    }

    /// The class with this name, brought into being by its script when it is needed for the first time.
    fn class(&self, name: &str) -> Value {
        if let Some(class) = self.classes.get(name) && !self.begun.borrow().iter().any(|n| n == name) {
            self.begun.borrow_mut().push(name.to_owned());
            self.run(class.script, vec![Value::Global]);
        }
        assert!(self.classes.contains_key(name) || name == "Class" || KNOWN.iter().any(|k| k.0 == name), "{name}");
        Value::Class(name.to_owned())
    }

    /// `new class()`, with everything that its sprite shows.
    fn make(&self, class: &str) -> Rc<Object> {
        let object = Rc::new(Object { class: class.to_owned(), keeps: RefCell::default(), inside: RefCell::default(), hears: RefCell::default() });
        self.fill(&object, *self.sprites.get(class).unwrap_or_else(|| panic!("{class} has no picture")));
        self.run(self.classes[class].makes, vec![Value::Object(object.clone())]);
        object
    }

    fn fill(&self, object: &Rc<Object>, sprite: u16) {
        for id in &self.inside[&sprite] {
            if !self.inside.contains_key(id) {
                continue;
            }
            let class = self.sprites.iter().find(|(_, of)| *of == id).map(|(name, _)| name.clone());
            object.inside.borrow_mut().push(self.make(&class.unwrap()));
        }
    }

    fn call(&self, object: &Rc<Object>, name: &str, given: Vec<Value>) {
        let mut class = object.class.as_str();
        while let Some(is) = self.classes.get(class) {
            if let Some(&function) = is.does.get(name) {
                return self.run(function, [vec![Value::Object(object.clone())], given].concat());
            }
            class = &is.from;
        }
        match (name, &given[..]) {
            ("addEventListener", [Value::Text(event), Value::Function(of, does)]) => {
                assert!(Rc::ptr_eq(of, object));
                object.hears.borrow_mut().push((event.clone(), does.clone()));
            }
            ("removeEventListener", [Value::Text(event), Value::Function(_, does)]) => {
                object.hears.borrow_mut().retain(|h| h != &(event.clone(), does.clone()));
            }
            ("removeChildren", []) => {
                let gone = std::mem::take(&mut *object.inside.borrow_mut());
                gone.iter().for_each(|child| self.tell(child, "removedFromStage"));
            }
            ("addChild", [Value::Object(child)]) => {
                object.inside.borrow_mut().push(child.clone());
                self.tell(child, "addedToStage");
            }
            _ => panic!("{name} {given:?}"),
        }
    }

    /// An event for an object and everything in it.
    fn tell(&self, object: &Rc<Object>, event: &str) {
        let hears = object.hears.borrow().clone();
        for (_, does) in hears.iter().filter(|h| h.0 == event) {
            self.call(object, does, vec![Value::Object(object.clone())]);
        }
        let inside = object.inside.borrow().clone();
        inside.iter().for_each(|child| self.tell(child, event));
    }

    fn run(&self, function: usize, given: Vec<Value>) {
        let function = &self.functions[function];
        assert_eq!(given.len(), function.takes + 1);
        let mut locals = given;
        assert!(locals.len() <= function.locals);
        locals.resize(function.locals, Value::Undefined);
        let (mut stack, mut scopes): (Vec<Value>, usize) = (Vec::new(), 0);
        let mut r = Reader(&function.code, 0);
        loop {
            assert!(stack.len() <= function.stack && scopes <= function.scopes);
            let op = r.byte();
            macro_rules! pop {
                () => {
                    stack.pop().expect("something on the stack")
                };
            }
            let name = |r: &mut Reader| self.names[r.number()].clone();
            match op {
                0x14 | 0x19 => {
                    let far = u32::from_le_bytes([r.byte(), r.byte(), r.byte(), 0]) as usize;
                    let same = pop!() == pop!();
                    if same == (op == 0x19) {
                        r.1 += far;
                    }
                }
                0x1D => scopes -= 1,
                0x20 => stack.push(Value::Null),
                0x24 => stack.push(Value::Number(i64::from(r.byte().cast_signed()))),
                0x2C => stack.push(Value::Text(self.strings[r.number()].clone())),
                0x30 => {
                    drop(pop!());
                    scopes += 1;
                }
                0x42 => {
                    assert_eq!(r.number(), 0);
                    let Value::Class(class) = pop!() else { panic!("not a class") };
                    stack.push(Value::Object(self.make(&class)));
                }
                0x46 => {
                    assert_eq!((name(&mut r).as_str(), r.number()), ("getDefinition", 1));
                    let (Value::Text(asked), Value::Domain) = (pop!(), pop!()) else { panic!("asked something else") };
                    self.asked.borrow_mut().push(asked.clone());
                    // A name that nobody answers is nothing at all.
                    stack.push(self.answers.borrow().get(&asked).map_or(Value::Null, |class| self.class(class)));
                }
                0x47 => {
                    assert!(stack.is_empty(), "nothing is left on the stack");
                    return;
                }
                0x49 => {
                    let count = r.number();
                    let given: Vec<Value> = (0..count).map(|_| pop!()).collect();
                    let Value::Object(object) = pop!() else { panic!("not an object") };
                    // From which class this function is, to know the one above it.
                    let mut class = object.class.as_str();
                    while !std::ptr::eq(&self.functions[self.classes[class].makes], function) {
                        class = &self.classes[class].from;
                    }
                    let above = &self.classes[class].from;
                    if let Some(above) = self.classes.get(above) {
                        self.run(above.makes, [vec![Value::Object(object)], given].concat());
                    } else {
                        assert!(given.is_empty() && self.is(above, "flash.display.DisplayObject"));
                    }
                }
                0x4F => {
                    let (name, count) = (name(&mut r), r.number());
                    let mut given: Vec<Value> = (0..count).map(|_| pop!()).collect();
                    given.reverse();
                    let Value::Object(object) = pop!() else { panic!("{name} of nothing") };
                    self.call(&object, &name, given);
                }
                0x58 => {
                    let n = r.number();
                    assert!(matches!(pop!(), Value::Class(_)));
                    stack.push(Value::Number(n as i64));
                }
                0x5D => {
                    name(&mut r);
                    stack.push(Value::Global);
                }
                0x60 => stack.push(match name(&mut r).as_str() {
                    // A class of our own that is not there yet is made first.
                    other => self.class(other),
                }),
                0x61 | 0x68 => {
                    let (name, value) = (name(&mut r), pop!());
                    match pop!() {
                        Value::Object(object) => {
                            let mut class = object.class.as_str();
                            while !self.classes[class].keeps.contains(&name) {
                                class = &self.classes[class].from;
                            }
                            object.keeps.borrow_mut().insert(name, value);
                        }
                        Value::Global => assert!(op == 0x68 && matches!(value, Value::Number(_))),
                        other => panic!("{other:?}"),
                    }
                }
                0x66 => {
                    let name = name(&mut r);
                    let value = match pop!() {
                        Value::Class(class) if class == "flash.system.ApplicationDomain" && name == "currentDomain" => Value::Domain,
                        Value::Object(object) => {
                            let kept = object.keeps.borrow().get(&name).cloned();
                            let mut class = object.class.as_str();
                            loop {
                                let is = &self.classes[class];
                                if is.does.contains_key(&name) {
                                    break Value::Function(object.clone(), name);
                                }
                                if is.keeps.contains(&name) {
                                    // As it comes a place for a class is null.
                                    break kept.unwrap_or(Value::Null);
                                }
                                class = &is.from;
                            }
                        }
                        other => panic!("{name} of {other:?}"),
                    };
                    stack.push(value);
                }
                0x80 => {
                    let (kind, value) = (name(&mut r), pop!());
                    match &value {
                        Value::Null => {}
                        Value::Class(_) => assert_eq!(kind, "Class"),
                        Value::Object(object) => assert!(self.is(&object.class, &kind)),
                        other => panic!("{other:?} as {kind}"),
                    }
                    stack.push(value);
                }
                0x87 => {
                    assert_eq!(pop!(), Value::Class("Class".into()));
                    let value = pop!();
                    stack.push(if matches!(value, Value::Class(_)) { value } else { Value::Null });
                }
                0xA0 | 0xA8 => {
                    let (Value::Number(b), Value::Number(a)) = (pop!(), pop!()) else { panic!("no numbers") };
                    stack.push(Value::Number(if op == 0xA0 { a + b } else { a & b }));
                }
                0xD0..=0xD3 => stack.push(locals[usize::from(op - 0xD0)].clone()),
                0xD4..=0xD7 => locals[usize::from(op - 0xD4)] = pop!(),
                _ => panic!("{op:#x} at {}", r.1 - 1),
            }
        }
    }

    /// The layer's answers for `hands`.
    fn hands(&self, live: &Live, hands: &Hands) {
        let now = live.now(hands).into_iter().map(|(number, class)| (format!("{ASKS}{number}"), live.classes[class].clone()));
        *self.answers.borrow_mut() = now.collect();
    }

    /// A button's picture as the title makes one: its own class is not ours, so only what lies in it is made.
    fn button(&self, number: u32) -> Rc<Object> {
        let sprite = self.sprites[&format!("Made.up.Sign_{number}")];
        let object = Rc::new(Object { class: "the title's".into(), keeps: RefCell::default(), inside: RefCell::default(), hears: RefCell::default() });
        self.fill(&object, sprite);
        object
    }
}

/// What a button shows: its one picture, which asks, has one in it.
fn shown(button: &Rc<Object>) -> (String, Rc<Object>) {
    let asks = button.inside.borrow()[0].clone();
    assert_eq!((button.inside.borrow().len(), asks.inside.borrow().len()), (1, 1));
    let picture = asks.inside.borrow()[0].clone();
    (picture.class.clone(), picture)
}

fn whole() -> Vec<u8> {
    sample::console(true, &sample::icons_with_ways(), &[sample::CODE])
}

fn pad(family: Family, list: &[(Control, Option<Button>)]) -> Hands {
    Hands::Pad(family, list.iter().copied().collect())
}

fn keys(list: &[(Control, &str)]) -> BTreeMap<Control, String> {
    list.iter().map(|&(control, key)| (control, key.to_owned())).collect()
}

/// The shapes that a class of the copy shows.
fn shapes(movie: &[u8], class: &str) -> Vec<Shape> {
    let movie = Movie::read(movie).unwrap();
    let (id, _) = movie.names().unwrap().into_iter().find(|(_, n)| *n == class.as_bytes()).unwrap();
    movie.sprite(id).unwrap().layers.into_iter().map(|l| l.shape).collect()
}

/// A picture is right when it is made, changes within eight frames of a change and only then, and is quiet when it is away.
#[test]
fn a_picture_on_the_screen_follows_what_counts() {
    let start = pad(Family::PlayStation, &[]);
    let copy = live(&whole(), &sample::icons_with_ways(), &start, "").unwrap();
    let player = Player::new(&copy.movie);
    player.hands(&copy, &start);
    let button = player.button(208);
    player.tell(&button, "addedToStage");
    let first = shown(&button);
    assert_eq!(first.0, "winmac.Pad208");
    let count = |frames: usize| {
        player.asked.borrow_mut().clear();
        (0..frames).for_each(|_| player.tell(&button, "enterFrame"));
        player.asked.borrow().len()
    };
    assert_eq!(count(80), 10, "once in eight frames");
    assert!(Rc::ptr_eq(&shown(&button).1, &first.1), "nothing is made anew without a change");
    for (hands, class) in [
        (pad(Family::PlayStation, &[(Control::Rt, Some(Button::R1))]), "winmac.Pad206".to_owned()),
        (pad(Family::Xbox, &[]), "winmac.Title208".into()),
        (pad(Family::Xbox, &[(Control::Rt, Some(Button::South))]), "winmac.Title201".into()),
        (pad(Family::Xbox, &[(Control::Rt, Some(Button::Up))]), "winmac.Title215".into()),
        (Hands::Keys(keys(&[(Control::Rt, "W")])), format!("winmac.Sign{}", sign::number_of(&Sign::Key("W".into())).unwrap())),
        (start.clone(), "winmac.Pad208".into()),
    ] {
        player.hands(&copy, &hands);
        assert_eq!(count(8), 1);
        assert_eq!(shown(&button).0, class);
    }
    // Away from the screen it does not ask; back again it does, and not twice as often.
    for _ in 0..3 {
        player.tell(&button, "removedFromStage");
        assert_eq!(count(40), 0);
        player.tell(&button, "addedToStage");
        player.tell(&button, "addedToStage");
        assert_eq!(count(40), 5);
    }
    // Nobody answers: it keeps what it has.
    player.answers.borrow_mut().clear();
    assert_eq!(count(40), 5);
    assert_eq!(shown(&button).0, "winmac.Pad208");
    // Made while nobody answers it shows what was right for the copy.
    assert_eq!(shown(&player.button(201)).0, "winmac.Pad201");
    assert_eq!(shown(&player.button(215)).0, "winmac.Title215");
    // What is no single button is the title's as it was.
    assert_eq!(picture(&copy.movie, 213), picture(&whole(), 213));
}

/// Every class can be made, and shows something.
#[test]
fn every_sign_in_the_copy_has_its_picture() {
    let copy = live(&whole(), &sample::icons_with_ways(), &Hands::Keys(keys(&[(Control::A, "Space")])), "\u{df}\u{dc}").unwrap();
    let player = Player::new(&copy.movie);
    assert_eq!(player.classes.len(), copy.classes.len() + GAME.len() + 1);
    for class in &copy.classes {
        assert!(matches!(player.class(class), Value::Class(_)));
        player.make(class);
        assert!(!shapes(&copy.movie, class).is_empty(), "{class}");
    }
    // Every table has every name, and the title's names are all still there.
    let count = |movie: &[u8]| Movie::read(movie).unwrap().names().unwrap().len();
    assert_eq!(count(&copy.movie), count(&whole()) + player.classes.len() - 1);
    assert_eq!(copy.names.len(), 16);
}

/// Who changes nothing sees what `redraw` has always drawn, to the last corner.
#[test]
fn as_it_comes_the_pictures_are_the_ones_there_always_were() {
    let icons = sample::icons_with_ways();
    let list = keys(&[
        (Control::A, "Space"), (Control::B, "C"), (Control::X, "R"), (Control::Lb, "Tab"), (Control::Rb, "Q"), (Control::Lt, "U"), (Control::Menu, "Esc"),
        (Control::Ls, "Shift"),
    ]);
    for (hands, look) in [(pad(Family::PlayStation, &[]), Look::PlayStation), (Hands::Keys(list.clone()), Look::Keyboard(list))] {
        let old = redraw(&whole(), &icons, &look).unwrap();
        assert_eq!(fixed(&whole(), &icons, &hands).unwrap(), old);
        let copy = live(&whole(), &icons, &hands, "").unwrap();
        assert!(is_icon_movie(&copy.movie, &icons));
        for (number, class) in copy.now(&hands) {
            assert_eq!(shapes(&copy.movie, &copy.classes[class]), picture(&old, number), "{number}");
        }
    }
    // An Xbox controller: the title's own pictures, and for a layer that cannot answer its own movie.
    let xbox = pad(Family::Xbox, &[]);
    let copy = live(&whole(), &icons, &xbox, "").unwrap();
    for (number, class) in copy.now(&xbox) {
        assert_eq!(shapes(&copy.movie, &copy.classes[class]), picture(&whole(), number));
    }
    assert_eq!(fixed(&whole(), &icons, &xbox), Err("every picture is the title's own"));
}

const GAME: [Control; 16] = [
    Control::A, Control::B, Control::X, Control::Y, Control::Lb, Control::Rb, Control::Lt, Control::Rt, Control::Ls, Control::Rs, Control::View, Control::Menu,
    Control::Up, Control::Down, Control::Left, Control::Right,
];

/// Every button of the title's on every button of every controller: always the picture of the one to press, never the old one.
#[test]
fn every_button_can_be_on_every_other_one() {
    let icons = sample::icons_with_ways();
    let copy = live(&whole(), &icons, &pad(Family::PlayStation, &[]), "").unwrap();
    for family in [Family::Xbox, Family::PlayStation, Family::Nintendo] {
        // What each button of the controller looks like, whoever's it is for the title.
        let mut looks: BTreeMap<Button, usize> = BTreeMap::new();
        for spot in Button::ALL {
            for control in GAME {
                let hands = pad(family, &[(control, Some(spot))]);
                let now = copy.now(&hands);
                let number = icons.0.iter().find(|(_, c)| *c == control).unwrap().0;
                let class = now.iter().find(|(n, _)| *n == number).unwrap().1;
                assert_eq!(*looks.entry(spot).or_insert(class), class, "{family:?} {spot:?} {control:?}");
                // All others stay as they are.
                let home = copy.now(&pad(family, &[]));
                assert!(now.iter().zip(&home).all(|(a, b)| a.0 == number || a == b));
            }
        }
        for (a, &one) in &looks {
            for (b, &other) in &looks {
                // Only the touchpad is where another button does the same.
                let same = a == b || (family != Family::PlayStation && [a, b].contains(&&Button::Touchpad) && [a, b].contains(&&Button::Create));
                assert_eq!(one == other, same, "{family:?} {a:?} {b:?}");
            }
        }
    }
    let none = copy.now(&pad(Family::Nintendo, &[(Control::Lb, None)]));
    assert_eq!(copy.classes[none.iter().find(|n| n.0 == 205).unwrap().1], format!("winmac.Sign{}", sign::number_of(&Sign::Nothing).unwrap()));
}

/// As it comes each controller has its own signs, and the title's pictures only where they do not say whose they are.
#[test]
fn each_controller_has_its_own_signs() {
    use Control::{Down, Left, Ls, Right, Rs, Up};
    let title_s = |family| GAME.into_iter().filter(|&control| pad(family, &[]).sign(control) == Sign::Title(control)).collect::<Vec<_>>();
    assert_eq!(title_s(Family::Xbox), GAME);
    for (family, same) in [(Family::PlayStation, vec![Up, Down, Left, Right]), (Family::Nintendo, vec![Up, Down, Left, Right, Ls, Rs])] {
        for control in GAME {
            let sign = pad(family, &[]).sign(control);
            assert_eq!(sign == Sign::Title(control), same.contains(&control), "{family:?} {control:?}");
            assert!(same.contains(&control) || matches!(&sign, Sign::Pad(whose, _) if *whose == family), "{sign:?}");
        }
    }
}

/// Notes that name the ways of the direction pad give the very copy that notes without them give, also when just those pictures
/// are made in another way than all others.
#[test]
fn the_ways_have_no_say_in_how_the_others_are_drawn() {
    let mut icons = sample::icons_with_ways();
    icons.0.rotate_right(4);
    let without = Icons(icons.0.iter().map(|&(number, control)| (number, if number >= 215 { Control::Other } else { control })).collect());
    let [movie, turned] = [true, false].map(|right| sample::console(right, &icons, &[]));
    let ways = sample::console(true, &Icons(icons.0[..4].to_vec()), &[]);
    let upto = 8 + movie[8..].iter().zip(&ways[8..]).take_while(|(a, b)| a == b).count();
    let mixed = [&turned[..upto], &movie[upto..]].concat();
    assert!(mixed != movie && mixed != turned && mixed.len() == movie.len());
    for look in [Look::PlayStation, Look::Keyboard(BTreeMap::from([(Control::A, "Space".to_owned()), (Control::Rt, "O".to_owned())]))] {
        let copy = redraw(&mixed, &icons, &look).unwrap();
        assert!(copy == redraw(&mixed, &without, &look).unwrap());
        assert_eq!(copy.len(), redraw(&movie, &icons, &look).unwrap().len());
    }
}

/// The same for a layer that cannot answer: the copy for a binding shows it.
#[test]
fn a_copy_for_one_binding_shows_that_binding() {
    let icons = sample::icons_with_ways();
    let hands = pad(Family::PlayStation, &[(Control::Rt, Some(Button::South)), (Control::A, Some(Button::R2)), (Control::Lb, Some(Button::Paddle1)), (Control::Rb, None), (Control::Y, Some(Button::Up))]);
    let copy = fixed(&whole(), &icons, &hands).unwrap();
    let old = redraw(&whole(), &icons, &Look::PlayStation).unwrap();
    // No code of ours is needed, and no name more than there was.
    let player = Player::new(&copy);
    assert!(player.classes.is_empty());
    assert_eq!(Movie::read(&copy).unwrap().names().unwrap(), Movie::read(&whole()).unwrap().names().unwrap());
    let inside = |number: u32| -> Vec<Shape> {
        let id = player.inside[&player.sprites[&format!("Made.up.Sign_{number}")]][0];
        Movie::read(&copy).unwrap().sprite(id).unwrap().layers.into_iter().map(|l| l.shape).collect()
    };
    assert_eq!((inside(208), inside(201), inside(204)), (picture(&old, 201), picture(&old, 208), picture(&whole(), 215)));
    assert_eq!((inside(202), inside(215)), (picture(&old, 202), picture(&whole(), 215)));
    assert!(inside(205) != picture(&old, 205) && inside(206) != picture(&old, 206) && inside(205) != inside(206));
    // Notes that do not know which picture a direction is: it is drawn.
    let older = Icons(icons.0.iter().map(|&(n, c)| (n, if n > 214 { Control::Other } else { c })).collect());
    let copy = fixed(&whole(), &older, &pad(Family::Xbox, &[(Control::A, Some(Button::Up))])).unwrap();
    let player = Player::new(&copy);
    let id = player.inside[&player.sprites["Made.up.Sign_201"]][0];
    assert_eq!(Movie::read(&copy).unwrap().sprite(id).unwrap().layers.len(), 2);
}

/// What the layer calls keys (`gameinput_labels.rs`, the names on a cap), and a sign of every keyboard that has more than the
/// letters of English.
#[test]
fn every_key_that_can_be_chosen_has_a_sign_of_its_own() {
    let mut names: Vec<String> = [
        "Esc", "Shift", "Space", "Return", "Ctrl", "Backspace", "Tab", "Cmd", "Caps", "Up", "Down", "Left", "Right", "Ins", "Del", "Home", "End", "PgUp", "PgDn",
        "Num+", "Num-", "Num*", "Num/", "Num.", "Left mouse", "Right mouse", "Middle mouse", "M4", "M5", "Wheel up", "Wheel down",
    ]
    .map(String::from)
    .to_vec();
    names.extend((0..10).map(|n| format!("Num{n}")).chain([1, 2, 3, 4, 5, 6, 11, 12, 13, 14, 15, 16, 17, 18, 19].map(|n| format!("F{n}"))));
    names.extend(('A'..='Z').chain('0'..='9').chain("-=[]\\;'`,./".chars()).map(String::from));
    let everywhere = names.len();
    let signs = "\u{df}\u{dc}\u{d6}\u{c4}#+<^\u{b4}\u{c9}\u{c8}\u{c7}\u{c0}\u{d9}$*!:)\u{b2}\u{d1}\u{ba}\u{c5}\u{c6}\u{d8}\u{a7}\u{a8}\u{11e}\u{15e}\u{130}\u{ab}~\u{42d}\u{416}\u{425}\u{42a}\u{411}\u{42e}\u{401}";
    names.extend(signs.chars().map(String::from));
    let copy = live(&whole(), &sample::icons_with_ways(), &pad(Family::PlayStation, &[]), signs).unwrap();
    let mut seen = BTreeMap::new();
    for name in &names {
        let class = copy.now(&Hands::Keys(keys(&[(Control::Rt, name)]))).into_iter().find(|n| n.0 == 208).unwrap().1;
        assert!(copy.classes[class].starts_with("winmac.Sign"), "{name}");
        if let Some(other) = seen.insert(class, name) {
            panic!("{name} and {other} look the same");
        }
    }
    let mut drawn: Vec<(Vec<Shape>, &String)> = Vec::new();
    for (&class, &name) in &seen {
        let looks = shapes(&copy.movie, &copy.classes[class]);
        if let Some((_, other)) = drawn.iter().find(|(known, _)| *known == looks) {
            // Backspace is an arrow to the left as well, and a letter of Russian looks like the X.
            let alike = [["Left", "Backspace"], ["X", "\u{425}"]];
            assert!(alike.iter().any(|two| two.contains(&name.as_str()) && two.contains(&other.as_str())), "{name} {other}");
        }
        drawn.push((looks, name));
    }
    // A sign that this keyboard does not have is left out, and then the title's picture is the right one.
    let small = live(&whole(), &sample::icons_with_ways(), &pad(Family::PlayStation, &[]), "").unwrap();
    assert!(small.movie.len() < copy.movie.len() && seen.len() > everywhere);
    let class = small.now(&Hands::Keys(keys(&[(Control::Rt, "\u{df}")]))).into_iter().find(|n| n.0 == 208).unwrap().1;
    assert_eq!(small.classes[class], "winmac.Title208");
    // The one letter that has no capital is not an S.
    assert_ne!(sign::number_of(&Sign::Key("\u{df}".into())), sign::number_of(&Sign::Key("S".into())));
    assert_eq!(sign::number_of(&Sign::Key("\u{fc}".into())), sign::number_of(&Sign::Key("\u{dc}".into())));
    assert_eq!(Hands::Keys(keys(&[(Control::A, "\u{20ac}")])).sign(Control::A), Sign::Title(Control::A));
}

/// Every drawing stays in the room of a button.
#[test]
fn no_sign_is_larger_than_a_button() {
    for (n, (sign, picture)) in sign::all().iter().enumerate() {
        let all = [picture.base.as_ref(), Some(&picture.sign), Some(&picture.edge)];
        for (x, y) in all.into_iter().flatten().flat_map(|ink: &draw::Ink| ink.outlines(0, 1000.0, [0.0; 2])).flat_map(|o| o.corners) {
            assert!(x.abs() <= 660 && y.abs() <= 505, "{n} {sign:?} {x} {y}");
        }
    }
}

/// A movie that is made in another way keeps every picture, with a reason in plain words; nothing is ever a crash.
#[test]
fn a_movie_that_is_not_as_expected_stays_the_title_s() {
    let icons = sample::icons_with_ways();
    let start = pad(Family::PlayStation, &[]);
    let no = |movie: &[u8]| live(movie, &icons, &start, "").unwrap_err();
    assert_eq!(no(&sample::console(true, &icons, &[])), "the movie has its code and its names in another order");
    assert_eq!(no(&sample::movie(&[sample::show()])), "this is not the movie with the button pictures");
    // A sprite of the movie shows a button by itself; and one that stands behind the names.
    let good = whole();
    let list = tags(&good[23..]);
    let again = |change: &dyn Fn(&mut Vec<Vec<u8>>)| {
        let mut list: Vec<Vec<u8>> = list[..list.len() - 1].iter().map(|(code, body)| tag(*code, body)).collect();
        change(&mut list);
        sample::movie(&list)
    };
    assert_eq!(again(&|_| {}), good);
    let names = list.iter().position(|t| t.0 == 82).unwrap();
    let shows = |id: u16| again(&move |list| list.insert(names, sample::sprite(950, 1, &[sample::place(1, id, (0, 0)), sample::show()])));
    assert_eq!(no(&shows(19)), "the movie shows a button's picture by itself");
    assert!(live(&shows(901), &icons, &start, "").is_ok());
    let late = again(&|list| {
        let code = list.remove(names);
        list.insert(3, code);
    });
    assert_eq!(no(&late), "the movie has its code and its names in another order");
    // Two pieces of code: ours comes after both.
    let two = again(&|list| list.insert(names, tag(82, b"\x01\0\0\0first\0")));
    let made = live(&two, &icons, &start, "").unwrap().movie;
    let codes: Vec<&[u8]> = tags(&made[23..]).into_iter().filter(|t| t.0 == 82).map(|t| t.1).collect();
    assert!(codes.len() == 3 && codes[1] == sample::CODE && codes[2].starts_with(b"\x01\0\0\0winmac\0"));
    // Cut short and with wrong bytes.
    for end in (0..good.len()).step_by(97) {
        assert!(live(&good[..end], &icons, &start, "").is_err());
    }
    for at in (8..good.len()).step_by(211) {
        let mut bad = good.clone();
        bad[at] ^= 0xFF;
        if let Ok(copy) = live(&bad, &icons, &start, "") {
            assert!(Movie::read(&copy.movie).is_some());
        }
        let _ = fixed(&bad, &icons, &pad(Family::Nintendo, &[]));
    }
}

/// The colours of the other pictures of a set, whatever theirs are.
#[test]
fn shared_signs_have_the_colours_of_the_face_buttons() {
    let copy = live(&whole(), &sample::icons_with_ways(), &pad(Family::PlayStation, &[]), "").unwrap();
    let light: Colour = [0xF2, 0xF2, 0xF2, 0xFF];
    let key = sign::number_of(&Sign::Key("W".into())).unwrap();
    let looks = shapes(&copy.movie, &format!("winmac.Sign{key}"));
    assert_eq!((super::tests::at(&looks, 640.0, 180.0), looks[1].fills[0]), (Some(light), [0x16, 0x16, 0x16, 0xFF]));
}
