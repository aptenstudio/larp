//! The `[native]` bindings worked out once at start-up (split out of
//! `bind.rs`; ported from truekeys, crates/controls/src/lib.rs, MIT,
//! Copyright (c) 2026 the truekeys contributors, github.com/FiveNine/truekeys
//! @ af58f67; the licence is in `super::super`). larp's addition:
//! [`Plan::keep_pad`].
//!
//! **`keep_pad` (`[options] keep_pad = on`, read at start-up, default off).**
//! A rebound mapping's list holds the `[native]` key only, so the
//! controller button that mapping had stops driving the action. With
//! `keep_pad` on, an action with two or more mappings keeps its first one
//! as the title made it (controller sources and all) and only its other
//! mappings get the key; an action with a single mapping (or whose other
//! mappings cannot take the key) is replaced as before, said once in the
//! log. Static reading of this build (x64, RVAs; the evidence behind the
//! choice, and why nothing is grown):
//!
//! - *What a mapping is.* A small object made by the input mapper's
//!   rebuild (0x1405270): a vtable, its descriptor, the source list, the
//!   action's index, a state word and a vector of outputs (8-byte
//!   source/value pairs, one inline). Registration (0x1405790, called only
//!   from the rebuild) appends it to its action's mapping array, sizes the
//!   action's value rows to its output count, and adds its sources to the
//!   action's source set.
//! - *Which row counts.* Evaluating an action (0x41CBF80 -> 0x41C5E80) merges
//!   output j of every mapping into value row j, by magnitude. The title's
//!   readers ask for row 0 at nearly every call site (the rest are the
//!   evaluation itself and helpers that pass their caller's row on), and
//!   larp's own row hook drives row 0 only. So a source appended as list
//!   entry n (output n, row n) is evaluated but never read.
//! - *The classes.* Five derive from the mapping base. Three are the
//!   table's `mapping_classes`:
//!   - plain (vtable 0x65B4C80; made by 0x1405630, updated by 0xEE8C00,
//!     reset by 0xEE9870, freed by 0x14053D0): one output and one per-entry
//!     state slot per list entry, both sized from the list's count when the
//!     mapping is made (0x1405720, a resize; 0x575ADA0 / 0x575AF60 are plain
//!     reserves that leave the count alone). Its update walks the list's
//!     count and writes the per-entry slots without a bound of their own,
//!     which is why a list of ours always has the original's length;
//!   - staged (0x65B4E00; 0x1405930 / 0xEE9550 / 0xEE8EF0 / 0x14059F0):
//!     outputs sized from its descriptor, not from the list;
//!   - threshold (0x65B4F20; 0x575AEC0 / 0xEEB2D0 / 0x575AE10): one output
//!     whatever the list's length; entries past the first are dropped.
//!
//!   The other two (vtables 0x65B4E30 and 0x65B47C0) are not in the table,
//!   so the pass leaves them alone (`OddMapping`).
//! - *A list entry's second source* is a two-button axis (the second is
//!   taken from the first), not an alternative button.
//! - *The prompt* (0x1B4E3D0) is drawn from the action's first mapping
//!   only, and only controller sources give it a picture: with that mapping
//!   rebound, the prompt has nothing to draw.
//!
//! So growing a mapping's list or outputs would be memory-safe for the
//! plain class only and would still drive nothing, and there is no
//! alternative-source slot. What does work is the title's own
//! arrangement: every mapping's first output merges into row 0, so a key on
//! the second mapping drives the action as fully as on the first, while
//! the first keeps the controller button and the prompt. Nothing is grown,
//! so there is nothing to undo; the cap on lists of ours still ends native
//! binding as before. Off by default: whether the title's own control
//! presets give the actions a second mapping is not visible in the
//! executable, so how many actions keep their button needs a run (the log
//! says which ones were replaced).
use larp_game::controls::{Controls, PadSources};

use super::super::tick::MAX_ACTIONS;
use super::{MAX_LIST, RADIO_KEY, spare_key};

/// What one `[native]` action gets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Want {
    /// Every entry `key`; with `second`, every entry after the first that key.
    Key { key: u16, second: Option<u16> },
    /// One entry per stick half: (key, negative half).
    Axis {
        halves: [(u16, bool); MAX_LIST],
        n: u8,
    },
}

/// `pad_turn` (`[options]`, read at start-up): whether a controller in use
/// gets the bound mappings back on the title's lists (`super`'s "A
/// controller's turn"), and how.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PadTurn {
    /// Never: a `[native]` key keeps its action, and a controller loses it.
    Off,
    /// All at once. The default.
    #[default]
    On,
    /// One mapping a pass, each named in the log (which one a crash follows).
    Slow,
}

