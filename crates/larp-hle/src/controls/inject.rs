//! Ported from truekeys (crates/controls/src/hooks.rs, MIT, Copyright (c) 2026
//! the truekeys contributors, github.com/FiveNine/truekeys @ af58f67). The
//! licence is in `super`. larp's changes: the hooks are `callhook` routines
//! (a before routine that takes the return, an after routine that changes
//! `rax`) instead of replacement functions behind naked thunks, and the
//! pressed-bit read is the title's answer or-ed with ours.
//!
//! **Action values.** An action keeps its input in rows of 48 bytes; its
//! readers fetch row 0 through the title's row read, and at the hooked calls
//! the caller holds the action's state in rdi (current and previous value)
//! or rsi (history: hold time, recent presses). When the step drives that
//! action, the reader gets a copy of the row instead: the value now and last
//! frame are the larger (by size) of the title's and ours, and the history
//! points at a ring of ours (`RING` changes on the title's input clock).
//! Disabled actions still read 0: the title's own filter after the read
//! checks the enable bytes as before.
//!
//! **Pressed bit.** Some code asks the title's pressed-bit read instead (39
//! calls, 2 tail jumps, the held-input watcher); when the title says no and
//! the action takes input and we hold it past 0.5, the answer is yes.
//!
//! **Copy lifetime.** Copies are handed out from a small ring of cells per
//! thread ([`CELLS`]), so a cell is reused only after [`CELLS`] more hooked
//! row reads on the same thread. That is enough because of how the build's
//! seven hooked callers use the row (`larp_game::controls`' row-read sites,
//! read in the code): the current and previous value readers load one
//! float from it in the instruction right after the call and drop the
//! pointer; the five history readers keep it in a register while they call
//! only small leaf helpers of the history ring (none of which reaches a
//! hooked row read), and return a flag or a count, never the pointer. So no
//! caller makes another hooked row read on its thread while it still holds
//! a copy, and no copy outlives its caller. The cells are per thread because
//! nothing in the build ties these readers to one thread: a reader on one
//! thread is never overwritten by another thread's reads, however many.

use std::cell::{RefCell, UnsafeCell};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use larp_loader::callhook::FullRegs;

/// History entries per action (newest last).
pub const RING: usize = 8;
/// Driven actions at once.
pub const SLOTS: usize = 64;
/// The input source written into copies (what the title itself uses for "none").
const SOURCE: u32 = 0x00F0_00FF;

/// One driven action: its state, id, value now and last frame, and its
/// value changes (value, input-clock ms), oldest first.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drive {
    pub state: usize,
    pub id: u16,
    pub cur: f32,
    pub prev: f32,
    pub ring: [(f32, u32); RING],
    pub ring_n: u8,
}

impl Drive {
    pub fn history(&self) -> &[(f32, u32)] {
        &self.ring[..usize::from(self.ring_n)]
    }
}

struct Slot {
    state: AtomicUsize,
    cur: AtomicU32,
    prev: AtomicU32,
    /// (value bits << 32) | time, oldest first; `ring_n` used.
    ring: [AtomicU64; RING],
    ring_n: AtomicU32,
}

#[allow(clippy::declare_interior_mutable_const)]
const SLOT: Slot = Slot {
    state: AtomicUsize::new(0),
    cur: AtomicU32::new(0),
    prev: AtomicU32::new(0),
    ring: [const { AtomicU64::new(0) }; RING],
    ring_n: AtomicU32::new(0),
};
#[allow(clippy::declare_interior_mutable_const)]
const BANK: [Slot; SLOTS] = [SLOT; SLOTS];
static BANKS: [[Slot; SLOTS]; 2] = [BANK, BANK];
static COUNT: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
static LIVE: AtomicUsize = AtomicUsize::new(0);

/// Makes `list` what the title's readers see from now on. Written into the
/// bank not in use, then switched to: a reader still in the other one (a
/// frame old) finishes with consistent values.
pub fn publish(list: &[Drive]) {
    let next = 1 - LIVE.load(Ordering::Relaxed);
    let n = list.len().min(SLOTS);
    for (slot, d) in BANKS[next].iter().zip(&list[..n]) {
        slot.state.store(d.state, Ordering::Relaxed);
        slot.cur.store(d.cur.to_bits(), Ordering::Relaxed);
        slot.prev.store(d.prev.to_bits(), Ordering::Relaxed);
        for (r, &(v, t)) in slot.ring.iter().zip(d.history()) {
            r.store(
                (u64::from(v.to_bits()) << 32) | u64::from(t),
                Ordering::Relaxed,
            );
        }
        slot.ring_n.store(u32::from(d.ring_n), Ordering::Relaxed);
    }
    COUNT[next].store(n, Ordering::Relaxed);
    LIVE.store(next, Ordering::Release);
}

