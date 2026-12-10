//! Ported from truekeys (crates/controls/src/config.rs, MIT, Copyright (c) 2026
//! the truekeys contributors, github.com/FiveNine/truekeys @ af58f67). The
//! licence is in `super`. larp's changes: the debug and tool options are
//! read and set aside ([`Config::ignored`]), and section chains are a
//! fixed-size [`Chain`] (the per-frame step allocates nothing).
//!
//! `controls.native.ini`: which keys drive which of the title's actions, per
//! player state.
//!
//! ```text
//! [options]
//! aim_key = Mouse2          # while held, the [aim] section is looked at first
//! tap_ms = 120              # how long a `tap:` target stays on
//! wheel_ms = 120            # how long one mouse-wheel notch holds its key
//! wheel_gap_ms = 130        # key up between two notches (at most 2 notches wait)
//! kind.9 = boat             # vehicle kind byte -> section
//!
//! [groups]                  # names for lists of targets
//! @LS_UP = MOVE_UD*-1 MOVE_UP_ONLY
//!
//! [foot]                    # parent: [common]
//! W = @LS_UP                # key = targets
//! H = tap:OPEN_WHEEL_MENU   # on for tap_ms from the press, however long the key is held
//! J = tap(0-300):A tap(200-320):B   # timed: on from..to ms after the press
//! LShift =                  # empty: the key does nothing here (parents are not asked)
//!
//! [car : vehicle]           # parent named after the colon; `: -` for none
//! ```
//!
//! Targets: `ACTION` (the title's `INPUT_` name without the prefix; value 1),
//! `ACTION*v`, `ACTION*level`, `@GROUP`, `tap:` / `tap(from-to):` / `toggle:`
//! in front of one, `layer:name`, `level:+0.05`, and (later stages) `key:K`,
//! `pad:BUTTON`, `weapon:N`. Values of one action from several keys add up.
//!
//! Lookup for a key: the [aim] section first while the aim key is held on
//! foot, then the state's section and its parents. The first section that
//! names the key decides. A state without a section of its own uses
//! `vehicle` (any vehicle state) or `common`.

pub use super::chain::Chain;
use super::keys::{PAD, Pad, key_code};

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Action name (no `INPUT_`), its index in the title's table once resolved, value.
    Action(String, Option<usize>, f32),
    /// Stage B: a pad input.
    Pad(Pad),
    /// Stage B: a key pressed in the title's own input queue (an alias for a [native] key).
    Key(u16),
    /// `layer:name`: while on, the section `[name]` is looked at first.
    Layer(String),
    /// `level:+0.05` / `level:-0.05`: changes the throttle level by that much on each press.
    Level(f32),
    /// `weapon:1`..`weapon:9`, `weapon:next`, `weapon:prev` (`super::weapons`).
    Weapon(WeaponOp),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponOp {
    Slot(u8),
    Next,
    Prev,
}

/// An action value of `*level` (e.g. `VEH_ACCELERATE*level`): the action gets
/// the throttle level (0.05 to 1, 1 to begin with) instead of a fixed value.
pub const LEVEL: f32 = f32::INFINITY;

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub what: What,
    pub tap: bool,
    /// `tap(from-to):` ms after the press; (0, 0) = `tap:` (from the press for tap_ms).
    pub window: (u32, u32),
    /// `toggle:`: one press turns it on, the next off (off too when the player's state changes).
    pub toggle: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Section {
    pub name: String,
    pub parent: Option<String>,
    pub binds: Vec<(u16, Vec<Target>)>,
}

/// `[mouse]`: `wheel_sensitivity` (the weapon wheel's pointer, the lockpick
/// minigames' stick) and the menu mouse's `menu_*` keys are used. The rest
/// is read and listed in [`Config::elsewhere`]: larp's own settings (F10)
/// stay the camera's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mouse {
    pub camera: CameraMode,
    pub sensitivity: f32,
    pub aim_sensitivity: f32,
    pub vehicle_sensitivity: f32,
    pub invert_y: bool,
    pub zoom_scale: bool,
    pub wheel_sensitivity: f32,
    pub vertical_sensitivity: f32,
    pub no_coast: bool,
    pub menu_hover: bool,
    pub menu_click_on_item: bool,
    pub menu_cursor: bool,
    pub menu_pointer_speed: f32,
    /// 0 on (the title's), 1 off, 2 auto.
    pub vehicle_auto_center: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraMode {
    Native,
    Direct,
    Look,
    Off,
}

