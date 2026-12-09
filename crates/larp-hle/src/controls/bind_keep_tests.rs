//! `keep_pad` against the synthetic mapper of `super` (the binding pass's
//! tests): the first mapping stays the title's, the others get the key, and
//! off it is the pass as it was.

use super::*;

fn keep(keybind: &[(&str, &str)], ids: &[&str]) -> Plan {
    Plan {
        keep_pad: true,
        ..plan(keybind, ids)
    }
}

/// JUMP with a pad-A mapping, a second (plain) one and a third of an
/// unknown class; SPRINT with one mapping. Returns (first, second, odd,
/// single) and their lists.
fn scheme(s: &mut Synth) -> ([usize; 4], [usize; 2]) {
    let pad_a = s.list(&[[0x3006, NONE, 0x11]]);
    let pad_x = s.list(&[[0x3007, NONE, 0x22], [0x3007, NONE, 0x33]]);
    let first = s.mapping(0, pad_a, 0x100);
    let second = s.mapping(0, pad_x, 0x101);
    let odd = s.mapping(1, pad_x, 0x102);
    s.put64(odd, BASE + 0x1234);
    s.action(0, &[first, second, odd]);
    let single = s.mapping(2, pad_a, 0x103);
    s.action(1, &[single]);
    ([first, second, odd, single], [pad_a, pad_x])
}

#[test]
fn off_the_pass_writes_the_lists_it_always_did_byte_for_byte() {
    let p = plan(
        &[("JUMP", "Space"), ("SPRINT", "LShift")],
        &["JUMP", "SPRINT"],
    );
    assert!(!p.keep_pad, "off by default");
    let mut s = Synth::new();
    let (maps, _) = scheme(&mut s);
    // What the pass has always written, by hand: a list of the same length
    // per mapping of a known class, in the actions' order, from the
    // allocator ({count, count, entries right after the head}, then each
    // entry {key, no second key, its mode}), and the mapping pointed at it.
    let mut want = Synth::new();
    let (wmaps, _) = scheme(&mut want);
    for (m, entries) in [
        (wmaps[0], vec![[0x20, NONE, 0x11]]),
        (wmaps[1], vec![[0x20, NONE, 0x22], [0x20, NONE, 0x33]]),
        (wmaps[3], vec![[0xA0, NONE, 0x11]]),
    ] {
        let list = want.raw(0x10 + 12 * entries.len() + 4);
        want.put32(list, entries.len() as u32);
        want.put32(list + 4, entries.len() as u32);
        want.put64(list + 8, list + 0x10);
        for (i, e) in entries.iter().enumerate() {
            for (j, v) in e.iter().enumerate() {
                want.put32(list + 0x10 + 12 * i + 4 * j, *v);
            }
        }
        want.put64(m + 0x10, list);
    }
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    assert_eq!(maps, wmaps);
    assert!(s.mem == want.mem, "the memory differs from the pass's own");
    assert_eq!(
        b.notes(),
        [
            Note::Keyboard(3),
            Note::OddMapping(0),
            Note::Bound { fresh: 3, again: 0 }
        ]
    );
}

#[test]
fn on_the_first_mapping_keeps_its_pad_source_and_the_next_one_takes_the_key() {
    let p = keep(
        &[("JUMP", "Space"), ("SPRINT", "LShift")],
        &["JUMP", "SPRINT"],
    );
    let mut s = Synth::new();
    let ([first, second, odd, single], [pad_a, pad_x]) = scheme(&mut s);
    let before = s.mem.clone();
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    // The first mapping and its list, byte for byte as the title made them.
    for (at, len) in [(first, 0x60), (pad_a, 16), (s.get64(pad_a + 8), 12)] {
        let r = s.at(at, len);
        assert_eq!(s.mem[r.clone()], before[r], "{at:#x}");
    }
    assert_eq!(s.get64(first + 0x10), pad_a);
    // The second: a list of ours of the same length, every entry the key.
    assert_eq!(s.entries(second), [[0x20, NONE, 0x22], [0x20, NONE, 0x33]]);
    let l = s.get64(second + 0x10);
    assert_eq!(
        (s.get32(l), s.get32(l + 4), s.get64(l + 8)),
        (2, 2, l + 0x10)
    );
    // The unknown class: left alone. The title's shared list: untouched.
    assert_eq!(s.get64(odd + 0x10), pad_x);
    let r = s.at(s.get64(pad_x + 8), 24);
    assert_eq!(s.mem[r.clone()], before[r]);
    // SPRINT has one mapping: replaced as before, and said once.
    assert_eq!(s.entries(single), [[0xA0, NONE, 0x11]]);
    assert_eq!(
        b.notes(),
        [
            Note::Keyboard(3),
            Note::OddMapping(0),
            Note::PadReplaced(1),
            Note::Bound { fresh: 2, again: 0 }
        ]
    );
    assert!(b.live());
    // The next pass: nothing new, nothing said again (the first mapping is
    // still kept: the second holds a list of ours).
    b.pass(&mut s, &p, table(), PASS_MS, none);
    assert!(b.notes().is_empty(), "{:?}", b.notes());
    assert_eq!(s.get64(first + 0x10), pad_a);
    // The title rebuilds JUMP's second mapping: bound again, the first kept.
    s.put64(second + 0x10, pad_x);
    b.pass(&mut s, &p, table(), 2 * PASS_MS, none);
    assert_eq!(b.notes(), [Note::Bound { fresh: 0, again: 1 }]);
    assert_eq!(s.get64(first + 0x10), pad_a);
}

