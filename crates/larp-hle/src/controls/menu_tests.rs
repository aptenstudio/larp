//! The hover walk over a synthetic UI system (the build's layout, made-up memory).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use larp_game::controls::menu::{MenuLayout, SERIES_MASTER};

use super::*;

const MEM: usize = 0x10_0000;
const IMAGE: (usize, usize) = (0x1_4000_0000, 0x1_5000_0000);
const UI: usize = 0x1_4600_0000;
const ROW: usize = 0x1_4600_1000;
const ICON: usize = 0x1_4600_2000;
const OBJ: usize = 0x1_4600_3000;
const CTRL_NODE: usize = 0x1_4600_4000;
const MGR_NODE: usize = 0x1_4600_5000;

fn classes() -> Classes {
    Classes {
        image: IMAGE,
        ui: UI,
        row_highlight: ROW,
        icon_highlight: ICON,
        ctrl_node: CTRL_NODE,
        mgr_node: MGR_NODE,
    }
}

fn lay() -> &'static MenuLayout {
    &SERIES_MASTER.layout
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Call {
    Target {
        root: usize,
        widget: usize,
        mgr: bool,
    },
    Item {
        list: usize,
        mgr: bool,
        id: i32,
    },
}

/// Made-up title memory and helpers.
#[derive(Default)]
struct Fake {
    mem: Vec<u8>,
    bad: HashSet<usize>,
    rects: HashMap<usize, [f32; 4]>,
    focusable: HashSet<usize>,
    lists: HashSet<usize>,
    ids: HashMap<(usize, i32), i32>,
    calls: Vec<Call>,
    /// The widgets the focusable test was asked about.
    asked: Vec<usize>,
    /// Written when the title is asked for an item id (the title changing
    /// its memory between the walk's read and the write).
    on_item_id: Vec<(usize, Vec<u8>)>,
}

impl Fake {
    fn new() -> Fake {
        Fake {
            mem: vec![0; 0x2_0000],
            ..Fake::default()
        }
    }
    fn alloc(&mut self, size: usize) -> usize {
        let at = MEM + self.mem.len();
        self.mem
            .resize(self.mem.len() + size.next_multiple_of(16), 0);
        at
    }
    fn put(&mut self, at: usize, b: &[u8]) {
        let o = at - MEM;
        self.mem[o..o + b.len()].copy_from_slice(b);
    }
    fn w64(&mut self, at: usize, v: usize) {
        self.put(at, &(v as u64).to_le_bytes());
    }
    fn w32(&mut self, at: usize, v: u32) {
        self.put(at, &v.to_le_bytes());
    }
    fn w16(&mut self, at: usize, v: u16) {
        self.put(at, &v.to_le_bytes());
    }
    fn w8(&mut self, at: usize, v: u8) {
        self.put(at, &[v]);
    }
    fn array(&mut self, items: &[usize]) -> usize {
        let at = self.alloc(8 * items.len().max(1));
        for (i, &v) in items.iter().enumerate() {
            self.w64(at + 8 * i, v);
        }
        at
    }

    /// A visible widget with these bounds, no parent.
    fn widget(&mut self, rect: [f32; 4]) -> usize {
        let l = lay();
        let w = self.alloc(0x200);
        self.w64(w, OBJ);
        self.w8(w + l.widget_shown, 1);
        self.rects.insert(w, rect);
        w
    }
    fn children(&mut self, w: usize, kids: &[usize]) {
        let l = lay();
        let arr = self.array(kids);
        self.w32(w + l.widget_count, kids.len() as u32);
        self.w64(w + l.widget_children, arr);
    }
    fn parent(&mut self, w: usize, p: usize) {
        self.w64(w + lay().widget_parent, p);
    }
    /// A selectable row (a highlight child).
    fn row(&mut self, rect: [f32; 4]) -> usize {
        let r = self.widget(rect);
        let h = self.alloc(0x200);
        self.w64(h, ROW);
        self.children(r, &[h]);
        r
    }

