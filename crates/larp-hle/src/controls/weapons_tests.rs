//! Weapon slots against a synthetic component table and inventory.

use std::collections::HashMap;

use larp_game::controls::weapons::SERIES_MASTER as W;

use super::*;

/// Sparse memory: only written pages read; anything else is unmapped.
#[derive(Default)]
struct Fake {
    pages: HashMap<usize, Box<[u8; 4096]>>,
}

impl Fake {
    fn write(&mut self, at: usize, bytes: &[u8]) {
        for (i, b) in bytes.iter().enumerate() {
            let a = at + i;
            self.pages.entry(a >> 12).or_insert_with(|| Box::new([0; 4096]))[a & 0xFFF] = *b;
        }
    }
    fn w64(&mut self, at: usize, v: usize) {
        self.write(at, &(v as u64).to_le_bytes());
    }
    fn w32(&mut self, at: usize, v: u32) {
        self.write(at, &v.to_le_bytes());
    }
    fn w16(&mut self, at: usize, v: u16) {
        self.write(at, &v.to_le_bytes());
    }
}

impl Mem for Fake {
    fn read(&self, at: usize, out: &mut [u8]) -> bool {
        for (i, o) in out.iter_mut().enumerate() {
            match self.pages.get(&((at + i) >> 12)) {
                Some(p) => *o = p[(at + i) & 0xFFF],
                None => return false,
            }
        }
        true
    }
}

const BASE: usize = 0x1_4000_0000;
const PLAYER: usize = BASE + 0x0AB5_6E38;
const PED: usize = 0x2000_0000;
const MAP: usize = 0x2100_0000;
const POOLS: usize = 0x2200_0000;
const INV: usize = 0x2300_0000;
const EQUIPPED: usize = 0x2380_0000;
const HOLDER: usize = 0x2400_0000;
const TAB: usize = 0x2500_0000;
const GROUPS: usize = 0x2600_0000;
const STRIDE: usize = 0x30;
const PED_INDEX: usize = 3;

/// One item: its slots, weapon hash, firearm bit and ammo hash; built at `at`.
struct Spec {
    slots: &'static [u32],
    weapon: u32,
    firearm: bool,
    ammo: u32,
}

/// A player whose inventory holds `items` (guid lo = index + 1), each with
/// a definition of its own unless `shared_def` names one twice.
fn world(items: &[Spec], shared_def: Option<(usize, usize)>) -> Fake {
    let mut m = Fake::default();
    m.w64(PLAYER, PED);
    m.w32(PED + W.layout.ped_handle, 0x0006_0000 | PED_INDEX as u32);
    m.w64(BASE + W.component_map as usize, MAP);
    m.w32(BASE + W.component_stride as usize, STRIDE as u32);
    m.w64(BASE + W.component_pools as usize, POOLS);
    for (comp, start) in [(W.inventory, INV), (W.equipped, EQUIPPED)] {
        m.w16(MAP + (PED_INDEX * STRIDE + comp) * 2, 2); // slot 2 in its pool
        m.w64(POOLS + comp * 16, start - 2 * 0x200);
        m.w64(POOLS + comp * 16 + 8, 0x200);
    }
    m.w64(INV + W.layout.inventory_table[0], HOLDER);
    m.w64(HOLDER + W.layout.inventory_table[1], TAB);
    m.w32(TAB + W.layout.groups, 2);
    m.w64(TAB + W.layout.group_table, GROUPS);
    let l = &W.layout;
    for g in 0..2 {
        m.write(GROUPS + g * l.group_size, &[0x80; 16]); // every slot unused ...
    }
    for (n, it) in items.iter().enumerate() {
        let (g, s) = (n / 16, n % 16);
        let group = GROUPS + g * l.group_size;
        m.write(group + s, &[0x01]); // ... but these
        let item = 0x3000_0000 + n * 0x1000;
        let entry = group + l.entries + s * l.entry_size;
        m.w64(entry, n + 1);
        m.w64(entry + 8, 0x77);
        m.w64(entry + 16, item);
        let (eq, cfg, list, arr, info) = (item + 0x100, item + 0x200, item + 0x300, item + 0x400, item + 0xA00);
        let def = match shared_def {
            Some((a, b)) if n == b => 0x3000_0000 + a * 0x1000 + 0x600,
            _ => item + 0x600,
        };
        m.w64(item + l.equippable, eq);
        m.w64(eq + l.definition, def);
        m.w64(eq + l.slot_config, cfg);
        m.w64(cfg + l.slot_tables[1], item + 0x700); // holder in the second table
        m.w64(item + 0x700 + l.slot_list, list);
        m.w32(list + l.slot_count, it.slots.len() as u32);
        m.w64(list + l.slot_items, arr);
        for (k, sl) in it.slots.iter().enumerate() {
            m.w32(arr + 4 * k, *sl);
        }
        m.w64(def + l.info, info);
        m.w32(info + l.info_hash, it.weapon);
        m.write(info + l.info_flags, &[if it.firearm { l.firearm_bit } else { 0 }]);
        if it.ammo != 0 {
            let (types, first, sub) = (item + 0x800, item + 0x880, item + 0x900);
            m.w16(info + l.ammo_count, 1);
            m.w64(info + l.ammo_types, types);
            m.w64(types, first);
            m.w64(first + l.ammo_type, sub);
            m.w32(sub + l.ammo_hash, it.ammo);
        }
    }
    m
}

