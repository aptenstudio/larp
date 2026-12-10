//! Ported from truekeys (crates/controls/src/lib.rs, its log lines, MIT,
//! Copyright (c) 2026 the truekeys contributors, github.com/FiveNine/truekeys
//! @ af58f67). The licence is in `super`.
//!
//! What the per-frame step tells the log: small `Copy` values the step
//! leaves in a fixed list, encoded into a ring for the watcher thread
//! (`super::notes`), which writes the lines.

/// What the step tells the log (the watcher thread writes it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Note {
    /// The player's state changed: its index in `state::STATES`, and the vehicle kind.
    State {
        state: u8,
        kind: Option<u8>,
    },
    Toggle {
        key: u16,
        on: bool,
    },
    TogglesOff,
    Throttle(u8),
    ThrottleBack,
    Minigame(bool),
    // The native binding pass (`bind`):
    /// The title's keyboard device id (32 and up: not registered, not attached).
    Keyboard(u8),
    /// Mappings pointed at lists of ours: new, and again after the title rebuilt them.
    Bound {
        fresh: u16,
        again: u16,
    },
    /// A `[native]` action with no mapping in the control scheme (once per action).
    NoMapping(u16),
    /// Axis halves whose count is not the title's list's (once per action).
    AxisCount {
        id: u16,
        halves: u8,
        count: u8,
    },
    /// A mapping of a class the table does not name, left alone (once per action).
    OddMapping(u16),
    /// keep_pad: no mapping besides the first could take the key, so the
    /// first was rebound (the controller button replaced; once per action).
    PadReplaced(u16),
    /// Native binding refused, nothing written.
    Refused(Refusal),
    /// A hidden mapping caught by its sources: its binding, and its key now (0: left alone).
    Hidden {
        binding: u32,
        key: u16,
    },
    /// No room to remember more lists of ours: native binding ends (the
    /// stand-in keys drive the pad again).
    ListsFull,
    /// A read of the title's mapper failed: the rest of the pass was skipped.
    PassSkipped,
    /// The bound mappings changed hands: `n` to a controller (`pad`: back
    /// on the title's lists) or to the keys (on ours again).
    Turn {
        pad: bool,
        n: u16,
    },
    /// `pad_turn = slow`: the `at`-th bound mapping, of action `id`
    /// (`u16::MAX`: a hidden mapping), went back on the title's list.
    TurnStep {
        at: u16,
        id: u16,
    },
    // Weapon slots (`weapon:` targets, `super::weapons`):
    /// The slots changed: the items on keys 2 to 9 (each count at most 15).
    WeaponSlots([u8; 8]),
    /// A key equipped an item (key 1: unarmed) of this weapon hash; `done`:
    /// the title's equip function ran.
    Equip {
        key: u8,
        weapon: u32,
        done: bool,
    },
    /// Nothing on that key.
    EmptySlot(u8),
    /// No weapons found: the title's own next / previous weapon instead.
    WeaponFallback,
    /// A wheel step a moment after the weapon wheel: skipped (once until one goes through).
    WheelStepSkipped,
    /// The inventory could not be read (once per change of reason).
    Inventory(super::weapons::ScanError),
    /// The menu mouse came on (a menu is up) or went off.
    MenuMouse(bool),
    /// `trace_reads`: an equipped item's slots (the first `n`, each at most 255).
    EquipSlots { slots: [u8; 6], n: u8 },
}

/// Why the native binding refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    MapperClass,
    KeyboardClass,
    /// The memory the first write would touch is not what a mapping's is.
    Memory,
    /// The keyboard device has no id (keys could not reach a rebound action).
    Keyboard,
}

impl Refusal {
    pub const ALL: [Refusal; 4] = [
        Refusal::MapperClass,
        Refusal::KeyboardClass,
        Refusal::Memory,
        Refusal::Keyboard,
    ];

    pub fn what(self) -> &'static str {
        match self {
            Refusal::MapperClass => "the input mapper is not the class this build's table names",
            Refusal::KeyboardClass => {
                "the keyboard device is not the class this build's table names"
            }
            Refusal::Memory => "a mapping's memory is not committed and writable",
            Refusal::Keyboard => "the title's keyboard device has no id",
        }
    }
}
