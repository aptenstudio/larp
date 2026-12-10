//! Ported from truekeys (crates/controls/src/lib.rs `slow_tick`: the KEYBIND
//! pass and the hidden mappings; MIT, Copyright (c) 2026 the truekeys
//! contributors, github.com/FiveNine/truekeys @ af58f67). The licence is in
//! `super`. larp's changes: the pass is behind [`Mapper`] (tested against a
//! synthetic mapper), it checks the mapper's and the keyboard's classes and
//! the memory it writes before the first write and refuses cleanly
//! otherwise, it binds nothing when the keyboard has no device id, it
//! checks each mapping's class, it keeps no per-action list of lists (the
//! bindings are fixed from start-up; a mapping goes back on the title's
//! list only for a controller's turn, below), and its
//! state is preallocated (it runs on the title's input thread), every read
//! of the title's memory is checked (an unreadable one ends the pass), a
//! mapping is written only while it is still among its action's mappings
//! (checked again just before the write), and a full list of ours ends
//! native binding cleanly.
//!
//! **`[native]`.** The title's input mapper gives each action up to 8
//! mappings, each pointing at a source list (keys, pad buttons, stick
//! halves). A list belongs to the control preset and is shared by every
//! action using it, so it is never edited: the mapping is pointed at a new
//! list from the title's own allocator, of exactly the original's length
//! (the mapping's per-source state was sized for it). Every entry holds
//! the action's key; a `combo` action's second key (a spare F13-F24 key)
//! goes in every entry after the first; the halves of a stick axis
//! (`ACTION-` / `ACTION+`) take one entry each, with the half in the low
//! byte of the entry's mode. The old lists stay where they are: another
//! action may still use them, and the title frees them with its preset.
//! With `keep_pad`, an action's first mapping is left as the title made it
//! when another can take the key (`bind_plan.rs` says why, and why no list
//! is ever grown).
//! Ours are never freed either (they are leaked by design: 0x14 to 0x44
//! bytes each, one per mapping bound, made at start-up and again only when
//! the title rebuilds its mappings, which replaces every one of them). At
//! [`OURS_MAX`] lists no more are made and native binding ends as if it
//! had been refused: [`Binder::live`] turns false, so the stand-in keys
//! drive the pad again.
//!
//! **A controller's turn** (`pad_turn`, on by default: [`PadTurn`]). A
//! list of ours holds keys only, so a controller loses every action it is
//! on. With `pad_turn`, while a controller is the device in
//! use ([`Binder::set_pad_turn`]), each mapping holding a list of ours is
//! pointed back at the title's list it was made from, and nothing is
//! bound; when the keys and the mouse are in use again each goes back on
//! the list of ours it had (none is made again). Either way a mapping is
//! written only while its action still lists it, it holds the list it is
//! taken off, and both lists have one length. The title's list is alive
//! while its mapping is: the title reads it through that mapping, and
//! frees its lists only with the mappings on them.
//!
//! *The prompts.* The title files each on-screen prompt under the sources
//! of its actions' mappings (0x97CC80, read from the lists as they are
//! then) and takes a freed prompt out from under the sources the lists
//! hold at that moment (0x1994340). A list swapped in between leaves the
//! freed prompt filed under the old source, and the title's per-frame
//! prompt job (0x6F9820) then reads freed memory: the crash a second or
//! two after a hand-over, or on the press that ends a prompt. The title
//! has the same need when it changes mappings itself, and meets it with a
//! byte it sets in its control update (`mappings_changed`), on which the
//! prompt manager files every prompt again (0x97C340 -> 0x56E1B90). So
//! every pass that wrote a list (a hand-over, a bind, a hidden mapping
//! caught in play; with `pad_turn = off` too) asks for that byte
//! ([`Mapper::sources_changed`]); it is set from a hook on the control
//! update's own call, after the update's clear of it, where the title
//! sets it. A prompt freed between the write and that update (the next
//! one the title runs; how the two are ordered in its frame was not read)
//! is still filed wrongly; no crash has been seen in play since the
//! title is told, but that window is why `pad_turn = off` (no hand-over)
//! remains. `slow`
//! hands one mapping over a pass and names each (the step holds the next
//! pass until the log has the earlier ones, so the last named before a
//! crash is the last written or the one before it), and
//! `pad_turn_except` leaves the named actions on their keys.
//!
//! During a controller's turn the walk
//! catches every mapping back on a watched controller source; those are
//! dropped each pass (kept, they would fill `srclookup`'s buffer and push
//! out real hidden mappings), and the keys' turn marks the routing so the
//! walk catches the hidden ones again.
//!
//! **Hidden mappings.** Some inputs are held by mappings the `[native]`
//! actions do not reach (the weapon wheel's own context, the vehicle menu
//! on the D-pad's left, keypads on the D-pad). `srclookup` catches them, with
//! the action they belong to, as the title's mapping walk looks up their
//! sources; each pass rebinds the ones it knows to the matching native key.
//!
//! **Lifetimes.** The title frees an action's mappings when it rebuilds
//! them (and makes new ones), in its input mapper's frame; that frame and
//! the device update this pass runs in are entered only under the same
//! title lock, so nothing frees a mapping while a pass runs. A mapping
//! caught earlier may be gone by then, so before reading a caught mapping,
//! and again just before writing any mapping, the pass checks that its
//! action is still one of the mapper's action objects and still lists it.
//!
//! The pass runs on the title's input thread, from the per-frame step,
//! every [`PASS_MS`] (the thread that owns the mapper; the watcher thread
//! never touches it), and not while the mapper has a full rebind pending.

