//! The tables against their builds' images and synthetic ones.

use super::*;

/// An image of the build's size with every branch, prologue and the
/// checked hash where the table says.
fn synthetic(c: &Controls) -> Vec<u8> {
    let mut image = vec![0u8; 0x0B06_D000];
    let (weapon_calls, equip) = c.weapons.checked();
    for (_, s) in c.sites().into_iter().chain(weapon_calls) {
        let at = s.at as usize;
        image[at] = if s.kind == Kind::Call { 0xE8 } else { 0xE9 };
        let rel = (i64::from(s.target) - i64::from(s.at) - 5) as i32;
        image[at + 1..at + 5].copy_from_slice(&rel.to_le_bytes());
    }
    for (_, p) in c.prologues().into_iter().chain([equip]) {
        image[p.at as usize..p.at as usize + p.bytes.len()].copy_from_slice(p.bytes);
    }
    let at = c.action_hashes as usize + 4 * c.hash_check.0;
    image[at..at + 4].copy_from_slice(&joaat(c.hash_check.1).to_le_bytes());
    image
}

#[test]
fn the_build_table_verifies_against_an_image_that_matches_it() {
    let c = for_build(&SERIES_MASTER.blake3.to_ascii_uppercase()).unwrap();
    assert!(
        c.verify(&synthetic(c)).is_empty(),
        "{:?}",
        c.verify(&synthetic(c))
    );
    assert!(for_build("00").is_none());
}

#[test]
fn one_wrong_site_or_prologue_is_named_and_nothing_else() {
    let c = &SERIES_MASTER;
    let mut image = synthetic(c);
    // The 20th pressed-bit call now reaches one byte further.
    image[c.digital_calls[19].at as usize + 1] ^= 1;
    let bad = c.verify(&image);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].starts_with("pressed bit at 0x18a91f1"), "{bad:?}");
    // A call where a tail jump should be.
    let mut image = synthetic(c);
    image[c.digital_jumps[1].at as usize] = 0xE8;
    assert_eq!(c.verify(&image).len(), 1);
    let mut image = synthetic(c);
    image[c.resolve_action.at as usize + 3] = 0x90;
    let bad = c.verify(&image);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].starts_with("resolve action"), "{bad:?}");
    // A short image: every site past its end is reported, nothing panics.
    assert!(c.verify(&image[..0x1000]).len() > 50);
}

#[test]
fn the_action_table_check_uses_the_titles_name_hash() {
    // The hash the build's table holds at INPUT_ATTACK's index.
    assert_eq!(joaat("INPUT_ATTACK"), 0x07ce_1e61);
    assert_eq!(joaat("input_attack"), joaat("INPUT_ATTACK"));
    let c = &SERIES_MASTER;
    let mut image = synthetic(c);
    let at = c.action_hashes as usize + 4 * c.hash_check.0;
    image[at] ^= 0xFF;
    let bad = c.verify(&image);
    assert_eq!(bad.len(), 1);
    assert!(bad[0].contains("INPUT_ATTACK"));
}

#[test]
fn sites_are_distinct_and_counted_as_the_hooks_need() {
    let c = &SERIES_MASTER;
    let sites = c.sites();
    let mut at: Vec<u32> = sites.iter().map(|s| s.1.at).collect();
    at.sort_unstable();
    at.dedup();
    assert_eq!(at.len(), sites.len());
    // 7 row reads, 39 + 2 + 1 pressed-bit reads, 18 pad writes, 12 lookups,
    // the control update's mapping-changes call.
    assert_eq!(sites.len(), 7 + 42 + 18 + 12 + 1);
    assert!(
        c.source_lookup_walk
            .iter()
            .all(|w| c.source_lookup_calls.iter().any(|s| s.at == *w))
    );
}

#[test]
fn the_mappings_changed_byte_is_the_one_its_clear_writes() {
    let c = &SERIES_MASTER;
    let image = synthetic(c);
    assert!(c.verify(&image).is_empty());
    // A table whose byte is not the clear's operand is refused.
    let moved = Controls {
        mappings_changed: c.mappings_changed + 1,
        ..*c
    };
    let bad = moved.verify(&image);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].contains("mappings-changed byte"), "{bad:?}");
}

