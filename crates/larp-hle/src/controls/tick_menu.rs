//! Ported from truekeys (crates/controls/src/lib.rs, the menu pointer in
//! `tick`; MIT, Copyright (c) 2026 the truekeys contributors,
//! github.com/FiveNine/truekeys @ af58f67). The licence is in `super::super`.
//!
//! The step's part of the menu mouse (a part of [`Tick`]): while a menu is
//! up it tells the title's UI thread where the pointer is
//! ([`super::super::menu_walk::Seam`]), holds a click back when the pointer
//! is over nothing the walk can focus, and says whether the Windows cursor
//! should show (larp's capture lets go then, `gameinput::mouse`).
//!
//! larp's changes: the Windows cursor's place comes from larp's window
//! messages (truekeys read it with `GetCursorPos`), so there is no cursor
//! counting or clipping here; the cursor shows only once the walk saw a
//! menu's screens (a cutscene is a "menu" too, and keeps the capture).

use super::super::config::Config;
use super::super::menu_walk::Seam;
use super::super::sampling::Sample;
use super::{KeySet, Note, Tick};

/// The own pointer's window at `menu_pointer_speed` 1: one count moves it a
/// pixel of a 1920 x 1080 window (as truekeys).
const OWN_W: f32 = 1920.0;
const OWN_H: f32 = 1080.0;
/// Mouse1, the click held back.
const MOUSE1: u16 = 0x01;

/// The menu mouse's state between frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct MenuMouse {
    on: bool,
    ptr: (f32, f32),
    cursor: bool,
}

impl MenuMouse {
    pub(super) const fn new() -> MenuMouse {
        MenuMouse {
            on: false,
            ptr: (0.5, 0.5),
            cursor: false,
        }
    }
}

impl Tick {
    /// This frame's menu mouse. `in_menu`: a menu is up and the map is not;
    /// `seam`: None when its hooks are not in (nothing changes then). Takes
    /// Mouse1 out of `held` when a click would land on nothing.
    pub(super) fn menu_mouse(
        &mut self,
        cfg: &Config,
        s: &Sample,
        in_menu: bool,
        now: u64,
        seam: Option<&Seam>,
        held: &mut KeySet,
    ) {
        let Some(seam) = seam else {
            self.menu = MenuMouse::new();
            return;
        };
        let m = &cfg.mouse;
        let here = in_menu && m.menu_hover;
        // A notch moved the selection (the wheel's keys still press too).
        if self.menu.on && s.wheel != 0 {
            seam.wheel_moved();
        }
        // Read before this frame's pointer: what the walk saw last.
        if here && self.menu.on && m.menu_click_on_item && !seam.click_allowed() {
            held.clear(MOUSE1);
        }
        if here {
            if m.menu_cursor {
                if let Some(p) = s.pointer {
                    self.menu.ptr = p;
                }
            } else {
                let k = m.menu_pointer_speed;
                let (x, y) = self.menu.ptr;
                self.menu.ptr = (
                    (x + s.motion.0 as f32 * k / OWN_W).clamp(0.0, 1.0),
                    (y + s.motion.1 as f32 * k / OWN_H).clamp(0.0, 1.0),
                );
            }
            seam.set_pointer(true, self.menu.ptr.0, self.menu.ptr.1, now);
        } else if self.menu.on {
            seam.set_pointer(false, 0.5, 0.5, now);
            self.menu.ptr = (0.5, 0.5);
        }
        if here != self.menu.on {
            self.menu.on = here;
            self.note(Note::MenuMouse(here));
        }
        self.menu.cursor = here && m.menu_cursor && seam.screens();
    }

    /// Whether the menu mouse is on (a menu is up and `menu_hover`).
    pub fn menu_on(&self) -> bool {
        self.menu.on
    }

    /// Whether the menu mouse wants the Windows cursor now.
    pub fn menu_cursor(&self) -> bool {
        self.menu.cursor
    }
}
