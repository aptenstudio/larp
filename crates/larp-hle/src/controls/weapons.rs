//! Ported from truekeys (crates/controls/src/weapons.rs and lib.rs
//! `weapon_press`, MIT, Copyright (c) 2026 the truekeys contributors,
//! github.com/FiveNine/truekeys @ af58f67; research and first version by
//! Night6767). The licence is in `super`.
//!
//! `weapon:` targets: weapon slots on the number keys and a weapons-only
//! wheel, through the title's own equip function, as its weapon wheel does.
//! The player's inventory (a hash table in its inventory component) is read
//! every 2 s on foot and sorted onto keys: 1 unarmed, 2 melee, 3 sidearms,
//! 4 gadgets (binoculars, flashlight, fishing rod), 5 long guns, 6 other
//! firearms and throwables; 7-9 hold what no key fits. A key again goes to
//! its next item; `weapon:next` / `prev` step through unarmed and every
//! weapon, gadgets left out, or zoom while a scope is up.
//!
//! larp's changes:
//! - Every read goes through [`Mem`] (live: `ReadProcessMemory` on the
//!   title's own process, which reports a bad address instead of faulting)
//!   and every pointer, count, stride and size is bounded; a table that is
//!   not what the build's says is refused ([`ScanError`]), and the slots
//!   stay as they were.
//! - Fixed storage: the step allocates nothing.
//! - No hook: truekeys redirects the equip function's three callers to see
//!   what the player picks by other means; here the slots follow the
//!   weapon in hand (`vehicle::equipped_weapon_hash`), and only once our
//!   own equip has had time to finish.
//! - Equips only on foot; elsewhere the wheel falls back to the title's
//!   own next / previous weapon, as with no inventory.
//! - The inventory is every right-hand item the player owns. truekeys
//!   issue #31 (a slot can pick an item that is in storage, not carried)
//!   comes from that, and nothing in truekeys tells carried from stored;
//!   it is not fixed here.

use larp_game::controls::weapons::{WeaponLayout, Weapons};

use super::config::WeaponOp;

/// Items kept (one per definition); more are left out.
pub const MAX_ITEMS: usize = 64;
/// Hash table groups read at most.
pub const MAX_GROUPS: usize = 1024;
/// The inventory is read again this often on foot (ms).
pub const SYNC_MS: u64 = 2000;
/// After our own equip, the weapon in hand is not followed for this long
/// (ms): the title's equip animation has not swapped it yet.
pub const FOLLOW_AFTER_MS: u64 = 1500;

/// The title's memory, read without faulting.
pub trait Mem {
    /// Fills `out` from `at`; false (and nothing meant) when any of it can't be read.
    fn read(&self, at: usize, out: &mut [u8]) -> bool;

    fn r64(&self, at: usize) -> usize {
        let mut b = [0; 8];
        if self.read(at, &mut b) { u64::from_le_bytes(b) as usize } else { 0 }
    }

    fn r32(&self, at: usize) -> u32 {
        let mut b = [0; 4];
        if self.read(at, &mut b) { u32::from_le_bytes(b) } else { 0 }
    }

    fn r16(&self, at: usize) -> u16 {
        let mut b = [0; 2];
        if self.read(at, &mut b) { u16::from_le_bytes(b) } else { 0 }
    }

    fn r8(&self, at: usize) -> u8 {
        let mut b = [0; 1];
        if self.read(at, &mut b) { b[0] } else { 0 }
    }
}

/// A user-space address worth reading through.
pub fn ptr(v: usize) -> bool {
    (0x1_0000..1 << 47).contains(&v)
}

/// Why the inventory was not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanError {
    /// No local player ped (loading, a menu).
    NoPlayer,
    /// The player has no such component now.
    NoComponent,
    /// A count, stride, size or pointer is not what this build's tables hold.
    Table,
}

impl ScanError {
    pub const ALL: [ScanError; 3] = [ScanError::NoPlayer, ScanError::NoComponent, ScanError::Table];

