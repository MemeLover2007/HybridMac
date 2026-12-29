//! The settings menu over the game: toggled with F10, driven by a pad's
//! d-pad or left stick, A and B and the shoulders, or by the keyboard's
//! arrows, Enter, Escape, Tab and the page keys (`crate::modules::gameinput`
//! gives the buttons held at each of its polls). While it is open the
//! title is given no pad or keyboard input. Drawn by `winmac_gpu::overlay`.
//!
//! mac: a pad's View and Menu buttons together toggle it too
//! (`crate::modules::gameinput`).
//!
//! Its page Game ends the title, the way closing its window does. It asks
//! first, and the cursor starts on Cancel.
//!
//! It goes to the bridge twice, as words ([`hybrid`]) that the bridge draws
//! in HybridMac's look, and as the classic panel for where that does not go.

mod hybrid;

use std::time::{Duration, Instant};

use super::options::{Page, Target, When};
use winmac_gpu::overlay::{self, Band, Panel, Row, Span, Tone};

use super::{Pick, State, file, save, state};

/// The menu's actions, as bits of what is held.
pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CONFIRM: u32 = 0x10;
pub const BACK: u32 = 0x20;
pub const PREV_PAGE: u32 = 0x40;
pub const NEXT_PAGE: u32 = 0x80;
pub const TOGGLE: u32 = 0x100;

/// Who worked the menu last: its last line names those keys or buttons.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Hand {
    /// Nobody yet, or a controller that nobody knows.
    #[default]
    Any,
    Keys,
    /// A controller, by the signs on it.
    PlayStation,
    Xbox,
    Nintendo,
}

impl Hand {
    /// What chooses, what goes back, and what hides the menu besides that.
    fn words(self) -> [&'static str; 3] {
        match self {
            Hand::Any => ["A/Enter", "B/Esc", "   F10 hide"],
            Hand::Keys => ["Enter", "Esc", "   F10 hide"],
            Hand::PlayStation => ["Cross", "Circle", ""],
            Hand::Xbox => ["A", "B", ""],
            // The same places, with each other's letter on them.
            Hand::Nintendo => ["B", "A", ""],
        }
    }
}

const DIRECTIONS: u32 = UP | DOWN | LEFT | RIGHT;
/// A direction held repeats after this, then this often.
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(90);

const COLUMNS: u16 = 76;
/// Options shown at once; the list scrolls past them.
const VISIBLE: usize = 14;
const LABEL_AT: u16 = 2;
const VALUE_AT: u16 = 34;
const WHEN_AT: u16 = 60;
/// The second column of the Controls page's keys.
const KEYS_AT: u16 = 40;
/// Rows of the selected option's description.
const ABOUT_ROWS: usize = 2;
/// Rows of when its change takes effect.
const EFFECT_ROWS: usize = 2;

#[derive(Default)]
pub(super) struct Menu {
    open: bool,
    page: usize,
    /// Per page: the option the cursor is on and the first one shown.
    cursor: [usize; PAGES.len()],
    top: [usize; PAGES.len()],
    /// While a value is being chosen: its index in the option's picks
    /// (0 the default).
    edit: Option<usize>,
    /// What was held at the last poll.
    held: u32,
    /// Who pressed the last of it.
    hand: Hand,
    /// The direction repeating and when it repeats next.
    repeat: Option<(u32, Instant)>,
    /// A line for the next panel (a refused change).
    note: Option<String>,
    /// While it asks whether to quit: the answer the cursor is on, of [`ANSWERS`].
    asked: Option<usize>,
    /// Quitting was confirmed: the title is ending, and nothing here reads input any more.
    ending: bool,
    /// How often the bridge had answered when this was last shown (`winmac_gpu::live::answers`).
    answers: u32,
}

/// The answers to "Quit the game?", the harmless one first.
const ANSWERS: [&str; 2] = ["Cancel", "Quit game"];
/// What it says above them.
const QUESTION: [&str; 2] = ["Quit the game?", "Save in the game first. What you did since the last save may be lost."];

