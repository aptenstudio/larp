//! The bindings file's grammar, against small files.

use super::super::keys::{WHEEL_DOWN, key_code};
use super::*;

const SAMPLE: &str = r#"
[options]
aim_key = Mouse2
tap_ms = 90
kind.9 = boat

[foot]
W = @LS_UP
Space = JUMP, DIVE_ASCEND
H = tap:OPEN_WHEEL_MENU
LShift =
Q = pad:RB

[groups]
@LS_UP = MOVE_UD*-1 MOVE_UP_ONLY

[common]
Esc = FRONTEND_PAUSE
LShift = SPRINT

[vehicle]
W = VEH_ACCELERATE

[car : vehicle]
Space = VEH_HANDBRAKE

[aim : -]
WheelUp = SNIPER_ZOOM_IN_SECONDARY
"#;

fn names(c: &Config, chain: &Chain) -> Vec<String> {
    chain
        .as_slice()
        .iter()
        .map(|&i| c.sections[usize::from(i)].name.clone())
        .collect()
}

#[test]
fn parses_sections_groups_and_options() {
    let (c, notes) = Config::parse(SAMPLE);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(c.aim_key, Some(0x02));
    assert_eq!(c.tap_ms, 90);
    assert_eq!(c.kind_section(9), Some("boat"));
    let foot = c.chain("foot", false);
    let w = c.lookup(&foot, key_code("W").unwrap()).unwrap();
    assert_eq!(w.len(), 2);
    assert_eq!(w[0].what, What::Action("MOVE_UD".into(), None, -1.0));
    assert!(c.lookup(&foot, key_code("H").unwrap()).unwrap()[0].tap);
    // Empty binding stops the lookup: LShift does nothing on foot although [common] binds it.
    assert_eq!(c.lookup(&foot, 0xA0), Some(&[][..]));
    assert_eq!(
        c.lookup(&foot, 0x1B).unwrap()[0].what,
        What::Action("FRONTEND_PAUSE".into(), None, 1.0)
    );
    assert_eq!(
        c.lookup(&foot, key_code("Q").unwrap()).unwrap()[0].what,
        What::Pad(Pad::Button(3))
    );
}

#[test]
fn chain_falls_back_and_overlays_aim() {
    let (c, _) = Config::parse(SAMPLE);
    assert_eq!(
        names(&c, &c.chain("car", false)),
        ["car", "vehicle", "common"]
    );
    assert_eq!(names(&c, &c.chain("heli", false)), ["vehicle", "common"]);
    assert_eq!(names(&c, &c.chain("foot", true)), ["aim", "foot", "common"]);
    assert_eq!(
        names(&c, &c.chain("car", true)),
        ["car", "vehicle", "common"]
    );
    assert!(names(&c, &c.chain("menu", false)).is_empty());
    let car = c.chain("car", false);
    assert_eq!(
        c.lookup(&car, 0x1B).unwrap()[0].what,
        What::Action("FRONTEND_PAUSE".into(), None, 1.0)
    );
}

#[test]
fn chain_stops_at_a_parent_loop_and_layers_go_in_front_once() {
    let (c, notes) = Config::parse("[a : b]\n[b : a]\n[l : -]\nW = JUMP\n");
    assert!(notes.is_empty(), "{notes:?}");
    let mut chain = c.chain("a", false);
    assert_eq!(names(&c, &chain), ["a", "b"]);
    c.with_layer(&mut chain, "l");
    c.with_layer(&mut chain, "b");
    c.with_layer(&mut chain, "l");
    c.with_layer(&mut chain, "missing");
    assert_eq!(names(&c, &chain), ["l", "b", "a"]);
    // Full: the last one drops out.
    let mut full = Chain::default();
    for i in 0..Chain::MAX + 3 {
        full.put_front(i);
    }
    assert_eq!(full.as_slice().len(), Chain::MAX);
    assert_eq!(full.as_slice()[0], (Chain::MAX + 2) as u16);
}

