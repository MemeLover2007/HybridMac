//! The layer's settings: the settings file beside the saves and the menu
//! over the game that changes it (F10, [`input`]). Every option is the
//! layer's own ([`options`]): the native Metal backend's picture options
//! and the mouse. None is a setting of the title's, which keeps its own.
//! A change takes effect at once and is written to the file at once.

mod file;
mod menu;
pub mod options;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use options::{SETTINGS, Setting, Target};

pub use menu::{BACK, CONFIRM, DOWN, Hand, LEFT, NEXT_PAGE, PREV_PAGE, RIGHT, TOGGLE, UP, input};

/// An option's value: one of its choices, or `None`, its default (what its
/// environment variable says).
type Pick = Option<usize>;

/// A switch the starter or the caller of the launcher gave by name holds
/// for this start over an old line in the file (WinMac e81d90f).
fn launch_pick(target: Target, saved: Pick, explicit: impl Fn(&str) -> bool) -> Pick {
    match target {
        Target::FrameGeneration if explicit("WINMAC_METALFX_FG_EXPLICIT") => None,
        Target::FirstPerson if explicit("WINMAC_FIRST_PERSON_EXPLICIT") => None,
        Target::AntiLag if explicit("WINMAC_ANTI_LAG_EXPLICIT") => None,
        _ => saved,
    }
}

#[test]
fn explicit_frame_options_override_only_their_own_saved_choice() {
    use Target::{FrameCounter, FrameGeneration};
    for saved in [None, Some(0), Some(1)] {
        assert_eq!(launch_pick(FrameGeneration, saved, |key| key == "WINMAC_METALFX_FG_EXPLICIT"), None);
        assert_eq!(launch_pick(FrameGeneration, saved, |key| key == "WINMAC_METALFX_FG_CLEAN_EXPLICIT"), saved);
        assert_eq!(launch_pick(FrameCounter, saved, |_| true), saved);
        assert_eq!(launch_pick(Target::FirstPerson, saved, |key| key == "WINMAC_FIRST_PERSON_EXPLICIT"), None);
        assert_eq!(launch_pick(Target::FirstPerson, saved, |key| key == "WINMAC_METALFX_FG_EXPLICIT"), saved);
        assert_eq!(launch_pick(Target::AntiLag, saved, |key| key == "WINMAC_ANTI_LAG_EXPLICIT"), None);
        assert_eq!(launch_pick(FrameGeneration, saved, |_| false), saved);
    }
}

/// Files of older versions: frame generation was a switch, and it had an option that is gone. Its line stays.
#[test]
fn an_older_file_still_holds() {
    let fg = SETTINGS.iter().find(|s| s.key == "frame_generation").unwrap();
    for (old, now) in [("on", "metalfx"), ("On", "metalfx"), ("redstone", "redstone"), ("off", "off")] {
        assert_eq!(parse(fg, old).flatten().map(|i| fg.choices[i].text), Some(now), "{old}");
    }
    assert_eq!((parse(fg, "default"), parse(fg, "both")), (Some(None), None));
    let gone = "frame_generation_cleanup = off\n";
    let mut file = file::File::parse(&format!("[picture]\nframe_generation = on\n{gone}"));
    assert_eq!(file.strays().count(), 0);
    assert_eq!(file.entries().filter(|e| SETTINGS.iter().any(|s| s.key == e.key)).count(), 1);
    file.set(fg.key, "metalfx", fg.page);
    assert_eq!(file.text(), format!("[picture]\nframe_generation = metalfx\n{gone}"));
}

struct Opt {
    def: &'static Setting,
    /// The choice for this run. `None` is the launcher's.
    wanted: Pick,
}

impl Opt {
    /// The number this run gives the layer, if any.
    fn written(&self) -> Option<f64> {
        self.wanted.map(|i| self.def.choices[i].value)
    }

    fn text(&self, pick: Pick) -> String {
        match pick {
            Some(i) => self.def.choices[i].text.to_owned(),
            None => "default (launcher's)".to_owned(),
        }
    }
}