fn find_slot(state: usize) -> Option<&'static Slot> {
    if state == 0 {
        return None;
    }
    let b = LIVE.load(Ordering::Acquire);
    let n = COUNT[b].load(Ordering::Relaxed);
    BANKS[b][..n]
        .iter()
        .find(|slot| slot.state.load(Ordering::Relaxed) == state)
}

/// The value we hold on the action with this state now, if we drive it.
fn driven(state: usize) -> Option<f32> {
    find_slot(state).map(|s| f32::from_bits(s.cur.load(Ordering::Relaxed)))
}

fn further(a: f32, b: f32) -> f32 {
    if b.abs() > a.abs() { b } else { a }
}

// --- Row copies --------------------------------------------------------------

type Row = [u32; 12];
type Ring = [u32; 3 * (RING + 1)];

/// Our values merged into `row` (a copy of the title's row 0), and our
/// history into `ring`: a 0 entry at time 0 (long ago), then the changes,
/// oldest first. The row's history fields (capacity, count, entries, newest
/// index) are set to `ring` at `ring_at`.
fn merge(
    row: &mut Row,
    ring: &mut Ring,
    cur: f32,
    prev: f32,
    history: &[(u32, u32)],
    ring_at: u64,
) {
    if cur != 0.0 {
        row[0] = SOURCE;
    }
    row[1] = further(f32::from_bits(row[1]), cur).to_bits();
    if prev != 0.0 {
        row[2] = SOURCE;
    }
    row[3] = further(f32::from_bits(row[3]), prev).to_bits();
    let n = history.len().min(RING);
    ring[..3].copy_from_slice(&[SOURCE, 0, 0]);
    for (i, &(value, time)) in history[..n].iter().enumerate() {
        ring[3 * (i + 1)..3 * (i + 2)].copy_from_slice(&[SOURCE, value, time]);
    }
    row[6] = (RING + 1) as u32;
    row[7] = (n + 1) as u32;
    row[8] = ring_at as u32;
    row[9] = (ring_at >> 32) as u32;
    row[10] = n as u32;
    row[11] = 0;
}

#[repr(C)]
struct RowAndRing {
    row: Row,
    ring: Ring,
}

/// Cells per thread: one is enough for the build's callers (see the
/// module); the rest are margin.
pub const CELLS: usize = 4;

/// One thread's cells and the next one to hand out.
struct Cells {
    cell: [UnsafeCell<RowAndRing>; CELLS],
    at: std::cell::Cell<usize>,
}

thread_local! {
    static OWN: Cells = const {
        Cells {
            cell: [const {
                UnsafeCell::new(RowAndRing {
                    row: [0; 12],
                    ring: [0; 3 * (RING + 1)],
                })
            }; CELLS],
            at: std::cell::Cell::new(0),
        }
    };
}

/// The calling thread's next cell (it stays where it is while the thread lives).
fn next_cell() -> *mut RowAndRing {
    OWN.with(|c| {
        let i = c.at.get();
        c.at.set((i + 1) % CELLS);
        c.cell[i].get()
    })
}

/// A copy of the row at `original` with our values, if we drive `state`.
///
/// # Safety
/// `original` points at a readable row.
unsafe fn copy_row(original: *const Row, state: usize) -> Option<*const Row> {
    let slot = find_slot(state)?;
    let mut history = [(0u32, 0u32); RING];
    let n = (slot.ring_n.load(Ordering::Relaxed) as usize).min(RING);
    for (h, r) in history.iter_mut().zip(&slot.ring[..n]) {
        let e = r.load(Ordering::Relaxed);
        *h = ((e >> 32) as u32, e as u32);
    }
    let cell = next_cell();
    // SAFETY: the caller's row; this thread's cell, handed to this reader
    // alone (no other thread has it, and this thread reads no other row
    // before the reader is done with it: see the module).
    unsafe {
        let out = &mut *cell;
        out.row = original.read_unaligned();
        let ring_at = out.ring.as_ptr() as u64;
        let (cur, prev) = (
            slot.cur.load(Ordering::Relaxed),
            slot.prev.load(Ordering::Relaxed),
        );
        merge(
            &mut out.row,
            &mut out.ring,
            f32::from_bits(cur),
            f32::from_bits(prev),
            &history[..n],
            ring_at,
        );
        Some(&raw const out.row)
    }
}