use larp_game::controls::{Controls, Layout};

use super::srclookup::Caught;
use super::tick::{MAX_ACTIONS, Note, Refusal};

/// A read of the title's memory failed: the rest of the pass is skipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;
type R<T> = Result<T, Unreadable>;

/// The pass's period (ms), as truekeys'.
pub const PASS_MS: u64 = 250;
/// Mappings per action, at most (the title's own limit).
pub const MAX_MAPPINGS: usize = 8;
/// Entries a list of ours can have (axis halves at most this many).
pub const MAX_LIST: usize = 4;
/// Mappings `srclookup` hands over at once.
pub const HIDDEN_MAX: usize = 256;
/// The spare key the vehicle menu's hidden mapping goes to: F15.
pub const RADIO_KEY: u16 = 0x7E;
/// Lists of ours remembered (to tell them from the title's); then no more are made.
pub const OURS_MAX: usize = 4096;
/// Hidden mappings seen with their list (each is looked at once).
const SEEN_MAX: usize = 512;

/// A plausible user-space pointer: not null, not -1, 8-byte aligned.
pub fn ptr_ok(p: usize) -> bool {
    p > 0x10000 && p < 0x7FFF_FFFF_0000 && p & 7 == 0
}

/// Whether `code` is a spare key (F13-F24), the only kind a combo's second key may be.
pub fn spare_key(code: u16) -> bool {
    (0x7C..=0x87).contains(&code)
}

/// The title's input mapper, as the pass uses it.
pub trait Mapper {
    /// Whether the mapper and the keyboard device are the classes the table names.
    fn layout(&mut self) -> Result<(), Refusal>;
    /// Whether the mapper has a full rebind pending (it would replace the mappings).
    fn rebinding(&mut self) -> bool;
    /// Action `id`'s object in the player's controls, if the scheme binds it.
    fn action(&mut self, id: usize) -> Option<usize>;
    /// Whether `action` is one of the mapper's action objects now (inside
    /// its action array, at an object's start).
    fn owns(&mut self, action: usize) -> bool;
    /// Whether `vtable` is one of the mapping classes the table names.
    fn mapping_class(&self, vtable: usize) -> bool;
    /// The `u32` at `at`, read without faulting (None: unreadable).
    fn read_u32(&mut self, at: usize) -> Option<u32>;
    /// The pointer at `at`, read without faulting (None: unreadable).
    fn read_ptr(&mut self, at: usize) -> Option<usize>;
    /// # Safety
    /// `at` is the source-list slot of a mapping its action still lists
    /// (checked just before), or inside a list [`Mapper::alloc`] made.
    unsafe fn write_ptr(&mut self, at: usize, value: usize);
    /// # Safety
    /// `at` is inside a list [`Mapper::alloc`] made.
    unsafe fn write_u32(&mut self, at: usize, value: u32);
    /// Whether `len` bytes at `at` are committed, readable, and with `write` writable.
    fn usable(&mut self, at: usize, len: usize, write: bool) -> bool;
    /// `size` bytes (8-aligned) from the title's allocator.
    fn alloc(&mut self, size: usize) -> usize;
    /// The keyboard device's id (32 and up: not registered).
    fn keyboard_id(&mut self) -> u8;
    /// Attaches device `id` (< 32) to the player's mapper.
    fn attach(&mut self, id: u8);
    /// Tells the mapper its routing changed.
    fn mark_dirty(&mut self);
    /// Tells the title a mapping's sources changed, as it tells itself
    /// when it changes one: its prompts are filed under them.
    fn sources_changed(&mut self);
}

