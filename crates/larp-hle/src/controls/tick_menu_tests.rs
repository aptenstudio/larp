//! The step's menu mouse against a stand-in title and seam.

use super::super::super::menu_walk::Seam;
use super::*;

const MENU: &str = "
[menu : -]
Mouse1 = key:Enter
WheelUp = key:Up
WheelDown = key:Down
[foot]
Mouse1 = ATTACK
";

const ENTER: u16 = 0x0D;

fn seam() -> &'static Seam {
    Box::leak(Box::new(Seam::new()))
}

/// The title in a menu, its keyboard attached, the menu mouse's hooks in (or not).
fn in_menu(seam: Option<&'static Seam>) -> (Box<Tick>, Fake) {
    let mut t = Tick::new();
    t.set_native(Some(3), true);
    (
        t,
        Fake {
            menu: seam,
            ..Default::default()
        },
    )
}

fn with(mouse: &str) -> Loaded {
    load(&format!("[mouse]\n{mouse}\n{MENU}"))
}

#[test]
fn a_click_over_nothing_the_walk_works_is_held_back() {
    let (l, seam) = (load(MENU), seam());
    let (mut t, mut title) = in_menu(Some(seam));
    t.step(&l, &Sample::default(), 0, &mut title);
    assert!(seam.on() && t.menu_on());
    assert!(t.notes().contains(&Note::MenuMouse(true)));
    assert_eq!(t.mouse().0, Owner::Menu);
    // Before any walk: the click takes the selection.
    t.step(&l, &keys(&["Mouse1"]), 16, &mut title);
    assert_eq!(pushed(&mut title), [(3, ENTER, true)]);
    t.step(&l, &Sample::default(), 32, &mut title);
    assert_eq!(pushed(&mut title), [(3, ENTER, false)]);
    // The walk works this menu and found nothing under the pointer.
    seam.walked(true, false, true);
    t.step(&l, &keys(&["Mouse1"]), 48, &mut title);
    assert!(pushed(&mut title).is_empty(), "no click on empty space");
    t.step(&l, &Sample::default(), 64, &mut title);
    // Over an item: through.
    seam.walked(true, true, true);
    t.step(&l, &keys(&["Mouse1"]), 80, &mut title);
    assert_eq!(pushed(&mut title), [(3, ENTER, true)]);
    t.step(&l, &Sample::default(), 96, &mut title);
    assert_eq!(pushed(&mut title), [(3, ENTER, false)]);
    // With menu_click_on_item off, a click always goes through.
    let l = with("menu_click_on_item = off");
    seam.walked(true, false, true);
    t.step(&l, &keys(&["Mouse1"]), 112, &mut title);
    assert_eq!(pushed(&mut title), [(3, ENTER, true)]);
}

#[test]
fn a_wheel_notch_selects_so_the_next_click_goes_through() {
    let (l, seam) = (load(MENU), seam());
    let (mut t, mut title) = in_menu(Some(seam));
    t.step(&l, &Sample::default(), 0, &mut title);
    seam.walked(true, false, true);
    assert!(!seam.click_allowed());
    let notch = Sample {
        wheel: 1,
        ..Default::default()
    };
    t.step(&l, &notch, 16, &mut title);
    assert!(seam.click_allowed());
    assert_eq!(
        pushed(&mut title),
        [(3, 0x26, true)],
        "the wheel's key still presses"
    );
}

#[test]
fn the_pointer_is_the_windows_cursor_or_its_own() {
    let seam = seam();
    let (mut t, mut title) = in_menu(Some(seam));
    // The Windows cursor (the default): its place from larp's window messages.
    let l = load(MENU);
    let at = Sample {
        pointer: Some((0.3, 0.6)),
        ..Default::default()
    };
    t.step(&l, &at, 0, &mut title);
    assert_eq!(seam.pointer(), (0.3, 0.6));
    assert!(
        !t.menu_cursor(),
        "no screens seen yet (a cutscene keeps the capture)"
    );
    seam.walked(false, false, true);
    t.step(&l, &at, 16, &mut title);
    assert!(t.menu_cursor());
    // Its own: mouse counts at menu_pointer_speed over a 1920 x 1080 window, no cursor.
    let l = with("menu_cursor = off\nmenu_pointer_speed = 2");
    let (mut t, mut title) = in_menu(Some(seam));
    let moved = Sample {
        motion: (192, -108),
        pointer: Some((0.9, 0.9)),
        ..Default::default()
    };
    t.step(&l, &moved, 32, &mut title);
    let (x, y) = seam.pointer();
    assert!((x - 0.7).abs() < 1e-6 && (y - 0.3).abs() < 1e-6, "{x} {y}");
    assert!(!t.menu_cursor());
    let far = Sample {
        motion: (100_000, 100_000),
        ..Default::default()
    };
    t.step(&l, &far, 48, &mut title);
    assert_eq!(seam.pointer(), (1.0, 1.0));
}

#[test]
fn leaving_the_menu_turns_it_off_and_gives_the_mouse_back() {
    let (l, seam) = (load(MENU), seam());
    let (mut t, mut title) = in_menu(Some(seam));
    seam.walked(true, false, true);
    t.step(&l, &Sample::default(), 0, &mut title);
    t.step(&l, &Sample::default(), 16, &mut title);
    assert!(t.menu_cursor());
    title.play.own_pad = true;
    t.step(&l, &keys(&["Mouse1"]), 32, &mut title);
    assert!(!seam.on() && !t.menu_on() && !t.menu_cursor());
    assert!(t.notes().contains(&Note::MenuMouse(false)));
    assert_eq!(t.mouse().0, Owner::Camera);
    assert!(seam.click_allowed());
    assert!(
        t.step(&l, &keys(&["Mouse1"]), 48, &mut title)
            .iter()
            .any(|d| usize::from(d.id) == id("ATTACK"))
    );
    // The map over a menu: the map's, not the menu mouse's.
    title.play.own_pad = false;
    title.map = true;
    t.step(&l, &Sample::default(), 64, &mut title);
    assert!(!seam.on());
    assert_eq!(t.mouse().0, Owner::Map);
}

#[test]
fn without_its_hooks_or_with_hover_off_a_menu_is_as_before() {
    for (l, menu) in [(load(MENU), None), (with("menu_hover = off"), Some(seam()))] {
        if let Some(s) = menu {
            s.walked(true, false, true);
        }
        let (mut t, mut title) = in_menu(menu);
        t.step(&l, &keys(&["Mouse1"]), 0, &mut title);
        assert_eq!(pushed(&mut title), [(3, ENTER, true)]);
        assert!(!t.menu_on() && !t.menu_cursor());
        assert!(!t.notes().iter().any(|n| matches!(n, Note::MenuMouse(_))));
        assert_eq!(
            t.mouse().0,
            Owner::Menu,
            "the camera still keeps still in a menu"
        );
        assert!(menu.is_none_or(|s| !s.on()));
    }
}