// --- Pressed bit -------------------------------------------------------------

/// Whether we press an action the title's pressed-bit read said no to: its
/// pressed bit is one the title reads, it takes input, and we hold it past
/// 0.5.
fn press_answer(digital: bool, enabled: u8, blocked: u8, ours: Option<f32>) -> bool {
    digital && enabled == 1 && blocked & 1 == 0 && ours.is_some_and(|v| v.abs() > 0.5)
}

// --- The hooks ---------------------------------------------------------------

/// What the hooks need: the build's layout and the two after stubs.
struct Hooks {
    layout: larp_game::controls::Layout,
    row_after: usize,
    press_after: usize,
}

static HOOKS: OnceLock<Hooks> = OnceLock::new();

/// Sets what the hooks need, once, before any is in.
pub fn set_hooks(layout: larp_game::controls::Layout, row_after: usize, press_after: usize) {
    let _ = HOOKS.set(Hooks {
        layout,
        row_after,
        press_after,
    });
}

/// Returns taken by a before routine, per thread, newest last: (the real
/// return address, the action state for a row read). Fixed size: a full
/// stack takes no more (that read gets the title's answer).
struct Taken {
    at: [(u64, usize); 16],
    n: usize,
}

thread_local! {
    static TAKEN: RefCell<Taken> = const { RefCell::new(Taken { at: [(0, 0); 16], n: 0 }) };
}

fn take_return(regs: &mut FullRegs, stub: usize, state: usize) {
    TAKEN.with(|t| {
        let mut t = t.borrow_mut();
        if t.n < t.at.len() && stub != 0 {
            let n = t.n;
            t.at[n] = (regs.regs.ret, state);
            t.n += 1;
            regs.regs.ret = stub as u64;
        }
    });
}

fn taken(hook: &str) -> (u64, usize) {
    let top = TAKEN.with(|t| {
        let mut t = t.borrow_mut();
        t.n.checked_sub(1).map(|n| {
            t.n = n;
            t.at[n]
        })
    });
    top.unwrap_or_else(|| crate::hook_return_lost(hook))
}

/// Row reads: only row 0 of a driven action is ours.
fn row_before(regs: &mut FullRegs, state: usize) {
    super::state::minigame_seen(state);
    if super::trace::on()
        && regs.regs.r8 as u32 == 0
        && let Some(h) = HOOKS.get()
    {
        // SAFETY: the row read's own arguments (row count, rows), for the
        // row the title is about to read.
        unsafe {
            super::trace::row(
                state,
                h.layout.action_state,
                regs.regs.rcx as u32,
                regs.regs.rdx as usize,
                driven(state),
            )
        };
    }
    if regs.regs.r8 as u32 == 0
        && find_slot(state).is_some()
        && let Some(h) = HOOKS.get()
    {
        take_return(regs, h.row_after, state);
    }
}

/// # Safety
/// Called by the row-read thunk with its saved registers (the caller's rdi holds the state).
pub unsafe extern "C" fn row_before_rdi(regs: *mut FullRegs) {
    // SAFETY: the thunk's saved registers.
    let regs = unsafe { &mut *regs };
    row_before(regs, regs.rdi as usize);
}

/// # Safety
/// As [`row_before_rdi`], with the state in rsi.
pub unsafe extern "C" fn row_before_rsi(regs: *mut FullRegs) {
    // SAFETY: the thunk's saved registers.
    let regs = unsafe { &mut *regs };
    row_before(regs, regs.rsi as usize);
}

/// # Safety
/// Called by the after stub of a row read whose return [`row_before`] took.
pub unsafe extern "C" fn row_after(rax: *mut u64, ret: *mut u64) {
    let (real, state) = taken("native controls row read");
    // SAFETY: the stub's saved rax and return slot; a non-null rax is the title's row.
    unsafe {
        *ret = real;
        let original = *rax as *const Row;
        if !original.is_null()
            && let Some(copy) = copy_row(original, state)
        {
            *rax = copy as u64;
        }
    }
}

