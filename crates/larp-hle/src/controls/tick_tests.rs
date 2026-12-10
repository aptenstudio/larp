//! The per-frame step against a stand-in title.

use super::super::config::Config;
use super::super::keys::{WHEEL_DOWN, key_code};
use super::super::sampling::Sample;
use super::super::owner::Owner;
use super::super::state::{PlayState, Title};
use super::super::weapons::{Found, Item, ScanError};
use super::*;

/// Action ids by name, as the title's table would give them.
const IDS: &[&str] = &[
    "MOVE_UD",
    "MOVE_UP_ONLY",
    "JUMP",
    "SPRINT",
    "ATTACK",
    "VEH_ACCELERATE",
    "HUD_QUICK_SELECT_NEXT_ITEM",
    "LOCKPICK_LEFT_LR",
    "LOCKPICK_LEFT_UD",
    "LOCKPICK_RIGHT_LR",
    "LOCKPICK_RIGHT_UD",
    "LOCKPICK_SINGLE_STICK_LR",
    "LOCKPICK_SINGLE_STICK_UD",
    "OPEN_WHEEL_MENU",
    "RADIO_NEXT",
    "TALK_YES",
    "HUD_QUICK_SELECT_RIGHT_AXIS_X",
    "RADIAL_MENU_NAV_LR",
    "HUD_QUICK_SELECT_RIGHT_AXIS_Y",
    "RADIAL_MENU_NAV_UD",
    "SELECT_NEXT_WEAPON",
    "SELECT_PREV_WEAPON",
    "SNIPER_ZOOM_OUT_SECONDARY",
    "SNIPER_ZOOM_IN_SECONDARY",
    "SNIPER_ZOOM_OUT_ONLY",
    "SNIPER_ZOOM_IN_ONLY",
];

const UNARMED: u32 = 0xA271_9263;

fn id(name: &str) -> usize {
    IDS.iter().position(|n| *n == name).unwrap()
}

/// A title whose every action is bound (state = 0x1000 + id), at a clock the test sets.
#[derive(Default)]
struct Fake {
    play: PlayState,
    clock: u32,
    minigame_reads: bool,
    seen: u32,
    /// Key events put into the title's queue: (device, code, down).
    pushed: Vec<(u8, u16, bool)>,
    map: bool,
    zoom: Option<f32>,
    hand: Option<u32>,
    /// The inventory, or why it can't be read; and each equip (weapon, None: unarmed).
    inventory: Vec<Item>,
    inventory_err: Option<ScanError>,
    equips: Vec<Option<u32>>,
    /// The menu mouse's seam (None: its hooks are not in).
    menu: Option<&'static super::super::menu_walk::Seam>,
}

impl Title for Fake {
    fn play_state(&mut self) -> PlayState {
        self.play
    }
    fn action_state(&mut self, id: usize) -> Option<usize> {
        (id < IDS.len()).then_some(0x1000 + id)
    }
    fn input_clock(&mut self) -> u32 {
        self.clock
    }
    fn minigame(&mut self, _states: [usize; 6], frame: u32) -> u32 {
        // The title reads the lockpick actions during the frame that follows.
        let seen = self.seen;
        if self.minigame_reads {
            self.seen = frame;
        }
        seen
    }
    fn push_key(&mut self, dev: u8, code: u16, down: bool) {
        self.pushed.push((dev, code, down));
    }
    fn map_open(&mut self) -> bool {
        self.map
    }
    fn look_zoom(&mut self) -> Option<f32> {
        self.zoom
    }
    fn in_hand(&mut self) -> (Option<u32>, u32) {
        (self.hand, UNARMED)
    }
    fn inventory(&mut self, out: &mut Found) -> Result<(), ScanError> {
        out.n = 0;
        if let Some(e) = self.inventory_err {
            return Err(e);
        }
        out.items[..self.inventory.len()].copy_from_slice(&self.inventory);
        out.n = self.inventory.len();
        Ok(())
    }
    fn equip(&mut self, item: Option<&Item>) -> bool {
        self.equips.push(item.map(|i| i.weapon));
        true
    }
    fn menu(&self) -> Option<&'static super::super::menu_walk::Seam> {
        self.menu
    }
}

