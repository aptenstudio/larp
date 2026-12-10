//! Keys by their place on the keyboard, whatever layout the player uses.
//!
//! Windows names a key by what the active layout makes of it (its virtual key), so the key
//! right of Tab is Q on QWERTY, A on AZERTY and ' on Dvorak. larp reads the keys a layout
//! changes by their place instead (their scan code), and names each place after the key a
//! US layout has there: bindings written W A S D are under the same fingers on QWERTY,
//! AZERTY (Z Q S D), QWERTZ, Dvorak and Colemak, and on the Cyrillic, Greek and other
//! layouts that keep the US places. Keys every layout agrees on (function keys, arrows,
//! modifiers, the numpad, Space, Enter, Tab, Esc) are read as they are.
//!
//! A key cap shows what the player's layout prints at the place ([`Printed`]), so the
//! prompt for forward reads Z on AZERTY.

/// Every place a layout changes: its scan code (set 1, without the 0xE0 prefix) and the
/// virtual key a US layout gives it. The number row, the three letter rows with their
/// punctuation, and the extra key left of Z on ISO keyboards.
pub const PLACES: [(u8, u8); 48] = [
    (0x02, b'1'),
    (0x03, b'2'),
    (0x04, b'3'),
    (0x05, b'4'),
    (0x06, b'5'),
    (0x07, b'6'),
    (0x08, b'7'),
    (0x09, b'8'),
    (0x0A, b'9'),
    (0x0B, b'0'),
    (0x0C, 0xBD), // -
    (0x0D, 0xBB), // =
    (0x10, b'Q'),
    (0x11, b'W'),
    (0x12, b'E'),
    (0x13, b'R'),
    (0x14, b'T'),
    (0x15, b'Y'),
    (0x16, b'U'),
    (0x17, b'I'),
    (0x18, b'O'),
    (0x19, b'P'),
    (0x1A, 0xDB), // [
    (0x1B, 0xDD), // ]
    (0x1E, b'A'),
    (0x1F, b'S'),
    (0x20, b'D'),
    (0x21, b'F'),
    (0x22, b'G'),
    (0x23, b'H'),
    (0x24, b'J'),
    (0x25, b'K'),
    (0x26, b'L'),
    (0x27, 0xBA), // ;
    (0x28, 0xDE), // '
    (0x29, 0xC0), // `
    (0x2B, 0xDC), // \
    (0x2C, b'Z'),
    (0x2D, b'X'),
    (0x2E, b'C'),
    (0x2F, b'V'),
    (0x30, b'B'),
    (0x31, b'N'),
    (0x32, b'M'),
    (0x33, 0xBC), // ,
    (0x34, 0xBE), // .
    (0x35, 0xBF), // /
    (0x56, 0xE2), // the ISO key left of Z
];

/// What the US layout prints at each of [`PLACES`], in its order.
const US_GLYPHS: [char; PLACES.len()] = [
    '1', '2', '3', '4', '5', '6', '7', '8', '9', '0', '-', '=', //
    'Q', 'W', 'E', 'R', 'T', 'Y', 'U', 'I', 'O', 'P', '[', ']', //
    'A', 'S', 'D', 'F', 'G', 'H', 'J', 'K', 'L', ';', '\'', '`', //
    '\\', 'Z', 'X', 'C', 'V', 'B', 'N', 'M', ',', '.', '/', '\\',
];

/// The index in [`PLACES`] of the place with scan code `scan`.
fn place_of_scan(scan: u32) -> Option<usize> {
    let scan = u8::try_from(scan).ok()?;
    PLACES.iter().position(|&(place, _)| place == scan)
}

/// The index in [`PLACES`] of the place a US layout gives `us_vk`.
fn place_of_key(us_vk: u8) -> Option<usize> {
    PLACES.iter().position(|&(_, key)| key == us_vk)
}

/// The key the player pressed, named by its place: the US layout's virtual key for the
/// place `scan` (set 1; 0xE0-prefixed for the extended keys), or `vk` as the layout gave
/// it for a key no layout moves (and for a scan code larp does not know).
#[must_use]
pub fn placed(vk: u8, scan: u32) -> u8 {
    place_of_scan(scan).map_or(vk, |at| PLACES[at].1)
}

/// Whether a key is named by its place ([`placed`]): one a layout can move.
#[must_use]
pub fn is_placed(us_vk: u8) -> bool {
    place_of_key(us_vk).is_some()
}