/// What the way out does, below the list.
const QUIT_ABOUT: &str = "Closes the game, the same as the close button of its window. It asks you first.";

/// What the cursor of a page can stand on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    /// An option, by its index into the state's.
    Option(usize),
    /// Ends the title, after a question.
    Quit,
}

// Every per-page array is sized by this list (the cursor and the first row shown), so a page added here has its slots.
const PAGES: [Page; 3] = [Page::Picture, Page::Controls, Page::Game];

/// A page's name in the menu's title row.
fn page_name(page: Page) -> &'static str {
    match page {
        Page::Picture => "Picture",
        Page::Controls => "Controls",
        Page::Game => "Game",
    }
}

/// The title row's tabs: each page's name, the one shown in brackets, from `column` on.
fn tabs(page: usize) -> Vec<(u16, String, bool)> {
    let texts: Vec<(String, bool)> = PAGES
        .iter()
        .enumerate()
        .map(|(i, p)| if i == page { (format!("[{}]", page_name(*p)), true) } else { (format!(" {} ", page_name(*p)), false) })
        .collect();
    // Right-aligned in the panel; each tab takes its text and 2 columns.
    let width: u16 = texts.iter().map(|(t, _)| t.len() as u16 + 2).sum();
    let mut column = COLUMNS.saturating_sub(width).max(12);
    texts
        .into_iter()
        .map(|(text, on)| {
            let at = column;
            column += text.len() as u16 + 2;
            (at, text, on)
        })
        .collect()
}

/// The options of page `page`, by index into the state's.
fn on_page(s: &State, page: usize) -> Vec<usize> {
    (0..s.opts.len())
        .filter(|&i| s.opts[i].def.page == PAGES[page])
        .collect()
}

/// Everything page `page` lists: its options, and on the page Game the way out below them.
fn items(s: &State, page: usize) -> Vec<Item> {
    let quit = (PAGES[page] == Page::Game).then_some(Item::Quit);
    on_page(s, page).into_iter().map(Item::Option).chain(quit).collect()
}

/// Where `pick` stands in an option's picks: the default first.
fn index(pick: Pick) -> usize {
    pick.map_or(0, |i| i + 1)
}

fn pick(index: usize) -> Pick {
    index.checked_sub(1)
}

/// The menu's share of a poll of the input: the actions held now, and who holds them.
/// True if the title is to get no input from this poll.
pub fn input(by: &[(u32, Hand)]) -> bool {
    // mac: not where no backend draws the panel in this run (`super::load`).
    state().as_mut().is_some_and(|s| s.drawn && step_by(s, by))
}

fn step_by(s: &mut State, by: &[(u32, Hand)]) -> bool {
    if let Some(&(_, hand)) = by.iter().find(|(held, _)| held & !s.menu.held != 0) {
        s.menu.hand = hand;
    }
    step(s, by.iter().fold(0, |all, (held, _)| all | held))
}

fn step(s: &mut State, held: u32) -> bool {
    let pressed = held & !s.menu.held;
    s.menu.held = held;
    if s.menu.ending {
        return true;
    }
    if pressed & TOGGLE != 0 {
        if s.menu.open {
            close(s);
        } else {
            s.menu.open = true;
            show(s);
        }
        return true;
    }
    if !s.menu.open {
        // What is still held from closing it is the caller's to keep back (`MenuRelease`), each pad and key for itself.
        return false;
    }
    let now = Instant::now();
    let mut act = pressed;
    match s.menu.repeat {
        _ if pressed & DIRECTIONS != 0 => {
            let d = pressed & DIRECTIONS;
            s.menu.repeat = Some((d & d.wrapping_neg(), now + REPEAT_AFTER));
        }
        Some((d, _)) if held & d == 0 => s.menu.repeat = None,
        Some((d, at)) if now >= at => {
            act |= d;
            s.menu.repeat = Some((d, now + REPEAT_EVERY));
        }
        _ => {}
    }
    if act != 0 {
        act_on(s, act);
    }
    // What the bridge made of a change is known one picture later, and is shown then, not at the next key.
    if s.menu.open && (act != 0 || s.menu.answers != winmac_gpu::live::answers()) {
        show(s);
    }
    true
}

