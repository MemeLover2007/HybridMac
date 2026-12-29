// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: which function of one of Wine's libraries an address lies in, by the names the library itself gives out.
//!
//! A crash report said `ucrtbase.dll+0xf5d04`, and nobody could tell what that is without that very build of Wine. A library lists
//! the functions it has for others, and the nearest of them ahead of an address says where in the library a thread was. It is a
//! hint and no more: functions without a name of their own can lie in between, so the distance is told with it.
//!
//! What a library of the ARM64 Wine lists for an x86-64 program is not the function, but a few bytes that lead to it (its section
//! `.hexpthk`). Where each of them leads stands in a table that Wine itself uses (`redirect_arm64ec_rva` in its `ntdll`).

/// `n` bytes of an image from a relative address on, if they are there to be read.
type Read<'a> = dyn Fn(u32, u32) -> Option<&'a [u8]> + 'a;

/// More functions than any library has: a count above it is no count.
const MOST: u32 = 1 << 16;
/// The longest name that is told.
const LONGEST: u32 = 96;
/// Hardly a function is longer (the longest looked at, `_strtod_l` in the ARM64 Wine, has 5 KB). A name further ahead than that is another function's.
const FURTHEST: u32 = 0x2000;

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// A table of `n` entries of `size` bytes at `at`, empty if there is none.
fn table<'a>(read: &Read<'a>, at: u32, n: u32, size: u32) -> Option<&'a [u8]> {
    if n > MOST { None } else if n == 0 { Some(&[]) } else { read(at, n * size) }
}

/// Where the few bytes an ARM64EC library lists lead: pairs of relative addresses, by the first. `base` is where the image lies.
fn redirections<'a>(read: &Read<'a>, head: &[u8], base: u64) -> Option<&'a [u8]> {
    let load = word(head, 24 + 112 + 80).filter(|&at| at != 0)?;
    if word(read(load, 4)?, 0)? < 0xd0 {
        return None; // from before there was such a thing
    }
    let at = u64::from_le_bytes(read(load + 0xc8, 8)?.try_into().ok()?);
    let arm = read(u32::try_from(at.checked_sub(base)?).ok()?, 14 * 4)?;
    table(read, word(arm, 4 * 4)?, word(arm, 13 * 4)?, 8)
}

/// The name of the function nearest ahead of `rva`, and how far behind its start that is.
pub(crate) fn nearest(read: &Read, base: u64, rva: u32) -> Option<(String, u32)> {
    let head = read(word(read(0, 64)?, 60)?, 24 + 112 + 88)?;
    if head.get(..4)? != b"PE\0\0" || head.get(24..26)? != [0x0b, 0x02] {
        return None;
    }
    let (list, size) = (word(head, 24 + 112).filter(|&at| at != 0)?, word(head, 24 + 116)?);
    let it = read(list, 40)?;
    let named = word(it, 24)?;
    let functions = table(read, word(it, 28)?, word(it, 20)?, 4)?;
    let names = table(read, word(it, 32)?, named, 4)?;
    let places = table(read, word(it, 36)?, named, 2)?;
    let leads = redirections(read, head, base).unwrap_or_default();
    // Where the function with the name `i` begins. One that only names another library's lies nowhere here.
    let begins = |i: usize| {
        let place = u16::from_le_bytes(places.get(2 * i..2 * i + 2)?.try_into().ok()?);
        let at = word(functions, 4 * usize::from(place)).filter(|&at| at != 0 && !(list..list.saturating_add(size)).contains(&at))?;
        let (mut low, mut high) = (0, leads.len() / 8);
        while low < high {
            let middle = low.midpoint(high);
            match word(leads, 8 * middle)?.cmp(&at) {
                std::cmp::Ordering::Equal => return word(leads, 8 * middle + 4),
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
            }
        }
        Some(at)
    };
    let all = 0..named as usize;
    let nearest = all.clone().filter_map(begins).filter(|&at| at <= rva).max().filter(|at| rva - at < FURTHEST)?;
    // One function often has several names: `strtod`, `_o_strtod`, `strtold`. The shortest is the one people know.
    let text = |i: usize| {
        let at = word(names, 4 * i)?;
        let bytes = read(at, LONGEST.min(list.checked_add(size)?.checked_sub(at)?))?;
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        (end > 0 && bytes[..end].iter().all(u8::is_ascii_graphic)).then(|| String::from_utf8_lossy(&bytes[..end]).into_owned())
    };
    let name = all.filter(|&i| begins(i) == Some(nearest)).filter_map(text).min_by(|a, b| (a.len(), a).cmp(&(b.len(), b)))?;
    Some((name, rva - nearest))
}