    pub fn what(self) -> &'static str {
        match self {
            ScanError::NoPlayer => "no local player",
            ScanError::NoComponent => "the player has no inventory component",
            ScanError::Table => "the inventory's table is not laid out as this build's",
        }
    }
}

/// A right-hand item in the inventory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Item {
    pub guid: (u64, u64),
    /// Its key, 2-9.
    pub key: u8,
    pub weapon: u32,
    pub ammo: u32,
    pub firearm: bool,
    pub slots: [u32; 6],
    pub nslots: u8,
    pub archetype: usize,
}

/// One scan's items.
pub struct Found {
    pub items: [Item; MAX_ITEMS],
    pub n: usize,
    defs: [usize; MAX_ITEMS],
}

impl Default for Found {
    fn default() -> Self {
        Found { items: [Item::default(); MAX_ITEMS], n: 0, defs: [0; MAX_ITEMS] }
    }
}

impl Found {
    pub fn items(&self) -> &[Item] {
        &self.items[..self.n]
    }
}

/// The local player's component `index`, as the title finds it: the ped's
/// handle, the map's slot for it, the pool's element. `player` is the
/// address of the title's local-player pointer.
pub fn component(m: &impl Mem, w: &Weapons, base: usize, player: usize, index: usize) -> Result<usize, ScanError> {
    let ped = m.r64(player);
    if !ptr(ped) {
        return Err(ScanError::NoPlayer);
    }
    let id = m.r32(ped + w.layout.ped_handle) as usize;
    if id & 0x3E_0000 != 0x6_0000 {
        return Err(ScanError::NoPlayer);
    }
    let map = m.r64(base + w.component_map as usize);
    let stride = m.r32(base + w.component_stride as usize) as usize;
    if !ptr(map) || map & 1 != 0 || !(1..=512).contains(&stride) || index >= stride {
        return Err(ScanError::Table);
    }
    let slot_at = ((id & 0x1_FFFF) * stride + index) * 2;
    let slot = m.r16(map + slot_at) as usize;
    if slot == 0xFFFF {
        return Err(ScanError::NoComponent);
    }
    let pools = m.r64(base + w.component_pools as usize);
    if !ptr(pools) {
        return Err(ScanError::Table);
    }
    let start = m.r64(pools + index * 16);
    let size = m.r64(pools + index * 16 + 8);
    if !ptr(start) || !(1..0x10_0000).contains(&size) {
        return Err(ScanError::Table);
    }
    start
        .checked_add(slot * size)
        .filter(|&c| ptr(c))
        .ok_or(ScanError::Table)
}

/// The key an item goes on: gadgets 4, a back / sling slot 5, a holster 3,
/// hand only with no ammo 4, a firearm or ammo 6, else 2 (melee).
pub fn classify(i: &Item, gadgets: &[u32; 3]) -> u8 {
    let slots = &i.slots[..usize::from(i.nslots)];
    if gadgets.contains(&i.weapon) {
        4
    } else if slots.iter().any(|&s| s >= 4) {
        5
    } else if slots.iter().any(|&s| s == 2 || s == 3) {
        3
    } else if slots == [0] && !i.firearm && i.ammo == 0 {
        4
    } else if i.firearm || i.ammo != 0 {
        6
    } else {
        2
    }
}

