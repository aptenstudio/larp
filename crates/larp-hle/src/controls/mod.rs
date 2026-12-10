//! The native keyboard & mouse controls (`LARP_CONTROLS=native`): keys and
//! the mouse drive the title's own control actions, per player state, as
//! `controls.native.ini` says, instead of a stand-in pad. A controller still
//! works as it does in every mode.
//!
//! How: the title's reads of an action's value (current, previous, history)
//! and of its pressed bit are hooked ([`inject`]); once per input frame,
//! inside the title's right-stick pad write, [`tick`] works out what the held
//! keys drive and publishes it for those reads, puts `key:` targets into the
//! title's own input queue, and its `pad:` targets on the pad ([`output`]).
//! Every 250 ms, on the same thread, [`bind`] points the `[native]` actions'
//! mappings at lists of keys of ours, and the hidden mappings [`srclookup`]
//! caught. Everything is checked against the build's table
//! (`larp_game::controls`) before a byte is written; on any mismatch nothing
//! is, and the mode works as `mnk` ([`install`]).
//!
//! The mouse in the title's menus ([`menu`], [`menu_walk`]) is an optional
//! group: on a mismatch it stays out and the rest is on.
//!
//! Stages A to D of the port of truekeys (github.com/FiveNine/truekeys @ af58f67).
//! The ported files say so at their top; truekeys carries this notice:
//!
//! MIT License
//!
//! Copyright (c) 2026 the truekeys contributors
//!
//! Permission is hereby granted, free of charge, to any person obtaining a
//! copy of this software and associated documentation files (the
//! "Software"), to deal in the Software without restriction, including
//! without limitation the rights to use, copy, modify, merge, publish,
//! distribute, sublicense, and/or sell copies of the Software, and to permit
//! persons to whom the Software is furnished to do so, subject to the
//! following conditions:
//!
//! The above copyright notice and this permission notice shall be included
//! in all copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS
//! OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
//! MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN
//! NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
//! DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
//! OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE
//! USE OR OTHER DEALINGS IN THE SOFTWARE.

pub mod bind;
pub mod chain;
pub mod config;
pub mod icons;
pub mod inject;
mod install;
pub mod keys;
pub mod menu;
pub mod menu_walk;
pub mod note;
pub mod output;
pub mod owner;
pub mod prompts;
pub mod sampling;
pub mod srclookup;
pub mod state;
pub mod tick;
pub mod trace;
pub mod weapons;

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

pub use install::install;

/// The bindings file written when there is none.
pub const DEFAULT_INI: &str = include_str!("default.ini");
/// The bindings file's name, next to `controls.ini`.
pub const INI: &str = "controls.native.ini";

static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Whether the native controls' hooks are in (`LARP_CONTROLS=native` on a
/// build they know).
pub fn installed() -> bool {
    INSTALLED.load(Ordering::Acquire)
}

/// The per-frame step's state, the bindings it uses, and the title.
struct Step {
    tick: Box<tick::Tick>,
    cfg: Arc<tick::Loaded>,
    title: state::LiveTitle,
    /// The `[native]` bindings (fixed from start-up) and the pass that puts them in.
    plan: bind::Plan,
    binder: Box<bind::Binder>,
}

static STEP: Mutex<Option<Step>> = Mutex::new(None);
/// The newest bindings (the watcher thread swaps them; the step picks them up).
static CONFIG: Mutex<Option<Arc<tick::Loaded>>> = Mutex::new(None);
pub(crate) static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// One input frame, on the title's input thread (from the right-stick pad
/// write). Never waits: a frame whose state is busy is skipped, and its
/// input goes to the next.
fn on_frame() {
    let Ok(mut guard) = STEP.try_lock() else {
        return;
    };
    let Some(step) = guard.as_mut() else { return };
    if let Ok(newest) = CONFIG.try_lock()
        && let Some(newest) = newest.as_ref()
        && newest.generation != step.cfg.generation
    {
        // The watcher keeps the old one until it is ours alone: nothing is freed here.
        step.cfg = Arc::clone(newest);
    }
    let now = START.elapsed().as_millis() as u64;
    // trace_reads: applied with the bindings it comes with.
    trace::set(step.cfg.cfg.trace_reads);
    if trace::on() {
        use state::Title;
        trace::thread_seen(trace::Site::Step);
        let off = step.title.table.layout.action_state;
        let array = step.title.action_array();
        let player = state::state_index(step.tick.state_name());
        let title = &mut step.title;
        trace::frame(now, player, array, |id| title.action_state(id), off);
    }
    // The native binding pass: on the title's input thread, inside its pad
    // update (where truekeys runs it too), between two of the mapper's own
    // frames; from the watcher thread it would race the title's updates of
    // the same mappings, and the event queue it feeds.
    // pad_turn (on by default): a controller in use gets the bound
    // mappings; otherwise the keys keep them, as before.
    if step.plan.pad_turn != bind::PadTurn::Off {
        step.binder
            .set_pad_turn(crate::modules::gameinput::pad_turn());
    }
    // pad_turn = slow: a step is written only once the log has the earlier
    // ones (the watcher drained the notes), so the last step named before a
    // crash is the last written, or the one before it.
    let held = step.plan.pad_turn == bind::PadTurn::Slow && notes::pending();
    if step.binder.due(now) && !held {
        let table = step.title.table;
        step.binder
            .pass(&mut step.title, &step.plan, table, now, srclookup::take);
        for &n in step.binder.notes() {
            notes::push(n);
        }
    }
    step.tick
        .set_native(step.binder.keyboard(), step.binder.live());
    step.tick.set_gave_up(step.binder.gave_up());
    prompts::publish_binder(step.binder.live(), step.binder.gave_up());
    let sample = sampling::take();
    inject::publish(step.tick.step(&step.cfg, &sample, now, &mut step.title));
    let (pad, taken) = step.tick.pad();
    output::publish(pad, taken);
    let (who, aiming) = step.tick.mouse();
    owner::publish(who, aiming);
    // The Windows cursor for a title menu (larp's capture lets go), and none
    // remembered once the menu mouse is off.
    owner::publish_menu_cursor(step.tick.menu_cursor());
    if !step.tick.menu_on() {
        sampling::forget_pointer();
    }
    for &n in step.tick.notes() {
        notes::push(n);
    }
}