impl Default for Mouse {
    fn default() -> Self {
        Mouse {
            camera: CameraMode::Native,
            sensitivity: 1.0,
            aim_sensitivity: 0.7,
            vehicle_sensitivity: 1.0,
            invert_y: false,
            zoom_scale: true,
            wheel_sensitivity: 1.0,
            vertical_sensitivity: 1.0,
            no_coast: false,
            menu_hover: true,
            menu_click_on_item: true,
            menu_cursor: true,
            menu_pointer_speed: 1.0,
            vehicle_auto_center: 1,
        }
    }
}

/// Options that belong to truekeys' own tools (recordings, dumps, memory
/// scans, write tests); larp reads and ignores them.
const IGNORED_OPTIONS: &[&str] = &[
    "log_reads",
    "write_watch",
    "write_actions",
    "snap_action",
    "caller_action",
    "watch_action",
    "scan_action",
    "memscan_action",
    "rebind",
    "rebind_copy",
    "native_actions",
];

#[derive(Clone, Debug)]
pub struct Config {
    pub sections: Vec<Section>,
    pub aim_key: Option<u16>,
    pub tap_ms: u64,
    pub wheel_ms: u64,
    pub wheel_gap_ms: u64,
    /// `host_pad = ignore` / `keep` (read; larp passes real pads through either way).
    pub host_pad_ignored: bool,
    /// The throttle level (`*level`) goes back to 1 after this long with no key using it held.
    pub throttle_reset_ms: u64,
    /// The world map's: read and listed in [`Config::elsewhere`] (larp's map
    /// mouse, `crate::mapmouse`, has settings of its own).
    pub map_pan_speed: f32,
    pub map_cursor_speed: f32,
    pub map_click_slop: i32,
    pub map_drag_invert: bool,
    pub map_wheel_invert: bool,
    /// Stage B: native keyboard bindings, (action, key code), from `[native]` and `keybind`.
    pub keybind: Vec<(String, u16)>,
    /// Vehicle kind byte -> section name.
    pub kinds: Vec<(u8, String)>,
    pub mouse: Mouse,
    /// Tool options that were set (read, not used).
    pub ignored: Vec<String>,
    /// `[mouse]` and map options that were set, read but not applied: larp
    /// has its own setting for each, or none (`controls::install` says which).
    pub elsewhere: Vec<String>,
    /// `keep_pad = on`: a `[native]` action keeps the mapping its controller
    /// button prompt is drawn from (`super::bind_plan`). Read at start-up only.
    pub keep_pad: bool,
    /// `pad_turn` (off, on, slow) and `pad_turn_except` (action names): a
    /// controller in use gets the `[native]` actions (`super::bind`). Read
    /// at start-up only.
    pub pad_turn: super::bind::PadTurn,
    pub pad_turn_except: Vec<String>,
    /// `trace_reads = on`: log the actions the title reads as non-zero
    /// (`super::trace`). Applied again when the file is reloaded.
    pub trace_reads: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            sections: Vec::new(),
            aim_key: None,
            tap_ms: 120,
            wheel_ms: 120,
            wheel_gap_ms: 130,
            host_pad_ignored: true,
            throttle_reset_ms: 2000,
            map_pan_speed: 600.0,
            map_cursor_speed: 1.0,
            map_click_slop: 30,
            map_drag_invert: false,
            map_wheel_invert: false,
            keybind: Vec::new(),
            kinds: Vec::new(),
            mouse: Mouse::default(),
            ignored: Vec::new(),
            elsewhere: Vec::new(),
            keep_pad: false,
            pad_turn: super::bind::PadTurn::On,
            pad_turn_except: Vec::new(),
            trace_reads: false,
        }
    }
}

