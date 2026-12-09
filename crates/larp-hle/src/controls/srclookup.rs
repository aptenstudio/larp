//! Ported from truekeys (crates/controls/src/srclookup.rs, MIT, Copyright (c)
//! 2026 the truekeys contributors, github.com/FiveNine/truekeys @ af58f67). The
//! licence is in `super`. larp's changes: a `callhook` routine on the two
//! mapping-walk calls only (truekeys redirects all 12 calls of the source
//! lookup and passes 10 straight through; the table still checks all 12),
//! the caller's registers come from the hook's saved set (truekeys' naked
//! stub kept r12 in a global, shared by every thread), and the return
//! address is checked from those registers too.
//!
//! The input mapper keeps per-source state in tables it looks up by source
//! id; its walk over a context's mappings looks up each mapping's sources
//! with the mapping's slot in r12 and the source's address as the third
//! argument (r8). A lookup of a watched pad source (`PadSources::watched`)
//! from that walk records the mapping, with the action whose mappings the
//! walk is going through (its `this`, kept in rsi for the whole walk); the
//! binding pass (`bind`) rebinds the ones it knows, once it has found the
//! mapping still among that action's (the title frees every mapping of an
//! action when it rebuilds them). A rebound mapping holds no watched
//! source, so from then on the walk passes it by.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use larp_loader::callhook::FullRegs;

use super::bind::{HIDDEN_MAX, ptr_ok};

struct Hook {
    base: usize,
    walk: [u32; 2],
    watched: [u32; 7],
}

static HOOK: OnceLock<Hook> = OnceLock::new();
/// Mappings caught since the last take (distinct, 0 = free), and the action
/// each was caught in.
static CAUGHT: [AtomicUsize; HIDDEN_MAX] = [const { AtomicUsize::new(0) }; HIDDEN_MAX];
static OWNER: [AtomicUsize; HIDDEN_MAX] = [const { AtomicUsize::new(0) }; HIDDEN_MAX];

/// Sets what the routine needs, once, before the hooks go in.
pub fn set_hook(base: usize, walk: [u32; 2], watched: [u32; 7]) {
    let _ = HOOK.set(Hook {
        base,
        walk,
        watched,
    });
}

/// Whether the call that returns to `ret` is one of the walk's (`walk`: their RVAs).
pub fn from_walk(ret: usize, base: usize, walk: &[u32; 2]) -> bool {
    let site = ret.wrapping_sub(base).wrapping_sub(5);
    walk.iter().any(|&w| site == w as usize)
}

/// A caught mapping: (mapping, the action it was caught in).
pub type Caught = (usize, usize);

fn record((mapping, action): Caught) {
    for (slot, owner) in CAUGHT.iter().zip(&OWNER) {
        match slot.compare_exchange(0, mapping, Ordering::AcqRel, Ordering::Relaxed) {
            Ok(_) => {
                owner.store(action, Ordering::Release);
                return;
            }
            Err(cur) if cur == mapping => {
                owner.store(action, Ordering::Release);
                return;
            }
            Err(_) => {}
        }
    }
}

/// The mappings caught so far, into `out` (cleared, so a mapping the title
/// puts a watched source back on is caught again); how many. (The walk and
/// the pass both run under the title's input device lock, so a mapping and
/// its action are never taken half-written; were they, the pass would find
/// the mapping not among that action's and leave it.)
pub fn take(out: &mut [Caught; HIDDEN_MAX]) -> usize {
    let mut n = 0;
    for (slot, owner) in CAUGHT.iter().zip(&OWNER) {
        let v = slot.swap(0, Ordering::AcqRel);
        if v != 0 {
            out[n] = (v, owner.load(Ordering::Acquire));
            n += 1;
        }
    }
    n
}

