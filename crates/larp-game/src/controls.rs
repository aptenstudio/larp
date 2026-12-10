//! Where the title's input lives, per build, for the native controls
//! (`larp_hle::controls`, `LARP_CONTROLS=native`): the reads of its action
//! rows and pressed bits, its pad writers, its input mapper and the player
//! helpers they need. Every hooked branch is a [`Site`] (the branch's RVA,
//! its kind and the RVA it must reach), every called function a
//! [`Prologue`]; [`Controls::verify`] checks all of them against an image
//! before anything is written.
//!
//! Addresses of the "Xbox Series master" build ported from truekeys (FiveNine/truekeys @ af58f67,
//! MIT, Copyright (c) 2026 the truekeys contributors; the notice is in
//! `larp_hle::controls`), checked against that build's executable.

pub mod menu;
pub mod weapons;

/// A rel32 branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `call rel32` (E8).
    Call,
    /// `jmp rel32` (E9), a tail call.
    Jump,
}

/// A branch in the title's code: `kind` at RVA `at`, reaching RVA `target`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Site {
    pub at: u32,
    pub target: u32,
    pub kind: Kind,
}

const fn call(at: u32, target: u32) -> Site {
    Site {
        at,
        target,
        kind: Kind::Call,
    }
}

const fn jump(at: u32, target: u32) -> Site {
    Site {
        at,
        target,
        kind: Kind::Jump,
    }
}

/// The first bytes of a function the controls call (at RVA `at`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prologue {
    pub at: u32,
    pub bytes: &'static [u8],
}

/// Offsets into the title's input objects.
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    /// Player control object: its action array, `{u32 capacity, u32 count,
    /// pointer to action objects}` (the count here, the pointer at `pad_actions`).
    pub pad_action_count: usize,
    pub pad_actions: usize,
    /// Player control object: the active control scheme (u8).
    pub pad_scheme: usize,
    /// Player control object: per action id, 4 bytes (u16 index, u8 scheme).
    pub pad_bindings: usize,
    /// Action object: its state (what the row reads are handed).
    pub action_state: usize,
    /// Action object size (stage B: native bindings).
    pub action_stride: usize,
    /// Action object: flags byte; `action_digital_bit` set means its pressed bit is read.
    pub action_flags: usize,
    pub action_digital_bit: u8,
    /// Action state: a byte that is 1 while the action takes input.
    pub state_enabled: usize,
    /// Action state: a byte whose bit 0 blocks the pressed bit.
    pub state_blocked: usize,
    /// Ped / vehicle: their u32 handle; vehicle: its kind byte.
    pub entity_handle: usize,
    pub vehicle_kind: usize,
    /// Input mapper: a byte that is set while the title rebinds.
    pub mapper_rebinding: usize,
    /// Action object: its mappings, `{u32 capacity, u32 count, pointer to
    /// mapping pointers}`.
    pub action_mappings: usize,
    /// Mapping: its first bytes are its class (a vtable pointer), then the
    /// pointer to its source list, and its binding id (u32).
    pub mapping_sources: usize,
    pub mapping_binding: usize,
    /// Source list: `{u32 capacity, u32 count, pointer to entries}`; an entry
    /// is `{u32 source, u32 second source, u32 mode}`.
    pub list_count: usize,
    pub list_entries: usize,
    pub entry_size: usize,
    /// An entry's "no second source".
    pub no_second: u32,
    /// The most entries a list the controls make may hold.
    pub list_most: usize,
    /// Event queue: the flags of a key going down and up.
    pub event_down: u32,
    pub event_up: u32,
}

/// The pad's sources in the mapper's numbering (the hidden mappings are
/// recognised by them).
#[derive(Debug, Clone, Copy)]
pub struct PadSources {
    pub up: u32,
    pub right: u32,
    pub down: u32,
    pub left: u32,
    pub lb: u32,
    pub l3: u32,
    pub r3: u32,
}

impl PadSources {
    /// Every source the source lookup watches.
    pub fn watched(&self) -> [u32; 7] {
        [
            self.lb, self.l3, self.r3, self.left, self.up, self.down, self.right,
        ]
    }
}

/// The native controls' addresses for one build (RVAs).
#[derive(Debug, Clone, Copy)]
pub struct Controls {
    /// BLAKE3 of the original executable, hex.
    pub blake3: &'static str,

