//! Ported from truekeys (crates/controls/src/lib.rs `play_state`,
//! `state_name`, `action_state_in`, and hooks.rs `minigame_seen`; MIT,
//! Copyright (c) 2026 the truekeys contributors, github.com/FiveNine/truekeys
//! @ af58f67). The licence is in `super`.
//!
//! Where the player is (the section the keys are looked up in), the title's
//! action states, and whether a lockpick minigame is open: read on the
//! title's input thread, during the per-frame step.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use larp_game::controls::Controls;

use super::weapons::{self, Found, Item, LiveMem, ScanError};

/// The player: whether the title's gameplay pad is the player's own (not a
/// menu or cutscene that took it), in a vehicle, its driver, and the
/// vehicle's kind byte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayState {
    pub own_pad: bool,
    pub in_vehicle: bool,
    pub driver: bool,
    pub kind: u8,
}

/// The state names, in the order [`state_index`] numbers them.
pub const STATES: [&str; 10] = [
    "menu",
    "foot",
    "passenger",
    "car",
    "motorbike",
    "bicycle",
    "boat",
    "heli",
    "plane",
    "vehicle",
];

pub fn state_index(name: &str) -> u8 {
    STATES.iter().position(|s| *s == name).unwrap_or(0) as u8
}

/// The section a player state starts its lookup at.
pub fn state_name(cfg: &super::config::Config, p: PlayState) -> &'static str {
    if !p.own_pad {
        return "menu";
    }
    if !p.in_vehicle {
        return "foot";
    }
    if !p.driver {
        return "passenger";
    }
    match cfg.kind_section(p.kind) {
        Some(s) => STATES[3..9]
            .iter()
            .find(|n| **n == s)
            .copied()
            .unwrap_or("vehicle"),
        None => "vehicle",
    }
}

/// What the per-frame step reads of the title.
pub trait Title {
    fn play_state(&mut self) -> PlayState;
    /// The state of action `id` in the player's controls, if the current
    /// control scheme binds it.
    fn action_state(&mut self, id: usize) -> Option<usize>;
    /// The title's input clock (ms): what history entries are stamped with.
    fn input_clock(&mut self) -> u32;
    /// Watch these (lockpick) action states from now on, in frame `frame`;
    /// returns the last frame one of them was read in (0: never).
    fn minigame(&mut self, states: [usize; 6], frame: u32) -> u32;
    /// Puts key (or mouse button) `code` down or up in the title's own
    /// input queue, on keyboard device `dev`.
    fn push_key(&mut self, dev: u8, code: u16, down: bool);
    /// Whether the world map is open (`crate::mapmouse` has the mouse there).
    fn map_open(&mut self) -> bool;
    /// The look camera's zoom lately (about 1 on foot, lower through a scope).
    fn look_zoom(&mut self) -> Option<f32>;
    /// The weapon hash in the player's hand, if known, and the unarmed one.
    fn in_hand(&mut self) -> (Option<u32>, u32);
    /// The player's right-hand items (`super::weapons::scan`).
    fn inventory(&mut self, out: &mut Found) -> Result<(), ScanError>;
    /// Equips `item` (None: unarmed); whether the title's equip function ran.
    fn equip(&mut self, item: Option<&Item>) -> bool;
    /// `trace_reads`: whether the equip function's guid check would find
    /// `guid` among its slots (reads only; None: not known).
    fn in_equip_check(&mut self, _guid: (u64, u64)) -> Option<bool> {
        None
    }
    /// The menu mouse's seam with the title's UI thread, when its hooks are in.
    fn menu(&self) -> Option<&'static super::menu_walk::Seam> {
        None
    }
}

// --- Minigame detection --------------------------------------------------------
// The lockpick minigames read the LOCKPICK_* stick actions; any read of one
// stamps the frame, so the step knows a minigame is open.

