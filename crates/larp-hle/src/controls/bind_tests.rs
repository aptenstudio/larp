//! The native binding pass against a synthetic mapper: actions, mappings
//! and source lists laid out as the build's table says, in a heap of ours.

use larp_game::controls::{Controls, for_build};

use super::*;

const BASE: usize = 0x1_4000_0000;
const HEAP: usize = 0x2000_0000;

fn table() -> &'static Controls {
    for_build(larp_game::controls::SERIES_MASTER.blake3).unwrap()
}

/// A heap with the title's objects in it, and what the pass did to the title.
struct Synth {
    mem: Vec<u8>,
    actions: Vec<(usize, usize)>,
    rebinding: bool,
    layout: Result<(), Refusal>,
    keyboard: u8,
    attached: Vec<u8>,
    dirty: usize,
    /// Times the title was told a mapping's sources changed.
    told: usize,
    unusable: bool,
    allocs: usize,
    /// Writes the title makes while the pass allocates (as if it ran meanwhile).
    on_alloc: Vec<(usize, usize)>,
}

impl Synth {
    fn new() -> Synth {
        Synth {
            mem: vec![0; 0x1_0000],
            actions: Vec::new(),
            rebinding: false,
            layout: Ok(()),
            keyboard: 3,
            attached: Vec::new(),
            dirty: 0,
            told: 0,
            unusable: false,
            allocs: 0,
            on_alloc: Vec::new(),
        }
    }

    fn raw(&mut self, size: usize) -> usize {
        let at = self.mem.len();
        self.mem.resize(at + size.next_multiple_of(16), 0);
        HEAP + at
    }

    fn at(&self, addr: usize, len: usize) -> std::ops::Range<usize> {
        assert!(
            addr >= HEAP && addr + len <= HEAP + self.mem.len(),
            "read or write outside the title's objects: {addr:#x}"
        );
        addr - HEAP..addr - HEAP + len
    }

    fn put32(&mut self, addr: usize, v: u32) {
        let r = self.at(addr, 4);
        self.mem[r].copy_from_slice(&v.to_le_bytes());
    }

    fn put64(&mut self, addr: usize, v: usize) {
        let r = self.at(addr, 8);
        self.mem[r].copy_from_slice(&(v as u64).to_le_bytes());
    }

    fn get32(&self, addr: usize) -> u32 {
        u32::from_le_bytes(self.mem[self.at(addr, 4)].try_into().unwrap())
    }

    fn get64(&self, addr: usize) -> usize {
        u64::from_le_bytes(self.mem[self.at(addr, 8)].try_into().unwrap()) as usize
    }

    /// A title list: {cap, count, entries} with the entries elsewhere.
    fn list(&mut self, entries: &[[u32; 3]]) -> usize {
        let e = self.raw(12 * entries.len());
        for (i, x) in entries.iter().enumerate() {
            for (j, v) in x.iter().enumerate() {
                self.put32(e + 12 * i + 4 * j, *v);
            }
        }
        let l = self.raw(16);
        self.put32(l, entries.len() as u32 + 2);
        self.put32(l + 4, entries.len() as u32);
        self.put64(l + 8, e);
        l
    }

    /// A mapping of class `class` (an index into the table's) on `list`.
    fn mapping(&mut self, class: usize, list: usize, binding: u32) -> usize {
        let m = self.raw(0x60);
        self.put64(m, BASE + table().mapping_classes[class] as usize);
        self.put64(m + 0x08, HEAP);
        self.put64(m + 0x10, list);
        self.put32(m + 0x18, binding);
        m
    }

    fn inside(&self, addr: usize, len: usize) -> bool {
        addr >= HEAP && addr + len <= HEAP + self.mem.len()
    }

    /// An action of the title's no `[native]` line names, holding `mappings`.
    fn owner(&mut self, mappings: &[usize]) -> usize {
        self.action(900 + self.actions.len(), mappings)
    }