    /// An active focus node (a controller's) holding `widget`, focusable
    /// (the title's test is of the widget).
    fn node(&mut self, widget: usize, kids: &[usize]) -> usize {
        let l = lay();
        let n = self.alloc(0x200);
        self.w64(n, CTRL_NODE);
        let active = self.alloc(0x40);
        self.w8(active + l.active_flag, 1);
        self.w64(n + l.node_active, active);
        let holder = self.alloc(0x40);
        self.w64(holder + l.holder_widget, widget);
        self.w64(n + l.node_holder, holder);
        if !kids.is_empty() {
            let arr = self.array(kids);
            self.w64(n + l.ctrl.children, arr);
            self.w16(n + l.ctrl.count, kids.len() as u16);
        }
        self.focusable.insert(widget);
        n
    }

    /// A UI system showing one screen whose focus root is `root`.
    fn system(&mut self, root: usize) -> usize {
        let l = lay();
        let wrapper = self.alloc(0x10);
        self.w64(wrapper, root);
        self.w8(wrapper + l.wrapper_kind, 0);
        let screens = self.array(&[wrapper]);
        let entry = self.alloc(0x40);
        self.w32(entry + l.entry_count, 1);
        self.w64(entry + l.entry_screens, screens);
        let entries = self.array(&[entry]);
        let sys = self.alloc(0x80);
        self.w64(sys, UI);
        self.w32(sys + l.stack_depth, 1);
        self.w64(sys + l.stack_entries, entries);
        sys
    }
}

impl Ui for Fake {
    fn read(&self, at: usize, out: &mut [u8]) -> bool {
        if (at..at + out.len()).any(|a| self.bad.contains(&a))
            || at < MEM
            || at + out.len() > MEM + self.mem.len()
        {
            return false;
        }
        out.copy_from_slice(&self.mem[at - MEM..at - MEM + out.len()]);
        true
    }
    fn bounds(&mut self, widget: usize) -> [f32; 4] {
        self.rects.get(&widget).copied().unwrap_or([0.0; 4])
    }
    fn is_focusable(&mut self, widget: usize, _mgr: bool) -> bool {
        self.asked.push(widget);
        self.focusable.contains(&widget)
    }
    fn dyn_list(&mut self, widget: usize) -> bool {
        self.lists.contains(&widget)
    }
    fn item_id(&mut self, list_widget: usize, index: i32) -> i32 {
        for (at, b) in std::mem::take(&mut self.on_item_id) {
            self.put(at, &b);
        }
        self.ids.get(&(list_widget, index)).copied().unwrap_or(-1)
    }
    fn set_target(&mut self, root: usize, widget: usize, mgr: bool) {
        self.calls.push(Call::Target { root, widget, mgr });
    }
    fn request_item(&mut self, list: usize, mgr: bool, id: i32) {
        self.calls.push(Call::Item { list, mgr, id });
    }
}

/// A 1920x1080 screen with two buttons: A at (100,100) and B at (100,300), 200x50.
struct Menu1 {
    fake: Fake,
    systems: [AtomicUsize; SYSTEMS],
    root: usize,
    a: usize,
    b: usize,
    b_node: usize,
}

fn menu1() -> Menu1 {
    let mut f = Fake::new();
    let root_w = f.widget([0.0, 0.0, 1920.0, 1080.0]);
    let a = f.widget([100.0, 100.0, 200.0, 50.0]);
    let b = f.widget([100.0, 300.0, 200.0, 50.0]);
    f.parent(a, root_w);
    f.parent(b, root_w);
    let a_node = f.node(a, &[]);
    let b_node = f.node(b, &[]);
    let root = f.node(root_w, &[a_node, b_node]);
    let sys = f.system(root);
    let systems = [const { AtomicUsize::new(0) }; SYSTEMS];
    systems[0].store(sys, Ordering::Relaxed);
    Menu1 {
        fake: f,
        systems,
        root,
        a,
        b,
        b_node,
    }
}

/// Over A (in 0..1 of the window), over B, over nothing.
const OVER_A: (f32, f32) = (200.0 / 1920.0, 125.0 / 1080.0);
const OVER_B: (f32, f32) = (200.0 / 1920.0, 325.0 / 1080.0);
const EMPTY: (f32, f32) = (0.9, 0.9);

impl Menu1 {
    fn frame(&mut self, w: &mut Walker, seam: &Seam, now: u64) -> bool {
        w.frame(seam, &self.systems, &mut self.fake, lay(), &classes(), now)
    }
    /// Opens the menu at t=1000 with the pointer in the middle and lets it settle.
    fn opened(&mut self, w: &mut Walker, seam: &Seam) {
        seam.set_pointer(true, 0.5, 0.5, 1000);
        assert!(self.frame(w, seam, 1000));
        assert!(self.frame(w, seam, 1000 + MIN_OPEN_MS));
        assert!(
            self.fake.calls.is_empty(),
            "nothing moves before the pointer does"
        );
    }
}