#[test]
fn notes_bad_lines_and_keeps_the_rest() {
    let (c, notes) = Config::parse("[foot]\nW = MOVE_UD*x\nNotAKey = JUMP\nSpace = JUMP @nope\n");
    assert_eq!(notes.len(), 3, "{notes:?}");
    let foot = c.chain("foot", false);
    assert_eq!(c.lookup(&foot, 0x20).unwrap().len(), 1);
}

#[test]
fn timed_taps_parse() {
    let (c, notes) = Config::parse("[car]\nPeriod = tap(0-700):JUMP tap(450-570):DIVE tap:JUMP\n");
    assert!(notes.is_empty(), "{notes:?}");
    let t = c
        .lookup(&c.chain("car", false), key_code("Period").unwrap())
        .unwrap();
    assert_eq!(
        (t[0].tap, t[0].window, &t[0].what),
        (true, (0, 700), &What::Action("JUMP".into(), None, 1.0))
    );
    assert_eq!((t[1].tap, t[1].window), (true, (450, 570)));
    assert_eq!((t[2].tap, t[2].window), (true, (0, 0)));
    let (_, notes) =
        Config::parse("[car]\nPeriod = tap(500-400):JUMP tap(x-1):JUMP tap(1-2:JUMP\n");
    assert_eq!(notes.len(), 3, "{notes:?}");
}

#[test]
fn level_parses() {
    let (c, notes) = Config::parse(
        "[car]\nW = VEH_ACCELERATE*level layer:throttle\n[throttle : -]\nWheelUp = level:+0.05\nWheelDown = level:-0.05\n",
    );
    assert!(notes.is_empty(), "{notes:?}");
    let w = c
        .lookup(&c.chain("car", false), key_code("W").unwrap())
        .unwrap();
    assert_eq!(
        w[0].what,
        What::Action("VEH_ACCELERATE".into(), None, LEVEL)
    );
    let mut chain = c.chain("car", false);
    c.with_layer(&mut chain, "throttle");
    assert_eq!(
        c.lookup(&chain, WHEEL_DOWN).unwrap()[0].what,
        What::Level(-0.05)
    );
    assert_eq!(c.find(&chain, WHEEL_DOWN), Some((1, 1)));
    let (_, notes) = Config::parse("[car]\nW = level:0 level:x level:+2\n");
    assert_eq!(notes.len(), 3, "{notes:?}");
}

#[test]
fn toggle_and_layer_parse() {
    let (c, notes) =
        Config::parse("[car]\nQ = toggle:key:F15 toggle:layer:radio\n[radio : -]\nMouse1 = JUMP\n");
    assert!(notes.is_empty(), "{notes:?}");
    let t = c
        .lookup(&c.chain("car", false), key_code("Q").unwrap())
        .unwrap();
    assert_eq!(
        (&t[0].what, t[0].toggle, t[0].tap),
        (&What::Key(0x7E), true, false)
    );
    assert_eq!(
        (&t[1].what, t[1].toggle),
        (&What::Layer("radio".into()), true)
    );
    let mut chain = c.chain("car", false);
    c.with_layer(&mut chain, "radio");
    assert!(c.lookup(&chain, 0x01).is_some());
    assert!(c.lookup(&c.chain("car", false), 0x01).is_none());
    let (_, notes) = Config::parse("[car]\nQ = toggle:tap:JUMP layer:\n");
    assert_eq!(notes.len(), 2, "{notes:?}");
}

