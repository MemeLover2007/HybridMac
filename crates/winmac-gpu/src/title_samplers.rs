// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: what the title asks of its samplers, counted for the session log, and what they get of it.
//!
//! The console's GPU has two fields in a sampler that move the level a texture is read at. One is what D3D12 calls
//! `MipLODBias`: 14 bits, signed, 8 of them behind the point. The other has 6 bits, signed, 4 of them behind the point, so
//! it goes from -2 to 1.9375 in steps of a sixteenth, and D3D12 has nothing like it. The GPU adds both to the level it has
//! worked out, and the sampler's limits come after that. (AMD's public handbooks of the instruction sets call them "lod
//! bias" and "lod bias sec".) A description for `CreateSamplerX` has both as floats, in words 11 and 12.
//!
//! How much of the second one counts is up to the texture: three bits of its description, "perf mod" in the same
//! handbooks, give a share of it, from nothing to all. A view of memory the title placed itself ends in four words that
//! D3D12 does not know. The share should be among them; which one it is nobody has told us, so the log shows all four.
//! The last one fits: read as a number from -4 to 3 it would be those three bits, -4 for nothing and 3 for all. Which
//! textures are not like most, the log says with their sizes, so that one can find them in a picture.
//!
//! Samplers in the code of a program are not counted here. They have the second field too, but its bits are 0 in all we
//! have seen, and a value that goes with the size of the picture cannot stand in a program.
//!
//! D3D12's samplers have one bias, so the second one was dropped. A title that draws a smaller picture than it shows can
//! ask with it for the detail of the larger one, and without it the textures are as soft as the smaller picture.
//! `WINMAC_SECOND_LODBIAS` adds it to the first ([`bias`]). No sampler knows the texture's share: a texture whose share is
//! less than all gets too much.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use crate::descriptor::View;

/// The log target: a filter that shows the Metal backend's lines shows these.
#[cfg_attr(not(windows), allow(dead_code))]
const LOG: &str = "winmac_gpu::metal::samplers";

/// How much of the second bias a sampler gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Second {
    Off,
    Half,
    Full,
}

/// [`second`]'s rule. `None`: no setting of ours.
fn second_named(value: Option<&str>) -> Option<Second> {
    match value.map(str::trim) {
        None | Some("" | "0") => Some(Second::Off),
        Some("half") => Some(Second::Half),
        Some("full" | "1") => Some(Second::Full),
        Some(_) => None,
    }
}

/// `WINMAC_SECOND_LODBIAS`: `half` or `full` of the second bias is added to the first. By default it is left out, as
/// before.
pub(crate) fn second() -> Second {
    static SECOND: OnceLock<Second> = OnceLock::new();
    *SECOND.get_or_init(|| {
        let value = std::env::var("WINMAC_SECOND_LODBIAS").ok();
        second_named(value.as_deref()).unwrap_or_else(|| {
            tracing::warn!(target: LOG, value, "WINMAC_SECOND_LODBIAS is 0, half or full: taken as 0");
            Second::Off
        })
    })
}

/// The bias for a sampler that has one, from a description for `CreateSamplerX`: the first, and as much of the second as
/// `second` says. The caller keeps it within the host's limits.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn bias(words: &[u32; 27], second: Second) -> f32 {
    let [first, other] = [words[11], words[12]].map(f32::from_bits);
    let share = match second {
        Second::Off => return first,
        Second::Half => 0.5,
        Second::Full => 1.0,
    };
    let number = |x: f32| if x.is_nan() { 0.0 } else { x };
    // As the console's sampler holds it, in sixteenths. (Whether its runtime rounds or cuts off we do not know.) Only the end
    // is another: its field stops at -2, which is what the title asks for with a picture of half the size it shows a side. Here
    // it can be told to draw one of little more than a third, and asks for -2.59 at most (calculated). The Mac's samplers go further.
    let held = (number(other) * 16.0).round().clamp(-48.0, 31.0) / 16.0;
    number(first) + share * held
}

/// How many samples the samplers that filter anisotropically take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Most {
    /// As many as the title asks for.
    Asked,
    /// At least so many.
    Least(u32),
    /// So many, also where the title asks for more.
    Exactly(u32),
}

/// [`most_samples`]'s rule. `None`: no setting of ours.
fn most_named(number: Option<&str>, exact: bool) -> Option<Most> {
    match number.map(str::trim) {
        None | Some("" | "0") => Some(Most::Asked),
        Some(v) => v.parse().ok().filter(|n| (2..=16).contains(n)).map(if exact { Most::Exactly } else { Most::Least }),
    }
}