/// What the routine reads of the caller: the source's address (r8), the
/// mapping slot (r12), the action (rsi) and the return address.
fn seen(r: &FullRegs, h: &Hook) -> Option<Caught> {
    if !from_walk(r.regs.ret as usize, h.base, &h.walk) {
        return None;
    }
    let key = r.regs.r8 as usize;
    if key < 0x10000 || key & 3 != 0 {
        return None;
    }
    // SAFETY: the walk's own argument, the address of the source id it looks up.
    let source = unsafe { (key as *const u32).read() };
    if !h.watched.contains(&source) {
        return None;
    }
    let slot = r.r12 as usize;
    if !ptr_ok(slot) {
        return None;
    }
    // SAFETY: at the walk's calls r12 holds the current mapping's slot (checked by the table).
    let mapping = unsafe { (slot as *const usize).read() };
    let action = r.rsi as usize;
    (ptr_ok(mapping) && ptr_ok(action)).then_some((mapping, action))
}

/// # Safety
/// Called by the walk calls' thunks, with the caller's registers.
pub unsafe extern "C" fn lookup_before(regs: *mut FullRegs) {
    let Some(h) = HOOK.get() else { return };
    // SAFETY: the thunk's saved registers.
    if let Some(m) = seen(unsafe { &*regs }, h) {
        record(m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_loader::callhook::Regs;

    const BASE: usize = 0x7FF6_0000_0000;
    const WALK: [u32; 2] = [0x001D_688A, 0x001D_694B];

    #[test]
    fn only_a_return_to_just_after_a_walk_call_counts() {
        assert!(from_walk(BASE + 0x001D_688A + 5, BASE, &WALK));
        assert!(from_walk(BASE + 0x001D_694B + 5, BASE, &WALK));
        // The other lookup calls, the call itself, a byte off, another module.
        assert!(!from_walk(BASE + 0x00EE_B022 + 5, BASE, &WALK));
        assert!(!from_walk(BASE + 0x001D_688A, BASE, &WALK));
        assert!(!from_walk(BASE + 0x001D_688A + 6, BASE, &WALK));
        assert!(!from_walk(0x1000, BASE, &WALK));
        assert!(!from_walk(
            BASE + (1usize << 32) + 0x001D_688A + 5,
            BASE,
            &WALK
        ));
    }

    #[test]
    fn a_watched_source_from_the_walk_records_the_mapping_once() {
        let h = Hook {
            base: BASE,
            walk: WALK,
            watched: [0x3008, 0x300A, 0x300D, 0x3003, 0x3000, 0x3002, 0x3001],
        };
        let mapping = Box::new([0u64; 12]);
        let slot = Box::new(&*mapping as *const _ as usize);
        let mut source = Box::new(0x3008u32);
        const ACTION: usize = 0x2000_0160;
        let regs = |ret: usize, source: &u32, slot: usize| FullRegs {
            xmm: [[0; 4]; 6],
            r12: slot as u64,
            rdi: 0,
            rsi: ACTION as u64,
            regs: Regs {
                r11: 0,
                r10: 0,
                r9: 0,
                r8: source as *const u32 as u64,
                rdx: 0,
                rcx: 0,
                rax: 0,
                flags: 0,
                ret: ret as u64,
            },
        };
        let slot_at = &*slot as *const usize as usize;
        let walk_ret = BASE + WALK[0] as usize + 5;
        assert_eq!(seen(&regs(walk_ret, &source, slot_at), &h), Some((*slot, ACTION)));
        // Another call site, an unwatched source, a bad slot: nothing.
        assert_eq!(seen(&regs(walk_ret + 1, &source, slot_at), &h), None);
        assert_eq!(seen(&regs(walk_ret, &source, 0x18), &h), None);
        *source = 0x3004;
        assert_eq!(seen(&regs(walk_ret, &source, slot_at), &h), None);

        let mut out = [(0usize, 0usize); HIDDEN_MAX];
        let _ = take(&mut out);
        record((*slot, ACTION));
        record((*slot, ACTION + 0x160));
        record((*slot + 0x60, ACTION));
        assert_eq!(take(&mut out), 2);
        // Caught again in another action's walk: that action is the one kept.
        assert_eq!(out[..2], [(*slot, ACTION + 0x160), (*slot + 0x60, ACTION)]);
        assert_eq!(take(&mut out), 0);
    }
}
