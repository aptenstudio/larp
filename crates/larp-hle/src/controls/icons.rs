//! Ported from truekeys (crates/runtime/src/icons.rs, MIT, Copyright (c) 2026
//! the truekeys contributors, github.com/FiveNine/truekeys @ af58f67). The
//! licence is in `super`. larp's changes: the table is keyed by larp's
//! [`PadControl`] (the prompts' controls) instead of icon numbers of a
//! movie of truekeys' own, it names the right stick's directions too (only
//! a `pad:RS_*` key shows for them), section chains are [`Chain`]s, and the
//! keycap numbering, the layer helpers and the "any state" lookup are left
//! out: they serve truekeys' per-prompt hooks, which larp does not place
//! (see [`super::prompts`]).
//!
//! Which key the bindings give the action a prompt is about: for a pad
//! control in a state, a key that presses that pad input (`pad:A`), else
//! the key bound to what the control mostly does in that state
//! ([`primary`]). Pure.

use larp_core::pad::PadControl;

use super::chain::Chain;
use super::config::{Config, What};
use super::keys::{Pad, WHEEL_DOWN, WHEEL_UP};

/// Each prompt control: its pad input and its name in [`primary`].
pub const BUTTONS: &[(PadControl, Pad, &str)] = {
    use PadControl as C;
    &[
        (C::A, Pad::Button(0x6), "A"),
        (C::B, Pad::Button(0x5), "B"),
        (C::X, Pad::Button(0x7), "X"),
        (C::Y, Pad::Button(0x4), "Y"),
        (C::LeftShoulder, Pad::Button(0x2), "LB"),
        (C::RightShoulder, Pad::Button(0x3), "RB"),
        (C::LeftTrigger, Pad::LeftTrigger, "LT"),
        (C::RightTrigger, Pad::RightTrigger, "RT"),
        (C::Menu, Pad::Button(0xB), "MENU"),
        (C::View, Pad::Button(0x8), "VIEW"),
        (C::LeftStick, Pad::Button(0x9), "LS"),
        (C::RightStick, Pad::Button(0xA), "RS"),
        (C::Up, Pad::Button(0xC), "UP"),
        (C::Down, Pad::Button(0xE), "DOWN"),
        (C::Left, Pad::Button(0xF), "LEFT"),
        (C::Right, Pad::Button(0xD), "RIGHT"),
        (C::LeftStickUp, Pad::LeftStick(0.0, -1.0), "LS_UP"),
        (C::LeftStickDown, Pad::LeftStick(0.0, 1.0), "LS_DOWN"),
        (C::LeftStickLeft, Pad::LeftStick(-1.0, 0.0), "LS_LEFT"),
        (C::LeftStickRight, Pad::LeftStick(1.0, 0.0), "LS_RIGHT"),
        (C::RightStickUp, Pad::RightStick(0.0, -1.0), "RS_UP"),
        (C::RightStickDown, Pad::RightStick(0.0, 1.0), "RS_DOWN"),
        (C::RightStickLeft, Pad::RightStick(-1.0, 0.0), "RS_LEFT"),
        (C::RightStickRight, Pad::RightStick(1.0, 0.0), "RS_RIGHT"),
    ]
};