/// The step's notes for the log, from the title's thread to the watcher's:
/// a fixed ring of encoded notes (a full ring drops the newest).
mod notes {
    use super::tick::{Note, Refusal};
    use super::*;

    static RING: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
    static HEAD: AtomicUsize = AtomicUsize::new(0);
    static TAIL: AtomicUsize = AtomicUsize::new(0);

    pub fn encode(n: Note) -> u64 {
        let (tag, payload): (u64, u64) = match n {
            Note::State { state, kind } => (
                1,
                u64::from(state) | kind.map_or(0, |k| 0x100 | u64::from(k) << 16),
            ),
            Note::Toggle { key, on } => (2, u64::from(key) | u64::from(on) << 16),
            Note::TogglesOff => (3, 0),
            Note::Throttle(pct) => (4, u64::from(pct)),
            Note::ThrottleBack => (5, 0),
            Note::Minigame(open) => (6, u64::from(open)),
            Note::Keyboard(dev) => (7, u64::from(dev)),
            Note::Bound { fresh, again } => (8, u64::from(fresh) | u64::from(again) << 16),
            Note::NoMapping(id) => (9, u64::from(id)),
            Note::AxisCount { id, halves, count } => (
                10,
                u64::from(id) | u64::from(halves) << 16 | u64::from(count) << 24,
            ),
            Note::OddMapping(id) => (11, u64::from(id)),
            Note::Refused(why) => (12, why as u64),
            Note::Hidden { binding, key } => (13, u64::from(binding) | u64::from(key) << 32),
            Note::ListsFull => (14, 0),
            Note::WeaponSlots(n) => (
                15,
                n.iter()
                    .enumerate()
                    .fold(0, |all, (i, &c)| all | u64::from(c.min(15)) << (4 * i)),
            ),
            Note::Equip { key, weapon, done } => (
                16,
                u64::from(weapon) | u64::from(key) << 32 | u64::from(done) << 40,
            ),
            Note::EmptySlot(key) => (17, u64::from(key)),
            Note::WeaponFallback => (18, 0),
            Note::WheelStepSkipped => (19, 0),
            Note::Inventory(why) => (20, why as u64),
            Note::MenuMouse(on) => (21, u64::from(on)),
            Note::PassSkipped => (22, 0),
            Note::PadReplaced(id) => (23, u64::from(id)),
            Note::Turn { pad, n } => (25, u64::from(n) | u64::from(pad) << 16),
            Note::TurnStep { at, id } => (26, u64::from(at) | u64::from(id) << 16),
            Note::EquipSlots { slots, n } => (
                24,
                slots
                    .iter()
                    .enumerate()
                    .fold(u64::from(n), |a, (i, &s)| a | u64::from(s) << (8 * (i + 1))),
            ),
        };
        tag << 56 | payload
    }

