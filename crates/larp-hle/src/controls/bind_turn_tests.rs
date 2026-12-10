//! A controller's turn against the synthetic mapper of `super` (the binding
//! pass's tests): the bound mappings go back on the title's lists while a
//! controller is in use, and on the lists of ours they had afterwards.

use super::*;

/// JUMP with two mappings (pad A, one entry; pad X, two) and SPRINT with
/// one on pad A's list. Returns the mappings and the two lists.
fn scheme(s: &mut Synth) -> ([usize; 3], [usize; 2]) {
    let pad_a = s.list(&[[0x3006, NONE, 0x11]]);
    let pad_x = s.list(&[[0x3007, NONE, 0x22], [0x3007, NONE, 0x33]]);
    let first = s.mapping(0, pad_a, 0x100);
    let second = s.mapping(0, pad_x, 0x101);
    s.action(0, &[first, second]);
    let single = s.mapping(2, pad_a, 0x103);
    s.action(1, &[single]);
    ([first, second, single], [pad_a, pad_x])
}

fn keys() -> Plan {
    plan(
        &[("JUMP", "Space"), ("SPRINT", "LShift")],
        &["JUMP", "SPRINT"],
    )
}

fn lists(s: &Synth, maps: &[usize; 3]) -> [usize; 3] {
    maps.map(|m| s.get64(m + 0x10))
}

#[test]
fn a_controllers_turn_puts_the_titles_lists_back_and_the_keys_take_theirs_again() {
    let p = keys();
    let mut s = Synth::new();
    let (maps, [pad_a, pad_x]) = scheme(&mut s);
    let title = [pad_a, pad_x, pad_a];
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    let ours = lists(&s, &maps);
    assert!(ours.iter().zip(title).all(|(o, t)| *o != t));
    // A bind tells the title (this plan has pad_turn off: so does it then).
    assert_eq!((s.allocs, s.dirty, s.told), (3, 1, 1));

    // A controller is used: the pass is due at once, and every mapping is
    // on the title's list again (the pad's buttons drive the actions). The
    // title is told, so it files its prompts under the buttons.
    b.set_pad_turn(true);
    assert!(b.due(1));
    b.pass(&mut s, &p, table(), 1, none);
    assert_eq!(lists(&s, &maps), title);
    assert_eq!(b.notes(), [Note::Turn { pad: true, n: 3 }]);
    assert_eq!((s.allocs, s.dirty, s.told), (3, 2, 2));
    // Its turn lasts: nothing is bound, and native input stays live.
    b.set_pad_turn(true);
    assert!(!b.due(2));
    b.pass(&mut s, &p, table(), 1 + PASS_MS, none);
    assert_eq!(lists(&s, &maps), title);
    assert!(b.notes().is_empty() && b.live());
    assert_eq!((s.allocs, s.dirty, s.told), (3, 2, 2));

    // Keys and mouse again: each mapping on the list of ours it had, none made.
    b.set_pad_turn(false);
    assert!(b.due(2 + PASS_MS));
    b.pass(&mut s, &p, table(), 2 + PASS_MS, none);
    assert_eq!(lists(&s, &maps), ours);
    assert_eq!(b.notes(), [Note::Turn { pad: false, n: 3 }]);
    assert_eq!((s.allocs, s.dirty, s.told), (3, 3, 3));
    assert_eq!(s.entries(maps[1]), [[0x20, NONE, 0x22], [0x20, NONE, 0x33]]);
}

#[test]
fn a_controller_in_use_from_the_start_keeps_the_titles_lists_until_a_key() {
    let p = keys();
    let mut s = Synth::new();
    let (maps, [pad_a, pad_x]) = scheme(&mut s);
    let mut b = Binder::new();
    b.set_pad_turn(true);
    b.pass(&mut s, &p, table(), 0, none);
    assert_eq!(lists(&s, &maps), [pad_a, pad_x, pad_a]);
    assert!(b.notes().is_empty() && !b.live());
    assert_eq!((s.allocs, s.dirty, s.attached.len()), (0, 0, 0));
    b.set_pad_turn(false);
    b.pass(&mut s, &p, table(), 1, none);
    assert!(b.live());
    assert_eq!(
        b.notes(),
        [Note::Keyboard(3), Note::Bound { fresh: 3, again: 0 }]
    );
}