    fn action(&mut self, id: usize, mappings: &[usize]) -> usize {
        let array = self.raw(8 * mappings.len().max(1));
        for (i, &m) in mappings.iter().enumerate() {
            self.put64(array + 8 * i, m);
        }
        let a = self.raw(0x160);
        self.put32(a, 8);
        self.put32(a + 4, mappings.len() as u32);
        self.put64(a + 8, array);
        self.actions.push((id, a));
        a
    }

    /// The entries of the list mapping `m` points at now.
    fn entries(&self, m: usize) -> Vec<[u32; 3]> {
        let l = self.get64(m + 0x10);
        let (n, e) = (self.get32(l + 4) as usize, self.get64(l + 8));
        (0..n)
            .map(|i| [0, 4, 8].map(|o| self.get32(e + 12 * i + o)))
            .collect()
    }
}

impl Mapper for Synth {
    fn layout(&mut self) -> Result<(), Refusal> {
        self.layout
    }
    fn rebinding(&mut self) -> bool {
        self.rebinding
    }
    fn action(&mut self, id: usize) -> Option<usize> {
        self.actions.iter().find(|(i, _)| *i == id).map(|&(_, a)| a)
    }
    fn owns(&mut self, action: usize) -> bool {
        self.actions.iter().any(|&(_, a)| a == action)
    }
    fn mapping_class(&self, vtable: usize) -> bool {
        table()
            .mapping_classes
            .iter()
            .any(|&c| vtable == BASE + c as usize)
    }
    fn read_u32(&mut self, at: usize) -> Option<u32> {
        self.inside(at, 4).then(|| self.get32(at))
    }
    fn read_ptr(&mut self, at: usize) -> Option<usize> {
        self.inside(at, 8).then(|| self.get64(at))
    }
    unsafe fn write_ptr(&mut self, at: usize, value: usize) {
        self.put64(at, value)
    }
    unsafe fn write_u32(&mut self, at: usize, value: u32) {
        self.put32(at, value)
    }
    fn usable(&mut self, at: usize, len: usize, _write: bool) -> bool {
        !self.unusable && self.inside(at, len)
    }
    fn alloc(&mut self, size: usize) -> usize {
        self.allocs += 1;
        for (at, v) in std::mem::take(&mut self.on_alloc) {
            self.put64(at, v);
        }
        self.raw(size)
    }
    fn keyboard_id(&mut self) -> u8 {
        self.keyboard
    }
    fn attach(&mut self, id: u8) {
        self.attached.push(id);
    }
    fn mark_dirty(&mut self) {
        self.dirty += 1;
    }
    fn sources_changed(&mut self) {
        self.told += 1;
    }
}

const NONE: u32 = 0xF000;

fn plan(keybind: &[(&str, &str)], ids: &[&str]) -> Plan {
    let kb: Vec<(String, u16)> = keybind
        .iter()
        .map(|(a, k)| ((*a).to_owned(), super::super::keys::key_code(k).unwrap()))
        .collect();
    let (p, warn) = Plan::new(&kb, table(), |n| ids.iter().position(|x| *x == n));
    assert!(warn.is_empty(), "{warn:?}");
    p
}

fn none(_: &mut [Caught; HIDDEN_MAX]) -> usize {
    0
}

