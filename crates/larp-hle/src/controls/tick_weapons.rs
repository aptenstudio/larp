//! Ported from truekeys (crates/controls/src/lib.rs `weapon_press` and the
//! slots' sync in `tick`, MIT, Copyright (c) 2026 the truekeys contributors,
//! github.com/FiveNine/truekeys @ af58f67). The licence is in `super::super`.
//!
//! The step's `weapon:` presses (a part of [`Tick`]): the inventory read
//! again every 2 s on foot, then each press equips, taps a title action, or
//! is noted ([`super::super::weapons`]).
//!
//! **Threads (unverified).** The equip call runs here, on the title's input
//! thread, inside its pad update. Whether every one of the title's own equip
//! callers runs on that thread too, or under the same lock, is not shown:
//! the lock at RVA 0x7451410 (a lock object in the image's data, taken with
//! 0x4B40 and let go with 0x4D9DAB0) is held around one batch of system
//! updates (0x5389E0) and at about fifteen other places, and nothing ties
//! the pad update (0x7A4150) or the ninety-odd equip callers to it. So a
//! weapon key and the title's own equip at the same moment are not proven
//! apart. `trace_reads` logs the step's thread for a run to compare against
//! (`super::super::trace`).

use super::super::config::WeaponOp;
use super::super::state::Title;
use super::super::weapons::{self, Press, SYNC_MS, Tap};
use super::super::trace;
use super::{Loaded, Note, Tick};

/// An equipped item's slots, for the log (each at most 255).
pub(super) fn equip_slots(i: &weapons::Item) -> Note {
    let n = usize::from(i.nslots).min(6);
    let mut slots = [0u8; 6];
    for (o, &s) in slots.iter_mut().zip(&i.slots[..n]) {
        *o = s.min(255) as u8;
    }
    Note::EquipSlots { slots, n: n as u8 }
}

/// `weapon:next` / `prev` wait this long after the weapon wheel's key (ms):
/// its own clicks and scrolls pick in it.
const WHEEL_UI_MS: u64 = 500;

impl Tick {
    /// A `weapon:` target pressed this frame (more than 8 in one frame: dropped).
    pub(super) fn queue_weapon(&mut self, op: WeaponOp) {
        if self.weapon_ops_n < self.weapon_ops.len() {
            self.weapon_ops[self.weapon_ops_n] = op;
            self.weapon_ops_n += 1;
        }
    }

    /// This frame's `weapon:` presses. `on_foot`: the player's state is
    /// `foot` (the only one where the slots equip).
    pub(super) fn weapon_presses(&mut self, l: &Loaded, now: u64, on_foot: bool, title: &mut impl Title) {
        if on_foot && self.slots.synced_ms.is_none_or(|t| now.saturating_sub(t) >= SYNC_MS) {
            self.sync_weapons(now, title);
        }
        let wheel_ui = self
            .wheel_key_ms
            .is_some_and(|t| now.saturating_sub(t) < WHEEL_UI_MS);
        for i in 0..self.weapon_ops_n {
            let op = self.weapon_ops[i];
            if wheel_ui && matches!(op, WeaponOp::Next | WeaponOp::Prev) {
                if !self.wheel_step_noted {
                    self.wheel_step_noted = true;
                    self.note(Note::WheelStepSkipped);
                }
                continue;
            }
            self.wheel_step_noted = false;
            if on_foot && self.slots.is_empty() {
                self.sync_weapons(now, title);
            }
            let (hash, unarmed) = title.in_hand();
            self.slots.follow(hash, unarmed, now);
            let usable = on_foot && self.inventory_err.is_none() && !self.slots.is_empty();
            match weapons::press(&mut self.slots, op, title.look_zoom(), usable) {
                Press::Equip(item) => {
                    let done = title.equip(item.as_ref());
                    self.slots.equipped(now);
                    self.note(Note::Equip {
                        key: self.slots.active,
                        weapon: item.map_or(unarmed, |i| i.weapon),
                        done,
                    });
                    if let Some(i) = item.filter(|_| trace::on()) {
                        self.note(equip_slots(&i));
                    }
                }
                Press::Tap(t) => self.tap_weapon_action(l, t, now),
                Press::Empty(n) => self.note(Note::EmptySlot(n)),
                Press::Fallback(t) => {
                    self.note(Note::WeaponFallback);
                    self.tap_weapon_action(l, t, now);
                }
            }
        }
        self.weapon_ops_n = 0;
    }

    fn sync_weapons(&mut self, now: u64, title: &mut impl Title) {
        self.slots.synced_ms = Some(now);
        match title.inventory(&mut self.found) {
            Ok(()) => {
                self.inventory_err = None;
                if let Some(counts) = self.slots.sync(&self.found) {
                    self.note(Note::WeaponSlots(counts));
                    if trace::on() {
                        self.trace_carried(title);
                    }
                }
            }
            Err(e) => {
                if self.inventory_err != Some(e) {
                    self.note(Note::Inventory(e));
                }
                self.inventory_err = Some(e);
            }
        }
    }

    /// trace_reads: whether the equip check finds each item of the scan
    /// (reads only), for the watcher. Nothing when the check is not known.
    fn trace_carried(&mut self, title: &mut impl Title) {
        let mut found = [(0u32, 0u8, false); weapons::MAX_ITEMS];
        let mut n = 0;
        for (o, item) in found.iter_mut().zip(self.found.items()) {
            let Some(f) = title.in_equip_check(item.guid) else {
                return;
            };
            *o = (item.weapon, item.key, f);
            n += 1;
        }
        trace::carried(found[..n].iter().copied());
    }

    /// Every action of `t` the title's table has (a zoom: both pairs).
    fn tap_weapon_action(&mut self, l: &Loaded, t: Tap, now: u64) {
        for id in l.weapon_taps[t as usize].into_iter().flatten() {
            if self.taps_n < self.taps.len() {
                self.taps[self.taps_n] = (id, 1.0, now, now + l.cfg.tap_ms);
                self.taps_n += 1;
            }
        }
    }
}