/// `name+0x…` for an address in one of the libraries that Wine has in its system folder. Not for the title's own: what they give
/// out belongs to the title.
#[cfg(windows)]
pub(crate) fn of(address: usize) -> Option<String> {
    let (base, path) = crate::crash::module_at(address)?;
    if !path.to_ascii_lowercase().contains("\\windows\\system32\\") {
        return None;
    }
    let read = |rva: u32, n: u32| {
        let at = base + rva as usize;
        // SAFETY: bytes of a loaded library that were just seen to be readable. Wine's own stay loaded while the title runs.
        crate::details::readable(at, n as usize).then(|| unsafe { std::slice::from_raw_parts(at as *const u8, n as usize) })
    };
    let (name, behind) = nearest(&read, base as u64, u32::try_from(address - base).ok()?)?;
    Some(format!("{name}+{behind:#x}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u64 = 0x1_8000_0000;
    const LIST: usize = 0x3000;

    /// An image that lists `functions` (name, relative address), and where some of those addresses lead.
    fn image(functions: &[(&str, u32)], leads: &[(u32, u32)]) -> Vec<u8> {
        let mut v = vec![0u8; 0x8000];
        let mut put = |at: usize, x: u32| v[at..at + 4].copy_from_slice(&x.to_le_bytes());
        let n = functions.len() as u32;
        put(60, 0x80);
        put(0x80, u32::from_le_bytes(*b"PE\0\0"));
        put(0x80 + 24, 0x020b);
        put(0x80 + 24 + 112, LIST as u32);
        put(0x80 + 24 + 116, 0x2000);
        for (i, x) in [n, n, 0x3100, 0x3400, 0x3700].into_iter().enumerate() {
            put(LIST + 20 + 4 * i, x);
        }
        let mut text = 0x3a00;
        let mut texts = Vec::new();
        for (i, &(name, at)) in functions.iter().enumerate() {
            // The names stand in another order than the functions, as in a real library.
            put(0x3100 + 4 * (functions.len() - 1 - i), at);
            put(0x3400 + 4 * i, text as u32);
            texts.push((text, name));
            text += name.len() + 1;
        }
        if !leads.is_empty() {
            put(0x80 + 24 + 112 + 80, 0x5000);
            put(0x5000, 0x140);
            put(0x5000 + 0xc8, (BASE + 0x5200) as u32);
            put(0x5000 + 0xcc, (BASE >> 32) as u32);
            put(0x5200 + 16, 0x5300);
            put(0x5200 + 52, leads.len() as u32);
            for (i, &(from, to)) in leads.iter().enumerate() {
                put(0x5300 + 8 * i, from);
                put(0x5304 + 8 * i, to);
            }
        }
        for i in 0..functions.len() {
            v[0x3700 + 2 * i..0x3702 + 2 * i].copy_from_slice(&((functions.len() - 1 - i) as u16).to_le_bytes());
        }
        for (at, name) in texts {
            v[at..at + name.len()].copy_from_slice(name.as_bytes());
        }
        v
    }

    fn ask(image: &[u8], rva: u32) -> Option<(String, u32)> {
        nearest(&|at, n| image.get(at as usize..(at as usize).checked_add(n as usize)?), BASE, rva)
    }

    fn is(image: &[u8], rva: u32, name: &str, behind: u32) {
        assert_eq!(ask(image, rva), Some((name.to_owned(), behind)), "{rva:#x}");
    }

    #[test]
    fn the_nearest_name_ahead_is_told_with_its_distance() {
        let v = image(&[("strtod", 0x1400), ("_o_strtod", 0x1400), ("strtold", 0x1400), ("setlocale", 0x1000), ("sent_on", 0x3a10), ("later", 0x2000)], &[]);
        is(&v, 0x1000, "setlocale", 0);
        is(&v, 0x13ff, "setlocale", 0x3ff);
        is(&v, 0x1404, "strtod", 4);
        is(&v, 0x3fff, "later", 0x1fff);
        // None ahead of the first, or too far ahead, and a name that only sends on to another library is no place in this one.
        assert_eq!((ask(&v, 0xfff), ask(&v, 0x4000)), (None, None));
        is(&v, 0x3a20, "later", 0x1a20);
    }

    #[test]
    fn in_an_arm64_library_the_function_behind_the_listed_bytes_counts() {
        // `plain` is listed as it is (data, or code for ARM64 alone).
        let v = image(&[("strtod", 0x7010), ("setlocale", 0x7000), ("plain", 0x1800), ("far", 0x7020)], &[(0x7000, 0x2000), (0x7010, 0x1000), (0x7020, 0x2400)]);
        is(&v, 0x1044, "strtod", 0x44);
        is(&v, 0x1810, "plain", 0x10);
        is(&v, 0x2001, "setlocale", 1);
        is(&v, 0x2500, "far", 0x100);
        assert_eq!(ask(&v, 0x7010), None, "the listed bytes themselves");
        // The same without the table: an older library, or one whose table lies elsewhere.
        let mut old = v.clone();
        old[0x5000] = 0x70;
        old[0x5001] = 0;
        is(&old, 0x7010, "strtod", 0);
        let mut elsewhere = v;
        elsewhere[0x5000 + 0xcf] = 0xff;
        is(&elsewhere, 0x7011, "strtod", 1);
    }

    /// A report is written while the title falls: whatever stands in an image, this ends, and with nothing worse than no name.
    #[test]
    fn no_image_can_break_it() {
        let v = image(&[("strtod", 0x7010), ("setlocale", 0x7000)], &[(0x7000, 0x2000), (0x7010, 0x1000)]);
        assert_eq!(ask(&[], 0x1000), None);
        for cut in (0..v.len()).step_by(61) {
            let _ = ask(&v[..cut], 0x1044);
        }
        let words = [0, 4, 0x7fff, 0xffff, 0x10001, 0x7fff_fff8, u32::MAX];
        let places = (0..0x200).chain(LIST..LIST + 0x40).chain([0x3100, 0x3104, 0x3400, 0x3404, 0x3700]).chain(0x5000..0x5010).chain(0x50c0..0x50d4).chain(0x5200..0x5240).chain(0x5300..0x5310);
        for at in places {
            for x in words {
                let mut bad = v.clone();
                bad[at..at + 4].copy_from_slice(&x.to_le_bytes());
                let _ = ask(&bad, 0x1044);
            }
        }
        let mut odd = v;
        odd[0x3a00] = 0xff; // the first letter of a name
        assert_eq!(ask(&odd, 0x1044), None);
        is(&odd, 0x2000, "setlocale", 0);
    }
}