/// `WINMAC_ANISOTROPY`: at least so many samples, 2 to 16, for every sampler that filters anisotropically, and with
/// `WINMAC_ANISOTROPY_EXACT=1` so many for each of them. By default 0: as many as the title asks for.
#[cfg_attr(not(windows), allow(dead_code))]
fn most_samples() -> Most {
    static MOST: OnceLock<Most> = OnceLock::new();
    *MOST.get_or_init(|| {
        let value = std::env::var("WINMAC_ANISOTROPY").ok();
        most_named(value.as_deref(), crate::switch::on("WINMAC_ANISOTROPY_EXACT")).unwrap_or_else(|| {
            tracing::warn!(target: LOG, value, "WINMAC_ANISOTROPY is 0, or a number from 2 to 16: taken as 0");
            Most::Asked
        })
    })
}

/// The most samples a sampler of the title's takes, from the words of its `D3D12_SAMPLER_DESC`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn samples(words: &[u32; 13]) -> u32 {
    samples_from(words, most_samples())
}

fn samples_from(words: &[u32; 13], most: Most) -> u32 {
    let (filter, asked) = (words[0], words[5].clamp(1, 16));
    if filter & 0x40 == 0 {
        1
    } else if filter & 0x180 != 0 || asked == 1 {
        // It compares, or takes the smallest or largest texel; or the title wants no more than one sample.
        asked
    } else {
        match most {
            Most::Asked => asked,
            Most::Least(n) => asked.max(n),
            Most::Exactly(n) => n,
        }
    }
}

/// So many different values are told by name, the rest by their number.
const NAMED: usize = 16;

/// How many have which value.
struct Values<K = u32> {
    by: BTreeMap<K, u32>,
    others: u32,
}

impl<K> Default for Values<K> {
    fn default() -> Self {
        Self { by: BTreeMap::new(), others: 0 }
    }
}

impl<K: Ord + Copy> Values<K> {
    fn add(&mut self, value: K) {
        if self.by.len() < NAMED || self.by.contains_key(&value) {
            *self.by.entry(value).or_default() += 1;
        } else {
            self.others += 1;
        }
    }

    fn all(&self) -> u32 {
        self.by.values().sum::<u32>() + self.others
    }

    /// "4 (-1.5 x3, -0.5 x1)", each value as `name` says it.
    fn text(&self, name: impl Fn(K) -> String) -> String {
        let all = self.all();
        let mut each: Vec<String> = self.by.iter().map(|(&value, n)| format!("{} x{n}", name(value))).collect();
        if self.others > 0 {
            each.push(format!("others x{}", self.others));
        }
        if each.is_empty() { all.to_string() } else { format!("{all} ({})", each.join(", ")) }
    }
}

/// What the samplers ask for. Each description counts once: the view table keeps one of each for the run.
#[derive(Default)]
struct Asked {
    samplers: u32,
    first: Values,
    second: Values,
    /// The most samples, of those that filter anisotropically.
    anisotropic: Values,
    told: u32,
    lines: u32,
}

impl Asked {
    fn add(&mut self, [first, second]: [u32; 2], anisotropic: Option<u32>) {
        self.samplers += 1;
        for (values, bias) in [(&mut self.first, first), (&mut self.second, second)] {
            if f32::from_bits(bias) != 0.0 {
                values.add(bias);
            }
        }
        if let Some(most) = anisotropic {
            self.anisotropic.add(most);
        }
    }

    /// The line, if there are samplers it has not told of; after `NAMED` lines only when there are twice as many. `used`: how
    /// much of the second bias they get; `most`: [`most_samples`].
    fn line(&mut self, used: Second, most: Most) -> Option<String> {
        if self.samplers == self.told || (self.lines >= NAMED as u32 && self.samplers < 2 * self.told) {
            return None;
        }
        (self.told, self.lines) = (self.samplers, self.lines + 1);
        let bias = |bits: u32| f32::from_bits(bits).to_string();
        let used = match used {
            Second::Off => "left out",
            Second::Half => "half of it added",
            Second::Full => "added",
        };
        let most = match most {
            Most::Asked => String::new(),
            Most::Least(n) => format!(", at least {n}x here"),
            Most::Exactly(n) => format!(", {n}x here"),
        };
        Some(format!(
            "the title's samplers so far: {}; with a level-of-detail bias {}, with a second one {}, {used}; anisotropic {}{most}",
            self.samplers,
            self.first.text(bias),
            self.second.text(bias),
            self.anisotropic.text(|most| format!("{most}x")),
        ))
    }
}

/// A texture's width, height, depth or number of layers, and number of levels.
type Size = [u32; 4];

