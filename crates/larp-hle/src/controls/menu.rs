//! Ported from truekeys (crates/controls/src/menu.rs: the hooks, MIT,
//! Copyright (c) 2026 the truekeys contributors, github.com/FiveNine/truekeys
//! @ af58f67). The licence is in `super`.
//!
//! The mouse in the title's menus (stage D), an optional group on top of
//! the native controls: when any of its sites, prologues or the handler
//! slot's stock value differs, or a hook of it will not go in, it stays out
//! (undone if it went in halfway), one warning says so, and the rest of
//! native mode stays on.
//!
//! Where it runs:
//! - The UI system's message handler slot points at a `callhook` thunk that
//!   notes each UI system it sees ([`message_before`]) and jumps on to the
//!   stock handler with every argument as it was.
//! - The two calls of the menus' per-frame input job are redirected through
//!   [`frame_before`]: the hover walk ([`super::menu_walk`]) runs there, on
//!   the title's UI thread, before the job.
//!
//! larp's changes: `callhook` thunks (truekeys pointed the slot at a
//! four-argument function of its own), checked reads (`super::weapons::LiveMem`),
//! the group undone on a failure, a `try_lock` in place of a busy flag.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use larp_game::controls::Controls;
use larp_game::controls::menu::Menu;
use larp_loader::callhook::{self, BeforeFull, Branch, FullRegs};

use super::menu_walk::{Classes, SYSTEMS, Seam, Ui, Walker, note_system};
use super::weapons::{LiveMem, Mem};

/// The step's and the walk's shared state.
pub static SEAM: Seam = Seam::new();
static INSTALLED: AtomicBool = AtomicBool::new(false);
/// The UI systems the message handler saw.
static UI_SYSTEMS: [AtomicUsize; SYSTEMS] = [const { AtomicUsize::new(0) }; SYSTEMS];
/// The walk's own state: one UI frame at a time (a busy one is skipped).
static WALKER: Mutex<Walker> = Mutex::new(Walker::new());
static LIVE: OnceLock<Live> = OnceLock::new();

/// The title as the hooks see it.
struct Live {
    base: usize,
    menu: &'static Menu,
    classes: Classes,
}

/// The step's way to the menu mouse: None when its hooks are not in.
pub fn seam() -> Option<&'static Seam> {
    INSTALLED.load(Ordering::Acquire).then_some(&SEAM)
}

/// Notes the UI system the title's message handler is called on.
unsafe extern "C" fn message_before(regs: *mut FullRegs) {
    // SAFETY: the thunk's saved registers; rcx is the handler's `this`.
    let this = unsafe { (*regs).regs.rcx } as usize;
    let Some(live) = LIVE.get() else { return };
    // Any thread: atomics only; the class is read through the checked reader.
    note_system(&UI_SYSTEMS, this, live.classes.ui, |at| {
        let mut b = [0u8; 8];
        LiveMem
            .read(at, &mut b)
            .then(|| u64::from_le_bytes(b) as usize)
    });
}

/// The menus' input job is about to run: the hover walk first (UI thread).
unsafe extern "C" fn frame_before(_regs: *mut FullRegs) {
    if !SEAM.on() {
        return;
    }
    let Some(live) = LIVE.get() else { return };
    let Ok(mut walker) = WALKER.try_lock() else {
        return;
    };
    let now = super::START.elapsed().as_millis() as u64;
    let mut ui = LiveUi { live };
    // Nothing in the walk panics by design; if it ever did, the title's
    // frame goes on without it.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        walker.frame(
            &SEAM,
            &UI_SYSTEMS,
            &mut ui,
            &live.menu.layout,
            &live.classes,
            now,
        )
    }));
}

/// The title's helpers, called by the walk on the UI thread. What makes
/// each call safe: the build's table was verified (each helper's prologue,
/// the two calls of the frame job) before anything was hooked; the calls
/// are made on the UI thread, inside the frame job's caller, where the
/// title itself runs this job over the same trees (no other thread of ours
/// touches them); and every object handed to a helper passed the walk's
/// checks first (read through the checked reader; a focus node's class is
/// exactly its kind's, a widget's lies inside the image; and the extra
/// checks each helper needs, named on each call).
struct LiveUi<'a> {
    live: &'a Live,
}