#[test]
fn mouse_settings_parse() {
    let text = "# top\n[mouse]\n# how fast\nsensitivity = 1.0\ncamera = look\nwheel_sensitivity = 2\n\n[foot]\nW = JUMP\n";
    let (c, notes) = Config::parse(text);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(c.mouse.camera, CameraMode::Look);
    assert_eq!(c.mouse.wheel_sensitivity, 2.0);
    assert!(c.lookup(&c.chain("foot", false), 0x57).is_some());
    let (c, notes) =
        Config::parse("[mouse]\nvertical_sensitivity = 0.8\nno_coast = on\nmenu_hover = off\n");
    assert!(notes.is_empty(), "{notes:?}");
    assert!(c.mouse.no_coast && !c.mouse.menu_hover);
}

#[test]
fn weapon_targets_parse() {
    let (c, notes) = Config::parse(
        "[foot]\n1 = weapon:1\nWheelDown = weapon:next\nWheelUp = weapon:prev\n2 = weapon:0 weapon:x\n",
    );
    assert_eq!(notes.len(), 2, "{notes:?}");
    let foot = c.chain("foot", false);
    assert_eq!(
        c.lookup(&foot, key_code("1").unwrap()).unwrap()[0].what,
        What::Weapon(WeaponOp::Slot(1))
    );
    assert_eq!(
        c.lookup(&foot, WHEEL_DOWN).unwrap()[0].what,
        What::Weapon(WeaponOp::Next)
    );
}

#[test]
fn tool_options_are_read_and_set_aside_and_targets_counted_by_kind() {
    let text = "[options]\nlog_reads = on\nwrite_watch = on\nrebind = A:0x1\nhost_pad = keep\nnot_an_option = 1\n\
                [native]\nSpace = JUMP INPUT_SPRINT\n[foot]\nX = tap:key:Tab pad:LB weapon:2\n";
    let (c, notes) = Config::parse(text);
    assert_eq!(notes, ["line 6: unknown option not_an_option"]);
    assert_eq!(c.ignored, ["log_reads", "write_watch", "rebind"]);
    assert!(!c.host_pad_ignored);
    assert_eq!(
        c.keybind,
        [("JUMP".to_owned(), 0x20), ("SPRINT".to_owned(), 0x20)]
    );
    assert_eq!(
        c.target_counts(),
        [("key:", 1), ("pad:", 1), ("weapon:", 1), ("[native]", 2)]
    );
    assert_eq!(c.keys(), [0x20, 0x58]);
}

#[test]
fn resolve_fills_action_ids_and_names_the_missing() {
    let (mut c, _) = Config::parse(SAMPLE);
    let missing = c.resolve(|n| (n == "JUMP").then_some(7));
    assert!(missing.contains(&"SPRINT".to_owned()) && !missing.contains(&"JUMP".to_owned()));
    let foot = c.chain("foot", false);
    assert_eq!(
        c.lookup(&foot, 0x20).unwrap()[0].what,
        What::Action("JUMP".into(), Some(7), 1.0)
    );
}

/// The shipped bindings file.
fn default_file() -> Config {
    let (c, notes) = Config::parse(super::super::DEFAULT_INI);
    assert!(notes.is_empty(), "{notes:?}");
    c
}

/// The actions (name, value) `key` sends in `state`, in file order.
fn sends(c: &Config, state: &str, aim: bool, key: &str) -> Vec<(String, f32)> {
    c.lookup(&c.chain(state, aim), key_code(key).unwrap())
        .unwrap_or_default()
        .iter()
        .filter_map(|t| match &t.what {
            What::Action(n, _, v) => Some((n.clone(), *v)),
            _ => None,
        })
        .collect()
}

fn native_key(c: &Config, action: &str) -> Vec<u16> {
    c.keybind.iter().filter(|(n, _)| n == action).map(|&(_, k)| k).collect()
}

