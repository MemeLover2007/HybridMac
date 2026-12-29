//! The display and what the system shell does for a title: HDR mode, screen
//! timeout deferrals, launching URIs, screenshots.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::{c_char, c_void};

use winmac_gpu::photo::No;

use super::xgameruntime::{
    Guid, HRESULT, Interface, Methods, NOT_SUPPORTED, Object, add_ref, missing, put, text,
};

/// HDR mode; asked for with this interface id since 2020.
pub const HDR_PROVIDER: Guid = Guid::new(
    0x03f0_fe74,
    0xfdd9,
    0x4e5c,
    [0xb6, 0x30, 0xf9, 0x33, 0x9c, 0x47, 0xac, 0xc5],
);
pub const HDR_IID: Guid = Guid::new(
    0x35f0_7670,
    0x706e,
    0x4bfb,
    [0x94, 0x76, 0x09, 0x07, 0x98, 0xc5, 0xeb, 0xf3],
);
/// Launching URIs and screen timeout deferrals; the interface id is the
/// provider's.
pub const SHELL: Guid = Guid::new(
    0x1b33_9674,
    0x328d,
    0x4283,
    [0xa2, 0x00, 0x31, 0x71, 0xf1, 0x8d, 0x36, 0x39],
);
/// Screenshots and clips. Only the title's photo mode asks for it.
pub const CAPTURE_PROVIDER: Guid = Guid::new(
    0xa4f1_aee2,
    0x4bf1,
    0x4485,
    [0xb0, 0x08, 0xa7, 0xc2, 0x6d, 0x52, 0xac, 0x27],
);
/// As the title (2026) asks for it; it calls 0x28 (take a
/// screenshot) with the public API's arguments.
pub const CAPTURE_IID_2026: Guid = Guid::new(
    0x22e6_72d7,
    0xb4e3,
    0x406c,
    [0xbd, 0x50, 0x8f, 0x0d, 0x25, 0x23, 0x6f, 0x9e],
);

pub static HDR_OBJECT: Object = Object::new("hdr", &HDR_VTABLE);
pub static SHELL_OBJECT: Object = Object::new("shell", &SHELL_VTABLE);
pub static CAPTURE_OBJECT: Object = Object::new("capture", &CAPTURE_VTABLE);

pub const INTERFACES: &[Interface] = &[
    (HDR_PROVIDER, HDR_IID, &HDR_OBJECT),
    (SHELL, SHELL, &SHELL_OBJECT),
    (CAPTURE_PROVIDER, CAPTURE_IID_2026, &CAPTURE_OBJECT),
];

type This = *const Object;

/// `XDisplayTryEnableHdrMode`. 2: disabled, the title must render SDR. 1:
/// enabled, with what the display shows in nits (`XDisplayHdrModeInfo`: the
/// darkest, the brightest, the brightest over the whole of it). That needs
/// `WINMAC_HDR=1` and a screen with room for it (`winmac_gpu::hdr`).
extern "system" fn try_enable_hdr(_: This, preference: u32, info: *mut c_void) -> u32 {
    let Some(light) = winmac_gpu::hdr::enable() else {
        tracing::info!(preference, "HDR mode: disabled (SDR presentation)");
        return 2;
    };
    tracing::info!(preference, nits = ?light, "HDR mode: enabled");
    if !info.is_null() {
        // SAFETY: the title's `XDisplayHdrModeInfo`, three floats.
        unsafe { info.cast::<[f32; 3]>().write_unaligned(light) };
    }
    1
}

/// Nothing launches URIs for the title: no store, browser or console app
/// exists here, and the console's are online services.
extern "system" fn launch_uri(_: This, _user: *const c_void, uri: *const c_char) -> HRESULT {
    tracing::info!(uri = text(uri).unwrap_or_default(), "URI not launched");
    NOT_SUPPORTED
}

