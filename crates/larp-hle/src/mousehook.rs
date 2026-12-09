//! Direct 1:1 mouse camera (`LARP_MOUSE_CAMERA=direct`, default on when MnK is
//! active), for build 1.0.2.1 (RVAs from the preferred base `0x140000000`). Set
//! `LARP_MOUSE_CAMERA=stick` (or `0`/`off`) to restore emulated right-stick
//! camera control (`gameinput::mouse`).
//!
//! Ported from Darner (`crates/darner-hle/src/mousehook.rs`, GPL-3.0,
//! TrustNo1, git.gtahub.st/trustno1/Darner): the look hook and the radial
//! wheel check.
//!
//! Hooks `look_pull` (`0x140e4e3d0`), the one consumer that fills the
//! `LookInputBlock` `(dHeading, dPitch)` radian deltas for both of the
//! title's look cameras. When it returns, the raw mouse motion since the last
//! call, times the sensitivity and the title's own zoom scale (`[block +
//! 0x30]`, `[block + 0x34]`), is added to the deltas `[block + 0x00]`
//! (heading) and `[block + 0x04]` (pitch): no stick, no dead zone, no
//! smoothing, no acceleration. While the weapon / radio wheel is open, or
//! the title has not asked for the camera lately (menus, the map), the mouse
//! goes to the right stick as before. Nothing is hooked unless the hook's
//! prologue matches that build's bytes.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use larp_loader::callhook::{self, Regs};

use crate::modules::gameinput::mouse;

const PREFERRED: usize = 0x1_4000_0000;
const LOOK_PULL: usize = 0x00e4_e3d0;
const LOOK_PULL_PROLOGUE: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53];

const ENGINE_TIME_MS: usize = 0x0abb_ef40;
const UI_FRONTEND_ACTIVE: usize = 0x0984_8c01;
const USER_PAUSE: usize = 0x0abb_e2e0;
const MENU_PAUSE: usize = 0x0abb_e2e1;
const SYS_PAUSE: usize = 0x0744_6278;
const LOCAL_PLAYER: usize = 0x0ab5_6e38;
const UI_HUD_MGR: usize = 0x0999_abd8;
const HUD_STD_STATE_VFN: usize = 0x04df_8430;

const HUD_QUICK_SELECT: u32 = 0x2c79_0e9c; // joaat("hud_quick_select"): weapon / equipment / radio wheel
const HUD_PAUSE_MENU: u32 = 0x01c4_6ad2; // joaat("pause_menu")
const HUD_SHOP_MENU: u32 = 0x4ce0_2008; // joaat("shop_menu")

/// Radians per mouse count at `sensitivity = 1.0` (Darner's default).
const DEFAULT_CAMERA_SENS: f32 = 0.0015;
/// The camera counts as live while the title asked for it this recently.
const LIVE_US: u64 = 100_000;
/// A second look camera that asks within this time gets the same motion.
const BLEND_US: u64 = 1_500;
/// Least time between two logs of the same-tick counters.
const TICK_LOG_US: u64 = 5_000_000;
/// Maximum age of the cached radial-wheel hint before falling back to a live HUD check.
const RADIAL_HINT_MAX_AGE_US: u64 = 50_000;

/// The image, once the look hook is in (0: not hooked).
static BASE: AtomicUsize = AtomicUsize::new(0);
static AFTER: AtomicUsize = AtomicUsize::new(0);
/// Cached radial-wheel flag refreshed on the 8 ms poll so `look_returned` avoids
/// walking the HUD table on the camera thread.
static RADIAL_WHEEL_CACHED: AtomicBool = AtomicBool::new(false);
static RADIAL_WHEEL_CACHED_US: AtomicU64 = AtomicU64::new(0);
/// Mouse counts not yet given to the camera.
static CAM_DX: AtomicI32 = AtomicI32::new(0);
static CAM_DY: AtomicI32 = AtomicI32::new(0);
/// When the title last asked for the camera (µs since [`START`]; 0: never).
static LAST_LOOK_US: AtomicU64 = AtomicU64::new(0);
/// The last hand-out, for the second camera.
static BLEND_LATCH: Mutex<Latch> = Mutex::new(Latch::new());
static START: LazyLock<Instant> = LazyLock::new(Instant::now);