fn close(s: &mut State) {
    s.menu.open = false;
    s.menu.edit = None;
    s.menu.repeat = None;
    s.menu.note = None;
    s.menu.asked = None;
    overlay::hide();
}

/// One of [`ANSWERS`] is chosen or given. Not a ring, so that a held stick stays at its end.
fn answer(s: &mut State, at: usize, act: u32) {
    if act & BACK != 0 {
        s.menu.asked = None;
    } else if act & CONFIRM != 0 {
        s.menu.asked = None;
        if at != 0 {
            s.menu.ending = true;
            quit();
        }
    } else if act & (UP | LEFT) != 0 {
        s.menu.asked = Some(at.saturating_sub(1));
    } else if act & (DOWN | RIGHT) != 0 {
        s.menu.asked = Some((at + 1).min(ANSWERS.len() - 1));
    }
}

/// Ends the title as closing its window does: it is suspended first, as on the console. Returns at once.
fn quit() {
    println!("settings       menu: quit game");
    #[cfg(all(windows, not(test)))]
    crate::modules::lifecycle::end_title("quit from the menu", Box::new(|| {}));
}

fn act_on(s: &mut State, act: u32) {
    if let Some(at) = s.menu.asked {
        return answer(s, at, act);
    }
    let page = s.menu.page;
    let list = items(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let Some(&item) = list.get(at) else { return };
    s.menu.note = None;
    if let (Some(e), Item::Option(o)) = (s.menu.edit, item) {
        let n = s.opts[o].def.choices.len() + 1;
        if act & (UP | LEFT) != 0 {
            s.menu.edit = Some((e + n - 1) % n);
        } else if act & (DOWN | RIGHT) != 0 {
            s.menu.edit = Some((e + 1) % n);
        } else if act & CONFIRM != 0 {
            s.menu.edit = None;
            change(s, o, pick(e));
        } else if act & BACK != 0 {
            s.menu.edit = None;
        }
        return;
    }
    if act & UP != 0 {
        s.menu.cursor[page] = (at + list.len() - 1) % list.len();
    } else if act & DOWN != 0 {
        s.menu.cursor[page] = (at + 1) % list.len();
    } else if act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (page + PAGES.len() - 1) % PAGES.len();
    } else if act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (page + 1) % PAGES.len();
    } else if act & CONFIRM != 0 {
        match item {
            Item::Option(o) => s.menu.edit = Some(index(s.opts[o].wanted)),
            Item::Quit => {
                s.menu.asked = Some(0);
                // A stick that is still held must not walk to the second answer by itself: there it has to be pressed anew.
                s.menu.repeat = None;
            }
        }
    } else if act & BACK != 0 {
        close(s);
        return;
    }
    // The cursor's row stays in view.
    let page = s.menu.page;
    let at = s.menu.cursor[page];
    let top = &mut s.menu.top[page];
    if at < *top {
        *top = at;
    } else if at >= *top + VISIBLE {
        *top = at + 1 - VISIBLE;
    }
}

/// The file's value of option `o` becomes `to`: written to the file and
/// given to the layer at once.
fn change(s: &mut State, o: usize, to: Pick) {
    let opt = &mut s.opts[o];
    if opt.wanted == to {
        // F7 and a controller switch first person past the menu: chosen once more, the same choice holds again.
        if opt.def.target == Target::FirstPerson {
            super::ours(opt.def.target, opt.written());
        }
        return;
    }
    let (was, def) = (opt.text(opt.wanted), opt.def);
    opt.wanted = to;
    let text = to.map_or("default", |i| def.choices[i].text);
    s.file.set(def.key, text, def.page);
    let saved = match save(&s.path, &s.file.text()) {
        Ok(()) => format!("written to {}", s.path.display()),
        Err(e) => format!("not written to {} ({e})", s.path.display()),
    };
    super::ours(def.target, to.map(|i| def.choices[i].value));
    println!("settings       menu: {} {} -> {}, at once; {saved}", def.key, was, s.opts[o].text(to));
}