#[test]
fn hover_focuses_the_button_under_the_pointer() {
    let mut m = menu1();
    let (mut w, seam) = (Walker::new(), Seam::new());
    m.opened(&mut w, &seam);
    seam.set_pointer(true, OVER_A.0, OVER_A.1, 1200);
    assert!(m.frame(&mut w, &seam, 1200));
    assert_eq!(
        m.fake.calls,
        [Call::Target {
            root: m.root,
            widget: m.a,
            mgr: false
        }]
    );
    assert!(seam.click_allowed());
    seam.set_pointer(true, OVER_B.0, OVER_B.1, 1210);
    assert!(m.frame(&mut w, &seam, 1210));
    assert_eq!(
        m.fake.calls[1],
        Call::Target {
            root: m.root,
            widget: m.b,
            mgr: false
        }
    );
    // A pointer that holds still moves nothing again.
    assert!(m.frame(&mut w, &seam, 1220));
    assert_eq!(m.fake.calls.len(), 2);
    assert_eq!((w.walks, w.moves, w.skips), (2, 2, 0));
}

#[test]
fn nothing_outside_the_items_and_a_click_there_is_held() {
    let mut m = menu1();
    let (mut w, seam) = (Walker::new(), Seam::new());
    m.opened(&mut w, &seam);
    assert!(
        seam.click_allowed(),
        "before any walk a click picks the selection"
    );
    seam.set_pointer(true, EMPTY.0, EMPTY.1, 1200);
    assert!(m.frame(&mut w, &seam, 1200));
    assert!(m.fake.calls.is_empty());
    assert!(
        !seam.click_allowed(),
        "empty space: the click is not the selected item's"
    );
    // A wheel notch selects by itself: a click goes through wherever the pointer is.
    seam.wheel_moved();
    assert!(seam.click_allowed());
}

#[test]
fn a_failed_read_skips_the_frame_and_changes_nothing() {
    let mut m = menu1();
    let (mut w, seam) = (Walker::new(), Seam::new());
    m.opened(&mut w, &seam);
    // A was found first in the tree; B's node then can't be read.
    let flag = m.b_node + lay().node_active;
    m.fake.bad.insert(flag);
    seam.set_pointer(true, OVER_A.0, OVER_A.1, 1200);
    assert!(!m.frame(&mut w, &seam, 1200));
    assert!(
        m.fake.calls.is_empty(),
        "no guess: A is not focused on half a tree"
    );
    assert_eq!(w.skips, 1);
    // Readable again: the next frame walks (the pointer still counts as moved).
    m.fake.bad.clear();
    assert!(m.frame(&mut w, &seam, 1210));
    assert_eq!(
        m.fake.calls,
        [Call::Target {
            root: m.root,
            widget: m.a,
            mgr: false
        }]
    );
}

#[test]
fn a_menu_waits_until_it_held_still_and_was_open_a_moment() {
    let mut m = menu1();
    let (mut w, seam) = (Walker::new(), Seam::new());
    seam.set_pointer(true, 0.5, 0.5, 1000);
    assert!(m.frame(&mut w, &seam, 1000));
    // Moved at once, but the menu is new: not yet.
    seam.set_pointer(true, OVER_A.0, OVER_A.1, 1010);
    assert!(m.frame(&mut w, &seam, 1000 + STEADY_MS));
    assert!(
        m.fake.calls.is_empty(),
        "open {STEADY_MS} ms < {MIN_OPEN_MS} ms"
    );
    assert!(m.frame(&mut w, &seam, 1000 + MIN_OPEN_MS));
    assert_eq!(m.fake.calls.len(), 1);
    // The screens change (a menu being built): it waits STEADY_MS again.
    let l = lay();
    let r64 = |f: &Fake, at: usize| {
        let mut b = [0u8; 8];
        assert!(f.read(at, &mut b));
        u64::from_le_bytes(b) as usize
    };
    let sys = m.systems[0].load(Ordering::Relaxed);
    let entry = r64(&m.fake, r64(&m.fake, sys + l.stack_entries));
    let wrapper = r64(&m.fake, r64(&m.fake, entry + l.entry_screens));
    let screens = m.fake.array(&[wrapper]);
    m.fake.w64(entry + l.entry_screens, screens);
    seam.set_pointer(true, OVER_B.0, OVER_B.1, 2000);
    assert!(m.frame(&mut w, &seam, 2000));
    assert!(m.frame(&mut w, &seam, 2000 + STEADY_MS - 1));
    assert_eq!(m.fake.calls.len(), 1, "screens changed: waiting");
    assert!(m.frame(&mut w, &seam, 2000 + STEADY_MS));
    assert_eq!(
        m.fake.calls[1],
        Call::Target {
            root: m.root,
            widget: m.b,
            mgr: false
        }
    );
}