#[test]
fn a_plan_has_one_key_per_action_a_spare_second_key_and_axis_halves() {
    let kb: Vec<(String, u16)> = [
        ("JUMP", 0x20),
        ("JUMP", 0x20),
        ("SPECIAL_ABILITY", 0x14),
        ("SPECIAL_ABILITY", 0x7D),
        ("SPRINT", 0xA0),
        ("SPRINT", 0x10),
        ("MOVE_LR-", 0x41),
        ("MOVE_LR+", 0x44),
        ("MOVE_LR+", 0x44),
        ("PHONE", 0x4E),
        ("NOT_THERE", 0x51),
    ]
    .iter()
    .map(|&(a, k)| (a.to_owned(), k))
    .collect();
    let ids = [
        "JUMP",
        "SPECIAL_ABILITY",
        "SPRINT",
        "MOVE_LR",
        "PHONE",
        "OPEN_WHEEL_MENU",
    ];
    let (p, warn) = Plan::new(&kb, table(), |n| ids.iter().position(|x| *x == n));
    assert_eq!(
        p.binds,
        [
            (
                0,
                Want::Key {
                    key: 0x20,
                    second: None
                }
            ),
            (
                1,
                Want::Key {
                    key: 0x14,
                    second: Some(0x7D)
                }
            ),
            (
                2,
                Want::Key {
                    key: 0xA0,
                    second: None
                }
            ),
            (
                4,
                Want::Key {
                    key: 0x4E,
                    second: None
                }
            ),
            (
                3,
                Want::Axis {
                    halves: [(0x41, true), (0x44, false), (0, false), (0, false)],
                    n: 2
                }
            ),
        ]
    );
    assert_eq!(warn.len(), 2, "{warn:?}");
    assert!(warn[0].contains("SPRINT: one key per action"), "{warn:?}");
    assert!(warn[1].contains("NOT_THERE"), "{warn:?}");
    assert_eq!((p.focus_key, p.wheel_key), (Some(0x14), None));
    // PHONE's hidden mappings go to its key.
    assert!(p.hidden.iter().any(|&(_, k)| k == 0x4E));
}

#[test]
fn each_mapping_gets_a_new_list_of_the_same_length_and_the_titles_stays_as_it_was() {
    let mut s = Synth::new();
    // JUMP: two mappings on one shared list (pad A twice, each with its mode).
    let shared = s.list(&[[0x3006, NONE, 0x11], [0x3006, NONE, 0x22]]);
    let m1 = s.mapping(0, shared, 0x100);
    let m2 = s.mapping(1, shared, 0x101);
    s.action(0, &[m1, m2]);
    // Focus: a combo, L3 + R3.
    let combo = s.list(&[[0x300A, NONE, 0], [0x300D, NONE, 0]]);
    let m3 = s.mapping(2, combo, 0x102);
    s.action(1, &[m3]);
    // A stick axis, its halves on one source with the half in the mode's low byte.
    let axis = s.list(&[[0x3011, NONE, 0x0500_0001], [0x3011, NONE, 0x0500_0000]]);
    let m4 = s.mapping(0, axis, 0x103);
    s.action(3, &[m4]);
    let before = s.mem.clone();
    let p = plan(
        &[
            ("JUMP", "Space"),
            ("SPECIAL_ABILITY", "CapsLock"),
            ("SPECIAL_ABILITY", "F14"),
            ("MOVE_LR+", "D"),
            ("MOVE_LR-", "A"),
        ],
        &["JUMP", "SPECIAL_ABILITY", "SPRINT", "MOVE_LR"],
    );
    let mut b = Binder::new();
    assert!(!b.live() && b.due(0));
    b.pass(&mut s, &p, table(), 0, none);

    // Every mapping on a list of ours; the title's lists byte for byte as they were.
    for (m, title) in [(m1, shared), (m2, shared), (m3, combo), (m4, axis)] {
        assert_ne!(s.get64(m + 0x10), title);
    }
    assert_ne!(
        s.get64(m1 + 0x10),
        s.get64(m2 + 0x10),
        "one list per mapping"
    );
    for l in [shared, combo, axis] {
        let r = s.at(l, 16);
        assert_eq!(s.mem[r.clone()], before[r]);
        let e = s.get64(l + 8);
        let r = s.at(e, 24);
        assert_eq!(s.mem[r.clone()], before[r]);
    }
    assert_eq!(s.entries(m1), [[0x20, NONE, 0x11], [0x20, NONE, 0x22]]);
    assert_eq!(s.entries(m2), [[0x20, NONE, 0x11], [0x20, NONE, 0x22]]);
    // The combo's second entry has the spare key (held with the first by a key: alias).
    assert_eq!(s.entries(m3), [[0x14, NONE, 0], [0x7D, NONE, 0]]);
    // Halves in the order the file names them; 1 = the negative half.
    assert_eq!(
        s.entries(m4),
        [[0x44, NONE, 0x0500_0000], [0x41, NONE, 0x0500_0001]]
    );
    // A list of ours: {count, count, its entries right after the head}.
    let l = s.get64(m3 + 0x10);
    assert_eq!(
        (s.get32(l), s.get32(l + 4), s.get64(l + 8)),
        (2, 2, l + 0x10)
    );
    assert_eq!((s.attached.clone(), s.dirty, s.allocs), (vec![3], 1, 4));
    assert!(b.live() && b.keyboard() == Some(3));
    assert_eq!(
        b.notes(),
        [Note::Keyboard(3), Note::Bound { fresh: 4, again: 0 }]
    );
    assert!(!b.due(PASS_MS - 1) && b.due(PASS_MS));

    // The next pass: nothing new (every mapping holds a list of ours).
    b.pass(&mut s, &p, table(), PASS_MS, none);
    assert_eq!((s.allocs, s.dirty), (4, 1));
    assert!(b.notes().is_empty());
    // The title rebuilds JUMP's first mapping on its own list again: bound again.
    s.put64(m1 + 0x10, shared);
    b.pass(&mut s, &p, table(), 2 * PASS_MS, none);
    assert_eq!((s.allocs, s.dirty, s.attached.len()), (5, 2, 1));
    assert_eq!(b.notes(), [Note::Bound { fresh: 0, again: 1 }]);
    assert_eq!(s.entries(m1)[0], [0x20, NONE, 0x11]);
}

