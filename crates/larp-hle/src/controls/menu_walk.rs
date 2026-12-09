//! Ported from truekeys (crates/controls/src/menu.rs, the hover walk; MIT,
//! Copyright (c) 2026 the truekeys contributors, github.com/FiveNine/truekeys
//! @ af58f67; research and first version by Night6767). The licence is in
//! `super`.
//!
//! The menu item under the mouse gets the focus, as the pad's D-pad would
//! move it there. On the title's UI thread, before its menus' input job: a
//! UI system's screen stack, top first -> each screen's focus tree
//! (controllers and managers) -> the smallest focusable widget or list row
//! under the pointer, which gets the focus through the title's own setters.
//! It walks only when a menu has held still ([`STEADY_MS`]), has been open a
//! moment ([`MIN_OPEN_MS`]) and the pointer moved (past [`WHEEL_LOCK_MOVE`]
//! after a wheel notch).
//!
//! larp's changes: every read goes through the checked reader ([`Ui::read`])
//! and a failed one ends the frame's walk before anything in the title
//! changes (truekeys read 0 and went on), and a frame reads each 256-byte
//! block of the title's memory once ([`Blocks`]); the title's helpers are behind
//! [`Ui`] so the walk runs against a synthetic tree in tests; the walk
//! allocates nothing (fixed arrays); the picks of every UI system are made
//! first and acted on only when all of them were read; the pointer is over
//! an item when any UI system found one (truekeys: the last one walked); no
//! F7 dump of the focus trees.

use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};

use larp_game::controls::menu::{MenuLayout, NodeLayout};

/// A menu has held still this long before the pointer moves its focus (screens being built), ms.
pub const STEADY_MS: u64 = 120;
/// ... and has been open this long, ms.
pub const MIN_OPEN_MS: u64 = 150;
/// After a wheel notch the hover waits until the pointer moves this far (share of the window).
pub const WHEEL_LOCK_MOVE: f32 = 0.012;
/// UI systems remembered.
pub const SYSTEMS: usize = 16;
const MAX_STACK: usize = 64;

#[path = "menu_blocks.rs"]
mod blocks;
use blocks::{BLOCK, Blocks};
#[path = "menu_seam.rs"]
mod seam;
#[path = "menu_rows.rs"]
mod rows;
use seam::key;
pub use seam::{Seam, note_system, ptr};

/// What the walk reads and calls in the title (the UI thread's).
pub trait Ui {
    /// Fills `out` from `at`; false when any of it can't be read.
    fn read(&self, at: usize, out: &mut [u8]) -> bool;
    /// The title's bounds of `widget` (x, y, width, height).
    fn bounds(&mut self, widget: usize) -> [f32; 4];
    /// The title's own focusable test (a manager's or a controller's), of a
    /// focus node's widget: the test looks for the node among the widget's
    /// components and asks the widget whether it is shown.
    fn is_focusable(&mut self, widget: usize, mgr: bool) -> bool;
    /// Whether `widget` is a list the title fills itself.
    fn dyn_list(&mut self, widget: usize) -> bool;
    /// The title's id of the item at `index` of the list `widget` (-1: none).
    fn item_id(&mut self, list_widget: usize, index: i32) -> i32;
    /// Moves a screen's focus (`root`) to `widget`.
    fn set_target(&mut self, root: usize, widget: usize, mgr: bool);
    /// Asks the list node `list` for item `id` and lets it process that.
    fn request_item(&mut self, list: usize, mgr: bool, id: i32);
}

/// Absolute addresses the walk compares with: the image (widgets, whose
/// classes are many, may be handed to the title's widget helpers when their
/// class lies in it) and the classes it knows (focus nodes are handed to the
/// node helpers only when their class is exactly their kind's).
#[derive(Clone, Copy, Debug)]
pub struct Classes {
    pub image: (usize, usize),
    pub ui: usize,
    pub row_highlight: usize,
    pub icon_highlight: usize,
    pub ctrl_node: usize,
    pub mgr_node: usize,
}