impl LiveUi<'_> {
    fn at<T>(&self, rva: u32) -> T {
        // SAFETY: an address in the verified image, as a function pointer of
        // the type the caller names (its signature from the title's own calls).
        unsafe { std::mem::transmute_copy(&(self.live.base + rva as usize)) }
    }
}

#[repr(C, align(16))]
struct Rect([f32; 4]);

/// A focus target as the title's setters take it.
#[repr(C)]
struct Target {
    widget: usize,
    slot: i32,
    sub: i32,
    id0: i32,
    id1: i32,
}

impl Ui for LiveUi<'_> {
    fn read(&self, at: usize, out: &mut [u8]) -> bool {
        LiveMem.read(at, out)
    }

    fn bounds(&mut self, widget: usize) -> [f32; 4] {
        let f: unsafe extern "system" fn(usize, *mut Rect) = self.at(self.live.menu.bounds.at);
        let mut r = Rect([f32::NAN; 4]);
        // SAFETY: the widget and every parent up its parent chain are objects
        // of the image (`bounds_safe`: the function calls each parent's
        // class); the rect is ours, aligned as the function writes it.
        unsafe { f(widget, &mut r) };
        r.0
    }

    fn is_focusable(&mut self, widget: usize, mgr: bool) -> bool {
        let m = self.live.menu;
        let f: unsafe extern "system" fn(usize) -> u8 = self.at(if mgr {
            m.focusable_mgr.at
        } else {
            m.focusable_ctrl.at
        });
        // SAFETY: the widget of a focus node whose class is exactly its
        // kind's (`node_obj`), as the title's own callers pass it; the widget
        // is an object of the image and its component list holds only
        // objects of the image or nulls (`focusable_safe`: the function calls
        // each entry's class).
        unsafe { f(widget) != 0 }
    }

    fn dyn_list(&mut self, widget: usize) -> bool {
        let f: unsafe extern "system" fn(usize) -> usize = self.at(self.live.menu.dyn_list.at);
        // SAFETY: a visible widget of the image (`visible`).
        unsafe { f(widget) != 0 }
    }

    fn item_id(&mut self, list_widget: usize, index: i32) -> i32 {
        let f: unsafe extern "system" fn(usize, i32) -> i32 =
            self.at(self.live.menu.list_item_id.at);
        // SAFETY: a visible list widget the title fills (`dyn_list`), and an
        // index below its child count.
        unsafe { f(list_widget, index) }
    }

    fn set_target(&mut self, root: usize, widget: usize, mgr: bool) {
        let m = self.live.menu;
        let n = if mgr { &m.layout.mgr } else { &m.layout.ctrl };
        let f: unsafe extern "system" fn(usize, *const Target, u32) = self.at(if mgr {
            m.mgr_set_target.at
        } else {
            m.ctrl_set_target.at
        });
        let t = Target {
            widget,
            slot: -1,
            sub: -1,
            id0: -1,
            id1: -1,
        };
        // SAFETY: `root` is a screen's focus object from the UI system's own
        // stack (active, its class exactly its kind's node class) and
        // `widget` a visible focusable widget of its tree, all read this
        // frame; the mode is the one the title passes.
        unsafe { f(root, &t, n.mode) };
    }

    fn request_item(&mut self, list: usize, mgr: bool, id: i32) {
        let m = self.live.menu;
        let n = if mgr { &m.layout.mgr } else { &m.layout.ctrl };
        let f: unsafe extern "system" fn(usize, u32, u8) = self.at(if mgr {
            m.mgr_process_focus.at
        } else {
            m.ctrl_process_focus.at
        });
        // SAFETY: `list` is a focusable list node read this frame, and read
        // again just before this call (`menu_walk::item_still_there`): its
        // class exactly its kind's node class, its request slot readable, the
        // row still inside its list. The request is the item id the title's
        // own list gave, then -1, written where its process-focus call reads
        // it, as the title's D-pad handling does.
        unsafe {
            ((list + n.request) as *mut u32).write_unaligned(id as u32);
            ((list + n.request + 4) as *mut u32).write_unaligned(u32::MAX);
            f(list, n.mode, 1);
        }
    }
}

