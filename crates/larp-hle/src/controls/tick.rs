//! Ported from truekeys (crates/controls/src/lib.rs `tick`, MIT, Copyright (c)
//! 2026 the truekeys contributors, github.com/FiveNine/truekeys @ af58f67). The
//! licence is in `super`. larp's changes: fixed-size state (the step runs on
//! the title's input thread every frame and allocates nothing), notes for
//! the log instead of writing it, `pad:` targets merged with a real
//! controller (`output`), and stand-in keys handed over per key. The step
//! works out what the held keys drive through the sections (taps, toggles,
//! layers, the throttle level), the key events for the title's own queue
//! (`key:` targets and natively bound mouse buttons), the pad from `pad:`
//! targets, the weapon wheel's pointer, the mouse as the stick in lockpick
//! minigames, `weapon:` targets ([`tick_weapons`](self)), the `[map]` layer,
//! and who has the mouse ([`super::owner`]).

use super::config::{Chain, Config, LEVEL, WeaponOp, What};
use super::inject::{Drive, RING, SLOTS};
use super::keys::{CODES, Pad, WHEEL_DOWN, WHEEL_UP, is_mouse_button};
pub use super::note::{Note, Refusal};
use super::output::{PadOut, STAND_IN_KEYS};
use super::owner::{self, Owner};
use super::sampling::Sample;
use super::state::{Title, state_index, state_name};
use super::weapons::{Found, ScanError, Slots, TAP_ACTIONS, TAP_WIDTH};

/// Action ids the step can drive (the title's table has fewer).
pub const MAX_ACTIONS: usize = 1024;
/// The stick actions of the lockpick minigames, left then right stick, then the single stick.
pub const MINIGAME_ACTIONS: [&str; 6] = [
    "LOCKPICK_LEFT_LR",
    "LOCKPICK_LEFT_UD",
    "LOCKPICK_RIGHT_LR",
    "LOCKPICK_RIGHT_UD",
    "LOCKPICK_SINGLE_STICK_LR",
    "LOCKPICK_SINGLE_STICK_UD",
];

/// A bindings file as the step uses it.
pub struct Loaded {
    /// Changes with each load: the step drops its taps and toggles then.
    pub generation: u64,
    pub cfg: Config,
    /// Every key the file names (the keys worth looking at).
    pub keys: Vec<u16>,
    /// Keys whose native binding is the weapon wheel's (they hold [wheel] up too).
    pub wheel_keys: Vec<u16>,
    /// [`MINIGAME_ACTIONS`]' ids.
    pub minigame: [Option<u16>; 6],
    /// The weapon wheel's action, and its pointer's actions ([`WHEEL_AXES`]: x, x, y, y).
    pub wheel: Option<u16>,
    pub wheel_axes: [Option<u16>; 4],
    /// The actions `weapon:` presses tap ([`TAP_ACTIONS`]; a name the
    /// title's table lacks is None and the others still tap).
    pub weapon_taps: [[Option<u16>; TAP_WIDTH]; 4],
}

/// The weapon wheel's pointer actions: the x axes, then the y axes (+ down).
pub const WHEEL_AXES: [&str; 4] = [
    "HUD_QUICK_SELECT_RIGHT_AXIS_X",
    "RADIAL_MENU_NAV_LR",
    "HUD_QUICK_SELECT_RIGHT_AXIS_Y",
    "RADIAL_MENU_NAV_UD",
];