impl Classes {
    /// The focus node class of a kind.
    pub fn node(&self, mgr: bool) -> usize {
        if mgr { self.mgr_node } else { self.ctrl_node }
    }
}

/// A read failed: the walk stops, nothing changes this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Skip;
type R<T> = Result<T, Skip>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Widget {
        root: usize,
        widget: usize,
        mgr: bool,
    },
    /// `cur`: the list's current item when it was read; `index`: the row's
    /// place among the children of the list widget `of` it was found in.
    Item {
        root: usize,
        list: usize,
        list_widget: usize,
        id: i32,
        mgr: bool,
        cur: i32,
        of: usize,
        index: i32,
    },
}

/// A list row under the pointer: the title's item id, its area, whether it
/// is partly clipped, and where it is (`index` among `of`'s children).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Row {
    id: i32,
    area: f32,
    clipped: bool,
    of: usize,
    index: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pick {
    area: f32,
    clipped: bool,
    act: Act,
}

fn consider(best: &mut Option<Pick>, area: f32, clipped: bool, act: Act) {
    if area > 0.0 && best.as_ref().is_none_or(|b| area < b.area) {
        *best = Some(Pick { area, clipped, act });
    }
}

fn contains(r: [f32; 4], px: f32, py: f32) -> Option<f32> {
    let [x, y, w, h] = r;
    const EPS: f32 = 0.001;
    (px >= x - EPS && px <= x + w + EPS && py >= y - EPS && py <= y + h + EPS).then_some(w * h)
}

/// `r` entirely inside `clip` (1 px slack; no clip: yes). A row only partly
/// in its list's view made the title scroll under a still pointer.
fn inside(r: [f32; 4], clip: Option<[f32; 4]>) -> bool {
    let Some([cx, cy, cw, ch]) = clip else {
        return true;
    };
    let [x, y, w, h] = r;
    x >= cx - 1.0 && y >= cy - 1.0 && x + w <= cx + cw + 1.0 && y + h <= cy + ch + 1.0
}

/// Hoverable inside `clip`: wholly inside, or (big cards of a carousel or
/// grid) at least 40% visible with the pointer inside the clip.
fn visible_in_clip(r: [f32; 4], clip: Option<[f32; 4]>, px: f32, py: f32) -> bool {
    if inside(r, clip) {
        return true;
    }
    let Some(c) = clip else { return true };
    if contains(c, px, py).is_none() {
        return false;
    }
    let [x, y, w, h] = r;
    if w < 300.0 || h < 300.0 {
        return false;
    }
    let ox = (x + w).min(c[0] + c[2]) - x.max(c[0]);
    let oy = (y + h).min(c[1] + c[3]) - y.max(c[1]);
    ox > 0.0 && oy > 0.0 && ox * oy >= 0.40 * (w * h)
}

/// One frame's walk over the title's trees.
struct Walk<'a, U: Ui> {
    ui: &'a mut U,
    l: &'a MenuLayout,
    c: &'a Classes,
    blocks: RefCell<Blocks>,
}