/// A deferral keeps the host display on, as on the console, through a
/// power request; the handle is that request.
#[cfg(windows)]
extern "system" fn acquire_deferral(_: This, out: *mut *mut c_void) -> HRESULT {
    use windows_sys::Win32::System::Power::{
        PowerCreateRequest, PowerRequestDisplayRequired, PowerSetRequest,
    };
    use windows_sys::Win32::System::Threading::{
        POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT,
    };
    if out.is_null() {
        return super::xasync::E_INVALIDARG;
    }
    let mut reason: Vec<u16> = "Title display deferral\0".encode_utf16().collect();
    let mut context = REASON_CONTEXT {
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        ..Default::default()
    };
    context.Reason.SimpleReasonString = reason.as_mut_ptr();
    // SAFETY: a valid context; the string is copied by the call.
    let request = unsafe { PowerCreateRequest(&context) };
    if request as isize == -1 {
        return last_error();
    }
    // SAFETY: the request we just created.
    if unsafe { PowerSetRequest(request, PowerRequestDisplayRequired) } == 0 {
        let hr = last_error();
        // SAFETY: as above; not handed out.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(request) };
        return hr;
    }
    put(out, request)
}

#[cfg(windows)]
extern "system" fn close_deferral(_: This, handle: *mut c_void) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Power::{PowerClearRequest, PowerRequestDisplayRequired};
    if !handle.is_null() {
        // SAFETY: a request from `acquire_deferral`.
        unsafe {
            PowerClearRequest(handle, PowerRequestDisplayRequired);
            CloseHandle(handle);
        }
    }
}

#[cfg(windows)]
fn last_error() -> HRESULT {
    // SAFETY: no preconditions.
    let code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
    (0x8007_0000 | (code & 0xffff)) as i32
}

/// `XAppCaptureTakeScreenshotResult` of the public documentation: the name a
/// title could open the screenshot by, and which kinds of it there are.
#[repr(C)]
struct Screenshot {
    local_id: [u8; 250],
    formats: u16,
}
const _: () = assert!(size_of::<Screenshot>() == 252);
/// `XAppCaptureScreenshotFormatFlag`: an ordinary picture (1), not one in HDR (2).
const SDR: u16 = 1;

/// `XAppCaptureTakeScreenshot`, the photo mode's button: the photo becomes a
/// PNG in Pictures/HybridMac (`winmac_gpu::photo`).
extern "system" fn take_screenshot(_: This, _user: *const c_void, result: *mut Screenshot) -> HRESULT {
    if result.is_null() {
        return super::xasync::E_INVALIDARG;
    }
    let photo = winmac_gpu::photo::take();
    let hr = answer(&photo, result);
    // Under this name every level of the starter's log has it.
    tracing::info!(target: "winmac_gpu::metal", ?photo, hr = format_args!("{:#010x}", hr as u32), "photo: what the title hears");
    hr
}

/// What the title hears about `photo`: its name, or the reason there is none in
/// the words of Windows.
fn answer(photo: &Result<String, No>, result: *mut Screenshot) -> HRESULT {
    let name = match photo {
        Ok(name) => name,
        Err(No::Here) => return NOT_SUPPORTED,
        Err(No::Allowed) => return 0x8007_0005_u32 as i32, // ERROR_ACCESS_DENIED
        Err(No::Room) => return 0x8007_0070_u32 as i32,    // ERROR_DISK_FULL
        Err(No::Picture | No::Broken) => return super::xasync::E_FAIL,
    };
    let mut said = Screenshot { local_id: [0; 250], formats: SDR };
    // The last byte stays 0.
    for (to, from) in said.local_id[..249].iter_mut().zip(name.bytes()) {
        *to = from;
    }
    put(result, said)
}

static HDR_VTABLE: Methods<5> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    missing::<3> as *const (),
    try_enable_hdr as *const (), // 0x20
]);

#[cfg(windows)]
static SHELL_VTABLE: Methods<6> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    launch_uri as *const (),       // 0x18
    acquire_deferral as *const (), // 0x20
    close_deferral as *const (),   // 0x28
]);
#[cfg(not(windows))]
static SHELL_VTABLE: Methods<4> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    launch_uri as *const (),
]);

/// Behind a screenshot a title may open it as a stream, read and close it, and
/// there are more functions of this area: recording on and off, the settings of
/// clips, clips of its own. Nobody has seen yet which slot is which, or that the
/// title calls one. So each says so in the log with its number, and there are
/// more of them than the public documentation has functions: behind the last
/// one a call would go anywhere.
static CAPTURE_VTABLE: Methods<32> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    missing::<3> as *const (),    // 0x18 diagnostic screenshot
    missing::<4> as *const (),    // 0x20 diagnostic clip
    take_screenshot as *const (), // 0x28
    missing::<6> as *const (),
    missing::<7> as *const (),
    missing::<8> as *const (),
    missing::<9> as *const (),
    missing::<10> as *const (),
    missing::<11> as *const (),
    missing::<12> as *const (),
    missing::<13> as *const (),
    missing::<14> as *const (),
    missing::<15> as *const (),
    missing::<16> as *const (),
    missing::<17> as *const (),
    missing::<18> as *const (),
    missing::<19> as *const (),
    missing::<20> as *const (),
    missing::<21> as *const (),
    missing::<22> as *const (),
    missing::<23> as *const (),
    missing::<24> as *const (),
    missing::<25> as *const (),
    missing::<26> as *const (),
    missing::<27> as *const (),
    missing::<28> as *const (),
    missing::<29> as *const (),
    missing::<30> as *const (),
    missing::<31> as *const (),
]);