/// What one mapping's rebind came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Done {
    Written,
    Skipped,
    /// Nothing more is written (refused, or no room to remember lists).
    Stop,
}

/// A mapping a list of ours went on, and the title's list it came off.
#[derive(Clone, Copy)]
struct Lent {
    map: usize,
    action: usize,
    ours: usize,
    theirs: usize,
    /// The `[native]` action's id (`u16::MAX`: a hidden mapping).
    id: u16,
    /// keep_pad: written only while not its action's first mapping.
    not_first: bool,
}

/// The pass's state between passes (preallocated: the title's thread never allocates).
pub struct Binder {
    next_ms: u64,
    checked: bool,
    written: bool,
    refused: bool,
    /// The keyboard's id once asked (attached when < 32).
    kb: Option<u8>,
    bound_any: bool,
    /// Lists of ours, sorted.
    ours: Vec<usize>,
    /// Each list of ours with its mapping, for a controller's turn.
    lent: Vec<Lent>,
    /// A controller has the `[native]` actions, and whether the mappings
    /// were all gone over since that last changed.
    pad_turn: bool,
    turned: bool,
    /// The next of `lent` the turn under way looks at.
    turn_at: usize,
    /// Caught mappings were dropped in a controller's turn: the keys' turn
    /// has the walk catch them again.
    recatch: bool,
    /// [`OURS_MAX`] lists made: native binding is over.
    full: bool,
    seen: Vec<(usize, usize)>,
    /// Actions bound at least once, then once-only notes per action.
    bound: [u64; MAX_ACTIONS / 64],
    noted: [[u64; MAX_ACTIONS / 64]; 4],
    notes: [Note; 32],
    notes_n: usize,
}

impl Binder {
    pub fn new() -> Box<Binder> {
        Box::new(Binder {
            next_ms: 0,
            checked: false,
            written: false,
            refused: false,
            kb: None,
            bound_any: false,
            ours: Vec::with_capacity(OURS_MAX),
            lent: Vec::with_capacity(OURS_MAX),
            pad_turn: false,
            turned: true,
            turn_at: 0,
            recatch: false,
            full: false,
            seen: Vec::with_capacity(SEEN_MAX),
            bound: [0; MAX_ACTIONS / 64],
            noted: [[0; MAX_ACTIONS / 64]; 4],
            notes: [Note::TogglesOff; 32],
            notes_n: 0,
        })
    }

    /// The attached keyboard's id: key events go to it.
    pub fn keyboard(&self) -> Option<u8> {
        self.kb.filter(|&d| d < 32)
    }

    /// Native input is live: the keyboard is attached, a list of ours is
    /// in, and binding goes on (not out of lists).
    pub fn live(&self) -> bool {
        self.keyboard().is_some() && self.bound_any && !self.full
    }

    /// The pass gave up: before a list of ours went in, or once out of
    /// lists (the title's rebuilt mappings are its own again); the
    /// `[native]` keys are not counted on natively from then on.
    pub fn gave_up(&self) -> bool {
        (self.refused && !self.bound_any) || self.full
    }