/// Words of `text` in lines of at most `width` characters.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("one line at least");
        if !line.is_empty() && line.len() + 1 + word.len() > width {
            lines.push(word.to_owned());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}

fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
    Span {
        column,
        text: text.into(),
        tone,
    }
}

fn row(band: Band, spans: Vec<Span>) -> Row {
    Row { band, spans }
}

fn rule() -> Row {
    row(Band::Rule, Vec::new())
}

fn when_text(when: When) -> (&'static str, Tone) {
    match when {
        When::Now => ("now", Tone::Now),
    }
}

/// The line above the keys for a pad's buttons.
const KEYS_TITLE: &str = "A controller's buttons and their keys on this keyboard:";

/// The Controls page's free rows: the keys for a pad's buttons.
fn key_rows(keys: &[(&'static str, String)]) -> Vec<Vec<Span>> {
    if keys.is_empty() {
        return Vec::new();
    }
    let half = keys.len().div_ceil(2);
    let mut rows = vec![Vec::new(), vec![span(LABEL_AT, KEYS_TITLE, Tone::Dim)]];
    for n in 0..half {
        let mut spans = Vec::new();
        for (column, i) in [(LABEL_AT, n), (KEYS_AT, n + half)] {
            if let Some((button, key)) = keys.get(i) {
                spans.extend([span(column, *button, Tone::Value), span(column + 10, key.as_str(), Tone::Text)]);
            }
        }
        rows.push(spans);
    }
    rows
}

/// The rows of the question before the title ends, and of the moment in which it does.
fn question_rows(menu: &Menu) -> Vec<Row> {
    if menu.ending {
        return vec![row(Band::Plain, Vec::new()), row(Band::Plain, vec![span(LABEL_AT, "Closing the game.", Tone::Heading)])];
    }
    let mut rows = vec![row(Band::Plain, Vec::new())];
    rows.extend(QUESTION.iter().zip([Tone::Heading, Tone::Text]).map(|(&text, tone)| row(Band::Plain, vec![span(LABEL_AT, text, tone)])));
    rows.push(row(Band::Plain, Vec::new()));
    rows.extend(ANSWERS.iter().enumerate().map(|(i, &text)| {
        let (band, tone) = if menu.asked == Some(i) { (Band::Selected, Tone::Heading) } else { (Band::Plain, Tone::Text) };
        row(band, vec![span(LABEL_AT, text, tone)])
    }));
    rows
}

/// The keys for a pad's buttons, on the page that shows them.
fn keys(s: &State) -> Vec<(&'static str, String)> {
    if PAGES[s.menu.page] == Page::Controls { crate::modules::gameinput::button_keys() } else { Vec::new() }
}

/// The menu as it stands is shown from the next present.
fn show(s: &mut State) {
    s.menu.answers = winmac_gpu::live::answers();
    match hybrid::wanted().then(|| hybrid::message(s, &keys(s))).flatten() {
        Some(words) => overlay::show_menu(panel(s), words),
        None => overlay::show(panel(s)),
    }
}

/// The panel for the menu as it stands. It has the same height whatever it shows.
fn panel(s: &State) -> Panel {
    let page = s.menu.page;
    let list = items(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let top = s.menu.top[page];
    let mut rows = Vec::new();
    let mut title = vec![span(1, "Settings", Tone::Heading)];
    for (column, text, on) in tabs(page) {
        title.push(span(column, text, if on { Tone::Value } else { Tone::Dim }));
    }
    rows.push(row(Band::Title, title));
    let about_page = match PAGES[page] {
        Page::Picture => "The native Metal backend's picture; changes take effect at once.",
        Page::Controls => "Mouse and keyboard; changes take effect at once.",
        Page::Game => "The game itself; changes take effect at once.",
    };
    rows.push(row(
        Band::Plain,
        vec![
            span(1, about_page, Tone::Dim),
            span(WHEN_AT + 6, format!("{}/{}", at + 1, list.len()), Tone::Dim),
        ],
    ));
    rows.push(rule());
    let mut free = key_rows(&keys(s)).into_iter();
    let asking = s.menu.asked.is_some() || s.menu.ending;
    if asking {
        let mut question = question_rows(&s.menu);
        question.resize(VISIBLE, row(Band::Plain, Vec::new()));
        rows.append(&mut question);
    }
    for slot in 0..if asking { 0 } else { VISIBLE } {
        let Some(&item) = list.get(top + slot) else {
            rows.push(row(Band::Plain, free.next().unwrap_or_default()));
            continue;
        };
        let selected = top + slot == at;
        let label_tone = if selected { Tone::Heading } else { Tone::Text };
        let spans = match item {
            Item::Option(o) => {
                let opt = &s.opts[o];
                let value = match s.menu.edit.filter(|_| selected) {
                    Some(e) => format!("< {} >", opt.text(pick(e))),
                    None => opt.text(opt.wanted),
                };
                let (w, t) = when_text(opt.def.when);
                vec![span(LABEL_AT, opt.def.label, label_tone), span(VALUE_AT, value, Tone::Value), span(WHEN_AT, w, t)]
            }
            Item::Quit => vec![span(LABEL_AT, ANSWERS[1], label_tone)],
        };
        rows.push(row(
            if selected {
                Band::Selected
            } else {
                Band::Plain
            },
            spans,
        ));
    }
    rows.push(rule());
    let selected = match list.get(at) {
        Some(&Item::Option(o)) => Some(&s.opts[o]),
        _ => None,
    };
    let mut about = match selected {
        Some(o) => wrap(o.def.about, (COLUMNS - 2) as usize),
        None if asking => Vec::new(),
        None => wrap(QUIT_ABOUT, (COLUMNS - 2) as usize),
    };
    about.resize(ABOUT_ROWS, String::new());
    for line in about.into_iter().take(ABOUT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Text)]));
    }
    let (effect, effect_tone, state_line) = match selected {
        Some(o) => (file::when(o.def.when), Tone::Now, super::ours_status(o.def.target)),
        None => (String::new(), Tone::Dim, String::new()),
    };
    let mut effect = wrap(&effect, (COLUMNS - 2) as usize);
    effect.resize(EFFECT_ROWS, String::new());
    for line in effect.into_iter().take(EFFECT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, effect_tone)]));
    }
    let line = s.menu.note.clone().unwrap_or(state_line);
    rows.push(row(Band::Plain, vec![span(1, line, Tone::Later)]));
    rows.push(rule());
    let [yes, no, hide] = s.menu.hand.words();
    let hints = if s.menu.ending {
        String::new()
    } else if s.menu.asked.is_some() {
        format!("Up/Down choose   {yes} do it   {no} cancel")
    } else if s.menu.edit.is_some() {
        format!("Left/Right choose   {yes} set   {no} cancel")
    } else {
        format!("Up/Down move   Left/Right page   {yes} {}   {no} close{hide}", if PAGES[page] == Page::Game { "choose" } else { "change" })
    };
    rows.push(row(Band::Plain, vec![span(1, hints, Tone::Dim)]));
    Panel { columns: COLUMNS, rows }
}

