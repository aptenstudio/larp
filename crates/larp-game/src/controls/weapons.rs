//! Where the title keeps the player's weapons, per build, for `weapon:`
//! targets (`larp_hle::controls::weapons`): its equip function (called, not
//! hooked), the three calls of it that show it is the one, the peds'
//! component table and the offsets the inventory scan walks. Every pointer
//! the scan reads through is checked there; this table only says where.
//!
//! Ported from truekeys (crates/controls/src/weapons.rs, MIT, Copyright (c)
//! 2026 the truekeys contributors, github.com/FiveNine/truekeys @ af58f67).
//! The licence is in `larp_hle::controls`. larp's change: the equip
//! function's three callers are checked against the image, not redirected.

use super::{Kind, Prologue, Site, is_site};

/// The player's weapons in one build.
#[derive(Debug, Clone, Copy)]
pub struct Weapons {
    /// The equip function: `(equipped + manager, &guid, slot, &options) -> u32`.
    pub equip: Prologue,
    /// Calls of it in the title's own code: checked so the function is the one they reach.
    pub equip_calls: [Site; 3],
    /// The peds' component table: the slot map (`u16` per entity and component),
    /// the components per entity (`u32`), and the pools (start, element size; 16 bytes each).
    pub component_map: u32,
    pub component_stride: u32,
    pub component_pools: u32,
    /// The player's equipped-weapons component, and its inventory component.
    pub equipped: usize,
    pub inventory: usize,
    pub layout: WeaponLayout,
    /// Weapon hashes: unarmed, and the gadgets that go on key 4.
    pub unarmed: u32,
    pub gadgets: [u32; 3],
    /// The equip function's guid check, read (never called) by a
    /// `trace_reads` diagnostic: an optional group, checked on its own
    /// ([`EquipCheck::verify`]), not by [`super::Controls::verify`].
    pub equip_check: EquipCheck,
}

/// Where the equip function's guid check looks: the equip manager's owner,
/// a block inside it, and in that block a fixed row of slots, each with a
/// pointer to a guid record (`{lo, hi}`; null: none).
#[derive(Debug, Clone, Copy)]
pub struct EquipCheck {
    /// The validator's call of the check (block = owner + `block`).
    pub call: Site,
    /// Bytes that show the block's offset, the first and last slots' reads.
    pub pins: [Prologue; 4],
    pub block: usize,
    /// The first slot's record pointer, the distance between slots, slots.
    pub first: usize,
    pub stride: usize,
    pub slots: usize,
}

impl EquipCheck {
    /// One line per branch or pinned byte run in `image` (indexed by RVA)
    /// that is not this build's, each starting `equip check: `.
    pub fn verify(&self, image: &[u8]) -> Vec<String> {
        let mut bad = Vec::new();
        let at = self.call.at as usize;
        match image.get(at..at + 5) {
            Some(code) if is_site(code, &self.call) => {}
            _ => bad.push(format!(
                "equip check: the call at {:#x} does not reach {:#x}",
                self.call.at, self.call.target
            )),
        }
        for p in &self.pins {
            let at = p.at as usize;
            if image.get(at..at + p.bytes.len()) != Some(p.bytes) {
                bad.push(format!("equip check: the bytes at {:#x} differ", p.at));
            }
        }
        bad
    }
}

/// Offsets the inventory scan and the equip call use.
#[derive(Debug, Clone, Copy)]
pub struct WeaponLayout {
    /// The ped's entity handle.
    pub ped_handle: usize,
    /// The equip manager inside the equipped-weapons component.
    pub manager: usize,
    /// Inventory component -> holder -> its hash table.
    pub inventory_table: [usize; 2],
    /// Hash table: group count (`u32`, a power of two), groups.
    pub groups: usize,
    pub group_table: usize,
    /// A group: `slots` control bytes (bit 7 set: unused), then `slots` entries
    /// `{guid lo, guid hi, item}` of `entry_size` bytes from `entries`.
    pub group_size: usize,
    pub slots: usize,
    pub entries: usize,
    pub entry_size: usize,
    /// Item -> its equippable part; that -> definition, slot config (else the definition's).
    pub equippable: usize,
    pub definition: usize,
    pub slot_config: usize,
    pub definition_slot_config: usize,
    /// Slot config: three holders -> list (count `u32`, `u32` slots).
    pub slot_tables: [usize; 3],
    pub slot_list: usize,
    pub slot_count: usize,
    pub slot_items: usize,
    /// Definition -> weapon info (hash, flags with the firearm bit, ammo types),
    /// and its archetype (told apart when every item lands on one key).
    pub info: usize,
    pub info_hash: usize,
    pub info_flags: usize,
    pub firearm_bit: u8,
    pub ammo_count: usize,
    pub ammo_types: usize,
    pub ammo_type: usize,
    pub ammo_hash: usize,
    pub archetype: usize,
    /// The equip options: mode at 0, flags at `options_flags_at`, a weapon
    /// hash at `options_hash_at` (unarmed: with a zero guid).
    pub options_mode: u64,
    pub options_flags_at: usize,
    pub options_flags: u16,
    pub options_hash_at: usize,
}