/// How the group's hooks are written (the title, or a test image).
pub(super) trait Patcher {
    /// The bytes at `at` now.
    fn bytes(&self, at: usize, out: &mut [u8]);
    /// Redirects the call at `at` (to `target`) through `before`.
    fn branch(&mut self, at: usize, target: usize, before: BeforeFull) -> Result<(), String>;
    /// A thunk that runs `before`, then jumps to `resume`.
    fn thunk(&mut self, near: usize, before: BeforeFull, resume: usize) -> Result<usize, String>;
    /// Writes `new` at `at` if `expected` is there.
    fn write(&mut self, at: usize, expected: &[u8], new: &[u8]) -> Result<(), String>;
}

/// Why the group stayed out.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Refused {
    /// The image is not what the table says: nothing was written.
    Mismatch(Vec<String>),
    /// A hook would not go in: the ones that did were taken out again.
    Hook(String),
}

/// The group's hooks, in order: the two frame calls, then the handler slot
/// (its stock value checked by the write). `bad` is the table check's
/// result: any line, and nothing is written.
pub(super) fn put_in(
    p: &mut impl Patcher,
    bad: Vec<String>,
    base: usize,
    m: &Menu,
    frame: BeforeFull,
    message: BeforeFull,
) -> Result<(), Refused> {
    if !bad.is_empty() {
        return Err(Refused::Mismatch(bad));
    }
    // The frame calls done so far: (address, its bytes before).
    let mut done: [(usize, [u8; 5]); 2] = [(0, [0; 5]); 2];
    let mut n = 0;
    for site in &m.frame_calls {
        let at = base + site.at as usize;
        let mut original = [0u8; 5];
        p.bytes(at, &mut original);
        if let Err(e) = p.branch(at, base + site.target as usize, frame) {
            undo(p, &done[..n]);
            return Err(Refused::Hook(format!(
                "the UI frame call at {:#x} would not take its hook ({e})",
                site.at
            )));
        }
        done[n] = (at, original);
        n += 1;
    }
    let slot = base + m.message_slot as usize;
    let stock = m.stock_handler(base).to_le_bytes();
    let thunk = match p.thunk(slot, message, base + m.message.at as usize) {
        Ok(t) => t,
        Err(e) => {
            undo(p, &done[..n]);
            return Err(Refused::Hook(format!(
                "no room for the UI message thunk ({e})"
            )));
        }
    };
    if let Err(e) = p.write(slot, &stock, &(thunk as u64).to_le_bytes()) {
        undo(p, &done[..n]);
        return Err(Refused::Hook(format!(
            "the UI message handler slot at {:#x} would not take the thunk ({e})",
            m.message_slot
        )));
    }
    Ok(())
}

/// Puts the frame calls hooked so far back as they were, newest first.
fn undo(p: &mut impl Patcher, done: &[(usize, [u8; 5])]) {
    for &(at, original) in done.iter().rev() {
        let mut now = [0u8; 5];
        p.bytes(at, &mut now);
        if let Err(e) = p.write(at, &now, &original) {
            tracing::error!("native controls: menu: could not put {at:#x} back: {e}");
        }
    }
}

/// The title's own code.
struct LivePatcher;

impl Patcher for LivePatcher {
    fn bytes(&self, at: usize, out: &mut [u8]) {
        // SAFETY: mapped image bytes the table check just read.
        out.copy_from_slice(unsafe { std::slice::from_raw_parts(at as *const u8, out.len()) });
    }
    fn branch(&mut self, at: usize, target: usize, before: BeforeFull) -> Result<(), String> {
        // SAFETY: install's promise (no title thread runs yet).
        unsafe { callhook::redirect_branch(Branch::Call, at, target, before) }
            .map_err(|e| format!("{e:#}"))
    }
    fn thunk(&mut self, near: usize, before: BeforeFull, resume: usize) -> Result<usize, String> {
        callhook::full_thunk_to(near, before, resume).map_err(|e| format!("{e:#}"))
    }
    fn write(&mut self, at: usize, expected: &[u8], new: &[u8]) -> Result<(), String> {
        // SAFETY: as `branch`; `patch_bytes` checks `expected` first.
        unsafe { callhook::patch_bytes(at, expected, new) }.map_err(|e| format!("{e:#}"))
    }
}

