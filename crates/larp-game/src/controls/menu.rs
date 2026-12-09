//! Where the title's menus keep what the mouse needs, per build, for the
//! menu mouse of the native controls (`larp_hle::controls::menu`): the UI
//! system's message handler (a vtable slot, pointed through a thunk that
//! notes each UI system), the two calls of the menus' per-frame input job
//! (the hover walk runs before it, on the UI thread), the helpers the walk
//! calls, and the offsets of the focus trees it reads.
//!
//! An optional group: [`Menu::verify`] is not part of
//! `Controls::verify`, so a mismatch here leaves the rest of the native
//! controls on, without the menu mouse.
//!
//! Ported from truekeys (crates/controls/src/menu.rs, MIT, Copyright (c)
//! 2026 the truekeys contributors, github.com/FiveNine/truekeys @ af58f67).
//! The licence is in `larp_hle::controls`. larp's changes: longer prologue
//! checks (the three helpers that start alike are told apart by their first
//! call), and the offsets in a table.

use super::{Kind, Prologue, Site, is_site};

/// A focus node's offsets: a screen's controller (kind 0) or manager (kind 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeLayout {
    /// Child nodes: a pointer to node pointers, and their count (`u16`).
    pub children: usize,
    pub count: usize,
    /// Non-zero (`u32`) when the node is a list of items.
    pub list_flag: usize,
    /// A list's current item (`u32`), and the item request (`u32` id, then
    /// `u32` -1) its process-focus call takes.
    pub current: usize,
    pub request: usize,
    /// The mode the title's own focus calls pass (set target, process focus).
    pub mode: u32,
}

/// The offsets the hover walk reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuLayout {
    /// UI system: its screen-stack depth (`u32`) and entries (pointer to pointers).
    pub stack_depth: usize,
    pub stack_entries: usize,
    /// Stack entry: its screen count (`u32`) and focus wrappers (pointer to pointers).
    pub entry_count: usize,
    pub entry_screens: usize,
    /// Focus wrapper: the focus object at 0, its kind byte here (0 controller, 1 manager).
    pub wrapper_kind: usize,
    /// Focus node: its widget holder, the holder's widget.
    pub node_holder: usize,
    pub holder_widget: usize,
    /// Focus node: the pointer whose byte at `active_flag` is set while the node takes focus.
    pub node_active: usize,
    pub active_flag: usize,
    /// Widget: its component list (`{entries, u16 count}`), which the
    /// focusable test searches for the widget's focus node.
    pub widget_components: usize,
    pub ctrl: NodeLayout,
    pub mgr: NodeLayout,
    /// Widget: parent, flags (`u32`; `hidden_bit` set: hidden), shown byte (1),
    /// children count (`u32`) and children (pointer to pointers).
    pub widget_parent: usize,
    pub widget_flags: usize,
    pub hidden_bit: u32,
    pub widget_shown: usize,
    pub widget_count: usize,
    pub widget_children: usize,
}

/// A focus node's class (a controller's or a manager's). Every node of the
/// kind has exactly this class: the title builds them in one constructor
/// each and derives nothing from them, so the walk hands the title's node
/// helpers (focusable test, set target, process focus) objects of it only.
/// Pinned by one of its methods: the class's `slot` holds `method`, and
/// `method` calls the kind's focusable test on the node's widget at
/// `focusable_call`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeClass {
    pub vtable: u32,
    pub slot: u32,
    pub method: u32,
    pub focusable_call: Site,
}

