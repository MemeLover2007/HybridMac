//! The settings menu as words and numbers, for the Metal bridge to draw it with the Mac's own letters
//! (tools/metal/bridge/hybrid-menu.h). It says the same as the classic panel (`super::panel`), which stands in for it.
//!
//! One message of UTF-8 text, its fields apart by [`SEP`], the items of a field that is a list by [`PART`]:
//!
//! 1. `HM3`
//! 2. the pages' names (a list), and which one is shown
//! 3. the row the cursor is on, of those sent
//! 4. what the menu does: 0 it shows a page, 1 a value is being chosen, 2 it asks, 3 the game is closing
//! 5. how many rows follow
//! 6. the text below them, a line on how the option stands, 1 if that line is a warning
//! 7. the line above the keys
//! 8. whose keys or buttons the last line names (`super::Hand`): 0 all of them, 1 the keyboard's, 2 PlayStation's, 3 Xbox's, 4 Nintendo's
//! 9. four fields a row: the option's key (for its symbol), its name, its value and how that is drawn: `on` and `off` (a switch),
//!    `choice`, `action` (it does something), `none`, or `ask` with the number of the answer the cursor is on (the value is the list
//!    of answers)
//! 10. a controller's buttons and their keys, two fields each
//!
//! `None` where something does not go into that form: the classic panel is shown.

use super::super::{Opt, Target, ours_status};
use super::{ANSWERS, Item, KEYS_TITLE, PAGES, QUESTION, QUIT_ABOUT, State, VISIBLE, file, items, page_name, pick};
use winmac_gpu::live::{self, Live};

const SEP: &str = "\x1f";
const PART: &str = "\x1e";
/// As the bridge has them.
const MOST_KEYS: usize = 20;
const MOST_BYTES: usize = 16_384;

/// Whether the bridge is asked to draw the menu: yes, unless `WINMAC_HYBRID_MENU` is 0.
pub(super) fn wanted() -> bool {
    std::env::var("WINMAC_HYBRID_MENU").as_deref() != Ok("0")
}

