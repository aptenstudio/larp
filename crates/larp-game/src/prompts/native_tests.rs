//! The native controls' key caps ([`Keys::Native`]), and the fixed keys'
//! drawing checked against its output before the native keys came in (the
//! PlayStation drawing's code is not touched by them).

use larp_core::pad::PadControl as C;
use larp_formats::gfx::{Contour, Edge};

use super::fixtures::{icon_movie, known_icons};
use super::{Cap, Glyph, Keys, cap_label, controls, key_caps_with};

/// A glyph whose width tells the characters apart, so that a drawing
/// changes with its labels.
fn glyph(character: char) -> Option<Glyph> {
    let width = 0.2 + f64::from(u32::from(character) % 23) * 0.02;
    Some(Glyph {
        contours: vec![Contour {
            start: [0.0, 0.0],
            edges: [[0.0, 0.5], [width, 0.5], [width, 0.0], [0.0, 0.0]]
                .map(Edge::Line)
                .to_vec(),
        }],
        advance_ems: width + 0.1,
    })
}

/// FNV-1a, 64 bits.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    })
}

#[test]
fn fixed_keys_draw_what_they_drew_before_native_keys() {
    let movie = icon_movie(&known_icons());
    let caps = key_caps_with(&movie, &glyph, &Keys::Fixed).unwrap();
    // The same drawing from the code before this change (`key_caps` with
    // these inputs: the stand-in pad's keys).
    assert_eq!((caps.len(), fnv(&caps)), KEY_CAPS_BEFORE);
}

/// Measured with `key_caps` on `main` before this change (unchanged inputs).
const KEY_CAPS_BEFORE: (usize, u64) = (8859, 0x615E_94FA_2CC7_D295);

#[test]
fn native_keys_label_the_caps_and_a_control_without_one_keeps_its_picture() {
    let keys = Keys::Native(
        7,
        vec![
            (C::A, Cap::Key(b' ')),
            (C::Menu, Cap::Key(0x1B)),
            (C::LeftStickLeft, Cap::Key(b'A')),
            (C::LeftStickRight, Cap::Key(b'D')),
        ],
    );
    assert_eq!(keys.generation(), 7);
    assert_eq!(keys.labels(&[C::A]), Some(vec!["Space"]));
    assert_eq!(
        keys.labels(&[C::LeftStickLeft, C::LeftStickRight]),
        Some(vec!["A", "D"])
    );
    // B has no native key: its icon keeps the pad picture, whatever the
    // stand-in pad or controls.ini would give it.
    assert_eq!(keys.labels(&[C::B]), None);
    // A group icon needs every control's key.
    assert_eq!(keys.labels(&[C::LeftStickUp, C::LeftStickLeft]), None);

    let movie = icon_movie(&known_icons());
    let native = key_caps_with(&movie, &glyph, &keys).unwrap();
    let fixed = key_caps_with(&movie, &glyph, &Keys::Fixed).unwrap();
    assert_ne!(native, fixed);
    // Only the icons of A, Menu and the stick's left / right pair are drawn.
    let drawn: Vec<u32> = known_icons()
        .into_iter()
        .filter(|(number, _)| keys.labels(controls(*number).unwrap()).is_some())
        .map(|(number, _)| number)
        .collect();
    assert_eq!(drawn, [14, 15, 19, 30, 38]);
}

#[test]
fn native_keys_with_no_key_draw_nothing() {
    let movie = icon_movie(&known_icons());
    assert_eq!(
        key_caps_with(&movie, &glyph, &Keys::Native(1, Vec::new())),
        Err(super::Refusal::NothingDrawn)
    );
}

#[test]
fn mouse_buttons_and_the_wheel_have_caps_of_their_own() {
    assert_eq!(cap_label(Cap::Key(0x01)), Some("LMB"));
    assert_eq!(cap_label(Cap::Key(0x02)), Some("RMB"));
    assert_eq!(cap_label(Cap::Key(0x04)), Some("MMB"));
    assert_eq!(cap_label(Cap::Key(0x05)), Some("M4"));
    assert_eq!(cap_label(Cap::WheelUp), Some("MW\u{2191}"));
    assert_eq!(cap_label(Cap::WheelDown), Some("MW\u{2193}"));
    // A key with no label (a numpad key, F13) leaves its icon alone.
    assert_eq!(cap_label(Cap::Key(0x68)), None);
    assert_eq!(cap_label(Cap::Key(0x7C)), None);
}

#[test]
fn without_a_source_the_keys_are_the_fixed_ones() {
    // No test sets the source (it is set once, by the app, in native mode).
    assert_eq!(Keys::current(), Keys::Fixed);
    assert_eq!(Keys::Fixed.generation(), 0);
}