#[test]
fn what_does_not_fit_is_left_alone_and_said_once() {
    let mut s = Synth::new();
    let two = s.list(&[[0x3011, NONE, 1], [0x3011, NONE, 0]]);
    let five = s.list(&[[0x3000, NONE, 0]; 5]);
    let m_axis = s.mapping(0, two, 1);
    let m_five = s.mapping(0, five, 2);
    let odd = s.mapping(0, two, 3);
    s.put64(odd, BASE + 0x1234);
    s.action(0, &[m_axis]);
    s.action(1, &[m_five, odd, 0, 0x7]);
    let p = plan(
        &[("MOVE_LR-", "A"), ("JUMP", "Space"), ("SPRINT", "LShift")],
        &["MOVE_LR", "JUMP", "SPRINT"],
    );
    let before = s.mem.clone();
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    // One half for a list of two, a list longer than ours can be, an
    // unknown class, null and odd pointers, an action with no mapping.
    assert_eq!(s.mem, before);
    assert_eq!((s.allocs, s.dirty, s.attached.len()), (0, 0, 0));
    assert_eq!(
        b.notes(),
        [
            Note::OddMapping(1),
            Note::NoMapping(2),
            Note::AxisCount {
                id: 0,
                halves: 1,
                count: 2
            },
        ]
    );
    assert!(!b.live());
    b.pass(&mut s, &p, table(), PASS_MS, none);
    assert!(b.notes().is_empty(), "said once: {:?}", b.notes());
}

#[test]
fn a_bad_layout_refuses_once_and_leaves_the_mapper_untouched() {
    for (why, set) in [
        (Refusal::MapperClass, 0),
        (Refusal::KeyboardClass, 1),
        (Refusal::Memory, 2),
        (Refusal::Keyboard, 3),
    ] {
        let mut s = Synth::new();
        let l = s.list(&[[0x3006, NONE, 0]]);
        let m = s.mapping(0, l, 1);
        s.action(0, &[m]);
        match set {
            0 | 1 => s.layout = Err(why),
            2 => s.unusable = true,
            _ => s.keyboard = 32,
        }
        let before = s.mem.clone();
        let p = plan(&[("JUMP", "Space")], &["JUMP"]);
        let mut b = Binder::new();
        b.pass(&mut s, &p, table(), 0, |_| {
            panic!("no hidden mapping is taken")
        });
        assert_eq!(s.mem, before, "{why:?}");
        assert_eq!((s.allocs, s.dirty), (0, 0), "{why:?}");
        assert!(s.attached.is_empty(), "{why:?}");
        assert_eq!(b.notes().last(), Some(&Note::Refused(why)));
        assert!(!b.live() && !b.due(PASS_MS * 10));
        // Refused for good: no more passes.
        b.pass(&mut s, &p, table(), PASS_MS * 10, none);
        assert!(b.notes().is_empty() && s.mem == before);
    }
}

