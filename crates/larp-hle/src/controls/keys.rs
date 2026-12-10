//! Ported from truekeys (crates/controls/src/config.rs, MIT, Copyright (c) 2026
//! the truekeys contributors, github.com/FiveNine/truekeys @ af58f67): the key and
//! pad input names `controls.native.ini` uses. The licence is in `super`.

/// Mouse wheel notches, after the virtual keys.
pub const WHEEL_UP: u16 = 0x100;
pub const WHEEL_DOWN: u16 = 0x101;
/// Every key code: the virtual keys and the two wheel notches.
pub const CODES: usize = 0x102;

/// Pad inputs for `pad:` targets (stage B: parsed and kept, not pressed yet).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pad {
    /// The title's pad-writer button index (2..=15).
    Button(u32),
    LeftTrigger,
    RightTrigger,
    /// Left stick direction, the title's axes (up = y -1).
    LeftStick(f32, f32),
    /// Right stick direction (up = y -1, as the weapon wheel's pointer).
    RightStick(f32, f32),
}

pub(super) const PAD: &[(&str, Pad)] = &[
    ("LB", Pad::Button(0x2)),
    ("RB", Pad::Button(0x3)),
    ("Y", Pad::Button(0x4)),
    ("B", Pad::Button(0x5)),
    ("A", Pad::Button(0x6)),
    ("X", Pad::Button(0x7)),
    ("VIEW", Pad::Button(0x8)),
    ("LS", Pad::Button(0x9)),
    ("RS", Pad::Button(0xA)),
    ("MENU", Pad::Button(0xB)),
    ("UP", Pad::Button(0xC)),
    ("RIGHT", Pad::Button(0xD)),
    ("DOWN", Pad::Button(0xE)),
    ("LEFT", Pad::Button(0xF)),
    ("LT", Pad::LeftTrigger),
    ("RT", Pad::RightTrigger),
    ("LS_UP", Pad::LeftStick(0.0, -1.0)),
    ("LS_DOWN", Pad::LeftStick(0.0, 1.0)),
    ("LS_LEFT", Pad::LeftStick(-1.0, 0.0)),
    ("LS_RIGHT", Pad::LeftStick(1.0, 0.0)),
    ("RS_UP", Pad::RightStick(0.0, -1.0)),
    ("RS_DOWN", Pad::RightStick(0.0, 1.0)),
    ("RS_LEFT", Pad::RightStick(-1.0, 0.0)),
    ("RS_RIGHT", Pad::RightStick(1.0, 0.0)),
];

/// The ini name of a pad input.
pub fn pad_name(p: Pad) -> &'static str {
    PAD.iter().find(|(_, q)| *q == p).map_or("?", |(n, _)| n)
}

/// Key names (case does not matter) besides single letters/digits and F1-F24.
const KEYS: &[(&str, u16)] = &[
    ("Mouse1", 0x01),
    ("Mouse2", 0x02),
    ("Mouse3", 0x04),
    ("Mouse4", 0x05),
    ("Mouse5", 0x06),
    ("WheelUp", WHEEL_UP),
    ("WheelDown", WHEEL_DOWN),
    ("Backspace", 0x08),
    ("Tab", 0x09),
    ("Enter", 0x0D),
    ("Pause", 0x13),
    ("CapsLock", 0x14),
    ("Esc", 0x1B),
    ("Escape", 0x1B),
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("Num0", 0x60),
    ("Num1", 0x61),
    ("Num2", 0x62),
    ("Num3", 0x63),
    ("Num4", 0x64),
    ("Num5", 0x65),
    ("Num6", 0x66),
    ("Num7", 0x67),
    ("Num8", 0x68),
    ("Num9", 0x69),
    ("NumMul", 0x6A),
    ("NumAdd", 0x6B),
    ("NumSub", 0x6D),
    ("NumDecimal", 0x6E),
    ("NumDiv", 0x6F),
    ("LShift", 0xA0),
    ("RShift", 0xA1),
    ("LCtrl", 0xA2),
    ("RCtrl", 0xA3),
    ("LAlt", 0xA4),
    ("RAlt", 0xA5),
    ("Semicolon", 0xBA),
    ("Equals", 0xBB),
    ("Comma", 0xBC),
    ("Minus", 0xBD),
    ("Period", 0xBE),
    ("Slash", 0xBF),
    ("Grave", 0xC0),
    ("LBracket", 0xDB),
    ("Backslash", 0xDC),
    ("RBracket", 0xDD),
    ("Quote", 0xDE),
    ("IntlBackslash", 0xE2),
];

pub fn key_code(name: &str) -> Option<u16> {
    let name = name.trim();
    let b = name.as_bytes();
    if b.len() == 1 && b[0].is_ascii_alphanumeric() {
        return Some(u16::from(b[0].to_ascii_uppercase()));
    }
    if let Some(n) = name
        .strip_prefix(['F', 'f'])
        .and_then(|n| n.parse::<u16>().ok())
        && (1..=24).contains(&n)
    {
        return Some(0x6F + n);
    }
    KEYS.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|&(_, c)| c)
}

pub fn key_name(code: u16) -> String {
    match code {
        0x30..=0x39 | 0x41..=0x5A => String::from(char::from(code as u8)),
        0x70..=0x87 => format!("F{}", code - 0x6F),
        _ => KEYS
            .iter()
            .find(|&&(_, c)| c == code)
            .map_or_else(|| format!("vk{code:#x}"), |&(n, _)| String::from(n)),
    }
}

/// Mouse buttons (from larp's mouse capture, not the keyboard).
pub fn is_mouse_button(code: u16) -> bool {
    matches!(code, 0x01 | 0x02 | 0x04 | 0x05 | 0x06)
}

/// The mouse button bit (`MouseListener::buttons`) of a mouse button key.
pub fn mouse_bit(code: u16) -> u32 {
    match code {
        0x01 => 1 << 0,
        0x02 => 1 << 1,
        0x04 => 1 << 2,
        0x05 => 1 << 3,
        0x06 => 1 << 4,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_round_trip() {
        for n in [
            "W", "7", "F10", "Mouse2", "WheelUp", "LShift", "Num8", "Period",
        ] {
            assert_eq!(key_name(key_code(n).unwrap()), n);
        }
        assert_eq!(key_code("escape"), Some(0x1B));
        assert_eq!(key_code("F25"), None);
        assert_eq!(pad_name(Pad::Button(0x2)), "LB");
    }

    #[test]
    fn mouse_buttons_map_to_the_listeners_bits() {
        assert_eq!(
            [0x01, 0x02, 0x04, 0x05, 0x06].map(mouse_bit),
            [1, 2, 4, 8, 16]
        );
        assert!(!is_mouse_button(0x03) && mouse_bit(0x03) == 0);
    }
}
