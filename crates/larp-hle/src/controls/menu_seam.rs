//! Ported from truekeys (crates/controls/src/menu.rs, the hover's shared
//! state; MIT, Copyright (c) 2026 the truekeys contributors,
//! github.com/FiveNine/truekeys @ af58f67). The licence is in `super::super`.
//!
//! What the input thread's step and the title's UI thread share for the
//! menu mouse ([`Seam`], atomics only), and the UI systems the message
//! handler saw ([`note_system`]).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use super::SYSTEMS;

pub(super) fn key(x: f32, y: f32) -> u64 {
    (u64::from(x.to_bits()) << 32) | u64::from(y.to_bits())
}

/// A plausible user-space pointer (4-byte aligned).
pub fn ptr(v: usize) -> bool {
    (0x1_0000..1 << 47).contains(&v) && v.is_multiple_of(4)
}

/// What the input thread's step and the UI thread's walk share: atomics only.
pub struct Seam {
    /// A menu is up (not the map) and the menu mouse is on: the step says so each frame.
    pub(super) on: AtomicBool,
    /// The pointer, 0..1 each way (f32 bits).
    pub(super) px: AtomicU32,
    pub(super) py: AtomicU32,
    /// When the menu mouse came on (ms).
    pub(super) open_since: AtomicU64,
    /// Out to the step: the pointer is over something focusable / the walk works this menu.
    pub(super) on_item: AtomicBool,
    pub(super) active: AtomicBool,
    /// A wheel notch (or an edge card scrolling in) holds the hover still near here.
    pub(super) locked: AtomicBool,
    pub(super) lock_x: AtomicU32,
    pub(super) lock_y: AtomicU32,
    /// The last walk saw a screen stack (the Windows cursor shows only then).
    pub(super) screens: AtomicBool,
    /// Per UI system: where the pointer was when it last walked.
    pub(super) last_ptr: [AtomicU64; SYSTEMS],
}

impl Default for Seam {
    fn default() -> Self {
        Seam::new()
    }
}

impl Seam {
    pub const fn new() -> Seam {
        Seam {
            on: AtomicBool::new(false),
            px: AtomicU32::new(0x3F00_0000),
            py: AtomicU32::new(0x3F00_0000),
            open_since: AtomicU64::new(0),
            on_item: AtomicBool::new(false),
            active: AtomicBool::new(false),
            locked: AtomicBool::new(false),
            lock_x: AtomicU32::new(0),
            lock_y: AtomicU32::new(0),
            screens: AtomicBool::new(false),
            last_ptr: [const { AtomicU64::new(u64::MAX) }; SYSTEMS],
        }
    }

    /// The step's frame (input thread): whether a menu is up, and where the pointer is.
    pub fn set_pointer(&self, on: bool, x: f32, y: f32, now: u64) {
        let fix = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.5
            }
        };
        let (x, y) = (fix(x), fix(y));
        self.px.store(x.to_bits(), Ordering::Relaxed);
        self.py.store(y.to_bits(), Ordering::Relaxed);
        if on && !self.on.load(Ordering::Relaxed) {
            self.open_since.store(now.max(1), Ordering::Relaxed);
            // The focus moves only once the pointer moves (not to wherever it
            // rests as the menu opens); until a walk finds it over empty
            // space, a click picks the selected item.
            for p in &self.last_ptr {
                p.store(key(x, y), Ordering::Relaxed);
            }
            self.on_item.store(true, Ordering::Relaxed);
        }
        self.on.store(on, Ordering::Release);
        if !on {
            self.on_item.store(false, Ordering::Relaxed);
            self.active.store(false, Ordering::Relaxed);
            self.locked.store(false, Ordering::Relaxed);
            self.screens.store(false, Ordering::Relaxed);
        }
    }

    pub fn on(&self) -> bool {
        self.on.load(Ordering::Acquire)
    }

    pub fn pointer(&self) -> (f32, f32) {
        (
            f32::from_bits(self.px.load(Ordering::Relaxed)),
            f32::from_bits(self.py.load(Ordering::Relaxed)),
        )
    }

    /// A click in the menu should go through: the walk isn't working this
    /// menu, or the pointer is over something it can focus.
    pub fn click_allowed(&self) -> bool {
        !self.active.load(Ordering::Relaxed) || self.on_item.load(Ordering::Relaxed)
    }

    /// A wheel notch moved the selection: the hover keeps off until the
    /// pointer moves away from here, and a click takes the selection wherever
    /// the pointer is.
    pub fn wheel_moved(&self) {
        self.on_item.store(true, Ordering::Relaxed);
        self.lock_here(self.pointer());
    }

    pub(super) fn lock_here(&self, (x, y): (f32, f32)) {
        self.lock_x.store(x.to_bits(), Ordering::Relaxed);
        self.lock_y.store(y.to_bits(), Ordering::Relaxed);
        self.locked.store(true, Ordering::Release);
    }

    /// Whether the last walk saw a menu's screens.
    pub fn screens(&self) -> bool {
        self.screens.load(Ordering::Relaxed)
    }

    /// Tests: what the walk saw last (it works the menu, the pointer is over an item, screens).
    #[cfg(test)]
    pub fn walked(&self, active: bool, on_item: bool, screens: bool) {
        self.active.store(active, Ordering::Relaxed);
        self.on_item.store(on_item, Ordering::Relaxed);
        self.screens.store(screens, Ordering::Relaxed);
    }
}

/// The UI system the title's message handler saw (`this`), noted once; a
/// full list drops its first. `class_of` reads an object's class (None:
/// unreadable); only objects of the UI class `ui_class` are noted.
pub fn note_system(
    systems: &[AtomicUsize; SYSTEMS],
    this: usize,
    ui_class: usize,
    class_of: impl FnOnce(usize) -> Option<usize>,
) {
    if !ptr(this) || systems.iter().any(|s| s.load(Ordering::Relaxed) == this) {
        return;
    }
    if class_of(this) != Some(ui_class) {
        return;
    }
    match systems.iter().find(|s| s.load(Ordering::Relaxed) == 0) {
        Some(free) => {
            let _ = free.compare_exchange(0, this, Ordering::AcqRel, Ordering::Relaxed);
        }
        // Full: the first goes (gone ones are dropped by the walk).
        None => systems[0].store(this, Ordering::Relaxed),
    }
}