    /// Whether a pass is due at `now` (ms).
    pub fn due(&self, now: u64) -> bool {
        now >= self.next_ms && !self.refused && !self.full
    }

    /// Whose turn the bound mappings are from the next pass on (due at
    /// once when this changes): a controller's (`pad`: the title's own
    /// lists) or the keys' (ours).
    pub fn set_pad_turn(&mut self, pad: bool) {
        if self.pad_turn != pad {
            self.pad_turn = pad;
            self.turned = false;
            self.turn_at = 0;
            self.next_ms = 0;
        }
    }

    /// What the last pass tells the log.
    pub fn notes(&self) -> &[Note] {
        &self.notes[..self.notes_n]
    }

    fn note(&mut self, n: Note) {
        if self.notes_n < self.notes.len() {
            self.notes[self.notes_n] = n;
            self.notes_n += 1;
        }
    }

    fn once(&mut self, kind: usize, id: usize, n: Note) {
        let (w, b) = (id / 64, 1u64 << (id % 64));
        if self.noted[kind][w] & b == 0 {
            self.noted[kind][w] |= b;
            self.note(n);
        }
    }

    fn refuse(&mut self, why: Refusal) {
        self.refused = true;
        self.note(Note::Refused(why));
    }

    /// One pass: binds the `[native]` actions whose mappings do not hold a
    /// list of ours, then the hidden mappings `take` hands over (left with
    /// it while the mapper is rebinding, or when the pass is skipped).
    pub fn pass<M: Mapper>(
        &mut self,
        m: &mut M,
        plan: &Plan,
        table: &Controls,
        now: u64,
        take: impl FnOnce(&mut [Caught; HIDDEN_MAX]) -> usize,
    ) {
        self.notes_n = 0;
        self.next_ms = now + PASS_MS;
        if self.refused || self.full || m.rebinding() {
            return;
        }
        if !self.checked {
            if let Err(why) = m.layout() {
                self.refuse(why);
                return;
            }
            self.checked = true;
        }
        let l = &table.layout;
        if !self.turned {
            let slow = self.pad_turn && plan.pad_turn == PadTurn::Slow;
            let (n, done) = self.turn(m, l, plan, slow);
            if n > 0 || (!self.pad_turn && self.recatch) {
                m.mark_dirty();
            }
            if n > 0 {
                m.sources_changed();
            }
            if !self.pad_turn {
                self.recatch = false;
            }
            if n > 0 && !slow {
                self.note(Note::Turn {
                    pad: self.pad_turn,
                    n,
                });
            }
            match done {
                Ok(all) => self.turned = all,
                Err(Unreadable) => {
                    self.note(Note::PassSkipped);
                    return;
                }
            }
        }
        if self.pad_turn {
            let mut caught = [(0usize, 0usize); HIDDEN_MAX];
            self.recatch |= take(&mut caught) > 0;
            return;
        }
        let (mut fresh, mut again, mut changed) = (0u16, 0u16, false);
        let mut skipped = false;
        'binds: for &(id, want) in &plan.binds {
            let mut maps = [0usize; MAX_MAPPINGS];
            let Ok((action, n, whole)) = mappings(m, l, id, &mut maps) else {
                skipped = true;
                break;
            };
            if n == 0 {
                self.once(0, id, Note::NoMapping(id as u16));
                continue;
            }
            let entry = |i: usize, count: usize, third: u32, third0: u32| match want {
                Want::Key { key, second } => {
                    Ok((if i > 0 { second.unwrap_or(key) } else { key }, third))
                }
                Want::Axis { halves, n } if usize::from(n) == count => {
                    let (k, neg) = halves[i];
                    Ok((k, (third0 & 0xFFFF_FF00) | u32::from(neg)))
                }
                Want::Axis { n, .. } => Err(Note::AxisCount {
                    id: id as u16,
                    halves: n,
                    count: count as u8,
                }),
            };
            // keep_pad: the first mapping stays the title's when another of
            // the action's mappings can take the key (or holds it already).
            let mut keep = false;
            if plan.keep_pad {
                let mut other = false;
                if whole {
                    for &map in &maps[1..n] {
                        match self.takes_key(m, l, map, &entry) {
                            Ok(true) => {
                                other = true;
                                break;
                            }
                            Ok(false) => {}
                            Err(Unreadable) => {
                                skipped = true;
                                break 'binds;
                            }
                        }
                    }
                }
                keep = other;
                if !keep {
                    self.once(3, id, Note::PadReplaced(id as u16));
                }
            }
            let known = self.bound[id / 64] & (1 << (id % 64)) != 0;
            for &map in &maps[usize::from(keep)..n] {
                match self.rebind(m, l, map, action, Some(id), keep, entry) {
                    Ok(Done::Written) => {
                        changed = true;
                        self.bound[id / 64] |= 1 << (id % 64);
                        if known { again += 1 } else { fresh += 1 }
                    }
                    Ok(Done::Skipped) => {}
                    Ok(Done::Stop) => break 'binds,
                    Err(Unreadable) => {
                        skipped = true;
                        break 'binds;
                    }
                }
            }
        }
        if !self.refused && !self.full && !skipped {
            // What it wrote before an unreadable mapping still counts.
            if self.hidden(m, plan, table, take, &mut changed).is_err() {
                skipped = true;
            }
        }
        if skipped {
            self.note(Note::PassSkipped);
        }
        if changed {
            m.mark_dirty();
            // With pad_turn off too: hidden mappings are bound in play.
            m.sources_changed();
        }
        if fresh + again > 0 {
            self.note(Note::Bound { fresh, again });
        }
    }

    /// Hands the mappings holding a list of ours back to the title's list
    /// (a controller's turn; not those of `pad_turn_except`'s actions), or
    /// the other way (the keys'), from where the last pass of this turn
    /// stopped. With `one`, stops after the first written and notes it.
    /// How many were written, and whether all were gone over.
    fn turn<M: Mapper>(&mut self, m: &mut M, l: &Layout, plan: &Plan, one: bool) -> (u16, R<bool>) {
        let mut n = 0;
        while let Some(&lent) = self.lent.get(self.turn_at) {
            let (from, to) = if self.pad_turn {
                (lent.ours, lent.theirs)
            } else {
                (lent.theirs, lent.ours)
            };
            let kept = self.pad_turn && plan.turn_except.contains(&usize::from(lent.id));
            let written = !kept
                && match swap(m, l, &lent, from, to) {
                    Ok(w) => w,
                    Err(Unreadable) => return (n, Err(Unreadable)),
                };
            self.turn_at += 1;
            if written {
                n += 1;
                if one {
                    self.note(Note::TurnStep {
                        at: (self.turn_at - 1) as u16,
                        id: lent.id,
                    });
                    break;
                }
            }
        }
        (n, Ok(self.turn_at >= self.lent.len()))
    }

    /// The hidden mappings caught since the last pass; `changed` is set
    /// once one is written (also when a later one cannot be read).
    fn hidden<M: Mapper>(
        &mut self,
        m: &mut M,
        plan: &Plan,
        table: &Controls,
        take: impl FnOnce(&mut [Caught; HIDDEN_MAX]) -> usize,
        changed: &mut bool,
    ) -> R<()> {
        let l = &table.layout;
        let mut caught = [(0usize, 0usize); HIDDEN_MAX];
        let n = take(&mut caught).min(HIDDEN_MAX);
        for &(map, action) in &caught[..n] {
            let Some((binding, cur)) = hidden_head(m, l, map, action)? else {
                continue;
            };
            if self.ours.binary_search(&cur).is_ok() || self.seen.contains(&(map, cur)) {
                continue;
            }
            if self.seen.len() < SEEN_MAX {
                self.seen.push((map, cur));
            }
            let mut srcs = [0u32; MAX_MAPPINGS];
            let count = sources(m, l, cur, &mut srcs)?;
            let key = count.and_then(|c| plan.hidden_key(binding, &srcs[..c], &table.pad_sources));
            let done = match key {
                Some(key) => {
                    self.rebind(m, l, map, action, None, false, |_, _, third, _| {
                        Ok((key, third))
                    })?
                }
                None => Done::Skipped,
            };
            self.note(Note::Hidden {
                binding,
                key: if done == Done::Written {
                    key.unwrap_or(0)
                } else {
                    0
                },
            });
            match done {
                Done::Written => *changed = true,
                Done::Skipped => {}
                Done::Stop => break,
            }
        }
        Ok(())
    }

    /// Whether mapping `map` could take the key now, or holds a list of
    /// ours already: of a mapping class, on a readable list whose length
    /// `entry` accepts. Reads only.
    fn takes_key<M: Mapper>(
        &mut self,
        m: &mut M,
        l: &Layout,
        map: usize,
        entry: &impl Fn(usize, usize, u32, u32) -> Result<(u16, u32), Note>,
    ) -> R<bool> {
        if !ptr_ok(map) {
            return Ok(false);
        }
        let vtable = read_ptr(m, map)?;
        if !m.mapping_class(vtable) {
            return Ok(false);
        }
        let cur = read_ptr(m, map + l.mapping_sources)?;
        if self.ours.binary_search(&cur).is_ok() {
            return Ok(true);
        }
        if !ptr_ok(cur) {
            return Ok(false);
        }
        let count = read_u32(m, cur + l.list_count)? as usize;
        let entries = read_ptr(m, cur + l.list_entries)?;
        Ok(count > 0
            && count <= l.list_most.min(MAX_LIST)
            && ptr_ok(entries)
            && entry(0, count, 0, 0).is_ok())
    }

    /// Points mapping `map` (of `action`) at a new list of ours, entry `i`
    /// from `entry(i, count, its mode, the first entry's mode)`, unless it
    /// holds one already. The first write checks the memory and attaches
    /// the keyboard first; either failing refuses the whole native binding.
    /// With `not_first` (keep_pad), the mapping is written only while it is
    /// not its action's first.
    #[allow(clippy::too_many_arguments)]
    fn rebind<M: Mapper>(
        &mut self,
        m: &mut M,
        l: &Layout,
        map: usize,
        action: usize,
        id: Option<usize>,
        not_first: bool,
        entry: impl Fn(usize, usize, u32, u32) -> Result<(u16, u32), Note>,
    ) -> R<Done> {
        if !ptr_ok(map) {
            return Ok(Done::Skipped);
        }
        let vtable = read_ptr(m, map)?;
        if !m.mapping_class(vtable) {
            if let Some(id) = id {
                self.once(2, id, Note::OddMapping(id as u16));
            }
            return Ok(Done::Skipped);
        }
        let cur = read_ptr(m, map + l.mapping_sources)?;
        if self.ours.binary_search(&cur).is_ok() || !ptr_ok(cur) {
            return Ok(Done::Skipped);
        }
        let count = read_u32(m, cur + l.list_count)? as usize;
        let entries = read_ptr(m, cur + l.list_entries)?;
        if count == 0 || count > l.list_most.min(MAX_LIST) || !ptr_ok(entries) {
            return Ok(Done::Skipped);
        }
        // What the entries will be depends on the count alone (an axis needs as many halves).
        if let Err(n) = entry(0, count, 0, 0) {
            if let Some(id) = id {
                self.once(1, id, n);
            }
            return Ok(Done::Skipped);
        }
        if self.ours.len() == OURS_MAX {
            self.full = true;
            self.note(Note::ListsFull);
            return Ok(Done::Stop);
        }
        if !self.written {
            let ok = m.usable(map + l.mapping_sources, 8, true)
                && m.usable(cur, l.list_entries + 8, false)
                && m.usable(entries, l.entry_size * count, false);
            if !ok {
                self.refuse(Refusal::Memory);
                return Ok(Done::Stop);
            }
            let dev = m.keyboard_id();
            self.kb = Some(dev);
            self.note(Note::Keyboard(dev));
            if dev >= 32 {
                self.refuse(Refusal::Keyboard);
                return Ok(Done::Stop);
            }
            m.attach(dev);
            self.written = true;
        }
        let mut out = [(0u16, 0u32); MAX_LIST];
        let third0 = read_u32(m, entries + 8)?;
        for (i, o) in out[..count].iter_mut().enumerate() {
            let third = read_u32(m, entries + l.entry_size * i + 8)?;
            match entry(i, count, third, third0) {
                Ok(e) => *o = e,
                Err(_) => return Ok(Done::Skipped),
            }
        }
        let head = 0x10;
        let list = m.alloc(head + l.entry_size * count + 4);
        if !ptr_ok(list) {
            return Ok(Done::Skipped);
        }
        // Just before the write (the title ran its own code since the reads:
        // the attach, the allocator): the mapping is still its action's (and
        // with keep_pad not its first), of a mapping class, on the list the
        // entries came from. If not, the new list stays unused (a few dozen
        // bytes).
        match held_by(m, l, action, map)? {
            Some(at) if !(not_first && at == 0) => {}
            _ => return Ok(Done::Skipped),
        }
        let vtable = read_ptr(m, map)?;
        if !m.mapping_class(vtable) || read_ptr(m, map + l.mapping_sources)? != cur {
            return Ok(Done::Skipped);
        }
        // SAFETY: our new list (head + count entries), then the slot of a
        // mapping its action still lists (checked just above, on the thread
        // and under the lock the title frees mappings on).
        unsafe {
            m.write_u32(list, count as u32);
            m.write_u32(list + l.list_count, count as u32);
            m.write_ptr(list + l.list_entries, list + head);
            for (i, &(key, third)) in out[..count].iter().enumerate() {
                let e = list + head + l.entry_size * i;
                m.write_u32(e, u32::from(key));
                m.write_u32(e + 4, l.no_second);
                m.write_u32(e + 8, third);
            }
            m.write_ptr(map + l.mapping_sources, list);
        }
        if let Err(at) = self.ours.binary_search(&list) {
            self.ours.insert(at, list);
        }
        // A mapping bound again (the title gave it a new list, or it is a
        // new mapping at a freed one's address): its older entry is stale.
        // Order matters only within a turn, and none is part-way while a
        // pass binds (a controller's returns first; the keys' runs to the
        // end or stops the pass), so `turn_at` needs no adjusting.
        if let Some(i) = self.lent.iter().position(|e| e.map == map) {
            self.lent.swap_remove(i);
        }
        if self.lent.len() < OURS_MAX {
            self.lent.push(Lent {
                map,
                action,
                ours: list,
                theirs: cur,
                id: id.map_or(u16::MAX, |i| i as u16),
                not_first,
            });
        }
        self.bound_any = true;
        Ok(Done::Written)
    }
}