#[cfg(test)]
mod page_tests {
    use super::super::SETTINGS;
    use super::*;

    /// What frame generation costs is said on the panel itself, not cut off.
    #[test]
    fn the_text_on_frame_generation_fits_the_panel() {
        for s in super::super::SETTINGS.iter().filter(|s| s.key.starts_with("frame_generation")) {
            let lines = wrap(s.about, (COLUMNS - 2) as usize);
            assert!(lines.len() <= ABOUT_ROWS && lines.iter().all(|l| l.len() <= (COLUMNS - 2) as usize), "{}: {lines:?}", s.key);
        }
    }

    /// The last line names the keys or the buttons of whoever pressed something last, in both forms of the menu.
    #[test]
    fn the_last_line_names_what_was_used_last() {
        let opts = super::super::SETTINGS.iter().map(|def| super::super::Opt { def, wanted: None }).collect();
        let mut s = State { path: Default::default(), file: file::File::parse(""), opts, menu: Menu::default(), drawn: true };
        let last = |s: &State| panel(s).rows.last().unwrap().spans[0].text.clone();
        let sent = |s: &State| String::from_utf8(hybrid::message(s, &[]).unwrap()).unwrap().split('\x1f').nth(10).unwrap().to_owned();
        assert_eq!((last(&s).as_str(), sent(&s).as_str()), ("Up/Down move   Left/Right page   A/Enter change   B/Esc close   F10 hide", "0"));
        // The keyboard opens it, two controllers are there. What is held on does not count again, and at rest nothing changes.
        for (by, hand, line) in [
            ([TOGGLE, 0, 0], "1", "Enter change   Esc close   F10 hide"),
            ([TOGGLE, DOWN, 0], "2", "Cross change   Circle close"),
            ([TOGGLE, 0, 0], "2", "Cross change   Circle close"),
            ([0, 0, 0], "2", "Cross change   Circle close"),
            ([0, 0, UP], "4", "B change   A close"),
            ([0, UP, UP], "4", "B change   A close"),
            ([0, 0, 0], "4", "B change   A close"),
            ([DOWN, 0, 0], "1", "Enter change   Esc close   F10 hide"),
        ] {
            assert!(step_by(&mut s, &[(by[0], Hand::Keys), (by[1], Hand::PlayStation), (by[2], Hand::Nintendo)]));
            assert_eq!((last(&s), sent(&s).as_str()), (format!("Up/Down move   Left/Right page   {line}"), hand), "{by:?}");
        }
        s.menu.held = 0;
        assert!(step_by(&mut s, &[(DOWN, Hand::Xbox)]) && last(&s).ends_with("page   A change   B close"));
        for hand in [Hand::Any, Hand::Keys, Hand::PlayStation, Hand::Xbox, Hand::Nintendo] {
            s.menu.hand = hand;
            let [yes, no, _] = hand.words();
            for page in 0..PAGES.len() {
                (s.menu.page, s.menu.edit, s.menu.asked) = (page, None, None);
                assert!(last(&s).len() <= (COLUMNS - 2) as usize, "{hand:?}");
                s.menu.edit = Some(0);
                assert_eq!(last(&s), format!("Left/Right choose   {yes} set   {no} cancel"));
                s.menu.asked = Some(0);
                assert_eq!(last(&s), format!("Up/Down choose   {yes} do it   {no} cancel"));
            }
        }
    }

