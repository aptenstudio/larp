//! `[options] trace_reads = on` (larp's own, off by default, applied again
//! when the bindings file is reloaded): which actions the title reads as
//! non-zero, for a report of a control that does not work.
//!
//! The hooked row reads (`super::inject`) record a non-zero row-0 value per
//! action: the action's id, the value the reader gets, whether the title's
//! own row (a controller, or a `[native]` key through its mappings) or the
//! port's stand-in value supplied it, and the player's state. Each id is
//! recorded at most once per [`PERIOD_MS`]; the watcher thread drains the
//! records and writes the log lines, with the action's name when the
//! bindings file names it.
//!
//! Off, a hook pays one relaxed atomic load. On, the title's threads only
//! load and store atomics in fixed tables: no lock, no allocation, no file.
//! The id of an action is found through a table of the action array's
//! indexes, filled on the title's input thread by the per-frame step (every
//! [`IDS_MS`] while on, and when the array moves).
//!
//! Under the same switch: the thread each of three hooks runs on (the
//! per-frame step, the mouse look hook in `crate::mousehook`, the vehicle
//! camera's auto-centre hook in `crate::vehicle`), logged once each; each
//! weapon-slot equip's slots (`super::tick_weapons`); and per changed
//! inventory scan, whether the title's equip check finds each item among
//! the slots it compares a guid against ([`carried`]).

use std::sync::atomic::{
    AtomicBool, AtomicU8, AtomicU16, AtomicU32, AtomicU64, AtomicUsize, Ordering,
};

use super::tick::MAX_ACTIONS;

/// An action is recorded at most once per this long (ms).
pub const PERIOD_MS: u64 = 1000;
/// The index table is filled again this often while on (ms).
pub const IDS_MS: u64 = 5000;

static ON: AtomicBool = AtomicBool::new(false);

/// Turns the trace on or off (the per-frame step, from the bindings).
pub fn set(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Whether the trace is on: what a hook asks first.
#[inline]
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Whether an id last recorded at `last` (ms + 1; 0: never) may be recorded at `now`.
pub fn due(last: u64, now: u64) -> bool {
    last == 0 || now >= (last - 1).saturating_add(PERIOD_MS)
}

/// One recorded read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Read {
    pub id: u16,
    pub value: f32,
    /// The port's stand-in value supplied it (else the title's own row).
    pub port: bool,
    /// The player's state then (an index in `super::state::STATES`).
    pub state: u8,
}

/// The per-id records (one instance for the live title, others in tests).
pub struct Table {
    last: [AtomicU64; MAX_ACTIONS],
    rec: [AtomicU64; MAX_ACTIONS],
    dirty: [AtomicU64; MAX_ACTIONS / 64],
}

impl Table {
    #[allow(clippy::declare_interior_mutable_const)]
    pub const NEW: Table = Table {
        last: [const { AtomicU64::new(0) }; MAX_ACTIONS],
        rec: [const { AtomicU64::new(0) }; MAX_ACTIONS],
        dirty: [const { AtomicU64::new(0) }; MAX_ACTIONS / 64],
    };

    /// Records a non-zero read of `r.id` at `now`, unless it was recorded
    /// less than [`PERIOD_MS`] ago. Lock-free; any thread.
    pub fn record(&self, r: Read, now: u64) -> bool {
        let id = usize::from(r.id);
        if id >= MAX_ACTIONS || r.value == 0.0 || r.value.is_nan() {
            return false;
        }
        let last = self.last[id].load(Ordering::Relaxed);
        if !due(last, now)
            || self.last[id]
                .compare_exchange(last, now + 1, Ordering::Relaxed, Ordering::Relaxed)
                .is_err()
        {
            return false;
        }
        let packed =
            u64::from(r.value.to_bits()) | u64::from(r.port) << 32 | u64::from(r.state) << 40;
        self.rec[id].store(packed, Ordering::Relaxed);
        self.dirty[id / 64].fetch_or(1 << (id % 64), Ordering::Release);
        true
    }

    /// The reads recorded since the last drain, to `f` (the watcher thread).
    pub fn drain(&self, mut f: impl FnMut(Read)) {
        for (w, word) in self.dirty.iter().enumerate() {
            let mut bits = word.swap(0, Ordering::Acquire);
            while bits != 0 {
                let b = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let id = w * 64 + b;
                let p = self.rec[id].load(Ordering::Relaxed);
                f(Read {
                    id: id as u16,
                    value: f32::from_bits(p as u32),
                    port: p >> 32 & 1 != 0,
                    state: (p >> 40) as u8,
                });
            }
        }
    }
}

static TABLE: Table = Table::NEW;