fn foot() -> Fake {
    Fake {
        play: PlayState {
            own_pad: true,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn load(text: &str) -> Loaded {
    let (mut cfg, notes) = Config::parse(text);
    assert!(notes.is_empty(), "{notes:?}");
    let find = |n: &str| IDS.iter().position(|x| *x == n);
    assert!(cfg.resolve(find).is_empty());
    Loaded::new(1, cfg, find)
}

fn keys(names: &[&str]) -> Sample {
    Sample::with_keys(
        &names
            .iter()
            .map(|n| key_code(n).unwrap())
            .collect::<Vec<_>>(),
    )
}

fn values(d: &[Drive]) -> Vec<(usize, f32, f32)> {
    d.iter()
        .map(|d| (usize::from(d.id), d.cur, d.prev))
        .collect()
}

const FILE: &str = "
[options]
aim_key = Mouse2
kind.0 = car
[groups]
@LS_UP = MOVE_UD*-1 MOVE_UP_ONLY
[common]
LShift = SPRINT
[foot]
W = @LS_UP
S = MOVE_UD
Space = tap:JUMP
Mouse1 = ATTACK
Tab = OPEN_WHEEL_MENU
[aim : -]
LShift = JUMP
[wheel : -]
E = HUD_QUICK_SELECT_NEXT_ITEM
[car : -]
W = VEH_ACCELERATE*level layer:throttle
Q = toggle:layer:radio
E = layer:talk
[throttle : -]
WheelUp = level:+0.05
WheelDown = level:-0.05
[radio : -]
WheelDown = RADIO_NEXT
[talk : -]
Mouse1 = TALK_YES
";

#[test]
fn held_keys_drive_their_actions_and_a_release_reads_as_last_frames_value() {
    let l = load(FILE);
    let (mut t, mut title) = (Tick::new(), foot());
    title.clock = 100;
    let d = t.step(&l, &keys(&["W", "LShift"]), 0, &mut title).to_vec();
    assert_eq!(
        values(&d),
        [
            (id("MOVE_UD"), -1.0, 0.0),
            (id("MOVE_UP_ONLY"), 1.0, 0.0),
            (id("SPRINT"), 1.0, 0.0)
        ]
    );
    assert_eq!(d[0].state, 0x1000 + id("MOVE_UD"));
    assert_eq!(d[0].history(), [(-1.0, 100)]);
    assert_eq!(
        t.notes(),
        [Note::State {
            state: 1,
            kind: None
        }]
    );
    // W and S cancel out; LShift let go.
    title.clock = 150;
    let d = t.step(&l, &keys(&["W", "S"]), 16, &mut title).to_vec();
    assert_eq!(
        values(&d),
        [
            (id("MOVE_UD"), 0.0, -1.0),
            (id("MOVE_UP_ONLY"), 1.0, 1.0),
            (id("SPRINT"), 0.0, 1.0)
        ]
    );
    assert_eq!(d[0].history(), [(-1.0, 100), (0.0, 150)]);
    // Nothing held: still published (history) until 3 s after the change.
    title.clock = 3149;
    assert_eq!(t.step(&l, &Sample::default(), 32, &mut title).len(), 3);
    // 3 s on: published a last time with the history gone.
    title.clock = 3160;
    let d = t.step(&l, &Sample::default(), 48, &mut title).to_vec();
    assert_eq!(
        d.iter().map(|d| d.history().len()).collect::<Vec<_>>(),
        [0, 2, 0]
    );
    title.clock = 6200;
    assert_eq!(
        values(t.step(&l, &Sample::default(), 64, &mut title)),
        [(id("MOVE_UP_ONLY"), 0.0, 0.0)]
    );
    assert!(t.step(&l, &Sample::default(), 80, &mut title).is_empty());
}

#[test]
fn a_tap_lasts_tap_ms_however_long_the_key_is_held() {
    let l = load(FILE);
    let (mut t, mut title) = (Tick::new(), foot());
    let jump = |d: &[Drive]| {
        d.iter()
            .find(|d| usize::from(d.id) == id("JUMP"))
            .map(|d| d.cur)
    };
    assert_eq!(
        jump(t.step(&l, &keys(&["Space"]), 1000, &mut title)),
        Some(1.0)
    );
    assert_eq!(
        jump(t.step(&l, &keys(&["Space"]), 1119, &mut title)),
        Some(1.0)
    );
    assert_eq!(
        jump(t.step(&l, &keys(&["Space"]), 1120, &mut title)),
        Some(0.0)
    );
    // Held on: no new tap.
    assert_eq!(
        jump(t.step(&l, &keys(&["Space"]), 1500, &mut title)),
        Some(0.0)
    );
}

#[test]
fn aim_and_a_wheel_key_put_their_sections_first() {
    let l = load(FILE);
    let (mut t, mut title) = (Tick::new(), foot());
    // Mouse2 held: [aim] decides LShift.
    let d = t
        .step(&l, &keys(&["Mouse2", "LShift"]), 0, &mut title)
        .to_vec();
    assert_eq!(values(&d), [(id("JUMP"), 1.0, 0.0)]);
    // Tab holds the wheel: [wheel] first, no aim.
    let d = t
        .step(&l, &keys(&["Tab", "Mouse2", "E", "LShift"]), 16, &mut title)
        .to_vec();
    let on: Vec<usize> = d
        .iter()
        .filter(|d| d.cur != 0.0)
        .map(|d| usize::from(d.id))
        .collect();
    assert_eq!(
        on,
        [
            id("SPRINT"),
            id("HUD_QUICK_SELECT_NEXT_ITEM"),
            id("OPEN_WHEEL_MENU")
        ]
    );
}

#[test]
fn toggles_and_held_layers_go_in_front_and_a_state_change_turns_toggles_off() {
    let l = load(FILE);
    let mut t = Tick::new();
    let mut title = Fake {
        play: PlayState {
            own_pad: true,
            in_vehicle: true,
            driver: true,
            kind: 0,
        },
        ..foot()
    };
    let s = |k: &[&str], wheel: i32| Sample { wheel, ..keys(k) };
    t.step(&l, &s(&["Q"], 0), 0, &mut title);
    assert_eq!(
        t.notes(),
        [
            Note::State {
                state: 3,
                kind: Some(0)
            },
            Note::Toggle {
                key: u16::from(b'Q'),
                on: true
            }
        ]
    );
    // The radio layer is on with Q up: the wheel picks stations.
    let d = t.step(&l, &s(&[], -1), 16, &mut title).to_vec();
    assert!(
        d.iter()
            .any(|d| usize::from(d.id) == id("RADIO_NEXT") && d.cur == 1.0)
    );
    // E held: [talk] in front of [radio]; Mouse1 replies.
    let d = t.step(&l, &s(&["E", "Mouse1"], 0), 32, &mut title).to_vec();
    assert!(
        d.iter()
            .any(|d| usize::from(d.id) == id("TALK_YES") && d.cur == 1.0)
    );
    // Out of the car: the toggle is off.
    title.play = PlayState {
        own_pad: true,
        ..Default::default()
    };
    t.step(&l, &s(&[], 0), 48, &mut title);
    assert_eq!(
        t.notes(),
        [
            Note::State {
                state: 1,
                kind: None
            },
            Note::TogglesOff
        ]
    );
}

#[test]
fn wheel_notches_press_one_at_a_time_and_step_the_throttle() {
    let l = load(FILE);
    let mut t = Tick::new();
    let mut title = Fake {
        play: PlayState {
            own_pad: true,
            in_vehicle: true,
            driver: true,
            kind: 0,
        },
        ..foot()
    };
    let accel = |d: &[Drive]| {
        d.iter()
            .find(|d| usize::from(d.id) == id("VEH_ACCELERATE"))
            .map_or(0.0, |d| d.cur)
    };
    let w = |wheel: i32| Sample {
        wheel,
        ..keys(&["W"])
    };
    assert_eq!(accel(t.step(&l, &w(-3), 0, &mut title)), 1.0);
    assert_eq!(t.notes()[1..], [Note::Throttle(95)]);
    // The next notch waits for wheel_ms + wheel_gap_ms; the third was dropped (at most 2 wait).
    assert!((accel(t.step(&l, &w(0), 100, &mut title)) - 0.95).abs() < 1e-6);
    assert!(t.notes().is_empty());
    t.step(&l, &w(0), 200, &mut title);
    assert!(t.notes().is_empty());
    t.step(&l, &w(0), 250, &mut title);
    assert_eq!(t.notes(), [Note::Throttle(90)]);
    t.step(&l, &w(0), 600, &mut title);
    assert!(t.notes().is_empty());
    // W let go for throttle_reset_ms: back to 100%.
    t.step(&l, &Sample::default(), 2601, &mut title);
    assert_eq!(t.notes(), [Note::ThrottleBack]);
    assert_eq!(key_code("WheelDown"), Some(WHEEL_DOWN));
}

#[test]
fn in_a_minigame_the_mouse_is_the_right_stick_held_where_it_is_left() {
    let l = load(FILE);
    let (mut t, mut title) = (Tick::new(), foot());
    title.minigame_reads = true;
    let m = |dx, dy| Sample {
        motion: (dx, dy),
        ..Sample::default()
    };
    // Frame 1 arms the watch; the title reads the actions after it.
    assert!(t.step(&l, &m(100, 0), 0, &mut title).is_empty());
    let d = t.step(&l, &m(100, 0), 16, &mut title).to_vec();
    assert_eq!(t.notes(), [Note::Minigame(true)]);
    let x = |d: &[Drive], name| {
        d.iter()
            .find(|d| usize::from(d.id) == id(name))
            .map_or(9.0, |d| d.cur)
    };
    assert!((x(&d, "LOCKPICK_RIGHT_LR") - 0.4).abs() < 1e-6);
    assert!((x(&d, "LOCKPICK_SINGLE_STICK_LR") - 0.4).abs() < 1e-6);
    assert_eq!(x(&d, "LOCKPICK_LEFT_LR"), 9.0);
    // Further out: held on the circle.
    let d = t.step(&l, &m(500, 0), 32, &mut title).to_vec();
    assert!((x(&d, "LOCKPICK_RIGHT_LR") - 1.0).abs() < 1e-6);
    let d = t.step(&l, &m(0, 0), 48, &mut title).to_vec();
    assert!((x(&d, "LOCKPICK_RIGHT_LR") - 1.0).abs() < 1e-6);
    // The title stops reading them: closed after 6 frames.
    title.minigame_reads = false;
    for f in 0..7 {
        t.step(&l, &m(0, 0), 64 + 16 * f, &mut title);
    }
    assert_eq!(t.notes(), [Note::Minigame(false)]);
}

#[test]
fn a_new_file_drops_running_taps_and_toggles() {
    let l = load(FILE);
    let mut t = Tick::new();
    let mut title = Fake {
        play: PlayState {
            own_pad: true,
            in_vehicle: true,
            driver: true,
            kind: 0,
        },
        ..foot()
    };
    t.step(&l, &keys(&["Q"]), 0, &mut title);
    let l2 = Loaded {
        generation: 2,
        ..load(FILE)
    };
    let d = t
        .step(
            &l2,
            &Sample {
                wheel: -1,
                ..Sample::default()
            },
            16,
            &mut title,
        )
        .to_vec();
    assert!(
        !d.iter()
            .any(|d| usize::from(d.id) == id("RADIO_NEXT") && d.cur != 0.0)
    );
}

const NATIVE: &str = "
[options]
tap_ms = 100
[native]
Enter = FRONTEND_ACCEPT
Mouse1 = ATTACK
Tab = OPEN_WHEEL_MENU
[menu : -]
Backspace = key:LCtrl
Space = key:Enter
[foot]
Space = key:Enter
H = tap:key:F15
Q = toggle:key:F16
Mouse2 = layer:radio
X = pad:A pad:LT
Num8 = pad:LS_UP
Num6 = pad:LS_RIGHT
J = tap:pad:RB
U = pad:RS_UP
L = pad:LB
Up =
Y = JUMP
[radio : -]
Mouse1 = RADIO_NEXT
[wheel : -]
Mouse1 = HUD_QUICK_SELECT_NEXT_ITEM
";

/// The key events a step put in the title's queue, taken.
fn pushed(title: &mut Fake) -> Vec<(u8, u16, bool)> {
    std::mem::take(&mut title.pushed)
}

#[test]
fn key_targets_taps_toggles_and_native_mouse_buttons_are_key_events_on_the_keyboard() {
    let l = load(NATIVE);
    let (mut t, mut title) = (Tick::new(), foot());
    // No keyboard attached yet: nothing goes in.
    t.step(&l, &keys(&["Space"]), 0, &mut title);
    assert!(pushed(&mut title).is_empty());
    t.set_native(Some(3), true);
    // A held key: target down once, up once on release.
    t.step(&l, &keys(&["Space"]), 16, &mut title);
    t.step(&l, &keys(&["Space"]), 32, &mut title);
    assert_eq!(pushed(&mut title), [(3, 0x0D, true)]);
    t.step(&l, &Sample::default(), 48, &mut title);
    assert_eq!(pushed(&mut title), [(3, 0x0D, false)]);
    // A tap lasts tap_ms however long the key is held.
    t.step(&l, &keys(&["H"]), 100, &mut title);
    t.step(&l, &keys(&["H"]), 199, &mut title);
    assert_eq!(pushed(&mut title), [(3, 0x7E, true)]);
    t.step(&l, &keys(&["H"]), 200, &mut title);
    assert_eq!(pushed(&mut title), [(3, 0x7E, false)]);
    // A toggle: down from one press to the next.
    t.step(&l, &keys(&["Q"]), 300, &mut title);
    t.step(&l, &Sample::default(), 316, &mut title);
    assert_eq!(pushed(&mut title), [(3, 0x7F, true)]);
    t.step(&l, &keys(&["Q"]), 332, &mut title);
    assert_eq!(pushed(&mut title), [(3, 0x7F, false)]);
    // A natively bound mouse button goes in as its key...
    t.step(&l, &keys(&["Mouse1"]), 400, &mut title);
    assert_eq!(pushed(&mut title), [(3, 0x01, true)]);
    // ... but not when pressed while a layer that is on binds it (the radio's click
    // doesn't also shoot; one already down stays down, see `native_mouse`),
    t.step(&l, &Sample::default(), 416, &mut title);
    assert_eq!(pushed(&mut title), [(3, 0x01, false)]);
    t.step(&l, &keys(&["Mouse2"]), 420, &mut title);
    t.step(&l, &keys(&["Mouse1", "Mouse2"]), 424, &mut title);
    assert!(pushed(&mut title).is_empty());
    t.step(&l, &keys(&["Mouse1"]), 432, &mut title);
    assert_eq!(pushed(&mut title), [(3, 0x01, true)]);
    // ... nor while the weapon wheel is open, or was 300 ms ago.
    t.step(&l, &keys(&["Mouse1", "Tab"]), 448, &mut title);
    assert_eq!(pushed(&mut title), [(3, 0x01, false)]);
    t.step(&l, &keys(&["Mouse1"]), 747, &mut title);
    assert!(pushed(&mut title).is_empty());
    t.step(&l, &keys(&["Mouse1"]), 748, &mut title);
    assert_eq!(pushed(&mut title), [(3, 0x01, true)]);
}

#[test]
fn pad_targets_and_pad_taps_make_the_frames_pad() {
    let l = load(NATIVE);
    let (mut t, mut title) = (Tick::new(), foot());
    t.step(&l, &keys(&["X", "Num8", "Num6", "J"]), 0, &mut title);
    let (pad, _) = t.pad();
    // Writer indexes: A 6, RB 3; the title's axes, up = y -1.
    assert_eq!(pad.buttons, 1 << 6 | 1 << 3);
    assert_eq!((pad.left_trigger, pad.right_trigger), (1.0, 0.0));
    assert_eq!((pad.left, pad.right), (Some((1.0, -1.0)), None));
    // The tap holds RB for tap_ms after J is let go; then nothing.
    t.step(&l, &Sample::default(), 99, &mut title);
    assert_eq!(
        *t.pad().0,
        PadOut {
            buttons: 1 << 3,
            ..PadOut::default()
        }
    );
    t.step(&l, &Sample::default(), 100, &mut title);
    assert_eq!(*t.pad().0, PadOut::default());
}

#[test]
fn while_the_wheel_is_open_the_mouse_is_its_pointer_and_keys_win_over_it() {
    let l = load(NATIVE);
    let (mut t, mut title) = (Tick::new(), foot());
    let at = |d: &[Drive], name| {
        d.iter()
            .find(|d| usize::from(d.id) == id(name))
            .map(|d| d.cur)
    };
    let s = |names: &[&str], dx, dy| Sample {
        motion: (dx, dy),
        ..keys(names)
    };
    // Its native key holds it; 100 counts: 0.4 right, on the pointer's actions and the right stick.
    let d = t.step(&l, &s(&["Tab"], 100, 0), 0, &mut title).to_vec();
    assert!((at(&d, "HUD_QUICK_SELECT_RIGHT_AXIS_X").unwrap() - 0.4).abs() < 1e-6);
    assert!((at(&d, "RADIAL_MENU_NAV_LR").unwrap() - 0.4).abs() < 1e-6);
    assert_eq!(at(&d, "RADIAL_MENU_NAV_UD"), None);
    assert!(
        t.pad()
            .0
            .right
            .is_some_and(|(x, y)| (x - 0.4).abs() < 1e-6 && y == 0.0)
    );
    // Far up: on the circle (+ down, as the mouse).
    t.step(&l, &s(&["Tab"], 0, -1000), 16, &mut title);
    let (x, y) = t.pad().0.right.unwrap();
    assert!((x * x + y * y - 1.0).abs() < 1e-5 && y < -0.99);
    // A key's right stick wins over the pointer.
    t.step(&l, &s(&["Tab", "U"], 0, 0), 32, &mut title);
    assert_eq!(t.pad().0.right, Some((0.0, -1.0)));
    // Shut, then opened by pad:LB: the pointer starts in the middle (0.2 is not yet past 0.3).
    t.step(&l, &Sample::default(), 48, &mut title);
    assert_eq!(t.pad().0.right, None);
    let d = t.step(&l, &s(&["L"], 50, 0), 64, &mut title).to_vec();
    assert_eq!(t.pad().0.right, None);
    assert_eq!(at(&d, "RADIAL_MENU_NAV_LR").unwrap_or(0.0), 0.0);
    // Not in menus.
    title.play.own_pad = false;
    t.step(&l, &s(&["Tab"], 500, 0), 80, &mut title);
    assert_eq!(t.pad().0.right, None);
}

#[test]
fn a_menu_arrow_holds_its_key_target_on_the_titles_keyboard_while_held() {
    let l = load("[menu : -]\nUp = key:W\n[foot]\nUp =\n");
    let (mut t, mut title) = (Tick::new(), foot());
    t.set_native(Some(3), true);
    title.play.own_pad = false;
    t.step(&l, &keys(&["Up"]), 0, &mut title);
    t.step(&l, &keys(&["Up"]), 16, &mut title);
    t.step(&l, &keys(&["Up"]), 400, &mut title);
    // Down once and held (the title repeats a held key itself), up on release.
    assert_eq!(pushed(&mut title), [(3, u16::from(b'W'), true)]);
    t.step(&l, &Sample::default(), 416, &mut title);
    assert_eq!(pushed(&mut title), [(3, u16::from(b'W'), false)]);
    // On foot the arrow presses nothing of larp's.
    title.play.own_pad = true;
    t.step(&l, &keys(&["Up"]), 432, &mut title);
    assert!(pushed(&mut title).is_empty());
}

#[test]
fn stand_in_keys_hand_over_one_by_one_and_all_once_native_input_is_live() {
    let l = load(NATIVE);
    let (mut t, mut title) = (Tick::new(), foot());
    let bit = |k: u8| 1u32 << STAND_IN_KEYS.iter().position(|&s| s == k).unwrap();
    let taken = |t: &mut Tick, title: &mut Fake| {
        t.step(&l, &Sample::default(), 0, title);
        t.pad().1
    };
    // Start-up menus, no keyboard yet: every stand-in presses the pad (a
    // `key:` binding cannot work yet, so Backspace stays B).
    title.play.own_pad = false;
    assert_eq!(taken(&mut t, &mut title), 0);
    // On foot: the keys the sections bind are theirs (Y jumps; an empty
    // binding does nothing), the others stay stand-ins.
    title.play.own_pad = true;
    assert_eq!(taken(&mut t, &mut title), bit(b'Y') | bit(0x26));
    // Keyboard attached: a `key:` binding works, so Backspace is the menu's.
    t.set_native(Some(3), false);
    title.play.own_pad = false;
    assert_eq!(taken(&mut t, &mut title), bit(0x08));
    // Native input live: all of them, everywhere.
    t.set_native(Some(3), true);
    assert_eq!(taken(&mut t, &mut title), 0x7F);
    title.play.own_pad = true;
    assert_eq!(taken(&mut t, &mut title), 0x7F);
    // The binding gave up (the title's lists are its own again): a `key:`
    // alias would press a key nothing reads, so Backspace is B again.
    t.set_native(Some(3), false);
    t.set_gave_up(true);
    title.play.own_pad = false;
    assert_eq!(taken(&mut t, &mut title), 0);
}

#[test]
fn once_the_binding_gave_up_key_targets_go_in_no_more_and_held_ones_come_up() {
    let l = load(NATIVE);
    let (mut t, mut title) = (Tick::new(), foot());
    t.set_native(Some(3), true);
    title.play.own_pad = false;
    t.step(&l, &keys(&["Space"]), 0, &mut title);
    assert_eq!(pushed(&mut title), [(3, 0x0D, true)]);
    t.set_native(Some(3), false);
    t.set_gave_up(true);
    t.step(&l, &keys(&["Space"]), 16, &mut title);
    assert_eq!(pushed(&mut title), [(3, 0x0D, false)]);
    t.step(&l, &keys(&["Backspace"]), 32, &mut title);
    assert!(pushed(&mut title).is_empty());
}

const WEAPONS: &str = "
[options]
aim_key = Mouse2
kind.0 = car
[foot]
1 = weapon:1
3 = weapon:3
5 = weapon:5
WheelUp = weapon:prev
WheelDown = weapon:next
Tab = OPEN_WHEEL_MENU
[car]
WheelDown = weapon:next
[map : -]
M = JUMP
";

fn armed() -> Fake {
    let item = |key, weapon| Item { guid: (u64::from(weapon), 1), key, weapon, ..Item::default() };
    Fake { inventory: vec![item(3, 0x10), item(3, 0x11), item(5, 0x30)], ..foot() }
}

fn tapped(d: &[Drive], name: &str) -> bool {
    d.iter().any(|d| usize::from(d.id) == id(name) && d.cur == 1.0)
}

#[test]
fn weapon_keys_equip_through_the_title_on_foot_and_cycle_their_items() {
    let l = load(WEAPONS);
    let (mut t, mut title) = (Tick::new(), armed());
    t.step(&l, &keys(&["3"]), 0, &mut title);
    assert!(t.notes().contains(&Note::WeaponSlots([0, 2, 0, 1, 0, 0, 0, 0])), "{:?}", t.notes());
    assert!(t.notes().contains(&Note::Equip { key: 3, weapon: 0x10, done: true }));
    // Held: no second press; let go and pressed again: the next sidearm.
    t.step(&l, &keys(&["3"]), 16, &mut title);
    t.step(&l, &Sample::default(), 32, &mut title);
    t.step(&l, &keys(&["3"]), 48, &mut title);
    t.step(&l, &keys(&["1"]), 64, &mut title);
    t.step(&l, &keys(&["5"]), 80, &mut title);
    assert_eq!(title.equips, [Some(0x10), Some(0x11), None, Some(0x30)]);
    // Nothing on 9 (not bound here either); a key with nothing: noted.
    let l2 = load(&WEAPONS.replace("5 = weapon:5", "5 = weapon:7"));
    t.step(&l2, &Sample::default(), 2990, &mut title);
    t.step(&l2, &keys(&["5"]), 3000, &mut title);
    assert!(t.notes().contains(&Note::EmptySlot(7)), "{:?}", t.notes());
    assert_eq!(title.equips.len(), 4);
}

#[test]
fn the_wheel_zooms_a_scope_falls_back_off_foot_and_waits_after_the_weapon_wheel() {
    let l = load(WEAPONS);
    let (mut t, mut title) = (Tick::new(), armed());
    // A notch after a frame without one (a press is a key down after up).
    let notch = |t: &mut Tick, title: &mut Fake, now| {
        t.step(&l, &Sample::default(), now - 10, title);
        let s = Sample {
            wheel: -1,
            ..Sample::default()
        };
        t.step(&l, &s, now, title).to_vec()
    };
    // A scope (or binoculars) up: zoom out on both pairs, nothing equipped.
    title.zoom = Some(0.3);
    let d = notch(&mut t, &mut title, 100);
    assert!(tapped(&d, "SNIPER_ZOOM_OUT_SECONDARY"), "{:?}", values(&d));
    assert!(tapped(&d, "SNIPER_ZOOM_OUT_ONLY"), "{:?}", values(&d));
    assert!(title.equips.is_empty());
    // No scope: the next weapon in the ring (unarmed -> 0x10).
    title.zoom = Some(1.0);
    notch(&mut t, &mut title, 1000);
    assert_eq!(title.equips, [Some(0x10)]);
    // The weapon wheel's key a moment ago: the step waits (noted once).
    t.step(&l, &keys(&["Tab"]), 2000, &mut title);
    t.step(&l, &Sample::default(), 2016, &mut title);
    notch(&mut t, &mut title, 2100);
    assert!(t.notes().contains(&Note::WheelStepSkipped));
    assert_eq!(title.equips.len(), 1);
    // In a car: the title's own next weapon, nothing equipped by larp.
    title.play = PlayState { own_pad: true, in_vehicle: true, driver: true, kind: 0 };
    let d = notch(&mut t, &mut title, 5000);
    assert!(tapped(&d, "SELECT_NEXT_WEAPON"), "{:?}", values(&d));
    assert!(t.notes().contains(&Note::WeaponFallback));
    assert_eq!(title.equips.len(), 1);
}

#[test]
fn an_unreadable_inventory_is_noted_once_and_equips_nothing() {
    let l = load(WEAPONS);
    let (mut t, mut title) = (Tick::new(), armed());
    title.inventory_err = Some(ScanError::Table);
    t.step(&l, &keys(&["3"]), 0, &mut title);
    assert!(t.notes().contains(&Note::Inventory(ScanError::Table)));
    assert!(t.notes().contains(&Note::EmptySlot(3)));
    t.step(&l, &Sample::default(), 16, &mut title);
    t.step(&l, &keys(&["3"]), 2100, &mut title);
    assert!(!t.notes().contains(&Note::Inventory(ScanError::Table)), "once per reason");
    assert!(title.equips.is_empty());
    // Readable again: the slots fill and the key equips.
    title.inventory_err = None;
    t.step(&l, &Sample::default(), 4200, &mut title);
    t.step(&l, &keys(&["3"]), 4216, &mut title);
    assert_eq!(title.equips, [Some(0x10)]);
}

#[test]
fn on_the_map_its_layer_goes_in_front_and_the_mouse_is_the_maps() {
    let l = load(WEAPONS);
    let (mut t, mut title) = (Tick::new(), foot());
    title.map = true;
    title.play.own_pad = false;
    let s = Sample { motion: (300, 0), ..keys(&["M", "Tab"]) };
    let d = t.step(&l, &s, 0, &mut title).to_vec();
    assert!(values(&d).contains(&(id("JUMP"), 1.0, 0.0)), "[map] in front");
    assert_eq!(t.mouse(), (Owner::Map, false));
    assert_eq!(t.pad().0.right, None, "no weapon wheel pointer on the map");
}

#[test]
fn one_consumer_has_the_mouse_each_frame() {
    let l = load(&NATIVE.replace("tap_ms = 100", "tap_ms = 100
aim_key = Mouse2"));
    let (mut t, mut title) = (Tick::new(), foot());
    let s = |names: &[&str]| Sample { motion: (200, 0), ..keys(names) };
    t.step(&l, &s(&[]), 0, &mut title);
    assert_eq!(t.mouse(), (Owner::Camera, false));
    t.step(&l, &s(&["Mouse2"]), 16, &mut title);
    assert_eq!(t.mouse(), (Owner::Camera, true), "aiming on foot");
    t.step(&l, &s(&["Tab", "Mouse2"]), 32, &mut title);
    assert_eq!(t.mouse(), (Owner::Wheel, false), "the wheel's pointer; no aim sensitivity");
    // A minigame: its stick, never the wheel's pointer too.
    title.minigame_reads = true;
    t.step(&l, &s(&["Tab"]), 48, &mut title);
    t.step(&l, &s(&["Tab"]), 64, &mut title);
    assert_eq!(t.mouse().0, Owner::Minigame);
    assert_eq!(t.pad().0.right, None);
    // A menu: the title's; the map: mapmouse's.
    title.minigame_reads = false;
    title.play.own_pad = false;
    for f in 0..8 {
        t.step(&l, &s(&["Tab"]), 80 + 16 * f, &mut title);
    }
    assert_eq!(t.mouse().0, Owner::Menu);
    title.map = true;
    t.step(&l, &s(&[]), 300, &mut title);
    assert_eq!(t.mouse().0, Owner::Map);
}

#[path = "tick_menu_tests.rs"]
mod menu_mouse;

#[path = "tick_native_tests.rs"]
mod native_mouse;
