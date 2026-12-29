use std::collections::BTreeMap;

use super::movie::{Movie, tag};
use super::shape::{Colour, Outline, Shape, write};
use super::{Control, Look, describe, draw, is_icon_movie, length, redraw, sample};

fn keys(list: &[(Control, &str)]) -> Look {
    Look::Keyboard(list.iter().map(|&(control, key)| (control, key.to_owned())).collect::<BTreeMap<_, _>>())
}

pub(super) fn picture(movie: &[u8], number: u32) -> Vec<Shape> {
    let movie = Movie::read(movie).unwrap();
    let ending = format!("_{number}");
    let (id, _) = movie.names().unwrap().into_iter().find(|(_, n)| n.ends_with(ending.as_bytes())).unwrap();
    movie.sprite(id).unwrap().layers.into_iter().map(|l| l.shape).collect()
}

/// The colour at a place of a picture, the uppermost layer first: every edge to the right of it is counted.
pub(super) fn at(shapes: &[Shape], x: f64, y: f64) -> Option<Colour> {
    shapes.iter().rev().find_map(|shape| {
        let inside = |fill: usize| {
            let edges = shape.edges.iter().filter(|e| e.sides[0] != e.sides[1] && e.sides.contains(&Some(fill)));
            let crossed = edges.flat_map(|e| {
                let p = |n: u32| {
                    let t = f64::from(n) / 8.0;
                    let (a, b) = ((f64::from(e.from.0), f64::from(e.from.1)), (f64::from(e.to.0), f64::from(e.to.1)));
                    let c = e.control.map_or(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), |c| (f64::from(c.0), f64::from(c.1)));
                    let mix = |a: f64, c: f64, b: f64| (1.0 - t) * (1.0 - t) * a + 2.0 * t * (1.0 - t) * c + t * t * b;
                    (mix(a.0, c.0, b.0), mix(a.1, c.1, b.1))
                };
                (0..8).map(move |n| (p(n), p(n + 1)))
            });
            crossed
                .filter(|(a, b)| (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0)
                .count()
                % 2
                == 1
        };
        (0..shape.fills.len()).rev().find(|&fill| inside(fill)).map(|fill| shape.fills[fill])
    })
}

const LIGHT: Option<Colour> = Some([0xF2, 0xF2, 0xF2, 0xFF]);
const DARK: Option<Colour> = Some([0x16, 0x16, 0x16, 0xFF]);

#[test]
fn a_length_comes_only_from_an_uncompressed_movie_of_a_sane_size() {
    let movie = sample::buttons(true);
    assert_eq!(length(&movie[..8]), Some(movie.len()));
    assert_eq!(length(&movie[..7]), None);
    assert_eq!(length(b"CFX\x0b\x00\x10\x00\x00"), None);
    assert_eq!(length(b"GFX\x0b\x07\x00\x00\x00"), None);
    assert_eq!(length(b"GFX\x0b\x00\x00\x10\x00"), Some(1 << 20));
    assert_eq!(length(b"GFX\x0b\x01\x00\x10\x00"), None);
}

#[test]
fn the_movie_is_known_by_its_pictures() {
    let icons = sample::icons();
    assert!(is_icon_movie(&sample::buttons(true), &icons));
    // Other numbers, no numbers, another movie.
    assert!(!is_icon_movie(&sample::buttons(true), &super::Icons(icons.0.iter().map(|&(n, c)| (n + 50, c)).collect())));
    assert!(!is_icon_movie(&sample::buttons(true), &super::Icons::default()));
    let other = sample::movie(&[sample::names(&[(0, "Else".into())]), sample::show()]);
    assert!(!is_icon_movie(&other, &icons));
    assert_eq!(redraw(&other, &icons, &Look::PlayStation), Err("this is not the movie with the button pictures"));
}

#[test]
fn the_reader_and_the_drawing_program_agree() {
    for right in [true, false] {
        let movie = sample::buttons(right);
        let a = picture(&movie, 201);
        assert_eq!(a.len(), 3);
        assert_eq!(a[1].fills_right(), Some(right));
        let disc = a[1].patches()[0];
        assert_eq!(disc.bounds, [70.0, 70.0, 1210.0, 1210.0]);
        // Sixteen quadratic pieces come close to a circle.
        assert!((disc.area / (std::f64::consts::PI * 570.0 * 570.0) - 1.0).abs() < 0.01, "{}", disc.area);
        // The one shape with two colours: the letter is not part of the disc.
        let x = picture(&movie, 203);
        assert_eq!((x[0].patches()[0].colour, x[0].patches()[1].colour), (LIGHT.unwrap(), DARK.unwrap()));
        assert_eq!((at(&x, 640.0, 640.0), at(&x, 200.0, 640.0), at(&x, 30.0, 640.0)), (DARK, LIGHT, None));
    }
}