    /// Closed, it takes nothing any more, whatever is still held.
    #[test]
    fn the_closed_menu_takes_no_input() {
        let opts = super::super::SETTINGS.iter().map(|def| super::super::Opt { def, wanted: None }).collect();
        let mut s = State { path: Default::default(), file: file::File::parse(""), opts, menu: Menu::default(), drawn: true };
        let taken = [TOGGLE, 0, DOWN, TOGGLE, DOWN, 0].map(|held| step(&mut s, held));
        assert_eq!(taken, [true, true, true, true, false, false]);
    }

    /// Whatever kind of frame generation is chosen, every option of the page is there and none moves.
    #[test]
    fn the_page_stays_the_same_with_every_kind_of_frame_generation() {
        let opts = super::super::SETTINGS.iter().map(|def| super::super::Opt { def, wanted: None }).collect();
        let mut s = State { path: Default::default(), file: file::File::parse(""), opts, menu: Menu::default(), drawn: true };
        let at = s.opts.iter().position(|o| o.def.key == "frame_generation").unwrap();
        let all: Vec<&str> = SETTINGS.iter().filter(|s| s.page == Page::Picture).map(|s| s.key).collect();
        for choice in 0..s.opts[at].def.choices.len() {
            s.opts[at].wanted = Some(choice);
            let shown: Vec<&str> = on_page(&s, 0).iter().map(|&i| s.opts[i].def.key).collect();
            assert_eq!(shown, all, "{}", s.opts[at].def.choices[choice].text);
        }
    }

    fn fresh() -> State {
        let opts = SETTINGS.iter().map(|def| super::super::Opt { def, wanted: None }).collect();
        State { path: Default::default(), file: file::File::parse(""), opts, menu: Menu::default(), drawn: true }
    }