/// The item at `at` if it can go in the right hand (slot 0), and its
/// definition (one item per definition is kept).
fn item_info(m: &impl Mem, w: &Weapons, at: usize) -> Option<(usize, Item)> {
    let l: &WeaponLayout = &w.layout;
    let eq = m.r64(at + l.equippable);
    if !ptr(eq) {
        return None;
    }
    let def = m.r64(eq + l.definition);
    let mut cfg = m.r64(eq + l.slot_config);
    if cfg == 0 && ptr(def) {
        cfg = m.r64(def + l.definition_slot_config);
    }
    if !ptr(cfg) {
        return None;
    }
    let (mut hand, mut slots, mut nslots) = (false, [0u32; 6], 0usize);
    for t in l.slot_tables {
        let holder = m.r64(cfg + t);
        let list = if ptr(holder) { m.r64(holder + l.slot_list) } else { 0 };
        if !ptr(list) {
            continue;
        }
        let count = (m.r32(list + l.slot_count) as usize).min(16);
        let arr = m.r64(list + l.slot_items);
        if !ptr(arr) {
            continue;
        }
        for k in 0..count {
            let s = m.r32(arr + 4 * k);
            hand |= s == 0;
            if nslots < slots.len() && !slots[..nslots].contains(&s) {
                slots[nslots] = s;
                nslots += 1;
            }
        }
    }
    if !hand {
        return None;
    }
    let mut item = Item { nslots: nslots as u8, slots, ..Item::default() };
    if ptr(def) {
        item.archetype = m.r64(def + l.archetype);
        let info = m.r64(def + l.info);
        if ptr(info) {
            item.weapon = m.r32(info + l.info_hash);
            item.firearm = m.r8(info + l.info_flags) & l.firearm_bit != 0;
            if m.r16(info + l.ammo_count) != 0 {
                let types = m.r64(info + l.ammo_types);
                let first = if ptr(types) { m.r64(types) } else { 0 };
                let sub = if ptr(first) { m.r64(first + l.ammo_type) } else { 0 };
                if ptr(sub) {
                    item.ammo = m.r32(sub + l.ammo_hash);
                }
            }
        }
    }
    item.key = classify(&item, &w.gadgets);
    Some((if ptr(def) { def } else { eq }, item))
}

/// Every right-hand item in the player's inventory into `out` (one per
/// definition, at most [`MAX_ITEMS`]). On an error `out` is empty.
pub fn scan(m: &impl Mem, w: &Weapons, base: usize, player: usize, out: &mut Found) -> Result<(), ScanError> {
    out.n = 0;
    let l = &w.layout;
    // The group's entries must fit it (the table's own layout).
    if l.slots > 16 || l.entry_size < 0x18 || l.entries + l.slots * l.entry_size > l.group_size {
        return Err(ScanError::Table);
    }
    let inv = component(m, w, base, player, w.inventory)?;
    let holder = m.r64(inv + l.inventory_table[0]);
    let tab = if ptr(holder) { m.r64(holder + l.inventory_table[1]) } else { 0 };
    if !ptr(tab) {
        return Err(ScanError::Table);
    }
    let groups = m.r32(tab + l.groups) as usize;
    let table = m.r64(tab + l.group_table);
    if groups == 0 || groups > MAX_GROUPS || !groups.is_power_of_two() || !ptr(table) {
        return Err(ScanError::Table);
    }
    'groups: for g in 0..groups {
        let group = table + g * l.group_size;
        let mut control = [0u8; 16];
        if !m.read(group, &mut control[..l.slots]) {
            out.n = 0;
            return Err(ScanError::Table);
        }
        for (i, c) in control[..l.slots].iter().enumerate() {
            if c & 0x80 != 0 {
                continue;
            }
            let mut e = [0u8; 0x18];
            if !m.read(group + l.entries + i * l.entry_size, &mut e) {
                continue;
            }
            let word = |o: usize| u64::from_le_bytes(e[o..o + 8].try_into().unwrap_or([0; 8]));
            let (lo, hi, at) = (word(0), word(8), word(16) as usize);
            if (lo == 0 && hi == 0) || !ptr(at) {
                continue;
            }
            let Some((def, mut item)) = item_info(m, w, at) else { continue };
            if out.defs[..out.n].contains(&def) || out.items().iter().any(|o| o.guid == (lo, hi)) {
                continue;
            }
            item.guid = (lo, hi);
            out.items[out.n] = item;
            out.defs[out.n] = def;
            out.n += 1;
            if out.n == MAX_ITEMS {
                break 'groups;
            }
        }
    }
    spread_gadgets(&mut out.items[..out.n]);
    Ok(())
}

