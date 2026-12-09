//! The title's focusable test, as the hover walk asks it (`super`'s
//! synthetic UI system): about a focus node's widget, never the node.

use super::*;

#[test]
fn the_focusable_test_is_asked_about_the_widget_and_its_component_list_is_checked() {
    // As the title's own callers: the node's widget, never the node.
    let mut m = menu1();
    let (mut w, seam) = (Walker::new(), Seam::new());
    m.opened(&mut w, &seam);
    seam.set_pointer(true, OVER_B.0, OVER_B.1, 1200);
    assert!(m.frame(&mut w, &seam, 1200));
    assert_eq!(
        m.fake.calls,
        [Call::Target {
            root: m.root,
            widget: m.b,
            mgr: false
        }]
    );
    assert!(m.fake.asked.contains(&m.a) && m.fake.asked.contains(&m.b));
    assert!(!m.fake.asked.contains(&m.b_node), "{:x?}", m.fake.asked);

    // A component that is not an object of the image, in a list
    // (`{entries, u16 count}`), on B's widget: B is never asked about (the
    // test would call that component's class); on B's node only (which the
    // test does not read): B is asked and focused as before.
    for on_widget in [true, false] {
        let mut m = menu1();
        let l = lay();
        let stray = m.fake.alloc(0x20);
        m.fake.w64(stray, 0x1234_5678);
        let entries = m.fake.array(&[stray]);
        let list = m.fake.alloc(0x10);
        m.fake.w64(list, entries);
        m.fake.w16(list + 8, 1);
        let at = if on_widget { m.b } else { m.b_node };
        m.fake.w64(at + l.widget_components, list);
        let (mut w, seam) = (Walker::new(), Seam::new());
        m.opened(&mut w, &seam);
        seam.set_pointer(true, OVER_B.0, OVER_B.1, 1200);
        assert!(m.frame(&mut w, &seam, 1200));
        assert_eq!(m.fake.asked.contains(&m.b), !on_widget, "{on_widget}");
        assert_eq!(m.fake.calls.is_empty(), on_widget, "{:?}", m.fake.calls);
        assert!(m.fake.asked.contains(&m.a));
    }
}