/// The step's clock and the player's state, for the records.
static NOW_MS: AtomicU64 = AtomicU64::new(0);
static STATE: AtomicU8 = AtomicU8::new(0);
/// The action array (start, stride, count) and each index's id + 1 (0: none).
static ARRAY: AtomicUsize = AtomicUsize::new(0);
static STRIDE: AtomicUsize = AtomicUsize::new(0);
static COUNT: AtomicUsize = AtomicUsize::new(0);
static ID_OF: [AtomicU16; MAX_ACTIONS] = [const { AtomicU16::new(0) }; MAX_ACTIONS];
static IDS_AT: AtomicU64 = AtomicU64::new(0);

/// The id of the action whose state is at `state`, by its index in the array.
fn id_of(state: usize, state_off: usize) -> Option<u16> {
    let (array, stride, count) = (
        ARRAY.load(Ordering::Relaxed),
        STRIDE.load(Ordering::Relaxed),
        COUNT.load(Ordering::Relaxed),
    );
    let off = state.checked_sub(state_off)?.checked_sub(array)?;
    if array == 0 || stride == 0 || off % stride != 0 {
        return None;
    }
    let index = off / stride;
    if index >= count.min(MAX_ACTIONS) {
        return None;
    }
    ID_OF[index].load(Ordering::Relaxed).checked_sub(1)
}

/// A hooked row read of row 0 (`count` rows at `rows`): the value the reader
/// gets is the larger (by size) of the title's and `ours`, as `super::inject`
/// merges them.
///
/// # Safety
/// `rows` is the row vector the title's read is about to look at, with
/// `count` rows (the read itself is bounded by `count`).
pub unsafe fn row(state: usize, state_off: usize, count: u32, rows: usize, ours: Option<f32>) {
    let title = if count > 0 && rows != 0 {
        // SAFETY: row 0's value, inside the title's own row vector (count > 0).
        unsafe { ((rows + 4) as *const f32).read_unaligned() }
    } else {
        0.0
    };
    let ours = ours.unwrap_or(0.0);
    let port = ours != 0.0 && ours.abs() >= title.abs();
    let value = if port { ours } else { title };
    if value == 0.0 {
        return;
    }
    let Some(id) = id_of(state, state_off) else {
        return;
    };
    TABLE.record(
        Read {
            id,
            value,
            port,
            state: STATE.load(Ordering::Relaxed),
        },
        NOW_MS.load(Ordering::Relaxed),
    );
}

/// The per-frame step's part (the title's input thread): the clock, the
/// player's state, and the index table when it is due or the array moved.
/// `array` is the action array (start, stride, count); `state_of(id)` the
/// state of action `id`, if the scheme binds it.
pub fn frame(
    now: u64,
    state: u8,
    array: (usize, usize, usize),
    mut state_of: impl FnMut(usize) -> Option<usize>,
    state_off: usize,
) {
    NOW_MS.store(now, Ordering::Relaxed);
    STATE.store(state, Ordering::Relaxed);
    let (start, stride, count) = array;
    let moved = ARRAY.load(Ordering::Relaxed) != start
        || STRIDE.load(Ordering::Relaxed) != stride
        || COUNT.load(Ordering::Relaxed) != count;
    let at = IDS_AT.load(Ordering::Relaxed);
    if !moved && at != 0 && now < at.saturating_add(IDS_MS) {
        return;
    }
    IDS_AT.store(now.max(1), Ordering::Relaxed);
    // No index is attributed while the table is refilled.
    COUNT.store(0, Ordering::Relaxed);
    for slot in &ID_OF {
        slot.store(0, Ordering::Relaxed);
    }
    if start == 0 || stride == 0 {
        return;
    }
    for id in 0..MAX_ACTIONS {
        let Some(s) = state_of(id) else { continue };
        let off = s.wrapping_sub(state_off).wrapping_sub(start);
        if s >= state_off + start && off % stride == 0 && off / stride < count.min(MAX_ACTIONS) {
            ID_OF[off / stride].store(id as u16 + 1, Ordering::Relaxed);
        }
    }
    ARRAY.store(start, Ordering::Relaxed);
    STRIDE.store(stride, Ordering::Relaxed);
    COUNT.store(count, Ordering::Relaxed);
}

/// The reads recorded since the last drain (the watcher thread).
pub fn drain(f: impl FnMut(Read)) {
    TABLE.drain(f);
}

// --- Threads ------------------------------------------------------------------

/// Hooks whose thread is logged once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Site {
    /// The per-frame step (the title's input thread).
    Step = 0,
    /// `crate::mousehook`'s look hook.
    Look = 1,
    /// `crate::vehicle`'s auto-centre hook.
    AutoCentre = 2,
}

static THREADS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

