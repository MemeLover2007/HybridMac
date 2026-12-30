//! The few classes of our own in the copy of the movie, as the code that the UI runtime reads (ActionScript 3 bytecode, the
//! content of a `DoABC` tag). The title's own code is not touched and not read.
//!
//! There is one class for each sign, with nothing in it: whoever makes one gets the picture that belongs to it. And there is
//! `Live`, a picture that asks which sign counts now and shows that one:
//!
//! ```text
//! class Live extends Sprite {
//!     function Live(asked:String) {
//!         this.asked = asked; this.turn = TURNS - 1;
//!         addEventListener("addedToStage", back); addEventListener("removedFromStage", gone);
//!         back(null); look(null);
//!     }
//!     function back(e) { if (heard != 0) return; heard = 1; addEventListener("enterFrame", look); }
//!     function gone(e) { if (heard != 1) return; heard = 0; removeEventListener("enterFrame", look); }
//!     function look(e) {
//!         turn = turn + 1 & TURNS - 1; if (turn != 0) return;
//!         var now:Class = ApplicationDomain.currentDomain.getDefinition(asked) as Class;
//!         if (now === null || now === shown) return;
//!         var picture:DisplayObject = new now();
//!         shown = now; removeChildren(); addChild(picture);
//!     }
//! }
//! class Live30 extends Live { function Live30() { super("winmac.Now30"); } }
//! ```
//!
//! There is no class `Now30`: the layer answers that question with the class of a sign (`apps/winmac`, `prompts.rs`).
//! Scripts, scopes and the order of everything are as the usual compiler makes them, because that is what the runtime knows.

/// The package of our classes.
pub(super) const PACKAGE: &str = "winmac";
/// A picture asks once in so many frames; a power of two.
const TURNS: u8 = 8;

/// A class that a movie of ours has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Class {
    /// A picture alone.
    Still(String),
    /// A picture that asks for the class `asked` and shows it.
    Live { name: String, asked: String },
}

impl Class {
    pub(super) fn name(&self) -> &str {
        match self {
            Self::Still(name) | Self::Live { name, .. } => name,
        }
    }
}

