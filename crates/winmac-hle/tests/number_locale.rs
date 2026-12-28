//! The title's `strtod`, `strtof`, `atof` and `sscanf` (`modules::number_locale`), bound the way a title's imports are.
//!
//! While another thread calls `setlocale`, as Wine's C++ runtime does for a stream's first use, Wine's own end the process
//! within a second; so each function reads in a process of its own. And what they read is what Wine's read.
//!
//! `tools/macos/test-wine.sh -p winmac-hle --test number_locale`; with `WINMAC_NUMBER_LOCALE=0` the first test fails.
#![cfg(windows)]

use std::ffi::{CStr, CString, c_char, c_void};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use winmac_hle::HleResolver;
use winmac_loader::{ImportResolver, Resolution};
use winmac_pe::ImportSymbol;

type Strtod = unsafe extern "C" fn(*const c_char, *mut *mut c_char) -> f64;
type Strtof = unsafe extern "C" fn(*const c_char, *mut *mut c_char) -> f32;
type Atof = unsafe extern "C" fn(*const c_char) -> f64;
type Vsscanf = unsafe extern "C" fn(u64, *const c_char, usize, *const c_char, *mut c_void, *mut c_void) -> i32;
type Vswscanf = unsafe extern "C" fn(u64, *const u16, usize, *const u16, *mut c_void, *mut c_void) -> i32;

const SWITCH: &str = "WINMAC_NUMBER_LOCALE";
const CONVERT: &str = "api-ms-win-crt-convert-l1-1-0.dll";
const STDIO: &str = "api-ms-win-crt-stdio-l1-1-0.dll";
/// The four, each with the library the title takes it from.
const FOUR: [(&str, &CStr); 4] =
    [(CONVERT, c"strtod"), (CONVERT, c"strtof"), (CONVERT, c"atof"), (STDIO, c"__stdio_common_vsscanf")];

/// Where a title's import of this name leads.
fn bound(dll: &str, name: &CStr) -> usize {
    let name = name.to_str().unwrap();
    match HleResolver::default().resolve(dll, &ImportSymbol::Name { hint: 0, name: name.into() }) {
        Resolution::Found { address, .. } => address,
        Resolution::Missing => panic!("{name} is missing"),
    }
}

/// The C runtime's own function.
fn host(name: &CStr) -> usize {
    // SAFETY: NUL-terminated names.
    let found = unsafe { GetProcAddress(GetModuleHandleA(c"ucrtbase.dll".as_ptr().cast()), name.as_ptr().cast()) };
    found.expect("the C runtime has it") as usize
}

/// Places for what `sscanf` reads, wide enough for the longest word of a text here.
type Places = [[u16; 1024]; 3];

/// The four functions at some place; each gives its number's bits, and how much of the text it took if it says so.
struct Readers {
    strtod: Strtod,
    strtof: Strtof,
    atof: Atof,
    vsscanf: Vsscanf,
}

impl Readers {
    fn at(find: impl Fn(&str, &CStr) -> usize) -> Self {
        let found = FOUR.map(|(dll, name)| find(dll, name));
        // SAFETY: the C runtime's functions of these names, or ours in their place.
        unsafe {
            Readers {
                strtod: std::mem::transmute::<usize, Strtod>(found[0]),
                strtof: std::mem::transmute::<usize, Strtof>(found[1]),
                atof: std::mem::transmute::<usize, Atof>(found[2]),
                vsscanf: std::mem::transmute::<usize, Vsscanf>(found[3]),
            }
        }
    }

    fn strtod(&self, text: &CStr) -> (u64, isize) {
        let mut end = std::ptr::null_mut();
        // SAFETY: a NUL-terminated text and a place for its end.
        let value = unsafe { (self.strtod)(text.as_ptr(), &mut end) };
        (value.to_bits(), end as isize - text.as_ptr() as isize)
    }

    fn strtof(&self, text: &CStr) -> (u32, isize) {
        let mut end = std::ptr::null_mut();
        // SAFETY: as above.
        let value = unsafe { (self.strtof)(text.as_ptr(), &mut end) };
        (value.to_bits(), end as isize - text.as_ptr() as isize)
    }

    fn atof(&self, text: &CStr) -> u64 {
        // SAFETY: a NUL-terminated text.
        unsafe { (self.atof)(text.as_ptr()) }.to_bits()
    }