/// What a button mostly does in `state` (the actions to look for, in order).
pub fn primary(state: &str, button: &str) -> &'static [&'static str] {
    let family = match state {
        "foot" | "menu" | "heli" | "plane" | "bicycle" => state,
        _ => "vehicle",
    };
    match (family, button) {
        ("foot", "A") => &["JUMP"],
        ("foot", "B") => &["DUCK", "CONTEXT_B"],
        ("foot", "X") => &["RELOAD", "MELEE_ATTACK"],
        ("foot", "Y") => &["ENTER", "CONTEXT_Y"],
        ("foot", "LB") => &["OPEN_WHEEL_MENU"],
        ("foot", "RB") => &["COVER"],
        ("foot", "LT") => &["AIM"],
        ("foot", "RT") => &["ATTACK"],
        ("foot", "LS") => &["SPRINT"],
        ("foot", "RS") => &["LOOK_BEHIND"],
        ("foot", "DOWN") => &["SELECT_RADAR_MODE"],
        ("foot", "LS_UP") => &["MOVE_UP_ONLY"],
        ("foot", "LS_DOWN") => &["MOVE_DOWN_ONLY"],
        ("foot", "LS_LEFT") => &["MOVE_LEFT_ONLY"],
        ("foot", "LS_RIGHT") => &["MOVE_RIGHT_ONLY"],
        ("menu", "A") => &["FRONTEND_ACCEPT"],
        ("menu", "B") => &["FRONTEND_CANCEL"],
        ("menu", "X") => &["FRONTEND_X"],
        ("menu", "Y") => &["FRONTEND_Y"],
        ("menu", "LB") => &["FRONTEND_LB"],
        ("menu", "RB") => &["FRONTEND_RB"],
        ("menu", "LT") => &["FRONTEND_LT"],
        ("menu", "RT") => &["FRONTEND_RT"],
        ("menu", "LS") => &["FRONTEND_LS"],
        ("menu", "RS") => &["FRONTEND_RS"],
        ("menu", "LS_UP") => &["FRONTEND_NAV_UP"],
        ("menu", "LS_DOWN") => &["FRONTEND_NAV_DOWN"],
        ("menu", "LS_LEFT") => &["FRONTEND_NAV_LEFT"],
        ("menu", "LS_RIGHT") => &["FRONTEND_NAV_RIGHT"],
        ("vehicle", "A") => &["VEH_HANDBRAKE"],
        ("vehicle", "B") => &["VEH_DUCK", "VEH_CAR_BOOST"],
        ("vehicle", "X") => &["VEHICLE_MELEE"],
        ("vehicle", "Y") => &["VEH_EXIT"],
        ("vehicle", "RB") => &["VEH_ATTACK", "VEH_CAR_ATTACK"],
        ("vehicle", "LT") => &["VEH_BRAKE", "VEH_CAR_BRAKE"],
        ("vehicle", "RT") => &["VEH_ACCELERATE", "VEH_CAR_ACCELERATE"],
        ("vehicle", "LS") => &["VEH_HORN"],
        ("vehicle", "RS") => &["LOOK_BEHIND"],
        ("vehicle", "LS_UP") => &["VEH_MOVE_UP_ONLY"],
        ("vehicle", "LS_DOWN") => &["VEH_MOVE_DOWN_ONLY"],
        ("vehicle", "LS_LEFT") => &["VEH_MOVE_LEFT_ONLY", "VEH_CAR_TURN_LEFT_ONLY"],
        ("vehicle", "LS_RIGHT") => &["VEH_MOVE_RIGHT_ONLY", "VEH_CAR_TURN_RIGHT_ONLY"],
        ("bicycle", "A") => &["VEH_PUSHBIKE_SPRINT"],
        ("bicycle", "B") => &["VEH_PUSHBIKE_JUMP"],
        ("bicycle", "Y") => &["VEH_EXIT"],
        ("bicycle", "LT") => &["VEH_PUSHBIKE_FRONT_BRAKE", "VEH_PUSHBIKE_REAR_BRAKE"],
        ("bicycle", "RT") => &["VEH_PUSHBIKE_PEDAL"],
        ("bicycle", "LS") => &["VEH_PUSHBIKE_BELL"],
        ("bicycle", "RS") => &["LOOK_BEHIND"],
        ("heli", "X") => &["VEH_FLY_YAW_LEFT"],
        ("heli", "B") => &["VEH_FLY_YAW_RIGHT"],
        ("heli", "Y") => &["VEH_EXIT"],
        ("heli", "LT") => &["VEH_FLY_THROTTLE_DOWN"],
        ("heli", "RT") => &["VEH_FLY_THROTTLE_UP"],
        ("heli", "RB") => &["VEH_FLY_ATTACK"],
        ("plane", "X") => &["VEH_PLANE_YAW_LEFT", "VEH_FLY_YAW_LEFT"],
        ("plane", "B") => &["VEH_PLANE_YAW_RIGHT", "VEH_FLY_YAW_RIGHT"],
        ("plane", "Y") => &["VEH_EXIT"],
        ("plane", "LT") => &["VEH_PLANE_THROTTLE_DOWN", "VEH_FLY_THROTTLE_DOWN"],
        ("plane", "RT") => &["VEH_PLANE_THROTTLE_UP", "VEH_FLY_THROTTLE_UP"],
        ("plane", "RB") => &["VEH_PLANE_ATTACK", "VEH_FLY_ATTACK"],
        (_, "UP") => &["FRONTEND_UP"],
        (_, "DOWN") => &["FRONTEND_DOWN"],
        (_, "LEFT") => &["FRONTEND_LEFT"],
        (_, "RIGHT") => &["FRONTEND_RIGHT"],
        (_, "MENU") => &["FRONTEND_PAUSE"],
        (_, "VIEW") => &["MAP"],
        _ => &[],
    }
}

/// Keys that are poor stand-ins for a button.
fn avoid(code: u16) -> bool {
    matches!(code, 0x04 | WHEEL_UP | WHEEL_DOWN)
}

/// The deciding binding of every key in `chain`, in file order (first
/// section that names a key): (key, section, binding).
fn deciding(cfg: &Config, chain: &Chain) -> Vec<(u16, usize, usize)> {
    let mut out: Vec<(u16, usize, usize)> = Vec::new();
    for &si in chain.as_slice() {
        let si = usize::from(si);
        for (bi, (code, _)) in cfg.sections[si].binds.iter().enumerate() {
            if !out.iter().any(|(c, _, _)| c == code) {
                out.push((*code, si, bi));
            }
        }
    }
    out
}