#[test]
fn the_default_file_rests_on_backspace_and_crouches_alone_on_ctrl() {
    let c = default_file();
    let key = |k: &str| key_code(k).unwrap();
    assert_eq!(native_key(&c, "DYNAMIC_REST_SCENARIO"), [key("Backspace")]);
    assert_eq!(native_key(&c, "DUCK"), [key("LCtrl")]);
    assert_eq!(native_key(&c, "DIVE"), [key("LCtrl")]);
    // Nothing on foot binds Backspace over the native key; in menus it stays back.
    assert!(c.lookup(&c.chain("foot", false), key("Backspace")).is_none());
    let menu = c.lookup(&c.chain("menu", false), key("Backspace")).unwrap();
    assert_eq!(menu[0].what, What::Key(key("LCtrl")));
}

#[test]
fn the_default_arrows_also_move_the_lists_w_and_s_move_in_menus_only() {
    let c = default_file();
    let key = |k: &str| key_code(k).unwrap();
    // The lists' action, which a pad's D-pad and stick share, is on one key each.
    assert_eq!(native_key(&c, "FRONTEND_NAV_UP"), [key("W")]);
    assert_eq!(native_key(&c, "FRONTEND_NAV_DOWN"), [key("S")]);
    // The arrows keep their own D-pad actions natively...
    assert_eq!(native_key(&c, "GAME_MENU_UP"), [key("Up")]);
    assert_eq!(native_key(&c, "FRONTEND_DOWN"), [key("Down")]);
    // ... and in menus press W / S too.
    for (arrow, list_key) in [("Up", "W"), ("Down", "S")] {
        let menu = c.lookup(&c.chain("menu", false), key(arrow)).unwrap();
        let what: Vec<_> = menu.iter().map(|t| &t.what).collect();
        assert_eq!(what, [&What::Key(key(list_key))], "{arrow}");
        // Not on foot: there the arrows are the D-pad only.
        let foot = c.lookup(&c.chain("foot", false), key(arrow)).unwrap_or_default();
        assert!(foot.iter().all(|t| !matches!(t.what, What::Key(_))), "{arrow}");
    }
}

#[test]
fn the_default_aim_wheel_zooms_scopes_and_binoculars() {
    let c = default_file();
    let names = |k: &str| -> Vec<String> {
        sends(&c, "foot", true, k).into_iter().map(|(n, _)| n).collect()
    };
    assert_eq!(names("WheelUp"), ["SNIPER_ZOOM_IN_SECONDARY", "SNIPER_ZOOM_IN_ONLY"]);
    assert_eq!(names("WheelDown"), ["SNIPER_ZOOM_OUT_SECONDARY", "SNIPER_ZOOM_OUT_ONLY"]);
}

#[test]
fn the_default_boat_steering_also_hot_wires() {
    let c = default_file();
    assert!(sends(&c, "boat", false, "A").contains(&("LOCKPICK_LEFT_LR".into(), -1.0)));
    assert!(sends(&c, "boat", false, "D").contains(&("LOCKPICK_LEFT_LR".into(), 1.0)));
    // As a car's steering (@STEER_*) does.
    assert!(sends(&c, "car", false, "A").contains(&("LOCKPICK_LEFT_LR".into(), -1.0)));
}

#[test]
fn the_default_flight_keys_work_without_a_numpad() {
    let c = default_file();
    for state in ["heli", "plane"] {
        for (letter, num) in [("I", "Num8"), ("K", "Num5"), ("J", "Num4"), ("L", "Num6")] {
            let by_letter = sends(&c, state, false, letter);
            assert!(!by_letter.is_empty(), "{state} {letter}");
            assert_eq!(by_letter, sends(&c, state, false, num), "{state} {letter}");
        }
    }
    assert!(sends(&c, "heli", false, "I").contains(&("VEH_FLY_PITCH_DOWN_ONLY".into(), 1.0)));
    assert!(sends(&c, "plane", false, "L").contains(&("VEH_PLANE_ROLL_RIGHT_ONLY".into(), 1.0)));
    // The letters are free everywhere else, so they shadow nothing.
    for k in ["I", "J", "K", "L"] {
        let code = key_code(k).unwrap();
        assert!(!c.keybind.iter().any(|(_, kk)| *kk == code), "[native] {k}");
        for state in ["foot", "menu", "car", "motorbike", "bicycle", "boat", "passenger"] {
            assert!(c.lookup(&c.chain(state, false), code).is_none(), "{state} {k}");
        }
    }
}

