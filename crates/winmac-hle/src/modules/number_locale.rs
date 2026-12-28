//! The title's `strtod`, `strtof`, `atof` and `sscanf` with a locale of their own: Wine's can lose the thread's under them.
//!
//! Wine's fetch the thread's locale, skip the blanks before the number and take the decimal point from what they fetched.
//! Looking for a blank fetches the locale once more. If another thread has called `setlocale` in between, that second time
//! frees what the first one gave, and the title ends: c0000005, a read of address 0 in ucrtbase (`strtod_helper`). A player
//! met it nine seconds after the start. Nobody has to ask for another language: Wine's C++ runtime calls `setlocale` twice
//! for every facet a stream is given for the first time, and "C" after "C" is a new locale, too.
//!
//! Three threads that read numbers beside one that calls `setlocale` ended within a second, with the Wine of either version
//! (the source of Wine 12.0-rc3 is the same there). Of 33 functions of the C runtime that ask for the locale only these four
//! did; the other 29 stood the same load.
//!
//! Given a locale, they leave the thread's alone. Ours hand them "C", made once and never freed. Every thread has that one
//! as long as nobody asks for another language, so the title reads the same numbers. `WINMAC_NUMBER_LOCALE=0` gives the
//! title Wine's own again.
//!
//! Their relatives for 16-bit text (`wcstod`, `swscanf`) stay Wine's: those look a blank up in a table that never changes.
//! Wine's C++ runtime calls `strtod` itself for a `>>` into a `float` or a `double`, and that call does not come past here.
//! The title imports `>>` for whole numbers only.

use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

use crate::{HleModule, hle_export};

/// On unless it says 0.
const SWITCH: &str = "WINMAC_NUMBER_LOCALE";

/// `_locale_t`.
type Locale = *mut c_void;

/// Wine's functions that take a locale, and the one they get from us.
struct Host {
    strtod: unsafe extern "C" fn(*const c_char, *mut *mut c_char, Locale) -> f64,
    strtof: unsafe extern "C" fn(*const c_char, *mut *mut c_char, Locale) -> f32,
    atof: unsafe extern "C" fn(*const c_char, Locale) -> f64,
    sscanf: unsafe extern "C" fn(u64, *const c_char, usize, *const c_char, Locale, *mut c_void) -> i32,
    c: Locale,
}

// SAFETY: functions of the C runtime for any thread, and a locale nobody changes or frees.
unsafe impl Send for Host {}
// SAFETY: as above.
unsafe impl Sync for Host {}

fn host() -> Option<&'static Host> {
    static HOST: OnceLock<Option<Host>> = OnceLock::new();
    let look = || {
        // SAFETY: NUL-terminated names; the types are those the C runtime documents for these functions.
        unsafe {
            let module = GetModuleHandleA(c"ucrtbase.dll".as_ptr().cast());
            if module.is_null() {
                return None;
            }
            let find = |name: &CStr| GetProcAddress(module, name.as_ptr().cast());
            let create: unsafe extern "C" fn(i32, *const c_char) -> Locale = std::mem::transmute(find(c"_create_locale")?);
            let host = Host {
                strtod: std::mem::transmute(find(c"_strtod_l")?),
                strtof: std::mem::transmute(find(c"_strtof_l")?),
                atof: std::mem::transmute(find(c"_atof_l")?),
                sscanf: std::mem::transmute(find(c"__stdio_common_vsscanf")?),
                c: create(0, c"C".as_ptr()), // 0: LC_ALL
            };
            (!host.c.is_null()).then_some(host)
        }
    };
    HOST.get_or_init(look).as_ref()
}

/// # Safety
/// As the C runtime's. So for all four.
unsafe extern "C" fn strtod(text: *const c_char, end: *mut *mut c_char) -> f64 {
    // SAFETY: passed on as it came.
    host().map_or(0.0, |h| unsafe { (h.strtod)(text, end, h.c) })
}

unsafe extern "C" fn strtof(text: *const c_char, end: *mut *mut c_char) -> f32 {
    // SAFETY: passed on as it came.
    host().map_or(0.0, |h| unsafe { (h.strtof)(text, end, h.c) })
}

unsafe extern "C" fn atof(text: *const c_char) -> f64 {
    // SAFETY: passed on as it came.
    host().map_or(0.0, |h| unsafe { (h.atof)(text, h.c) })
}

/// `sscanf` and its relatives all end here. A locale of the title's own stays.
unsafe extern "C" fn __stdio_common_vsscanf(options: u64, text: *const c_char, len: usize, format: *const c_char, locale: Locale, values: *mut c_void) -> i32 {
    // SAFETY: passed on as it came.
    host().map_or(-1, |h| unsafe { (h.sscanf)(options, text, len, format, if locale.is_null() { h.c } else { locale }, values) })
}

/// Nothing if the switch says so, or if the C runtime has no functions that take a locale: then the title gets the host's.
pub(crate) fn module() -> Option<HleModule> {
    if std::env::var_os(SWITCH).is_some_and(|v| v == "0") {
        tracing::info!("{SWITCH}=0: the title's strtod, strtof, atof and sscanf are the C runtime's own");
        return None;
    }
    if host().is_none() {
        tracing::warn!("{SWITCH}: the C runtime has no functions that take a locale; the title gets its strtod, strtof, atof and sscanf");
        return None;
    }
    Some(HleModule {
        name: "number_locale",
        dlls: &["api-ms-win-crt-convert-*", "api-ms-win-crt-stdio-*", "ucrtbase.dll"],
        exports: vec![hle_export!(strtod), hle_export!(strtof), hle_export!(atof), hle_export!(__stdio_common_vsscanf)],
    })
}
