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
    let caps = key_caps_with(&movie, &glyph, &Keys::Fixed, &larp_core::keyboard::Printed::US).unwrap();
    // The same drawing from the code before this change (`key_caps` with
    // these inputs: the stand-in pad's keys).
    assert_eq!((caps.len(), fnv(&caps)), KEY_CAPS_BEFORE);
}

/// Measured with `key_caps` on `main` before this change (unchanged inputs;
/// `main` at cdbdb3b8, with its split multi-key caps).
const KEY_CAPS_BEFORE: (usize, u64) = (9947, 0x880F_0368_042D_4694);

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
    assert_eq!(keys.labels(&[C::A], &larp_core::keyboard::Printed::US), Some(vec!["Space"]));
    assert_eq!(
        keys.labels(&[C::LeftStickLeft, C::LeftStickRight], &larp_core::keyboard::Printed::US),
        Some(vec!["A", "D"])
    );
    // B has no native key: its icon keeps the pad picture, whatever the
    // stand-in pad or controls.ini would give it.
    assert_eq!(keys.labels(&[C::B], &larp_core::keyboard::Printed::US), None);
    // A group icon needs every control's key.
    assert_eq!(keys.labels(&[C::LeftStickUp, C::LeftStickLeft], &larp_core::keyboard::Printed::US), None);

    let movie = icon_movie(&known_icons());
    let native = key_caps_with(&movie, &glyph, &keys, &larp_core::keyboard::Printed::US).unwrap();
    let fixed = key_caps_with(&movie, &glyph, &Keys::Fixed, &larp_core::keyboard::Printed::US).unwrap();
    assert_ne!(native, fixed);
    // Only the icons of A, Menu and the stick's left / right pair are drawn.
    let drawn: Vec<u32> = known_icons()
        .into_iter()
        .filter(|(number, _)| keys.labels(controls(*number).unwrap(), &larp_core::keyboard::Printed::US).is_some())
        .map(|(number, _)| number)
        .collect();
    assert_eq!(drawn, [14, 15, 19, 30, 38]);
}

#[test]
fn native_keys_with_no_key_draw_nothing() {
    let movie = icon_movie(&known_icons());
    assert_eq!(
        key_caps_with(&movie, &glyph, &Keys::Native(1, Vec::new()), &larp_core::keyboard::Printed::US),
        Err(super::Refusal::NothingDrawn)
    );
}

#[test]
fn mouse_buttons_and_the_wheel_have_caps_of_their_own() {
    assert_eq!(cap_label(Cap::Key(0x01), &larp_core::keyboard::Printed::US), Some("LMB"));
    assert_eq!(cap_label(Cap::Key(0x02), &larp_core::keyboard::Printed::US), Some("RMB"));
    assert_eq!(cap_label(Cap::Key(0x04), &larp_core::keyboard::Printed::US), Some("MMB"));
    assert_eq!(cap_label(Cap::Key(0x05), &larp_core::keyboard::Printed::US), Some("M4"));
    assert_eq!(cap_label(Cap::WheelUp, &larp_core::keyboard::Printed::US), Some("MW\u{2191}"));
    assert_eq!(cap_label(Cap::WheelDown, &larp_core::keyboard::Printed::US), Some("MW\u{2193}"));
    // A key with no label (a numpad key, F13) leaves its icon alone.
    assert_eq!(cap_label(Cap::Key(0x68), &larp_core::keyboard::Printed::US), None);
    assert_eq!(cap_label(Cap::Key(0x7C), &larp_core::keyboard::Printed::US), None);
}

#[test]
fn without_a_source_the_keys_are_the_fixed_ones() {
    // No test sets the source (it is set once, by the app, in native mode).
    assert_eq!(Keys::current(), Keys::Fixed);
    assert_eq!(Keys::Fixed.generation(), 0);
}

/// French AZERTY at the places the stand-in pad and the defaults use.
fn azerty() -> larp_core::keyboard::Printed {
    larp_core::keyboard::Printed::read(|scan| match scan {
        0x10 => (u32::from(b'A'), u32::from('a')),
        0x11 => (u32::from(b'Z'), u32::from('z')),
        0x1E => (u32::from(b'Q'), u32::from('q')),
        0x2C => (u32::from(b'W'), u32::from('w')),
        0x1F => (u32::from(b'S'), u32::from('s')),
        0x20 => (u32::from(b'D'), u32::from('d')),
        0x1A => (0xDD, 0x8000_005E),
        0x1B => (0xBA, u32::from('$')),
        _ => (0, 0),
    })
}

