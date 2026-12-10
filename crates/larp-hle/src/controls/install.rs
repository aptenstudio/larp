//! Putting the native controls in, all or nothing, and the watcher thread
//! that loads `controls.native.ini` (again when it is saved) and writes the
//! step's notes to the log.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, SystemTime};

use larp_game::controls::{Controls, Kind, Site, for_build, joaat};
use larp_loader::callhook::{self, BeforeFull, Branch};

use super::bind::{Binder, PadTurn, Plan};
use super::config::Config;
use super::keys::key_name;
use super::tick::{Loaded, Note, Tick};
use super::{
    CONFIG, DEFAULT_INI, INI, INSTALLED, START, STEP, Step, inject, notes, sampling, srclookup,
    state, trace,
};
use crate::modules::gameinput::mouse;

const FALLBACK: &str = "keys and the mouse work as with LARP_CONTROLS=mnk";

/// Puts the native controls in when `LARP_CONTROLS=native`: checks the
/// build's whole table against the mapped image first, and on any mismatch
/// (or a hook that cannot go in) writes nothing, says what failed once, and
/// leaves the mode working as `mnk`. Returns whether they are in.
///
/// # Safety
/// `base..base + size` is the mapped title image, and no title thread runs yet.
pub unsafe fn install(blake3_hex: &str, base: usize, size: usize) -> bool {
    if mouse::controls_mode() != mouse::ControlsMode::Native {
        return false;
    }
    let Some(table) = for_build(blake3_hex) else {
        tracing::warn!(
            build = blake3_hex,
            "native controls: no table for this build; {FALLBACK}"
        );
        return false;
    };
    // SAFETY: the caller's mapped image.
    let image = unsafe { std::slice::from_raw_parts(base as *const u8, size) };
    let bad = table.verify(image);
    if let Some(first) = bad.first() {
        tracing::warn!(
            mismatches = bad.len(),
            first = %first,
            "native controls: the title's code is not what this build's table says; nothing was changed, {FALLBACK}"
        );
        for b in &bad[1..] {
            tracing::debug!("native controls: also {b}");
        }
        return false;
    }
    let hashes: Vec<u32> = (0..table.actions)
        .filter_map(|i| table.action_hash(image, i))
        .collect();
    let stubs = callhook::after_stub_rax(inject::row_after)
        .and_then(|row| Ok((row, callhook::after_stub_rax(inject::press_after)?)));
    let (row_after, press_after) = match stubs {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(
                "native controls: no room for the hook stubs ({e:#}); nothing was changed, {FALLBACK}"
            );
            return false;
        }
    };
    inject::set_hooks(table.layout, row_after, press_after);
    inject::publish(&[]);
    // The step's clock starts here, not on the title's thread.
    LazyLock::force(&START);
    srclookup::set_hook(base, table.source_lookup_walk, table.pad_sources.watched());
    // Nothing is written until the hooks are in (a failed install leaves no file).
    let mut file = Bindings::find();
    let loaded = Arc::new(file.load(1, &hashes, None));
    // [native] is read once: the pass binds at start-up and when the title
    // rebuilds a mapping, never undoes a binding (a reload keeps these).
    let find = |name: &str| action_id(&hashes, name);
    let (mut plan, problems) = Plan::new(&loaded.cfg.keybind, table, find);
    for p in &problems {
        tracing::warn!("native controls: {p}");
    }
    // keep_pad: read here only, as [native] is.
    plan.keep_pad = loaded.cfg.keep_pad;
    if plan.keep_pad {
        tracing::info!(
            "native controls: keep_pad on: a [native] action keeps its first mapping (its controller              button and prompt) when another of its mappings can take the key; the log names the              actions where it cannot"
        );
    }
    // pad_turn: read here only, as [native] is. On unless turned off.
    plan.pad_turn = loaded.cfg.pad_turn;
    for a in &loaded.cfg.pad_turn_except {
        match find(a) {
            Some(id) => plan.turn_except.push(id),
            None => tracing::warn!(
                "native controls: pad_turn_except {a}: not in the title's action table (ignored)"
            ),
        }
    }
    let pad_turn = plan.pad_turn != PadTurn::Off;
    if pad_turn {
        tracing::info!(
            "native controls: pad_turn {:?}: a controller in use gets the [native] actions, except \
             {} named by pad_turn_except; the title is told of each change, so it files its \
             prompts under the new buttons",
            plan.pad_turn,
            plan.turn_except.len()
        );
    } else {
        tracing::info!(
            "native controls: pad_turn off: a [native] key replaces its action's controller button"
        );
    }
    // The equip check a trace_reads diagnostic reads: optional, on its own.
    let check = table.weapons.equip_check.verify(image);
    trace::set_equip_check(check.is_empty());
    for b in &check {
        tracing::debug!("native controls: {b} (the trace's equip-check lines are off)");
    }
    let names = action_names(&loaded.cfg, find);
    let native_actions = plan.binds.len();
    super::prompts::remember_native(&loaded.cfg.keybind);
    *CONFIG.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&loaded));
    *STEP.lock().unwrap_or_else(|e| e.into_inner()) = Some(Step {
        tick: Tick::new(),
        cfg: Arc::clone(&loaded),
        title: state::LiveTitle { base, table },
        plan,
        binder: Binder::new(),
    });

    // SAFETY: the caller's promise; every site was just checked.
    if let Err(e) = unsafe { hook_all(table, base, pad_turn) } {
        *STEP.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *CONFIG.lock().unwrap_or_else(|e| e.into_inner()) = None;
        tracing::warn!("native controls: {e}; every hook taken out again, {FALLBACK}");
        return false;
    }
    INSTALLED.store(true, Ordering::Release);
    file.write_default();
    // The menu mouse: an optional group of its own; the core stays on without it.
    // SAFETY: as above (the caller's mapped image, no title thread yet).
    let menu_mouse = unsafe { super::menu::install(table, base, size) };
    mouse::set_mouse_listener(Some(&sampling::LISTENER));
    let [keys, pads, weapons, _] = loaded.cfg.target_counts().map(|(_, n)| n);
    tracing::info!(
        bindings = %file.path.display(),
        "native controls on: {} row reads, {} pressed-bit reads, {} mapping-walk lookups, the frame step \
         in the right-stick pad write; {native_actions} [native] action(s) to bind (every 250 ms, on the \
         title's input thread), {keys} key:, {pads} pad: and {weapons} weapon: target(s); the mouse goes \
         to one of the camera, the weapon wheel, a minigame, the map or a menu at a time (the menu mouse {})",
        2 + table.row_read_history.len(),
        table.digital_calls.len() + table.digital_jumps.len() + 1,
        table.source_lookup_walk.len(),
        if menu_mouse { "on" } else { "off" },
    );
    let watcher = std::thread::Builder::new()
        .name("larp-native-controls".to_owned())
        .spawn(move || watch(file, hashes, loaded, names));
    if let Err(e) = watcher {
        tracing::warn!("native controls: no watcher thread ({e}); the bindings will not reload");
    }
    true
}

