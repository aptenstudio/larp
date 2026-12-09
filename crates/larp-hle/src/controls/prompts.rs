//! The key caps the prompts show with the native controls on: for each pad
//! control, the key the native bindings give it in every state
//! ([`icons::key_for_control`]), handed to `larp_game::prompts` as its key
//! source. Never `controls.ini`'s keys: those drive the stand-in pad, which
//! this mode does not use.
//!
//! The title draws a prompt as the icon of a pad control from one movie
//! that larp redraws once each time the streaming store hands it over, so
//! one key per control is drawn, the same in every state; a control whose
//! key differs between states (left click fires on foot, W accelerates in
//! a car) keeps its pad picture. The answer changes with the bindings file
//! (sections apply within a second) and with whether the `[native]` keys
//! work: the store's next hand-over draws it anew.
//!
//! The `[native]` keys are the ones read at start-up (the only ones the
//! title has), whatever a later save of the file says.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use larp_core::pad::PadControl;
use larp_game::prompts::Cap;

use super::config::Config;
use super::icons::{self, BUTTONS};
use super::keys::{WHEEL_DOWN, WHEEL_UP, key_name};
use super::tick::Loaded;

/// The `[native]` bindings read at start-up.
static NATIVE: OnceLock<Vec<(String, u16)>> = OnceLock::new();

/// Whether the `[native]` keys work: [`PENDING`] until the binding pass has
/// put a list in or given up.
static BINDER: AtomicU8 = AtomicU8::new(PENDING);
const PENDING: u8 = 0;
const LIVE: u8 = 1;
const GAVE_UP: u8 = 2;

/// Remembers the `[native]` bindings the title gets (at start-up).
pub(super) fn remember_native(keybind: &[(String, u16)]) {
    let _ = NATIVE.set(keybind.to_vec());
}

/// The binding pass's state, from the title's input thread (atomics only).
pub(super) fn publish_binder(live: bool, gave_up: bool) {
    let state = if gave_up {
        GAVE_UP
    } else if live {
        LIVE
    } else {
        PENDING
    };
    BINDER.store(state, Ordering::Relaxed);
}

/// The cap for a key code; `None` for one with nothing to show.
pub fn cap(code: u16) -> Option<Cap> {
    match code {
        WHEEL_UP => Some(Cap::WheelUp),
        WHEEL_DOWN => Some(Cap::WheelDown),
        _ => u8::try_from(code).ok().map(Cap::Key),
    }
}

/// Each prompt control's cap under `cfg`: the controls with one key for
/// every state.
pub fn caps_for(cfg: &Config) -> Vec<(PadControl, Cap)> {
    BUTTONS
        .iter()
        .filter_map(|&(control, _, _)| Some((control, cap(icons::key_for_control(cfg, control)?)?)))
        .collect()
}

/// `loaded`'s bindings with the `[native]` keys the title has: those read
/// at start-up, or none when the binding pass gave up.
fn as_bound(loaded: &Loaded, binder: u8) -> Config {
    let mut cfg = loaded.cfg.clone();
    cfg.keybind = match binder {
        GAVE_UP => Vec::new(),
        _ => NATIVE.get().cloned().unwrap_or_default(),
    };
    cfg
}

/// The newest bindings, with a short wait at most (the watcher holds the
/// lock only to swap them).
fn newest(config: &Mutex<Option<Arc<Loaded>>>) -> Option<Arc<Loaded>> {
    for _ in 0..64 {
        match config.try_lock() {
            Ok(guard) => return guard.clone(),
            Err(std::sync::TryLockError::Poisoned(p)) => return p.into_inner().clone(),
            Err(std::sync::TryLockError::WouldBlock) => std::thread::yield_now(),
        }
    }
    None
}

/// The prompts' key source (`larp_game::prompts::KeySource`): `None`
/// unless the native controls are in. Asked on the thread the title loads
/// a movie on, when the store hands the icon movie over.
pub fn caps() -> Option<(u64, Vec<(PadControl, Cap)>)> {
    if !super::installed() {
        return None;
    }
    let loaded = newest(&super::CONFIG)?;
    let binder = BINDER.load(Ordering::Relaxed);
    let caps = caps_for(&as_bound(&loaded, binder));
    // The file's load, and whether the [native] keys count.
    let generation = loaded.generation << 1 | u64::from(binder == GAVE_UP);
    static LOGGED: Mutex<u64> = Mutex::new(u64::MAX);
    if let Ok(mut logged) = LOGGED.try_lock()
        && *logged != generation
    {
        *logged = generation;
        let shown: Vec<String> = caps
            .iter()
            .map(|(control, cap)| match *cap {
                Cap::Key(code) => format!("{control:?}={}", key_name(u16::from(code))),
                Cap::WheelUp => format!("{control:?}=WheelUp"),
                Cap::WheelDown => format!("{control:?}=WheelDown"),
            })
            .collect();
        tracing::info!(
            "native controls: key-cap prompts show {} (one key per control for every state; the \
             other controls keep their pad pictures)",
            if shown.is_empty() {
                "no key".to_owned()
            } else {
                shown.join(" ")
            }
        );
    }
    Some((generation, caps))
}

#[cfg(test)]
#[path = "prompts_tests.rs"]
mod tests;