#[test]
fn the_weapon_checks_name_a_moved_equip_call_or_function_and_hook_nothing() {
    let c = &SERIES_MASTER;
    let w = &c.weapons;
    // Checked only: no hooked site is a weapon one.
    assert!(c.sites().iter().all(|(_, s)| s.target != w.equip.at));
    assert!(
        w.equip_calls
            .iter()
            .all(|s| s.target == w.equip.at && s.kind == Kind::Call)
    );
    // The player and the component table share the controls' player pointer's build.
    assert!(w.component_map != c.local_player && w.equipped != w.inventory);
    let mut image = synthetic(c);
    image[w.equip_calls[2].at as usize + 2] ^= 1;
    let bad = c.verify(&image);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].starts_with("equip call at 0x1463c01"), "{bad:?}");
    let mut image = synthetic(c);
    image[w.equip.at as usize + 9] = 0x83;
    let bad = c.verify(&image);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].starts_with("equip at 0x5332f0"), "{bad:?}");
    // A short image names the component table too.
    assert!(
        c.verify(&image[..0x0ABB_EED0])
            .iter()
            .any(|l| l.starts_with("component map"))
    );
}

#[test]
fn the_menu_group_is_checked_on_its_own() {
    // An image with the core but none of the menu code: the core passes
    // (native mode goes on), the menu group alone is refused.
    let c = &SERIES_MASTER;
    let image = synthetic(c);
    assert!(c.verify(&image).is_empty());
    let menu = c.menu.verify(&image, 0x1_4000_0000);
    assert!(menu.len() >= 13, "{menu:?}");
    assert!(menu.iter().all(|l| l.starts_with("menu: ")), "{menu:?}");
    // No menu call is a core hook.
    assert!(
        c.sites()
            .iter()
            .all(|(_, s)| c.menu.frame_calls.iter().all(|m| m.at != s.at))
    );
}

#[test]
fn the_checked_context_sits_next_to_its_hooked_call() {
    let c = &SERIES_MASTER;
    // The argument loads end where the right stick's call starts.
    let args = c.right_stick_args;
    assert_eq!(
        args.at as usize + args.bytes.len(),
        c.right_stick_call.at as usize
    );
    // The slot reads start where each walk call ends.
    for (w, after) in c.source_lookup_walk.iter().zip(c.source_lookup_walk_after) {
        assert_eq!(after.at, w + 5);
    }
    // A changed argument load is named.
    let mut image = synthetic(c);
    image[args.at as usize + 3] = 0x86;
    let bad = c.verify(&image);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].starts_with("right stick arguments"), "{bad:?}");
    // The action array read names the layout's count, pointer and object size.
    let (a, b, l) = (
        i64::from(c.action_array_read.at),
        c.action_array_read.bytes,
        &c.layout,
    );
    let rel = |i: usize| i64::from(i32::from_le_bytes(b[i..i + 4].try_into().unwrap()));
    assert_eq!(
        a + 6 + rel(2),
        i64::from(c.pad_one) + l.pad_action_count as i64
    );
    assert_eq!(
        a + 18 + rel(14),
        i64::from(c.pad_one) + l.pad_actions as i64
    );
    assert_eq!(rel(21) as usize, l.action_stride);
    assert_eq!(
        l.pad_actions - l.pad_action_count,
        l.list_entries - l.list_count
    );
    // Watched pad sources are distinct.
    let mut w = c.pad_sources.watched().to_vec();
    w.sort_unstable();
    w.dedup();
    assert_eq!(w.len(), 7);
}

#[test]
fn the_equip_check_group_is_checked_on_its_own() {
    let c = &SERIES_MASTER;
    let check = &c.weapons.equip_check;
    // The core's image has none of it: the core passes, the group alone is refused.
    let mut image = synthetic(c);
    assert!(c.verify(&image).is_empty());
    let bad = check.verify(&image);
    assert_eq!(bad.len(), 1 + check.pins.len(), "{bad:?}");
    assert!(
        bad.iter().all(|l| l.starts_with("equip check: ")),
        "{bad:?}"
    );
    // With its call and bytes in, it passes; one byte off is named alone.
    let s = check.call;
    let at = s.at as usize;
    image[at] = 0xE8;
    let rel = (i64::from(s.target) - i64::from(s.at) - 5) as i32;
    image[at + 1..at + 5].copy_from_slice(&rel.to_le_bytes());
    for p in &check.pins {
        image[p.at as usize..p.at as usize + p.bytes.len()].copy_from_slice(p.bytes);
    }
    assert!(
        check.verify(&image).is_empty(),
        "{:?}",
        check.verify(&image)
    );
    image[check.pins[3].at as usize + 3] ^= 1;
    assert_eq!(check.verify(&image).len(), 1);
    // Six slots, one block in, as the pins say (first 0x38, last 0x100).
    assert_eq!(check.first + check.stride * (check.slots - 1), 0x100);
    // Nothing it reads or pins is a core hook.
    assert!(c.sites().iter().all(|(_, x)| x.at != s.at));
    assert!(c.verify(&image).is_empty());
}