/// A choice's text as a sign: the file's words are all small.
fn shown(text: &str) -> String {
    match text {
        "metalfx" => "MetalFX".to_owned(),
        x if x.ends_with('x') && x.starts_with(|c: char| c.is_ascii_digit()) => x.replace('x', "\u{d7}"),
        x => {
            let mut letters = x.chars();
            letters.next().map(|c| c.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
        }
    }
}

/// What an option at default is at the moment, where that can be told.
fn inherited(opt: &Opt) -> String {
    let now = |option| live::state(option).map(|s| s.0);
    let value = match opt.def.target {
        Target::FrameGeneration => now(Live::FrameGeneration),
        Target::PresentFilter => now(Live::PresentFilter),
        Target::FrameCounter => now(Live::FrameCounter),
        Target::HdrLook => now(Live::HdrLook),
        Target::AntiLag => now(Live::AntiLag),
        Target::FirstPerson => Some(u32::from(crate::first_person::on())),
        Target::Effect(effect) => Some(u32::from(winmac_gpu::screen_effects::there(effect))),
        // (The window has more steps than the menu.)
        Target::Vignette => return format!("{}%", winmac_gpu::vignette::percent()),
        Target::Upscaler | Target::Control(_) => None,
    };
    value
        .and_then(|v| opt.def.choices.iter().find(|c| c.value == f64::from(v)))
        .map_or_else(|| "Default".to_owned(), |c| shown(c.text))
}

/// An option's row. `edit`: the pick the cursor is on while one is being chosen. It is only a look ahead, nothing is set by it.
fn setting(opt: &Opt, edit: Option<usize>) -> [String; 4] {
    let value = match edit.map_or(opt.wanted, pick) {
        Some(i) => shown(opt.def.choices[i].text),
        None if edit.is_some() => "Default".to_owned(),
        None => inherited(opt),
    };
    let style = match (opt.def.target, value.as_str()) {
        (Target::FrameCounter | Target::FirstPerson | Target::AntiLag | Target::Effect(_), "On") => "on",
        (Target::FrameCounter | Target::FirstPerson | Target::AntiLag | Target::Effect(_), "Off") => "off",
        _ => "choice",
    };
    [opt.def.key.to_owned(), opt.def.label.to_owned(), value, style.to_owned()]
}

/// The way out's row: what it does, what it asks, or that it is under way.
fn quit(s: &State) -> [String; 4] {
    let (name, value, style) = match s.menu.asked {
        _ if s.menu.ending => ("Closing the game.", String::new(), "none".to_owned()),
        Some(at) => (QUESTION[0], ANSWERS.join(PART), format!("ask{at}")),
        None => (ANSWERS[1], String::new(), "action".to_owned()),
    };
    ["quit".to_owned(), name.to_owned(), value, style]
}

/// The menu as it stands. `keys`: what the page Controls shows below its options.
pub(super) fn message(s: &State, keys: &[(&'static str, String)]) -> Option<Vec<u8>> {
    let page = s.menu.page;
    let list = items(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let top = s.menu.top[page];
    let rows = list.get(top..list.len().min(top + VISIBLE))?;
    let mode = match s.menu.edit {
        _ if s.menu.ending => 3,
        _ if s.menu.asked.is_some() => 2,
        Some(_) => 1,
        None => 0,
    };
    let (help, status) = match *list.get(at)? {
        Item::Option(o) => {
            let def = s.opts[o].def;
            let status = ours_status(def.target);
            let status = match (status.is_empty(), mode) {
                (true, _) => file::when(def.when),
                (false, 1) => format!("Now: {status}"),
                (false, _) => status,
            };
            (def.about, status)
        }
        Item::Quit if mode == 3 => ("", String::new()),
        Item::Quit => (if mode == 2 { QUESTION[1] } else { QUIT_ABOUT }, String::new()),
    };
    let mut fields = vec![
        "HM3".to_owned(),
        PAGES.map(page_name).join(PART),
        page.to_string(),
        at.checked_sub(top)?.to_string(),
        mode.to_string(),
        rows.len().to_string(),
        help.to_owned(),
        s.menu.note.clone().unwrap_or(status),
        u8::from(s.menu.note.is_some()).to_string(),
        KEYS_TITLE.to_owned(),
        (s.menu.hand as u8).to_string(),
    ];
    for (i, item) in rows.iter().enumerate() {
        fields.extend(match *item {
            Item::Option(o) => setting(&s.opts[o], s.menu.edit.filter(|_| top + i == at)),
            Item::Quit => quit(s),
        });
    }
    fields.extend(keys.iter().flat_map(|(button, key)| [(*button).to_owned(), key.clone()]));
    if keys.len() > MOST_KEYS || fields.iter().any(|f| f.contains(SEP)) {
        return None;
    }
    let bytes = fields.join(SEP).into_bytes();
    (bytes.len() <= MOST_BYTES).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::super::super::SETTINGS;
    use super::super::{Hand, Menu, Page, on_page};
    use super::*;

    /// Where the rows begin.
    const FIRST: usize = 11;

    fn fresh() -> State {
        let opts = SETTINGS.iter().map(|def| Opt { def, wanted: None }).collect();
        State { path: Default::default(), file: file::File::parse(""), opts, menu: Menu::default(), drawn: true }
    }

    fn fields(s: &State, keys: &[(&'static str, String)]) -> Vec<String> {
        String::from_utf8(message(s, keys).unwrap()).unwrap().split(SEP).map(str::to_owned).collect()
    }

    /// With `WINMAC_MENU_WORDS` a message goes there, one file each, for tools/macos/tests/hybrid-menu.sh to draw.
    fn keep(name: &str, s: &State, keys: &[(&'static str, String)]) {
        if let Some(folder) = std::env::var_os("WINMAC_MENU_WORDS") {
            std::fs::write(std::path::Path::new(&folder).join(name), message(s, keys).unwrap()).unwrap();
        }
    }

    /// Every page has all of its options and nothing else, with the names of the classic panel, wherever the cursor is.
    #[test]
    fn every_page_says_what_the_classic_panel_says() {
        // The keyboard of place 1 has none of the letters where they are meant: its names for the keys are the longest.
        for (page, classic, place) in (0..PAGES.len()).flat_map(|p| [(p, false, 0), (p, true, 0), (p, false, 1), (p, true, 1)]) {
            let mut s = fresh();
            s.menu.page = page;
            let keys = if PAGES[page] == Page::Controls { crate::modules::gameinput::keys_of_buttons(classic, true, false, |_| place) } else { Vec::new() };
            for at in 0..items(&s, page).len() {
                s.menu.cursor[page] = at;
                let f = fields(&s, &keys);
                assert_eq!((f[0].as_str(), f[1].as_str()), ("HM3", "Picture\x1eControls\x1eGame"));
                assert_eq!((&f[2], &f[3], f[4].as_str()), (&page.to_string(), &at.to_string(), "0"));
                let names: Vec<_> = f[FIRST..].chunks(4).take(f[5].parse().unwrap()).map(|r| r[1].clone()).collect();
                let mut all: Vec<_> = on_page(&s, page).iter().map(|&o| s.opts[o].def.label.to_owned()).collect();
                all.extend((PAGES[page] == Page::Game).then(|| "Quit game".to_owned()));
                assert_eq!(names, all);
                assert_eq!(f.len(), FIRST + 4 * names.len() + 2 * keys.len());
                assert!(!f[6].is_empty());
                let seen: String = super::super::panel(&s).rows.iter().flat_map(|r| &r.spans).map(|s| s.text.clone() + "\n").collect();
                assert!(names.iter().all(|n| seen.contains(n.as_str())), "{names:?}");
                keep(&format!("{page}-{at}-{}-{place}", if classic { "classic" } else { "default" }), &s, &keys);
            }
        }
    }

    /// While a value is being chosen the row shows it, and nothing is set by that.
    #[test]
    fn choosing_is_only_a_look_ahead() {
        for page in 0..PAGES.len() {
            let mut s = fresh();
            s.menu.page = page;
            let keys = if PAGES[page] == Page::Controls { crate::modules::gameinput::keys_of_buttons(false, true, false, |_| 0) } else { Vec::new() };
            for (at, o) in on_page(&s, page).into_iter().enumerate() {
                s.menu.cursor[page] = at;
                for edit in 0..=s.opts[o].def.choices.len() {
                    s.menu.edit = Some(edit);
                    let f = fields(&s, &keys);
                    let want = edit.checked_sub(1).map_or("Default".to_owned(), |i| shown(s.opts[o].def.choices[i].text));
                    assert_eq!((f[4].as_str(), &f[FIRST + 4 * at + 2]), ("1", &want));
                    assert_eq!(s.opts[o].wanted, None);
                    keep(&format!("edit-{page}-{at}-{edit}"), &s, &keys);
                }
            }
        }
        let generated = SETTINGS.iter().find(|d| d.target == Target::FrameGeneration).unwrap();
        assert_eq!(generated.choices.iter().map(|c| shown(c.text)).collect::<Vec<_>>(), ["Off", "MetalFX", "Redstone"]);
        assert_eq!(["1.25x", "temporal"].map(shown), ["1.25\u{d7}", "Temporal"]);
    }

    /// Off and on are a switch, anything else is not, whatever its first choice is called.
    #[test]
    fn only_what_is_on_or_off_is_a_switch() {
        for def in SETTINGS {
            let switch = def.choices.iter().map(|c| c.text).eq(["off", "on"]);
            for (i, choice) in def.choices.iter().enumerate() {
                let style = &setting(&Opt { def, wanted: Some(i) }, None)[3];
                assert_eq!(style, if switch { choice.text } else { "choice" }, "{}", def.key);
            }
        }
    }

    /// The window has more steps than the menu, so at default the row has the number itself.
    #[test]
    fn the_vignette_row_says_how_much_there_is() {
        let def = SETTINGS.iter().find(|d| d.target == Target::Vignette).unwrap();
        let [key, label, now, style] = setting(&Opt { def, wanted: None }, None);
        assert_eq!((key.as_str(), label.as_str(), style.as_str()), ("vignette", "Vignette", "choice"));
        assert!(now.strip_suffix('%').is_some_and(|n| n.parse::<u32>().is_ok_and(|n| n <= 100)), "{now}");
    }

    /// The way out, its question with Cancel first, and the moment in which the game closes.
    #[test]
    fn quitting_shows_the_question_and_its_answers() {
        let mut s = fresh();
        let page = PAGES.iter().position(|p| *p == Page::Game).unwrap();
        s.menu.page = page;
        let at = items(&s, page).len() - 1;
        s.menu.cursor[page] = at;
        let row = |s: &State| fields(s, &[])[FIRST + 4 * at..].to_vec();
        assert_eq!(row(&s), ["quit", "Quit game", "", "action"]);
        for (answer, style) in [(0, "ask0"), (1, "ask1")] {
            s.menu.asked = Some(answer);
            assert_eq!(row(&s), ["quit", "Quit the game?", "Cancel\x1eQuit game", style]);
            let f = fields(&s, &[]);
            assert_eq!((f[4].as_str(), f[6].as_str()), ("2", QUESTION[1]));
            keep(&format!("ask-{answer}"), &s, &[]);
        }
        for hand in [Hand::Keys, Hand::PlayStation, Hand::Xbox, Hand::Nintendo] {
            (s.menu.hand, s.menu.asked) = (hand, None);
            keep(&format!("hand-{hand:?}"), &s, &[]);
            s.menu.asked = Some(0);
            keep(&format!("hand-ask-{hand:?}"), &s, &[]);
        }
        s.menu.hand = Hand::Any;
        (s.menu.asked, s.menu.ending) = (None, true);
        assert_eq!(row(&s), ["quit", "Closing the game.", "", "none"]);
        assert_eq!(fields(&s, &[])[4], "3");
        keep("end", &s, &[]);
    }

    /// What does not go into the message leaves the classic panel.
    #[test]
    fn a_separator_in_a_text_or_too_many_keys_give_no_message() {
        let mut s = fresh();
        assert!(message(&s, &vec![("A", "Shift".to_owned()); MOST_KEYS]).is_some());
        assert!(message(&s, &vec![("A", "Shift".to_owned()); MOST_KEYS + 1]).is_none());
        assert!(message(&s, &[("A", format!("a{SEP}b"))]).is_none());
        s.menu.note = Some("x".repeat(MOST_BYTES));
        assert!(message(&s, &[]).is_none());
    }
}
