use larp_core::pad::PadControl as C;

use super::*;
use crate::controls::keys::{WHEEL_UP, key_code};

fn default_file() -> Config {
    let (c, notes) = Config::parse(crate::controls::DEFAULT_INI);
    assert!(notes.is_empty(), "{notes:?}");
    c
}

fn file(text: &str) -> Config {
    let (c, notes) = Config::parse(text);
    assert!(notes.is_empty(), "{notes:?}");
    c
}

fn key(name: &str) -> Option<u16> {
    Some(key_code(name).unwrap())
}

/// [`key_for`] by the control's name.
fn k(c: &Config, state: &str, name: &str) -> Option<u16> {
    let &(_, pad, _) = BUTTONS.iter().find(|b| b.2 == name).unwrap();
    key_for(c, state, pad, name)
}

// Ported from truekeys' `default_bindings_give_pc_keys_per_state`, against
// larp's default file (truekeys' bindings).
#[test]
fn default_bindings_give_pc_keys_per_state() {
    let c = default_file();
    assert_eq!(k(&c, "foot", "A"), key("Space"));
    assert_eq!(k(&c, "foot", "LS_UP"), key("W"));
    assert_eq!(k(&c, "foot", "RT"), key("Mouse1"));
    assert_eq!(k(&c, "car", "RT"), key("W"));
    assert_eq!(k(&c, "car", "Y"), key("F"));
    assert_eq!(k(&c, "menu", "A"), key("Enter"));
    assert_eq!(k(&c, "menu", "B"), key("LCtrl"));
    assert_eq!(k(&c, "menu", "X"), key("R"));
    assert_eq!(k(&c, "menu", "LB"), key("Q"));
    assert_eq!(k(&c, "menu", "RB"), key("E"));
    assert_eq!(k(&c, "foot", "LB"), key("Tab"));
    assert_eq!(k(&c, "foot", "RB"), key("Q"));
    let a = |state: &str, action: &str| key_for_action(&c, state, action);
    assert_eq!(a("foot", "GAME_MENU_CANCEL"), key("LCtrl"));
    assert_eq!(a("foot", "GAME_MENU_ACCEPT"), key("Enter"));
    assert_eq!(a("foot", "HUD_QUICK_SELECT_NEXT_WHEEL"), key("Mouse2"));
    assert_eq!(a("foot", "HUD_QUICK_SELECT_QUICK_USE_SECONDARY"), key("F"));
    assert_eq!(a("foot", "PHONE"), key("N"));
    assert_eq!(a("foot", "MOVE_UD"), None);
    assert_eq!(a("foot", "NOT_AN_ACTION"), None);
}

// Ported from truekeys' `a_vehicle_action_has_its_key_from_another_state`
// (larp has no "any state" lookup: the vehicle's own state gives it).
#[test]
fn a_vehicle_action_has_its_key_in_a_vehicle_only() {
    let c = default_file();
    assert_eq!(key_for_action(&c, "foot", "VEH_ACCELERATE"), None);
    assert_eq!(key_for_action(&c, "car", "VEH_ACCELERATE"), Some(0x57));
}

#[test]
fn the_key_follows_the_section_chain() {
    let c = file(
        "[vehicle]
H = VEH_EXIT
[car : vehicle]
[boat : vehicle]
J = VEH_EXIT
",
    );
    // A state without a binding of its own asks its parent; its own wins.
    assert_eq!(k(&c, "car", "Y"), key("H"));
    assert_eq!(k(&c, "boat", "Y"), key("J"));
    // A vehicle state without a section uses [vehicle].
    assert_eq!(k(&c, "heli", "Y"), key("H"));
    assert_eq!(k(&c, "foot", "Y"), None);
    // `Key =` in a child hides the parent's binding of that key.
    let hidden = file(
        "[vehicle]
H = VEH_EXIT
[car : vehicle]
H =
",
    );
    assert_eq!(k(&hidden, "car", "Y"), None);
}

#[test]
fn a_pad_key_wins_over_the_primary_action() {
    let c = file(
        "[foot]
U = pad:A
Space = JUMP
",
    );
    assert_eq!(k(&c, "foot", "A"), key("U"));
}