#[test]
fn a_written_shape_reads_back_as_it_was() {
    let square = Outline { corners: vec![(-20, -20), (30, -20), (30, 40), (-20, 40)], fill: 0 };
    let far = Outline { corners: vec![(1000, 5), (1100, 5), (1050, 60_000)], fill: 1 };
    let fills = [[1, 2, 3, 4], [5, 6, 7, 8]];
    for right in [true, false] {
        let shape = Shape::read(&write(9, &fills, &[square.clone(), far.clone()], right).unwrap(), 3).unwrap();
        assert_eq!(shape.fills, fills);
        assert_eq!(shape.edges.len(), 7);
        assert_eq!(shape.fills_right(), Some(right));
        assert_eq!(shape.edges[0].from, (-20, -20));
        assert_eq!(shape.edges[0].sides, if right { [None, Some(0)] } else { [Some(0), None] });
        assert_eq!(shape.edges[5].to, (1050, 60_000));
        assert_eq!(shape.patches()[1].area, 50.0 * 60.0);
    }
    // An edge longer than the format has room for, a fill that is not there, no fill at all.
    let long = Outline { corners: vec![(0, 0), (70_000, 0), (0, 9)], fill: 0 };
    assert_eq!(write(9, &fills, &[long], true), None);
    assert_eq!(write(9, &fills[..1], &[far], true), None);
    assert_eq!(write(9, &[], &[], true), None);
    assert!(Shape::read(&write(9, &fills, &[], true).unwrap(), 3).unwrap().patches().is_empty());
}

#[test]
fn playstation_signs_stand_on_the_title_s_own_disc() {
    for right in [true, false] {
        let old = sample::buttons(right);
        let new = redraw(&old, &sample::icons(), &Look::PlayStation).unwrap();
        assert_eq!(length(&new), Some(new.len()));
        for number in 201..=204 {
            let (old, new) = (picture(&old, number), picture(&new, number));
            // One shape became two; otherwise what lay under the letter is the same shape still.
            let below = old.len().max(2) - 1;
            assert_eq!(new.len(), below + 1);
            if old.len() > 1 {
                assert_eq!(old[..below], new[..below]);
            }
            let middle = if number == 202 { 0.0 } else { 640.0 };
            assert_eq!(at(&new, middle + 420.0, middle + 340.0), LIGHT, "{number}");
        }
        let at = |number, x, y| at(&picture(&new, number), x, y);
        // A cross is dark in its middle and halfway to its corners, not beside it; a circle and a square the other way round.
        assert_eq!((at(201, 640.0, 640.0), at(201, 800.0, 800.0), at(201, 640.0, 840.0)), (DARK, DARK, LIGHT));
        assert_eq!((at(203, 640.0, 640.0), at(203, 640.0, 383.0), at(203, 890.0, 890.0)), (LIGHT, DARK, DARK));
        assert_eq!((at(204, 640.0, 640.0), at(204, 640.0, 850.0)), (LIGHT, DARK));
        // Shoulder buttons, sticks, touchpad and options have a ground of their own.
        for number in 205..=211 {
            assert_eq!(picture(&new, number).len(), 2, "{number}");
        }
        assert_eq!((at(210, 200.0, 640.0), at(212, 640.0, 850.0)), (LIGHT, LIGHT));
    }
}

#[test]
fn keys_are_drawn_where_there_is_one_and_the_rest_stays() {
    let old = sample::buttons(true);
    let look = keys(&[
        (Control::A, "Space"),
        (Control::B, "Backspace"),
        (Control::Lb, "Tab"),
        (Control::Rt, "Left mouse"),
        (Control::Menu, "Esc"),
        (Control::View, "\u{20ac}"),
    ]);
    let new = redraw(&old, &sample::icons(), &look).unwrap();
    for number in [201, 202, 205, 208, 212] {
        let new = picture(&new, number);
        assert_eq!(new.len(), 2, "{number}");
        assert_eq!(at(&new, 640.0, 140.0), LIGHT, "{number}");
    }
    // No key, a sign that is not drawn here, and a picture that is no button.
    for number in [203, 204, 206, 211, 213] {
        assert_eq!(picture(&new, number), picture(&old, number), "{number}");
    }
    assert_eq!(redraw(&old, &sample::icons(), &keys(&[])), Err("none of the pictures has a drawing"));
}

