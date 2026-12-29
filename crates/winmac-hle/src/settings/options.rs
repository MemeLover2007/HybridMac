//! The layer's own options the settings file and the menu over the game
//! offer (`crate::settings`): the native Metal backend's picture options
//! and mouse and keyboard. Each left at default is as its environment variable
//! says, which the launcher sets (`WINMAC_FIDELITYFX_METALFX`,
//! `WINMAC_METALFX_FG`, `WINMAC_REDSTONE_FG`,
//! `WINMAC_METAL_PRESENT_FILTER`, `WINMAC_METAL_FPS_OVERLAY`,
//! `WINMAC_MOUSE_SENS`, `WINMAC_MOUSE_UPDOWN`, `WINMAC_MOUSE_AIM`, `WINMAC_FIRST_PERSON`). None of them is a setting of the title's.
//!
//! Frame generation is off in this fork until someone turns it on: here,
//! or in the starter, whose choice holds at every start.

use winmac_gpu::screen_effects::Effect;

/// What an option sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Which scaler answers the title's FidelityFX upscaler on the native
    /// Metal backend (`crate::modules::fidelityfx`): 0 MetalFX temporal,
    /// 1 MetalFX spatial, 2 bilinear.
    Upscaler,
    /// A picture made between every two of the title's, at the present
    /// (`winmac_gpu::live`): 0 off, 1 by Apple's MetalFX, 2 by AMD's
    /// Redstone.
    FrameGeneration,
    /// How the title's output is scaled to the window (`winmac_gpu::live`):
    /// 0 nearest, 1 linear, 2 MetalFX spatial.
    PresentFilter,
    /// The frame-rate counter in the window's corner (`winmac_gpu::live`):
    /// 0 off, 1 on.
    FrameCounter,
    /// The title's own first-person view (`crate::first_person`): 0 off, 1 on.
    FirstPerson,
    /// HDR's dark tones and colours (`winmac_gpu::live`): 0 as the title
    /// means them, 1 as the picture without HDR looks.
    HdrLook,
    /// Anti-lag (`winmac_gpu::live`): 0 off, 1 on.
    AntiLag,
    /// One of the title's effects that make the distance soft
    /// (`winmac_gpu::screen_effects`): 0 left out, 1 there.
    Effect(Effect),
    /// How much of the title's darker corners there is (`winmac_gpu::vignette`): a share, 0 none, 1 as the title does it.
    Vignette,
    /// One of the mouse and keyboard controls (`crate::modules::gameinput`, its
    /// `controls`; the Controls page).
    Control(Control),
}

/// The controls the Controls page sets (`crate::modules::gameinput`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// The mouse look's speed (`WINMAC_MOUSE_SENS`).
    MouseSpeed,
    /// How much of it counts up and down (`WINMAC_MOUSE_UPDOWN`).
    MouseUpDown,
    /// How much of it counts while the player aims on foot (`WINMAC_MOUSE_AIM`).
    MouseAim,
    /// The title's control scheme the PC keyboard layout is for: none "Default", 1 "Classic".
    Scheme,
}

/// When a changed value takes effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// While the title runs.
    Now,
}

/// The page of the menu and the section of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// The native Metal backend's picture options.
    Picture,
    /// Mouse and keyboard.
    Controls,
    /// The game itself, and the way out.
    Game,
}

/// One value offered: its text in the file and the menu, and the number
/// stored (as its [`Target`] says).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choice {
    pub text: &'static str,
    pub value: f64,
}

/// One option of the file and the menu.
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    /// The file's key.
    pub key: &'static str,
    pub page: Page,
    pub label: &'static str,
    /// What it does, in one line.
    pub about: &'static str,
    pub target: Target,
    pub choices: &'static [Choice],
    pub when: When,
}

const fn c(text: &'static str, value: f64) -> Choice {
    Choice { text, value }
}

const SWITCH: &[Choice] = &[c("off", 0.0), c("on", 1.0)];
const SHARES: &[Choice] = &[c("0%", 0.0), c("10%", 0.1), c("20%", 0.2), c("30%", 0.3), c("40%", 0.4), c("50%", 0.5), c("60%", 0.6), c("70%", 0.7), c("80%", 0.8), c("90%", 0.9), c("100%", 1.0)];
const MADE_BY: &[Choice] = &[c("off", 0.0), c("metalfx", 1.0), c("redstone", 2.0)];