/// What one layout prints at each place, for key caps: a letter or digit as on the key,
/// punctuation as typed without Shift. `None` where it prints nothing a cap can show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Printed([Option<char>; PLACES.len()]);

impl Default for Printed {
    fn default() -> Self {
        Self::US
    }
}

impl Printed {
    /// The US layout's.
    pub const US: Self = {
        let mut glyphs = [None; PLACES.len()];
        let mut at = 0;
        while at < PLACES.len() {
            glyphs[at] = Some(US_GLYPHS[at]);
            at += 1;
        }
        Self(glyphs)
    };

    /// A layout's, from what it has at each place: `at(scan)` gives the layout's virtual
    /// key at the scan code and the character that key types without Shift, its top bit
    /// set for a dead key (the answers of `MapVirtualKeyExW`; 0 for none).
    #[must_use]
    pub fn read(at: impl Fn(u8) -> (u32, u32)) -> Self {
        Self(PLACES.map(|(scan, _)| {
            let (vk, typed) = at(scan);
            glyph(vk, typed)
        }))
    }

    /// What the layout prints at the place the US layout gives `us_vk`; `None` for a key
    /// not named by its place, or a place with nothing to show.
    #[must_use]
    pub fn glyph(&self, us_vk: u8) -> Option<char> {
        self.0[place_of_key(us_vk)?]
    }

    /// The places where this layout prints something other than the US layout, as (the
    /// US key, what this layout prints there), in [`PLACES`]' order.
    pub fn moved(&self) -> impl Iterator<Item = (u8, Option<char>)> + '_ {
        PLACES
            .iter()
            .zip(&self.0)
            .zip(&Self::US.0)
            .filter(|((_, here), us)| here != us)
            .map(|((&(_, key), &here), _)| (key, here))
    }
}

/// What a cap shows for a key: a letter or digit key by its name, which is what the key
/// has printed on it (a Cyrillic layout's keys carry the Latin letters too); any other
/// key by the character it types without Shift, upper case. Nothing for a control
/// character, a space, or a code that is no character.
fn glyph(vk: u32, typed: u32) -> Option<char> {
    if matches!(vk, 0x30..=0x39 | 0x41..=0x5A) {
        return char::from_u32(vk);
    }
    // The top bit marks a dead key; the character is in the low half.
    let typed = char::from_u32(typed & 0xFFFF).filter(|c| *c != '\0' && !c.is_control() && !c.is_whitespace())?;
    let mut upper = typed.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(one), None) => Some(one),
        // ß and the like have no one-character capital: shown as typed.
        _ => Some(typed),
    }
}

#[cfg(test)]
mod tests {
    use super::{PLACES, Printed, is_placed, placed};

    /// A layout as a list of (scan code, its virtual key, the character typed there).
    fn layout(keys: &'static [(u8, u32, char)]) -> impl Fn(u8) -> (u32, u32) {
        |scan| {
            keys.iter()
                .find(|(s, _, _)| *s == scan)
                .map_or((0, 0), |&(_, vk, c)| (vk, u32::from(c)))
        }
    }

    /// The French AZERTY places that differ from the US layout, as the host reports them.
    const AZERTY: &[(u8, u32, char)] = &[
        (0x02, 0x31, '&'),
        (0x10, 0x41, 'a'),
        (0x11, 0x5A, 'z'),
        (0x1E, 0x51, 'q'),
        (0x27, 0x4D, 'm'),
        (0x2C, 0x57, 'w'),
        (0x32, 0xBC, ','),
        (0x1A, 0xDD, '^'),
    ];

    #[test]
    fn a_key_is_named_by_its_place_on_any_layout() {
        // AZERTY: the key the host calls Z is at the US W place; A at Q; Q at A.
        assert_eq!(placed(b'Z', 0x11), b'W');
        assert_eq!(placed(b'A', 0x10), b'Q');
        assert_eq!(placed(b'Q', 0x1E), b'A');
        // QWERTZ: Z and Y trade places.
        assert_eq!(placed(b'Z', 0x15), b'Y');
        assert_eq!(placed(b'Y', 0x2C), b'Z');
        // German ü (VK_OEM_1) sits at the US [ place, + (VK_OEM_PLUS) at ].
        assert_eq!(placed(0xBA, 0x1A), 0xDB);
        assert_eq!(placed(0xBB, 0x1B), 0xDD);
        // Dvorak: the comma key is at the US W place.
        assert_eq!(placed(0xBC, 0x11), b'W');
        // A US layout changes nothing.
        assert!(PLACES.iter().all(|&(scan, vk)| placed(vk, u32::from(scan)) == vk));
    }