fn parse_direct_camera(value: Option<&str>) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()) {
        None => true,
        Some(v) if v.is_empty() => true,
        Some(v) => !matches!(v.as_str(), "0" | "off" | "false" | "no" | "stick" | "emulated"),
    }
}

/// `LARP_MOUSE_TICK_LATCH=1|on|true|yes`.
fn parse_on(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "on" | "true" | "yes"
        )
    })
}

/// Match the second look camera by the title's engine tick rather than only
/// by [`BLEND_US`] (`LARP_MOUSE_TICK_LATCH=1`; off by default). Set either
/// way, the same-tick counters are logged for an A/B; unset, they are not.
static TICK_LATCH: LazyLock<Option<bool>> = LazyLock::new(|| {
    std::env::var("LARP_MOUSE_TICK_LATCH")
        .ok()
        .map(|v| parse_on(Some(&v)))
});

/// Direct 1:1 mouse camera is on by default when mouse and keyboard are active,
/// unless opted out via `LARP_MOUSE_CAMERA=stick|0|off|false|emulated`.
static WANTED: LazyLock<bool> = LazyLock::new(|| {
    mouse::mnk_enabled() && parse_direct_camera(std::env::var("LARP_MOUSE_CAMERA").ok().as_deref())
});
/// Radians per count at `sensitivity = 1.0` (`LARP_MOUSE_CAMERA_SENS`).
static CAMERA_SENS: LazyLock<f32> = LazyLock::new(|| {
    std::env::var("LARP_MOUSE_CAMERA_SENS")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite() && (0.00005..=0.05).contains(v))
        .unwrap_or(DEFAULT_CAMERA_SENS)
});

thread_local! {
    /// Calls of `look_pull` under way on this thread: `(real_ret, block)`.
    static LOOK_CALLS: RefCell<Vec<(u64, u64)>> = const { RefCell::new(Vec::new()) };
}

fn now_us() -> u64 {
    START.elapsed().as_micros() as u64 + 1
}

fn ptr_ok(at: u64) -> bool {
    at >= 0x1_0000 && (at >> 47) == 0 && (at & 3) == 0
}

/// The mapped image's size, from its headers.
fn image_size(base: usize) -> usize {
    // SAFETY: a mapped image keeps its headers: `e_lfanew` at 0x3c, and the
    // 64-bit optional header's `SizeOfImage` at NT headers + 0x50.
    unsafe {
        let nt = base + ((base + 0x3c) as *const u32).read_unaligned() as usize;
        ((nt + 0x50) as *const u32).read_unaligned() as usize
    }
}

fn bytes(base: usize, rva: usize, n: usize) -> Vec<u8> {
    if rva.saturating_add(n) > image_size(base) {
        return Vec::new();
    }
    // SAFETY: inside the mapped image, whose headers gave its size.
    unsafe { std::slice::from_raw_parts((base + rva) as *const u8, n) }.to_vec()
}

/// Whether the direct 1:1 mouse camera hook is installed (`LARP_MOUSE_CAMERA=direct`).
pub fn active() -> bool {
    BASE.load(Ordering::Acquire) != 0
}

/// Refreshes the cached radial-wheel state from the 8 ms input poll thread.
pub fn refresh_radial_wheel_cache() -> bool {
    let open = is_radial_wheel_active();
    RADIAL_WHEEL_CACHED.store(open, Ordering::Relaxed);
    RADIAL_WHEEL_CACHED_US.store(now_us(), Ordering::Release);
    open
}

fn cached_radial_wheel_active() -> bool {
    let last = RADIAL_WHEEL_CACHED_US.load(Ordering::Acquire);
    if last != 0 && now_us().saturating_sub(last) <= RADIAL_HINT_MAX_AGE_US {
        RADIAL_WHEEL_CACHED.load(Ordering::Relaxed)
    } else {
        is_radial_wheel_active()
    }
}