/// The hooks, in the order they go in; on a failure the ones already in are
/// put back as they were.
///
/// # Safety
/// As [`install`], with `table` verified against the image.
unsafe fn hook_all(table: &'static Controls, base: usize, pad_turn: bool) -> Result<(), String> {
    let mut hooks: Vec<(&str, Site, BeforeFull)> = vec![
        (
            "row read (current)",
            table.row_read_current,
            inject::row_before_rdi,
        ),
        (
            "row read (previous)",
            table.row_read_previous,
            inject::row_before_rdi,
        ),
    ];
    hooks.extend(table.row_read_history.iter().map(|&s| {
        (
            "row read (history)",
            s,
            inject::row_before_rsi as BeforeFull,
        )
    }));
    hooks.extend(
        table
            .digital_calls
            .iter()
            .map(|&s| ("pressed bit", s, inject::press_before as BeforeFull)),
    );
    hooks.extend(table.digital_jumps.iter().map(|&s| {
        (
            "pressed bit (tail jump)",
            s,
            inject::press_before as BeforeFull,
        )
    }));
    hooks.push((
        "pressed bit (hold watcher)",
        table.hold_watch,
        inject::press_before,
    ));
    hooks.push((
        "frame step (right stick)",
        table.right_stick_call,
        inject::frame_before,
    ));
    // The mapping walk's two source lookups (the other ten calls are not
    // hooked: the routine would only pass them through).
    for &w in &table.source_lookup_walk {
        let Some(&site) = table.source_lookup_calls.iter().find(|s| s.at == w) else {
            return Err(format!(
                "mapping walk at {w:#x} is not in the table's lookups"
            ));
        };
        hooks.push(("mapping walk lookup", site, srclookup::lookup_before));
    }
    // pad_turn only: the control update's call that sets the title's
    // mappings-changed byte, so a list swapped in play is followed by the
    // title filing its prompts again (`bind`, "The prompts").
    if pad_turn {
        super::bind::set_changed_hook(base + table.mappings_changed as usize);
        hooks.push((
            "control update (mapping changes)",
            table.mappings_changed_call,
            super::bind::changed_before,
        ));
    }
    let mut done: Vec<(usize, [u8; 5])> = Vec::with_capacity(hooks.len());
    for (what, site, before) in hooks {
        let (at, target) = (base + site.at as usize, base + site.target as usize);
        // SAFETY: the caller's mapped code (5 bytes, checked by the table).
        let original: [u8; 5] = unsafe { (at as *const [u8; 5]).read() };
        let kind = match site.kind {
            Kind::Call => Branch::Call,
            Kind::Jump => Branch::Jump,
        };
        // SAFETY: the caller's promise.
        if let Err(e) = unsafe { callhook::redirect_branch(kind, at, target, before) } {
            for &(at, original) in done.iter().rev() {
                // SAFETY: our own redirect, put back.
                let now: [u8; 5] = unsafe { (at as *const [u8; 5]).read() };
                // SAFETY: as above.
                if let Err(e) = unsafe { callhook::patch_bytes(at, &now, &original) } {
                    tracing::error!("native controls: could not put {at:#x} back: {e:#}");
                }
            }
            return Err(format!(
                "{what} at {:#x} would not take its hook ({e:#})",
                site.at
            ));
        }
        done.push((at, original));
    }
    Ok(())
}