#[test]
fn a_wheel_notch_holds_the_hover_until_the_pointer_moves_away() {
    let mut m = menu1();
    let (mut w, seam) = (Walker::new(), Seam::new());
    m.opened(&mut w, &seam);
    seam.set_pointer(true, OVER_A.0, OVER_A.1, 1200);
    assert!(m.frame(&mut w, &seam, 1200));
    seam.wheel_moved();
    // A nudge smaller than the lock: nothing.
    seam.set_pointer(true, OVER_A.0 + WHEEL_LOCK_MOVE / 2.0, OVER_A.1, 1210);
    assert!(m.frame(&mut w, &seam, 1210));
    assert_eq!(m.fake.calls.len(), 1);
    // Away from it: the hover works again.
    seam.set_pointer(true, OVER_B.0, OVER_B.1, 1220);
    assert!(m.frame(&mut w, &seam, 1220));
    assert_eq!(m.fake.calls.len(), 2);
}

#[test]
fn off_the_walk_does_nothing_and_forgets_its_state() {
    let mut m = menu1();
    let (mut w, seam) = (Walker::new(), Seam::new());
    m.opened(&mut w, &seam);
    seam.set_pointer(true, EMPTY.0, EMPTY.1, 1200);
    assert!(m.frame(&mut w, &seam, 1200));
    assert!(!seam.click_allowed());
    seam.set_pointer(false, OVER_A.0, OVER_A.1, 1300);
    assert!(m.frame(&mut w, &seam, 1300));
    assert!(m.fake.calls.is_empty());
    assert!(seam.click_allowed() && !seam.screens());
}

/// A screen with a list of three rows (ids 40..42, the current 40) at
/// (100,100) 400x300: (fake, systems, root, list node, list widget).
fn list_menu() -> (Fake, [AtomicUsize; SYSTEMS], usize, usize, usize) {
    let mut f = Fake::new();
    let l = lay();
    let root_w = f.widget([0.0, 0.0, 1920.0, 1080.0]);
    let list_w = f.widget([100.0, 100.0, 400.0, 300.0]);
    f.parent(list_w, root_w);
    let rows: Vec<usize> = (0..3)
        .map(|i| f.row([100.0, 100.0 + 100.0 * i as f32, 400.0, 100.0]))
        .collect();
    for &r in &rows {
        f.parent(r, list_w);
    }
    f.children(list_w, &rows);
    f.lists.insert(list_w);
    for i in 0..3 {
        f.ids.insert((list_w, i), 40 + i);
    }
    let list = f.node(list_w, &[]);
    f.w32(list + l.ctrl.list_flag, 1);
    f.w32(list + l.ctrl.current, 40);
    let root = f.node(root_w, &[list]);
    let sys = f.system(root);
    let systems = [const { AtomicUsize::new(0) }; SYSTEMS];
    systems[0].store(sys, Ordering::Relaxed);
    (f, systems, root, list, list_w)
}