fn read_u32<M: Mapper>(m: &mut M, at: usize) -> R<u32> {
    m.read_u32(at).ok_or(Unreadable)
}

fn read_ptr<M: Mapper>(m: &mut M, at: usize) -> R<usize> {
    m.read_ptr(at).ok_or(Unreadable)
}

/// Points `lent`'s mapping from list `from` to list `to` (one is ours, made
/// from the other), if its action still lists it (with keep_pad not as its
/// first), it is of a mapping class, it holds `from`, and both lists have
/// one length (the mapping's per-source state was sized for it).
fn swap<M: Mapper>(m: &mut M, l: &Layout, lent: &Lent, from: usize, to: usize) -> R<bool> {
    let map = lent.map;
    match held_by(m, l, lent.action, map)? {
        Some(at) if !(lent.not_first && at == 0) => {}
        _ => return Ok(false),
    }
    let vtable = read_ptr(m, map)?;
    if !m.mapping_class(vtable) || read_ptr(m, map + l.mapping_sources)? != from {
        return Ok(false);
    }
    if read_u32(m, from + l.list_count)? != read_u32(m, to + l.list_count)? {
        return Ok(false);
    }
    // SAFETY: the source-list slot of a mapping its action still lists
    // (checked just above, on the thread and under the lock the title
    // frees mappings on); `to` is a list of ours (never freed) or the
    // title's list this mapping was made on (alive while the mapping is).
    unsafe { m.write_ptr(map + l.mapping_sources, to) };
    Ok(true)
}