/// A number of up to 32 bits, seven at a time.
fn number(out: &mut Vec<u8>, mut value: u32) {
    while value > 0x7F {
        out.push((value & 0x7F) as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// The words, and the names made of them. Each has a number from 1.
#[derive(Default)]
struct Words {
    strings: Vec<String>,
    spaces: Vec<u32>,
    names: Vec<(u32, u32)>,
}

fn place<T: PartialEq>(list: &mut Vec<T>, item: T) -> u32 {
    let at = list.iter().position(|i| *i == item).unwrap_or_else(|| {
        list.push(item);
        list.len() - 1
    });
    at as u32 + 1
}

impl Words {
    fn string(&mut self, text: &str) -> u32 {
        place(&mut self.strings, text.to_owned())
    }

    /// `text` in a package, "" for what is everybody's.
    fn name(&mut self, package: &str, text: &str) -> u32 {
        let package = self.string(package);
        let space = place(&mut self.spaces, package);
        let text = self.string(text);
        place(&mut self.names, (space, text))
    }

    fn write(&self, out: &mut Vec<u8>) {
        /// Of a namespace that is a package's, and of a name in one namespace.
        const PACKAGE_SPACE: u8 = 0x16;
        const NAME: u8 = 0x07;
        // No whole numbers, no others.
        out.extend([0, 0, 0]);
        number(out, self.strings.len() as u32 + 1);
        for text in &self.strings {
            number(out, text.len() as u32);
            out.extend(text.as_bytes());
        }
        number(out, self.spaces.len() as u32 + 1);
        for &package in &self.spaces {
            out.push(PACKAGE_SPACE);
            number(out, package);
        }
        out.push(0);
        number(out, self.names.len() as u32 + 1);
        for &(space, text) in &self.names {
            out.push(NAME);
            number(out, space);
            number(out, text);
        }
    }
}

mod op {
    pub const IFEQ_STRICT: u8 = 0x19;
    pub const IFNE: u8 = 0x14;
    pub const POP_SCOPE: u8 = 0x1D;
    pub const PUSH_NULL: u8 = 0x20;
    pub const PUSH_BYTE: u8 = 0x24;
    pub const PUSH_STRING: u8 = 0x2C;
    pub const PUSH_SCOPE: u8 = 0x30;
    pub const CONSTRUCT: u8 = 0x42;
    pub const CALL_PROPERTY: u8 = 0x46;
    pub const RETURN: u8 = 0x47;
    pub const CONSTRUCT_SUPER: u8 = 0x49;
    pub const CALL_AWAY: u8 = 0x4F;
    pub const NEW_CLASS: u8 = 0x58;
    pub const FIND_STRICT: u8 = 0x5D;
    pub const GET_LEX: u8 = 0x60;
    pub const SET_PROPERTY: u8 = 0x61;
    pub const GET_PROPERTY: u8 = 0x66;
    pub const INIT_PROPERTY: u8 = 0x68;
    pub const COERCE: u8 = 0x80;
    pub const AS_TYPE: u8 = 0x87;
    pub const ADD: u8 = 0xA0;
    pub const BIT_AND: u8 = 0xA8;
    pub const LOCAL: u8 = 0xD0;
    pub const SET_LOCAL: u8 = 0xD4;
}

/// Bytecode while it is written.
#[derive(Default)]
struct Code {
    bytes: Vec<u8>,
    /// Where jumps to the end are written, each 3 bytes.
    ends: Vec<usize>,
}

impl Code {
    fn op(&mut self, op: u8) -> &mut Self {
        self.bytes.push(op);
        self
    }

    fn with(&mut self, op: u8, value: u32) -> &mut Self {
        self.bytes.push(op);
        number(&mut self.bytes, value);
        self
    }

    fn call(&mut self, op: u8, name: u32, given: u32) -> &mut Self {
        self.with(op, name);
        number(&mut self.bytes, given);
        self
    }

    fn local(&mut self, n: u8) -> &mut Self {
        self.op(op::LOCAL + n)
    }

    /// Everything that is not in the usual two instructions at the start of a function.
    fn begin() -> Self {
        let mut code = Self::default();
        code.local(0).op(op::PUSH_SCOPE);
        code
    }

    fn byte(&mut self, value: u8) -> &mut Self {
        self.bytes.extend([op::PUSH_BYTE, value]);
        self
    }

    /// Leaves the function if the comparison holds.
    fn leave_if(&mut self, op: u8) -> &mut Self {
        self.op(op);
        self.ends.push(self.bytes.len());
        self.bytes.extend([0; 3]);
        self
    }

    fn end(&mut self) -> Vec<u8> {
        for &at in &self.ends {
            let far = (self.bytes.len() - at - 3) as u32;
            self.bytes[at..at + 3].copy_from_slice(&far.to_le_bytes()[..3]);
        }
        self.op(op::RETURN);
        std::mem::take(&mut self.bytes)
    }
}

/// A function: what it takes, how much room it needs, and what it does.
struct Function {
    takes: Vec<u32>,
    /// The type of what it gives back, 0 for the ones that make something.
    gives: u32,
    stack: u32,
    locals: u32,
    /// How many scopes are around it, and how many there are at most in it.
    scopes: (u32, u32),
    code: Vec<u8>,
}

/// What `Live` keeps, and what it can do.
struct Traits {
    /// Name and type.
    keeps: Vec<(u32, u32)>,
    /// Name and function.
    does: Vec<(u32, u32)>,
}

struct Made {
    name: u32,
    from: u32,
    makes: u32,
    once: u32,
    script: u32,
    traits: Traits,
}

/// The classes that a `Sprite` comes from, the first one first.
const LINE: [(&str, &str); 6] = [
    ("", "Object"),
    ("flash.events", "EventDispatcher"),
    ("flash.display", "DisplayObject"),
    ("flash.display", "InteractiveObject"),
    ("flash.display", "DisplayObjectContainer"),
    ("flash.display", "Sprite"),
];

/// The content of a `DoABC` tag with these classes.
pub(super) fn code(classes: &[Class]) -> Vec<u8> {
    let mut words = Words::default();
    let mut functions: Vec<Function> = Vec::new();
    let mut made: Vec<Made> = Vec::new();
    let base = (PACKAGE, "Live");
    let live = classes.iter().any(|c| matches!(c, Class::Live { .. }));
    // The class with nothing to it but what it comes from, and the script that brings it into being.
    let mut class = |words: &mut Words, functions: &mut Vec<Function>, name: &str, line: &[(&str, &str)], makes: Function, traits: Traits| {
        let around = line.len() as u32 + 2;
        let once = add_function(functions, Function { takes: vec![], gives: 0, stack: 1, locals: 1, scopes: (around, around + 1), code: Code::begin().end() });
        let makes = add_function(functions, makes);
        let name = words.name(PACKAGE, name);
        let mut script = Code::begin();
        script.with(op::FIND_STRICT, name);
        for (package, from) in line {
            script.with(op::GET_LEX, words.name(package, from)).op(op::PUSH_SCOPE);
        }
        let (package, from) = line[line.len() - 1];
        let from = words.name(package, from);
        script.with(op::GET_LEX, from).with(op::NEW_CLASS, made.len() as u32);
        for _ in line {
            script.op(op::POP_SCOPE);
        }
        script.with(op::INIT_PROPERTY, name);
        let script = add_function(functions, Function { takes: vec![], gives: 0, stack: 2, locals: 1, scopes: (1, around), code: script.end() });
        made.push(Made { name, from, makes, once, script, traits });
    };
    let none = || Traits { keeps: vec![], does: vec![] };
    let around = LINE.len() as u32 + 3;
    if live {
        let w = &mut words;
        let [asked, shown, turn, heard, look, back, gone] = ["asked", "shown", "turn", "heard", "look", "back", "gone"].map(|n| w.name("", n));
        let [listen, leave, clear, put] = ["addEventListener", "removeEventListener", "removeChildren", "addChild"].map(|n| w.name("", n));
        let [string, whole, any_class, void] = ["String", "int", "Class", "void"].map(|n| w.name("", n));
        let [domain, now, find] = [("flash.system", "ApplicationDomain"), ("", "currentDomain"), ("", "getDefinition")].map(|(p, n)| w.name(p, n));
        let picture = w.name("flash.display", "DisplayObject");
        let [frame, on_stage, off_stage] = ["enterFrame", "addedToStage", "removedFromStage"].map(|s| w.string(s));
        // `this.<listen>(event, this.<function>)`
        let on = |code: &mut Code, call: u32, event: u32, function: u32| {
            code.local(0).with(op::PUSH_STRING, event).local(0).with(op::GET_PROPERTY, function).call(op::CALL_AWAY, call, 2);
        };
        let mut makes = Code::begin();
        makes.local(0).with(op::CONSTRUCT_SUPER, 0);
        makes.local(0).local(1).with(op::INIT_PROPERTY, asked);
        makes.local(0).byte(TURNS - 1).with(op::INIT_PROPERTY, turn);
        makes.local(0).byte(0).with(op::INIT_PROPERTY, heard);
        on(&mut makes, listen, on_stage, back);
        on(&mut makes, listen, off_stage, gone);
        makes.local(0).op(op::PUSH_NULL).call(op::CALL_AWAY, back, 1);
        makes.local(0).op(op::PUSH_NULL).call(op::CALL_AWAY, look, 1);
        // Never twice at once, however often it comes and goes.
        let hears = [(0, listen), (1, leave)].map(|(was, call)| {
            let mut code = Code::begin();
            code.local(0).with(op::GET_PROPERTY, heard).byte(was).leave_if(op::IFNE);
            code.local(0).byte(1 - was).with(op::SET_PROPERTY, heard);
            on(&mut code, call, frame, look);
            code.end()
        });
        let mut looks = Code::begin();
        looks.op(op::PUSH_NULL).with(op::COERCE, any_class).op(op::SET_LOCAL + 2);
        looks.op(op::PUSH_NULL).with(op::COERCE, picture).op(op::SET_LOCAL + 3);
        looks.local(0).local(0).with(op::GET_PROPERTY, turn).byte(1).op(op::ADD).byte(TURNS - 1).op(op::BIT_AND).with(op::SET_PROPERTY, turn);
        looks.local(0).with(op::GET_PROPERTY, turn).byte(0).leave_if(op::IFNE);
        looks.with(op::GET_LEX, domain).with(op::GET_PROPERTY, now).local(0).with(op::GET_PROPERTY, asked).call(op::CALL_PROPERTY, find, 1);
        looks.with(op::GET_LEX, any_class).op(op::AS_TYPE).with(op::COERCE, any_class).op(op::SET_LOCAL + 2);
        looks.local(2).op(op::PUSH_NULL).leave_if(op::IFEQ_STRICT);
        looks.local(2).local(0).with(op::GET_PROPERTY, shown).leave_if(op::IFEQ_STRICT);
        // The new picture is there before the old one goes.
        looks.local(2).with(op::CONSTRUCT, 0).with(op::COERCE, picture).op(op::SET_LOCAL + 3);
        looks.local(0).local(2).with(op::SET_PROPERTY, shown);
        looks.local(0).call(op::CALL_AWAY, clear, 0);
        looks.local(0).local(3).call(op::CALL_AWAY, put, 1);
        let inside = |takes, gives, stack, locals, code| Function { takes, gives, stack, locals, scopes: (around, around + 1), code };
        let looks = add_function(&mut functions, inside(vec![0], void, 3, 4, looks.end()));
        let hears = hears.map(|code| add_function(&mut functions, inside(vec![0], void, 3, 2, code)));
        let traits = Traits { keeps: vec![(asked, string), (shown, any_class), (turn, whole), (heard, whole)], does: vec![(look, looks), (back, hears[0]), (gone, hears[1])] };
        class(&mut words, &mut functions, base.1, &LINE, inside(vec![string], 0, 3, 2, makes.end()), traits);
    }
    let line: Vec<_> = LINE.into_iter().chain([base]).collect();
    for one in classes {
        let mut makes = Code::begin();
        makes.local(0);
        let (line, stack) = match one {
            Class::Still(_) => (&line[..LINE.len()], 1),
            Class::Live { asked, .. } => {
                makes.with(op::PUSH_STRING, words.string(asked));
                (&line[..], 2)
            }
        };
        makes.with(op::CONSTRUCT_SUPER, stack - 1);
        let around = line.len() as u32 + 3;
        let makes = Function { takes: vec![], gives: 0, stack, locals: 1, scopes: (around, around + 1), code: makes.end() };
        class(&mut words, &mut functions, one.name(), line, makes, none());
    }
    written(&words, &functions, &made)
}

fn add_function(functions: &mut Vec<Function>, function: Function) -> u32 {
    functions.push(function);
    functions.len() as u32 - 1
}

fn written(words: &Words, functions: &[Function], made: &[Made]) -> Vec<u8> {
    // Read when it is needed, and the name of the tag.
    let mut out = vec![1, 0, 0, 0];
    out.extend(PACKAGE.as_bytes());
    out.push(0);
    // The version: 46.16.
    out.extend([16, 0, 46, 0]);
    words.write(&mut out);
    let out = &mut out;
    let list = |out: &mut Vec<u8>, values: &[u32]| values.iter().for_each(|&v| number(out, v));
    number(out, functions.len() as u32);
    for function in functions {
        // How many it takes, the types; no name, no flags.
        list(out, &[function.takes.len() as u32, function.gives]);
        list(out, &function.takes);
        list(out, &[0, 0]);
    }
    // Nothing said about the classes besides what they are.
    out.push(0);
    number(out, made.len() as u32);
    for class in made {
        const SEALED: u32 = 1;
        list(out, &[class.name, class.from, SEALED, 0, class.makes, (class.traits.keeps.len() + class.traits.does.len()) as u32]);
        for &(name, kind) in &class.traits.keeps {
            // A place for a value: where, its type, and nothing in it yet.
            list(out, &[name, 0, 0, kind, 0]);
        }
        for &(name, function) in &class.traits.does {
            list(out, &[name, 1, 0, function]);
        }
    }
    for class in made {
        list(out, &[class.once, 0]);
    }
    number(out, made.len() as u32);
    for (n, class) in made.iter().enumerate() {
        // One class each, at the first place.
        list(out, &[class.script, 1, class.name, 4, 0, n as u32]);
    }
    number(out, functions.len() as u32);
    for (n, function) in functions.iter().enumerate() {
        list(out, &[n as u32, function.stack, function.locals, function.scopes.0, function.scopes.1, function.code.len() as u32]);
        out.extend(&function.code);
        // Nothing is caught, and it has nothing of its own.
        out.extend([0, 0]);
    }
    std::mem::take(out)
}