    /// The row read: (count, rows, index) -> row; readers hold the action
    /// state in rdi (current, previous) or rsi (history).
    pub row_read: u32,
    pub row_read_current: Site,
    pub row_read_previous: Site,
    pub row_read_history: [Site; 5],
    /// The pressed-bit read: (action) -> bool.
    pub digital_press: u32,
    pub digital_calls: [Site; 39],
    pub digital_jumps: [Site; 2],
    /// The held-input watcher's pressed-bit read.
    pub hold_watch: Site,

    /// Pad writers: button (device, index, raw), trigger (device, axis, raw,
    /// dead zone, limit), sticks (device, x, y). The right stick's call is
    /// made once per input frame on the title's input thread: the tick runs there.
    pub write_button: u32,
    pub write_trigger: u32,
    pub write_left_stick: u32,
    pub write_right_stick: u32,
    pub button_calls: [Site; 14],
    pub left_trigger_call: Site,
    pub right_trigger_call: Site,
    pub left_stick_call: Site,
    pub right_stick_call: Site,

    /// The right stick's call passes x and y in xmm1 / xmm2: the bytes
    /// before it that load them (the frame step may change them).
    pub right_stick_args: Prologue,

    /// The mapper's per-source lookup (table, out, &source) and its call
    /// sites; of those, the two in the mapping walk, where r12 holds the
    /// mapping's slot (the code right after each reads it).
    pub source_lookup: u32,
    pub source_lookup_calls: [Site; 12],
    pub source_lookup_walk: [u32; 2],
    pub source_lookup_walk_after: [Prologue; 2],
    /// The title's "mappings changed" byte. Its control update clears the
    /// byte (`mappings_changed_clear`: the whole function, so its bytes
    /// pin the address) and then makes the call that applies its own
    /// queued control changes and sets the byte when one changed a mapping
    /// (`mappings_changed_call`). While the byte is set the title files its
    /// prompts under their actions' sources again.
    pub mappings_changed: u32,
    pub mappings_changed_clear: Prologue,
    pub mappings_changed_call: Site,
    pub pad_sources: PadSources,
    /// Mappings outside the action table that belong with an action: by
    /// binding id, the action whose native key they go to.
    pub hidden_by_binding: &'static [(u32, &'static str)],
    /// The door / safe keypad's mappings: by binding id, the key they go to.
    pub keypad_by_binding: &'static [(u32, u16)],
    /// Class (vtable) RVAs: a mapping's three kinds, the mapper, the
    /// keyboard device. Checked before the mapper is touched.
    pub mapping_classes: [u32; 3],
    pub mapper_class: u32,
    pub keyboard_class: u32,

    /// The action hash table (`actions` u32 hashes, static data), and an
    /// entry it must hold: (index, name).
    pub action_hashes: u32,
    pub actions: usize,
    pub hash_check: (usize, &'static str),
    /// Data: the player's control object, the local player pointer, the
    /// input clock (ms, u32), the input mapper, the keyboard device (stage B).
    pub pad_one: u32,
    pub local_player: u32,
    pub input_clock: u32,
    pub mapper: u32,
    pub keyboard_device: u32,

    /// Called by the tick: (actions, scheme, index, scheme) -> action;
    /// (ped, 1) -> control object; (handle) -> vehicle; (handle) -> driver.
    pub resolve_action: Prologue,
    pub gameplay_pad_of_ped: Prologue,
    pub vehicle_of_ped: Prologue,
    pub driver_of_vehicle: Prologue,
    /// The title's read of the action array (count, pointer, object size) in
    /// its mapping rebuild: pins `pad_action_count` and `action_stride`.
    pub action_array_read: Prologue,
    /// Stage B: the event queue push, the keyboard device's id and attach,
    /// the routing rebuild, the title's allocator.
    pub push_event: Prologue,
    pub get_device_id: Prologue,
    pub attach_device: Prologue,
    pub mark_routing_dirty: Prologue,
    pub alloc: Prologue,

    pub layout: Layout,
    /// `weapon:` targets: the equip function and the player's inventory.
    pub weapons: weapons::Weapons,
    /// The menu mouse (stage D): an optional group, checked on its own
    /// ([`menu::Menu::verify`]), not by [`Controls::verify`].
    pub menu: menu::Menu,
}