#[test]
fn the_default_bicycle_pedals_fully_on_w() {
    let c = default_file();
    let w = key_code("W").unwrap();
    let bicycle = c.lookup(&c.chain("bicycle", false), w).unwrap();
    assert_eq!(bicycle[0].what, What::Action("VEH_PUSHBIKE_PEDAL".into(), None, 1.0));
    // Beside the native alternative pedal, and with everything [vehicle] W does.
    assert_eq!(native_key(&c, "VEH_PUSHBIKE_PEDAL_ALT"), [w]);
    let vehicle = c.lookup(&c.chain("car", false), w).unwrap();
    assert!(vehicle.iter().all(|t| bicycle.contains(t)), "{vehicle:?} in {bicycle:?}");
    // The bicycle's RT prompt is drawn as W, the key that pedals.
    assert_eq!(
        super::super::icons::key_for_action(&c, "bicycle", "VEH_PUSHBIKE_PEDAL"),
        Some(w)
    );
}

#[test]
fn the_default_throttle_level_is_only_reached_through_w() {
    // The port has no rev-prompt detection: [throttle] is on only while a
    // W binding holds it, and the file's comments say so.
    let c = default_file();
    let w = key_code("W").unwrap();
    for s in &c.sections {
        for (k, targets) in &s.binds {
            if targets.iter().any(|t| t.what == What::Layer("throttle".into())) {
                assert_eq!(*k, w, "[{}]", s.name);
            }
        }
    }
    let text = super::super::DEFAULT_INI;
    assert!(!text.contains("rev prompt is up") && !text.contains("(by itself)"));
}

#[test]
fn keep_pad_and_trace_reads_are_options_off_by_default() {
    let (cfg, notes) = Config::parse("[options]\ntap_ms = 90\n");
    assert!(notes.is_empty(), "{notes:?}");
    assert!(!cfg.keep_pad && !cfg.trace_reads);
    let (cfg, notes) = Config::parse("[options]\nkeep_pad = on\ntrace_reads = yes\n");
    assert!(notes.is_empty(), "{notes:?}");
    assert!(cfg.keep_pad && cfg.trace_reads);
    let (cfg, notes) = Config::parse("[options]\nkeep_pad = maybe\ntrace_reads = off\n");
    assert_eq!(notes, ["line 2: keep_pad: expected on or off"]);
    assert!(!cfg.keep_pad && !cfg.trace_reads);
    // Neither is a tool option set aside, nor a mouse key listed elsewhere.
    assert!(cfg.ignored.is_empty() && cfg.elsewhere.is_empty());
}

#[test]
fn pad_turn_is_on_by_default_and_names_the_actions_it_leaves() {
    use super::super::bind::PadTurn;
    let (cfg, notes) = Config::parse("[options]\n");
    assert!(notes.is_empty());
    assert!(cfg.pad_turn == PadTurn::On && cfg.pad_turn_except.is_empty());
    let (cfg, notes) =
        Config::parse("[options]\npad_turn = Slow\npad_turn_except = JUMP INPUT_SPRINT\n");
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(cfg.pad_turn, PadTurn::Slow);
    assert_eq!(cfg.pad_turn_except, ["JUMP", "SPRINT"]);
    let (cfg, notes) = Config::parse("[options]\npad_turn = maybe\n");
    assert_eq!(
        notes,
        ["line 2: pad_turn: expected off, on or slow, not maybe"]
    );
    assert_eq!(cfg.pad_turn, PadTurn::On);
    assert_eq!(
        Config::parse("[options]\npad_turn = OFF\n").0.pad_turn,
        PadTurn::Off
    );
}