#[test]
fn everything_else_is_byte_for_byte_the_same_and_no_number_is_given_twice() {
    let old = sample::buttons(true);
    let new = redraw(&old, &sample::icons(), &Look::PlayStation).unwrap();
    let tags = |bytes: &[u8]| {
        let (mut list, mut at) = (Vec::new(), 8 + 11 + 4);
        while at < bytes.len() {
            let head = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
            let long = head & 63 == 63;
            let size = if long { u32::from_le_bytes(bytes[at + 2..at + 6].try_into().unwrap()) as usize } else { usize::from(head & 63) };
            let end = at + if long { 6 } else { 2 } + size;
            list.push((head >> 6, bytes[at..end].to_vec()));
            at = end;
        }
        list
    };
    let (old_tags, new_tags) = (tags(&old), tags(&new));
    let mut left = new_tags.clone();
    let mut changed = 0;
    for tag in &old_tags {
        match left.iter().position(|t| t == tag) {
            Some(n) => drop(left.remove(n)),
            None => {
                assert_eq!(tag.0, 39);
                changed += 1;
            }
        }
    }
    assert_eq!(changed, 12);
    let mut ids: Vec<u16> = new_tags
        .iter()
        .filter(|(code, _)| [32, 39].contains(code))
        .map(|(_, t)| if t[0] & 63 == 63 { u16::from_le_bytes([t[6], t[7]]) } else { u16::from_le_bytes([t[2], t[3]]) })
        .collect();
    let count = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), count);
}

#[test]
fn crooked_data_is_refused_and_never_a_crash() {
    let icons = sample::icons();
    let good = sample::buttons(true);
    let look = keys(&[(Control::A, "Space"), (Control::B, "Q")]);
    for cut in 0..good.len() {
        let mut short = good[..cut].to_vec();
        assert!(!is_icon_movie(&short, &icons), "{cut}");
        if cut >= 8 {
            short[4..8].copy_from_slice(&(cut as u32).to_le_bytes());
            assert!(!is_icon_movie(&short, &icons), "{cut}");
        }
    }
    // Every byte wrong once, in three ways. What still counts as the movie must come out as one.
    for (at, &byte) in good.iter().enumerate() {
        for wrong in [byte ^ 0xFF, byte ^ 1, 0x3F] {
            let mut bad = good.clone();
            bad[at] = wrong;
            let _ = describe(&bad, &icons);
            if at % 41 == 0 && let Ok(new) = redraw(&bad, &icons, &look) {
                assert!(is_icon_movie(&new, &icons), "{at}");
            }
        }
    }
}

#[test]
fn moving_and_masking_pictures_are_left_alone() {
    let square = |id| sample::shape(id, &[[9, 9, 9, 255]], &[sample::lines(&[(0, 0), (90, 0), (90, 90), (0, 90)], [0, 1])]);
    let sprite = |tags: &[Vec<u8>]| {
        let movie = sample::movie(&[square(1), square(2), sample::sprite(3, 1, tags), sample::show()]);
        Movie::read(&movie).unwrap().sprite(3).map(|s| s.layers.iter().map(|l| l.depth).collect::<Vec<_>>())
    };
    let one = sample::place(7, 1, (0, 0));
    assert_eq!(sprite(&[one.clone(), sample::place(4, 2, (5, 5)), sample::show()]), Some(vec![4, 7]));
    assert_eq!(sprite(&[one.clone(), sample::show(), sample::place(8, 2, (0, 0))]), None);
    assert_eq!(sprite(&[one.clone(), sample::place(7, 2, (0, 0))]), None);
    assert_eq!(sprite(&[one.clone(), tag(28, &[7, 0]), sample::show()]), None);
    // Masking (0x40), a character that is not there, and a sprite in a sprite.
    assert_eq!(sprite(&[tag(26, &[2 | 0x40, 1, 0, 1, 0, 9, 0])]), None);
    assert_eq!(sprite(&[sample::place(1, 77, (0, 0))]), None);
    assert_eq!(sprite(&[sample::place(1, 3, (0, 0))]), None);
    assert_eq!(sprite(&[]), None);
    // The oldest and the newest way to place.
    assert_eq!(sprite(&[tag(4, &[1, 0, 5, 0, 0]), tag(70, &[2, 0, 6, 0, 2, 0])]), Some(vec![5, 6]));
    assert_eq!(sprite(&[tag(70, &[2, 1, 6, 0, 2, 0])]), None);
}