fn spec(slots: &'static [u32], weapon: u32, firearm: bool, ammo: u32) -> Spec {
    Spec { slots, weapon, firearm, ammo }
}

/// A knife (2), a pistol (3), binoculars (4), a rifle (5), a grenade (6),
/// and a holster-only item that never goes in the hand.
fn armoury() -> Vec<Spec> {
    vec![
        spec(&[0, 1], 0x1111, false, 0),
        spec(&[0, 2], 0x2222, true, 0xA1),
        spec(&[0], W.gadgets[0], false, 0),
        spec(&[0, 5], 0x5555, true, 0xA2),
        spec(&[0], 0x6666, false, 0xA3),
        spec(&[2], 0x9999, true, 0),
    ]
}

fn scanned(m: &Fake) -> (Result<(), ScanError>, Found) {
    let mut out = Found::default();
    (scan(m, &W, BASE, PLAYER, &mut out), out)
}

#[test]
fn the_scan_sorts_right_hand_items_onto_their_keys() {
    let m = world(&armoury(), None);
    let (r, found) = scanned(&m);
    assert_eq!(r, Ok(()));
    let got: Vec<(u32, u8, u64)> = found.items().iter().map(|i| (i.weapon, i.key, i.guid.0)).collect();
    assert_eq!(
        got,
        [(0x1111, 2, 1), (0x2222, 3, 2), (W.gadgets[0], 4, 3), (0x5555, 5, 4), (0x6666, 6, 5)]
    );
    assert_eq!(found.items()[4].ammo, 0xA3);
    assert!(found.items()[1].firearm);
    // One item per definition: a second entry of the pistol's is left out.
    let m = world(&armoury(), Some((1, 3)));
    let (_, found) = scanned(&m);
    assert!(found.items().iter().all(|i| i.guid.0 != 4), "{:?}", found.items());
}

#[test]
fn classification_follows_the_items_slots() {
    let g = &W.gadgets;
    let mut i = Item { slots: [0, 4, 0, 0, 0, 0], nslots: 2, weapon: 1, ..Item::default() };
    assert_eq!(classify(&i, g), 5);
    i.slots = [0, 2, 0, 0, 0, 0];
    assert_eq!(classify(&i, g), 3);
    i.nslots = 1;
    assert_eq!(classify(&i, g), 4, "hand only, no ammo: a gadget");
    i.firearm = true;
    assert_eq!(classify(&i, g), 6);
    i.weapon = g[2];
    assert_eq!(classify(&i, g), 4);
    let melee = Item { slots: [0, 1, 0, 0, 0, 0], nslots: 2, weapon: 7, ..Item::default() };
    assert_eq!(classify(&melee, g), 2);
    // Everything a gadget: the ones with an archetype of their own go to 3, else spread.
    let mut all = [Item { key: 4, archetype: 9, ..Item::default() }, Item { key: 4, archetype: 9, ..Item::default() }];
    spread_gadgets(&mut all);
    assert_eq!(all.map(|i| i.key), [2, 3]);
    let mut all = [Item { key: 4, archetype: 5, ..Item::default() }, Item { key: 4, archetype: 6, ..Item::default() }];
    spread_gadgets(&mut all);
    assert_eq!(all.map(|i| i.key), [3, 3]);
}