const ROW_READ: u32 = 0x04DB_8680;
const DIGITAL_PRESS: u32 = 0x007C_CB90;
const WRITE_BUTTON: u32 = 0x0439_EEB0;
const WRITE_TRIGGER: u32 = 0x0439_EEF0;
const WRITE_LEFT_STICK: u32 = 0x001F_EC90;
const WRITE_RIGHT_STICK: u32 = 0x020C_D2B0;
const SOURCE_LOOKUP: u32 = 0x0509_1FF0;

const fn calls<const N: usize>(at: [u32; N], target: u32) -> [Site; N] {
    let mut out = [call(0, target); N];
    let mut i = 0;
    while i < N {
        out[i] = call(at[i], target);
        i += 1;
    }
    out
}

/// The "Xbox Series master" build (`crate::KNOWN_BUILDS`).
pub const SERIES_MASTER: Controls = Controls {
    blake3: "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93",
    row_read: ROW_READ,
    row_read_current: call(0x04DB_8656, ROW_READ),
    row_read_previous: call(0x0501_BD26, ROW_READ),
    row_read_history: calls(
        [
            0x004B_7E1E,
            0x00B6_0186,
            0x00B6_0298,
            0x00BE_9C60,
            0x043A_2526,
        ],
        ROW_READ,
    ),
    digital_press: DIGITAL_PRESS,
    digital_calls: calls(
        [
            0x0042_D83C,
            0x0042_D967,
            0x0042_D9C1,
            0x0042_DA48,
            0x0042_DAB0,
            0x006A_C790,
            0x007C_CB76,
            0x0088_0687,
            0x0088_077F,
            0x0094_F143,
            0x0097_C28B,
            0x00A2_5296,
            0x00BC_11A5,
            0x00BC_4EFB,
            0x00CD_C8C9,
            0x0159_56A5,
            0x0159_56DD,
            0x018A_80BE,
            0x018A_80FA,
            0x018A_91F1,
            0x0204_0C03,
            0x0204_2A1A,
            0x0204_2C24,
            0x0204_2CF5,
            0x02EA_E375,
            0x02FE_0F66,
            0x0305_1B7E,
            0x0305_1BBB,
            0x0305_1ECF,
            0x0305_1F07,
            0x036A_C160,
            0x036B_62B8,
            0x036C_3343,
            0x0382_246F,
            0x0430_D6A6,
            0x0465_31C5,
            0x0466_42D3,
            0x0475_6414,
            0x0475_6450,
        ],
        DIGITAL_PRESS,
    ),
    digital_jumps: [
        jump(0x0223_DA40, DIGITAL_PRESS),
        jump(0x04AC_D9D5, DIGITAL_PRESS),
    ],
    hold_watch: call(0x04FA_545A, DIGITAL_PRESS),
    write_button: WRITE_BUTTON,
    write_trigger: WRITE_TRIGGER,
    write_left_stick: WRITE_LEFT_STICK,
    write_right_stick: WRITE_RIGHT_STICK,
    button_calls: calls(
        [
            0x007A_4339,
            0x007A_4350,
            0x007A_4364,
            0x007A_4378,
            0x007A_438C,
            0x007A_43A0,
            0x007A_43B4,
            0x007A_43CB,
            0x007A_43E2,
            0x007A_43F6,
            0x007A_440A,
            0x007A_4421,
            0x007A_4438,
            0x007A_444E,
        ],
        WRITE_BUTTON,
    ),
    left_trigger_call: call(0x007A_4494, WRITE_TRIGGER),
    right_trigger_call: call(0x007A_44DD, WRITE_TRIGGER),
    left_stick_call: call(0x007A_4671, WRITE_LEFT_STICK),
    right_stick_call: call(0x007A_4689, WRITE_RIGHT_STICK),
    // vmovss xmm1, [rsi+0x4a0]; vmovss xmm2, [rsi+0x4a4]; mov rcx, rsi
    right_stick_args: Prologue {
        at: 0x007A_4676,
        bytes: &[
            0xc5, 0xfa, 0x10, 0x8e, 0xa0, 0x04, 0, 0, 0xc5, 0xfa, 0x10, 0x96, 0xa4, 0x04, 0, 0,
            0x48, 0x89, 0xf1,
        ],
    },
    source_lookup: SOURCE_LOOKUP,
    source_lookup_calls: calls(
        [
            0x001D_688A,
            0x001D_694B,
            0x00EE_B022,
            0x00EE_B14C,
            0x00EE_B209,
            0x010E_6C5A,
            0x01B7_ED1F,
            0x041C_BBFA,
            0x041C_BD28,
            0x041C_C9D5,
            0x041C_CA84,
            0x054C_F830,
        ],
        SOURCE_LOOKUP,
    ),
    mappings_changed: 0x0AB7_B151,
    // mov byte [rip+0x089484CA], 0; ret
    mappings_changed_clear: Prologue {
        at: 0x0223_2C80,
        bytes: &[0xc6, 0x05, 0xca, 0x84, 0x94, 0x08, 0x00, 0xc3],
    },
    mappings_changed_call: call(0x0223_3011, 0x01C8_2210),
    source_lookup_walk: [0x001D_688A, 0x001D_694B],
    // mov eax, [rsp+0x34]; mov r8, [r12]: the walk reads the mapping slot after the lookup.
    source_lookup_walk_after: [
        Prologue {
            at: 0x001D_688F,
            bytes: &[0x8b, 0x44, 0x24, 0x34, 0x4d, 0x8b, 0x04, 0x24],
        },
        Prologue {
            at: 0x001D_6950,
            bytes: &[0x8b, 0x44, 0x24, 0x34, 0x4d, 0x8b, 0x04, 0x24],
        },
    ],
    pad_sources: PadSources {
        up: 0x3000,
        right: 0x3001,
        down: 0x3002,
        left: 0x3003,
        lb: 0x3008,
        l3: 0x300A,
        r3: 0x300D,
    },
    hidden_by_binding: &[
        (0x20103, "PHONE"),
        (0x2021E, "PHONE"),
        (0x20234, "SELECT_RADAR_MODE"),
        (0x2013A, "MAINTAIN_RADAR_MODE"),
        (0x200A1, "REVEAL_HUD"),
    ],
    keypad_by_binding: &[
        (0x201F6, 0x57),
        (0x2010E, 0x53),
        (0x2014A, 0x41),
        (0x20269, 0x44),
    ],
    mapping_classes: [0x065B_4C80, 0x065B_4E00, 0x065B_4F20],
    mapper_class: 0x065B_4A10,
    keyboard_class: 0x065F_2100,
    action_hashes: 0x0619_1240,
    actions: 0x35a,
    hash_check: (0x33, "INPUT_ATTACK"),
    pad_one: 0x0AB7_78D0,
    local_player: 0x0AB5_6E38,
    input_clock: 0x09AB_1C74,
    mapper: 0x0AB7_7B90,
    keyboard_device: 0x09AB_1BC0,
    resolve_action: Prologue {
        at: 0x0501_BDD0,
        bytes: &[
            0x66, 0x45, 0x85, 0xc0, 0x48, 0x89, 0xc8, 0x0f, 0x95, 0xc1, 0x45, 0x84,
        ],
    },
    gameplay_pad_of_ped: Prologue {
        at: 0x0507_18B0,
        bytes: &[
            0xe9, 0x0b, 0, 0, 0, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc,
            0x56, 0x57, 0x53, 0x48,
        ],
    },
    vehicle_of_ped: Prologue {
        at: 0x04DD_7510,
        bytes: &[
            0x48, 0x83, 0xec, 0x28, 0xe8, 0x27, 0, 0, 0, 0x48, 0x85, 0xc0, 0x74, 0x0f,
        ],
    },
    driver_of_vehicle: Prologue {
        at: 0x04EB_3750,
        bytes: &[
            0x48, 0x83, 0xec, 0x28, 0xe8, 0x27, 0, 0, 0, 0x48, 0x85, 0xc0, 0x74, 0x10,
        ],
    },
    // mov eax, [count]; test rax, rax; je; mov rsi, [actions]; imul rdi, rax, 0x160
    action_array_read: Prologue {
        at: 0x0140_52A8,
        bytes: &[
            0x8b, 0x05, 0x26, 0x29, 0x77, 0x09, 0x48, 0x85, 0xc0, 0x74, 0x26, 0x48, 0x8b, 0x35,
            0x1e, 0x29, 0x77, 0x09, 0x48, 0x69, 0xf8, 0x60, 0x01, 0, 0,
        ],
    },
    push_event: Prologue {
        at: 0x041C_94D0,
        bytes: &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8d, 0x71, 0x08, 0x48,
        ],
    },
    get_device_id: Prologue {
        at: 0x0545_79F0,
        bytes: &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0x48, 0x8d, 0x0d, 0xc9,
        ],
    },
    attach_device: Prologue {
        at: 0x041C_9310,
        bytes: &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x80, 0xf9, 0x1f, 0x0f, 0x87,
        ],
    },
    mark_routing_dirty: Prologue {
        at: 0x01BA_5250,
        bytes: &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x8d, 0x79, 0x08, 0x48, 0x89,
        ],
    },
    alloc: Prologue {
        at: 0x04D9_C140,
        bytes: &[
            0x48, 0x89, 0xc8, 0x48, 0x89, 0xd1, 0x48, 0x89, 0xc2, 0xe9, 0x12, 0,
        ],
    },
    layout: Layout {
        pad_action_count: 0x304,
        pad_actions: 0x308,
        pad_scheme: 0x2A45,
        pad_bindings: 0x2A50,
        action_state: 0xD0,
        action_stride: 0x160,
        action_flags: 0x158,
        action_digital_bit: 0x2,
        state_enabled: 0x45,
        state_blocked: 0x46,
        entity_handle: 0x9C,
        vehicle_kind: 0xFA,
        mapper_rebinding: 0x2788,
        action_mappings: 0x0,
        mapping_sources: 0x10,
        mapping_binding: 0x18,
        list_count: 0x4,
        list_entries: 0x8,
        entry_size: 12,
        no_second: 0xF000,
        list_most: 4,
        event_down: 7,
        event_up: 11,
    },
    weapons: weapons::SERIES_MASTER,
    menu: menu::SERIES_MASTER,
};