/// Raw mouse motion (counts), from `WM_INPUT` while the mouse is captured.
pub fn add_motion(dx: i32, dy: i32) {
    if BASE.load(Ordering::Relaxed) != 0 {
        CAM_DX.fetch_add(dx, Ordering::Relaxed);
        CAM_DY.fetch_add(dy, Ordering::Relaxed);
    }
}

/// Drops motion not yet given to the camera (the mouse was let go).
pub fn clear_motion() {
    CAM_DX.store(0, Ordering::Relaxed);
    CAM_DY.store(0, Ordering::Relaxed);
}

/// Whether the mouse turns the camera directly now: the hook is in, the
/// title asked for the camera lately, and no weapon / radio wheel is open.
/// Otherwise the mouse goes to the right stick.
pub fn camera_live() -> bool {
    if BASE.load(Ordering::Relaxed) == 0 || mouse::right_stick_mouse_active() {
        return false;
    }
    let last = LAST_LOOK_US.load(Ordering::Relaxed);
    last != 0 && now_us().saturating_sub(last) < LIVE_US && !cached_radial_wheel_active()
}

/// The last hand-out, and counters of second cameras that missed it.
struct Latch {
    block: usize,
    us: u64,
    /// The title's engine clock (ms) at the hand-out (0: unknown).
    engine_ms: u32,
    dx: i32,
    dy: i32,
    /// A second camera already got this hand-out.
    shared: bool,
    /// Second cameras in the hand-out's engine tick that took fresh motion
    /// (`split`) and found none (`empty`), and second cameras given the hand-out.
    split: u64,
    empty: u64,
    shares: u64,
    logged_us: u64,
}

impl Latch {
    const fn new() -> Self {
        Self {
            block: 0,
            us: 0,
            engine_ms: 0,
            dx: 0,
            dy: 0,
            shared: false,
            split: 0,
            empty: 0,
            shares: 0,
            logged_us: 0,
        }
    }

    /// Whether `block`, asking at `now` with the engine clock at `engine_ms`,
    /// is the second camera of the last hand-out's frame. With `tick`, the
    /// same nonzero engine tick within [`LIVE_US`] also counts, once per
    /// hand-out, so a frozen engine clock never repeats motion.
    fn same_frame(&self, block: usize, now: u64, engine_ms: u32, tick: bool) -> bool {
        if block == self.block || self.block == 0 {
            return false;
        }
        let age = now.saturating_sub(self.us);
        if !tick {
            return age < BLEND_US;
        }
        !self.shared
            && age < LIVE_US
            && (age < BLEND_US || (engine_ms != 0 && engine_ms == self.engine_ms))
    }

    /// The motion for `block`: the last hand-out again for the second camera
    /// of its frame, else `take()` (the gathered counts), dropped when the
    /// camera was last asked for ([`LIVE_US`]) too long ago.
    fn hand_out(
        &mut self,
        block: usize,
        now: u64,
        last_look_us: u64,
        engine_ms: u32,
        tick: bool,
        take: impl FnOnce() -> (i32, i32),
    ) -> (i32, i32) {
        if self.same_frame(block, now, engine_ms, tick) {
            self.shared = true;
            self.shares += 1;
            return (self.dx, self.dy);
        }
        let (dx, dy) = take();
        let (dx, dy) = if last_look_us == 0 || now.saturating_sub(last_look_us) >= LIVE_US {
            (0, 0)
        } else {
            (dx, dy)
        };
        if block != self.block
            && self.block != 0
            && engine_ms != 0
            && engine_ms == self.engine_ms
            && now.saturating_sub(self.us) < LIVE_US
            && (self.dx, self.dy) != (0, 0)
        {
            self.split += 1;
            if (dx, dy) == (0, 0) {
                self.empty += 1;
            }
        }
        *self = Self {
            block,
            us: now,
            engine_ms,
            dx,
            dy,
            shared: false,
            ..*self
        };
        (dx, dy)
    }