    #[test]
    fn keys_no_layout_moves_stay_as_they_are() {
        // Arrows and the navigation block (0xE0-prefixed), the numpad, F1, Space,
        // the modifiers, and an unknown scan code.
        for (vk, scan) in [(0x26, 0xE048), (0x68, 0x48), (0x70, 0x3B), (0x20, 0x39), (0xA0, 0x2A), (0xA3, 0xE01D), (0x41, 0)] {
            assert_eq!(placed(vk, scan), vk, "{vk:#x}");
        }
        // An 0xE0-prefixed code is never a letter place, even with a letter's low byte.
        assert_eq!(placed(0x6F, 0xE035), 0x6F);
    }

    #[test]
    fn every_place_and_key_is_listed_once() {
        let mut scans: Vec<u8> = PLACES.iter().map(|p| p.0).collect();
        let mut keys: Vec<u8> = PLACES.iter().map(|p| p.1).collect();
        scans.sort_unstable();
        scans.dedup();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!((scans.len(), keys.len()), (PLACES.len(), PLACES.len()));
        assert!(is_placed(b'W') && is_placed(0xE2) && !is_placed(0x26) && !is_placed(0x70));
    }

    #[test]
    fn caps_show_what_the_players_layout_prints_at_the_place() {
        let azerty = Printed::read(layout(AZERTY));
        // Forward, left, the left shoulder and trigger: Z Q A W on AZERTY.
        assert_eq!(b"WAQZ".map(|k| azerty.glyph(k)), [Some('Z'), Some('Q'), Some('A'), Some('W')]);
        // The digit row shows its digits, not the characters typed without Shift.
        assert_eq!(azerty.glyph(b'1'), Some('1'));
        // The US ; place is M on AZERTY; the US M place types a comma.
        assert_eq!(azerty.glyph(0xBA), Some('M'));
        assert_eq!(azerty.glyph(b'M'), Some(','));
        // A dead key (top bit set) shows its character.
        let dead = Printed::read(|scan| if scan == 0x1A { (0xDD, 0x8000_005E) } else { (0, 0) });
        assert_eq!(dead.glyph(0xDB), Some('^'));
        // Keys not named by their place have no glyph here.
        assert_eq!(azerty.glyph(0x26), None);
    }

    #[test]
    fn letters_are_capitals_and_what_has_no_capital_stays_as_typed() {
        let german = Printed::read(|scan| match scan {
            0x1A => (0xBA, u32::from('ü')),
            0x0C => (0xDB, u32::from('ß')),
            0x15 => (0x5A, u32::from('z')),
            _ => (0, 0),
        });
        assert_eq!(german.glyph(0xDB), Some('Ü'));
        assert_eq!(german.glyph(0xBD), Some('ß'));
        assert_eq!(german.glyph(b'Y'), Some('Z'));
        // A Cyrillic layout keeps the Latin letter names on its letter keys.
        let russian = Printed::read(|scan| if scan == 0x11 { (0x57, u32::from('ц')) } else { (0, 0) });
        assert_eq!(russian.glyph(b'W'), Some('W'));
        // Nothing at a place, or a control character there: no glyph.
        let empty = Printed::read(|scan| if scan == 0x10 { (0x08, 0x08) } else { (0, 0) });
        assert_eq!((empty.glyph(b'Q'), empty.glyph(b'W')), (None, None));
    }

    #[test]
    fn the_us_layout_prints_its_own_names_and_moves_nothing() {
        let us = Printed::read(|scan| {
            let at = PLACES.iter().position(|p| p.0 == scan).unwrap();
            (u32::from(PLACES[at].1), u32::from(super::US_GLYPHS[at].to_ascii_lowercase()))
        });
        assert_eq!(us, Printed::US);
        assert_eq!(us.moved().count(), 0);
        assert_eq!(Printed::default(), Printed::US);
        let azerty = Printed::read(layout(AZERTY));
        assert!(azerty.moved().any(|m| m == (b'W', Some('Z'))));
    }
}
