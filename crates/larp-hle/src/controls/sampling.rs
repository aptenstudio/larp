//! What the native controls read of the keyboard and mouse: larp's own key
//! poll (`gameinput`, every 8 ms while the title's window has focus) and its
//! mouse capture (`gameinput::mouse::MouseListener`). Written on those
//! threads, taken once per frame by the step: atomics only, no locks.
//!
//! A key or button pressed and let go between two frames still counts for
//! one frame: each is latched until the next [`take`].

use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};

use super::keys::{is_mouse_button, mouse_bit};
use crate::modules::gameinput::mouse::MouseListener;

static KEYS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static KEY_LATCH: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static BUTTONS: AtomicU32 = AtomicU32::new(0);
static BUTTON_LATCH: AtomicU32 = AtomicU32::new(0);
static WHEEL: AtomicI32 = AtomicI32::new(0);
static DX: AtomicI32 = AtomicI32::new(0);
static DY: AtomicI32 = AtomicI32::new(0);
/// The Windows cursor's place over a title menu (`f32` bits, x high, y low;
/// [`NO_POINTER`]: none since [`forget_pointer`]).
static POINTER: AtomicU64 = AtomicU64::new(NO_POINTER);
const NO_POINTER: u64 = u64::MAX;

/// The keys down now (virtual-key codes), from larp's key poll.
pub fn set_keys(vks: impl Iterator<Item = u8>) {
    let mut bits = [0u64; 4];
    for vk in vks {
        bits[usize::from(vk >> 6)] |= 1 << (vk & 63);
    }
    for (i, b) in bits.into_iter().enumerate() {
        KEYS[i].store(b, Ordering::Relaxed);
        KEY_LATCH[i].fetch_or(b, Ordering::Relaxed);
    }
}

fn set_buttons(now: u32) {
    BUTTONS.store(now, Ordering::Relaxed);
    BUTTON_LATCH.fetch_or(now, Ordering::Relaxed);
}

fn add_wheel(notches: i32) {
    WHEEL.fetch_add(notches, Ordering::Relaxed);
}

fn add_motion(dx: i32, dy: i32) {
    DX.fetch_add(dx, Ordering::Relaxed);
    DY.fetch_add(dy, Ordering::Relaxed);
}

fn set_pointer(x: f32, y: f32) {
    POINTER.store(u64::from(x.to_bits()) << 32 | u64::from(y.to_bits()), Ordering::Relaxed);
}

/// The menu mouse is off: the next one starts from no cursor place.
pub fn forget_pointer() {
    POINTER.store(NO_POINTER, Ordering::Relaxed);
}

/// What larp's mouse capture tells the native controls.
pub static LISTENER: MouseListener = MouseListener {
    buttons: set_buttons,
    wheel: add_wheel,
    motion: add_motion,
    pointer: set_pointer,
};

/// One frame's keyboard and mouse.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// Virtual keys down (or pressed since the last frame), one bit each.
    pub keys: [u64; 4],
    /// Mouse buttons down (or pressed since the last frame), `MouseListener` bits.
    pub buttons: u32,
    /// Wheel notches since the last frame (+ away from the user).
    pub wheel: i32,
    /// Mouse counts since the last frame.
    pub motion: (i32, i32),
    /// The Windows cursor's last place over a title menu (0..1 of the
    /// window), when larp let the capture go for one.
    pub pointer: Option<(f32, f32)>,
}

impl Sample {
    /// Whether key `code` is down (a virtual key or a mouse button; the
    /// wheel's codes are the step's business).
    pub fn down(&self, code: u16) -> bool {
        if is_mouse_button(code) {
            return self.buttons & mouse_bit(code) != 0;
        }
        code < 0x100 && self.keys[usize::from(code >> 6)] & (1 << (code & 63)) != 0
    }

    /// A sample with these keys down (tests).
    #[cfg(test)]
    pub fn with_keys(codes: &[u16]) -> Sample {
        let mut s = Sample::default();
        for &c in codes {
            if is_mouse_button(c) {
                s.buttons |= mouse_bit(c);
            } else {
                s.keys[usize::from(c >> 6)] |= 1 << (c & 63);
            }
        }
        s
    }
}

/// This frame's input; clears the latches, the wheel and the motion.
pub fn take() -> Sample {
    let mut keys = [0u64; 4];
    for (i, k) in keys.iter_mut().enumerate() {
        *k = KEYS[i].load(Ordering::Relaxed) | KEY_LATCH[i].swap(0, Ordering::Relaxed);
    }
    Sample {
        keys,
        buttons: BUTTONS.load(Ordering::Relaxed) | BUTTON_LATCH.swap(0, Ordering::Relaxed),
        wheel: WHEEL.swap(0, Ordering::Relaxed),
        motion: (DX.swap(0, Ordering::Relaxed), DY.swap(0, Ordering::Relaxed)),
        pointer: match POINTER.load(Ordering::Relaxed) {
            NO_POINTER => None,
            p => Some((f32::from_bits((p >> 32) as u32), f32::from_bits(p as u32))),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_between_frames_counts_once_and_the_mouse_adds_up() {
        let _ = take();
        set_keys([b'W', 0xA0].into_iter());
        set_keys([0xA0].into_iter());
        (LISTENER.buttons)(1 << 1);
        (LISTENER.buttons)(0);
        (LISTENER.wheel)(1);
        (LISTENER.wheel)(1);
        (LISTENER.motion)(3, -2);
        (LISTENER.motion)(4, 1);
        let s = take();
        assert!(s.down(u16::from(b'W')) && s.down(0xA0) && s.down(0x02));
        assert!(!s.down(0x01) && !s.down(0x20));
        assert_eq!((s.wheel, s.motion), (2, (7, -1)));
        // Next frame: the tapped W and right button are gone, LShift is still held.
        let s = take();
        assert!(!s.down(u16::from(b'W')) && s.down(0xA0) && !s.down(0x02));
        assert_eq!((s.wheel, s.motion), (0, (0, 0)));
        set_keys(std::iter::empty());
        // The cursor's place is a state: it stays until forgotten.
        assert_eq!(s.pointer, None);
        (LISTENER.pointer)(0.25, 0.75);
        assert_eq!(take().pointer, Some((0.25, 0.75)));
        assert_eq!(take().pointer, Some((0.25, 0.75)));
        forget_pointer();
        assert_eq!(take().pointer, None);
        assert_eq!(Sample::with_keys(&[0x01, 0xFE]).buttons, 1);
        assert!(Sample::with_keys(&[0xFE]).down(0xFE));
        assert!(!Sample::default().down(0x100));
    }
}