impl Loaded {
    /// `cfg` with its actions already resolved; `find` names action ids.
    pub fn new(generation: u64, cfg: Config, find: impl Fn(&str) -> Option<usize>) -> Loaded {
        let keys = cfg
            .keys()
            .into_iter()
            .filter(|&c| usize::from(c) < CODES)
            .collect();
        let wheel_keys = cfg
            .keybind
            .iter()
            .filter(|(n, _)| n == "OPEN_WHEEL_MENU")
            .map(|(_, c)| *c)
            .collect();
        let id = |n: &str| {
            find(n)
                .filter(|&id| id < MAX_ACTIONS)
                .and_then(|id| u16::try_from(id).ok())
        };
        Loaded {
            generation,
            keys,
            wheel_keys,
            minigame: MINIGAME_ACTIONS.map(id),
            wheel: id("OPEN_WHEEL_MENU"),
            wheel_axes: WHEEL_AXES.map(id),
            weapon_taps: TAP_ACTIONS.map(|names| {
                let mut ids = [None; TAP_WIDTH];
                for (to, n) in ids.iter_mut().zip(names) {
                    *to = id(n);
                }
                ids
            }),
            cfg,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct KeySet([u64; CODES.div_ceil(64)]);

impl KeySet {
    fn set(&mut self, c: u16) {
        self.0[usize::from(c >> 6)] |= 1 << (c & 63);
    }

    fn has(&self, c: u16) -> bool {
        usize::from(c) < CODES && self.0[usize::from(c >> 6)] & (1 << (c & 63)) != 0
    }

    fn clear(&mut self, c: u16) {
        self.0[usize::from(c >> 6)] &= !(1 << (c & 63));
    }
}

/// Up to 16 section indexes (the layers that are on).
#[derive(Default)]
struct Sections {
    at: [usize; 16],
    n: usize,
}

impl Sections {
    fn add(&mut self, i: usize) {
        if self.n < self.at.len() && !self.at[..self.n].contains(&i) {
            self.at[self.n] = i;
            self.n += 1;
        }
    }

    fn has(&self, i: usize) -> bool {
        self.at[..self.n].contains(&i)
    }
}

#[derive(Clone, Copy, Default)]
struct Hist {
    id: u16,
    ring: [(f32, u32); RING],
    n: u8,
}

const NO_HIST: u8 = u8::MAX;

/// The step's state between frames.
pub struct Tick {
    generation: u64,
    state: &'static str,
    kind: u8,
    /// Keys held last frame.
    down: KeySet,
    /// Keys whose `toggle:` targets are on: (key, section, binding).
    toggled: [(u16, usize, usize); 16],
    toggled_n: usize,
    /// `tap:` targets running: (action, value, from ms, until ms).
    taps: [(u16, f32, u64, u64); 64],
    taps_n: usize,
    /// Mouse wheel: notch key held until (ms), notches waiting, next notch from (ms).
    wheel_until: [u64; 2],
    wheel_queue: i32,
    wheel_next: u64,
    throttle: f32,
    throttle_used_ms: u64,
    frame: u32,
    minigame: bool,
    minigame_stick: (f32, f32),
    values: [f32; MAX_ACTIONS],
    last: [f32; MAX_ACTIONS],
    /// Value changes per action (value, input-clock ms), for 3 s after it goes back to 0.
    hist: [Hist; SLOTS],
    hist_n: usize,
    hist_of: [u8; MAX_ACTIONS],
    drive: [Drive; SLOTS],
    drive_n: usize,
    notes: [Note; 8],
    notes_n: usize,
    /// The attached keyboard's id (key events go to it), whether native
    /// input is live, and whether the pass gave up (the title's lists are
    /// its own: a `key:` target presses a key nothing reads).
    kb: Option<u8>,
    native_live: bool,
    gave_up: bool,
    /// Key events: keys down in the title's queue, and `tap:` key targets running.
    virt_down: KeySet,
    key_taps: [(u16, u64, u64); 32],
    key_taps_n: usize,
    /// `tap:` pad targets running, and this frame's pad.
    pad_taps: [(Pad, u64, u64); 32],
    pad_taps_n: usize,
    pad: PadOut,
    /// The weapon wheel: when a key last held it (ms), its pointer, open last frame.
    wheel_key_ms: Option<u64>,
    wheel_ptr: (f32, f32),
    wheel_was_open: bool,
    /// Stand-in keys taken this frame (bit i: `STAND_IN_KEYS[i]`).
    taken: u32,
    /// Weapon slots, the last inventory read and why it failed, this
    /// frame's `weapon:` presses, and whether a skipped wheel step was noted.
    slots: Slots,
    found: Found,
    inventory_err: Option<ScanError>,
    weapon_ops: [WeaponOp; 8],
    weapon_ops_n: usize,
    wheel_step_noted: bool,
    /// Who has the mouse this frame, and whether the player aims.
    owner: Owner,
    aiming: bool,
    /// The menu mouse ([`tick_menu`]).
    menu: tick_menu::MenuMouse,
}

impl Tick {
    pub fn new() -> Box<Tick> {
        Box::new(Tick {
            generation: u64::MAX,
            state: "",
            kind: 0,
            down: KeySet::default(),
            toggled: [(0, 0, 0); 16],
            toggled_n: 0,
            taps: [(0, 0.0, 0, 0); 64],
            taps_n: 0,
            wheel_until: [0; 2],
            wheel_queue: 0,
            wheel_next: 0,
            throttle: 1.0,
            throttle_used_ms: 0,
            frame: 1,
            minigame: false,
            minigame_stick: (0.0, 0.0),
            values: [0.0; MAX_ACTIONS],
            last: [0.0; MAX_ACTIONS],
            hist: [Hist::default(); SLOTS],
            hist_n: 0,
            hist_of: [NO_HIST; MAX_ACTIONS],
            drive: [Drive::default(); SLOTS],
            drive_n: 0,
            notes: [Note::TogglesOff; 8],
            notes_n: 0,
            kb: None,
            native_live: false,
            gave_up: false,
            virt_down: KeySet::default(),
            key_taps: [(0, 0, 0); 32],
            key_taps_n: 0,
            pad_taps: [(Pad::LeftTrigger, 0, 0); 32],
            pad_taps_n: 0,
            pad: PadOut::default(),
            wheel_key_ms: None,
            wheel_ptr: (0.0, 0.0),
            wheel_was_open: false,
            taken: 0,
            slots: Slots::default(),
            found: Found::default(),
            inventory_err: None,
            weapon_ops: [WeaponOp::Next; 8],
            weapon_ops_n: 0,
            wheel_step_noted: false,
            owner: Owner::Camera,
            aiming: false,
            menu: tick_menu::MenuMouse::new(),
        })
    }

    /// The native binding's state for the next step: the attached keyboard
    /// (key events go to it) and whether native input is live (every
    /// stand-in key is taken then).
    pub fn set_native(&mut self, keyboard: Option<u8>, live: bool) {
        self.kb = keyboard;
        self.native_live = live;
    }

    /// The native binding gave up: a binding made only of `key:` targets
    /// leaves its stand-in key to the pad again.
    pub fn set_gave_up(&mut self, gave_up: bool) {
        self.gave_up = gave_up;
    }

    /// The last step's pad, and the stand-in keys it took.
    pub fn pad(&self) -> (&PadOut, u32) {
        (&self.pad, self.taken)
    }

    /// Who had the mouse in the last step, and whether the player aimed.
    pub fn mouse(&self) -> (Owner, bool) {
        (self.owner, self.aiming)
    }

    /// The player's state at the last step (a section name).
    pub fn state_name(&self) -> &'static str {
        self.state
    }

    /// What the last step told the log.
    pub fn notes(&self) -> &[Note] {
        &self.notes[..self.notes_n]
    }

    fn note(&mut self, n: Note) {
        if self.notes_n < self.notes.len() {
            self.notes[self.notes_n] = n;
            self.notes_n += 1;
        }
    }

    fn add(&mut self, id: usize, v: f32) {
        if let Some(x) = self.values.get_mut(id) {
            *x += v;
        }
    }

    fn level(&self, v: f32) -> f32 {
        if v == LEVEL { self.throttle } else { v }
    }

    /// One frame: what the held keys and the mouse drive now. Returns the
    /// actions to publish (every one with a value now or last frame, or a
    /// recent change), each with its state in the title.
    pub fn step(&mut self, l: &Loaded, s: &Sample, now: u64, title: &mut impl Title) -> &[Drive] {
        self.notes_n = 0;
        self.pad = PadOut::default();
        let mut virt = KeySet::default();
        let cfg = &l.cfg;
        if l.generation != self.generation {
            self.generation = l.generation;
            self.toggled_n = 0;
            self.taps_n = 0;
            self.key_taps_n = 0;
            self.pad_taps_n = 0;
        }

        // Scroll notches become key presses one at a time: each lasts wheel_ms,
        // then the key stays up for a gap; at most 2 notches wait.
        if s.wheel != 0 {
            if self.wheel_queue.signum() != s.wheel.signum() {
                self.wheel_queue = 0;
            }
            self.wheel_queue = (self.wheel_queue + s.wheel).clamp(-2, 2);
        }
        if self.wheel_queue != 0 && now >= self.wheel_next {
            let i = usize::from(self.wheel_queue < 0);
            self.wheel_until[i] = now + cfg.wheel_ms;
            self.wheel_next = now + cfg.wheel_ms + cfg.wheel_gap_ms;
            self.wheel_queue -= self.wheel_queue.signum();
        }
        let mut held = KeySet::default();
        for &c in &l.keys {
            let down = match c {
                WHEEL_UP => now < self.wheel_until[0],
                WHEEL_DOWN => now < self.wheel_until[1],
                c => s.down(c),
            };
            if down {
                held.set(c);
            }
        }
        // The player's state; toggles end with it.
        let p = title.play_state();
        let state = state_name(cfg, p);
        if state != self.state || (p.in_vehicle && p.kind != self.kind) {
            self.note(Note::State {
                state: state_index(state),
                kind: p.in_vehicle.then_some(p.kind),
            });
            self.state = state;
            self.kind = p.kind;
            if self.toggled_n > 0 {
                self.toggled_n = 0;
                self.note(Note::TogglesOff);
            }
        }

        // The world map: [map] in front, and the mouse is its (`crate::mapmouse`).
        let map_open = title.map_open();

        // Lockpick minigames: open while the title reads their stick actions.
        let mut states = [0usize; 6];
        for (st, id) in states.iter_mut().zip(l.minigame) {
            *st = id
                .and_then(|id| title.action_state(usize::from(id)))
                .unwrap_or(0);
        }
        let seen = title.minigame(states, self.frame);
        let minigame = seen != 0 && self.frame.wrapping_sub(seen) <= 6;
        self.frame = self.frame.wrapping_add(1).max(1);
        if minigame != self.minigame {
            self.minigame = minigame;
            self.minigame_stick = (0.0, 0.0);
            self.note(Note::Minigame(minigame));
        }

        // The menu mouse: the pointer to the title's UI thread, and a click
        // over nothing held back.
        self.menu_mouse(cfg, s, state == "menu" && !map_open, now, title.menu(), &mut held);
        let held_keys = || l.keys.iter().copied().filter(|&c| held.has(c));
        // Natively bound mouse buttons already down in the title's queue keep
        // that meaning until they are let go, though a layer that came on
        // since binds them (a passenger's right button held, then E's
        // [talk]); one pressed while the layer is on is the layer's.
        let mut latched = KeySet::default();
        for c in held_keys() {
            if is_mouse_button(c)
                && self.virt_down.has(c)
                && cfg.keybind.iter().any(|(_, k)| *k == c)
            {
                latched.set(c);
            }
        }

        // The sections asked: [aim] while the aim key is held on foot; [wheel]
        // first while a key holds the weapon wheel; then layers (not for a
        // latched button: it is looked up in `base`).
        let aim = cfg.aim_key.is_some_and(|a| held.has(a));
        let mut chain = cfg.chain(state, aim);
        let wheel_key = held_keys().any(|c| {
            cfg.lookup(&chain, c).is_some_and(Config::holds_wheel) || l.wheel_keys.contains(&c)
        });
        if wheel_key {
            chain = cfg.chain(state, false);
            cfg.with_layer(&mut chain, "wheel");
            self.wheel_key_ms = Some(now);
        }
        let base = chain;
        let mut layers = Sections::default();
        for &(_, sec, bind) in &self.toggled[..self.toggled_n] {
            for t in cfg.targets(sec, bind) {
                if let (What::Layer(n), true) = (&t.what, t.toggle)
                    && let Some(i) = cfg.index(n)
                {
                    layers.add(i);
                }
            }
        }
        if minigame && let Some(i) = cfg.index("minigame") {
            layers.add(i);
        }
        if map_open && let Some(i) = cfg.index("map") {
            layers.add(i);
        }
        put_front(&mut chain, &layers);
        // Held keys' layers, looked up with the others in front (a layer's key can name another).
        let mut held_layers = Sections::default();
        for c in held_keys() {
            let chain = if latched.has(c) { &base } else { &chain };
            for t in cfg.lookup(chain, c).unwrap_or_default() {
                if let (What::Layer(n), false) = (&t.what, t.toggle)
                    && let Some(i) = cfg.index(n)
                    && !layers.has(i)
                {
                    held_layers.add(i);
                }
            }
        }
        put_front(&mut chain, &held_layers);

        // Add up what the held keys drive.
        self.values.fill(0.0);
        let (mut level_used, mut level_step) = (false, 0.0f32);
        for c in held_keys() {
            let chain = if latched.has(c) { &base } else { &chain };
            let Some((sec, bind)) = cfg.find(chain, c) else {
                continue;
            };
            let targets = cfg.targets(sec, bind);
            let pressed = !self.down.has(c);
            if pressed && targets.iter().any(|t| t.toggle) {
                if let Some(i) = self.toggled[..self.toggled_n].iter().position(|t| t.0 == c) {
                    self.toggled.copy_within(i + 1..self.toggled_n, i);
                    self.toggled_n -= 1;
                    self.note(Note::Toggle { key: c, on: false });
                } else if self.toggled_n < self.toggled.len() {
                    self.toggled[self.toggled_n] = (c, sec, bind);
                    self.toggled_n += 1;
                    self.note(Note::Toggle { key: c, on: true });
                }
            }
            for t in targets.iter().filter(|t| !t.toggle) {
                let (on, off) = match t.window {
                    (0, 0) => (now, now + cfg.tap_ms),
                    (from, to) => (now + u64::from(from), now + u64::from(to)),
                };
                match (&t.what, t.tap) {
                    (What::Action(_, Some(id), v), false) => {
                        level_used |= *v == LEVEL;
                        self.add(*id, self.level(*v));
                    }
                    (What::Action(_, Some(id), v), true)
                        if pressed && self.taps_n < self.taps.len() =>
                    {
                        self.taps[self.taps_n] = (*id as u16, self.level(*v), on, off);
                        self.taps_n += 1;
                    }
                    (What::Level(d), _) if pressed => level_step += d,
                    (What::Pad(p), false) => self.pad.add(*p),
                    (What::Pad(p), true) if pressed && self.pad_taps_n < self.pad_taps.len() => {
                        self.pad_taps[self.pad_taps_n] = (*p, on, off);
                        self.pad_taps_n += 1;
                    }
                    (What::Key(k), false) => virt.set(*k),
                    (What::Key(k), true) if pressed && self.key_taps_n < self.key_taps.len() => {
                        self.key_taps[self.key_taps_n] = (*k, on, off);
                        self.key_taps_n += 1;
                    }
                    (What::Weapon(op), _) if pressed => self.queue_weapon(*op),
                    _ => {}
                }
            }
        }
        for i in 0..self.toggled_n {
            let (_, sec, bind) = self.toggled[i];
            for t in cfg.targets(sec, bind).iter().filter(|t| t.toggle) {
                match &t.what {
                    What::Action(_, Some(id), v) => {
                        level_used |= *v == LEVEL;
                        self.add(*id, self.level(*v));
                    }
                    What::Pad(p) => self.pad.add(*p),
                    What::Key(k) => virt.set(*k),
                    _ => {}
                }
            }
        }

        self.weapon_presses(l, now, state == "foot", title);

        // The throttle level: steps from `level:` presses (the next frame has
        // the new level), back to 1 after throttle_reset_ms without a key using it.
        if level_step != 0.0 {
            let pct = (((self.throttle + level_step) * 100.0).round() as i32).clamp(5, 100);
            self.throttle = pct as f32 / 100.0;
            self.note(Note::Throttle(pct as u8));
        }
        if level_used || level_step != 0.0 {
            self.throttle_used_ms = now;
        } else if self.throttle != 1.0
            && now.saturating_sub(self.throttle_used_ms) > cfg.throttle_reset_ms
        {
            self.throttle = 1.0;
            self.note(Note::ThrottleBack);
        }
        let mut kept = 0;
        for i in 0..self.taps_n {
            let (id, v, on, off) = self.taps[i];
            if now < off {
                self.taps[kept] = self.taps[i];
                kept += 1;
                if now >= on {
                    self.add(usize::from(id), v);
                }
            }
        }
        self.taps_n = kept;
        let mut kept = 0;
        for i in 0..self.pad_taps_n {
            let (p, on, off) = self.pad_taps[i];
            if now < off {
                self.pad_taps[kept] = self.pad_taps[i];
                kept += 1;
                if now >= on {
                    self.pad.add(p);
                }
            }
        }
        self.pad_taps_n = kept;
        let mut kept = 0;
        for i in 0..self.key_taps_n {
            let (k, on, off) = self.key_taps[i];
            if now < off {
                self.key_taps[kept] = self.key_taps[i];
                kept += 1;
                if now >= on {
                    virt.set(k);
                }
            }
        }
        self.key_taps_n = kept;

        // A lockpick minigame: the mouse is a stick of its own, held where it
        // is left inside its circle, on the right-stick actions (+ right, + down).
        if minigame && state != "menu" && !map_open {
            let sens = 0.004 * cfg.mouse.wheel_sensitivity;
            let (mut x, mut y) = (
                self.minigame_stick.0 + s.motion.0 as f32 * sens,
                self.minigame_stick.1 + s.motion.1 as f32 * sens,
            );
            let len = (x * x + y * y).sqrt();
            if len > 1.0 {
                (x, y) = (x / len, y / len);
            }
            self.minigame_stick = (x, y);
            for (i, v) in [(2, x), (3, y), (4, x), (5, y)] {
                if let Some(id) = l.minigame[i]
                    && v != 0.0
                {
                    self.add(usize::from(id), v);
                }
            }
        }

        // The weapon wheel, open while a key holds it (its action or the
        // pad's LB): the mouse is its pointer, held where it is left inside
        // its circle from the moment it opens, on the pointer's actions and
        // the right stick (+ right, + down) once it is past 0.3.
        let wheel_open = (wheel_key
            || self.pad.holds_wheel()
            || l.wheel
                .is_some_and(|id| self.values[usize::from(id)] != 0.0))
            && state != "menu"
            && !minigame
            && !map_open;
        let mut pointer = None;
        if wheel_open {
            if !self.wheel_was_open {
                self.wheel_ptr = (0.0, 0.0);
            }
            let sens = 0.004 * cfg.mouse.wheel_sensitivity;
            let (mut x, mut y) = (
                self.wheel_ptr.0 + s.motion.0 as f32 * sens,
                self.wheel_ptr.1 + s.motion.1 as f32 * sens,
            );
            let len = (x * x + y * y).sqrt();
            if len > 1.0 {
                (x, y) = (x / len, y / len);
            }
            self.wheel_ptr = (x, y);
            if len > 0.3 {
                for (i, id) in l.wheel_axes.iter().enumerate() {
                    if let Some(id) = id {
                        self.add(usize::from(*id), if i < 2 { x } else { y });
                    }
                }
                pointer = Some((x, y));
            }
        }
        self.wheel_was_open = wheel_open;
        // One consumer of the mouse; the aim sensitivity while aiming on foot.
        self.owner = owner::of(map_open, state == "menu", minigame, wheel_open);
        self.aiming = aim && state == "foot" && !wheel_open;
        // `pad:RS_*` from keys wins over the pointer.
        self.pad.right = self.pad.right.or(pointer);

        // Key events: natively bound mouse buttons, unless a layer that is
        // on binds the button itself (the radio menu's clicks don't also
        // shoot; a latched button stays down, see `latched`), or the weapon
        // wheel is open or was a moment ago (its clicks pick, they never
        // shoot behind it, latched or not). The title's keyboard device does
        // not see mouse buttons, so they go in as keys.
        let wheel_ui = wheel_key
            || self
                .wheel_key_ms
                .is_some_and(|t| now.saturating_sub(t) < 300);
        let wheel_sec = cfg.index("wheel");
        let layer_binds = |c: u16| {
            layers.at[..layers.n]
                .iter()
                .chain(&held_layers.at[..held_layers.n])
                .any(|&i| cfg.binds(i, c))
        };
        let wheel_binds = |c: u16| wheel_ui && wheel_sec.is_some_and(|i| cfg.binds(i, c));
        for c in held_keys() {
            if is_mouse_button(c)
                && cfg.keybind.iter().any(|(_, k)| *k == c)
                && (latched.has(c) || !layer_binds(c))
                && !wheel_binds(c)
            {
                virt.set(c);
            }
        }
        if self.gave_up {
            // The title's lists are its own: nothing new goes in (a key
            // could still be on a list made before), what is down comes up.
            virt = KeySet::default();
        }
        if let Some(dev) = self.kb {
            for c in 0..0x100u16 {
                let (now_down, was) = (virt.has(c), self.virt_down.has(c));
                if now_down != was {
                    title.push_key(dev, c, now_down);
                }
            }
            self.virt_down = virt;
        }

        // Stand-in keys: taken once native input is live, and before that
        // while the sections bind the key (an empty binding too; one made
        // only of `key:` targets once the title's keyboard is attached and
        // the binding has not given up), so no key presses the pad and does
        // something else.
        self.taken = 0;
        for (i, &k) in STAND_IN_KEYS.iter().enumerate() {
            let uses = cfg.find(&chain, u16::from(k)).is_some_and(|(sec, b)| {
                let t = cfg.targets(sec, b);
                let only_keys = !t.is_empty() && t.iter().all(|t| matches!(t.what, What::Key(_)));
                !only_keys || (self.kb.is_some() && !self.gave_up)
            });
            if self.native_live || uses {
                self.taken |= 1 << i;
            }
        }

        // Keys held now are last frame's next time (a press is seen once).
        self.down = held;
        self.publish_list(title)
    }

    /// Every action with a value now or last frame, or a change in the last 3 s.
    fn publish_list(&mut self, title: &mut impl Title) -> &[Drive] {
        let clock = title.input_clock();
        self.drive_n = 0;
        for id in 0..MAX_ACTIONS {
            let cur = self.values[id].clamp(-1.0, 1.0);
            let prev = self.last[id];
            self.last[id] = cur;
            let mut h = self.hist_of[id];
            if cur == 0.0 && prev == 0.0 && h == NO_HIST {
                continue;
            }
            if h == NO_HIST && cur != 0.0 && self.hist_n < SLOTS {
                h = self.hist_n as u8;
                self.hist[self.hist_n] = Hist {
                    id: id as u16,
                    ..Default::default()
                };
                self.hist_n += 1;
                self.hist_of[id] = h;
            }
            let mut history = Hist::default();
            if h != NO_HIST {
                let e = &mut self.hist[usize::from(h)];
                let n = usize::from(e.n);
                if n == 0 || e.ring[n - 1].0 != cur {
                    if n == RING {
                        e.ring.copy_within(1.., 0);
                        e.ring[RING - 1] = (cur, clock);
                    } else {
                        e.ring[n] = (cur, clock);
                        e.n += 1;
                    }
                }
                let (v, t) = e.ring[usize::from(e.n) - 1];
                if v == 0.0 && clock.wrapping_sub(t) >= 3000 {
                    self.drop_hist(usize::from(h));
                } else {
                    history = *e;
                }
            }
            if self.drive_n < SLOTS
                && let Some(state) = title.action_state(id)
            {
                self.drive[self.drive_n] = Drive {
                    state,
                    id: id as u16,
                    cur,
                    prev,
                    ring: history.ring,
                    ring_n: history.n,
                };
                self.drive_n += 1;
            }
        }
        &self.drive[..self.drive_n]
    }

    fn drop_hist(&mut self, h: usize) {
        self.hist_of[usize::from(self.hist[h].id)] = NO_HIST;
        self.hist_n -= 1;
        if h != self.hist_n {
            self.hist[h] = self.hist[self.hist_n];
            self.hist_of[usize::from(self.hist[h].id)] = h as u8;
        }
    }
}

fn put_front(chain: &mut Chain, sections: &Sections) {
    for &i in &sections.at[..sections.n] {
        chain.put_front(i);
    }
}

#[path = "tick_weapons.rs"]
mod tick_weapons;

#[path = "tick_menu.rs"]
mod tick_menu;

#[cfg(test)]
#[path = "tick_tests.rs"]
mod tests;