#[test]
fn list_rows_are_asked_for_by_the_titles_item_id_once() {
    let l = lay();
    let (mut f, systems, root, list, list_w) = list_menu();
    let (mut w, seam) = (Walker::new(), Seam::new());
    let mut frame = |f: &mut Fake, now| w.frame(&seam, &systems, f, l, &classes(), now);
    seam.set_pointer(true, 0.5, 0.95, 1000);
    assert!(frame(&mut f, 1000));
    assert!(frame(&mut f, 1200));
    // Over the third row (y 300..400): item 42.
    seam.set_pointer(true, 300.0 / 1920.0, 350.0 / 1080.0, 1300);
    assert!(frame(&mut f, 1300));
    assert_eq!(
        f.calls,
        [
            Call::Target {
                root,
                widget: list_w,
                mgr: false
            },
            Call::Item {
                list,
                mgr: false,
                id: 42
            }
        ]
    );
    // Moving within the same row asks for it no more.
    seam.set_pointer(true, 310.0 / 1920.0, 351.0 / 1080.0, 1310);
    assert!(frame(&mut f, 1310));
    assert_eq!(
        f.calls
            .iter()
            .filter(|c| matches!(c, Call::Item { .. }))
            .count(),
        1
    );
    // Over the current item (40): the focus goes to the list, no request.
    seam.set_pointer(true, 300.0 / 1920.0, 150.0 / 1080.0, 1320);
    assert!(frame(&mut f, 1320));
    assert_eq!(
        f.calls
            .iter()
            .filter(|c| matches!(c, Call::Item { .. }))
            .count(),
        1
    );
}

#[test]
fn hidden_and_foreign_widgets_are_not_hovered_or_measured() {
    let mut m = menu1();
    let l = lay();
    // A is hidden; B's class lies outside the image (not an object the title's helpers may get).
    m.fake.w32(m.a + l.widget_flags, l.hidden_bit);
    m.fake.w64(m.b, 0x7FFF_0000_0000);
    let (mut w, seam) = (Walker::new(), Seam::new());
    m.opened(&mut w, &seam);
    for (i, p) in [OVER_A, OVER_B].into_iter().enumerate() {
        seam.set_pointer(true, p.0, p.1, 1200 + 10 * i as u64);
        assert!(m.frame(&mut w, &seam, 1200 + 10 * i as u64));
    }
    assert!(m.fake.calls.is_empty());
}

#[test]
fn ui_systems_are_noted_once_and_gone_ones_forgotten() {
    let systems = [const { AtomicUsize::new(0) }; SYSTEMS];
    let class = |v: Option<usize>| move |_| v;
    note_system(&systems, 0x20_0000, UI, class(Some(UI)));
    note_system(&systems, 0x20_0000, UI, class(Some(UI)));
    note_system(&systems, 0x30_0000, UI, class(Some(OBJ)));
    note_system(&systems, 0x40_0000, UI, class(None));
    note_system(&systems, 0x3, UI, class(Some(UI)));
    let seen: Vec<usize> = systems
        .iter()
        .map(|s| s.load(Ordering::Relaxed))
        .filter(|&s| s != 0)
        .collect();
    assert_eq!(seen, [0x20_0000]);
    // Full: the first goes.
    for i in 1..=SYSTEMS {
        note_system(&systems, 0x20_0000 + 0x1000 * i, UI, class(Some(UI)));
    }
    assert_eq!(
        systems[0].load(Ordering::Relaxed),
        0x20_0000 + 0x1000 * SYSTEMS
    );

    // A system that is no longer one (its memory reused) is dropped by the walk.
    let mut m = menu1();
    let sys = m.systems[0].load(Ordering::Relaxed);
    m.fake.w64(sys, OBJ);
    let (mut w, seam) = (Walker::new(), Seam::new());
    seam.set_pointer(true, 0.5, 0.5, 1000);
    assert!(m.frame(&mut w, &seam, 1000));
    assert_eq!(m.systems[0].load(Ordering::Relaxed), 0);
}

#[test]
fn a_list_node_that_changed_class_or_lost_its_row_is_not_written() {
    let l = lay();
    // Between the walk's reads and the write: the list node becomes another
    // object; the list loses the row; the list node is freed (unreadable).
    for case in 0..3 {
        let (mut f, systems, _root, list, list_w) = list_menu();
        let (mut w, seam) = (Walker::new(), Seam::new());
        seam.set_pointer(true, 0.5, 0.95, 1000);
        assert!(w.frame(&seam, &systems, &mut f, l, &classes(), 1000));
        assert!(w.frame(&seam, &systems, &mut f, l, &classes(), 1200));
        match case {
            0 => f
                .on_item_id
                .push((list, (OBJ as u64).to_le_bytes().to_vec())),
            1 => f
                .on_item_id
                .push((list_w + l.widget_count, 2u32.to_le_bytes().to_vec())),
            _ => {
                f.bad.insert(list + l.ctrl.request);
            }
        }
        // Over the third row (index 2, item 42).
        seam.set_pointer(true, 300.0 / 1920.0, 350.0 / 1080.0, 1300);
        assert!(w.frame(&seam, &systems, &mut f, l, &classes(), 1300));
        assert!(
            !f.calls.iter().any(|c| matches!(c, Call::Item { .. })),
            "case {case}: {:?}",
            f.calls
        );
        assert!(f.calls.is_empty(), "case {case}: nothing is called either");
        assert_eq!(w.skips, 1, "case {case}");
    }
}