/// Everything on key 4 (gadgets) but more than one item: the kinds were not
/// told apart. Items with an archetype of their own go to sidearms, else
/// they are spread over the keys so none is lost.
fn spread_gadgets(items: &mut [Item]) {
    if items.len() < 2 || items.iter().any(|i| i.key != 4) {
        return;
    }
    let mut moved = false;
    for i in 0..items.len() {
        let a = items[i].archetype;
        if a != 0 && items.iter().filter(|o| o.archetype == a).count() == 1 {
            items[i].key = 3;
            moved = true;
        }
    }
    if !moved {
        for (n, i) in items.iter_mut().enumerate() {
            i.key = (n % 8) as u8 + 2;
        }
    }
}

/// The slots: the items sorted by key (so each key's are together), the
/// key in hand (1 unarmed) and each key's cursor.
pub struct Slots {
    items: [Item; MAX_ITEMS],
    n: usize,
    pub active: u8,
    cursor: [usize; 8],
    /// When the inventory was last read (ms).
    pub synced_ms: Option<u64>,
    /// When we last equipped (ms).
    equipped_ms: Option<u64>,
}

impl Default for Slots {
    fn default() -> Self {
        Slots {
            items: [Item::default(); MAX_ITEMS],
            n: 0,
            active: 1,
            cursor: [0; 8],
            synced_ms: None,
            equipped_ms: None,
        }
    }
}

impl Slots {
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Key `key`'s items (2-9).
    fn bucket(&self, key: u8) -> &[Item] {
        let items = &self.items[..self.n];
        let start = items.iter().position(|i| i.key == key).unwrap_or(self.n);
        let len = items[start..].iter().take_while(|i| i.key == key).count();
        &items[start..start + len]
    }

    /// The items per key 2-9, for the log.
    pub fn counts(&self) -> [u8; 8] {
        std::array::from_fn(|b| self.bucket(b as u8 + 2).len().min(255) as u8)
    }

    /// Takes a scan's items; their counts per key when the slots changed. An
    /// empty scan keeps the old slots.
    pub fn sync(&mut self, found: &Found) -> Option<[u8; 8]> {
        if found.n == 0 {
            return None;
        }
        let mut fresh = [Item::default(); MAX_ITEMS];
        fresh[..found.n].copy_from_slice(found.items());
        for i in &mut fresh[..found.n] {
            i.key = i.key.clamp(2, 9);
        }
        fresh[..found.n].sort_unstable_by_key(|i| (i.key, i.weapon, i.guid.1, i.guid.0));
        if self.n == found.n && self.items[..self.n] == fresh[..found.n] {
            return None;
        }
        self.items = fresh;
        self.n = found.n;
        Some(self.counts())
    }

    /// Our own equip just went to the title.
    pub fn equipped(&mut self, now: u64) {
        self.equipped_ms = Some(now);
    }

    /// Follows the weapon in hand (`hash`), picked some other way (the
    /// title's wheel, a pickup), so the keys and the wheel go on from there.
    /// Not while our own equip may still be under way.
    pub fn follow(&mut self, hash: Option<u32>, unarmed: u32, now: u64) {
        let Some(hash) = hash else { return };
        if self.equipped_ms.is_some_and(|t| now.saturating_sub(t) < FOLLOW_AFTER_MS) {
            return;
        }
        if hash == unarmed {
            self.active = 1;
            return;
        }
        if (2..=9).contains(&self.active) {
            let b = self.bucket(self.active);
            if b.get(self.cursor[usize::from(self.active - 2)]).is_some_and(|i| i.weapon == hash) {
                return;
            }
        }
        for key in 2..=9u8 {
            if let Some(p) = self.bucket(key).iter().position(|i| i.weapon == hash) {
                self.active = key;
                self.cursor[usize::from(key - 2)] = p;
                return;
            }
        }
    }