static MINIGAME_STATES: [AtomicUsize; 6] = [const { AtomicUsize::new(0) }; 6];
static MINIGAME_FRAME: AtomicU32 = AtomicU32::new(0);
static FRAME: AtomicU32 = AtomicU32::new(0);

/// Called by the row-read hooks for every row-0 read.
#[inline]
pub fn minigame_seen(state: usize) {
    if state != 0
        && MINIGAME_STATES
            .iter()
            .any(|s| s.load(Ordering::Relaxed) == state)
    {
        MINIGAME_FRAME.store(FRAME.load(Ordering::Relaxed), Ordering::Relaxed);
    }
}

fn watch_minigame(states: [usize; 6], frame: u32) -> u32 {
    for (slot, s) in MINIGAME_STATES.iter().zip(states) {
        slot.store(s, Ordering::Relaxed);
    }
    FRAME.store(frame, Ordering::Relaxed);
    MINIGAME_FRAME.load(Ordering::Relaxed)
}

/// The title itself, mapped at `base`, with the build's table.
pub struct LiveTitle {
    pub base: usize,
    pub table: &'static Controls,
}

impl LiveTitle {
    fn at<T>(&self, rva: u32) -> T {
        // SAFETY: a function of the verified build, called by its own signature.
        unsafe { std::mem::transmute_copy(&(self.base + rva as usize)) }
    }

    /// The player controls' action array: (start, stride, count).
    pub fn action_array(&self) -> (usize, usize, usize) {
        let (c, l) = (self.table, &self.table.layout);
        let pad = self.base + c.pad_one as usize;
        // SAFETY: the action array's head, in the verified build's player controls (image data).
        unsafe {
            (
                ((pad + l.pad_actions) as *const usize).read_unaligned(),
                l.action_stride,
                ((pad + l.pad_action_count) as *const u32).read_unaligned() as usize,
            )
        }
    }
}