/// Where `action`, if it is one of the mapper's action objects, lists `map`
/// among its mappings now (None: not there).
fn held_by<M: Mapper>(m: &mut M, l: &Layout, action: usize, map: usize) -> R<Option<usize>> {
    if !ptr_ok(action) || !m.owns(action) {
        return Ok(None);
    }
    let at = action + l.action_mappings;
    let count = read_u32(m, at + l.list_count)? as usize;
    let array = read_ptr(m, at + l.list_entries)?;
    if count == 0 || count > MAX_MAPPINGS || !ptr_ok(array) {
        return Ok(None);
    }
    for i in 0..count {
        if read_ptr(m, array + 8 * i)? == map {
            return Ok(Some(i));
        }
    }
    Ok(None)
}

/// A caught mapping's binding and list, if its action still lists it and
/// it is of a mapping class.
fn hidden_head<M: Mapper>(
    m: &mut M,
    l: &Layout,
    map: usize,
    action: usize,
) -> R<Option<(u32, usize)>> {
    if !ptr_ok(map) || held_by(m, l, action, map)?.is_none() {
        return Ok(None);
    }
    let vtable = read_ptr(m, map)?;
    if !m.mapping_class(vtable) {
        return Ok(None);
    }
    Ok(Some((
        read_u32(m, map + l.mapping_binding)?,
        read_ptr(m, map + l.mapping_sources)?,
    )))
}