fn parse_target(
    word: &str,
    groups: &[(String, Vec<Target>)],
    out: &mut Vec<Target>,
) -> Result<(), String> {
    let plain = |what| Target {
        what,
        tap: false,
        window: (0, 0),
        toggle: false,
    };
    if let Some(w) = word.strip_prefix("toggle:") {
        if w.starts_with("tap") || w.starts_with("toggle:") {
            return Err(format!("toggle: and tap: don't combine ({word})"));
        }
        let start = out.len();
        parse_target(w, groups, out)?;
        for t in &mut out[start..] {
            t.toggle = true;
        }
        return Ok(());
    }
    if let Some(step) = word.strip_prefix("level:") {
        let d = step
            .trim_start_matches('+')
            .parse::<f32>()
            .ok()
            .filter(|d| d.is_finite() && *d != 0.0 && d.abs() <= 1.0);
        let d =
            d.ok_or_else(|| format!("bad level step in {word} (level:+0.05 or level:-0.05)"))?;
        out.push(plain(What::Level(d)));
        return Ok(());
    }
    if let Some(w) = word.strip_prefix("weapon:") {
        let op = match w.to_ascii_lowercase().as_str() {
            "next" => WeaponOp::Next,
            "prev" => WeaponOp::Prev,
            n => match n.parse::<u8>() {
                Ok(k @ 1..=9) => WeaponOp::Slot(k),
                _ => {
                    return Err(format!(
                        "bad weapon target {word} (weapon:1 to weapon:9, weapon:next, weapon:prev)"
                    ));
                }
            },
        };
        out.push(plain(What::Weapon(op)));
        return Ok(());
    }
    if let Some(name) = word.strip_prefix("layer:") {
        if name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            return Err(format!("bad layer name in {word}"));
        }
        out.push(plain(What::Layer(name.to_ascii_lowercase())));
        return Ok(());
    }
    let (tap, window, word) = if let Some(w) = word.strip_prefix("tap:") {
        (true, (0, 0), w)
    } else if let Some((times, w)) = word.strip_prefix("tap(").and_then(|r| r.split_once("):")) {
        let bad = || format!("bad tap times in {word} (tap(from-to): in ms, from < to)");
        let (from, to) = times.split_once('-').ok_or_else(bad)?;
        let (from, to) = (
            from.trim().parse::<u32>().map_err(|_| bad())?,
            to.trim().parse::<u32>().map_err(|_| bad())?,
        );
        if from >= to {
            return Err(bad());
        }
        (true, (from, to), w)
    } else {
        (false, (0, 0), word)
    };
    if let Some(g) = word.strip_prefix('@') {
        let list = groups
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(g))
            .ok_or_else(|| format!("unknown group @{g}"))?;
        for t in &list.1 {
            out.push(Target {
                what: t.what.clone(),
                tap: tap || t.tap,
                window: if tap { window } else { t.window },
                toggle: t.toggle,
            });
        }
        return Ok(());
    }
    if let Some(kname) = word.strip_prefix("key:") {
        let code = key_code(kname).ok_or_else(|| format!("unknown key {kname}"))?;
        out.push(Target {
            what: What::Key(code),
            tap,
            window,
            toggle: false,
        });
        return Ok(());
    }
    if let Some(p) = word.strip_prefix("pad:") {
        let pad = PAD
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(p))
            .ok_or_else(|| format!("unknown pad input {p}"))?;
        out.push(Target {
            what: What::Pad(pad.1),
            tap,
            window,
            toggle: false,
        });
        return Ok(());
    }
    let (name, value) = match word.split_once('*') {
        Some((n, "level")) => (n, LEVEL),
        Some((n, v)) => (
            n,
            v.parse::<f32>()
                .map_err(|_| format!("bad value in {word}"))?,
        ),
        None => (word, 1.0),
    };
    let name = name.strip_prefix("INPUT_").unwrap_or(name);
    if name.is_empty() || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        return Err(format!("bad action name {word}"));
    }
    out.push(Target {
        what: What::Action(name.to_ascii_uppercase(), None, value),
        tap,
        window,
        toggle: false,
    });
    Ok(())
}

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
}

fn strip_comment(line: &str) -> &str {
    match line.find('#') {
        Some(i) => &line[..i],
        None => line,
    }
}

fn action_name(w: &str) -> String {
    w.trim_start_matches("INPUT_").to_uppercase()
}