    pub fn decode(e: u64) -> Option<Note> {
        let p = e & 0x00FF_FFFF_FFFF_FFFF;
        Some(match e >> 56 {
            1 => Note::State {
                state: p as u8,
                kind: (p & 0x100 != 0).then_some((p >> 16) as u8),
            },
            2 => Note::Toggle {
                key: p as u16,
                on: p >> 16 & 1 != 0,
            },
            3 => Note::TogglesOff,
            4 => Note::Throttle(p as u8),
            5 => Note::ThrottleBack,
            6 => Note::Minigame(p != 0),
            7 => Note::Keyboard(p as u8),
            8 => Note::Bound {
                fresh: p as u16,
                again: (p >> 16) as u16,
            },
            9 => Note::NoMapping(p as u16),
            10 => Note::AxisCount {
                id: p as u16,
                halves: (p >> 16) as u8,
                count: (p >> 24) as u8,
            },
            11 => Note::OddMapping(p as u16),
            12 => Note::Refused(*Refusal::ALL.get(p as usize)?),
            13 => Note::Hidden {
                binding: p as u32,
                key: (p >> 32) as u16,
            },
            14 => Note::ListsFull,
            15 => Note::WeaponSlots(std::array::from_fn(|i| (p >> (4 * i) & 0xF) as u8)),
            16 => Note::Equip {
                weapon: p as u32,
                key: (p >> 32) as u8,
                done: p >> 40 & 1 != 0,
            },
            17 => Note::EmptySlot(p as u8),
            18 => Note::WeaponFallback,
            19 => Note::WheelStepSkipped,
            20 => Note::Inventory(*weapons::ScanError::ALL.get(p as usize)?),
            21 => Note::MenuMouse(p != 0),
            22 => Note::PassSkipped,
            23 => Note::PadReplaced(p as u16),
            25 => Note::Turn {
                pad: p >> 16 & 1 != 0,
                n: p as u16,
            },
            26 => Note::TurnStep {
                at: p as u16,
                id: (p >> 16) as u16,
            },
            24 => Note::EquipSlots {
                slots: std::array::from_fn(|i| (p >> (8 * (i + 1))) as u8),
                n: p as u8,
            },
            _ => return None,
        })
    }

    pub fn push(n: Note) {
        let head = HEAD.load(Ordering::Relaxed);
        if head.wrapping_sub(TAIL.load(Ordering::Acquire)) >= RING.len() {
            return;
        }
        RING[head % RING.len()].store(encode(n), Ordering::Relaxed);
        HEAD.store(head.wrapping_add(1), Ordering::Release);
    }

    /// Notes the watcher has not logged yet.
    pub fn pending() -> bool {
        HEAD.load(Ordering::Acquire) != TAIL.load(Ordering::Acquire)
    }