#[test]
fn a_node_of_another_class_is_never_handed_to_the_node_helpers() {
    let mut m = menu1();
    // B's node: an object of the image, but not a controller node.
    m.fake.w64(m.b_node, OBJ);
    let (mut w, seam) = (Walker::new(), Seam::new());
    m.opened(&mut w, &seam);
    seam.set_pointer(true, OVER_B.0, OVER_B.1, 1200);
    assert!(m.frame(&mut w, &seam, 1200));
    assert!(m.fake.calls.is_empty(), "{:?}", m.fake.calls);
    assert!(!m.fake.asked.contains(&m.b) && !m.fake.asked.contains(&m.b_node));
    // A manager root for a controller screen (kind 0): not walked at all.
    let mut m = menu1();
    m.fake.w64(m.root, MGR_NODE);
    let (mut w, seam) = (Walker::new(), Seam::new());
    m.opened(&mut w, &seam);
    seam.set_pointer(true, OVER_A.0, OVER_A.1, 1200);
    assert!(m.frame(&mut w, &seam, 1200));
    assert!(m.fake.calls.is_empty() && m.fake.asked.is_empty());
}

/// The fake's memory read as the live walk reads the title's: each read a
/// checked one ([`super::super::weapons::LiveMem`]) of the real bytes.
struct Checked<'a> {
    fake: &'a mut Fake,
    reads: std::cell::Cell<usize>,
}

impl Ui for Checked<'_> {
    fn read(&self, at: usize, out: &mut [u8]) -> bool {
        use super::super::weapons::{LiveMem, Mem};
        self.reads.set(self.reads.get() + 1);
        if at < MEM || at + out.len() > MEM + self.fake.mem.len() {
            return false;
        }
        LiveMem.read(self.fake.mem.as_ptr() as usize + (at - MEM), out)
    }
    fn bounds(&mut self, widget: usize) -> [f32; 4] {
        self.fake.bounds(widget)
    }
    fn is_focusable(&mut self, widget: usize, mgr: bool) -> bool {
        self.fake.is_focusable(widget, mgr)
    }
    fn dyn_list(&mut self, widget: usize) -> bool {
        self.fake.dyn_list(widget)
    }
    fn item_id(&mut self, list_widget: usize, index: i32) -> i32 {
        self.fake.item_id(list_widget, index)
    }
    fn set_target(&mut self, root: usize, widget: usize, mgr: bool) {
        self.fake.set_target(root, widget, mgr)
    }
    fn request_item(&mut self, list: usize, mgr: bool, id: i32) {
        self.fake.request_item(list, mgr, id)
    }
}