/// Every option, in the file's and the menu's order.
pub const SETTINGS: &[Setting] = &[
    Setting {
        key: "upscaler",
        page: Page::Picture,
        label: "Upscaler (MetalFX)",
        about: "What stands in for the title's FidelityFX upscaler: MetalFX temporal (sharpest), MetalFX spatial, or bilinear.",
        target: Target::Upscaler,
        choices: &[c("temporal", 0.0), c("spatial", 1.0), c("bilinear", 2.0)],
        when: When::Now,
    },
    Setting {
        key: "frame_generation",
        page: Page::Picture,
        label: "Frame generation",
        about: "A picture made between every two real ones: smoother, not faster. Costs graphics time and a little input delay; fast pans can show streaks.",
        target: Target::FrameGeneration,
        choices: MADE_BY,
        when: When::Now,
    },
    Setting {
        key: "anti_lag",
        page: Page::Picture,
        label: "Anti-lag",
        about: "The game reads the controller or the keys as late as it can without the graphics chip having to wait: what you press is on the screen sooner.",
        target: Target::AntiLag,
        choices: SWITCH,
        when: When::Now,
    },
    Setting {
        key: "present_filter",
        page: Page::Picture,
        label: "Window scaling",
        about: "How a picture smaller than the window is scaled to it: nearest texel, linear, or MetalFX spatial. A larger picture is averaged down, except with frame generation.",
        target: Target::PresentFilter,
        choices: &[c("nearest", 0.0), c("linear", 1.0), c("metalfx", 2.0)],
        when: When::Now,
    },
    Setting {
        key: "frame_counter",
        page: Page::Picture,
        label: "Frame-rate counter",
        about: "The counter in the window's top left corner, all of it: the frame rate and frame time (with frame generation also the total, the made pictures counted in), the Mac's CPU and the program's memory, and while shaders are being made, how many are left and done.",
        target: Target::FrameCounter,
        choices: SWITCH,
        when: When::Now,
    },
    Setting {
        key: "hdr_look",
        page: Page::Picture,
        label: "HDR: dark tones, colours",
        about: "With HDR on: like the picture without HDR, only with brighter lights, or as the game sends them, which is darker and paler.",
        target: Target::HdrLook,
        choices: &[c("as sent", 0.0), c("like SDR", 1.0)],
        when: When::Now,
    },
    Setting {
        key: "heat_haze",
        page: Page::Picture,
        label: "Heat haze",
        about: "On a hot, sunny day the air over the road flickers, and what stands behind it looks soft and wavy. Off leaves that out.",
        target: Target::Effect(Effect::HeatHaze),
        choices: SWITCH,
        when: When::Now,
    },
    Setting {
        key: "distance_blur",
        page: Page::Picture,
        label: "Distance blur",
        about: "The more air and haze there is in between, the softer the game draws what is far away. Off makes far houses clearer. The haze itself stays.",
        target: Target::Effect(Effect::DistanceBlur),
        choices: SWITCH,
        when: When::Now,
    },
    Setting {
        key: "depth_of_field",
        page: Page::Picture,
        label: "Depth of field",
        about: "What the camera is not focused on is blurred. Off leaves that out, in cutscenes too.",
        target: Target::Effect(Effect::DepthOfField),
        choices: SWITCH,
        when: When::Now,
    },
    Setting {
        key: "vignette",
        page: Page::Picture,
        label: "Vignette",
        about: "How dark the game makes the corners of the picture. 100% is as the game does it, 0% leaves it out.",
        target: Target::Vignette,
        choices: SHARES,
        when: When::Now,
    },
    Setting {
        key: "mouse_speed",
        page: Page::Controls,
        label: "Mouse look speed",
        about: "How fast the camera turns with the mouse or the trackpad. Default 1x (WINMAC_MOUSE_SENS).",
        target: Target::Control(Control::MouseSpeed),
        choices: &[c("0.5x", 0.5), c("0.75x", 0.75), c("1x", 1.0), c("1.25x", 1.25), c("1.5x", 1.5), c("2x", 2.0), c("3x", 3.0)],
        when: When::Now,
    },
    Setting {
        key: "mouse_updown",
        page: Page::Controls,
        label: "Up and down",
        about: "How fast the camera turns up and down with the mouse, next to how fast it turns to the side. Default 1x, the same (WINMAC_MOUSE_UPDOWN).",
        target: Target::Control(Control::MouseUpDown),
        choices: &[c("0.5x", 0.5), c("0.75x", 0.75), c("1x", 1.0), c("1.25x", 1.25), c("1.5x", 1.5), c("2x", 2.0)],
        when: When::Now,
    },
    Setting {
        key: "mouse_aim",
        page: Page::Controls,
        label: "While aiming",
        about: "How fast the camera turns with the mouse while you aim on foot, next to the rest of the time. Default 1x, the same (WINMAC_MOUSE_AIM).",
        target: Target::Control(Control::MouseAim),
        choices: &[c("0.25x", 0.25), c("0.5x", 0.5), c("0.75x", 0.75), c("1x", 1.0), c("1.25x", 1.25), c("1.5x", 1.5)],
        when: When::Now,
    },
    Setting {
        key: "control_scheme",
        page: Page::Controls,
        label: "Control scheme in the game",
        about: "Match it to the game's own: Pause, Settings, Control Scheme. If Shift does not run, it does not match. Keys drawn in the game's own hints follow.",
        target: Target::Control(Control::Scheme),
        choices: &[c("classic", 1.0)],
        when: When::Now,
    },
    Setting {
        key: "first_person",
        page: Page::Game,
        label: "First person",
        about: "The game's own first-person view. F7 switches it too, and on a controller both shoulder buttons with the D-pad down.",
        target: Target::FirstPerson,
        choices: SWITCH,
        when: When::Now,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// One line with its three choices, and the text says what it costs
    /// and promises no higher frame rate.
    #[test]
    fn frame_generation_says_what_it_does_and_costs() {
        let mut lines = SETTINGS.iter().filter(|s| s.key.starts_with("frame_generation"));
        let fg = lines.next().unwrap();
        assert!(lines.next().is_none(), "nothing else is asked about it");
        assert_eq!((fg.key, fg.target, fg.page), ("frame_generation", Target::FrameGeneration, Page::Picture));
        assert_eq!(fg.choices.iter().map(|c| c.text).collect::<Vec<_>>(), ["off", "metalfx", "redstone"]);
        for (i, c) in fg.choices.iter().enumerate() {
            assert_eq!(c.value, i as f64, "{}: the bridge's own number", c.text);
        }
        for word in ["not faster", "graphics time", "input delay", "streaks"] {
            assert!(fg.about.contains(word), "{word}");
        }
        for s in SETTINGS {
            let text = s.about.to_ascii_lowercase();
            assert!(!text.contains("twice") && !text.contains("double"), "{}", s.key);
        }
    }

    /// What makes the distance soft: three switches of their own, each with the number the layer takes, and what the player sees.
    #[test]
    fn each_effect_of_the_distance_has_its_own_switch() {
        let lines: Vec<_> = SETTINGS.iter().filter_map(|s| if let Target::Effect(e) = s.target { Some((s.key, e, s)) } else { None }).collect();
        assert_eq!(
            lines.iter().map(|l| (l.0, l.1)).collect::<Vec<_>>(),
            [("heat_haze", Effect::HeatHaze), ("distance_blur", Effect::DistanceBlur), ("depth_of_field", Effect::DepthOfField)]
        );
        for (key, _, s) in lines {
            assert_eq!(s.choices.iter().map(|c| (c.text, c.value)).collect::<Vec<_>>(), [("off", 0.0), ("on", 1.0)], "{key}");
            assert!(s.about.contains("Off") && s.page == Page::Picture, "{key}");
        }
    }

    /// The darker corners: from none to all in even steps, and what each step is called is what it does.
    #[test]
    fn the_vignette_goes_from_none_to_all() {
        let s = SETTINGS.iter().find(|s| s.target == Target::Vignette).unwrap();
        assert_eq!((s.key, s.page, s.choices.len()), ("vignette", Page::Picture, 11));
        for (i, c) in s.choices.iter().enumerate() {
            assert_eq!(c.text, format!("{}%", i * 10));
            assert!((c.value - i as f64 / 10.0).abs() < 1e-9, "{}", c.text);
        }
        assert!(s.about.contains("0% leaves it out") && s.about.contains("100% is as the game does it"));
    }
}