/// Remembers the calling thread for `site`, once, while the trace is on.
#[inline]
pub fn thread_seen(site: Site) {
    if on() && THREADS[site as usize].load(Ordering::Relaxed) == 0 {
        // SAFETY: no arguments; returns the calling thread's id.
        let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        let _ =
            THREADS[site as usize].compare_exchange(0, id, Ordering::Relaxed, Ordering::Relaxed);
    }
}

/// The thread ids seen so far (0: not yet), by [`Site`].
pub fn threads() -> [u32; 3] {
    [0, 1, 2].map(|i| THREADS[i].load(Ordering::Relaxed))
}

// --- The equip check's slots ----------------------------------------------------

/// Per changed inventory scan: for each item (its weapon hash and key),
/// whether its guid is in one of the slots the title's equip check compares
/// against, published for the watcher. `seq` counts the scans published.
pub struct Carried {
    seq: AtomicU64,
    n: AtomicUsize,
    items: [AtomicU64; super::weapons::MAX_ITEMS],
}

static CARRIED: Carried = Carried {
    seq: AtomicU64::new(0),
    n: AtomicUsize::new(0),
    items: [const { AtomicU64::new(0) }; super::weapons::MAX_ITEMS],
};

static CHECK_OK: AtomicBool = AtomicBool::new(false);

/// Whether the equip check's group matched this build (set at start-up).
pub fn set_equip_check(ok: bool) {
    CHECK_OK.store(ok, Ordering::Relaxed);
}

pub fn equip_check_ok() -> bool {
    CHECK_OK.load(Ordering::Relaxed)
}

/// Publishes one scan's answers: (weapon, key, found) per item.
pub fn carried(items: impl Iterator<Item = (u32, u8, bool)>) {
    let mut n = 0;
    for (slot, (weapon, key, found)) in CARRIED.items.iter().zip(items) {
        slot.store(
            u64::from(weapon) | u64::from(key) << 32 | u64::from(found) << 40,
            Ordering::Relaxed,
        );
        n += 1;
    }
    CARRIED.n.store(n, Ordering::Relaxed);
    CARRIED.seq.fetch_add(1, Ordering::Release);
}

/// The newest scan's answers, if newer than `seen` (the watcher thread).
pub fn take_carried(seen: &mut u64, out: &mut Vec<(u32, u8, bool)>) -> bool {
    let seq = CARRIED.seq.load(Ordering::Acquire);
    if seq == *seen {
        return false;
    }
    *seen = seq;
    out.clear();
    let n = CARRIED.n.load(Ordering::Relaxed).min(CARRIED.items.len());
    out.extend(CARRIED.items[..n].iter().map(|s| {
        let v = s.load(Ordering::Relaxed);
        (v as u32, (v >> 32) as u8, v >> 40 & 1 != 0)
    }));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(id: u16, value: f32) -> Read {
        Read {
            id,
            value,
            port: false,
            state: 1,
        }
    }

    fn drained(t: &Table) -> Vec<Read> {
        let mut v = Vec::new();
        t.drain(|r| v.push(r));
        v
    }

    #[test]
    fn an_action_is_recorded_at_most_once_a_second() {
        let t = Box::new(Table::NEW);
        assert!(t.record(read(7, 1.0), 10_000));
        // Within the second: not again, whatever the value.
        assert!(!t.record(read(7, -1.0), 10_000));
        assert!(!t.record(read(7, 0.5), 10_999));
        // Another action is its own.
        assert!(t.record(
            Read {
                port: true,
                ..read(300, 0.25)
            },
            10_500
        ));
        assert_eq!(
            drained(&t),
            [
                read(7, 1.0),
                Read {
                    port: true,
                    ..read(300, 0.25)
                }
            ]
        );
        assert!(drained(&t).is_empty(), "drained once");
        // A second on: recorded again.
        assert!(t.record(read(7, 0.5), 11_000));
        assert_eq!(drained(&t), [read(7, 0.5)]);
    }

    #[test]
    fn zero_and_out_of_range_reads_are_not_recorded() {
        let t = Box::new(Table::NEW);
        assert!(!t.record(read(3, 0.0), 0));
        assert!(!t.record(read(3, f32::NAN), 0));
        assert!(!t.record(read(MAX_ACTIONS as u16, 1.0), 0));
        // The first read at time 0 counts (0 means "never" only in the table).
        assert!(t.record(read(3, 1.0), 0));
        assert!(!t.record(read(3, 1.0), PERIOD_MS - 1));
        assert!(t.record(read(3, 1.0), PERIOD_MS));
    }

    #[test]
    fn due_waits_a_period_from_the_last_record() {
        assert!(due(0, 0));
        assert!(!due(1, 999) && due(1, 1000));
        assert!(!due(5_001, 5_999) && due(5_001, 6_000));
    }
}