#[test]
fn nothing_happens_while_the_mapper_has_a_rebind_pending() {
    let mut s = Synth::new();
    let l = s.list(&[[0x3006, NONE, 0]]);
    let m = s.mapping(0, l, 1);
    s.action(0, &[m]);
    let hidden_list = s.list(&[[0x3008, NONE, 0]]);
    let hidden = s.mapping(0, hidden_list, 0x0002_02B5);
    let wheel = s.owner(&[hidden]);
    let p = plan(
        &[("JUMP", "Space"), ("OPEN_WHEEL_MENU", "Tab")],
        &["JUMP", "OPEN_WHEEL_MENU"],
    );
    s.rebinding = true;
    let before = s.mem.clone();
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, |_| {
        panic!("caught mappings stay for the next pass")
    });
    assert_eq!(s.mem, before);
    assert!(s.attached.is_empty() && b.notes().is_empty() && b.due(PASS_MS));
    s.rebinding = false;
    b.pass(&mut s, &p, table(), PASS_MS, |out| {
        out[0] = (hidden, wheel);
        1
    });
    assert_eq!(s.entries(m), [[0x20, NONE, 0]]);
    // The weapon wheel's hidden LB-only mapping: its native key.
    assert_eq!(s.entries(hidden), [[0x09, NONE, 0]]);
    assert!(b.notes().contains(&Note::Hidden {
        binding: 0x0002_02B5,
        key: 0x09
    }));
}

#[test]
fn hidden_mappings_go_to_the_key_their_binding_or_sources_name() {
    let ps = table().pad_sources;
    let p = plan(
        &[
            ("PHONE", "N"),
            ("OPEN_WHEEL_MENU", "Tab"),
            ("SPECIAL_ABILITY", "CapsLock"),
        ],
        &["PHONE", "OPEN_WHEEL_MENU", "SPECIAL_ABILITY"],
    );
    let phone = table()
        .hidden_by_binding
        .iter()
        .find(|(_, a)| *a == "PHONE")
        .unwrap()
        .0;
    let w = table()
        .keypad_by_binding
        .iter()
        .find(|(_, k)| *k == u16::from(b'W'))
        .unwrap()
        .0;
    // By binding first, whatever the sources.
    assert_eq!(p.hidden_key(phone, &[ps.up], &ps), Some(0x4E));
    assert_eq!(p.hidden_key(w, &[ps.up], &ps), Some(u16::from(b'W')));
    // Then by sources.
    assert_eq!(p.hidden_key(9, &[ps.lb], &ps), Some(0x09));
    assert_eq!(p.hidden_key(9, &[ps.l3, ps.r3], &ps), Some(0x14));
    assert_eq!(p.hidden_key(9, &[ps.l3], &ps), None);
    assert_eq!(p.hidden_key(9, &[ps.left, ps.left], &ps), Some(RADIO_KEY));
    assert_eq!(p.hidden_key(9, &[ps.up], &ps), Some(0x26));
    assert_eq!(p.hidden_key(9, &[ps.down], &ps), Some(0x28));
    assert_eq!(p.hidden_key(9, &[ps.right], &ps), Some(0x27));
    assert_eq!(p.hidden_key(9, &[ps.up, ps.down], &ps), None);
    assert_eq!(p.hidden_key(9, &[], &ps), None);
    // No native key for the wheel: its mappings are left alone.
    let bare = plan(&[], &[]);
    assert_eq!(bare.hidden_key(9, &[ps.lb], &ps), None);
    assert_eq!(bare.hidden_key(phone, &[ps.up], &ps), Some(0x26));
}