/// Puts the menu group in, after the core. Returns whether it is in; the
/// core stays on either way.
///
/// # Safety
/// `base..base + size` is the mapped title image, and no title thread runs yet.
pub(super) unsafe fn install(table: &'static Controls, base: usize, size: usize) -> bool {
    let m = &table.menu;
    let bad = {
        // SAFETY: the caller's mapped image; dropped before anything is written.
        let image = unsafe { std::slice::from_raw_parts(base as *const u8, size) };
        m.verify(image, base)
    };
    let classes = Classes {
        image: (base, base + size),
        ui: base + m.ui_vtable as usize,
        row_highlight: base + m.row_highlight as usize,
        icon_highlight: base + m.icon_highlight as usize,
        ctrl_node: base + m.ctrl_node.vtable as usize,
        mgr_node: base + m.mgr_node.vtable as usize,
    };
    if bad.is_empty() {
        let _ = LIVE.set(Live {
            base,
            menu: m,
            classes,
        });
    }
    match put_in(&mut LivePatcher, bad, base, m, frame_before, message_before) {
        Ok(()) => {
            INSTALLED.store(true, Ordering::Release);
            tracing::info!(
                "native controls: menu mouse on: the menu item under the mouse gets the focus ([mouse] menu_hover), \
                 the UI frame job's 2 calls and the UI message handler hooked"
            );
            true
        }
        Err(Refused::Mismatch(bad)) => {
            tracing::warn!(
                mismatches = bad.len(),
                first = %bad[0],
                "native controls: menu mouse off: the title's menu code is not what this build's table says; \
                 none of it was changed, the rest of native mode is on"
            );
            for b in &bad[1..] {
                tracing::debug!("native controls: also {b}");
            }
            false
        }
        Err(Refused::Hook(e)) => {
            tracing::warn!(
                "native controls: menu mouse off: {e}; its hooks were taken out again, the rest of native mode is on"
            );
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use larp_game::controls::menu::SERIES_MASTER;

    use super::*;

    unsafe extern "C" fn nop(_: *mut FullRegs) {}
    unsafe extern "C" fn nop2(_: *mut FullRegs) {}

    const BASE: usize = 0x1_4000_0000;
    const THUNK: usize = 0x1_7000_0000;

    /// Sparse made-up image: the frame calls and the handler slot as the build has them.
    struct Fake {
        mem: HashMap<usize, u8>,
        fail_branch: Option<usize>,
        fail_thunk: bool,
        writes: usize,
    }

    impl Fake {
        fn new(m: &Menu) -> Fake {
            let mut f = Fake {
                mem: HashMap::new(),
                fail_branch: None,
                fail_thunk: false,
                writes: 0,
            };
            for s in &m.frame_calls {
                let rel = (s.target as i64 - (s.at as i64 + 5)) as i32;
                f.set(
                    BASE + s.at as usize,
                    &[&[0xE8], &rel.to_le_bytes()[..]].concat(),
                );
            }
            f.set(
                BASE + m.message_slot as usize,
                &m.stock_handler(BASE).to_le_bytes(),
            );
            f
        }
        fn set(&mut self, at: usize, b: &[u8]) {
            for (i, &v) in b.iter().enumerate() {
                self.mem.insert(at + i, v);
            }
        }
        fn get<const N: usize>(&self, at: usize) -> [u8; N] {
            let mut b = [0u8; N];
            self.bytes(at, &mut b);
            b
        }
    }

    impl Patcher for Fake {
        fn bytes(&self, at: usize, out: &mut [u8]) {
            for (i, o) in out.iter_mut().enumerate() {
                *o = self.mem.get(&(at + i)).copied().unwrap_or(0xCC);
            }
        }
        fn branch(&mut self, at: usize, _target: usize, _before: BeforeFull) -> Result<(), String> {
            if self.fail_branch == Some(at) {
                return Err("no room".into());
            }
            self.writes += 1;
            self.set(at, &[0xE8, 0x11, 0x22, 0x33, 0x44]);
            Ok(())
        }
        fn thunk(
            &mut self,
            _near: usize,
            _before: BeforeFull,
            _resume: usize,
        ) -> Result<usize, String> {
            if self.fail_thunk {
                Err("no room".into())
            } else {
                Ok(THUNK)
            }
        }
        fn write(&mut self, at: usize, expected: &[u8], new: &[u8]) -> Result<(), String> {
            let mut now = vec![0u8; expected.len()];
            self.bytes(at, &mut now);
            if now != expected {
                return Err("not the expected bytes".into());
            }
            self.writes += 1;
            self.set(at, new);
            Ok(())
        }
    }

    fn run(f: &mut Fake, bad: Vec<String>) -> Result<(), Refused> {
        put_in(f, bad, BASE, &SERIES_MASTER, nop, nop2)
    }

    #[test]
    fn the_group_goes_in_whole_and_the_slot_points_at_the_thunk() {
        let m = &SERIES_MASTER;
        let mut f = Fake::new(m);
        assert_eq!(run(&mut f, Vec::new()), Ok(()));
        assert_eq!(f.writes, 3);
        assert_eq!(
            f.get::<8>(BASE + m.message_slot as usize),
            (THUNK as u64).to_le_bytes()
        );
        for s in &m.frame_calls {
            assert_eq!(
                f.get::<5>(BASE + s.at as usize),
                [0xE8, 0x11, 0x22, 0x33, 0x44]
            );
        }
    }

    #[test]
    fn a_mismatch_writes_nothing() {
        let m = &SERIES_MASTER;
        let mut f = Fake::new(m);
        let before = f.mem.clone();
        let bad = vec!["menu: UI frame call at 0x22b32d9".to_owned()];
        assert_eq!(run(&mut f, bad.clone()), Err(Refused::Mismatch(bad)));
        assert_eq!(f.writes, 0);
        assert_eq!(f.mem, before);
    }

    #[test]
    fn a_late_failure_takes_the_hooks_out_again() {
        let m = &SERIES_MASTER;
        // The second frame call, the thunk, and the slot (not its stock value) each fail in turn.
        for case in 0..3 {
            let mut f = Fake::new(m);
            let before = f.mem.clone();
            match case {
                0 => f.fail_branch = Some(BASE + m.frame_calls[1].at as usize),
                1 => f.fail_thunk = true,
                _ => f.set(BASE + m.message_slot as usize, &0x1234u64.to_le_bytes()),
            }
            let slot_before = f.get::<8>(BASE + m.message_slot as usize);
            let Err(Refused::Hook(why)) = run(&mut f, Vec::new()) else {
                panic!("case {case} went in")
            };
            assert!(!why.is_empty());
            for s in &m.frame_calls {
                let at = BASE + s.at as usize;
                assert_eq!(
                    f.get::<5>(at),
                    {
                        let mut b = [0u8; 5];
                        for (i, o) in b.iter_mut().enumerate() {
                            *o = before[&(at + i)];
                        }
                        b
                    },
                    "case {case}: the call at {at:#x} is back"
                );
            }
            assert_eq!(
                f.get::<8>(BASE + m.message_slot as usize),
                slot_before,
                "case {case}"
            );
        }
    }

    #[test]
    fn the_hooks_say_nothing_is_in_until_installed() {
        assert!(seam().is_none() || INSTALLED.load(Ordering::Relaxed));
        // The frame hook does nothing while the menu mouse is off.
        assert!(!SEAM.on());
        let mut regs = std::mem::MaybeUninit::<FullRegs>::zeroed();
        // SAFETY: zeroed saved registers; neither hook reads memory through them while nothing is installed.
        unsafe {
            frame_before(regs.as_mut_ptr());
            message_before(regs.as_mut_ptr());
        }
        assert!(UI_SYSTEMS.iter().all(|s| s.load(Ordering::Relaxed) == 0));
    }
}