    /// Presses and lets go of each, and says whether the title got any of it.
    fn press(s: &mut State, all: &[u32]) -> bool {
        all.iter().any(|&a| !step(s, a) || !step(s, 0))
    }

    /// All text of the panel, and the row under the cursor.
    fn seen(s: &State) -> (String, String) {
        let text = |r: &Row| r.spans.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
        let panel = panel(s);
        let on: Vec<String> = panel.rows.iter().filter(|r| r.band == Band::Selected).map(text).collect();
        assert!(on.len() <= 1, "{on:?}");
        (panel.rows.iter().map(text).collect::<Vec<_>>().join("\n"), on.concat())
    }

    /// One page back from the first is the page Game, and its way out asks before it does anything.
    #[test]
    fn quitting_asks_first_and_starts_on_cancel() {
        let mut s = fresh();
        assert!(!press(&mut s, &[TOGGLE, LEFT, UP]));
        assert_eq!((PAGES[s.menu.page], seen(&s).1.as_str()), (Page::Game, "Quit game"));
        assert!(!press(&mut s, &[CONFIRM]));
        let (all, on) = seen(&s);
        assert_eq!((on.as_str(), s.menu.ending), ("Cancel", false));
        assert!(QUESTION.iter().all(|q| all.contains(q)) && all.contains("Quit game"));
        // Pressing the same button again only cancels.
        assert!(!press(&mut s, &[CONFIRM]));
        assert_eq!((s.menu.asked, s.menu.ending, s.menu.open), (None, false, true));
        // B and F10 leave the question without quitting, and it starts on Cancel again.
        assert!(!press(&mut s, &[CONFIRM, DOWN, BACK, CONFIRM]));
        assert_eq!((seen(&s).1.as_str(), s.menu.ending), ("Cancel", false));
        assert!(step(&mut s, DOWN) && step(&mut s, TOGGLE));
        assert_eq!((s.menu.open, s.menu.asked, s.menu.ending), (false, None, false));
    }

    /// Whoever still holds the stick that brought the cursor to Quit game stays on Cancel, however long: the second press of the button
    /// changes nothing then either.
    #[test]
    fn a_direction_still_held_does_not_answer() {
        for held in [UP, DOWN, LEFT, RIGHT] {
            let mut s = fresh();
            s.menu.page = PAGES.iter().position(|p| *p == Page::Game).unwrap();
            s.menu.cursor[s.menu.page] = items(&s, s.menu.page).iter().position(|i| *i == Item::Quit).unwrap();
            assert!(!press(&mut s, &[TOGGLE]));
            s.menu.held = held;
            s.menu.repeat = Some((held, Instant::now() + REPEAT_AFTER));
            assert!(step(&mut s, held | CONFIRM));
            assert_eq!(seen(&s).1, "Cancel");
            for _ in 0..3 {
                // As if the time were over until it repeats.
                if let Some((_, at)) = &mut s.menu.repeat {
                    *at = Instant::now();
                }
                assert!(step(&mut s, held));
            }
            assert_eq!(seen(&s).1, "Cancel", "{held:#x}");
            assert!(step(&mut s, held | CONFIRM));
            assert_eq!((s.menu.asked, s.menu.ending), (None, false));
        }
    }

    /// F7 has switched it meanwhile: the choice the menu already shows counts all the same.
    #[test]
    fn the_same_choice_of_first_person_holds_again() {
        let _alone = crate::first_person::TESTED.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = fresh();
        let o = s.opts.iter().position(|o| o.def.target == Target::FirstPerson).unwrap();
        for on in [false, true] {
            let to = SETTINGS.iter().find(|d| d.target == Target::FirstPerson).unwrap().choices.iter().position(|c| (c.value != 0.0) == on);
            s.opts[o].wanted = to;
            crate::first_person::set(!on);
            change(&mut s, o, to);
            assert_eq!(crate::first_person::on(), on);
        }
        crate::first_person::set(false);
    }