/// # Safety
/// Called by the pressed-bit thunk with its saved registers (rcx: the action).
pub unsafe extern "C" fn press_before(regs: *mut FullRegs) {
    // SAFETY: the thunk's saved registers.
    let regs = unsafe { &mut *regs };
    let action = regs.regs.rcx as *const u8;
    let Some(h) = HOOKS.get().filter(|_| !action.is_null()) else {
        return;
    };
    let l = &h.layout;
    let state = action.wrapping_add(l.action_state);
    // SAFETY: the action the title's read is about to look at (the same bytes).
    let (flags, enabled, blocked) = unsafe {
        (
            action.add(l.action_flags).read(),
            state.add(l.state_enabled).read(),
            state.add(l.state_blocked).read(),
        )
    };
    if press_answer(
        flags & l.action_digital_bit != 0,
        enabled,
        blocked,
        driven(state as usize),
    ) {
        take_return(regs, h.press_after, 0);
    }
}

/// # Safety
/// Called by the after stub of a pressed-bit read whose return [`press_before`] took.
pub unsafe extern "C" fn press_after(rax: *mut u64, ret: *mut u64) {
    let (real, _) = taken("native controls pressed bit");
    // SAFETY: the stub's saved rax and return slot.
    unsafe {
        *ret = real;
        *rax = (*rax & !0xFF) | 1;
    }
}

