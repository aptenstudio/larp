//! Natively bound mouse buttons held while a layer comes on, and the
//! weapon taps' action pairs, against the stand-in title.

use super::super::super::weapons::Tap;
use super::*;

const LATCH: &str = "
[options]
tap_ms = 100
kind.0 = car
[native]
Mouse1 = ATTACK
Mouse2 = JUMP
Tab = OPEN_WHEEL_MENU
[foot]
Q = layer:radio
[vehicle]
E = layer:talk
[passenger : vehicle]
[talk : -]
Mouse2 = tap:TALK_YES
[radio : -]
Mouse1 = RADIO_NEXT
[wheel : -]
Mouse1 = HUD_QUICK_SELECT_NEXT_ITEM
";

const LMB: u16 = 0x01;
const RMB: u16 = 0x02;

fn passenger() -> Fake {
    Fake {
        play: PlayState { own_pad: true, in_vehicle: true, driver: false, kind: 0 },
        ..Default::default()
    }
}

fn native(title: Fake) -> (Loaded, Box<Tick>, Fake) {
    let mut t = Tick::new();
    t.set_native(Some(3), true);
    (load(LATCH), t, title)
}

fn driven(d: &[Drive], name: &str) -> bool {
    d.iter().any(|d| usize::from(d.id) == id(name) && d.cur != 0.0)
}

#[test]
fn a_held_button_keeps_its_native_meaning_when_a_layer_starts_binding_it() {
    // A passenger holds the right button (aim / the destination list), then E.
    let (l, mut t, mut title) = native(passenger());
    t.step(&l, &keys(&["Mouse2"]), 0, &mut title);
    assert_eq!(pushed(&mut title), [(3, RMB, true)]);
    let d = t.step(&l, &keys(&["Mouse2", "E"]), 16, &mut title).to_vec();
    assert!(pushed(&mut title).is_empty(), "no release while it is held");
    assert!(!driven(&d, "TALK_YES"), "[talk] does not get it either");
    t.step(&l, &keys(&["Mouse2", "E"]), 500, &mut title);
    assert!(pushed(&mut title).is_empty());
    // Let go: released then, with E still held.
    t.step(&l, &keys(&["E"]), 516, &mut title);
    assert_eq!(pushed(&mut title), [(3, RMB, false)]);
}

#[test]
fn a_layer_on_first_gets_the_button_and_its_tap_fires() {
    let (l, mut t, mut title) = native(passenger());
    t.step(&l, &keys(&["E"]), 0, &mut title);
    let d = t.step(&l, &keys(&["E", "Mouse2"]), 16, &mut title).to_vec();
    assert!(pushed(&mut title).is_empty(), "not native");
    assert!(driven(&d, "TALK_YES"), "{:?}", values(&d));
}

#[test]
fn a_latched_button_pressed_again_under_the_layer_is_the_layers() {
    let (l, mut t, mut title) = native(passenger());
    t.step(&l, &keys(&["Mouse2"]), 0, &mut title);
    t.step(&l, &keys(&["Mouse2", "E"]), 16, &mut title);
    assert_eq!(pushed(&mut title), [(3, RMB, true)], "latched");
    t.step(&l, &keys(&["E"]), 32, &mut title);
    assert_eq!(pushed(&mut title), [(3, RMB, false)], "let go");
    let d = t.step(&l, &keys(&["E", "Mouse2"]), 48, &mut title).to_vec();
    assert!(pushed(&mut title).is_empty(), "the layer's now");
    assert!(driven(&d, "TALK_YES"), "{:?}", values(&d));
}

#[test]
fn a_latched_button_drives_none_of_the_layers_held_targets() {
    // On foot: left button held (shooting), then Q turns [radio] on.
    let (l, mut t, mut title) = native(foot());
    t.step(&l, &keys(&["Mouse1"]), 0, &mut title);
    let d = t.step(&l, &keys(&["Mouse1", "Q"]), 16, &mut title).to_vec();
    assert_eq!(pushed(&mut title), [(3, LMB, true)], "still down natively");
    assert!(!driven(&d, "RADIO_NEXT"), "{:?}", values(&d));
}

#[test]
fn a_button_pressed_after_the_layer_stays_the_layers() {
    let (l, mut t, mut title) = native(foot());
    t.step(&l, &keys(&["Q"]), 0, &mut title);
    let d = t.step(&l, &keys(&["Q", "Mouse1"]), 16, &mut title).to_vec();
    assert!(pushed(&mut title).is_empty(), "the radio's click doesn't also shoot");
    assert!(driven(&d, "RADIO_NEXT"), "{:?}", values(&d));
    t.step(&l, &keys(&["Q", "Mouse1"]), 32, &mut title);
    assert!(pushed(&mut title).is_empty());
}

#[test]
fn the_weapon_wheel_still_takes_a_held_button() {
    // Never a shot behind an open wheel, held from before or not.
    let (l, mut t, mut title) = native(foot());
    t.step(&l, &keys(&["Mouse1"]), 0, &mut title);
    assert_eq!(pushed(&mut title), [(3, LMB, true)]);
    t.step(&l, &keys(&["Mouse1", "Tab"]), 16, &mut title);
    assert_eq!(pushed(&mut title), [(3, LMB, false)]);
    t.step(&l, &keys(&["Mouse1"]), 32, &mut title);
    assert!(pushed(&mut title).is_empty(), "and for 300 ms after");
}

#[test]
fn a_zoom_taps_both_pairs_and_a_missing_name_drops_only_itself() {
    let zoom_out = Tap::ZoomOut as usize;
    let secondary = Some(id("SNIPER_ZOOM_OUT_SECONDARY") as u16);
    let only = Some(id("SNIPER_ZOOM_OUT_ONLY") as u16);
    assert_eq!(load(WEAPONS).weapon_taps[zoom_out], [secondary, only]);
    // A table without the binoculars' name: the scope's pair still taps.
    let find = |n: &str| {
        IDS.iter()
            .position(|x| *x == n)
            .filter(|_| n != "SNIPER_ZOOM_OUT_ONLY")
    };
    let (mut cfg, _) = Config::parse(WEAPONS);
    assert!(cfg.resolve(find).is_empty());
    let l = Loaded::new(1, cfg, find);
    assert_eq!(l.weapon_taps[zoom_out], [secondary, None]);
    let (mut t, mut title) = (Tick::new(), armed());
    title.zoom = Some(0.3);
    t.step(&l, &Sample::default(), 90, &mut title);
    let d = t.step(&l, &Sample { wheel: -1, ..Sample::default() }, 100, &mut title).to_vec();
    assert!(tapped(&d, "SNIPER_ZOOM_OUT_SECONDARY"), "{:?}", values(&d));
    assert!(!driven(&d, "SNIPER_ZOOM_OUT_ONLY"));
    assert!(title.equips.is_empty());
}