impl Title for LiveTitle {
    fn menu(&self) -> Option<&'static super::menu_walk::Seam> {
        super::menu::seam()
    }

    fn play_state(&mut self) -> PlayState {
        let (c, l) = (self.table, &self.table.layout);
        let pad_of: unsafe extern "system" fn(*const u8, u8) -> *const u8 =
            self.at(c.gameplay_pad_of_ped.at);
        let vehicle_of: unsafe extern "system" fn(u32) -> *const u8 = self.at(c.vehicle_of_ped.at);
        let driver_of: unsafe extern "system" fn(u32) -> *const u8 =
            self.at(c.driver_of_vehicle.at);
        // SAFETY: the verified build's player pointer and helpers, on its input thread.
        unsafe {
            let player = ((self.base + c.local_player as usize) as *const *const u8).read();
            if player.is_null() {
                return PlayState::default();
            }
            let own_pad = pad_of(player, 1) as usize == self.base + c.pad_one as usize;
            let vehicle = vehicle_of(player.add(l.entity_handle).cast::<u32>().read_unaligned());
            if vehicle.is_null() {
                return PlayState {
                    own_pad,
                    ..Default::default()
                };
            }
            let driver =
                driver_of(vehicle.add(l.entity_handle).cast::<u32>().read_unaligned()) == player;
            PlayState {
                own_pad,
                in_vehicle: true,
                driver,
                kind: vehicle.add(l.vehicle_kind).read(),
            }
        }
    }

    fn action_state(&mut self, id: usize) -> Option<usize> {
        let (c, l) = (self.table, &self.table.layout);
        if id >= c.actions {
            return None;
        }
        let resolve: unsafe extern "system" fn(*const u8, u8, u16, u8) -> *const u8 =
            self.at(c.resolve_action.at);
        // SAFETY: the verified build's player controls and its action lookup.
        unsafe {
            let pad = (self.base + c.pad_one as usize) as *const u8;
            let binding = pad.add(l.pad_bindings + 4 * id);
            let actions = pad.add(l.pad_actions).cast::<*const u8>().read_unaligned();
            let scheme = pad.add(l.pad_scheme).read();
            let index = binding.cast::<u16>().read_unaligned();
            let binding_scheme = binding.add(2).read();
            if actions.is_null() || index == 0 || binding_scheme == 0 {
                return None;
            }
            // Not checked: the action's flags (they drop out now and then); the
            // title's own enable check after the row read still applies.
            let a = resolve(actions, scheme, index, binding_scheme);
            (!a.is_null()).then(|| a as usize + l.action_state)
        }
    }

    fn input_clock(&mut self) -> u32 {
        // SAFETY: a u32 in the verified build's data.
        unsafe { ((self.base + self.table.input_clock as usize) as *const u32).read_unaligned() }
    }

    fn minigame(&mut self, states: [usize; 6], frame: u32) -> u32 {
        watch_minigame(states, frame)
    }

    fn push_key(&mut self, dev: u8, code: u16, down: bool) {
        let ev = super::bind::key_event(dev, code, down, &self.table.layout);
        self.push_event(&ev);
    }

    fn map_open(&mut self) -> bool {
        crate::mapmouse::is_map_active()
    }

    fn look_zoom(&mut self) -> Option<f32> {
        crate::mousehook::look_zoom()
    }

    fn in_hand(&mut self) -> (Option<u32>, u32) {
        (crate::vehicle::equipped_weapon_hash(), self.table.weapons.unarmed)
    }

    fn inventory(&mut self, out: &mut Found) -> Result<(), ScanError> {
        let player = self.base + self.table.local_player as usize;
        weapons::scan(&LiveMem, &self.table.weapons, self.base, player, out)
    }

    fn equip(&mut self, item: Option<&Item>) -> bool {
        let player = self.base + self.table.local_player as usize;
        // SAFETY: the verified build's image, its player pointer and weapons table.
        unsafe { weapons::equip(&self.table.weapons, self.base, player, item) }.is_some()
    }

    fn in_equip_check(&mut self, guid: (u64, u64)) -> Option<bool> {
        if !super::trace::equip_check_ok() {
            return None;
        }
        let player = self.base + self.table.local_player as usize;
        weapons::in_equip_check(&LiveMem, &self.table.weapons, self.base, player, guid).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::super::config::Config;
    use super::*;

    #[test]
    fn the_player_state_names_its_section() {
        let (cfg, _) = Config::parse("[options]\nkind.0 = car\nkind.5 = heli\nkind.6 = nonsense\n");
        let p = |own_pad, in_vehicle, driver, kind| PlayState {
            own_pad,
            in_vehicle,
            driver,
            kind,
        };
        assert_eq!(state_name(&cfg, p(false, true, true, 0)), "menu");
        assert_eq!(state_name(&cfg, p(true, false, false, 0)), "foot");
        assert_eq!(state_name(&cfg, p(true, true, false, 0)), "passenger");
        assert_eq!(state_name(&cfg, p(true, true, true, 0)), "car");
        assert_eq!(state_name(&cfg, p(true, true, true, 5)), "heli");
        // A kind the file names a section no state has, or none: any vehicle.
        assert_eq!(state_name(&cfg, p(true, true, true, 6)), "vehicle");
        assert_eq!(state_name(&cfg, p(true, true, true, 9)), "vehicle");
        assert_eq!(STATES[usize::from(state_index("heli"))], "heli");
        assert_eq!(state_index("nowhere"), 0);
    }

    #[test]
    fn a_read_of_a_watched_state_stamps_the_frame() {
        assert_eq!(watch_minigame([0x100, 0x200, 0, 0, 0, 0], 41), 0);
        minigame_seen(0x300);
        minigame_seen(0);
        assert_eq!(watch_minigame([0x100, 0x200, 0, 0, 0, 0], 42), 0);
        minigame_seen(0x200);
        assert_eq!(watch_minigame([0; 6], 43), 42);
        minigame_seen(0x200);
        assert_eq!(watch_minigame([0; 6], 44), 42);
    }
}