#[test]
fn on_with_no_other_mapping_that_can_take_the_key_the_first_is_replaced() {
    // JUMP: the second is of an unknown class, or its list is too long; an
    // axis whose second list has a length its halves do not fill; a
    // mapping array with a hole (its first slot is not known to be first).
    for case in 0..4 {
        let mut s = Synth::new();
        let two = s.list(&[[0x3011, NONE, 1], [0x3011, NONE, 0]]);
        let one = s.list(&[[0x3006, NONE, 0]]);
        let five = s.list(&[[0x3000, NONE, 0]; 5]);
        let first = s.mapping(0, if case == 2 { two } else { one }, 1);
        let second = match case {
            0 => {
                let m = s.mapping(0, one, 2);
                s.put64(m, BASE + 0x1234);
                m
            }
            1 => s.mapping(0, five, 2),
            2 => s.mapping(0, one, 2),
            _ => s.mapping(0, one, 2),
        };
        let p = if case == 2 {
            keep(&[("MOVE_LR-", "A"), ("MOVE_LR+", "D")], &["MOVE_LR"])
        } else {
            keep(&[("JUMP", "Space")], &["JUMP"])
        };
        if case == 3 {
            s.action(0, &[0, first, second]);
        } else {
            s.action(0, &[first, second]);
        }
        let mut b = Binder::new();
        b.pass(&mut s, &p, table(), 0, none);
        assert!(
            b.notes().contains(&Note::PadReplaced(0)),
            "case {case}: {:?}",
            b.notes()
        );
        assert_ne!(
            s.get64(first + 0x10),
            [one, one, two, one][case],
            "case {case}: replaced"
        );
        if case == 3 {
            // Every mapping holds the key, as with keep_pad off.
            assert_eq!(s.entries(second), [[0x20, NONE, 0]], "case {case}");
        }
        b.pass(&mut s, &p, table(), PASS_MS, none);
        assert!(
            !b.notes().contains(&Note::PadReplaced(0)),
            "case {case}: said once"
        );
    }
}

#[test]
fn on_a_mapping_that_became_the_first_before_the_write_is_not_written() {
    // Between the reads and the write the title rebuilt JUMP's array with
    // the second mapping first: it is the prompt's now, so it stays.
    let l = &table().layout;
    let mut s = Synth::new();
    let pad_a = s.list(&[[0x3006, NONE, 0]]);
    let pad_x = s.list(&[[0x3007, NONE, 0]]);
    let first = s.mapping(0, pad_a, 1);
    let second = s.mapping(0, pad_x, 2);
    let a = s.action(0, &[first, second]);
    let array = s.get64(a + l.action_mappings + l.list_entries);
    s.on_alloc = vec![(array, second), (array + 8, first)];
    let p = keep(&[("JUMP", "Space")], &["JUMP"]);
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    assert_eq!(s.allocs, 1);
    assert_eq!(
        (s.get64(first + 0x10), s.get64(second + 0x10)),
        (pad_a, pad_x),
        "nothing written"
    );
    assert!(!b.live());
    // The next pass keeps the new first and binds the other.
    b.pass(&mut s, &p, table(), PASS_MS, none);
    assert_eq!(s.get64(second + 0x10), pad_x);
    assert_eq!(s.entries(first), [[0x20, NONE, 0]]);
    assert!(b.live());
}

#[test]
fn on_out_of_lists_native_binding_still_ends_and_the_first_mapping_is_untouched() {
    let mut s = Synth::new();
    let pad_a = s.list(&[[0x3006, NONE, 0]]);
    let pad_x = s.list(&[[0x3007, NONE, 0]]);
    let first = s.mapping(0, pad_a, 1);
    let second = s.mapping(0, pad_x, 2);
    s.action(0, &[first, second]);
    let p = keep(&[("JUMP", "Space")], &["JUMP"]);
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    assert!(b.live());
    let ours = s.get64(second + 0x10);
    b.ours = (0..OURS_MAX - 1).map(|i| 0x1000 + 16 * i).collect();
    b.ours.push(ours);
    s.put64(second + 0x10, pad_x);
    let before = s.mem.clone();
    b.pass(&mut s, &p, table(), PASS_MS, |_| panic!("binding is over"));
    assert_eq!(s.mem, before);
    assert_eq!(b.notes(), [Note::ListsFull]);
    assert!(!b.live() && b.gave_up());
    assert_eq!(s.get64(first + 0x10), pad_a);
}