#[test]
fn a_hidden_mapping_is_looked_at_once_per_list_and_never_one_of_ours() {
    let mut s = Synth::new();
    let ps = table().pad_sources;
    let up = s.list(&[[ps.up, NONE, 7]]);
    let mixed = s.list(&[[ps.up, NONE, 0], [ps.down, NONE, 0]]);
    let m_up = s.mapping(0, up, 5);
    let m_mixed = s.mapping(0, mixed, 6);
    let a = s.owner(&[m_up, m_mixed]);
    let p = plan(&[], &[]);
    let mut b = Binder::new();
    let both = |out: &mut [Caught; HIDDEN_MAX]| {
        out[0] = (m_up, a);
        out[1] = (m_mixed, a);
        out[2] = (0x8, a);
        3
    };
    b.pass(&mut s, &p, table(), 0, both);
    assert_eq!(s.entries(m_up), [[0x26, NONE, 7]]);
    assert_eq!(s.get64(m_mixed + 0x10), mixed);
    assert_eq!(
        b.notes(),
        [
            Note::Keyboard(3),
            Note::Hidden {
                binding: 5,
                key: 0x26
            },
            Note::Hidden { binding: 6, key: 0 }
        ]
    );
    assert_eq!(s.dirty, 1);
    // Caught again: ours is passed by, the mixed one was seen.
    b.pass(&mut s, &p, table(), PASS_MS, both);
    assert!(b.notes().is_empty() && s.allocs == 1 && s.dirty == 1);
}

#[test]
fn a_hidden_write_before_an_unreadable_mapping_is_still_told() {
    let mut s = Synth::new();
    let ps = table().pad_sources;
    let up = s.list(&[[ps.up, NONE, 7]]);
    let m_up = s.mapping(0, up, 5);
    // A caught mapping whose list pointer has no memory behind it.
    let m_bad = s.mapping(0, HEAP + 0x10_0000, 6);
    let a = s.owner(&[m_up, m_bad]);
    let p = Plan {
        pad_turn: PadTurn::On,
        ..plan(&[], &[])
    };
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, |out| {
        out[0] = (m_up, a);
        out[1] = (m_bad, a);
        2
    });
    assert_eq!(s.entries(m_up), [[0x26, NONE, 7]]);
    assert!(b.notes().contains(&Note::PassSkipped));
    // The routing and the title's prompts hear of the one that was written.
    assert_eq!((s.dirty, s.told), (1, 1));
}

#[test]
fn a_mapping_no_longer_its_actions_is_never_written() {
    let ps = table().pad_sources;
    let p = plan(&[("JUMP", "Space")], &["JUMP"]);
    // Hidden: caught, then the title rebuilt its action (a new mapping in
    // its place) or dropped the action itself before the pass.
    let mut s = Synth::new();
    let up = s.list(&[[ps.up, NONE, 0]]);
    let (stale, gone) = (s.mapping(0, up, 5), s.mapping(0, up, 6));
    let a = s.owner(&[stale]);
    let other = s.mapping(0, up, 7);
    s.put64(s.get64(a + 8), other);
    let dropped = s.owner(&[gone]);
    s.actions.retain(|&(_, x)| x != dropped);
    let before = s.mem.clone();
    let mut b = Binder::new();
    b.pass(&mut s, &plan(&[], &[]), table(), 0, |out| {
        out[0] = (stale, a);
        out[1] = (gone, dropped);
        2
    });
    assert_eq!((s.mem.clone(), s.allocs), (before, 0));
    assert!(b.notes().is_empty(), "{:?}", b.notes());

    // Between the reads and the write (the title ran meanwhile): the
    // mapping left its action, changed class, or got another list.
    let l = &table().layout;
    for case in 0..3 {
        let mut s = Synth::new();
        let list = s.list(&[[0x3006, NONE, 0]]);
        let m = s.mapping(0, list, 1);
        let a = s.action(0, &[m]);
        let fresh = s.mapping(0, list, 1);
        let other = s.list(&[[0x3006, NONE, 0]]);
        s.on_alloc = vec![match case {
            0 => (s.get64(a + l.action_mappings + l.list_entries), fresh),
            1 => (m, BASE + 0x1234),
            _ => (m + l.mapping_sources, other),
        }];
        let mut b = Binder::new();
        b.pass(&mut s, &p, table(), 0, none);
        assert_eq!(s.allocs, 1, "case {case}");
        assert!(
            s.get64(m + l.mapping_sources) == [list, list, other][case],
            "case {case}: not written"
        );
        assert!(!b.live(), "case {case}");
    }
}

