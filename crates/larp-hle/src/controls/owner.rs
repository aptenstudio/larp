//! Who gets the mouse in `native` mode: exactly one of the camera, the
//! weapon wheel's pointer, a lockpick minigame's stick, the world map and a
//! menu. The per-frame step decides ([`of`]) and publishes it here with
//! whether the player aims; the camera (`crate::mousehook`) and the poll
//! (`gameinput::mouse::native_poll`) read it. larp's own: truekeys keeps the
//! camera off with its `NATIVE_ON` flag.
//!
//! The map and menus already keep the camera still on their own (the map
//! releases the capture, a menu stops the title asking for the camera); the
//! owner says so too, so that nothing else takes the mouse there either.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::time::Instant;

/// The one consumer of the mouse's motion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Owner {
    /// The direct camera (`crate::mousehook`).
    Camera = 0,
    /// The weapon wheel's pointer (the step).
    Wheel = 1,
    /// A lockpick minigame's stick (the step).
    Minigame = 2,
    /// The world map (`crate::mapmouse`: cursor, clicks, drag, wheel).
    Map = 3,
    /// A menu (the title's own: hover and clicks, `super::menu`).
    Menu = 4,
}

impl Owner {
    const ALL: [Owner; 5] = [
        Owner::Camera,
        Owner::Wheel,
        Owner::Minigame,
        Owner::Map,
        Owner::Menu,
    ];
}

/// The mouse's owner when these are open. The map beats a menu (the title
/// counts its map as one), a menu beats a minigame and the wheel, and a
/// minigame beats the wheel (the step never opens the wheel in one).
pub fn of(map: bool, menu: bool, minigame: bool, wheel: bool) -> Owner {
    if map {
        Owner::Map
    } else if menu {
        Owner::Menu
    } else if minigame {
        Owner::Minigame
    } else if wheel {
        Owner::Wheel
    } else {
        Owner::Camera
    }
}

/// A publication older than this is the step's no longer: the camera's again.
const STALE_US: u64 = 250_000;

static OWNER: AtomicU8 = AtomicU8::new(Owner::Camera as u8);
static AIMING: AtomicBool = AtomicBool::new(false);
/// When the step last published (µs since [`START`]; 0: never).
static AT_US: AtomicU64 = AtomicU64::new(0);
/// The menu mouse wants the Windows cursor (the capture let go) while a menu owns the mouse.
static MENU_CURSOR: AtomicBool = AtomicBool::new(false);
static START: LazyLock<Instant> = LazyLock::new(Instant::now);

fn now_us() -> u64 {
    START.elapsed().as_micros() as u64 + 1
}

/// The step's frame: who has the mouse, and whether the player aims (the
/// aim key held on foot, no wheel open).
pub fn publish(owner: Owner, aiming: bool) {
    OWNER.store(owner as u8, Ordering::Relaxed);
    AIMING.store(aiming, Ordering::Relaxed);
    AT_US.store(now_us(), Ordering::Release);
}

/// The step's frame: whether a menu that owns the mouse wants the Windows
/// cursor (`[mouse] menu_cursor`, and the menu mouse on).
pub fn publish_menu_cursor(on: bool) {
    MENU_CURSOR.store(on, Ordering::Relaxed);
}

/// Whether larp's capture should let go for one of the title's menus now
/// (`gameinput::mouse`): a menu owns the mouse and wants the cursor. False
/// outside `native` and when the step has not published lately.
pub fn menu_cursor() -> bool {
    owner() == Owner::Menu && MENU_CURSOR.load(Ordering::Relaxed)
}

fn fresh_at(at: u64, now: u64) -> bool {
    at != 0 && now.saturating_sub(at) < STALE_US
}

/// The owner now; the camera when the step has not published lately (not
/// `native`, or the title stopped its input frames).
pub fn owner() -> Owner {
    if !fresh_at(AT_US.load(Ordering::Acquire), now_us()) {
        return Owner::Camera;
    }
    let code = OWNER.load(Ordering::Relaxed);
    Owner::ALL
        .into_iter()
        .find(|o| *o as u8 == code)
        .unwrap_or(Owner::Camera)
}

/// Whether the camera may turn with the mouse now (always outside `native`).
pub fn camera_owns() -> bool {
    owner() == Owner::Camera
}

/// Whether the player aims now (false when the step has not published lately).
pub fn aiming() -> bool {
    fresh_at(AT_US.load(Ordering::Acquire), now_us()) && AIMING.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_one_consumer_has_the_mouse_for_every_pair_and_more() {
        // Every combination of the four: one owner, the highest open one.
        for bits in 0u8..16 {
            let (map, menu, minigame, wheel) =
                (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0);
            let want = if map {
                Owner::Map
            } else if menu {
                Owner::Menu
            } else if minigame {
                Owner::Minigame
            } else if wheel {
                Owner::Wheel
            } else {
                Owner::Camera
            };
            assert_eq!(of(map, menu, minigame, wheel), want, "{bits:04b}");
        }
        // The pairs by name: the camera never shares the mouse.
        assert_eq!(of(false, false, false, true), Owner::Wheel);
        assert_eq!(of(false, false, true, true), Owner::Minigame);
        assert_eq!(of(false, true, false, true), Owner::Menu);
        assert_eq!(of(true, false, false, true), Owner::Map);
        assert_eq!(of(false, true, true, false), Owner::Menu);
        assert_eq!(of(true, false, true, false), Owner::Map);
        assert_eq!(of(true, true, false, false), Owner::Map);
    }

    #[test]
    fn the_camera_owns_the_mouse_when_the_step_is_quiet() {
        assert!(!fresh_at(0, 10));
        assert!(fresh_at(100, 100 + STALE_US - 1));
        assert!(!fresh_at(100, 100 + STALE_US));
        publish(Owner::Wheel, true);
        assert_eq!(owner(), Owner::Wheel);
        assert!(!camera_owns());
        assert!(aiming());
        publish(Owner::Camera, false);
        assert!(camera_owns());
        assert!(!aiming());
    }

    #[test]
    fn a_menu_owns_the_mouse_and_the_camera_does_not_turn() {
        use crate::mousehook::{Gate, gate};
        // The step's frame in a title menu: the menu owns the mouse, so the
        // camera's gate keeps it still even with the mouse captured.
        let who = of(false, true, false, false);
        assert_eq!(who, Owner::Menu);
        assert_eq!(gate(true, false, who == Owner::Camera), gate(true, false, false));
        assert_ne!(gate(true, false, who == Owner::Camera), gate(true, false, true));
        assert!(matches!(gate(true, false, false), Gate::Elsewhere));
        // The cursor is let go only while a menu owns the mouse.
        publish_menu_cursor(true);
        publish(Owner::Wheel, false);
        assert!(!menu_cursor());
        publish(Owner::Menu, false);
        assert!(menu_cursor());
        publish_menu_cursor(false);
        assert!(!menu_cursor());
        publish(Owner::Camera, false);
    }
}