#[test]
fn a_table_that_is_not_the_builds_is_refused_and_the_slots_kept() {
    let good = world(&armoury(), None);
    let mut slots = Slots::default();
    let (_, found) = scanned(&good);
    assert!(slots.sync(&found).is_some());
    let before = slots.counts();
    let cases: Vec<(&str, Box<dyn Fn(&mut Fake)>, ScanError)> = vec![
        ("no player", Box::new(|m| m.w64(PLAYER, 0)), ScanError::NoPlayer),
        ("not a ped", Box::new(|m| m.w32(PED + W.layout.ped_handle, 0x0004_0003)), ScanError::NoPlayer),
        ("stride 0", Box::new(|m| m.w32(BASE + W.component_stride as usize, 0)), ScanError::Table),
        ("stride huge", Box::new(|m| m.w32(BASE + W.component_stride as usize, 4096)), ScanError::Table),
        ("stride below the component", Box::new(|m| m.w32(BASE + W.component_stride as usize, 0x20)), ScanError::Table),
        ("odd map", Box::new(|m| m.w64(BASE + W.component_map as usize, MAP + 1)), ScanError::Table),
        ("no component", Box::new(|m| m.w16(MAP + (PED_INDEX * STRIDE + W.inventory) * 2, 0xFFFF)), ScanError::NoComponent),
        ("pool size 0", Box::new(|m| m.w64(POOLS + W.inventory * 16 + 8, 0)), ScanError::Table),
        ("pool not a pointer", Box::new(|m| m.w64(POOLS + W.inventory * 16, 0x10)), ScanError::Table),
        ("no hash table", Box::new(|m| m.w64(HOLDER + W.layout.inventory_table[1], 0)), ScanError::Table),
        ("3 groups", Box::new(|m| m.w32(TAB + W.layout.groups, 3)), ScanError::Table),
        ("2048 groups", Box::new(|m| m.w32(TAB + W.layout.groups, 2048)), ScanError::Table),
        ("groups unmapped", Box::new(|m| m.w64(TAB + W.layout.group_table, 0x7000_0000)), ScanError::Table),
    ];
    for (what, spoil, want) in cases {
        let mut m = world(&armoury(), None);
        spoil(&mut m);
        let (r, found) = scanned(&m);
        assert_eq!(r, Err(want), "{what}");
        assert_eq!(found.n, 0, "{what}");
        assert_eq!(slots.sync(&found), None, "{what}");
        assert_eq!(slots.counts(), before, "{what}");
    }
    // The equip call refuses with the scan: no manager, no call.
    let mut m = world(&armoury(), None);
    m.w64(PLAYER, 0);
    assert_eq!(equip_args(&m, &W, BASE, PLAYER, None).err(), Some(ScanError::NoPlayer));
}

fn item(key: u8, w: u32) -> Item {
    Item { guid: (u64::from(w), 1), key, weapon: w, ..Item::default() }
}

fn slots_of(items: &[Item]) -> Slots {
    let mut f = Found::default();
    f.items[..items.len()].copy_from_slice(items);
    f.n = items.len();
    let mut s = Slots::default();
    assert!(s.sync(&f).is_some());
    assert_eq!(s.sync(&f), None, "the same items: no change");
    s
}

#[test]
fn keys_cycle_their_items_and_the_wheel_skips_gadgets() {
    let mut s = slots_of(&[item(5, 30), item(3, 11), item(4, 20), item(3, 10)]);
    assert_eq!(s.counts(), [0, 2, 1, 1, 0, 0, 0, 0]);
    assert_eq!(s.pick(3), Some(Some(item(3, 10))));
    assert_eq!(s.pick(3), Some(Some(item(3, 11))), "again: the next sidearm");
    assert_eq!(s.pick(3), Some(Some(item(3, 10))), "and round");
    assert_eq!(s.pick(7), None, "nothing on 7");
    assert_eq!(s.pick(0), None);
    assert_eq!(s.pick(1), Some(None));
    // Ring: unarmed, 10, 11, 30 (the gadget 20 left out).
    assert_eq!(s.step(1), Some(Some(item(3, 10))));
    assert_eq!(s.step(1), Some(Some(item(3, 11))));
    assert_eq!(s.step(1), Some(Some(item(5, 30))));
    assert_eq!(s.step(1), Some(None));
    assert_eq!(s.step(-1), Some(Some(item(5, 30))));
    // Only gadgets: the wheel steps through them; nothing at all: no step.
    let mut g = slots_of(&[item(4, 20)]);
    assert_eq!(g.step(1), Some(Some(item(4, 20))));
    assert_eq!(Slots::default().step(1), None);
}

