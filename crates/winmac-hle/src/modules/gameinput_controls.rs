//! macOS port: the mouse controls as they stand now: the settings menu's Controls page (`crate::settings`,
//! `crate::settings::options::Control`) over the launcher's environment variables. A control left at "default" on
//! the page is as its variable has it. Read by the input poll every 8 ms.
//!
//! - `WINMAC_MOUSE_SENS` (1): the mouse look's speed.
//! - `WINMAC_MOUSE_UPDOWN` (1), `WINMAC_MOUSE_AIM` (1): shares of it, up and down and while the player aims on foot.
//! - No variable: which of the title's control schemes the PC layout is for.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::settings::options::Control;

/// No value from the page: the environment's.
const UNSET: u32 = u32::MAX;
static PAGE: [AtomicU32; 4] = [const { AtomicU32::new(UNSET) }; 4];

fn slot(control: Control) -> &'static AtomicU32 {
    &PAGE[control as usize]
}

/// The page's value for `control` (`None`: "default", the environment's).
pub(crate) fn set(control: Control, value: Option<f64>) {
    let bits = value.map_or(UNSET, |v| (v as f32).to_bits());
    if slot(control).swap(bits, Ordering::Relaxed) != bits {
        tracing::info!(?control, ?value, "controls: set (settings menu)");
        if matches!(control, Control::Scheme) {
            super::bindings::renamed();
        }
    }
}

fn page(control: Control) -> Option<f32> {
    let bits = slot(control).load(Ordering::Relaxed);
    (bits != UNSET).then(|| f32::from_bits(bits))
}

/// The mouse look's speed, the page's over `env` (the environment's, `WINMAC_MOUSE_SENS`).
pub(crate) fn mouse_speed(env: f64) -> f64 {
    page(Control::MouseSpeed).map_or(env, |v| f64::from(v).clamp(0.1, 8.0))
}

/// How much of that speed counts up and down, the page's over `env` (`WINMAC_MOUSE_UPDOWN`).
#[cfg(any(windows, test))]
pub(super) fn mouse_updown(env: f64) -> f64 {
    page(Control::MouseUpDown).map_or(env, |v| f64::from(v).clamp(0.5, 2.0))
}

/// And how much of it while the player aims on foot (`WINMAC_MOUSE_AIM`).
#[cfg(any(windows, test))]
pub(super) fn mouse_aim(env: f64) -> f64 {
    page(Control::MouseAim).map_or(env, |v| f64::from(v).clamp(0.25, 1.5))
}

/// Whether the PC layout goes by the title's scheme "Classic" rather than "Default".
pub(crate) fn classic_scheme() -> bool {
    page(Control::Scheme) == Some(1.0)
}

/// A line for the menu: how the control stands now.
pub(crate) fn status(control: Control) -> String {
    match control {
        Control::Scheme => String::new(),
        _ if !super::mouse_plays() => "The mouse is off. HybridMac's window turns it on: Controls, Play with.".to_owned(),
        Control::MouseUpDown | Control::MouseAim if !super::look::on() => {
            "This does nothing with WINMAC_MOUSE_CURVE=0 or a WINMAC_MOUSE_DEADZONE.".to_owned()
        }
        Control::MouseSpeed | Control::MouseUpDown | Control::MouseAim => String::new(),
    }
}