    pub fn drain(mut f: impl FnMut(Note)) {
        let (tail, head) = (TAIL.load(Ordering::Relaxed), HEAD.load(Ordering::Acquire));
        let mut at = tail;
        while at != head {
            if let Some(n) = decode(RING[at % RING.len()].load(Ordering::Relaxed)) {
                f(n);
            }
            at = at.wrapping_add(1);
        }
        TAIL.store(head, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::config::{Config, What};
    use super::keys::key_code;
    use super::tick::{Note, Refusal};

    #[test]
    fn notes_cross_the_ring_unchanged_and_in_order() {
        let all = [
            Note::State {
                state: 3,
                kind: Some(9),
            },
            Note::State {
                state: 1,
                kind: None,
            },
            Note::Toggle {
                key: 0x101,
                on: true,
            },
            Note::Toggle {
                key: 0x51,
                on: false,
            },
            Note::TogglesOff,
            Note::Throttle(95),
            Note::ThrottleBack,
            Note::Minigame(true),
            Note::Keyboard(3),
            Note::Bound {
                fresh: 41,
                again: 2,
            },
            Note::NoMapping(0x3ff),
            Note::AxisCount {
                id: 0x12a,
                halves: 2,
                count: 1,
            },
            Note::OddMapping(7),
            Note::PadReplaced(0x3fe),
            Note::EquipSlots {
                slots: [1, 255, 0, 4, 9, 2],
                n: 6,
            },
            Note::Refused(Refusal::Keyboard),
            Note::Refused(Refusal::MapperClass),
            Note::Hidden {
                binding: 0x0002_02B5,
                key: 0x7E,
            },
            Note::ListsFull,
            Note::PassSkipped,
            Note::Turn { pad: true, n: 481 },
            Note::Turn { pad: false, n: 2 },
            Note::TurnStep { at: 484, id: 0x3fe },
            Note::TurnStep {
                at: 0,
                id: u16::MAX,
            },
            Note::WeaponSlots([2, 1, 0, 15, 3, 0, 0, 1]),
            Note::Equip {
                key: 5,
                weapon: 0xA271_9263,
                done: true,
            },
            Note::Equip {
                key: 1,
                weapon: 0,
                done: false,
            },
            Note::EmptySlot(7),
            Note::WeaponFallback,
            Note::WheelStepSkipped,
            Note::Inventory(super::weapons::ScanError::Table),
            Note::MenuMouse(true),
            Note::MenuMouse(false),
        ];
        // The ring holds 64; the default notes are well under.
        for n in all {
            assert_eq!(super::notes::decode(super::notes::encode(n)), Some(n));
            super::notes::push(n);
        }
        let mut out = Vec::new();
        super::notes::drain(|n| out.push(n));
        assert_eq!(out, all);
        assert_eq!(super::notes::decode(0), None);
    }

    fn default_file() -> Config {
        let (c, notes) = Config::parse(super::DEFAULT_INI);
        assert!(notes.is_empty(), "{notes:?}");
        c
    }

    #[test]
    fn the_default_file_binds_none_of_larps_own_hotkeys() {
        use crate::modules::gameinput::mouse::RESERVED_KEYS;
        let c = default_file();
        let mut used: Vec<(String, u16)> = c
            .sections
            .iter()
            .flat_map(|s| s.binds.iter().map(|(k, _)| (format!("[{}]", s.name), *k)))
            .collect();
        used.extend(c.keybind.iter().map(|(a, k)| (format!("[native] {a}"), *k)));
        used.extend(c.aim_key.map(|k| ("aim_key".to_owned(), k)));
        for (code, name) in RESERVED_KEYS {
            let hits: Vec<&String> = used.iter().filter(|(_, k)| *k == code).map(|(w, _)| w).collect();
            assert!(hits.is_empty(), "{name} is larp's own key but bound in {hits:?}");
        }
        // The check sees a collision when there is one.
        let (bad, _) = Config::parse("[foot]
F8 = JUMP
[native]
F9 = PHONE
");
        assert!(bad.sections[0].binds.iter().any(|(k, _)| RESERVED_KEYS.iter().any(|r| r.0 == *k)));
        assert!(bad.keybind.iter().any(|(_, k)| *k == 0x78));
    }

    #[test]
    fn the_default_file_parses_cleanly_and_every_state_has_sections() {
        let c = default_file();
        for state in [
            "foot",
            "car",
            "motorbike",
            "bicycle",
            "boat",
            "heli",
            "plane",
            "passenger",
        ] {
            assert!(!c.chain(state, false).as_slice().is_empty(), "{state}");
        }
        assert!(c.ignored.is_empty(), "{:?}", c.ignored);
        assert_eq!(c.kind_section(5), Some("heli"));
    }

    #[test]
    fn default_dpad_holds_have_both_halves() {
        // The phone and the radar: tap and hold on one key each, natively;
        // neither key presses an arrow, and flying keeps the arrows' D-pad jobs.
        let c = default_file();
        let on = |a: &str, k: &str| {
            c.keybind
                .iter()
                .any(|(n, kk)| n == a && *kk == key_code(k).unwrap())
        };
        assert!(on("PHONE", "N"));
        assert!(
            ["SELECT_RADAR_MODE", "MAINTAIN_RADAR_MODE", "REVEAL_HUD"]
                .iter()
                .all(|a| on(a, "Z"))
        );
        for state in ["foot", "car"] {
            let chain = c.chain(state, false);
            for k in ["N", "Z", "Up", "Down"] {
                let presses = c
                    .lookup(&chain, key_code(k).unwrap())
                    .is_some_and(|t| t.iter().any(|t| matches!(t.what, What::Key(_))));
                assert!(!presses, "{state}: {k} presses no other key");
            }
        }
        for state in ["heli", "plane"] {
            let chain = c.chain(state, false);
            for k in ["Up", "Down", "Left", "Right"] {
                assert!(
                    c.lookup(&chain, key_code(k).unwrap()).is_none(),
                    "{state}: {k} doesn't fly"
                );
            }
            assert!(
                c.lookup(&chain, key_code("Num8").unwrap()).is_some(),
                "{state}: Num8 pitches"
            );
        }
    }

    #[test]
    fn default_vehicle_e_talks_and_r_also_melees_on_foot() {
        let c = default_file();
        let e = key_code("E").unwrap();
        for state in ["car", "boat", "passenger"] {
            let t = c.lookup(&c.chain(state, false), e).expect("E in a vehicle");
            assert!(
                t.iter()
                    .any(|t| matches!(&t.what, What::Layer(n) if n == "talk")),
                "{state}"
            );
        }
        for state in ["heli", "plane"] {
            assert!(
                c.lookup(&c.chain(state, false), e)
                    .is_none_or(|t| t.is_empty()),
                "{state}"
            );
        }
        let r = key_code("R").unwrap();
        for aim in [false, true] {
            let t = c.lookup(&c.chain("foot", aim), r).expect("R on foot");
            assert!(
                t.iter().any(
                    |t| matches!(&t.what, What::Action(n, _, _) if n == "MELEE_ATTACK_HOLD_ON")
                )
            );
        }
        assert!(c.lookup(&c.chain("car", false), r).is_none());
    }
}