#[test]
fn caps_name_each_key_as_the_players_layout_prints_it() {
    let azerty = azerty();
    // The stand-in pad's forward and left (W and A by place) read Z and Q.
    assert_eq!(
        super::labels_for(None, &[C::LeftStickUp, C::LeftStickLeft], &azerty),
        Some(vec!["Z", "Q"])
    );
    // Native keys too, punctuation included: the indicators' places print ^ and $.
    let keys = Keys::Native(
        2,
        vec![(C::LeftStickUp, Cap::Key(b'W')), (C::LeftShoulder, Cap::Key(0xDB)), (C::RightShoulder, Cap::Key(0xDD))],
    );
    assert_eq!(keys.labels(&[C::LeftStickUp], &azerty), Some(vec!["Z"]));
    assert_eq!(keys.labels(&[C::LeftShoulder, C::RightShoulder], &azerty), Some(vec!["^", "$"]));
    // A place the layout prints nothing at keeps the pad picture.
    assert_eq!(keys.labels(&[C::LeftShoulder], &larp_core::keyboard::Printed::read(|_| (0, 0))), None);
    // The same keys draw differently under the two layouts.
    let movie = icon_movie(&known_icons());
    assert_ne!(
        key_caps_with(&movie, &glyph, &keys, &azerty).unwrap(),
        key_caps_with(&movie, &glyph, &keys, &larp_core::keyboard::Printed::US).unwrap()
    );
}

#[test]
fn a_new_layout_changes_the_layouts_number_and_the_same_one_does_not() {
    // Pure: the shared layout is left alone (the hook's tests draw with it).
    let us = super::Layout::default();
    let french = super::next_layout(&us, azerty()).unwrap();
    assert_eq!((french.generation, &french.printed), (1, &azerty()));
    assert!(super::next_layout(&french, azerty()).is_none());
    assert!(super::next_layout(&us, larp_core::keyboard::Printed::US).is_none());
    let back = super::next_layout(&french, larp_core::keyboard::Printed::US).unwrap();
    assert_eq!(back.generation, 2);
    // A drawing is kept under the keys' and the layout's numbers together.
    let keys = Keys::Native(5, Vec::new());
    assert_ne!(super::Generation::of(&keys, &us), super::Generation::of(&keys, &french));
}

#[test]
fn native_mouse_buttons_and_key_groups_get_the_split_and_mouse_pictures() {
    use super::mouse_icons::MouseButton;
    use super::{MultiLayout, SlotInput};
    let us = &larp_core::keyboard::Printed::US;
    let keys = Keys::Native(
        3,
        vec![
            (C::RightTrigger, Cap::Key(0x01)),
            (C::LeftTrigger, Cap::Key(0x02)),
            (C::LeftStickUp, Cap::Key(b'W')),
            (C::LeftStickLeft, Cap::Key(b'A')),
            (C::LeftStickDown, Cap::Key(b'S')),
            (C::LeftStickRight, Cap::Key(b'D')),
            (C::Up, Cap::WheelUp),
            (C::Down, Cap::WheelDown),
        ],
    );
    let source = keys.source();
    // A trigger on a mouse button draws the mouse, as bound keys do.
    assert_eq!(source.mouse_button(&[C::RightTrigger], us), Some(MouseButton::Left));
    assert_eq!(source.mouse_button(&[C::Up], us), None);
    // The stick's four keys are four caps, not one "WASD" label.
    assert_eq!(
        source.multi_layout(controls(17).unwrap(), us),
        Some(MultiLayout::FourWay {
            up: SlotInput::Key("W"),
            left: SlotInput::Key("A"),
            down: SlotInput::Key("S"),
            right: SlotInput::Key("D"),
        })
    );
    // The wheel's notches stay text caps in a split icon.
    assert_eq!(
        source.multi_layout(&[C::Up, C::Down], us),
        Some(MultiLayout::Vertical2([SlotInput::Key("MW\u{2191}"), SlotInput::Key("MW\u{2193}")]))
    );
    // Only bound keys leave a direction empty on purpose: no mouse-move picture.
    assert_eq!(source.mouse_move(&[C::RightStickUp]), None);
    let movie = icon_movie(&known_icons());
    assert!(key_caps_with(&movie, &glyph, &keys, us).is_ok());
}