#[test]
fn the_aim_and_wheel_layers_are_asked_after_the_state() {
    let c = file(
        "[foot]
R = RELOAD
[aim : -]
X = SWITCH_SHOULDER
[wheel : -]
Q = HUD_QUICK_SELECT_PREV_ITEM
",
    );
    assert_eq!(key_for_action(&c, "foot", "RELOAD"), key("R"));
    assert_eq!(key_for_action(&c, "foot", "SWITCH_SHOULDER"), key("X"));
    assert_eq!(
        key_for_action(&c, "foot", "HUD_QUICK_SELECT_PREV_ITEM"),
        key("Q")
    );
    // [aim] is a foot layer only.
    assert_eq!(key_for_action(&c, "car", "SWITCH_SHOULDER"), None);
}

#[test]
fn a_rebind_changes_the_key() {
    let before = file("[foot]\nSpace = JUMP\n");
    let after = file("[foot]\nJ = JUMP\n");
    assert_eq!(k(&before, "foot", "A"), key("Space"));
    assert_eq!(k(&after, "foot", "A"), key("J"));
    assert_eq!(key_for_control(&before, C::A), key("Space"));
    assert_eq!(key_for_control(&after, C::A), key("J"));
}

#[test]
fn a_spare_native_key_shows_the_key_that_presses_it() {
    let c = file(
        "[native]
F13 = FRONTEND_LB
[menu : -]
Q = key:F13
",
    );
    assert_eq!(key_for_action(&c, "menu", "FRONTEND_LB"), key("Q"));
    // Nothing presses it on foot: no key (F13 is on no keyboard).
    assert_eq!(key_for_action(&c, "foot", "FRONTEND_LB"), None);
}

#[test]
fn the_wheel_and_the_middle_button_are_the_last_choice() {
    let c = file(
        "[foot]
WheelUp = JUMP
Mouse3 = JUMP
K = JUMP
",
    );
    assert_eq!(k(&c, "foot", "A"), key("K"));
    let only_wheel = file("[foot]\nWheelUp = JUMP\n");
    assert_eq!(k(&only_wheel, "foot", "A"), Some(WHEEL_UP));
}

#[test]
fn a_control_shows_a_key_only_when_it_does_the_job_in_every_state() {
    let c = default_file();
    let shown: Vec<(C, Option<String>)> = BUTTONS
        .iter()
        .map(|&(control, _, _)| {
            (
                control,
                key_for_control(&c, control).map(crate::controls::keys::key_name),
            )
        })
        .filter(|(_, key)| key.is_some())
        .collect();
    let named = |n: &str| Some(n.to_owned());
    assert_eq!(
        shown,
        [
            (C::A, named("Space")),
            (C::Menu, named("Esc")),
            (C::View, named("M")),
            (C::Up, named("Up")),
            (C::Left, named("Left")),
            (C::Right, named("Right")),
            (C::LeftStickLeft, named("A")),
            (C::LeftStickRight, named("D")),
        ]
    );
    // Left click fires on foot and W accelerates in a car: neither is drawn
    // for RT. Space jumps on foot and, as an alias of Enter, accepts in
    // menus: it is drawn for A.
    assert_eq!(key_for_control(&c, C::RightTrigger), None);
    assert!(does(&c, "menu", 0x20, Pad::Button(0x6), "A"));
    assert!(!does(&c, "car", 0x01, Pad::RightTrigger, "RT"));
}

#[test]
fn states_without_a_key_do_not_block_one() {
    // Only foot binds it: the key is the control's.
    let c = file("[foot]\nU = pad:LB\n");
    assert_eq!(key_for_control(&c, C::LeftShoulder), key("U"));
    // Two states with different keys for it: none.
    let two = file("[foot]\nU = pad:LB\n[car]\nI = pad:LB\n");
    assert_eq!(key_for_control(&two, C::LeftShoulder), None);
    // The same key in both, by different means: shown.
    let same = file("[native]\nU = OPEN_WHEEL_MENU\n[car]\nU = pad:LB\n");
    assert_eq!(key_for_control(&same, C::LeftShoulder), key("U"));
    // Nothing bound: none.
    assert_eq!(key_for_control(&file(""), C::LeftShoulder), None);
}