    /// The counters, at most every [`TICK_LOG_US`] and only when one moved.
    fn counters_due(&mut self, now: u64) -> Option<(u64, u64, u64)> {
        if now.saturating_sub(self.logged_us) < TICK_LOG_US || (self.split == 0 && self.shares == 0)
        {
            return None;
        }
        self.logged_us = now;
        let out = (self.split, self.empty, self.shares);
        (self.split, self.empty, self.shares) = (0, 0, 0);
        Some(out)
    }
}

/// The motion since the last hand-out; repeated for the second camera of the
/// same frame ([`Latch::same_frame`]). Motion gathered while the camera was
/// not asked for (menus, the map) is dropped, so the view does not jump afterwards.
fn take_motion(block: usize, engine_ms: u32) -> (i32, i32) {
    let now = now_us();
    let last = LAST_LOOK_US.swap(now, Ordering::Relaxed);
    let mut latch = BLEND_LATCH.lock().unwrap_or_else(|e| e.into_inner());
    let tick = *TICK_LATCH == Some(true);
    let out = latch.hand_out(block, now, last, engine_ms, tick, || {
        (
            CAM_DX.swap(0, Ordering::AcqRel),
            CAM_DY.swap(0, Ordering::AcqRel),
        )
    });
    let due = latch.counters_due(now).filter(|_| TICK_LATCH.is_some());
    drop(latch);
    if let Some((split, empty, shares)) = due {
        tracing::info!(
            tick_latch = tick,
            split,
            empty,
            shares,
            "mouse camera: second cameras in the same engine tick (split: took fresh motion, empty: found none; shares: given the first's)"
        );
    }
    out
}

unsafe extern "C" fn look_entered(regs: *mut Regs) {
    // SAFETY: `callhook`'s saved volatile registers and stack return slot.
    let regs = unsafe { &mut *regs };
    let block = regs.rcx;
    if !ptr_ok(block) {
        return;
    }
    LOOK_CALLS.with(|c| c.borrow_mut().push((regs.ret, block)));
    regs.ret = AFTER.load(Ordering::Relaxed) as u64;
}

unsafe extern "C" fn look_returned(_rax: u64, slot: *mut u64) {
    let Some((ret, block)) = LOOK_CALLS.with(|c| c.borrow_mut().pop()) else {
        crate::hook_return_lost("the mouse look hook (mousehook)");
    };
    // SAFETY: `after_code`'s return-address slot on the stack.
    unsafe { *slot = ret };

    if !mouse::mouse_captured() {
        clear_motion();
        LAST_LOOK_US.store(now_us(), Ordering::Relaxed);
        return;
    }
    if cached_radial_wheel_active() || mouse::right_stick_mouse_active() {
        clear_motion();
        return;
    }
    let base = BASE.load(Ordering::Relaxed);
    // SAFETY: `BASE` is set only for the known build; `ENGINE_TIME_MS` lies in its `.data`.
    let now_ms = unsafe { ((base + ENGINE_TIME_MS) as *const u32).read_unaligned() };
    let (dx, dy) = take_motion(block as usize, now_ms);
    if dx == 0 && dy == 0 {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        let sens = *CAMERA_SENS * mouse::camera_look_sensitivity();
        let invert_y = mouse::look_invert_y();
        // SAFETY: `block` is the live `LookInputBlock` whose callee just
        // filled `+0x00..+0x38`.
        unsafe {
            let zoom_x = (block as *const u8).add(0x30).cast::<f32>().read_unaligned();
            let zoom_y = (block as *const u8).add(0x34).cast::<f32>().read_unaligned();
            let sx = if zoom_x.is_finite() && (0.02..=2.0).contains(&zoom_x) { zoom_x } else { 1.0 };
            let sy = if zoom_y.is_finite() && (0.02..=2.0).contains(&zoom_y) { zoom_y } else { 1.0 };
            // Z up, right handed: the mouse right (+dx) turns clockwise
            // (-heading), the mouse up (-dy) raises the pitch.
            let dh = -(dx as f32) * sens * sx;
            let dp = if invert_y { dy as f32 } else { -(dy as f32) } * sens * sy;
            let heading_ptr = (block as *mut u8).cast::<f32>();
            let pitch_ptr = (block as *mut u8).add(0x04).cast::<f32>();
            let cur_h = heading_ptr.read_unaligned();
            let cur_p = pitch_ptr.read_unaligned();
            heading_ptr.write_unaligned(if cur_h.is_finite() { cur_h + dh } else { dh });
            pitch_ptr.write_unaligned(if cur_p.is_finite() { cur_p + dp } else { dp });
            // The block's "looked lately" fields, as a stick that moved.
            (block as *mut u8).add(0x8c).cast::<f32>().write_unaligned(1.0);
            (block as *mut u8).add(0x90).cast::<u32>().write_unaligned(now_ms);
            (block as *mut u8).add(0x94).write(1);
        }
    });
}