impl Config {
    /// The configuration in `text`, and one note per line not understood
    /// ("line N: why"). Lines not understood are left out; everything else
    /// still applies.
    pub fn parse(text: &str) -> (Config, Vec<String>) {
        let mut cfg = Config::default();
        let mut notes = Vec::new();
        // Groups first, so a binding can use a group defined further down.
        let mut groups: Vec<(String, Vec<Target>)> = Vec::new();
        let mut section = String::new();
        for (n, raw) in text.lines().enumerate() {
            let line = strip_comment(raw).trim();
            if let Some(h) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = String::from(h.split(':').next().unwrap_or("").trim());
                continue;
            }
            if section != "groups" || line.is_empty() {
                continue;
            }
            let Some((name, rest)) = line.split_once('=') else {
                notes.push(format!("line {}: expected @name = targets", n + 1));
                continue;
            };
            let name = name.trim().trim_start_matches('@');
            let mut list = Vec::new();
            for w in words(rest) {
                if let Err(e) = parse_target(w, &groups, &mut list) {
                    notes.push(format!("line {}: {e}", n + 1));
                }
            }
            groups.push((String::from(name), list));
        }
        let mut current: Option<usize> = None;
        let mut in_other = false;
        // Sections that name their parent (a missing implicit [common] is fine).
        let mut explicit: Vec<String> = Vec::new();
        for (n, raw) in text.lines().enumerate() {
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(h) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let (name, parent) = match h.split_once(':') {
                    Some((a, b)) => (a.trim(), Some(b.trim())),
                    None => (h.trim(), None),
                };
                in_other = matches!(name, "options" | "groups" | "mouse" | "native");
                current = None;
                section = String::from(name);
                if in_other {
                    continue;
                }
                if parent.is_some() {
                    explicit.push(String::from(name));
                }
                let parent = match parent {
                    Some("-") | Some("") => None,
                    Some(p) => Some(String::from(p)),
                    None if name == "common" => None,
                    None => Some(String::from("common")),
                };
                if let Some(i) = cfg.index(name) {
                    cfg.sections[i].parent = parent;
                    current = Some(i);
                } else {
                    cfg.sections.push(Section {
                        name: String::from(name),
                        parent,
                        binds: Vec::new(),
                    });
                    current = Some(cfg.sections.len() - 1);
                }
                continue;
            }
            let Some((lhs, rhs)) = line.split_once('=') else {
                notes.push(format!("line {}: expected key = targets", n + 1));
                continue;
            };
            let (lhs, rhs) = (lhs.trim(), rhs.trim());
            if in_other {
                let r = match section.as_str() {
                    "options" => cfg.option(lhs, rhs),
                    "mouse" => cfg.mouse_option(lhs, rhs),
                    "native" => match key_code(lhs) {
                        Some(code) => {
                            cfg.keybind
                                .extend(words(rhs).map(|w| (action_name(w), code)));
                            Ok(())
                        }
                        None => Err(format!("unknown key {lhs}")),
                    },
                    _ => Ok(()),
                };
                let unused = (section == "mouse"
                    && lhs != "wheel_sensitivity"
                    && !lhs.starts_with("menu_"))
                    || (section == "options" && lhs.starts_with("map_"));
                if r.is_ok() && unused && !cfg.elsewhere.iter().any(|k| k == lhs) {
                    cfg.elsewhere.push(lhs.to_owned());
                }
                if let Err(e) = r {
                    notes.push(format!("line {}: {e}", n + 1));
                }
                continue;
            }
            let Some(sec) = current else {
                notes.push(format!("line {}: binding outside a section", n + 1));
                continue;
            };
            let Some(code) = key_code(lhs) else {
                notes.push(format!("line {}: unknown key {lhs}", n + 1));
                continue;
            };
            let mut targets = Vec::new();
            for w in words(rhs) {
                if let Err(e) = parse_target(w, &groups, &mut targets) {
                    notes.push(format!("line {}: {e}", n + 1));
                }
            }
            let binds = &mut cfg.sections[sec].binds;
            match binds.iter_mut().find(|(c, _)| *c == code) {
                Some(b) => b.1 = targets,
                None => binds.push((code, targets)),
            }
        }
        for s in &cfg.sections {
            if let Some(p) = &s.parent
                && explicit.contains(&s.name)
                && cfg.index(p).is_none()
            {
                notes.push(format!("[{}]: parent [{}] does not exist", s.name, p));
            }
        }
        (cfg, notes)
    }

    /// The section called `name`.
    pub fn index(&self, name: &str) -> Option<usize> {
        self.sections.iter().position(|s| s.name == name)
    }

    /// The section name for a vehicle kind byte, if the file names one.
    pub fn kind_section(&self, kind: u8) -> Option<&str> {
        self.kinds
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, s)| s.as_str())
    }

    /// Sections asked for a key in `state`, in order.
    pub fn chain(&self, state: &str, aim: bool) -> Chain {
        let mut out = Chain::default();
        if aim
            && state == "foot"
            && let Some(i) = self.index("aim")
        {
            out.push(i);
        }
        let vehicle_state = !matches!(state, "foot" | "menu" | "common");
        let start = self
            .index(state)
            .or_else(|| {
                if vehicle_state {
                    self.index("vehicle")
                } else {
                    None
                }
            })
            .or_else(|| {
                if state == "menu" {
                    None
                } else {
                    self.index("common")
                }
            });
        let mut at = start;
        while let Some(i) = at {
            if out.contains(i) || out.as_slice().len() > 12 {
                break;
            }
            out.push(i);
            at = self.sections[i]
                .parent
                .as_deref()
                .and_then(|p| self.index(p));
        }
        out
    }

    /// `chain` with the section `name` in front (a layer that is on, or
    /// [wheel] while a key holds the weapon wheel), if the file has one.
    pub fn with_layer(&self, chain: &mut Chain, name: &str) {
        if let Some(i) = self.index(name) {
            chain.put_front(i);
        }
    }

    /// Whether the file has a section `name`.
    pub fn has_section(&self, name: &str) -> bool {
        self.index(name).is_some()
    }

    /// Whether `targets` hold the pad's LB (the weapon wheel button) while the key is down.
    pub fn holds_wheel(targets: &[Target]) -> bool {
        targets.iter().any(|t| {
            !t.tap
                && match &t.what {
                    What::Pad(p) => *p == Pad::Button(0x2),
                    What::Key(_) | What::Layer(_) | What::Level(_) | What::Weapon(_) => false,
                    What::Action(n, _, _) => n == "OPEN_WHEEL_MENU",
                }
        })
    }

    /// Where `key` is bound with the sections in `chain`: (section, binding)
    /// indexes (None: no section names it).
    pub fn find(&self, chain: &Chain, key: u16) -> Option<(usize, usize)> {
        chain.as_slice().iter().find_map(|&i| {
            let i = usize::from(i);
            self.sections[i]
                .binds
                .iter()
                .position(|(c, _)| *c == key)
                .map(|b| (i, b))
        })
    }

    /// What `key` does with the sections in `chain` (None: no section names it).
    pub fn lookup(&self, chain: &Chain, key: u16) -> Option<&[Target]> {
        self.find(chain, key).map(|(s, b)| self.targets(s, b))
    }

    /// Whether section `section` binds `key` itself.
    pub fn binds(&self, section: usize, key: u16) -> bool {
        self.sections[section].binds.iter().any(|(c, _)| *c == key)
    }

    /// The targets of binding `bind` in section `section`.
    pub fn targets(&self, section: usize, bind: usize) -> &[Target] {
        &self.sections[section].binds[bind].1
    }

    /// Every key named anywhere (the keys worth polling), sorted.
    pub fn keys(&self) -> Vec<u16> {
        let mut v: Vec<u16> = self
            .sections
            .iter()
            .flat_map(|s| s.binds.iter().map(|(c, _)| *c))
            .collect();
        v.extend(self.aim_key);
        v.extend(self.keybind.iter().map(|(_, c)| *c));
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Fills in action indexes with `find` (name -> index); returns the names it could not find.
    pub fn resolve(&mut self, find: impl Fn(&str) -> Option<usize>) -> Vec<String> {
        let mut missing = Vec::new();
        for s in &mut self.sections {
            for (_, targets) in &mut s.binds {
                for t in targets {
                    if let What::Action(name, id, _) = &mut t.what {
                        *id = find(name);
                        if id.is_none() && !missing.contains(name) {
                            missing.push(name.clone());
                        }
                    }
                }
            }
        }
        missing
    }

    /// The `key:`, `pad:` and `weapon:` targets and the `[native]`
    /// bindings the file uses, counted, for one log line.
    pub fn target_counts(&self) -> [(&'static str, usize); 4] {
        let mut n = [0usize; 3];
        for t in self
            .sections
            .iter()
            .flat_map(|s| s.binds.iter().flat_map(|(_, t)| t))
        {
            match t.what {
                What::Key(_) => n[0] += 1,
                What::Pad(_) => n[1] += 1,
                What::Weapon(_) => n[2] += 1,
                _ => {}
            }
        }
        [
            ("key:", n[0]),
            ("pad:", n[1]),
            ("weapon:", n[2]),
            ("[native]", self.keybind.len()),
        ]
    }

    pub fn summary(&self) -> String {
        self.sections
            .iter()
            .map(|sec| {
                let parent = sec
                    .parent
                    .as_deref()
                    .map(|p| format!(" : {p}"))
                    .unwrap_or_default();
                format!("[{}{parent}] {} keys", sec.name, sec.binds.len())
            })
            .collect::<Vec<_>>()
            .join("; ")
    }
}

#[path = "config_options.rs"]
mod options;

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