#[test]
fn a_mapping_the_title_changed_meanwhile_is_not_swapped() {
    let p = keys();
    let mut s = Synth::new();
    let (maps, [_, pad_x]) = scheme(&mut s);
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    let ours = lists(&s, &maps);
    // The title rebuilt JUMP's first mapping on another list, and SPRINT
    // no longer lists its mapping: neither is written for the controller.
    let other = s.list(&[[0x3008, NONE, 0x44]]);
    s.put64(maps[0] + 0x10, other);
    let sprint = s.actions[1].1;
    s.put32(sprint + 4, 0);
    b.set_pad_turn(true);
    b.pass(&mut s, &p, table(), 1, none);
    assert_eq!(lists(&s, &maps), [other, pad_x, ours[2]]);
    assert_eq!(b.notes(), [Note::Turn { pad: true, n: 1 }]);

    // Back to the keys with the title's list now of another length (a
    // rebuilt preset at the same address): the list of ours made for the
    // old length is not put on it; the pass makes one of the new length.
    let e = s.get64(pad_x + 8);
    s.put32(pad_x + 4, 1);
    b.set_pad_turn(false);
    b.pass(&mut s, &p, table(), 2, none);
    let now = lists(&s, &maps);
    assert!(now[1] != ours[1] && now[1] != pad_x);
    assert_eq!(s.entries(maps[1]), [[0x20, NONE, 0x22]]);
    assert_eq!(s.get64(pad_x + 8), e, "the title's list is only read");
    // JUMP's first mapping, on the title's other list, is bound as any is.
    assert_eq!(s.entries(maps[0]), [[0x20, NONE, 0x44]]);
    assert_eq!(
        b.notes(),
        [Note::NoMapping(1), Note::Bound { fresh: 0, again: 2 }]
    );
}

#[test]
fn a_mapping_bound_again_has_one_entry_and_its_stale_one_is_never_applied() {
    let p = keys();
    let mut s = Synth::new();
    let (maps, [pad_a, _]) = scheme(&mut s);
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    let first = s.get64(maps[0] + 0x10);
    // The title gives JUMP's first mapping a new list: the pass binds it
    // again, and the mapping's entry is the new one only.
    let other = s.list(&[[0x3008, NONE, 0x44]]);
    s.put64(maps[0] + 0x10, other);
    b.pass(&mut s, &p, table(), PASS_MS, none);
    let again = s.get64(maps[0] + 0x10);
    assert!(again != other && again != first);
    assert_eq!(b.lent.iter().filter(|e| e.map == maps[0]).count(), 1);
    assert_eq!(b.lent.len(), 3);
    // A controller's turn puts the title's new list back, not the old one.
    b.set_pad_turn(true);
    b.pass(&mut s, &p, table(), 2 * PASS_MS, none);
    assert_eq!(s.get64(maps[0] + 0x10), other);
    // The old list is on it again (an address reused): the keys' turn does
    // not put the list of ours made from it back (the stale entry is gone).
    s.put64(maps[0] + 0x10, pad_a);
    b.set_pad_turn(false);
    b.pass(&mut s, &p, table(), 3 * PASS_MS, none);
    b.pass(&mut s, &p, table(), 4 * PASS_MS, none);
    assert!(s.get64(maps[0] + 0x10) != first);
}

#[test]
fn a_turn_cut_short_by_an_unreadable_mapper_is_finished_by_the_next_pass() {
    let p = keys();
    let mut s = Synth::new();
    let (maps, [pad_a, pad_x]) = scheme(&mut s);
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    let ours = lists(&s, &maps);
    // SPRINT's mapping array can't be read: JUMP's two go back, then the
    // pass stops.
    let sprint = s.actions[1].1;
    let array = s.get64(sprint + 8);
    s.put64(sprint + 8, 0x7000_0000);
    b.set_pad_turn(true);
    b.pass(&mut s, &p, table(), 1, none);
    assert_eq!(lists(&s, &maps), [pad_a, pad_x, ours[2]]);
    assert_eq!(
        b.notes(),
        [Note::Turn { pad: true, n: 2 }, Note::PassSkipped]
    );
    s.put64(sprint + 8, array);
    b.pass(&mut s, &p, table(), 1 + PASS_MS, none);
    assert_eq!(lists(&s, &maps), [pad_a, pad_x, pad_a]);
    assert_eq!(b.notes(), [Note::Turn { pad: true, n: 1 }]);
}

#[test]
fn keep_pad_a_mapping_that_became_its_actions_first_stays_the_titles() {
    let p = Plan {
        keep_pad: true,
        ..keys()
    };
    let mut s = Synth::new();
    let (maps, [pad_a, pad_x]) = scheme(&mut s);
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    // JUMP's first mapping is kept; its second and SPRINT's only one are ours.
    let ours = lists(&s, &maps);
    assert_eq!(ours[0], pad_a);
    b.set_pad_turn(true);
    b.pass(&mut s, &p, table(), 1, none);
    assert_eq!(lists(&s, &maps), [pad_a, pad_x, pad_a]);
    // The title reorders JUMP's mappings: the second is the first now, and
    // keeps its controller source when the keys are back.
    let jump = s.actions[0].1;
    let array = s.get64(jump + 8);
    s.put64(array, maps[1]);
    s.put64(array + 8, maps[0]);
    b.set_pad_turn(false);
    b.pass(&mut s, &p, table(), 2, none);
    let now = lists(&s, &maps);
    assert_eq!((now[1], now[2]), (pad_x, ours[2]));
}