/// Whether the HUD component `hash` is shown, from the HUD manager's sorted
/// table (`count` entries at `entries`).
unsafe fn hud_comp_visible(base: usize, entries: u64, count: usize, hash: u32) -> bool {
    let (mut lo, mut hi) = (0usize, count);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let entry = entries + (mid * 16) as u64;
        // SAFETY: the caller checked `entries` points at a table of `count` entries.
        let entry_hash = unsafe { (entry as *const u32).read_unaligned() };
        match entry_hash.cmp(&hash) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => {
                // SAFETY: each pointer is checked before it is read through.
                unsafe {
                    let comp = ((entry + 8) as *const u64).read_unaligned();
                    if !ptr_ok(comp) {
                        return false;
                    }
                    let vtbl = (comp as *const u64).read_unaligned();
                    if !ptr_ok(vtbl)
                        || ((vtbl + 0x28) as *const u64).read_unaligned()
                            != (base + HUD_STD_STATE_VFN) as u64
                    {
                        return false;
                    }
                    if ((comp + 0x3a) as *const u8).read() != 2
                        || ((comp + 0x38) as *const u16).read_unaligned() != 0
                    {
                        return false;
                    }
                    let vis = ((comp + 0x34) as *const u32).read_unaligned();
                    return (vis & 2) != 0 || (vis & 1) == 0;
                }
            }
        }
    }
    false
}

/// The HUD table, when it is there: `(entries, count)`.
unsafe fn hud_table(base: usize) -> Option<(u64, usize)> {
    // SAFETY: `base + UI_HUD_MGR` lies in the known build's `.data`; the
    // manager is checked before it is read through.
    unsafe {
        let mgr = ((base + UI_HUD_MGR) as *const u64).read_unaligned();
        if !ptr_ok(mgr) {
            return None;
        }
        let entries = ((mgr + 0x20) as *const u64).read_unaligned();
        let count = ((mgr + 0x28) as *const u16).read_unaligned() as usize;
        ((1..=4096).contains(&count) && ptr_ok(entries)).then_some((entries, count))
    }
}

/// Whether the title shows its weapon / equipment / radio wheel
/// (`hud_quick_select`), and no pause or shop menu.
pub fn is_radial_wheel_active() -> bool {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 {
        return false;
    }
    // SAFETY: `BASE` is set only for the known build; the RVAs lie in its `.data`.
    unsafe {
        if *((base + UI_FRONTEND_ACTIVE) as *const u8) != 0
            || *((base + USER_PAUSE) as *const u8) != 0
            || *((base + MENU_PAUSE) as *const u8) != 0
            || *((base + SYS_PAUSE) as *const u8) != 0
            || ((base + LOCAL_PLAYER) as *const u64).read_unaligned() == 0
        {
            return false;
        }
        if let Some((entries, count)) = hud_table(base) {
            if hud_comp_visible(base, entries, count, HUD_PAUSE_MENU)
                || hud_comp_visible(base, entries, count, HUD_SHOP_MENU)
            {
                return false;
            }
            return hud_comp_visible(base, entries, count, HUD_QUICK_SELECT);
        }
    }
    false
}