const EQUIP: u32 = 0x0053_32F0;

/// The "Xbox Series master" build (`super::SERIES_MASTER`).
pub const SERIES_MASTER: Weapons = Weapons {
    // push r15; push r14; push rsi; push rdi; push rbx; sub rsp, 0x360
    equip: Prologue {
        at: EQUIP,
        bytes: &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0x60, 0x03, 0x00, 0x00],
    },
    equip_calls: [
        Site { at: 0x0053_2BBD, target: EQUIP, kind: Kind::Call },
        Site { at: 0x00A4_AB54, target: EQUIP, kind: Kind::Call },
        Site { at: 0x0146_3C01, target: EQUIP, kind: Kind::Call },
    ],
    component_map: 0x0ABB_EED8,
    component_stride: 0x0ABB_EECC,
    component_pools: 0x0ABB_EEE8,
    equipped: 0x19,
    inventory: 0x26,
    layout: WeaponLayout {
        ped_handle: 0x9C,
        manager: 0x10,
        inventory_table: [0x18, 0x10],
        groups: 0x60,
        group_table: 0x68,
        group_size: 0x190,
        slots: 16,
        entries: 0x10,
        entry_size: 0x18,
        equippable: 0x78,
        definition: 0x28,
        slot_config: 0x30,
        definition_slot_config: 0x100,
        slot_tables: [0x28, 0x30, 0x38],
        slot_list: 0x10,
        slot_count: 0x14,
        slot_items: 0x18,
        info: 0x10,
        info_hash: 0x20,
        info_flags: 0x364,
        firearm_bit: 0x2,
        ammo_count: 0x118,
        ammo_types: 0x110,
        ammo_type: 0x28,
        ammo_hash: 0x20,
        archetype: 0x40,
        options_mode: 0x0000_0003_0000_0002,
        options_flags_at: 0x0D,
        options_flags: 0x0101,
        options_hash_at: 0x20,
    },
    unarmed: 0xA271_9263,
    // Binoculars, flashlight, fishing rod.
    gadgets: [0x316C_3F7E, 0x44E7_75A3, 0x6260_CDB7],
    equip_check: EquipCheck {
        call: Site { at: 0x01A8_4CB7, target: 0x00A1_BB10, kind: Kind::Call },
        pins: [
            // mov rcx, [r15] (the manager's owner) ... add rcx, 0x58
            Prologue {
                at: 0x01A8_4CA3,
                bytes: &[
                    0x49, 0x8B, 0x0F, 0x48, 0x8B, 0x13, 0x4C, 0x8B, 0x43, 0x08, 0x45, 0x31, 0xC9,
                    0x45, 0x31, 0xED, 0x48, 0x83, 0xC1, 0x58,
                ],
            },
            // mov r10, [rcx + 0x38]: the first slot (when no slot is asked for)
            Prologue { at: 0x00A1_BB50, bytes: &[0x4C, 0x8B, 0x51, 0x38] },
            // mov rax, [rcx + 0x60]: the second
            Prologue { at: 0x00A1_BB6D, bytes: &[0x48, 0x8B, 0x41, 0x60] },
            // add rcx, 0x100: the sixth
            Prologue { at: 0x00A1_BBE5, bytes: &[0x48, 0x81, 0xC1, 0x00, 0x01, 0x00, 0x00] },
        ],
        block: 0x58,
        first: 0x38,
        stride: 0x28,
        slots: 6,
    },
};

impl Weapons {
    /// The checked branches and the called function, for [`super::Controls::verify`].
    pub fn checked(&self) -> ([(&'static str, Site); 3], (&'static str, Prologue)) {
        (
            self.equip_calls.map(|s| ("equip call", s)),
            ("equip", self.equip),
        )
    }

    /// Adds a line to `bad` for each branch, prologue or data address in
    /// `image` (indexed by RVA) that is not this build's.
    pub fn verify(&self, image: &[u8], bad: &mut Vec<String>) {
        let (calls, (what, p)) = self.checked();
        for (what, site) in calls {
            let at = site.at as usize;
            match image.get(at..at + 5) {
                Some(code) if is_site(code, &site) => {}
                Some(code) => bad.push(format!(
                    "{what} at {:#x}: {code:02x?}, not a call to {:#x}",
                    site.at, site.target
                )),
                None => bad.push(format!("{what} at {:#x}: outside the image", site.at)),
            }
        }
        let at = p.at as usize;
        match image.get(at..at + p.bytes.len()) {
            Some(code) if code == p.bytes => {}
            Some(code) => bad.push(format!("{what} at {:#x}: starts {code:02x?}", p.at)),
            None => bad.push(format!("{what} at {:#x}: outside the image", p.at)),
        }
        for (what, at) in [
            ("component map", self.component_map),
            ("component stride", self.component_stride),
            ("component pools", self.component_pools),
        ] {
            if at as usize + 8 > image.len() {
                bad.push(format!("{what} at {at:#x}: outside the image"));
            }
        }
    }
}