/// Kinds of texture views by the last four words of their descriptions, and by their format and size.
#[derive(Default)]
struct Ends {
    by: BTreeMap<[u32; 4], (Values, Values<Size>)>,
    others: u32,
    /// In the last line: how many ends, how many kinds that end in other words than most, how many in all.
    told: [u32; 3],
}

impl Ends {
    fn add(&mut self, format: u32, size: Size, end: [u32; 4]) {
        if self.by.len() < NAMED || self.by.contains_key(&end) {
            let (formats, sizes) = self.by.entry(end).or_default();
            formats.add(format);
            sizes.add(size);
        } else {
            self.others += 1;
        }
    }

    /// The line, if there is a new end, or there are twice as many as in the last one: a title loads new textures all the
    /// time, and the log is not to fill with this.
    fn line(&mut self) -> Option<String> {
        let (most, (common, _)) = self.by.iter().max_by_key(|(_, (formats, _))| formats.all())?;
        let all = self.by.values().map(|(formats, _)| formats.all()).sum::<u32>() + self.others;
        let now = [self.by.len() as u32, all - common.all(), all];
        let [ends, unlike, kinds] = self.told;
        if now[0] == ends && now[1] < 2 * unlike.max(8) && all < 2 * kinds.max(512) {
            return None;
        }
        self.told = now;
        let mut line = format!("{} of {all} kinds of texture views end in the words {most:?}", common.all());
        for (end, (formats, sizes)) in self.by.iter().filter(|(end, _)| *end != most) {
            line += &format!("; in {end:?} {}", formats.text(|format| format!("format {format}")));
            // Few are unlike most, so their sizes find them. With many ends the words mean something else.
            if self.by.len() <= 4 {
                line += &format!(", sizes {}", sizes.text(|[w, h, layers, levels]| format!("{w}x{h}x{layers}/{levels}")));
            }
        }
        if self.others > 0 {
            line += &format!("; in others {}", self.others);
        }
        Some(line)
    }
}

static ASKED: Mutex<Option<(Asked, Ends)>> = Mutex::new(None);

/// What a sampler asks for: its two biases, and the most samples if it filters anisotropically. `None`: no sampler.
fn asks(view: &View) -> Option<([u32; 2], Option<u32>)> {
    match view {
        // Words 1 and 2: magnification and minification, anisotropic from 2 on. Word 13: the most samples.
        View::ConsoleSampler(w) => Some(([w[11], w[12]], (w[1] >= 2 || w[2] >= 2).then_some(w[13]))),
        // D3D12_SAMPLER_DESC: bit 6 of the filter, the bias at word 4, the most samples at 5.
        View::Sampler(w) => Some(([w[4], 0], (w[0] & 0x40 != 0).then_some(w[5]))),
        _ => None,
    }
}

/// A view that is new in the table: counted if it is a sampler.
pub(crate) fn note(view: &View) {
    let Some((bias, anisotropic)) = asks(view) else { return };
    #[cfg(test)]
    COUNTED.with_borrow_mut(|c| c.push([bias[0], bias[1], anisotropic.unwrap_or(0), 0]));
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    asked.get_or_insert_default().0.add(bias, anisotropic);
}

/// A kind of placed view that is new: its resource (`D3D12_RESOURCE_DESC`: the width is word 4, the height 6, the layers and
/// levels are the halves of 7, the format is 8), and the last four words of its description. Counted if it is read as a
/// texture.
pub(crate) fn note_placed(unordered: bool, resource: &[u32; 14], end: [u32; 4]) {
    if unordered || resource[0] == 1 {
        return;
    }
    #[cfg(test)]
    COUNTED.with_borrow_mut(|c| c.push(end));
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    let size = [resource[4], resource[6], resource[7] & 0xffff, resource[7] >> 16];
    asked.get_or_insert_default().1.add(resource[8], size, end);
}

/// With the frame summary: what is new.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn log() {
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    let Some((samplers, ends)) = asked.as_mut() else { return };
    let lines = [samplers.line(second(), most_samples()), ends.line()];
    drop(asked);
    for line in lines.into_iter().flatten() {
        tracing::info!(target: LOG, "{line}");
    }
}