/// The menus in one build.
#[derive(Debug, Clone, Copy)]
pub struct Menu {
    /// The UI system's class (vtable) and the slot of its message handler
    /// (RVAs). The slot must hold the stock handler, `message`.
    pub ui_vtable: u32,
    pub message_slot: u32,
    pub message: Prologue,
    /// The menus' per-frame input job `(job)`, and the two calls of it.
    pub frame: Prologue,
    pub frame_calls: [Site; 2],
    /// Called by the walk on the UI thread: `(widget, &rect)`; `(node) -> bool`
    /// (controller, manager); `(widget) -> bool`; `(list widget, index) -> id`;
    /// `(node, &target, mode)`; `(list, mode, 1)`.
    pub bounds: Prologue,
    pub focusable_ctrl: Prologue,
    pub focusable_mgr: Prologue,
    pub dyn_list: Prologue,
    pub list_item_id: Prologue,
    pub ctrl_process_focus: Prologue,
    pub ctrl_set_target: Prologue,
    pub mgr_process_focus: Prologue,
    pub mgr_set_target: Prologue,
    /// Classes (vtable RVAs): a selectable row's highlight child, and the phone icons' one.
    pub row_highlight: u32,
    pub icon_highlight: u32,
    /// The focus nodes' classes: controllers, managers.
    pub ctrl_node: NodeClass,
    pub mgr_node: NodeClass,
    pub layout: MenuLayout,
}

const UI_FRAME: u32 = 0x00CA_B350;

/// The "Xbox Series master" build (`super::SERIES_MASTER`).
pub const SERIES_MASTER: Menu = Menu {
    ui_vtable: 0x0619_E180,
    message_slot: 0x0619_E1A0,
    // push r15; push r14; push rsi; push rdi; push rbp; push rbx; sub rsp, 0x68; mov rdi, rcx
    message: Prologue {
        at: 0x0583_F9B0,
        bytes: &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x68, 0x48, 0x89,
            0xCF, 0x48,
        ],
    },
    frame: Prologue {
        at: UI_FRAME,
        bytes: &[
            0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0x8A, 0x89, 0x80, 0x00, 0x00,
            0x00, 0xE8, 0x0C, 0xA6, 0x35, 0xFF,
        ],
    },
    frame_calls: [
        Site {
            at: 0x00CA_B155,
            target: UI_FRAME,
            kind: Kind::Call,
        },
        Site {
            at: 0x022B_32D9,
            target: UI_FRAME,
            kind: Kind::Call,
        },
    ],
    bounds: Prologue {
        at: 0x0108_ABF0,
        bytes: &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x48, 0x89, 0xCF, 0x48, 0x8B, 0x49, 0x70,
            0x48, 0x8D,
        ],
    },
    focusable_ctrl: Prologue {
        at: 0x0232_F250,
        bytes: &[
            0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D, 0x7C, 0x24, 0x24, 0x48, 0x89, 0xCE,
            0x48, 0x89, 0xF9, 0xE8, 0x5A, 0xFD, 0x70, 0xFF,
        ],
    },
    focusable_mgr: Prologue {
        at: 0x02A2_95F0,
        bytes: &[
            0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D, 0x7C, 0x24, 0x24, 0x48, 0x89, 0xCE,
            0x48, 0x89, 0xF9, 0xE8, 0x0A, 0xE9, 0xFF, 0xFF,
        ],
    },
    dyn_list: Prologue {
        at: 0x008E_84E0,
        bytes: &[
            0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D, 0x7C, 0x24, 0x24, 0x48, 0x89, 0xCE,
            0x48, 0x89, 0xF9, 0xE8, 0x2A, 0x00, 0x00, 0x00,
        ],
    },
    list_item_id: Prologue {
        at: 0x02A2_BC50,
        bytes: &[
            0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x89, 0xD6, 0x48, 0x89, 0xCF, 0xE8, 0x80, 0xC8,
            0xEB, 0xFD,
        ],
    },
    ctrl_process_focus: Prologue {
        at: 0x0232_E580,
        bytes: &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x40,
            0x48, 0x89,
        ],
    },
    ctrl_set_target: Prologue {
        at: 0x0232_F300,
        bytes: &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xEC, 0x38,
        ],
    },
    mgr_process_focus: Prologue {
        at: 0x02A2_8670,
        bytes: &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38, 0x48, 0x89,
            0xCE, 0x48,
        ],
    },
    mgr_set_target: Prologue {
        at: 0x02A2_8820,
        bytes: &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30,
            0x48, 0x8B,
        ],
    },
    row_highlight: 0x061A_0F90,
    icon_highlight: 0x061A_7660,
    ctrl_node: NodeClass {
        vtable: 0x061B_9F10,
        slot: 0x48,
        method: 0x0232_F630,
        focusable_call: Site {
            at: 0x0232_F670,
            target: 0x0232_F250,
            kind: Kind::Call,
        },
    },
    mgr_node: NodeClass {
        vtable: 0x0631_4EB0,
        slot: 0x48,
        method: 0x02A2_7890,
        focusable_call: Site {
            at: 0x02A2_78D0,
            target: 0x02A2_95F0,
            kind: Kind::Call,
        },
    },
    layout: MenuLayout {
        stack_depth: 0x5C,
        stack_entries: 0x60,
        entry_count: 0x2C,
        entry_screens: 0x30,
        wrapper_kind: 0x8,
        node_holder: 0x30,
        holder_widget: 0x10,
        node_active: 0x48,
        active_flag: 0x20,
        widget_components: 0x78,
        ctrl: NodeLayout {
            children: 0x60,
            count: 0x68,
            list_flag: 0x1A8,
            current: 0x19C,
            request: 0x180,
            mode: 3,
        },
        mgr: NodeLayout {
            children: 0x58,
            count: 0x60,
            list_flag: 0x198,
            current: 0x190,
            request: 0x178,
            mode: 2,
        },
        widget_parent: 0x70,
        widget_flags: 0x148,
        hidden_bit: 0x400,
        widget_shown: 0x155,
        widget_count: 0x16C,
        widget_children: 0x170,
    },
};

