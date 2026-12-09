use larp_core::pad::PadControl as C;
use larp_game::prompts::Cap;

use super::*;
use crate::controls::tick::Loaded;

fn loaded(text: &str) -> Loaded {
    let (cfg, notes) = Config::parse(text);
    assert!(notes.is_empty(), "{notes:?}");
    Loaded::new(1, cfg, |_| None)
}

#[test]
fn key_codes_become_caps() {
    assert_eq!(cap(0x20), Some(Cap::Key(0x20)));
    assert_eq!(cap(0x01), Some(Cap::Key(0x01)));
    assert_eq!(cap(WHEEL_UP), Some(Cap::WheelUp));
    assert_eq!(cap(WHEEL_DOWN), Some(Cap::WheelDown));
    assert_eq!(cap(0x1FF), None);
}

#[test]
fn the_default_file_gives_caps_for_the_controls_with_one_key() {
    let (cfg, _) = Config::parse(crate::controls::DEFAULT_INI);
    let caps = caps_for(&cfg);
    assert_eq!(
        caps,
        [
            (C::A, Cap::Key(0x20)),
            (C::Menu, Cap::Key(0x1B)),
            (C::View, Cap::Key(b'M')),
            (C::Up, Cap::Key(0x26)),
            (C::Left, Cap::Key(0x25)),
            (C::Right, Cap::Key(0x27)),
            (C::LeftStickLeft, Cap::Key(b'A')),
            (C::LeftStickRight, Cap::Key(b'D')),
        ]
    );
}

#[test]
fn the_native_keys_are_the_start_up_ones_or_none_when_the_pass_gave_up() {
    // What the title was given at start-up (this test's process: the first
    // caller sets it; every test here gives the same).
    remember_native(&[("JUMP".to_owned(), 0x20)]);
    // A later save moved JUMP to J in [native]: the title still has Space.
    let later = loaded("[native]\nJ = JUMP\n");
    let cfg = as_bound(&later, LIVE);
    assert_eq!(cfg.keybind, [("JUMP".to_owned(), 0x20)]);
    assert_eq!(caps_for(&cfg).first(), Some(&(C::A, Cap::Key(0x20))));
    assert_eq!(as_bound(&later, PENDING).keybind, cfg.keybind);
    // The pass gave up: [native] keys do nothing, and show nothing.
    let gave_up = as_bound(&later, GAVE_UP);
    assert!(gave_up.keybind.is_empty());
    assert!(
        caps_for(&gave_up)
            .iter()
            .all(|(control, _)| *control != C::A)
    );
}

#[test]
fn the_binder_state_is_published() {
    publish_binder(false, false);
    assert_eq!(BINDER.load(Ordering::Relaxed), PENDING);
    publish_binder(true, false);
    assert_eq!(BINDER.load(Ordering::Relaxed), LIVE);
    publish_binder(false, true);
    assert_eq!(BINDER.load(Ordering::Relaxed), GAVE_UP);
    publish_binder(false, false);
}

#[test]
fn without_the_native_controls_in_there_are_no_native_caps() {
    // The prompts then show what they showed before: controls.ini's keys in
    // `mnk` (native falls back to it), the stand-in pad's otherwise.
    assert!(!crate::controls::installed());
    assert_eq!(caps(), None);
}