#[cfg(test)]
thread_local! {
    /// What was counted on this thread: a sampler's biases and its most samples, or the last words of a view.
    pub(crate) static COUNTED: std::cell::RefCell<Vec<[u32; 4]>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_bias_counts_as_the_setting_says() {
        assert_eq!([None, Some(""), Some("0"), Some(" 0 ")].map(second_named), [Some(Second::Off); 4], "as before");
        assert_eq!([Some("half"), Some("full"), Some("1")].map(second_named), [Second::Half, Second::Full, Second::Full].map(Some));
        assert_eq!([Some("soft"), Some("2"), Some("FULL")].map(second_named), [None; 3]);
        let with = |first: f32, other: f32, second| {
            let mut words = [0u32; 27];
            (words[10], words[11], words[12], words[13]) = (9.0f32.to_bits(), first.to_bits(), other.to_bits(), 7);
            bias(&words, second)
        };
        // (first, second) and what off, half and full make of it.
        for (first, other, off, half, full) in [
            (0.0, 0.0, 0.0, 0.0, 0.0),
            (0.0, -1.25, 0.0, -0.625, -1.25),
            (-0.5, -1.25, -0.5, -1.125, -1.75),
            (0.25, 0.5, 0.25, 0.5, 0.75),
            // In sixteenths, from -3 to 1.9375.
            (0.0, -1.27, 0.0, -0.625, -1.25),
            (0.0, -1.3, 0.0, -0.65625, -1.3125),
            (0.0, -2.0, 0.0, -1.0, -2.0),
            // What the title asks for with 960x544 behind 2560x1440, by the height: more than the console's field can say.
            (0.0, -2.4044, 0.0, -1.1875, -2.375),
            (0.0, -3.4, 0.0, -1.5, -3.0),
            (0.0, 2.0, 0.0, 0.96875, 1.9375),
            (1.0, f32::NEG_INFINITY, 1.0, -0.5, -2.0),
            (-0.5, f32::NAN, -0.5, -0.5, -0.5),
        ] {
            assert_eq!([Second::Off, Second::Half, Second::Full].map(|s| with(first, other, s)), [off, half, full], "{first} and {other}");
        }
        // Off is what it was, to the bit; the caller has always had to look for one that is not a number.
        assert_eq!(with(-0.0, 1.0, Second::Off).to_bits(), (-0.0f32).to_bits());
        assert!(with(f32::NAN, 1.0, Second::Off).is_nan());
        assert_eq!(with(f32::NAN, 1.0, Second::Full), 1.0);
    }

    #[test]
    fn only_samplers_that_filter_anisotropically_take_more_samples() {
        assert_eq!([None, Some(""), Some("0")].map(|v| most_named(v, false)), [Some(Most::Asked); 3]);
        assert_eq!([Some("2"), Some(" 16 ")].map(|v| most_named(v, false)), [Most::Least(2), Most::Least(16)].map(Some));
        assert_eq!([None, Some("0"), Some("2")].map(|v| most_named(v, true)), [Most::Asked, Most::Asked, Most::Exactly(2)].map(Some));
        assert_eq!([Some("1"), Some("17"), Some("-8"), Some("on")].map(|v| most_named(v, v == Some("17"))), [None; 4]);
        // The words of a `D3D12_SAMPLER_DESC` with this filter and this most of samples.
        let samples = |filter: u32, asked: u32| {
            let mut words = [1u32; 13];
            (words[0], words[5]) = (filter, asked);
            [Most::Asked, Most::Least(8), Most::Least(16), Most::Exactly(2), Most::Exactly(8)].map(|most| samples_from(&words, most))
        };
        assert_eq!(samples(0x55, 4), [4, 8, 16, 2, 8]);
        assert_eq!(samples(0x54, 2), [2, 8, 16, 2, 8], "with the nearest level too");
        assert_eq!(samples(0x55, 12), [12, 12, 16, 2, 8], "fewer than the title wants only with an exact number");
        assert_eq!(samples(0x55, 99), [16, 16, 16, 2, 8]);
        assert_eq!(samples(0x55, 0), [1; 5], "the title wants one");
        assert_eq!(samples(0x15, 4), [1; 5], "not anisotropic");
        assert_eq!([0xd5, 0x155, 0x1d5].map(|filter| samples(filter, 4)), [[4; 5]; 3], "comparison, smallest, largest");
    }

    /// A description for `CreateSamplerX`: how it filters, its two biases, its most samples.
    fn console(filter: u32, first: f32, second: f32, most: u32) -> View {
        let mut w = [0u32; 27];
        (w[1], w[2], w[3]) = (filter, filter, 2);
        (w[11], w[12], w[13]) = (first.to_bits(), second.to_bits(), most);
        View::ConsoleSampler(w)
    }

    #[test]
    fn the_line_says_how_many_samplers_have_which_bias() {
        let mut asked = Asked::default();
        // The last one as `CreateSampler` has it.
        let plain = [0x55, 1, 1, 1, 0.25f32.to_bits(), 8, 0, 0, 0, 0, 0, 0, 0];
        for view in [console(1, 0.0, 0.0, 1), console(3, 0.0, -1.25, 8), console(3, 0.0, -1.25, 4), console(1, -0.5, -0.75, 1), View::Sampler(plain)] {
            let (bias, anisotropic) = asks(&view).unwrap();
            asked.add(bias, anisotropic);
        }
        assert_eq!(
            asked.line(Second::Off, Most::Asked).as_deref(),
            Some(
                "the title's samplers so far: 5; with a level-of-detail bias 2 (0.25 x1, -0.5 x1), with a second one 3 \
                 (-0.75 x1, -1.25 x2), left out; anisotropic 3 (4x x1, 8x x2)"
            )
        );
        assert_eq!(asked.line(Second::Off, Most::Asked), None, "nothing new");
        asked.add([0, 0], None);
        let line = asked.line(Second::Half, Most::Least(16)).unwrap();
        assert!(line.starts_with("the title's samplers so far: 6; ") && line.contains("), half of it added; "), "{line}");
        assert!(line.ends_with("; anisotropic 3 (4x x1, 8x x2), at least 16x here"), "{line}");
        asked.add([0, 0], None);
        let line = asked.line(Second::Full, Most::Exactly(2)).unwrap();
        assert!(line.ends_with("; anisotropic 3 (4x x1, 8x x2), 2x here"), "{line}");
        assert_eq!(asks(&View::Constant(0x1000, 256)), None);
    }

    #[test]
    fn a_line_stays_short_however_many_values_there_are() {
        let mut asked = Asked::default();
        for k in 0..1000 {
            asked.add([0, (-1.0 - k as f32 / 4096.0).to_bits()], None);
        }
        let line = asked.line(Second::Full, Most::Asked).unwrap();
        assert!(line.contains(", others x984), added; "), "{line}");
        assert!(line.len() < 500, "{line}");
    }

    /// A title that moves its bias with every picture makes new samplers all the time.
    #[test]
    fn the_lines_stay_few_however_often_there_is_something_new() {
        let mut asked = Asked::default();
        let mut ends = Ends::default();
        let mut lines = [0; 2];
        for k in 0..20_000 {
            asked.add([0, (-1.0 - k as f32 / 32768.0).to_bits()], None);
            ends.add(k % 7, [k, 64, 1, 7], [k % 3, 0, 0, 0]);
            lines[0] += u32::from(asked.line(Second::Off, Most::Asked).is_some());
            lines[1] += u32::from(ends.line().is_some());
        }
        assert!(lines[0] <= 16 + 11 && lines[1] <= 3 + 11 + 5, "{lines:?}");
        assert!(asked.told > 10_000 && ends.told[2] > 10_000, "and the last one is not old");
    }

    #[test]
    fn views_that_end_in_other_words_than_most_are_named() {
        let mut ends = Ends::default();
        assert_eq!(ends.line(), None, "nothing seen");
        for k in 0..100 {
            ends.add(90 + k % 9, [1 << (k % 9), 64, 1, 7], [7, 0, 0, 0]);
        }
        assert_eq!(ends.line().as_deref(), Some("100 of 100 kinds of texture views end in the words [7, 0, 0, 0]"));
        assert_eq!(ends.line(), None, "nothing new");
        for format in [83, 83, 98] {
            ends.add(format, [64, format, 1, 7], [0, 0, 0, 0]);
        }
        let line = "100 of 103 kinds of texture views end in the words [7, 0, 0, 0]; in [0, 0, 0, 0] 3 (format 83 x2, format 98 x1), \
                    sizes 3 (64x83x1/7 x2, 64x98x1/7 x1)";
        assert_eq!(ends.line().as_deref(), Some(line));
        ends.add(83, [64, 83, 1, 7], [0, 0, 0, 0]);
        assert_eq!(ends.line(), None, "one more of the same");
        for _ in 0..12 {
            ends.add(83, [64, 83, 1, 7], [0, 0, 0, 0]);
        }
        assert!(ends.line().unwrap().contains("; in [0, 0, 0, 0] 16 (format 83 x15, format 98 x1), sizes 16 ("), "many more that are unlike most");
        for _ in 0..1000 {
            ends.add(98, [64, 64, 1, 7], [7, 0, 0, 0]);
        }
        assert!(ends.line().unwrap().starts_with("1100 of 1116 kinds "), "many more in all");
        for k in 0..20 {
            ends.add(98, [64, 64, 1, 7], [1, k, 0, 0]);
        }
        let line = ends.line().unwrap();
        assert!(line.ends_with("; in others 6") && !line.contains("sizes"), "{line}");
    }
}