#[test]
fn the_slots_follow_the_weapon_in_hand_but_not_during_our_own_equip() {
    let unarmed = W.unarmed;
    let mut s = slots_of(&[item(3, 10), item(3, 11), item(5, 30)]);
    // Picked on the title's own wheel: the keys go on from it.
    s.follow(Some(11), unarmed, 10_000);
    assert_eq!(s.active, 3);
    assert_eq!(s.pick(3), Some(Some(item(3, 10))), "the next after 11");
    s.follow(Some(unarmed), unarmed, 10_000);
    assert_eq!(s.active, 1);
    // Our own equip a moment ago: the old weapon still in hand is not followed.
    assert_eq!(s.step(1), Some(Some(item(3, 10))));
    s.equipped(20_000);
    s.follow(Some(unarmed), unarmed, 20_000 + FOLLOW_AFTER_MS - 1);
    assert_eq!(s.active, 3);
    assert_eq!(s.step(1), Some(Some(item(3, 11))), "the wheel goes on, not back");
    // Unknown hashes and no reading change nothing.
    s.follow(Some(0xDEAD), unarmed, 90_000);
    s.follow(None, unarmed, 90_000);
    assert_eq!(s.active, 3);
}

#[test]
fn a_press_equips_zooms_or_falls_back() {
    let mut s = slots_of(&[item(3, 10), item(5, 30)]);
    // A scope up: the wheel zooms (next out, previous in); a slot key still equips.
    assert_eq!(press(&mut s, WeaponOp::Next, Some(0.4), true), Press::Tap(Tap::ZoomOut));
    assert_eq!(press(&mut s, WeaponOp::Prev, Some(0.4), true), Press::Tap(Tap::ZoomIn));
    assert_eq!(press(&mut s, WeaponOp::Slot(5), Some(0.4), true), Press::Equip(Some(item(5, 30))));
    assert!(!zoomed(Some(1.0)) && !zoomed(Some(0.0)) && !zoomed(Some(f32::NAN)) && !zoomed(None));
    assert_eq!(press(&mut s, WeaponOp::Slot(1), None, true), Press::Equip(None));
    assert_eq!(press(&mut s, WeaponOp::Slot(8), None, true), Press::Empty(8));
    // Off foot or unread: slot keys do nothing, the wheel is the title's own.
    assert_eq!(press(&mut s, WeaponOp::Slot(3), None, false), Press::Empty(3));
    assert_eq!(press(&mut s, WeaponOp::Next, None, false), Press::Fallback(Tap::NextWeapon));
    assert_eq!(press(&mut Slots::default(), WeaponOp::Prev, None, true), Press::Fallback(Tap::PrevWeapon));
    // Scopes read the _SECONDARY pair, binoculars the _ONLY one: a zoom sends both.
    assert_eq!(
        TAP_ACTIONS[Tap::ZoomIn as usize],
        ["SNIPER_ZOOM_IN_SECONDARY", "SNIPER_ZOOM_IN_ONLY"]
    );
    assert_eq!(
        TAP_ACTIONS[Tap::ZoomOut as usize],
        ["SNIPER_ZOOM_OUT_SECONDARY", "SNIPER_ZOOM_OUT_ONLY"]
    );
    assert!(TAP_ACTIONS.iter().all(|a| !a.is_empty() && a.len() <= TAP_WIDTH));
}

#[test]
fn the_equip_call_gets_the_players_manager_and_the_builds_options() {
    let m = world(&armoury(), None);
    let (mgr, guid, opts) = equip_args(&m, &W, BASE, PLAYER, None).unwrap();
    assert_eq!(mgr, EQUIPPED + W.layout.manager);
    assert_eq!(guid, Guid([0, 0]));
    assert_eq!(opts.0[..8], W.layout.options_mode.to_le_bytes());
    assert_eq!(opts.0[0x0D..0x0F], W.layout.options_flags.to_le_bytes());
    assert_eq!(opts.0[0x20..0x24], W.unarmed.to_le_bytes(), "unarmed: the hash, a zero guid");
    let it = item(3, 10);
    let (_, guid, opts) = equip_args(&m, &W, BASE, PLAYER, Some(&it)).unwrap();
    assert_eq!(guid, Guid([10, 1]));
    assert!(opts.0[0x20..0x24].iter().all(|&b| b == 0));
    assert_eq!(std::mem::align_of::<Guid>(), 16);
    assert_eq!(std::mem::align_of::<Options>(), 32);
}

#[test]
fn the_live_reader_refuses_bad_addresses_instead_of_faulting() {
    let v = 0x1234_5678_u64;
    let at = std::ptr::from_ref(&v) as usize;
    assert_eq!(LiveMem.r64(at), 0x1234_5678);
    assert_eq!(LiveMem.r64(0x10), 0, "below user space");
    assert_eq!(LiveMem.r64(0x7FFF_FFFF_0000), 0, "unmapped");
    assert!(!ptr(0xFFFF) && ptr(0x1_0000) && !ptr(1 << 47));
}