struct State {
    path: PathBuf,
    file: file::File,
    opts: Vec<Opt>,
    menu: menu::Menu,
    /// Whether a panel shown is drawn in this run ([`load`]).
    drawn: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The choice of `s` whose text is `value` (any case) or whose number it
/// is; `Some(None)` for `default`, `None` if it is neither.
fn parse(s: &Setting, value: &str) -> Option<Pick> {
    if value.eq_ignore_ascii_case("default") {
        return Some(None);
    }
    // Files written before there was a second kind of frame generation.
    let value = if s.key == "frame_generation" && value.eq_ignore_ascii_case("on") { "metalfx" } else { value };
    if let Some(i) = s.choices.iter().position(|c| c.text.eq_ignore_ascii_case(value)) {
        return Some(Some(i));
    }
    let n = value.parse::<f64>().ok()?;
    s.choices.iter().position(|c| (c.value - n).abs() < 1e-4).map(Some)
}

/// The scaler the settings ask of the FidelityFX stand-in (0 MetalFX
/// temporal, 1 MetalFX spatial, 2 bilinear), or [`AS_ENVIRONMENT`]: read
/// at each of the title's upscales (`crate::modules::fidelityfx`).
static UPSCALER: AtomicU32 = AtomicU32::new(AS_ENVIRONMENT);
const AS_ENVIRONMENT: u32 = u32::MAX;

/// The scaler the settings ask for, if they ask for one: `None` leaves
/// what `WINMAC_FIDELITYFX_METALFX` says.
pub fn upscaler_asked() -> Option<u32> {
    match UPSCALER.load(Ordering::Relaxed) {
        AS_ENVIRONMENT => None,
        v => Some(v),
    }
}

/// How the FidelityFX stand-in stands, for the menu.
fn upscaler_status() -> String {
    #[cfg(windows)]
    {
        crate::modules::fidelityfx::metalfx_status()
    }
    #[cfg(not(windows))]
    {
        String::new()
    }
}

/// Gives the layer an option's value (`None`: its default, what the
/// option's environment variable says).
fn ours(target: Target, value: Option<f64>) {
    use winmac_gpu::live::{self, Live};
    let number = value.map(|v| v as u32);
    match target {
        Target::Upscaler => UPSCALER.store(number.unwrap_or(AS_ENVIRONMENT), Ordering::Relaxed),
        Target::FrameGeneration => live::ask(Live::FrameGeneration, number),
        Target::PresentFilter => live::ask(Live::PresentFilter, number),
        Target::FrameCounter => live::ask(Live::FrameCounter, number),
        Target::FirstPerson => crate::first_person::set(number.map_or_else(|| std::env::var("WINMAC_FIRST_PERSON").as_deref() == Ok("1"), |n| n != 0)),
        Target::HdrLook => live::ask(Live::HdrLook, number),
        Target::AntiLag => live::ask(Live::AntiLag, number),
        Target::Effect(effect) => winmac_gpu::screen_effects::ask(effect, number.map(|n| n != 0)),
        Target::Vignette => winmac_gpu::vignette::ask(value),
        Target::Control(control) => crate::modules::gameinput::controls::set(control, value),
    }
}

/// `known`: this version of the title has a program that is known. `ended`: an error of the graphics chip ended it. `none_here`: the title
/// itself has none at the moment.
fn vignette_status(known: bool, ended: bool, none_here: bool, percent: u32) -> String {
    match percent {
        _ if !known => "Not here: this version of the game has other programs for it.".to_owned(),
        100 => "As the game does it.".to_owned(),
        _ if ended => "As the game does it until the next start: the graphics chip had an error.".to_owned(),
        _ if none_here => "The game has none here at the moment, so nothing changes.".to_owned(),
        0 => "None.".to_owned(),
        percent => format!("{percent}% of what the game does."),
    }
}

/// What the menu picks reaches the picture, `default` is the launcher's again, and the menu says how it stands.
#[test]
fn the_vignette_is_what_the_menu_picks() {
    let pick = |value| {
        ours(Target::Vignette, value);
        winmac_gpu::vignette::percent()
    };
    let launchers = pick(None);
    let s = SETTINGS.iter().find(|s| s.target == Target::Vignette).unwrap();
    assert_eq!(s.choices.iter().map(|c| pick(Some(c.value))).collect::<Vec<_>>(), (0..=10).map(|n| n * 10).collect::<Vec<_>>());
    assert_eq!((pick(Some(0.3)), pick(None)), (30, launchers));

    let status = [(true, false, 0), (true, false, 40), (true, false, 100), (true, true, 40), (true, true, 100), (false, false, 40)].map(|(k, e, p)| vignette_status(k, e, false, p));
    assert!([0, 40].iter().all(|&p| vignette_status(true, false, true, p).starts_with("The game has none here")));
    assert_eq!([vignette_status(true, false, true, 100), vignette_status(true, true, true, 40)], [status[2].clone(), status[3].clone()]);
    assert_eq!((&status[0][..], &status[1][..], &status[2][..]), ("None.", "40% of what the game does.", "As the game does it."));
    assert!(status[3].starts_with("As the game does it until the next start") && status[4] == status[2] && status[5].starts_with("Not here"));
}

/// How an option stands, where it can say: a line for the menu, empty
/// with nothing to say.
fn ours_status(target: Target) -> String {
    use winmac_gpu::live::{self, Live};
    match target {
        Target::Upscaler => upscaler_status(),
        Target::FrameGeneration => match live::state(Live::FrameGeneration) {
            Some((_, true)) if winmac_gpu::hdr::told() && !winmac_gpu::hdr::with_frame_generation() => "Off: HDR is on, and made pictures have 8 bits only.".to_owned(),
            Some((_, false)) => "Not on this Mac: needs macOS 26 and a graphics chip MetalFX offers it for.".to_owned(),
            Some((0, true)) if live::redstone_cannot() => "Off: Redstone cannot make this picture here, and MetalFX makes none on this Mac.".to_owned(),
            Some((0, true)) if live::refused(Live::FrameGeneration) => "Off: not here yet. HybridMac's window gets Redstone for you, on the page Picture.".to_owned(),
            Some((1.., true)) if winmac_gpu::hdr::told() && winmac_gpu::hdr::interface_in_picture() => {
                "Off: with HDR it needs the displays as a picture of their own.".to_owned()
            }
            Some((1, true)) if live::redstone_cannot() => "On, by MetalFX: Redstone cannot make this picture here. The log says why.".to_owned(),
            Some((1, true)) => "On, by MetalFX: needs the temporal upscaler, and shows while the world is drawn.".to_owned(),
            Some((2, true)) => "On, by Redstone, and shows while the world is drawn.".to_owned(),
            Some((_, true)) => "Off.".to_owned(),
            None => String::new(),
        },
        Target::PresentFilter => match live::state(Live::PresentFilter) {
            Some((0, _)) => "Nearest texel.".to_owned(),
            Some((1, _)) => "Linear.".to_owned(),
            Some((_, _)) => "MetalFX spatial, where the window is larger than the picture.".to_owned(),
            None => String::new(),
        },
        Target::Control(control) => crate::modules::gameinput::controls::status(control),
        Target::FirstPerson if !crate::first_person::available() => "Not here: it needs the title notes that HybridMac's Setup can get.".to_owned(),
        Target::FirstPerson => if crate::first_person::on() { "On." } else { "Off." }.to_owned(),
        Target::FrameCounter => String::new(),
        Target::Effect(effect) => match (winmac_gpu::screen_effects::known(effect), winmac_gpu::screen_effects::there(effect)) {
            (false, _) => "Not here: this version of the game has other programs for it.",
            (true, true) => "On.",
            (true, false) => "Off.",
        }
        .to_owned(),
        Target::Vignette => {
            use winmac_gpu::vignette::{ended, known, none_here, percent};
            vignette_status(known(), ended(), none_here(), percent())
        }
        Target::AntiLag => match live::state(Live::AntiLag) {
            Some((0, _)) => "Off.".to_owned(),
            Some((_, _)) => "On, while the world is drawn.".to_owned(),
            None => String::new(),
        },
        Target::HdrLook => match live::state(Live::HdrLook) {
            _ if !winmac_gpu::hdr::told() => "HDR is off.".to_owned(),
            Some((0, _)) => "As the game sends them.".to_owned(),
            Some((_, _)) => "Like the picture without HDR.".to_owned(),
            None => String::new(),
        },
    }
}

/// Writes the file's text, through a new file put in its place.
fn save(path: &Path, text: &str) -> std::io::Result<()> {
    let new = path.with_extension("ini.new");
    std::fs::write(&new, text)?;
    std::fs::rename(&new, path)
}

/// Reads the settings file at `path`, writing it with its defaults first
/// if there is none, and says in the log what it changes. Call before the
/// title runs. `drawn` says whether this run's backend draws the menu's
/// panel (the native Metal one does, `winmac_gpu::overlay`); where none is
/// drawn the menu's key does nothing, and the file alone sets the options.
pub fn load(path: PathBuf, drawn: bool) {
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text = file::default_text();
            match save(&path, &text) {
                Ok(()) => println!("settings       {} written with its defaults", path.display()),
                Err(e) => tracing::warn!("settings: {} not written ({e}), the defaults are used", path.display()),
            }
            text
        }
        Err(e) => {
            tracing::warn!("settings: {} not read ({e}), the defaults are used", path.display());
            String::new()
        }
    };
    let file = file::File::parse(&text);
    let mut opts: Vec<Opt> = SETTINGS.iter().map(|def| Opt { def, wanted: None }).collect();
    for line in file.strays() {
        tracing::warn!("settings: {} line {line}: not a `key = value` line, ignored", path.display());
    }
    for e in file.entries() {
        let Some(o) = opts.iter_mut().find(|o| o.def.key == e.key) else {
            // Keys of older versions (the title's own settings) are left in
            // the file and not used.
            tracing::info!("settings: {} line {}: `{}` is not an option of this version, ignored", path.display(), e.line, e.key);
            continue;
        };
        match parse(o.def, e.value) {
            Some(pick) => o.wanted = pick,
            None => tracing::warn!(
                "settings: {} line {}: `{}` is not a value of {} ({}), ignored",
                path.display(),
                e.line,
                e.value,
                e.key,
                file::values(o.def)
            ),
        }
    }
    // The launcher also sets defaults: only a switch it was given by name
    // holds over the file. The file and the menu stay as they are.
    for o in &mut opts {
        o.wanted = launch_pick(o.def.target, o.wanted, |key| std::env::var(key).as_deref() == Ok("1"));
        ours(o.def.target, o.written());
    }
    let set: Vec<String> = opts
        .iter()
        .filter(|o| o.wanted.is_some())
        .map(|o| format!("{}={}", o.def.key, o.text(o.wanted)))
        .collect();
    println!(
        "settings       {}: {}",
        path.display(),
        if set.is_empty() {
            "every option at default (the launcher's)".to_owned()
        } else {
            format!("{} of {} options set: {}", set.len(), opts.len(), set.join(", "))
        }
    );
    *state() = Some(State { path, file, opts, menu: menu::Menu::default(), drawn });
}