#[test]
fn slow_hands_one_mapping_over_a_pass_and_names_each() {
    let p = Plan {
        pad_turn: PadTurn::Slow,
        ..keys()
    };
    let mut s = Synth::new();
    let (maps, [pad_a, pad_x]) = scheme(&mut s);
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    let ours = lists(&s, &maps);
    b.set_pad_turn(true);
    b.pass(&mut s, &p, table(), 1, none);
    assert_eq!(lists(&s, &maps), [pad_a, ours[1], ours[2]]);
    assert_eq!(b.notes(), [Note::TurnStep { at: 0, id: 0 }]);
    // With pad_turn on, the bind told the title too, and each step does.
    assert_eq!((s.dirty, s.told), (2, 2));
    // The next is due a pass later, not before.
    assert!(!b.due(2) && b.due(1 + PASS_MS));
    b.pass(&mut s, &p, table(), 1 + PASS_MS, none);
    assert_eq!(lists(&s, &maps), [pad_a, pad_x, ours[2]]);
    assert_eq!(b.notes(), [Note::TurnStep { at: 1, id: 0 }]);
    b.pass(&mut s, &p, table(), 1 + 2 * PASS_MS, none);
    assert_eq!(lists(&s, &maps), [pad_a, pad_x, pad_a]);
    assert_eq!(b.notes(), [Note::TurnStep { at: 2, id: 1 }]);
    // All over: nothing more is written or marked.
    b.pass(&mut s, &p, table(), 1 + 3 * PASS_MS, none);
    assert!(b.notes().is_empty());
    assert_eq!((s.allocs, s.dirty), (3, 4));
    // The keys take all of theirs back at once.
    b.set_pad_turn(false);
    b.pass(&mut s, &p, table(), 2 + 3 * PASS_MS, none);
    assert_eq!(lists(&s, &maps), ours);
    assert_eq!(b.notes(), [Note::Turn { pad: false, n: 3 }]);
}

#[test]
fn slow_cut_short_by_the_keys_gives_back_only_what_went_over() {
    let p = Plan {
        pad_turn: PadTurn::Slow,
        ..keys()
    };
    let mut s = Synth::new();
    let (maps, [pad_a, _]) = scheme(&mut s);
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    let ours = lists(&s, &maps);
    b.set_pad_turn(true);
    b.pass(&mut s, &p, table(), 1, none);
    assert_eq!(lists(&s, &maps), [pad_a, ours[1], ours[2]]);
    b.set_pad_turn(false);
    b.pass(&mut s, &p, table(), 2, none);
    assert_eq!(lists(&s, &maps), ours);
    assert_eq!(b.notes(), [Note::Turn { pad: false, n: 1 }]);
}

#[test]
fn an_action_pad_turn_except_names_stays_on_its_key() {
    let mut p = keys();
    p.turn_except = vec![0];
    let mut s = Synth::new();
    let (maps, [pad_a, _]) = scheme(&mut s);
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    let ours = lists(&s, &maps);
    b.set_pad_turn(true);
    b.pass(&mut s, &p, table(), 1, none);
    // JUMP (action 0) keeps its two lists of ours; SPRINT goes back.
    assert_eq!(lists(&s, &maps), [ours[0], ours[1], pad_a]);
    assert_eq!(b.notes(), [Note::Turn { pad: true, n: 1 }]);
    b.set_pad_turn(false);
    b.pass(&mut s, &p, table(), 2, none);
    assert_eq!(lists(&s, &maps), ours);
}

#[test]
fn mappings_caught_in_a_controllers_turn_are_dropped_and_caught_again_for_the_keys() {
    // Every action left on its key: nothing changes hands either way.
    let mut p = keys();
    p.turn_except = vec![0, 1];
    let mut s = Synth::new();
    let (maps, _) = scheme(&mut s);
    let mut b = Binder::new();
    b.pass(&mut s, &p, table(), 0, none);
    let ours = lists(&s, &maps);
    let jump = s.actions[0].1;
    let taken = std::cell::Cell::new(0);
    let one = |out: &mut [Caught; HIDDEN_MAX]| {
        taken.set(taken.get() + 1);
        out[0] = (maps[0], jump);
        1
    };
    // A controller's turn takes what the walk caught and leaves it alone.
    b.set_pad_turn(true);
    b.pass(&mut s, &p, table(), 1, one);
    b.pass(&mut s, &p, table(), 1 + PASS_MS, one);
    assert_eq!((taken.get(), s.dirty, s.allocs), (2, 1, 3));
    assert_eq!(lists(&s, &maps), ours);
    assert!(b.notes().is_empty());
    // The keys' turn marks the routing once, so the walk catches them again.
    b.set_pad_turn(false);
    b.pass(&mut s, &p, table(), 2 + PASS_MS, none);
    assert_eq!(s.dirty, 2);
    b.set_pad_turn(true);
    b.pass(&mut s, &p, table(), 3 + PASS_MS, none);
    b.set_pad_turn(false);
    b.pass(&mut s, &p, table(), 4 + PASS_MS, none);
    assert_eq!(s.dirty, 2, "nothing was dropped that time");
}