    /// Key `key` (1-9) pressed: what to equip (`Some(None)`: unarmed; `None`:
    /// nothing on that key). Again on the key in hand: its next item.
    pub fn pick(&mut self, key: u8) -> Option<Option<Item>> {
        if key == 1 {
            self.active = 1;
            return Some(None);
        }
        if !(2..=9).contains(&key) {
            return None;
        }
        let b = usize::from(key - 2);
        let n = self.bucket(key).len();
        if n == 0 {
            return None;
        }
        let cur = self.cursor[b] % n;
        let next = if self.active == key && n > 1 { (cur + 1) % n } else { cur };
        self.cursor[b] = next;
        self.active = key;
        Some(Some(self.bucket(key)[next]))
    }

    /// The wheel: unarmed and every weapon (gadgets only when there is
    /// nothing else) as one ring; `dir` +1 next, -1 previous.
    pub fn step(&mut self, dir: i32) -> Option<Option<Item>> {
        let mut ring = [(1u8, 0usize); MAX_ITEMS + 1];
        let mut len = 1;
        let mut add = |key: u8, slots: &Slots, len: &mut usize| {
            for c in 0..slots.bucket(key).len() {
                ring[*len] = (key, c);
                *len += 1;
            }
        };
        for key in (2..=9u8).filter(|&k| k != 4) {
            add(key, self, &mut len);
        }
        if len == 1 {
            add(4, self, &mut len);
        }
        if len == 1 {
            return None;
        }
        let ring = &ring[..len];
        let cur = (
            self.active,
            if self.active >= 2 { self.cursor[usize::from(self.active - 2)] } else { 0 },
        );
        let at = ring.iter().position(|&r| r == cur).unwrap_or(0) as i32;
        let (key, c) = ring[(at + dir.signum()).rem_euclid(len as i32) as usize];
        self.active = key;
        if key == 1 {
            return Some(None);
        }
        self.cursor[usize::from(key - 2)] = c;
        Some(Some(self.bucket(key)[c]))
    }
}

/// A title action a `weapon:` press taps instead of equipping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    NextWeapon = 0,
    PrevWeapon = 1,
    ZoomOut = 2,
    ZoomIn = 3,
}

/// The most actions one [`Tap`] sends.
pub const TAP_WIDTH: usize = 2;

/// The actions each [`Tap`] sends, in its order (at most [`TAP_WIDTH`]).
/// A zoom sends both pairs: scopes read the `_SECONDARY` one, binoculars
/// the `_ONLY` one.
pub const TAP_ACTIONS: [&[&str]; 4] = [
    &["SELECT_NEXT_WEAPON"],
    &["SELECT_PREV_WEAPON"],
    &["SNIPER_ZOOM_OUT_SECONDARY", "SNIPER_ZOOM_OUT_ONLY"],
    &["SNIPER_ZOOM_IN_SECONDARY", "SNIPER_ZOOM_IN_ONLY"],
];

/// What a `weapon:` press does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Equip this item (`None`: unarmed).
    Equip(Option<Item>),
    /// Tap a title action (a scope's zoom).
    Tap(Tap),
    /// Nothing on that key.
    Empty(u8),
    /// No weapons to step through: the title's own next / previous weapon.
    Fallback(Tap),
}

/// Whether the look block's zoom says a scope or binoculars are up.
pub fn zoomed(zoom: Option<f32>) -> bool {
    zoom.is_some_and(|z| z.is_finite() && z > 0.02 && z < 0.95)
}

/// A `weapon:` press. `usable`: the slots may equip now (on foot, the
/// inventory read).
pub fn press(slots: &mut Slots, op: WeaponOp, zoom: Option<f32>, usable: bool) -> Press {
    let fallback = match op {
        WeaponOp::Next => Some(Tap::NextWeapon),
        WeaponOp::Prev => Some(Tap::PrevWeapon),
        WeaponOp::Slot(_) => None,
    };
    if fallback.is_some() && zoomed(zoom) {
        return Press::Tap(if op == WeaponOp::Next { Tap::ZoomOut } else { Tap::ZoomIn });
    }
    let pick = if !usable {
        None
    } else {
        match op {
            WeaponOp::Slot(n) => slots.pick(n),
            WeaponOp::Next => slots.step(1),
            WeaponOp::Prev => slots.step(-1),
        }
    };
    match (pick, op, fallback) {
        (Some(item), _, _) => Press::Equip(item),
        (None, WeaponOp::Slot(n), _) => Press::Empty(n),
        (None, _, Some(t)) => Press::Fallback(t),
        (None, _, None) => Press::Empty(0),
    }
}