/// Action `id`'s object and its mapping pointers into `out`; how many (0:
/// none, or not one of the mapper's actions), and whether every slot held
/// a pointer (so `out[0]` is the action's first mapping).
fn mappings<M: Mapper>(
    m: &mut M,
    l: &Layout,
    id: usize,
    out: &mut [usize; MAX_MAPPINGS],
) -> R<(usize, usize, bool)> {
    let Some(action) = m.action(id).filter(|&a| ptr_ok(a) && m.owns(a)) else {
        return Ok((0, 0, false));
    };
    let at = action + l.action_mappings;
    let count = read_u32(m, at + l.list_count)? as usize;
    let array = read_ptr(m, at + l.list_entries)?;
    if count == 0 || count > MAX_MAPPINGS || !ptr_ok(array) {
        return Ok((action, 0, false));
    }
    let mut n = 0;
    for i in 0..count {
        let p = read_ptr(m, array + 8 * i)?;
        if ptr_ok(p) {
            out[n] = p;
            n += 1;
        }
    }
    Ok((action, n, n == count))
}

/// A list's sources into `out`; how many (None: not a list we can read).
fn sources<M: Mapper>(
    m: &mut M,
    l: &Layout,
    list: usize,
    out: &mut [u32; MAX_MAPPINGS],
) -> R<Option<usize>> {
    if !ptr_ok(list) {
        return Ok(None);
    }
    let count = read_u32(m, list + l.list_count)? as usize;
    let entries = read_ptr(m, list + l.list_entries)?;
    if count == 0 || count > MAX_MAPPINGS || !ptr_ok(entries) {
        return Ok(None);
    }
    for (i, o) in out[..count].iter_mut().enumerate() {
        *o = read_u32(m, entries + l.entry_size * i)?;
    }
    Ok(Some(count))
}

/// One event for the title's input queue: a key or mouse button `code`
/// down or up on keyboard device `dev`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyEvent {
    pub packed: u32,
    pub flags: u32,
    pub zero: u32,
    pub value: f32,
}

pub fn key_event(dev: u8, code: u16, down: bool, l: &Layout) -> KeyEvent {
    KeyEvent {
        packed: (u32::from(code) << 8) | u32::from(dev),
        flags: if down { l.event_down } else { l.event_up },
        zero: 0,
        value: if down { 1.0 } else { 0.0 },
    }
}

#[path = "bind_plan.rs"]
mod plan;
pub use plan::{PadTurn, Plan, Want};

#[path = "bind_live.rs"]
mod live;
pub use live::{changed_before, set_changed_hook};

#[cfg(test)]
#[path = "bind_tests.rs"]
mod tests;