/// Places the look hook when `LARP_MOUSE_CAMERA=direct` and the image is
/// build 1.0.2.1 (its hook's prologue matches).
///
/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn install(base: usize) {
    if !*WANTED {
        return;
    }
    let found = bytes(base, LOOK_PULL, LOOK_PULL_PROLOGUE.len());
    if found != LOOK_PULL_PROLOGUE {
        tracing::warn!(
            ?found,
            "mouse camera: the title's look function differs (another build?): the mouse stays on the right stick"
        );
        return;
    }
    let stub = match callhook::after_stub(look_returned) {
        Ok(stub) => stub,
        Err(e) => {
            tracing::warn!(error = %e, "mouse camera: no direct camera (after_stub failed)");
            return;
        }
    };
    AFTER.store(stub, Ordering::Relaxed);
    BASE.store(base, Ordering::Release);
    // SAFETY: the caller's promise; `hook_entry` checks the 8-byte prologue again.
    match unsafe { callhook::hook_entry(base + LOOK_PULL, &LOOK_PULL_PROLOGUE, look_entered) } {
        Ok(()) => tracing::info!(
            at = format_args!("{:#x}", PREFERRED + LOOK_PULL),
            radians_per_count = *CAMERA_SENS,
            "mouse camera: direct 1:1 camera hook installed (LARP_MOUSE_CAMERA=direct)"
        ),
        Err(e) => {
            BASE.store(0, Ordering::Release);
            tracing::warn!(error = %e, "mouse camera: hook not placed; the mouse stays on the right stick");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BLEND_US, LIVE_US, Latch, parse_direct_camera, parse_on};

    const A: usize = 0x1000;
    const B: usize = 0x2000;

    /// Hands out from a fake accumulator `acc` (drained on a take).
    fn ask(
        l: &mut Latch,
        acc: &mut (i32, i32),
        block: usize,
        now: u64,
        last: u64,
        ms: u32,
        tick: bool,
    ) -> (i32, i32) {
        l.hand_out(block, now, last, ms, tick, || std::mem::take(acc))
    }

    #[test]
    fn tick_latch_is_opt_in() {
        assert!(!parse_on(None));
        assert!(!parse_on(Some("")));
        assert!(!parse_on(Some("0")));
        assert!(!parse_on(Some("off")));
        assert!(parse_on(Some("1")));
        assert!(parse_on(Some(" On ")));
        assert!(parse_on(Some("true")));
    }

    #[test]
    fn wall_clock_window_shares_only_within_blend_us() {
        for tick in [false, true] {
            let mut l = Latch::new();
            let mut acc = (30, -4);
            assert_eq!(ask(&mut l, &mut acc, A, 1_000, 900, 0, tick), (30, -4));
            acc = (2, 0);
            // B within BLEND_US gets A's motion, and the accumulator stays.
            assert_eq!(
                ask(&mut l, &mut acc, B, 1_000 + BLEND_US - 1, 1_000, 0, tick),
                (30, -4)
            );
            assert_eq!(acc, (2, 0));
        }
    }

    #[test]
    fn late_second_camera_in_same_tick() {
        // Off: B asks 5 ms after A in the same engine tick and gets an empty accumulator.
        let mut l = Latch::new();
        let mut acc = (40, 8);
        assert_eq!(
            ask(&mut l, &mut acc, A, 100_000, 60_000, 777, false),
            (40, 8)
        );
        assert_eq!(
            ask(&mut l, &mut acc, B, 105_000, 100_000, 777, false),
            (0, 0)
        );
        assert_eq!((l.split, l.empty, l.shares), (1, 1, 0));

        // On: the same B gets A's motion.
        let mut l = Latch::new();
        let mut acc = (40, 8);
        assert_eq!(
            ask(&mut l, &mut acc, A, 100_000, 60_000, 777, true),
            (40, 8)
        );
        assert_eq!(
            ask(&mut l, &mut acc, B, 105_000, 100_000, 777, true),
            (40, 8)
        );
        assert_eq!((l.split, l.empty, l.shares), (0, 0, 1));
        // The next frame's A takes fresh motion.
        acc = (5, 1);
        assert_eq!(
            ask(&mut l, &mut acc, A, 140_000, 105_000, 817, true),
            (5, 1)
        );
    }

    #[test]
    fn next_tick_takes_fresh_motion() {
        let mut l = Latch::new();
        let mut acc = (12, 0);
        assert_eq!(
            ask(&mut l, &mut acc, A, 100_000, 60_000, 777, true),
            (12, 0)
        );
        acc = (3, 0);
        assert_eq!(
            ask(&mut l, &mut acc, B, 140_000, 100_000, 817, true),
            (3, 0)
        );
        assert_eq!((l.split, l.shares), (0, 0));
    }

    #[test]
    fn zero_engine_clock_falls_back_to_wall_clock() {
        let mut l = Latch::new();
        let mut acc = (12, 0);
        assert_eq!(ask(&mut l, &mut acc, A, 100_000, 60_000, 0, true), (12, 0));
        acc = (3, 0);
        assert_eq!(ask(&mut l, &mut acc, B, 105_000, 100_000, 0, true), (3, 0));
    }

    #[test]
    fn frozen_engine_clock_never_repeats_motion() {
        let mut l = Latch::new();
        let mut acc = (20, 0);
        assert_eq!(
            ask(&mut l, &mut acc, A, 100_000, 60_000, 500, true),
            (20, 0)
        );
        assert_eq!(
            ask(&mut l, &mut acc, B, 110_000, 100_000, 500, true),
            (20, 0)
        );
        // B again in the same (frozen) tick: a take, not a second share.
        acc = (7, 0);
        assert_eq!(
            ask(&mut l, &mut acc, B, 120_000, 110_000, 500, true),
            (7, 0)
        );
        assert_eq!(
            ask(&mut l, &mut acc, B, 130_000, 120_000, 500, true),
            (0, 0)
        );
        // A pairing older than LIVE_US is never shared.
        let mut l = Latch::new();
        let mut acc = (20, 0);
        ask(&mut l, &mut acc, A, 100_000, 60_000, 500, true);
        acc = (4, 0);
        assert_eq!(
            ask(&mut l, &mut acc, B, 100_000 + LIVE_US, 150_000, 500, true),
            (4, 0)
        );
    }

    #[test]
    fn motion_after_a_long_gap_is_dropped() {
        let mut l = Latch::new();
        let mut acc = (50, 50);
        assert_eq!(
            ask(&mut l, &mut acc, A, 500_000, 500_000 - LIVE_US, 1, true),
            (0, 0)
        );
        assert_eq!(acc, (0, 0));
    }

    #[test]
    fn counters_log_at_most_every_few_seconds() {
        let mut l = Latch {
            split: 3,
            empty: 2,
            shares: 1,
            ..Latch::new()
        };
        assert_eq!(l.counters_due(1_000), None);
        assert_eq!(l.counters_due(super::TICK_LOG_US), Some((3, 2, 1)));
        assert_eq!((l.split, l.empty, l.shares), (0, 0, 0));
        l.split = 1;
        assert_eq!(l.counters_due(super::TICK_LOG_US + 1), None);
    }

    #[test]
    fn direct_camera_defaults_on_with_stick_opt_out() {
        assert!(parse_direct_camera(None));
        assert!(parse_direct_camera(Some("")));
        assert!(parse_direct_camera(Some("direct")));
        assert!(parse_direct_camera(Some("1")));
        assert!(parse_direct_camera(Some("native")));
        assert!(!parse_direct_camera(Some("stick")));
        assert!(!parse_direct_camera(Some("emulated")));
        assert!(!parse_direct_camera(Some("0")));
        assert!(!parse_direct_camera(Some("off")));
        assert!(!parse_direct_camera(Some("false")));
        assert!(!parse_direct_camera(Some(" OFF ")));
    }
}
