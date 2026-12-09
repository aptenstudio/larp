//! What the per-frame step puts on the pad, for the two places that apply
//! it: larp's own pad (`gameinput`: buttons, triggers, the left stick, the
//! stand-in keys) and the title's right-stick write (`inject::frame_before`:
//! the weapon wheel's pointer and `pad:RS_*`). Written by the step on the
//! title's input thread, read by the others: atomics only.
//!
//! Ported in part from truekeys (crates/controls/src/hooks.rs `set_pad`,
//! `set_right_stick` and the pad writers; MIT, Copyright (c) 2026 the
//! truekeys contributors, github.com/FiveNine/truekeys @ af58f67). The
//! licence is in `super`. larp's change: ours never replaces or lowers what
//! a real controller holds. Each button is pressed if either presses it,
//! each trigger and each stick axis is the further of the two (truekeys
//! puts its own sticks in the controller's place).

use std::sync::atomic::{AtomicU32, Ordering};

use super::keys::Pad;

/// Keys that press the pad until native menu input is live (start-up
/// screens), in `gameinput`'s order: Enter, Backspace, Y, the arrows.
pub const STAND_IN_KEYS: [u8; 7] = [0x0D, 0x08, b'Y', 0x26, 0x28, 0x25, 0x27];

/// A frame's pad from keys: buttons (`1 << the title's writer index`),
/// triggers, sticks in the title's axes (y + down), if any key moves them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadOut {
    pub buttons: u32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left: Option<(f32, f32)>,
    pub right: Option<(f32, f32)>,
}

impl PadOut {
    /// One `pad:` target held.
    pub fn add(&mut self, p: Pad) {
        let add = |s: Option<(f32, f32)>, x: f32, y: f32| {
            let (sx, sy) = s.unwrap_or((0.0, 0.0));
            Some(((sx + x).clamp(-1.0, 1.0), (sy + y).clamp(-1.0, 1.0)))
        };
        match p {
            Pad::Button(i) if i < 32 => self.buttons |= 1 << i,
            Pad::Button(_) => {}
            Pad::LeftTrigger => self.left_trigger = 1.0,
            Pad::RightTrigger => self.right_trigger = 1.0,
            Pad::LeftStick(x, y) => self.left = add(self.left, x, y),
            Pad::RightStick(x, y) => self.right = add(self.right, x, y),
        }
    }

    /// Whether `pad:LB` (the weapon wheel's button, writer index 2) is held.
    pub fn holds_wheel(&self) -> bool {
        self.buttons & (1 << 2) != 0
    }
}

static BUTTONS: AtomicU32 = AtomicU32::new(0);
static LT: AtomicU32 = AtomicU32::new(0);
static RT: AtomicU32 = AtomicU32::new(0);
static LEFT: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static RIGHT: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// Which of [`STAND_IN_KEYS`] the native controls have taken (bit i: key i).
static TAKEN: AtomicU32 = AtomicU32::new(0);

fn put(a: &AtomicU32, v: f32) {
    a.store(v.to_bits(), Ordering::Relaxed);
}

fn get(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}

/// The step's pad and taken stand-in keys for this frame.
pub fn publish(p: &PadOut, taken: u32) {
    BUTTONS.store(p.buttons, Ordering::Relaxed);
    put(&LT, p.left_trigger);
    put(&RT, p.right_trigger);
    let (lx, ly) = p.left.unwrap_or((0.0, 0.0));
    let (rx, ry) = p.right.unwrap_or((0.0, 0.0));
    put(&LEFT[0], lx);
    put(&LEFT[1], ly);
    put(&RIGHT[0], rx);
    put(&RIGHT[1], ry);
    TAKEN.store(taken, Ordering::Relaxed);
}

/// The pad from keys now, for `gameinput` (right stick aside: the title's
/// right-stick write takes that).
pub fn pad() -> PadOut {
    PadOut {
        buttons: BUTTONS.load(Ordering::Relaxed),
        left_trigger: get(&LT),
        right_trigger: get(&RT),
        left: Some((get(&LEFT[0]), get(&LEFT[1]))),
        right: None,
    }
}

/// Which stand-in keys are taken (bit i: [`STAND_IN_KEYS`]`[i]`).
pub fn taken() -> u32 {
    TAKEN.load(Ordering::Relaxed)
}

/// The further of a real axis value and ours (the real one on a tie):
/// ours never lowers or turns back what a controller holds.
pub fn further(real: f32, ours: f32) -> f32 {
    if ours.abs() > real.abs() { ours } else { real }
}

/// The right stick the title writes: the controller's, with ours on each axis where it is further.
pub fn right_stick(real: (f32, f32)) -> (f32, f32) {
    (
        further(real.0, get(&RIGHT[0])),
        further(real.1, get(&RIGHT[1])),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad_targets_add_up_and_stay_in_range() {
        let mut p = PadOut::default();
        p.add(Pad::Button(0x2));
        p.add(Pad::Button(0x6));
        p.add(Pad::RightTrigger);
        p.add(Pad::LeftStick(0.0, -1.0));
        p.add(Pad::LeftStick(0.0, -1.0));
        p.add(Pad::LeftStick(1.0, 0.0));
        p.add(Pad::RightStick(-1.0, 0.0));
        p.add(Pad::Button(40));
        assert_eq!(p.buttons, 1 << 2 | 1 << 6);
        assert!(p.holds_wheel());
        assert_eq!((p.left_trigger, p.right_trigger), (0.0, 1.0));
        assert_eq!(p.left, Some((1.0, -1.0)));
        assert_eq!(p.right, Some((-1.0, 0.0)));
    }

    #[test]
    fn ours_never_lowers_or_turns_back_a_real_controllers_value() {
        // Further wins, per axis; a tie keeps the controller's.
        assert_eq!(further(0.8, 0.3), 0.8);
        assert_eq!(further(-0.8, 1.0), 1.0);
        assert_eq!(further(0.5, -0.5), 0.5);
        assert_eq!(further(0.0, -1.0), -1.0);
        assert_eq!(further(-0.9, 0.0), -0.9);
        publish(
            &PadOut {
                right: Some((0.0, 1.0)),
                ..Default::default()
            },
            0,
        );
        assert_eq!(right_stick((-0.7, 0.2)), (-0.7, 1.0));
        publish(&PadOut::default(), 0b101);
        assert_eq!(right_stick((-0.7, 0.2)), (-0.7, 0.2));
        assert_eq!(taken(), 0b101);
        assert_eq!(
            pad(),
            PadOut {
                left: Some((0.0, 0.0)),
                ..Default::default()
            }
        );
    }
}