/// The per-frame step, then the right stick the title is about to write
/// (x in xmm1, y in xmm2, + down: the table checks the loads before the
/// call) with the step's on each axis where it is further: the weapon
/// wheel's pointer and `pad:RS_*` in the same frame, and a controller's
/// stick never lowered.
///
/// # Safety
/// Called by the right-stick writer's thunk, once per input frame on the title's input thread.
pub unsafe extern "C" fn frame_before(regs: *mut FullRegs) {
    super::on_frame();
    // SAFETY: the thunk's saved registers, written back when this returns.
    let regs = unsafe { &mut *regs };
    let (x, y) = super::output::right_stick((regs.float(1), regs.float(2)));
    regs.set_float(1, x);
    regs.set_float(2, y);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static BANKS_LOCK: Mutex<()> = Mutex::new(());

    fn drive(state: usize, cur: f32, prev: f32, history: &[(f32, u32)]) -> Drive {
        let mut d = Drive {
            state,
            id: 1,
            cur,
            prev,
            ..Default::default()
        };
        d.ring[..history.len()].copy_from_slice(history);
        d.ring_n = history.len() as u8;
        d
    }

    #[test]
    fn a_copy_holds_the_further_value_our_sources_and_our_history_ring() {
        let _g = BANKS_LOCK.lock().unwrap();
        publish(&[drive(0x5000, -1.0, 0.0, &[(-1.0, 900)])]);
        // The title's row: source 7, value 0.25 now, 0.5 last frame, a history of its own.
        let original: Row = [
            7,
            0.25f32.to_bits(),
            7,
            0.5f32.to_bits(),
            0,
            0,
            4,
            2,
            0xAA,
            0xBB,
            1,
            0,
        ];
        // SAFETY: our row.
        let copy = unsafe { copy_row(&raw const original, 0x5000) }.expect("driven");
        // SAFETY: the copy's cell, read right away.
        let (row, ring) = unsafe { (*copy, *copy.cast::<u8>().add(48).cast::<Ring>()) };
        assert_eq!(row[0], SOURCE);
        assert_eq!(f32::from_bits(row[1]), -1.0);
        // Nothing of ours last frame: the title's source and value stay.
        assert_eq!((row[2], f32::from_bits(row[3])), (7, 0.5));
        assert_eq!(
            (row[6], row[7], row[10], row[11]),
            (RING as u32 + 1, 2, 1, 0)
        );
        let ring_at = u64::from(row[8]) | u64::from(row[9]) << 32;
        assert_eq!(ring_at, copy as u64 + 48);
        assert_eq!(ring[..6], [SOURCE, 0, 0, SOURCE, (-1.0f32).to_bits(), 900]);
        // Not driven: no copy; the original is untouched.
        // SAFETY: our row.
        assert!(unsafe { copy_row(&raw const original, 0x6000) }.is_none());
        publish(&[]);
        assert!(find_slot(0x5000).is_none());
    }

    #[test]
    fn a_copy_is_never_overwritten_by_another_threads_reads() {
        let _g = BANKS_LOCK.lock().unwrap();
        publish(&[
            drive(0x5000, 1.0, 0.0, &[(1.0, 7)]),
            drive(0x6000, -0.5, 0.0, &[]),
        ]);
        let original: Row = [0; 12];
        // A reader holding its copy (the worst the build's callers do is
        // hold it across their leaf helpers; here: while another thread reads
        // 1000 rows, far more than any ring).
        // SAFETY: our row.
        let held = unsafe { copy_row(&raw const original, 0x5000) }.expect("driven") as usize;
        // SAFETY: the copy, read right away.
        let before = unsafe { *(held as *const Row) };
        std::thread::spawn(move || {
            for _ in 0..1000 {
                // SAFETY: our row.
                let c = unsafe { copy_row(&raw const original, 0x6000) }.expect("driven");
                assert_ne!(c as usize, held, "another thread's cell");
            }
        })
        .join()
        .unwrap();
        // SAFETY: the held copy (this thread's cell).
        assert_eq!(unsafe { *(held as *const Row) }, before);
        assert_eq!(f32::from_bits(before[1]), 1.0);
        // On its own thread a cell comes back only after CELLS reads.
        // SAFETY: our row.
        let next: Vec<usize> = (0..CELLS)
            .map(|_| unsafe { copy_row(&raw const original, 0x6000) }.unwrap() as usize)
            .collect();
        assert_eq!(next[CELLS - 1], held);
        assert!(next[..CELLS - 1].iter().all(|&c| c != held));
        publish(&[]);
    }

    #[test]
    fn the_title_keeps_a_larger_value_of_its_own() {
        let mut row: Row = [3, 0.75f32.to_bits(), 3, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut ring: Ring = [0; 27];
        merge(&mut row, &mut ring, 0.5, 0.25, &[], 0x1234_5678_9ABC);
        assert_eq!((row[0], f32::from_bits(row[1])), (SOURCE, 0.75));
        assert_eq!((row[2], f32::from_bits(row[3])), (SOURCE, 0.25));
        assert_eq!(
            (row[7], row[8], row[9], row[10]),
            (1, 0x5678_9ABC, 0x1234, 0)
        );
        assert_eq!(further(-0.4, 0.3), -0.4);
    }

    #[test]
    fn publishing_switches_banks_and_keeps_the_newest_ring_entries() {
        let _g = BANKS_LOCK.lock().unwrap();
        let history: Vec<(f32, u32)> = (0..RING as u32).map(|t| (t as f32, t)).collect();
        publish(&[drive(0x10, 1.0, 1.0, &history), drive(0x20, 0.0, 1.0, &[])]);
        let first = LIVE.load(Ordering::Relaxed);
        assert_eq!(driven(0x10), Some(1.0));
        assert_eq!(driven(0x20), Some(0.0));
        assert_eq!(
            find_slot(0x10).unwrap().ring_n.load(Ordering::Relaxed),
            RING as u32
        );
        publish(&[drive(0x30, 0.5, 0.0, &[])]);
        assert_ne!(LIVE.load(Ordering::Relaxed), first);
        assert_eq!((driven(0x10), driven(0x30)), (None, Some(0.5)));
        assert_eq!(driven(0), None);
        publish(&[]);
    }

    #[test]
    fn the_pressed_bit_is_ours_only_for_an_enabled_digital_action_held_past_half() {
        assert!(press_answer(true, 1, 0, Some(1.0)));
        assert!(press_answer(true, 1, 2, Some(-0.6)));
        assert!(!press_answer(true, 1, 0, Some(0.5)));
        assert!(!press_answer(true, 1, 0, None));
        assert!(!press_answer(false, 1, 0, Some(1.0)));
        assert!(!press_answer(true, 0, 0, Some(1.0)));
        assert!(!press_answer(true, 1, 1, Some(1.0)));
    }

    #[test]
    fn taken_returns_come_back_newest_first_and_a_full_stack_takes_no_more() {
        let mut regs: FullRegs = unsafe { std::mem::zeroed() };
        for i in 0..20u64 {
            regs.regs.ret = 0x1000 + i;
            take_return(&mut regs, 0xBEEF, i as usize);
        }
        // The 17th on was left alone.
        assert_eq!(regs.regs.ret, 0x1000 + 19);
        assert_eq!(taken("test"), (0x1000 + 15, 15));
        for i in (0..15).rev() {
            assert_eq!(taken("test"), (0x1000 + i, i as usize));
        }
        // No stub yet (not installed): nothing is taken.
        regs.regs.ret = 0x77;
        take_return(&mut regs, 0, 1);
        assert_eq!(regs.regs.ret, 0x77);
    }
}