/// The bindings file in use, and when it was last read.
struct Bindings {
    path: PathBuf,
    stamp: Option<(SystemTime, u64)>,
    /// No file was found: the default is used from memory until
    /// [`Bindings::write_default`] puts it at `path`.
    missing: bool,
}

fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| Some((m.modified().ok()?, m.len())))
}

impl Bindings {
    /// The first `controls.native.ini` beside a `controls.ini` place; with
    /// none, the place beside the `controls.ini` larp uses (written later).
    fn find() -> Bindings {
        let places: Vec<PathBuf> = mouse::controls_ini_candidates()
            .into_iter()
            .map(|p| p.with_file_name(INI))
            .collect();
        Bindings::among(&places, mouse::controls_path().with_file_name(INI))
    }

    /// The first of `places` that is a file, else `fallback` (missing).
    fn among(places: &[PathBuf], fallback: PathBuf) -> Bindings {
        let (path, missing) = match places.iter().find(|p| p.is_file()) {
            Some(path) => (path.clone(), false),
            None => (fallback, true),
        };
        Bindings {
            path,
            stamp: None,
            missing,
        }
    }

    /// Writes the default file if none was found (once the install is in),
    /// as the one just loaded from memory: the watcher does not reload it.
    fn write_default(&mut self) {
        if !std::mem::take(&mut self.missing) || self.path.is_file() {
            return;
        }
        let path = &self.path;
        let tmp = path.with_extension("ini.tmp");
        match std::fs::write(&tmp, DEFAULT_INI).and_then(|()| std::fs::rename(&tmp, path)) {
            Ok(()) => {
                self.stamp = stamp(path);
                tracing::info!(path = %path.display(), "native controls: wrote the default {INI}")
            }
            Err(e) => {
                tracing::warn!(path = %path.display(), "native controls: could not write the default {INI} ({e}); using it from memory")
            }
        }
    }