#[cfg(test)]
mod photos {
    use super::*;
    use crate::modules::xasync::{E_INVALIDARG, E_NOTIMPL};
    use crate::modules::xgameruntime::{S_OK, method};

    fn empty() -> Screenshot {
        Screenshot { local_id: [7; 250], formats: 7 }
    }

    #[test]
    fn a_photo_is_told_by_the_name_of_its_file() {
        let mut said = empty();
        let name = "HybridMac 2026-12-29 at 04.50.12.png";
        assert_eq!(answer(&Ok(name.to_owned()), &mut said), S_OK);
        assert_eq!(&said.local_id[..name.len()], name.as_bytes());
        assert!(said.local_id[name.len()..].iter().all(|&b| b == 0));
        assert_eq!(said.formats, SDR);
        // Where the public documentation has them.
        assert_eq!((std::mem::offset_of!(Screenshot, local_id), std::mem::offset_of!(Screenshot, formats)), (0, 250));
        // A name that is too long still ends.
        assert_eq!(answer(&Ok("x".repeat(400)), &mut said), S_OK);
        assert_eq!((said.local_id[248], said.local_id[249], said.formats), (b'x', 0, SDR));
    }

    #[test]
    fn without_a_photo_the_title_hears_why_and_nothing_is_written() {
        for (no, hr) in [
            (No::Here, 0x8007_0032_u32),
            (No::Allowed, 0x8007_0005),
            (No::Room, 0x8007_0070),
            (No::Picture, 0x8000_4005),
            (No::Broken, 0x8000_4005),
        ] {
            let mut said = empty();
            assert_eq!(answer(&Err(no), &mut said) as u32, hr);
            assert!(said.local_id.iter().all(|&b| b == 7) && said.formats == 7);
        }
    }

    #[test]
    fn every_slot_of_the_area_can_be_called() {
        type Take = extern "system" fn(This, *const c_void, *mut Screenshot) -> HRESULT;
        let take = method::<Take>(&CAPTURE_OBJECT, 0x28);
        assert_eq!(take(&CAPTURE_OBJECT, std::ptr::null(), std::ptr::null_mut()), E_INVALIDARG);
        // No bridge here.
        assert_eq!(take(&CAPTURE_OBJECT, std::ptr::null(), &mut empty()), NOT_SUPPORTED);
        type Other = extern "system" fn(This, *const c_void, *mut c_void, *mut c_void, *mut c_void, *mut c_void) -> HRESULT;
        let null = std::ptr::null_mut();
        for slot in (3..32).filter(|&s| s != 5) {
            assert_eq!(method::<Other>(&CAPTURE_OBJECT, slot * 8)(&CAPTURE_OBJECT, null, null, null, null, null), E_NOTIMPL);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::modules::xgameruntime::{S_OK, method};

    #[test]
    fn sdr_and_display_deferrals() {
        type Hdr = extern "system" fn(This, u32, *mut c_void) -> u32;
        assert_eq!(
            method::<Hdr>(&HDR_OBJECT, 0x20)(&HDR_OBJECT, 0, std::ptr::null_mut()),
            2
        );
        type Acquire = extern "system" fn(This, *mut *mut c_void) -> HRESULT;
        type Close = extern "system" fn(This, *mut c_void);
        let mut handle = std::ptr::null_mut();
        match method::<Acquire>(&SHELL_OBJECT, 0x20)(&SHELL_OBJECT, &mut handle) {
            S_OK => {
                assert!(!handle.is_null());
                method::<Close>(&SHELL_OBJECT, 0x28)(&SHELL_OBJECT, handle);
            }
            // Windows can reject display power requests on some hosts.
            NOT_SUPPORTED => assert!(handle.is_null()),
            hr => panic!("unexpected display deferral HRESULT {:#010x}", hr as u32),
        }
    }
}