    /// As `sscanf(text, format, ...)` calls it, with up to three places.
    fn sscanf(&self, text: &CStr, format: &CStr) -> (i32, Places) {
        let mut places: Places = [[0; 1024]; 3];
        let mut list = places.each_mut().map(|p| p.as_mut_ptr().cast::<c_void>());
        // SAFETY: a `va_list` of the places the format names; no locale, as `sscanf` passes none.
        let read = unsafe {
            (self.vsscanf)(0, text.as_ptr(), usize::MAX, format.as_ptr(), std::ptr::null_mut(), list.as_mut_ptr().cast())
        };
        (read, places)
    }
}

const TEST_FUNCTION: &str = "WINMAC_TEST_NUMBER_LOCALE";

/// In the child: three threads read with `name` while a fourth gives everybody a new locale, twenty thousand times.
fn read_beside_setlocale(name: &str) {
    // SAFETY: the C runtime's function of this name.
    let setlocale: unsafe extern "C" fn(i32, *const c_char) -> *mut c_char = unsafe { std::mem::transmute(host(c"setlocale")) };
    // SAFETY: as above, or ours in its place.
    let vswscanf: Vswscanf = unsafe { std::mem::transmute(bound(STDIO, c"__stdio_common_vswscanf")) };
    let [wide_text, wide_format] = ["0.5 7\0", "%f %d\0"].map(|t| t.encode_utf16().collect::<Vec<u16>>());
    let (readers, over) = (Readers::at(bound), AtomicBool::new(false));
    let once = || match name {
        "strtod" => assert_eq!(readers.strtod(c"0.5 x"), (0.5_f64.to_bits(), 3)),
        "strtof" => assert_eq!(readers.strtof(c"0.5 x"), (0.5_f32.to_bits(), 3)),
        "atof" => assert_eq!(readers.atof(c"0.5 x"), 0.5_f64.to_bits()),
        "sscanf" => assert_eq!(readers.sscanf(c"0.5 7", c"%f %d").0, 2),
        _ => {
            let (mut number, mut whole) = (0.0_f32, 0_i32);
            let mut list = [(&raw mut number).cast::<c_void>(), (&raw mut whole).cast()];
            // SAFETY: as in `Readers::sscanf`, with 16-bit texts.
            let read = unsafe {
                vswscanf(0, wide_text.as_ptr(), usize::MAX, wide_format.as_ptr(), std::ptr::null_mut(), list.as_mut_ptr().cast())
            };
            assert_eq!((read, number, whole), (2, 0.5, 7));
        }
    };
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                while !over.load(Relaxed) {
                    once();
                }
            });
        }
        for _ in 0..20_000 {
            // SAFETY: LC_ALL and a NUL-terminated name.
            assert!(!unsafe { setlocale(0, c"C".as_ptr()) }.is_null());
        }
        over.store(true, Relaxed);
    });
}

/// `swscanf` as well, which stays the host's: it reads 16-bit text and does not have the fault.
#[test]
fn a_new_locale_beside_them_does_not_end_the_title() {
    if let Ok(name) = std::env::var(TEST_FUNCTION) {
        return read_beside_setlocale(&name);
    }
    let ended = ["strtod", "strtof", "atof", "sscanf", "swscanf"].map(|name| {
        let mut child = Command::new(std::env::current_exe().unwrap());
        let child = child.args(["--exact", "a_new_locale_beside_them_does_not_end_the_title"]).env(TEST_FUNCTION, name);
        (name, child.output().unwrap().status)
    });
    assert!(ended.iter().all(|(_, status)| status.success()), "{ended:?}");
}

#[test]
fn the_switch_gives_the_title_the_hosts_own() {
    const TEST_SWITCH: &str = "WINMAC_TEST_NUMBER_LOCALE_SWITCH";
    if std::env::var_os(TEST_SWITCH).is_some() {
        let own = FOUR.iter().filter(|(dll, name)| bound(dll, name) == host(name)).count();
        return println!("the host's own: {own} of 4");
    }
    let own = |value: Option<&str>| {
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", "the_switch_gives_the_title_the_hosts_own", "--nocapture"]).env(TEST_SWITCH, "1").env_remove(SWITCH);
        value.map(|v| child.env(SWITCH, v));
        let said = String::from_utf8(child.output().unwrap().stdout).unwrap();
        said.split_once("the host's own: ").unwrap_or_else(|| panic!("{said}")).1.as_bytes()[0]
    };
    assert_eq!([None, Some("1"), Some("0")].map(own), *b"004");
}