    /// The file, parsed and resolved against the title's action table. A
    /// reload (`previous`) keeps the start-up's [native] bindings.
    fn load(&mut self, generation: u64, hashes: &[u32], previous: Option<&Loaded>) -> Loaded {
        self.stamp = stamp(&self.path);
        let text = std::fs::read(&self.path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_else(|_| DEFAULT_INI.to_owned());
        let (mut cfg, problems) = Config::parse(&text);
        for p in &problems {
            tracing::warn!("native controls: {INI} {p}");
        }
        let find = |name: &str| action_id(hashes, name);
        let missing = cfg.resolve(find);
        if !missing.is_empty() {
            tracing::warn!(
                "native controls: not in the title's action table (ignored): {}",
                missing.join(" ")
            );
        }
        if let Some(prev) = previous
            && prev.cfg.keybind != cfg.keybind
        {
            tracing::info!("native controls: [native] changes apply at the next start");
            cfg.keybind.clone_from(&prev.cfg.keybind);
        }
        if previous.is_none_or(|p| p.cfg.elsewhere != cfg.elsewhere) {
            for line in elsewhere(&cfg.elsewhere) {
                tracing::info!("native controls: {INI} {line}");
            }
        }
        if previous.is_none() {
            if !cfg.ignored.is_empty() {
                tracing::info!(
                    "native controls: options for truekeys' own tools, ignored: {}",
                    cfg.ignored.join(" ")
                );
            }
            tracing::info!(
                "native controls: host_pad = {} is read but not used: a controller always counts (pad: targets add to it)",
                if cfg.host_pad_ignored {
                    "ignore"
                } else {
                    "keep"
                }
            );
        }
        tracing::info!(
            "native controls: {INI} loaded, {} problem line(s); aim key {}; {}",
            problems.len(),
            cfg.aim_key
                .map(key_name)
                .unwrap_or_else(|| "none".to_owned()),
            cfg.summary()
        );
        Loaded::new(generation, cfg, find)
    }
}

/// An action's index in the title's table: `ID_<hex>`, or its `INPUT_` name.
fn action_id(hashes: &[u32], name: &str) -> Option<usize> {
    if let Some(hex) = name.strip_prefix("ID_") {
        return usize::from_str_radix(hex, 16)
            .ok()
            .filter(|&i| i < hashes.len());
    }
    let h = joaat(&format!("INPUT_{name}"));
    hashes.iter().position(|&x| x == h)
}

/// The watcher: the step's notes to the log, and the bindings file again
/// within a second of a save. Old bindings are dropped here once the step
/// has let go of them, so the title's thread never frees memory.
fn watch(
    mut file: Bindings,
    hashes: Vec<u32>,
    mut current: Arc<Loaded>,
    names: Vec<(usize, String)>,
) {
    let mut retired: Vec<Arc<Loaded>> = Vec::new();
    let mut generation = current.generation;
    let mut names = names;
    let mut traced = TraceLog::default();
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let name = |id: u16| name_of(&names, id);
        notes::drain(|n| log_note(n, &name));
        traced.drain(&name);
        retired.retain(|old| Arc::strong_count(old) > 1);
        let now = stamp(&file.path);
        if now.is_none() || now == file.stamp {
            continue;
        }
        generation += 1;
        let next = Arc::new(file.load(generation, &hashes, Some(&current)));
        // CONFIG's copy of the old one goes; `current` still holds it.
        drop(
            CONFIG
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .replace(Arc::clone(&next)),
        );
        retired.push(std::mem::replace(&mut current, next));
        names = action_names(&current.cfg, |n| action_id(&hashes, n));
    }
}

/// Names for the log: every action the bindings file names (its sections
/// and `[native]`), by id.
fn action_names(cfg: &Config, find: impl Fn(&str) -> Option<usize>) -> Vec<(usize, String)> {
    let mut names: Vec<(usize, String)> = Vec::new();
    let mut add = |id: usize, name: &str| {
        if !names.iter().any(|(i, _)| *i == id) {
            names.push((id, name.to_owned()));
        }
    };
    for (n, _) in &cfg.keybind {
        let bare = n.trim_end_matches(['-', '+']);
        if let Some(id) = find(bare) {
            add(id, bare);
        }
    }
    for t in cfg.sections.iter().flat_map(|s| s.binds.iter().flat_map(|(_, t)| t)) {
        if let super::config::What::Action(n, Some(id), _) = &t.what {
            add(*id, n);
        }
    }
    names
}