#[test]
fn an_unreadable_pointer_skips_the_pass_instead_of_faulting() {
    let mut s = Synth::new();
    let l = s.list(&[[0x3006, NONE, 0]]);
    let m = s.mapping(0, l, 1);
    // A mapping pointer the checks pass that no memory is behind; then
    // a list pointer into nothing.
    let nowhere = HEAP + 0x10_0000;
    s.action(0, &[nowhere, m]);
    let p = plan(&[("JUMP", "Space")], &["JUMP"]);
    let before = s.mem.clone();
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, |_| {
        panic!("no hidden mapping on a skipped pass")
    });
    assert_eq!((s.mem.clone(), s.allocs, s.attached.len()), (before, 0, 0));
    assert_eq!(b.notes(), [Note::PassSkipped]);
    assert!(!b.live() && !b.gave_up() && b.due(PASS_MS));

    let mut s = Synth::new();
    let m = s.mapping(0, nowhere, 1);
    s.action(0, &[m]);
    let before = s.mem.clone();
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    assert_eq!((s.mem.clone(), s.allocs), (before, 0));
    assert_eq!(b.notes(), [Note::PassSkipped]);
}

#[test]
fn out_of_lists_native_binding_ends_and_the_stand_in_keys_return() {
    let mut s = Synth::new();
    let list = s.list(&[[0x3006, NONE, 0]]);
    let m = s.mapping(0, list, 1);
    s.action(0, &[m]);
    let p = plan(&[("JUMP", "Space")], &["JUMP"]);
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    assert!(b.live() && !b.gave_up());
    // Rebuilt until the lists of ours run out (made as the title rebuilds).
    let ours = s.get64(m + 0x10);
    b.ours = (0..OURS_MAX - 1).map(|i| 0x1000 + 16 * i).collect();
    b.ours.push(ours);
    s.put64(m + 0x10, list);
    let before = s.mem.clone();
    b.pass(&mut s, &p, table(), PASS_MS, |_| panic!("binding is over"));
    assert_eq!((s.mem.clone(), s.allocs, s.dirty), (before.clone(), 1, 1));
    assert_eq!(b.notes(), [Note::ListsFull]);
    // Not live (tick hands the stand-in keys back), given up (prompts
    // show the pad's), and no pass again; the keyboard stays attached.
    assert!(!b.live() && b.gave_up() && !b.due(PASS_MS * 10));
    assert_eq!(b.keyboard(), Some(3));
    b.pass(&mut s, &p, table(), PASS_MS * 10, none);
    assert!(b.notes().is_empty() && s.mem == before);
}

#[test]
fn a_key_event_is_the_code_on_the_device_down_or_up() {
    let l = &table().layout;
    let down = key_event(3, 0x26, true, l);
    assert_eq!(
        (down.packed, down.flags, down.zero, down.value),
        (0x2603, 7, 0, 1.0)
    );
    let up = key_event(31, 0x01, false, l);
    assert_eq!(
        (up.packed, up.flags, up.zero, up.value),
        (0x011F, 11, 0, 0.0)
    );
    assert_eq!(size_of::<KeyEvent>(), 16);
}

#[path = "bind_keep_tests.rs"]
mod keep;

#[path = "bind_turn_tests.rs"]
mod turn;