/// The same numbers from a fixed start (xorshift).
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// Any number as Rust writes it, in digits or with an exponent, or up to 27 characters of those that numbers are
    /// made of, blanks and bytes beyond ASCII.
    fn text(&mut self) -> CString {
        const MADE_OF: &[u8] = b"00112233445566778899....++--eEeEdDxXpPnNaAiIfFtTyY()_,  \t\n\x0b\x0c\r\x85\xa0\xc3\xff";
        let (kind, bits) = (self.next() >> 61, self.next());
        CString::new(match kind {
            0 => format!("{}", f64::from_bits(bits)).into_bytes(),
            1 => format!("{:e} {}", f64::from_bits(bits), bits as i32).into_bytes(),
            2 => format!("{} {:e}", f32::from_bits(bits as u32), f32::from_bits((bits >> 32) as u32)).into_bytes(),
            _ => (0..bits % 28).map(|_| MADE_OF[(self.next() >> 32) as usize % MADE_OF.len()]).collect(),
        })
        .unwrap()
    }
}

/// To the bit, with the same end of the text and the same errno: chosen texts, very long ones and 100,000 made up.
#[test]
fn they_read_what_the_host_reads() {
    // SAFETY: the C runtime's `_errno`, which gives the thread's place for it.
    let errno = unsafe { std::mem::transmute::<usize, unsafe extern "C" fn() -> *mut i32>(host(c"_errno"))() };
    // SAFETY: this thread's place.
    let left = || unsafe { errno.replace(0) };
    let (ours, theirs) = (Readers::at(bound), Readers::at(|_, name| host(name)));
    let same = |text: &CStr, formats: &[&CStr]| {
        left();
        let shown = || String::from_utf8_lossy(&text.to_bytes()[..text.to_bytes().len().min(80)]).into_owned();
        assert_eq!((ours.strtod(text), left()), (theirs.strtod(text), left()), "strtod {:?}", shown());
        assert_eq!((ours.strtof(text), left()), (theirs.strtof(text), left()), "strtof {:?}", shown());
        assert_eq!((ours.atof(text), left()), (theirs.atof(text), left()), "atof {:?}", shown());
        for format in formats {
            let (one, other) = ((ours.sscanf(text, format), left()), (theirs.sscanf(text, format), left()));
            assert!(one == other, "sscanf {format:?} {:?}: {} and {}", shown(), one.0.0, other.0.0);
        }
    };
    // Broken and whole numbers of every size, words of either width, single characters, sets, and how far it came.
    let formats = [
        c"%f %d", c"%lf%n", c"%2f%3lf %hd", c"%i %x", c"%5c%s", c"%ls", c"%S %hs", c"%[0-9.]%lc", c"%*f%lf",
    ];
    let texts = [
        c"", c" ", c"x", c".", c"-", c"0", c"-0", c"0.5", c" \t\r\n\x0b\x0c0.5", c"+.5", c"-1.25e-3x", c"3,5", c"1.5.2", c"1e",
        c"1e+", c"2E3 7", c"4d2", c"0x1.8p3", c"0X.8P-3 0x10", c"0x", c"0x1.fffffffffffff8p1023", c"nan", c"NAN(1)", c"-nan", c"inf",
        c"-Infinity", c"infinit", c"1e400", c"-1e400", c"1e-400", c"1e39", c"1e-46", c"4.9e-324", c"2.2250738585072011e-308",
        c"0.1", c"16777217", c"1e+99999999999", c"179769313486231580793728971405301e277", c"0.30000000000000004440892098500626 5",
    ];
    texts.iter().for_each(|text| same(text, &formats));
    let many = |c: &str| c.repeat(100_000);
    for long in [
        many(" ") + "1.5 2",
        many("9"),
        format!("0.{}1e+100001", many("0")),
        format!("1{}e-100000", many("0")),
        format!("0x{}p-400000", many("f")),
        format!("0.1{}1", many("0")),
    ] {
        same(&CString::new(long).unwrap(), &formats[..2]);
    }
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    for _ in 0..100_000 {
        same(&dice.text(), &formats);
    }
}