fn name_of(names: &[(usize, String)], id: u16) -> String {
    names
        .iter()
        .find(|(i, _)| *i == usize::from(id))
        .map_or_else(|| format!("#{id:#x}"), |(_, n)| n.clone())
}

/// What the watcher has logged of the read trace: the hooks' threads (once
/// each) and the newest equip-check scan.
#[derive(Default)]
struct TraceLog {
    threads: [bool; 3],
    carried_seq: u64,
    carried: Vec<(u32, u8, bool)>,
}

impl TraceLog {
    fn drain(&mut self, name: &impl Fn(u16) -> String) {
        trace::drain(|r| {
            tracing::info!(
                "native controls: trace: {} ({}) read {:.3} in state {}, from {}",
                name(r.id),
                format_args!("ID_{:X}", r.id),
                r.value,
                state::STATES.get(usize::from(r.state)).copied().unwrap_or("?"),
                if r.port {
                    "the port's stand-in value"
                } else {
                    "the title's own mappings (a controller or a [native] key)"
                }
            )
        });
        const SITES: [&str; 3] = [
            "the per-frame step",
            "the mouse look hook",
            "the vehicle camera auto-centre hook",
        ];
        for (i, id) in trace::threads().into_iter().enumerate() {
            if id != 0 && !std::mem::replace(&mut self.threads[i], true) {
                tracing::info!("native controls: trace: {} runs on thread {id}", SITES[i]);
            }
        }
        if trace::take_carried(&mut self.carried_seq, &mut self.carried) {
            let line: Vec<String> = self
                .carried
                .iter()
                .map(|&(w, key, found)| {
                    format!("{w:08x}@{key}:{}", if found { "found" } else { "not found" })
                })
                .collect();
            tracing::info!(
                "native controls: trace: the equip check's slots, per scanned item (weapon@key): {}",
                line.join(" ")
            );
        }
    }
}

/// `[mouse]` and map options larp reads but does not apply, and what
/// applies instead: larp's own settings stay the one source.
const ELSEWHERE: &[(&str, &str)] = &[
    ("camera", "larp's direct camera is always the one in native mode"),
    ("sensitivity", "set it in F10 > Controls (controls.ini sensitivity)"),
    ("aim_sensitivity", "set it as controls.ini ads_sensitivity"),
    ("invert_y", "set it in F10 > Controls (controls.ini invert_y)"),
    ("vehicle_auto_center", "set it in F10 > Controls or with F8 (controls.ini vehicle_auto_center)"),
    ("zoom_scale", "larp's camera always turns by the title's zoom"),
    ("vehicle_sensitivity", "larp has no separate vehicle sensitivity"),
    ("vertical_sensitivity", "larp has no separate vertical sensitivity"),
    ("no_coast", "larp's camera feeds no stick, so there is nothing to stop"),
    ("map_pan_speed", "larp's map mouse has its own settings (docs/controls-and-input.md)"),
    ("map_cursor_speed", "the map cursor follows the Windows cursor"),
    ("map_click_slop", "larp's map mouse has its own settings (docs/controls-and-input.md)"),
    ("map_drag_invert", "larp's map mouse has its own settings (docs/controls-and-input.md)"),
    ("map_wheel_invert", "larp's map mouse has its own settings (docs/controls-and-input.md)"),
];

/// One line per option in `keys` that is read but not applied.
fn elsewhere(keys: &[String]) -> Vec<String> {
    keys.iter()
        .map(|k| {
            let instead = ELSEWHERE
                .iter()
                .find(|(n, _)| n == k)
                .map_or("not used", |(_, w)| w);
            format!("{k} is read but not applied: {instead}")
        })
        .collect()
}