#[test]
fn a_tint_counts_for_the_colours_a_sign_gets() {
    let one = sample::shape(1, &[[200, 100, 0, 255]], &[sample::lines(&[(0, 0), (90, 0), (90, 90), (0, 90)], [0, 1])]);
    // Ten bits a number: the three colours times 128 of 256, alpha times 256, then plus 0, 0, 40 and 0.
    let bits = "11".to_owned() + "1010" + &"0010000000".repeat(3) + "0100000000" + "0000000000" + "0000000000" + "0000101000" + "0000000000";
    let bytes = bits.as_bytes().chunks(8).map(|c| c.iter().enumerate().map(|(n, b)| (b - b'0') << (7 - n)).sum::<u8>());
    let place = tag(26, &[2 | 8, 1, 0, 1, 0].into_iter().chain(bytes).collect::<Vec<_>>());
    let movie = sample::movie(&[one, sample::sprite(3, 1, &[place, sample::show()]), sample::show()]);
    assert_eq!(Movie::read(&movie).unwrap().sprite(3).unwrap().layers[0].shape.fills, [[100, 50, 40, 255]]);
}

#[test]
fn an_outline_covers_exactly_what_its_drawing_covers() {
    let key = |name: &str| draw::key(name, 1.1).unwrap();
    let mut inks = Vec::new();
    for picture in "ABCDEGKMQRS8&".chars().filter_map(|c| draw::key(&c.to_string(), 1.0)).chain([key("Shift"), key("Left mouse")]) {
        inks.extend([picture.base, Some(picture.sign), Some(picture.edge)].into_iter().flatten());
    }
    for control in [Control::B, Control::Lt, Control::View, Control::Menu] {
        let picture = draw::playstation(control, 1.0).unwrap();
        inks.extend([picture.base, Some(picture.sign)].into_iter().flatten());
    }
    for ink in inks {
        let outlines = ink.outlines(0, 1000.0, [0.0; 2]);
        if outlines.is_empty() {
            continue;
        }
        let shape = Shape::read(&write(1, &[[7; 4]], &outlines, true).unwrap(), 3).unwrap();
        assert_eq!(shape.fills_right(), Some(true));
        let shapes = [shape];
        for n in 0..70 * 60 {
            let (x, y) = (f64::from(n % 70 - 35) / 50.0 + 0.0031, f64::from(n / 70 - 30) / 50.0 + 0.0017);
            let depth = ink.distance([x, y]);
            if depth.abs() > 0.006 {
                assert_eq!(at(&shapes, x * 1000.0, y * 1000.0).is_some(), depth < 0.0, "{x} {y} {ink:?}");
            }
        }
    }
}

#[test]
fn every_letter_and_every_named_key_has_a_drawing_that_stays_on_its_cap() {
    let single = ('A'..='Z').chain('0'..='9').chain("-+=/\\[].,;'`#".chars()).map(String::from);
    let named = [
        "Space", "Shift", "Enter", "Tab", "Esc", "Ctrl", "Alt", "Backspace", "Up", "Down", "Left", "Right", "Left mouse",
        "Right mouse", "Middle mouse", "Caps lock", "F10", "q", "Home",
    ];
    for name in single.chain(named.map(String::from)) {
        let key = draw::key(&name, 1.1).unwrap_or_else(|| panic!("{name}"));
        let room = |ink: &draw::Ink| {
            let all = ink.outlines(0, 1000.0, [0.0; 2]);
            assert!(!all.is_empty(), "{name}");
            let points = all.iter().flat_map(|o| o.corners.clone());
            points.fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |r, (x, y)| {
                [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)]
            })
        };
        let (cap, sign) = (room(key.base.as_ref().unwrap()), room(&key.sign));
        assert!(sign[0] > cap[0] + 40 && sign[1] > cap[1] + 40, "{name} {sign:?} {cap:?}");
        assert!(sign[2] < cap[2] - 40 && sign[3] < cap[3] - 40, "{name} {sign:?} {cap:?}");
        // Above the key's front, so the two never meet.
        assert!(name.ends_with("mouse") || sign[3] < 315, "{name} {sign:?}");
    }
    assert!(draw::key("", 1.0).is_none());
    assert!(draw::key(" ", 1.0).is_none());
}