impl Menu {
    /// Every function the menu group runs or calls, by name.
    pub fn prologues(&self) -> [(&'static str, Prologue); 11] {
        [
            ("menu: UI message handler", self.message),
            ("menu: UI frame job", self.frame),
            ("menu: widget bounds", self.bounds),
            ("menu: is focusable (controller)", self.focusable_ctrl),
            ("menu: is focusable (manager)", self.focusable_mgr),
            ("menu: dynamic list", self.dyn_list),
            ("menu: list item id", self.list_item_id),
            ("menu: process focus (controller)", self.ctrl_process_focus),
            ("menu: set target (controller)", self.ctrl_set_target),
            ("menu: process focus (manager)", self.mgr_process_focus),
            ("menu: set target (manager)", self.mgr_set_target),
        ]
    }

    /// The handler slot's stock value when the image is mapped at `base`.
    pub fn stock_handler(&self, base: usize) -> u64 {
        base as u64 + u64::from(self.message.at)
    }

    /// What in `image` (the mapped image at `base`, indexed by RVA) differs
    /// from this build's menus: the two frame calls, the prologues, the
    /// handler slot's stock value and the classes. Empty: the group may go in.
    pub fn verify(&self, image: &[u8], base: usize) -> Vec<String> {
        let mut bad = Vec::new();
        for site in &self.frame_calls {
            let at = site.at as usize;
            match image.get(at..at + 5) {
                Some(code) if is_site(code, site) && site.target == self.frame.at => {}
                Some(code) => bad.push(format!(
                    "menu: UI frame call at {:#x}: {code:02x?}, not a call to {:#x}",
                    site.at, self.frame.at
                )),
                None => bad.push(format!(
                    "menu: UI frame call at {:#x}: outside the image",
                    site.at
                )),
            }
        }
        for (what, p) in self.prologues() {
            let at = p.at as usize;
            match image.get(at..at + p.bytes.len()) {
                Some(code) if code == p.bytes => {}
                Some(code) => bad.push(format!("{what} at {:#x}: starts {code:02x?}", p.at)),
                None => bad.push(format!("{what} at {:#x}: outside the image", p.at)),
            }
        }
        let slot = self.message_slot as usize;
        if slot < self.ui_vtable as usize
            || slot - self.ui_vtable as usize >= 0x400
            || !slot.is_multiple_of(8)
        {
            bad.push(format!(
                "menu: handler slot {slot:#x} is not a slot of the UI class at {:#x}",
                self.ui_vtable
            ));
        }
        match image.get(slot..slot + 8) {
            Some(b) => {
                let v = u64::from_le_bytes(b.try_into().unwrap_or([0; 8]));
                if v != self.stock_handler(base) {
                    bad.push(format!(
                        "menu: handler slot at {slot:#x} holds {v:#x}, not the stock handler {:#x}",
                        self.stock_handler(base)
                    ));
                }
            }
            None => bad.push(format!(
                "menu: handler slot at {slot:#x}: outside the image"
            )),
        }
        for (what, at) in [
            ("menu: UI class", self.ui_vtable),
            ("menu: row highlight class", self.row_highlight),
            ("menu: icon highlight class", self.icon_highlight),
        ] {
            if at as usize + 8 > image.len() {
                bad.push(format!("{what} at {at:#x}: outside the image"));
            }
        }
        for (what, n, test) in [
            ("controller", &self.ctrl_node, self.focusable_ctrl.at),
            ("manager", &self.mgr_node, self.focusable_mgr.at),
        ] {
            n.verify(what, test, image, base, &mut bad);
        }
        bad
    }
}

impl NodeClass {
    /// What in `image` (mapped at `base`) differs from this class: its slot
    /// holds `method`, and `method` calls the focusable test `test` where
    /// the table says.
    fn verify(&self, what: &str, test: u32, image: &[u8], base: usize, bad: &mut Vec<String>) {
        let slot = self.vtable as usize + self.slot as usize;
        match image.get(slot..slot + 8) {
            Some(b) => {
                let v = u64::from_le_bytes(b.try_into().unwrap_or([0; 8]));
                if v != base as u64 + u64::from(self.method) {
                    bad.push(format!(
                        "menu: {what} node class {:#x}: slot {:#x} holds {v:#x}, not {:#x}",
                        self.vtable,
                        self.slot,
                        base as u64 + u64::from(self.method)
                    ));
                }
            }
            None => bad.push(format!(
                "menu: {what} node class at {:#x}: outside the image",
                self.vtable
            )),
        }
        let c = &self.focusable_call;
        let inside = c.at > self.method && c.at - self.method < 0x80;
        match image.get(c.at as usize..c.at as usize + 5) {
            Some(code) if inside && c.target == test && is_site(code, c) => {}
            Some(code) => bad.push(format!(
                "menu: {what} node method at {:#x}: {code:02x?} at {:#x}, not its call of the focusable test {test:#x}",
                self.method, c.at
            )),
            None => bad.push(format!(
                "menu: {what} node method's call at {:#x}: outside the image",
                c.at
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: usize = 0x1_4000_0000;

    /// An image as large as the menu table needs, with every call,
    /// prologue and the stock handler where it says.
    fn synthetic(m: &Menu) -> Vec<u8> {
        let mut image = vec![0u8; m.mgr_node.vtable.max(m.ctrl_node.vtable) as usize + 0x100];
        for s in &m.frame_calls {
            let at = s.at as usize;
            image[at] = 0xE8;
            let rel = (i64::from(s.target) - i64::from(s.at) - 5) as i32;
            image[at + 1..at + 5].copy_from_slice(&rel.to_le_bytes());
        }
        for (_, p) in m.prologues() {
            image[p.at as usize..p.at as usize + p.bytes.len()].copy_from_slice(p.bytes);
        }
        let slot = m.message_slot as usize;
        image[slot..slot + 8].copy_from_slice(&m.stock_handler(BASE).to_le_bytes());
        for n in [m.ctrl_node, m.mgr_node] {
            let at = (n.vtable + n.slot) as usize;
            image[at..at + 8].copy_from_slice(&(BASE as u64 + u64::from(n.method)).to_le_bytes());
            let c = n.focusable_call;
            let rel = (i64::from(c.target) - i64::from(c.at) - 5) as i32;
            image[c.at as usize] = 0xE8;
            image[c.at as usize + 1..c.at as usize + 5].copy_from_slice(&rel.to_le_bytes());
        }
        image
    }

    #[test]
    fn the_menu_table_verifies_against_an_image_that_matches_it() {
        let m = &SERIES_MASTER;
        assert!(
            m.verify(&synthetic(m), BASE).is_empty(),
            "{:?}",
            m.verify(&synthetic(m), BASE)
        );
        // Calls and prologues are distinct, and the calls reach the frame job.
        let mut at: Vec<u32> = m.prologues().iter().map(|p| p.1.at).collect();
        at.sort_unstable();
        at.dedup();
        assert_eq!(at.len(), 11);
        assert!(
            m.frame_calls
                .iter()
                .all(|s| s.target == m.frame.at && s.kind == Kind::Call)
        );
        // The three helpers that start alike differ within their checked bytes.
        assert_ne!(m.focusable_ctrl.bytes, m.focusable_mgr.bytes);
        assert_ne!(m.focusable_ctrl.bytes, m.dyn_list.bytes);
        assert_ne!(m.focusable_mgr.bytes, m.dyn_list.bytes);
    }

    #[test]
    fn the_handler_slot_must_hold_the_stock_handler_at_this_base() {
        let m = &SERIES_MASTER;
        let image = synthetic(m);
        // Mapped elsewhere: the same file bytes are not this base's stock
        // value, nor its node classes' methods.
        let bad = m.verify(&image, BASE + 0x1000);
        assert_eq!(bad.len(), 3, "{bad:?}");
        assert!(bad[0].contains("not the stock handler"), "{bad:?}");
        assert!(bad[1].starts_with("menu: controller node class 0x61b9f10"), "{bad:?}");
        assert!(bad[2].starts_with("menu: manager node class 0x6314eb0"), "{bad:?}");
        // Another hook (or a moved handler) in the slot is refused.
        let mut image = synthetic(m);
        let slot = m.message_slot as usize;
        image[slot..slot + 8].copy_from_slice(&0x7FF0_1234_5678u64.to_le_bytes());
        let bad = m.verify(&image, BASE);
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert!(
            bad[0].starts_with("menu: handler slot at 0x619e1a0"),
            "{bad:?}"
        );
    }

    #[test]
    fn one_wrong_menu_site_or_prologue_is_named_and_nothing_else() {
        let m = &SERIES_MASTER;
        let mut image = synthetic(m);
        image[m.frame_calls[1].at as usize + 2] ^= 1;
        let bad = m.verify(&image, BASE);
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert!(
            bad[0].starts_with("menu: UI frame call at 0x22b32d9"),
            "{bad:?}"
        );
        let mut image = synthetic(m);
        image[m.dyn_list.at as usize + 18] ^= 1;
        let bad = m.verify(&image, BASE);
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert!(bad[0].starts_with("menu: dynamic list"), "{bad:?}");
        // A node class whose slot holds another method, or whose method
        // calls something else: named.
        for (at, what) in [
            ((m.ctrl_node.vtable + m.ctrl_node.slot) as usize, "menu: controller node class"),
            (m.mgr_node.focusable_call.at as usize + 1, "menu: manager node method"),
        ] {
            let mut image = synthetic(m);
            image[at] ^= 0x10;
            let bad = m.verify(&image, BASE);
            assert_eq!(bad.len(), 1, "{bad:?}");
            assert!(bad[0].starts_with(what), "{bad:?}");
        }
        // The two node classes are distinct and each pins its own test.
        assert_ne!(m.ctrl_node.vtable, m.mgr_node.vtable);
        assert_eq!(m.ctrl_node.focusable_call.target, m.focusable_ctrl.at);
        assert_eq!(m.mgr_node.focusable_call.target, m.focusable_mgr.at);
        // A short image: everything past its end is named, nothing panics.
        assert!(m.verify(&image[..0x0100_0000], BASE).len() >= 8);
    }
}