/// A large menu (a settings page): 30 buttons in three panels two levels
/// under the root, and a 40-row list beside them; and 64 pointer spots over
/// buttons and rows in turn.
fn big_menu() -> (Fake, [AtomicUsize; SYSTEMS], Vec<(f32, f32)>) {
    let l = lay();
    let mut f = Fake::new();
    f.mem.reserve(0x4_0000);
    let root_w = f.widget([0.0, 0.0, 1920.0, 1080.0]);
    let mut panels = Vec::new();
    for p in 0..3 {
        let pw = f.widget([60.0, 60.0 + 300.0 * p as f32, 800.0, 280.0]);
        f.parent(pw, root_w);
        let mut kids = Vec::new();
        for b in 0..10 {
            let bw = f.widget([80.0 + 70.0 * b as f32, 80.0 + 300.0 * p as f32, 60.0, 40.0]);
            f.parent(bw, pw);
            kids.push(f.node(bw, &[]));
        }
        panels.push(f.node(pw, &kids));
    }
    let list_w = f.widget([1000.0, 60.0, 800.0, 960.0]);
    f.parent(list_w, root_w);
    let rows: Vec<usize> = (0..40)
        .map(|i| f.row([1000.0, 60.0 + 24.0 * i as f32, 800.0, 24.0]))
        .collect();
    for &r in &rows {
        f.parent(r, list_w);
    }
    f.children(list_w, &rows);
    f.lists.insert(list_w);
    for i in 0..40 {
        f.ids.insert((list_w, i), 100 + i);
    }
    let list = f.node(list_w, &[]);
    f.w32(list + l.ctrl.list_flag, 1);
    f.w32(list + l.ctrl.current, 100);
    panels.push(list);
    let root = f.node(root_w, &panels);
    let sys = f.system(root);
    let systems = [const { AtomicUsize::new(0) }; SYSTEMS];
    systems[0].store(sys, Ordering::Relaxed);
    let spots = (0..64)
        .map(|i| {
            let (x, y) = if i % 2 == 0 {
                (
                    100.0 + 70.0 * (i % 10) as f32,
                    100.0 + 300.0 * (i % 3) as f32,
                )
            } else {
                (1400.0, 70.0 + 24.0 * (i % 40) as f32)
            };
            (x / 1920.0, y / 1080.0)
        })
        .collect();
    (f, systems, spots)
}

/// Opened and settled; then `n` frames with the pointer moving (a full walk
/// each): their checked reads, and how long they took.
fn walk_big_menu(
    n: u64,
) -> (
    f64,
    std::time::Duration,
    Walker,
    Seam,
    Fake,
    [AtomicUsize; SYSTEMS],
) {
    let l = lay();
    let (mut f, systems, spots) = big_menu();
    let (mut w, seam) = (Walker::new(), Seam::new());
    let mut ui = Checked {
        fake: &mut f,
        reads: std::cell::Cell::new(0),
    };
    seam.set_pointer(true, 0.5, 0.5, 1000);
    assert!(w.frame(&seam, &systems, &mut ui, l, &classes(), 1000));
    assert!(w.frame(&seam, &systems, &mut ui, l, &classes(), 1000 + MIN_OPEN_MS));
    let walks = w.walks;
    ui.reads.set(0);
    let t = std::time::Instant::now();
    for i in 0..n {
        let (x, y) = spots[i as usize % spots.len()];
        let now = 2000 + i;
        seam.set_pointer(true, x + (i % 2) as f32 * 1e-4, y, now);
        assert!(w.frame(&seam, &systems, &mut ui, l, &classes(), now));
    }
    let moving = t.elapsed();
    assert_eq!(w.walks - walks, n, "a full walk every frame");
    assert!(!ui.fake.calls.is_empty() && w.skips == 0);
    let reads = ui.reads.get() as f64 / n as f64;
    (reads, moving, w, seam, f, systems)
}

#[test]
fn a_walk_reads_each_block_of_the_titles_memory_once() {
    // 1561 checked reads per walk field by field; one per block read since.
    let (reads, ..) = walk_big_menu(64);
    assert!(reads < 400.0, "{reads} checked reads per walk");
}

/// The walk's cost on [`big_menu`], every read a checked one. Prints µs per
/// frame; run it in release:
/// `cargo test -p larp-hle --release --lib menu_walk_cost -- --ignored --nocapture`.
#[test]
#[ignore = "a timing, not a check"]
fn menu_walk_cost() {
    let l = lay();
    let n = 2000u64;
    let (reads, moving, mut w, seam, mut f, systems) = walk_big_menu(n);
    let mut ui = Checked {
        fake: &mut f,
        reads: std::cell::Cell::new(0),
    };
    // The pointer still: the stack and its signature only.
    let t = std::time::Instant::now();
    for i in 0..n {
        assert!(w.frame(&seam, &systems, &mut ui, l, &classes(), 10_000 + i));
    }
    let still = t.elapsed();
    let still_reads = ui.reads.get() as f64 / n as f64;
    println!(
        "menu walk: {:.1} us and {reads:.0} checked reads per moving frame; {:.2} us and {still_reads:.0} reads per still frame",
        moving.as_secs_f64() * 1e6 / n as f64,
        still.as_secs_f64() * 1e6 / n as f64,
    );
}

#[path = "menu_focus_tests.rs"]
mod focus;