fn log_note(n: Note, name: &impl Fn(u16) -> String) {
    match n {
        Note::State { state, kind } => match kind {
            Some(k) => tracing::debug!(
                "native controls: state {} (vehicle kind {k})",
                state::STATES[usize::from(state)]
            ),
            None => tracing::debug!(
                "native controls: state {}",
                state::STATES[usize::from(state)]
            ),
        },
        Note::Toggle { key, on } => {
            tracing::debug!(
                "native controls: {} toggled {}",
                key_name(key),
                if on { "on" } else { "off" }
            )
        }
        Note::TogglesOff => {
            tracing::debug!("native controls: toggles off (the player's state changed)")
        }
        Note::Throttle(pct) => tracing::debug!("native controls: throttle level {pct}%"),
        Note::ThrottleBack => tracing::debug!("native controls: throttle level back to 100%"),
        Note::Minigame(open) => tracing::info!(
            "native controls: lockpick minigame {}",
            if open {
                "open (the mouse is its stick)"
            } else {
                "closed"
            }
        ),
        Note::Keyboard(dev) if dev < 32 => tracing::info!(
            "native controls: the title's keyboard device (id {dev}) attached to the player's mapper"
        ),
        Note::Keyboard(dev) => {
            tracing::warn!("native controls: the title's keyboard device has no id ({dev})")
        }
        Note::Bound { fresh, again } => tracing::info!(
            "native controls: [native] bound {fresh} mapping(s), {again} again after the title rebuilt them; routing marked for rebuild"
        ),
        Note::NoMapping(id) => tracing::debug!(
            "native controls: [native] {}: no mapping in this control scheme (yet); skipped",
            name(id)
        ),
        Note::AxisCount { id, halves, count } => tracing::warn!(
            "native controls: [native] {}: {halves} axis half/halves but the title's list has {count} entr(y/ies); skipped",
            name(id)
        ),
        Note::OddMapping(id) => tracing::warn!(
            "native controls: [native] {}: a mapping of a class this build's table does not name; left alone",
            name(id)
        ),
        Note::PadReplaced(id) => tracing::info!(
            "native controls: [native] {}: keep_pad: no second mapping can take the key, so the              first one is rebound (its controller button no longer drives it)",
            name(id)
        ),
        Note::EquipSlots { slots, n } => tracing::info!(
            "native controls: trace: the equipped item's slots {:?}",
            &slots[..usize::from(n).min(6)]
        ),
        Note::Refused(why) => tracing::warn!(
            "native controls: [native] bindings refused, the title's mapper left untouched: {}; \
             keys still drive the title's actions, and the stand-in keys (Enter, Backspace, Y, the arrows) the pad",
            why.what()
        ),
        Note::Hidden { binding, key: 0 } => {
            tracing::debug!("native controls: hidden mapping (binding {binding:#x}) left alone")
        }
        Note::Hidden { binding, key } => tracing::info!(
            "native controls: hidden mapping (binding {binding:#x}) bound to {}",
            key_name(key)
        ),
        Note::ListsFull => tracing::warn!(
            "native controls: [native] too many lists made (the title keeps rebuilding mappings); \
             native binding stops, and the stand-in keys (Enter, Backspace, Y, the arrows) drive the pad again"
        ),
        Note::PassSkipped => {
            tracing::debug!("native controls: [native] a mapper read failed; pass skipped")
        }
        Note::Turn { pad: true, n } => tracing::info!(
            "native controls: a controller is in use: {n} mapping(s) back on the title's own lists (its buttons drive their actions); routing marked for rebuild"
        ),
        Note::Turn { pad: false, n } => tracing::info!(
            "native controls: keys and mouse are in use: {n} mapping(s) on the [native] keys again; routing marked for rebuild"
        ),
        Note::TurnStep { at, id } => tracing::info!(
            "native controls: pad_turn slow: bound mapping #{at} ({}) is on the title's own list again; routing marked for rebuild",
            if id == u16::MAX {
                "a hidden mapping".to_owned()
            } else {
                name(id)
            }
        ),
        Note::WeaponSlots(n) => tracing::info!(
            "native controls: weapon slots 2-9 hold {} item(s)",
            n.map(|c| c.to_string()).join("/")
        ),
        Note::Equip { key: 1, done, .. } => {
            tracing::debug!("native controls: weapon key 1 -> unarmed (equipped: {done})")
        }
        Note::Equip { key, weapon, done } => tracing::debug!(
            "native controls: weapon key {key} -> {weapon:08x} (equipped: {done})"
        ),
        Note::EmptySlot(key) => tracing::debug!("native controls: weapon key {key}: nothing in that slot"),
        Note::WeaponFallback => tracing::debug!(
            "native controls: no weapons found in the inventory; the title's own next / previous weapon instead"
        ),
        Note::WheelStepSkipped => tracing::debug!(
            "native controls: wheel weapon step skipped (the weapon wheel was open a moment ago)"
        ),
        Note::MenuMouse(on) => tracing::debug!(
            "native controls: menu mouse {}",
            if on { "on (a menu is up)" } else { "off" }
        ),
        Note::Inventory(why) => tracing::warn!(
            "native controls: weapon slots off for now, the inventory was not read: {}",
            why.what()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_options_larp_has_elsewhere_are_named_once_with_where_to_set_them() {
        let (cfg, notes) = Config::parse(
            "[options]
map_drag_invert = on
tap_ms = 90
[mouse]
sensitivity = 2
             wheel_sensitivity = 1.5
invert_y = true
sensitivity = 3
vehicle_auto_center = auto
",
        );
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(cfg.elsewhere, ["map_drag_invert", "sensitivity", "invert_y", "vehicle_auto_center"]);
        assert_eq!(cfg.mouse.wheel_sensitivity, 1.5, "the one [mouse] key used");
        let lines = elsewhere(&cfg.elsewhere);
        assert!(lines[1].contains("F10 > Controls"), "{lines:?}");
        assert!(lines[3].contains("F8"), "{lines:?}");
        // The menu mouse's keys are used, so none is listed.
        let (menu, _) = Config::parse(
            "[mouse]
menu_hover = off
menu_click_on_item = off
menu_cursor = off
menu_pointer_speed = 2
",
        );
        assert!(menu.elsewhere.is_empty(), "{:?}", menu.elsewhere);
        assert!(!menu.mouse.menu_hover && !menu.mouse.menu_click_on_item && !menu.mouse.menu_cursor);
        assert_eq!(menu.mouse.menu_pointer_speed, 2.0);
        assert!(ELSEWHERE.iter().all(|(n, _)| !n.starts_with("menu_")));
        // Every other [mouse] key, and every map option, says where instead.
        for k in [
            "camera",
            "aim_sensitivity",
            "vehicle_sensitivity",
            "zoom_scale",
            "vertical_sensitivity",
            "no_coast",
            "map_pan_speed",
            "map_cursor_speed",
            "map_click_slop",
            "map_wheel_invert",
        ] {
            assert!(ELSEWHERE.iter().any(|(n, _)| *n == k), "{k}");
        }
        // The default file sets none of them.
        let (default, _) = Config::parse(DEFAULT_INI);
        assert!(default.elsewhere.is_empty(), "{:?}", default.elsewhere);
    }

    #[test]
    fn the_default_file_is_written_only_once_the_install_is_in() {
        let dir = std::env::temp_dir().join(format!("larp-native-ini-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(INI);
        // Found nowhere: nothing written, the default read from memory.
        let mut file = Bindings::among(&[dir.join("elsewhere").join(INI)], path.clone());
        let loaded = file.load(1, &[], None);
        assert!(!path.exists() && file.missing);
        assert_eq!(loaded.cfg.summary(), Config::parse(DEFAULT_INI).0.summary());
        // The install went in: written, and stamped as read.
        file.write_default();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), DEFAULT_INI);
        assert!(file.stamp.is_some() && file.stamp == stamp(&path));
        // Found: never written over.
        std::fs::write(&path, "[native]\n").unwrap();
        let mut found = Bindings::among(&[path.clone()], dir.join("other.ini"));
        found.write_default();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[native]\n");
        assert!(!dir.join("other.ini").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn actions_are_found_by_their_input_name_or_index() {
        let hashes = [joaat("INPUT_JUMP"), joaat("INPUT_ATTACK"), 0];
        assert_eq!(action_id(&hashes, "ATTACK"), Some(1));
        assert_eq!(action_id(&hashes, "ID_2"), Some(2));
        assert_eq!(action_id(&hashes, "ID_3"), None);
        assert_eq!(action_id(&hashes, "SPRINT"), None);
    }
}