/// Builds with native controls.
pub const BUILDS: &[Controls] = &[SERIES_MASTER];

/// The native controls' addresses for the build with this BLAKE3 hash.
pub fn for_build(blake3_hex: &str) -> Option<&'static Controls> {
    BUILDS
        .iter()
        .find(|c| c.blake3.eq_ignore_ascii_case(blake3_hex))
}

/// Jenkins one-at-a-time hash of the lower-cased name: how the title keys
/// its action table.
pub fn joaat(name: &str) -> u32 {
    let mut h = 0u32;
    for b in name.bytes() {
        h = h.wrapping_add(u32::from(b.to_ascii_lowercase()));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// Whether `code` (at RVA `at`) is the branch `site` describes.
pub fn is_site(code: &[u8], site: &Site) -> bool {
    let opcode = match site.kind {
        Kind::Call => 0xE8,
        Kind::Jump => 0xE9,
    };
    code.len() >= 5
        && code[0] == opcode
        && i64::from(site.at)
            + 5
            + i64::from(i32::from_le_bytes([code[1], code[2], code[3], code[4]]))
            == i64::from(site.target)
}

impl Controls {
    /// Every hooked branch, by group. Stage A hooks the row reads, the
    /// pressed-bit reads and the right stick's call; the rest are checked
    /// now so a later stage never installs half.
    pub fn sites(&self) -> Vec<(&'static str, Site)> {
        let mut v = vec![
            ("row read (current)", self.row_read_current),
            ("row read (previous)", self.row_read_previous),
        ];
        v.extend(
            self.row_read_history
                .iter()
                .map(|&s| ("row read (history)", s)),
        );
        v.extend(self.digital_calls.iter().map(|&s| ("pressed bit", s)));
        v.extend(
            self.digital_jumps
                .iter()
                .map(|&s| ("pressed bit (tail jump)", s)),
        );
        v.push(("pressed bit (hold watcher)", self.hold_watch));
        v.extend(self.button_calls.iter().map(|&s| ("pad button writer", s)));
        v.push(("pad trigger writer (left)", self.left_trigger_call));
        v.push(("pad trigger writer (right)", self.right_trigger_call));
        v.push(("pad left stick writer", self.left_stick_call));
        v.push(("pad right stick writer", self.right_stick_call));
        v.extend(
            self.source_lookup_calls
                .iter()
                .map(|&s| ("source lookup", s)),
        );
        v.push((
            "control update (mapping changes)",
            self.mappings_changed_call,
        ));
        v
    }

    /// Every function the controls call, by name, and the code around two
    /// hooked calls whose registers the hooks read or change.
    pub fn prologues(&self) -> [(&'static str, Prologue); 14] {
        [
            ("resolve action", self.resolve_action),
            ("gameplay pad of ped", self.gameplay_pad_of_ped),
            ("vehicle of ped", self.vehicle_of_ped),
            ("driver of vehicle", self.driver_of_vehicle),
            ("action array read", self.action_array_read),
            ("push event", self.push_event),
            ("get device id", self.get_device_id),
            ("attach device", self.attach_device),
            ("mark routing dirty", self.mark_routing_dirty),
            ("alloc", self.alloc),
            ("right stick arguments", self.right_stick_args),
            ("mapping walk slot read", self.source_lookup_walk_after[0]),
            ("mapping walk slot read", self.source_lookup_walk_after[1]),
            ("mappings-changed clear", self.mappings_changed_clear),
        ]
    }

    /// The action hash table's entry `index` in `image` (indexed by RVA).
    pub fn action_hash(&self, image: &[u8], index: usize) -> Option<u32> {
        let at = self.action_hashes as usize + 4 * index;
        image
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// What in `image` (the mapped image, indexed by RVA) differs from this
    /// build: one line per branch, prologue, table entry or data address
    /// that does not match. Empty: everything matches.
    pub fn verify(&self, image: &[u8]) -> Vec<String> {
        let mut bad = Vec::new();
        for (what, site) in self.sites() {
            let at = site.at as usize;
            match image.get(at..at + 5) {
                Some(code) if is_site(code, &site) => {}
                Some(code) => bad.push(format!(
                    "{what} at {:#x}: {code:02x?}, not a {:?} to {:#x}",
                    site.at, site.kind, site.target
                )),
                None => bad.push(format!("{what} at {:#x}: outside the image", site.at)),
            }
        }
        for (what, p) in self.prologues() {
            let at = p.at as usize;
            match image.get(at..at + p.bytes.len()) {
                Some(code) if code == p.bytes => {}
                Some(code) => bad.push(format!("{what} at {:#x}: starts {code:02x?}", p.at)),
                None => bad.push(format!("{what} at {:#x}: outside the image", p.at)),
            }
        }
        let (index, name) = self.hash_check;
        match self.action_hash(image, index) {
            Some(h) if h == joaat(name) => {}
            Some(h) => bad.push(format!(
                "action table entry {index:#x} is {h:#010x}, not {name}"
            )),
            None => bad.push(format!(
                "action table at {:#x}: outside the image",
                self.action_hashes
            )),
        }
        if self.action_hash(image, self.actions - 1).is_none() {
            bad.push(format!(
                "action table at {:#x}: shorter than {} entries",
                self.action_hashes, self.actions
            ));
        }
        let data = [
            ("player control", self.pad_one),
            ("local player", self.local_player),
            ("input clock", self.input_clock),
            ("input mapper", self.mapper),
            ("keyboard device", self.keyboard_device),
            ("mapping class", self.mapping_classes[0]),
            ("mapping class", self.mapping_classes[1]),
            ("mapping class", self.mapping_classes[2]),
            ("mapper class", self.mapper_class),
            ("keyboard class", self.keyboard_class),
        ];
        for (what, at) in data {
            if at as usize + 8 > image.len() {
                bad.push(format!("{what} at {at:#x}: outside the image"));
            }
        }
        if self.mapper as usize + self.layout.mapper_rebinding >= image.len() {
            bad.push(format!(
                "input mapper's rebind flag at {:#x}: outside the image",
                self.mapper as usize + self.layout.mapper_rebinding
            ));
        }
        // The clear is `mov byte [rip+disp], 0; ret`: its operand is the byte.
        let clear = self.mappings_changed_clear;
        let operand = clear.bytes.get(2..6).map(|d| {
            i64::from(clear.at) + 7 + i64::from(i32::from_le_bytes([d[0], d[1], d[2], d[3]]))
        });
        if operand != Some(i64::from(self.mappings_changed)) {
            bad.push(format!(
                "mappings-changed byte at {:#x}: not what its clear at {:#x} writes",
                self.mappings_changed, clear.at
            ));
        }
        if self.mappings_changed as usize >= image.len() {
            bad.push(format!(
                "mappings-changed byte at {:#x}: outside the image",
                self.mappings_changed
            ));
        }
        for &w in &self.source_lookup_walk {
            if !self.source_lookup_calls.iter().any(|s| s.at == w) {
                bad.push(format!("mapping walk at {w:#x}: not a source lookup call"));
            }
        }
        self.weapons.verify(image, &mut bad);
        bad
    }
}

#[cfg(test)]
mod tests;