impl<U: Ui> Walk<'_, U> {
    /// A checked read: from the frame's block, or (across blocks, or a
    /// block that can't be read whole) of the bytes alone.
    fn raw<const N: usize>(&self, at: usize) -> R<[u8; N]> {
        let mut b = [0u8; N];
        let off = at % BLOCK;
        let cached = off + N <= BLOCK
            && self
                .blocks
                .borrow_mut()
                .read(&*self.ui, at - off, off, &mut b);
        if cached || self.ui.read(at, &mut b) {
            Ok(b)
        } else {
            Err(Skip)
        }
    }
    fn r64(&self, at: usize) -> R<usize> {
        Ok(u64::from_le_bytes(self.raw(at)?) as usize)
    }
    fn r32(&self, at: usize) -> R<u32> {
        Ok(u32::from_le_bytes(self.raw(at)?))
    }
    fn r16(&self, at: usize) -> R<u16> {
        Ok(u16::from_le_bytes(self.raw(at)?))
    }
    fn r8(&self, at: usize) -> R<u8> {
        Ok(self.raw::<1>(at)?[0])
    }

    fn node(&self, mgr: bool) -> &NodeLayout {
        if mgr { &self.l.mgr } else { &self.l.ctrl }
    }

    /// A widget (or another UI object) the title's widget helpers may be
    /// handed: its class lies in the image. The set of widget classes is
    /// open-ended (dozens of them share the helpers), so the image is the
    /// tightest check the table can name.
    fn obj(&self, at: usize) -> R<bool> {
        if !ptr(at) {
            return Ok(false);
        }
        let vt = self.r64(at)?;
        Ok(vt >= self.c.image.0 && vt < self.c.image.1)
    }

    /// A focus node of the kind: its class is exactly the kind's (the only
    /// objects the title's node helpers take).
    fn node_obj(&self, at: usize, mgr: bool) -> R<bool> {
        Ok(ptr(at) && self.r64(at)? == self.c.node(mgr))
    }

    fn widget_of(&self, node: usize) -> R<Option<usize>> {
        let holder = self.r64(node + self.l.node_holder)?;
        if !ptr(holder) {
            return Ok(None);
        }
        let w = self.r64(holder + self.l.holder_widget)?;
        Ok(ptr(w).then_some(w))
    }

    fn visible(&self, w: usize) -> R<bool> {
        Ok(self.obj(w)?
            && self.r32(w + self.l.widget_flags)? & self.l.hidden_bit == 0
            && self.r8(w + self.l.widget_shown)? == 1)
    }

    fn focus_active(&self, node: usize) -> R<bool> {
        if !ptr(node) {
            return Ok(false);
        }
        let p = self.r64(node + self.l.node_active)?;
        Ok(ptr(p) && self.r8(p + self.l.active_flag)? != 0)
    }

    fn top_root(&self, mut w: usize) -> R<usize> {
        for _ in 0..16 {
            let parent = self.r64(w + self.l.widget_parent)?;
            if !ptr(parent) || parent == w {
                break;
            }
            w = parent;
        }
        Ok(w)
    }

    /// Whether the title's bounds function may be called on `w`: it calls
    /// each parent's class up the parent chain, so every parent must be an
    /// object of the image.
    fn bounds_safe(&self, w: usize) -> R<bool> {
        if !self.obj(w)? {
            return Ok(false);
        }
        let mut p = self.r64(w + self.l.widget_parent)?;
        for _ in 0..32 {
            if p == 0 {
                return Ok(true);
            }
            if !self.obj(p)? {
                return Ok(false);
            }
            let next = self.r64(p + self.l.widget_parent)?;
            if next == p {
                return Ok(true);
            }
            p = next;
        }
        Ok(false)
    }

    fn bounds(&mut self, w: usize) -> R<Option<[f32; 4]>> {
        if !self.bounds_safe(w)? {
            return Ok(None);
        }
        let r = self.ui.bounds(w);
        Ok((r.iter().all(|v| v.is_finite()) && r[2] > 1e-4 && r[3] > 1e-4).then_some(r))
    }

    fn item(&self, root: usize, list: usize, list_widget: usize, row: Row, mgr: bool) -> R<Act> {
        let cur = self.r32(list + self.node(mgr).current)? as i32;
        Ok(Act::Item {
            root,
            list,
            list_widget,
            id: row.id,
            mgr,
            cur,
            of: row.of,
            index: row.index,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn tree(
        &mut self,
        root: usize,
        node: usize,
        mgr: bool,
        px: f32,
        py: f32,
        depth: usize,
        best: &mut Option<Pick>,
    ) -> R<()> {
        if depth > 6 || !self.node_obj(node, mgr)? || !self.focus_active(node)? {
            return Ok(());
        }
        let n = *self.node(mgr);
        let count = usize::from(self.r16(node + n.count)?);
        let kids = self.r64(node + n.children)?;
        if count > 0 && count <= 256 && ptr(kids) {
            for i in 0..count {
                let child = self.r64(kids + 8 * i)?;
                if !self.node_obj(child, mgr)? || !self.focus_active(child)? {
                    continue;
                }
                let Some(cw) = self.widget_of(child)? else {
                    continue;
                };
                if !self.visible(cw)? {
                    continue;
                }
                let sub = self.r16(child + n.count)?;
                if sub > 0 {
                    self.tree(root, child, mgr, px, py, depth + 1, best)?;
                }
                if !self.focusable_safe(cw)? || !self.ui.is_focusable(cw, mgr) {
                    continue;
                }
                if self.r32(child + n.list_flag)? != 0 {
                    let clip = self.bounds(cw)?;
                    if let Some(row) = self.list_item(cw, px, py, 0, clip)? {
                        let act = self.item(root, child, cw, row, mgr)?;
                        consider(best, row.area, row.clipped, act);
                    }
                } else if sub == 0
                    && let Some(area) = self.bounds(cw)?.and_then(|r| contains(r, px, py))
                {
                    consider(
                        best,
                        area,
                        false,
                        Act::Widget {
                            root,
                            widget: cw,
                            mgr,
                        },
                    );
                }
            }
        } else if self.r32(node + n.list_flag)? != 0
            && let Some(nw) = self.widget_of(node)?
        {
            let safe = self.focusable_safe(nw)?;
            let listed = if safe && self.ui.is_focusable(nw, mgr) {
                let clip = self.bounds(nw)?;
                self.list_item(nw, px, py, 0, clip)?
            } else {
                None
            };
            let found = match listed {
                Some(f) => Some(f),
                // A list whose controller can't be asked (the pause menu's):
                // the title's ids of nested rows first, else the direct row
                // under the pointer by index.
                None if !safe => {
                    let clip = self.bounds(nw)?;
                    match self.list_item(nw, px, py, 0, clip)? {
                        Some(f) => Some(f),
                        None => self.row_under(nw, px, py)?,
                    }
                }
                None => None,
            };
            if let Some(row) = found {
                let act = self.item(root, node, nw, row, mgr)?;
                consider(best, row.area, row.clipped, act);
            }
        }
        Ok(())
    }

    /// A UI system's screen stack, top first: (screen count, focus wrappers).
    fn stack(&self, ui: usize, out: &mut [(usize, usize); MAX_STACK]) -> R<usize> {
        let depth = self.r32(ui + self.l.stack_depth)? as usize;
        let at = self.r64(ui + self.l.stack_entries)?;
        if depth == 0 || depth > MAX_STACK || !ptr(at) {
            return Ok(0);
        }
        let mut n = 0;
        for k in (0..depth).rev() {
            let e = self.r64(at + 8 * k)?;
            if !ptr(e) {
                continue;
            }
            let count = self.r32(e + self.l.entry_count)? as usize;
            let screens = self.r64(e + self.l.entry_screens)?;
            if (1..=64).contains(&count) && ptr(screens) {
                out[n] = (count, screens);
                n += 1;
            }
        }
        Ok(n)
    }

    /// The screens' signature: changes while a menu is being built or swapped.
    fn signature(&self, entries: &[(usize, usize)]) -> R<u64> {
        let mut sig = 0u64;
        for &(c, sc) in entries {
            let first = if ptr(sc) { self.r64(sc)? } else { 0 };
            let o = if ptr(first) { self.r64(first)? } else { 0 };
            sig = sig.rotate_left(7)
                ^ (c as u64)
                ^ (sc as u64).rotate_left(17)
                ^ (first as u64).rotate_left(29)
                ^ (o as u64).rotate_left(41);
        }
        Ok(sig)
    }

    /// The smallest focusable thing under the pointer (0..1 of the window) on every screen.
    fn pick(&mut self, entries: &[(usize, usize)], nx: f32, ny: f32) -> R<Option<Pick>> {
        let mut best: Option<Pick> = None;
        for &(n, screens) in entries {
            for s in 0..n {
                let wrapper = self.r64(screens + 8 * s)?;
                if !ptr(wrapper) {
                    continue;
                }
                let kind = self.r8(wrapper + self.l.wrapper_kind)?;
                let o = self.r64(wrapper)?;
                if kind > 1 || !self.node_obj(o, kind == 1)? || !self.focus_active(o)? {
                    continue;
                }
                let Some(root_w) = self.widget_of(o)? else {
                    continue;
                };
                if !self.visible(root_w)? {
                    continue;
                }
                let top = self.top_root(root_w)?;
                let (px, py) = match self.bounds(top)? {
                    Some([rx, ry, rw, rh]) => (rx + nx * rw, ry + ny * rh),
                    None => (nx, ny),
                };
                self.tree(o, o, kind == 1, px, py, 0, &mut best)?;
            }
        }
        Ok(best)
    }
}

/// What one UI system's turn found.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Turn {
    /// The menu is being built, or just opened: the walk is not working it.
    Waiting,
    /// The pointer did not move (or a wheel notch holds the hover).
    Still,
    /// Walked: nothing focusable under the pointer.
    Empty,
    Found(Pick),
}

/// The UI thread's own state between frames (behind a `try_lock`).
pub struct Walker {
    sig: [u64; SYSTEMS],
    since: [u64; SYSTEMS],
    /// The list and item last asked for (not asked again).
    last_list: usize,
    last_item: u32,
    /// Walks made, focus moves, frames skipped for a failed read.
    pub walks: u64,
    pub moves: u64,
    pub skips: u64,
}

impl Default for Walker {
    fn default() -> Self {
        Walker::new()
    }
}

impl Walker {
    pub const fn new() -> Walker {
        Walker {
            sig: [0; SYSTEMS],
            since: [0; SYSTEMS],
            last_list: 0,
            last_item: u32::MAX,
            walks: 0,
            moves: 0,
            skips: 0,
        }
    }

    /// One UI frame: for each UI system seen, when its menu holds still and
    /// the pointer moved, moves the focus to what is under the pointer.
    /// Returns false when a read failed (nothing in the title changed).
    pub fn frame<U: Ui>(
        &mut self,
        seam: &Seam,
        systems: &[AtomicUsize; SYSTEMS],
        ui: &mut U,
        l: &MenuLayout,
        c: &Classes,
        now: u64,
    ) -> bool {
        if !seam.on() {
            return true;
        }
        let (nx, ny) = seam.pointer();
        let here = key(nx, ny);
        let mut w = Walk {
            ui,
            l,
            c,
            blocks: RefCell::new(Blocks::new()),
        };
        let mut turns = [Turn::Waiting; SYSTEMS];
        let mut screens = false;
        // Every system's turn is worked out before anything is acted on.
        for (i, slot) in systems.iter().enumerate() {
            let sys = slot.load(Ordering::Relaxed);
            if sys == 0 {
                continue;
            }
            // A system that is gone (unreadable, or no longer a UI system) is forgotten.
            if !ptr(sys) || w.r64(sys).ok() != Some(c.ui) {
                slot.store(0, Ordering::Relaxed);
                continue;
            }
            match self.turn(&mut w, seam, i, sys, now, nx, ny, here) {
                Ok((t, s)) => {
                    turns[i] = t;
                    screens |= s;
                }
                Err(Skip) => {
                    self.skips += 1;
                    return false;
                }
            }
        }
        seam.screens.store(screens, Ordering::Relaxed);
        let mut active = false;
        let (mut walked, mut found) = (false, false);
        for (i, t) in turns.iter().enumerate() {
            active |= *t != Turn::Waiting;
            if matches!(t, Turn::Empty | Turn::Found(_)) {
                walked = true;
                seam.last_ptr[i].store(here, Ordering::Relaxed);
            }
            if let Turn::Found(p) = t {
                found = true;
                // An edge card only partly in view: the title scrolls it in;
                // hold still until the pointer moves, or the carousel runs on.
                if p.clipped {
                    seam.lock_here((nx, ny));
                }
                self.act(w.ui, l, c, p.act);
            }
        }
        if walked {
            seam.on_item.store(found, Ordering::Relaxed);
        }
        seam.active.store(active, Ordering::Relaxed);
        true
    }

    /// One UI system's turn (reads and the title's queries only), and
    /// whether it shows screens.
    #[allow(clippy::too_many_arguments)]
    fn turn<U: Ui>(
        &mut self,
        w: &mut Walk<'_, U>,
        seam: &Seam,
        i: usize,
        sys: usize,
        now: u64,
        nx: f32,
        ny: f32,
        here: u64,
    ) -> R<(Turn, bool)> {
        let mut entries = [(0usize, 0usize); MAX_STACK];
        let n = w.stack(sys, &mut entries)?;
        let entries = &entries[..n];
        if entries.is_empty() {
            return Ok((Turn::Waiting, false));
        }
        let sig = w.signature(entries)?;
        if self.sig[i] != sig {
            self.sig[i] = sig;
            self.since[i] = now;
        }
        let count: usize = entries.iter().map(|e| e.0).sum();
        let steady = now.saturating_sub(self.since[i]) >= STEADY_MS;
        let open = now.saturating_sub(seam.open_since.load(Ordering::Relaxed)) >= MIN_OPEN_MS;
        if !steady || !open || !(1..=256).contains(&count) {
            return Ok((Turn::Waiting, true));
        }
        if seam.last_ptr[i].load(Ordering::Relaxed) == here {
            return Ok((Turn::Still, true));
        }
        if seam.locked.load(Ordering::Acquire) {
            let lx = f32::from_bits(seam.lock_x.load(Ordering::Relaxed));
            let ly = f32::from_bits(seam.lock_y.load(Ordering::Relaxed));
            if (nx - lx).abs() < WHEEL_LOCK_MOVE && (ny - ly).abs() < WHEEL_LOCK_MOVE {
                seam.last_ptr[i].store(here, Ordering::Relaxed);
                return Ok((Turn::Still, true));
            }
            seam.locked.store(false, Ordering::Relaxed);
        }
        self.walks += 1;
        Ok((
            w.pick(entries, nx, ny)?.map_or(Turn::Empty, Turn::Found),
            true,
        ))
    }

    fn act<U: Ui>(&mut self, ui: &mut U, l: &MenuLayout, c: &Classes, act: Act) {
        match act {
            Act::Widget { root, widget, mgr } => {
                ui.set_target(root, widget, mgr);
                self.moves += 1;
            }
            Act::Item {
                root,
                list,
                list_widget,
                id,
                mgr,
                cur,
                of,
                index,
            } => {
                // Read again just before the title is called and its list
                // node written: still a node of the kind (its request slot
                // readable), and the row still inside the list it came from.
                if !item_still_there(ui, l, c, list, mgr, of, index) {
                    self.skips += 1;
                    return;
                }
                if list != root {
                    ui.set_target(root, list_widget, mgr);
                }
                let repeat = self.last_list == list && self.last_item == id as u32;
                self.last_list = list;
                self.last_item = id as u32;
                if !repeat && cur != id {
                    ui.request_item(list, mgr, id);
                    self.moves += 1;
                }
            }
        }
    }
}

/// Whether the list node `list` is still a focus node of its kind with a
/// readable item request, and row `index` still lies among the children of
/// the list widget `of`: fresh checked reads, right before the write.
fn item_still_there<U: Ui>(
    ui: &U,
    l: &MenuLayout,
    c: &Classes,
    list: usize,
    mgr: bool,
    of: usize,
    index: i32,
) -> bool {
    let read = |at: usize, out: &mut [u8]| ptr(at) && ui.read(at, out);
    let (mut class, mut request, mut count) = ([0u8; 8], [0u8; 8], [0u8; 4]);
    let n = if mgr { &l.mgr } else { &l.ctrl };
    read(list, &mut class)
        && usize::from_le_bytes(class) == c.node(mgr)
        && read(list + n.request, &mut request)
        && read(of + l.widget_count, &mut count)
        && u32::try_from(index).is_ok_and(|i| i < u32::from_le_bytes(count))
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