/// The equip call's arguments: the player's equip manager, the item's guid
/// and the options (unarmed: the hash with a zero guid).
#[repr(C, align(16))]
#[derive(Debug, PartialEq, Eq)]
pub struct Guid(pub [u64; 2]);

#[repr(C, align(32))]
#[derive(Debug, PartialEq, Eq)]
pub struct Options(pub [u8; 64]);

pub fn equip_args(
    m: &impl Mem,
    w: &Weapons,
    base: usize,
    player: usize,
    item: Option<&Item>,
) -> Result<(usize, Guid, Options), ScanError> {
    let l = &w.layout;
    let mgr = component(m, w, base, player, w.equipped)? + l.manager;
    let mut opts = Options([0; 64]);
    opts.0[..8].copy_from_slice(&l.options_mode.to_le_bytes());
    let f = l.options_flags_at;
    opts.0[f..f + 2].copy_from_slice(&l.options_flags.to_le_bytes());
    let guid = match item {
        Some(i) => Guid([i.guid.0, i.guid.1]),
        None => {
            let h = l.options_hash_at;
            opts.0[h..h + 4].copy_from_slice(&w.unarmed.to_le_bytes());
            Guid([0, 0])
        }
    };
    Ok((mgr, guid, opts))
}

/// Whether the equip function's guid check (`w.equip_check`) would find
/// `guid` among its slots now: the player's equip manager's owner, the
/// check's block in it, and each slot's guid record, all through checked
/// reads (nothing is called).
pub fn in_equip_check(
    m: &impl Mem,
    w: &Weapons,
    base: usize,
    player: usize,
    guid: (u64, u64),
) -> Result<bool, ScanError> {
    let c = &w.equip_check;
    let mgr = component(m, w, base, player, w.equipped)? + w.layout.manager;
    let owner = m.r64(mgr);
    if !ptr(owner) {
        return Err(ScanError::Table);
    }
    let block = owner + c.block;
    Ok((0..c.slots).any(|k| {
        let rec = m.r64(block + c.first + c.stride * k);
        ptr(rec) && (m.r64(rec) as u64, m.r64(rec + 8) as u64) == guid
    }))
}

/// The title's own process memory.
pub struct LiveMem;

impl Mem for LiveMem {
    fn read(&self, at: usize, out: &mut [u8]) -> bool {
        use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        if !ptr(at) {
            return false;
        }
        let mut got = 0usize;
        // SAFETY: `out` is ours and `out.len()` long; the call reports an
        // unreadable source instead of faulting.
        let ok = unsafe {
            ReadProcessMemory(GetCurrentProcess(), at as *const _, out.as_mut_ptr().cast(), out.len(), &mut got)
        };
        ok != 0 && got == out.len()
    }
}

/// Equips `item` (None: unarmed) into the right hand through the title's
/// equip function; its return, or `None` when the player's manager was not
/// found. The title's input thread only (the per-frame step).
///
/// # Safety
/// `base` is the image of the build `w` and `player` were verified for.
pub unsafe fn equip(w: &Weapons, base: usize, player: usize, item: Option<&Item>) -> Option<u32> {
    let (mgr, guid, opts) = equip_args(&LiveMem, w, base, player, item).ok()?;
    // SAFETY: the verified build's equip function (its prologue and the
    // three calls of it checked at start), with the player's own
    // equipped-weapons manager and a guid from the player's inventory.
    unsafe {
        let f: unsafe extern "system" fn(usize, *const Guid, u32, *const Options) -> u32 =
            std::mem::transmute(base + w.equip.at as usize);
        Some(f(mgr, &guid, 0, &opts))
    }
}

#[cfg(test)]
#[path = "weapons_tests.rs"]
mod tests;