    /// Down and the button: the title ends, and from then on it and the menu get no input.
    #[test]
    fn quitting_goes_through_the_second_answer() {
        for (to_quit, back) in [(DOWN, UP), (RIGHT, LEFT)] {
            let mut s = fresh();
            assert!(!press(&mut s, &[TOGGLE, PREV_PAGE, UP, CONFIRM, to_quit, back]));
            assert_eq!(seen(&s).1, "Cancel");
            // The answers are no ring: held on, the cursor stays at the end.
            assert!(!press(&mut s, &[to_quit, to_quit, to_quit]));
            assert_eq!((seen(&s).1.as_str(), s.menu.ending), ("Quit game", false));
            assert!(!press(&mut s, &[CONFIRM]));
            assert!(s.menu.ending && seen(&s).0.contains("Closing the game."));
            assert!(!press(&mut s, &[TOGGLE, BACK, CONFIRM, TOGGLE]));
            assert!(s.menu.ending && s.menu.open);
        }
    }

    /// The panel neither grows nor shrinks, and no line is cut off, on any page and in the question.
    #[test]
    fn the_panel_keeps_its_size() {
        let mut s = fresh();
        let mut heights = Vec::new();
        for state in 0..PAGES.len() + 3 {
            s.menu.page = state.min(PAGES.len() - 1);
            s.menu.asked = (state == PAGES.len() || state == PAGES.len() + 1).then(|| state - PAGES.len());
            s.menu.ending = state == PAGES.len() + 2;
            let panel = panel(&s);
            for span in panel.rows.iter().flat_map(|r| &r.spans) {
                assert!(span.column as usize + span.text.len() <= COLUMNS as usize, "{}", span.text);
            }
            heights.push(panel.rows.len());
        }
        assert!(heights.windows(2).all(|h| h[0] == h[1]), "{heights:?}");
        assert!(wrap(QUIT_ABOUT, (COLUMNS - 2) as usize).len() <= ABOUT_ROWS);
        for o in SETTINGS.iter().filter(|o| o.page == Page::Game) {
            assert!(wrap(o.about, (COLUMNS - 2) as usize).len() <= ABOUT_ROWS, "{}", o.key);
        }
    }

    #[test]
    fn every_page_has_its_tab_and_its_slots() {
        let menu = Menu::default();
        assert_eq!(menu.cursor.len(), PAGES.len());
        assert_eq!(menu.top.len(), PAGES.len());
        for page in 0..PAGES.len() {
            let tabs = tabs(page);
            assert_eq!(tabs.len(), PAGES.len());
            // The bracketed tab is the page shown, by its own name.
            let (_, text, on) = &tabs[page];
            assert!(*on && text.contains(page_name(PAGES[page])), "page {page}: {text}");
            assert_eq!(tabs.iter().filter(|t| t.2).count(), 1);
            // The row fits the panel, after "Settings".
            let (at, text, _) = tabs.last().unwrap();
            assert!(at + text.len() as u16 <= COLUMNS && tabs[0].0 > 10);
        }
    }

    /// The keys fit into the rows the Controls page has left, and each into its column.
    #[test]
    fn the_keys_fit_the_controls_page() {
        let options = super::super::SETTINGS.iter().filter(|s| s.page == Page::Controls).count();
        // The second keyboard has none of the letters where they are meant: that takes the most room.
        for (classic, place, seat) in [(false, 0, false), (true, 0, false), (false, 1, false), (true, 1, false), (false, 1, true)] {
            let keys = crate::modules::gameinput::keys_of_buttons(classic, true, seat, |_| place);
            let rows = key_rows(&keys);
            assert!(options + rows.len() <= VISIBLE, "{} rows", rows.len());
            assert_eq!(rows.iter().flatten().count(), 1 + 2 * keys.len());
            for spans in &rows {
                for (n, s) in spans.iter().enumerate() {
                    let end = s.column + s.text.len() as u16;
                    assert!(end < spans.get(n + 1).map_or(COLUMNS, |next| next.column), "{}", s.text);
                }
            }
        }
        assert!(key_rows(&[]).is_empty());
    }
}