/// The `[native]` bindings, worked out once at start-up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub binds: Vec<(usize, Want)>,
    /// The weapon wheel's and focus mode's keys (for their hidden mappings).
    pub wheel_key: Option<u16>,
    pub focus_key: Option<u16>,
    /// Hidden mappings known by their binding: (binding, key).
    pub hidden: Vec<(u32, u16)>,
    /// Keypad mappings known by their binding: (binding, key).
    pub keypad: Vec<(u32, u16)>,
    /// `keep_pad`: an action keeps its first mapping (see the module docs).
    pub keep_pad: bool,
    /// `pad_turn`, and the actions `pad_turn_except` keeps on their keys.
    pub pad_turn: PadTurn,
    pub turn_except: Vec<usize>,
}

impl Plan {
    /// The plan for `keybind` (action name, key; a trailing `-` / `+` is an
    /// axis half), with `find` naming action ids; and what to warn about.
    pub fn new(
        keybind: &[(String, u16)],
        table: &Controls,
        find: impl Fn(&str) -> Option<usize>,
    ) -> (Plan, Vec<String>) {
        let mut warn = Vec::new();
        let mut keys: Vec<(usize, u16, Option<u16>)> = Vec::new();
        let mut axes: Vec<(usize, Vec<(u16, bool)>)> = Vec::new();
        let id_of = |name: &str, warn: &mut Vec<String>| match find(name) {
            Some(id) if id < MAX_ACTIONS => Some(id),
            _ => {
                let w = format!("[native] {name}: not in the title's action table (ignored)");
                if !warn.contains(&w) {
                    warn.push(w);
                }
                None
            }
        };
        let mut one_key = Vec::new();
        for (name, code) in keybind {
            let half = name
                .strip_suffix('-')
                .map(|b| (b, true))
                .or_else(|| name.strip_suffix('+').map(|b| (b, false)));
            if let Some((bare, neg)) = half {
                let Some(id) = id_of(bare, &mut warn) else {
                    continue;
                };
                let i = match axes.iter().position(|(a, _)| *a == id) {
                    Some(i) => i,
                    None => {
                        axes.push((id, Vec::new()));
                        axes.len() - 1
                    }
                };
                if !axes[i].1.contains(&(*code, neg)) {
                    axes[i].1.push((*code, neg));
                }
                continue;
            }
            let Some(id) = id_of(name, &mut warn) else {
                continue;
            };
            match keys.iter_mut().find(|(a, _, _)| *a == id) {
                None => keys.push((id, *code, None)),
                Some((_, first, second)) if *first != *code => {
                    if spare_key(*code) && second.is_none() {
                        *second = Some(*code);
                    } else if !one_key.contains(&id) {
                        one_key.push(id);
                        warn.push(format!(
                            "[native] {name}: one key per action ({} kept, {} ignored); use a key: alias for more",
                            super::super::keys::key_name(*first),
                            super::super::keys::key_name(*code)
                        ));
                    }
                }
                Some(_) => {}
            }
        }
        let mut binds: Vec<(usize, Want)> = keys
            .into_iter()
            .map(|(id, key, second)| (id, Want::Key { key, second }))
            .collect();
        for (id, halves) in axes {
            if halves.len() > MAX_LIST {
                warn.push(format!(
                    "[native] action #{id:#x}: {} axis halves, at most {MAX_LIST} (ignored)",
                    halves.len()
                ));
                continue;
            }
            let mut h = [(0, false); MAX_LIST];
            h[..halves.len()].copy_from_slice(&halves);
            binds.push((
                id,
                Want::Axis {
                    halves: h,
                    n: halves.len() as u8,
                },
            ));
        }
        let key_of = |n: &str| keybind.iter().find(|(a, _)| a == n).map(|&(_, c)| c);
        let plan = Plan {
            binds,
            wheel_key: key_of("OPEN_WHEEL_MENU"),
            focus_key: key_of("SPECIAL_ABILITY"),
            hidden: table
                .hidden_by_binding
                .iter()
                .filter_map(|&(b, a)| Some((b, key_of(a)?)))
                .collect(),
            keypad: table.keypad_by_binding.to_vec(),
            keep_pad: false,
            pad_turn: PadTurn::Off,
            turn_except: Vec::new(),
        };
        (plan, warn)
    }

    /// The key a hidden mapping with this binding and these sources goes
    /// to (None: it is left alone). By binding first, then by sources.
    pub fn hidden_key(&self, binding: u32, srcs: &[u32], pad: &PadSources) -> Option<u16> {
        if let Some(&(_, k)) = self.hidden.iter().find(|(b, _)| *b == binding) {
            return Some(k);
        }
        if let Some(&(_, k)) = self.keypad.iter().find(|(b, _)| *b == binding) {
            return Some(k);
        }
        let only = |s: u32| !srcs.is_empty() && srcs.iter().all(|&v| v == s);
        if only(pad.lb) {
            self.wheel_key
        } else if srcs.contains(&pad.l3)
            && srcs.contains(&pad.r3)
            && srcs.iter().all(|&v| v == pad.l3 || v == pad.r3)
        {
            self.focus_key
        } else if only(pad.left) {
            Some(RADIO_KEY)
        } else if only(pad.up) {
            Some(0x26)
        } else if only(pad.down) {
            Some(0x28)
        } else if only(pad.right) {
            Some(0x27)
        } else {
            None
        }
    }
}
