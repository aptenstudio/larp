//! The player's keyboard layout, followed as keys are read: what it prints at each place
//! (`larp_core::keyboard`), for the key caps and the settings menu's key names.
//!
//! larp's own bindings read keys by their place ([`by_place`]), so they need nothing from
//! the layout; only what is shown follows it. The title is given the keys as the host
//! reports them.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use larp_core::keyboard::{self, Printed};

use super::KeyState;

/// The layout last followed (the host's handle; 0 before the first key read).
static SEEN: AtomicUsize = AtomicUsize::new(0);

/// What it prints; `None` until a layout was followed (the US layout's then).
static PRINTED: Mutex<Option<Printed>> = Mutex::new(None);

/// Each held key named by its place ([`keyboard::placed`]): the keys larp's own bindings,
/// the stand-in pad and the settings menu read, the same under fingers on every layout.
pub(super) fn by_place(keys: &[KeyState]) -> Vec<KeyState> {
    keys.iter()
        .map(|key| KeyState {
            virtual_key: keyboard::placed(key.virtual_key, key.scan_code),
            ..*key
        })
        .collect()
}

/// What the player's layout prints at each place.
pub(crate) fn printed() -> Printed {
    PRINTED.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_default()
}

/// What the player's layout prints where the US layout has the key `us` (A for Q on
/// AZERTY), for a hint naming a key read by its place; `us` itself for any other key or a
/// place with nothing printed.
pub(crate) fn shown(us: char) -> char {
    u8::try_from(us).ok().and_then(|vk| printed().glyph(vk)).unwrap_or(us)
}

/// Follows the layout with handle `handle` (that of the window the keys go to): on a
/// change, takes what it prints from `read` and has the key caps show it.
pub(super) fn follow(handle: usize, read: impl FnOnce() -> Printed) {
    if SEEN.swap(handle, Ordering::Relaxed) == handle {
        return;
    }
    let printed = read();
    let moved: Vec<String> = printed
        .moved()
        .map(|(key, here)| {
            let us = Printed::US.glyph(key).unwrap_or('?');
            format!("{us}={}", here.map_or_else(|| "-".to_owned(), String::from))
        })
        .collect();
    tracing::info!(
        layout = format_args!("{handle:#x}"),
        "keyboard layout: keys are read by their place on a US keyboard; this layout prints {}",
        if moved.is_empty() {
            "the US keys".to_owned()
        } else {
            moved.join(" ")
        }
    );
    larp_game::prompts::use_layout(printed.clone());
    *PRINTED.lock().unwrap_or_else(PoisonError::into_inner) = Some(printed);
}

#[cfg(test)]
mod tests {
    use super::{KeyState, by_place};

    fn key(virtual_key: u8, scan_code: u32) -> KeyState {
        KeyState {
            scan_code,
            virtual_key,
            ..Default::default()
        }
    }

    #[test]
    fn larp_reads_held_keys_by_their_place_and_keeps_the_rest() {
        // AZERTY: Z at the W place, Q at the A place; Up and F5 stay.
        let held = [key(b'Z', 0x11), key(b'Q', 0x1E), key(0x26, 0xE048), key(0x74, 0x3F)];
        let placed: Vec<u8> = by_place(&held).iter().map(|k| k.virtual_key).collect();
        assert_eq!(placed, [b'W', b'A', 0x26, 0x74]);
        // The scan codes are kept, and nothing else changes.
        assert!(by_place(&held).iter().zip(&held).all(|(p, h)| p.scan_code == h.scan_code));
    }
}