/// Of `keys`, the one whose binding hits `want`: keys to avoid last, then
/// the binding with the fewest targets, then file order.
fn best(cfg: &Config, keys: &[(u16, usize, usize)], want: &dyn Fn(&What) -> bool) -> Option<u16> {
    let mut found: Option<(bool, usize, usize, u16)> = None;
    for (order, &(code, si, bi)) in keys.iter().enumerate() {
        let targets = cfg.targets(si, bi);
        if targets.iter().any(|t| want(&t.what)) {
            let cand = (avoid(code), targets.len(), order, code);
            if found.is_none_or(|b| (cand.0, cand.1, cand.2) < (b.0, b.1, b.2)) {
                found = Some(cand);
            }
        }
    }
    found.map(|b| b.3)
}

/// The key that stands for `pad` (whose name is `name`) in `state`, if any.
pub fn key_for(cfg: &Config, state: &str, pad: Pad, name: &str) -> Option<u16> {
    let keys = deciding(cfg, &cfg.chain(state, false));
    if let Some(k) = best(cfg, &keys, &|w| matches!(w, What::Pad(p) if *p == pad)) {
        return Some(k);
    }
    primary(state, name)
        .iter()
        .find_map(|action| key_for_action(cfg, state, action))
}

/// Keys no keyboard has (F13-F24): the file uses them as go-betweens
/// (`F13 = FRONTEND_LB` in [native], `Q = key:F13` in [menu]).
fn spare(code: u16) -> bool {
    (0x7C..=0x87).contains(&code)
}

/// The key the player presses for `action` (no `INPUT_`) in `state`: a key
/// a section binds to it (the state's own sections, then its aim and wheel
/// layers), else the action's [native] key, or the key that presses that
/// one when it is a spare key. None for an axis (a key pushes it the other
/// way too): those keep the stick picture.
pub fn key_for_action(cfg: &Config, state: &str, action: &str) -> Option<u16> {
    let plain = cfg.chain(state, false);
    let mut wheel = plain;
    cfg.with_layer(&mut wheel, "wheel");
    for chain in [plain, cfg.chain(state, true), wheel] {
        let keys = deciding(cfg, &chain);
        let half = |negative: bool| move |w: &What| matches!(w, What::Action(n, _, v) if n == action && (*v < 0.0) == negative && *v != 0.0);
        if best(cfg, &keys, &half(true)).is_some() {
            return None;
        }
        if let Some(k) = best(cfg, &keys, &half(false)) {
            return Some(k);
        }
    }
    let native = cfg
        .keybind
        .iter()
        .find(|(n, _)| n == action)
        .map(|&(_, k)| k)?;
    if !spare(native) {
        return Some(native);
    }
    best(
        cfg,
        &deciding(cfg, &plain),
        &|w| matches!(w, What::Key(k) if *k == native),
    )
}

/// The states a prompt can be shown in: [`key_for_control`] checks a key
/// in each. Foot first, then menus: the first state with a key offers it.
pub const PROMPT_STATES: [&str; 10] = [
    "foot",
    "menu",
    "passenger",
    "car",
    "motorbike",
    "bicycle",
    "boat",
    "heli",
    "plane",
    "vehicle",
];

/// Whether `key` does what the pad control `pad` (named `name`) does in
/// `state`: it presses that pad input, sends (or presses the [native] key
/// of) an action the control mostly does there, is that action's
/// [native] key itself (the title reads those keys in every state), or is
/// the key [`key_for`] picks.
pub fn does(cfg: &Config, state: &str, key: u16, pad: Pad, name: &str) -> bool {
    let actions = primary(state, name);
    let native_of = |k: u16| {
        cfg.keybind
            .iter()
            .any(|(n, c)| *c == k && actions.contains(&n.as_str()))
    };
    if native_of(key) {
        return true;
    }
    let chain = cfg.chain(state, false);
    let by_section = cfg.lookup(&chain, key).is_some_and(|targets| {
        targets.iter().any(|t| match &t.what {
            What::Pad(p) => *p == pad,
            What::Action(n, _, v) => *v > 0.0 && actions.contains(&n.as_str()),
            What::Key(k) => native_of(*k),
            What::Layer(_) | What::Level(_) | What::Weapon(_) => false,
        })
    });
    by_section || key_for(cfg, state, pad, name) == Some(key)
}

/// The one key that stands for `control` in every state of
/// [`PROMPT_STATES`] that has a key for it ([`key_for`]), for a picture
/// that is drawn once and shown in any of them. None when the states'
/// keys differ and none of them [`does`] the control's job in all, or no
/// state has a key: the control keeps its pad picture then, as a key cap
/// would be wrong somewhere.
pub fn key_for_control(cfg: &Config, control: PadControl) -> Option<u16> {
    let &(_, pad, name) = BUTTONS.iter().find(|b| b.0 == control)?;
    let keys: Vec<(&str, u16)> = PROMPT_STATES
        .iter()
        .filter_map(|&s| Some((s, key_for(cfg, s, pad, name)?)))
        .collect();
    let mut candidates: Vec<u16> = Vec::new();
    for &(_, k) in &keys {
        if !candidates.contains(&k) {
            candidates.push(k);
        }
    }
    candidates
        .into_iter()
        .find(|&k| keys.iter().all(|&(s, _)| does(cfg, s, k, pad, name)))
}

#[cfg(test)]
#[path = "icons_tests.rs"]
mod tests;
