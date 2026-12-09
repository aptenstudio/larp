//! Ported from Darner (crates/darner-loader/src/callhook.rs, GPL-3.0, TrustNo1,
//! git.gtahub.st/trustno1/Darner, release v2026.12.04.01) for the native mouse camera
//! (`larp_hle::mousehook`). Unchanged but for this note and larp's own
//! additions below the Darner code: [`redirect_branch`] (a `call` or tail
//! `jmp` whose routine also sees rsi, rdi, r12 and xmm0-5, [`FullRegs`]),
//! [`full_thunk_to`] (the same thunk for a pointer the title calls through)
//! and [`after_stub_rax`] (an after routine that may change `rax`).
//!
//! Small hooks in the title's code: a `call rel32` redirected to a thunk
//! (call-site redirect), or a function entry turned into a jump to one
//! (entry hook). Same mechanism as the static TLS redirect (`crate::tls`):
//! generated code on a page within `rel32` reach of the image, the title's
//! bytes rewritten while no title code runs, after checking them.
//!
//! The thunk saves every volatile register, the flags and xmm0-5, calls a
//! routine of ours with a pointer to the saved general registers
//! ([`Regs`]), restores everything, runs the bytes it replaced (an entry
//! hook's prologue; nothing for a call site) and jumps on to the original
//! code: the title sees the same registers, flags and stack as without it.
//! The routine runs on a 16-byte aligned stack with its shadow space.
//!
//! A routine may replace [`Regs::ret`] (the return address of the call
//! being made) with an [`after_stub`]: the function then returns there,
//! the stub calls a second routine with the function's `rax` and a slot to
//! put the real return address in, and returns there with `rax` and xmm0
//! as the function left them.

use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Result, bail};
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// The general registers as the thunk saved them, lowest address first;
/// `ret` is the return address on the stack (writable: see the module).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Regs {
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rax: u64,
    pub flags: u64,
    pub ret: u64,
}

/// Called before the hooked code, with the saved registers.
pub type Before = unsafe extern "C" fn(*mut Regs);
/// Called when a function whose return an [`after_stub`] took returns:
/// its `rax`, and the slot to write the real return address into.
pub type After = unsafe extern "C" fn(u64, *mut u64);

/// Whether `code` (5 bytes at address `site`) is `call target`.
pub fn is_call_to(code: &[u8], site: usize, target: usize) -> bool {
    code.len() >= 5
        && code[0] == 0xE8
        && (site as i64 + 5 + i64::from(i32::from_le_bytes([code[1], code[2], code[3], code[4]]))) as usize == target
}

/// The thunk: saves, calls `before`, restores, runs `replaced`, jumps to
/// `resume`. Position independent.
fn before_thunk(before: usize, replaced: &[u8], resume: usize) -> Vec<u8> {
    let mut c = vec![0x9C, 0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53];
    c.extend([0x48, 0x81, 0xEC, 0x88, 0, 0, 0]); // sub rsp, 0x88
    for x in 0..6u8 {
        c.extend([0xF3, 0x0F, 0x7F, 0x44 | x << 3, 0x24, 0x20 + 0x10 * x]); // movdqu [rsp+..], xmmN
    }
    c.extend([0x48, 0x8D, 0x8C, 0x24, 0x88, 0, 0, 0]); // lea rcx, [rsp+0x88]: the saved registers
    c.extend([0x48, 0xB8]);
    c.extend((before as u64).to_le_bytes()); // mov rax, before
    c.extend([0xFF, 0xD0]); // call rax
    for x in 0..6u8 {
        c.extend([0xF3, 0x0F, 0x6F, 0x44 | x << 3, 0x24, 0x20 + 0x10 * x]); // movdqu xmmN, [rsp+..]
    }
    c.extend([0x48, 0x81, 0xC4, 0x88, 0, 0, 0]); // add rsp, 0x88
    c.extend([0x41, 0x5B, 0x41, 0x5A, 0x41, 0x59, 0x41, 0x58, 0x5A, 0x59, 0x58, 0x9D]);
    c.extend(replaced);
    c.extend([0xFF, 0x25, 0, 0, 0, 0]); // jmp [rip]
    c.extend((resume as u64).to_le_bytes());
    c
}

/// The stub a function returns to when a [`Before`] routine took its
/// return ([`after_stub`]).
fn after_code(after: usize) -> Vec<u8> {
    let mut c = vec![0x48, 0x83, 0xEC, 0x08, 0x50, 0x48, 0x83, 0xEC, 0x30]; // sub rsp,8; push rax; sub rsp,0x30
    c.extend([0xF3, 0x0F, 0x7F, 0x44, 0x24, 0x20]); // movdqu [rsp+0x20], xmm0
    c.extend([0x48, 0x89, 0xC1, 0x48, 0x8D, 0x54, 0x24, 0x38]); // mov rcx, rax; lea rdx, [rsp+0x38]
    c.extend([0x48, 0xB8]);
    c.extend((after as u64).to_le_bytes());
    c.extend([0xFF, 0xD0]); // call rax
    c.extend([0xF3, 0x0F, 0x6F, 0x44, 0x24, 0x20]); // movdqu xmm0, [rsp+0x20]
    c.extend([0x48, 0x83, 0xC4, 0x30, 0x58, 0xC3]); // add rsp,0x30; pop rax; ret
    c
}

/// Our code on a fresh page near `near_to`, made executable.
fn place(near_to: usize, code: &[u8]) -> Result<usize> {
    if code.len() > 4096 {
        bail!("hook thunk too large");
    }
    let page = crate::tls::near(near_to, 0)?;
    // SAFETY: a fresh writable page of ours, 4096 bytes.
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), page, code.len()) };
    let mut old = 0;
    // SAFETY: our page.
    if unsafe { VirtualProtect(page as _, 4096, PAGE_EXECUTE_READ, &mut old) } == 0 {
        bail!("VirtualProtect(hook thunk) failed: {}", std::io::Error::last_os_error());
    }
    // The page now contains executable code; make the generated thunk visible to the CPU.
    unsafe {
        FlushInstructionCache(GetCurrentProcess(), page as _, code.len());
    }
    Ok(page as usize)
}

/// Writes `bytes` over the code at `at`.
///
/// # Safety
/// `at..at + bytes.len()` is mapped code no thread is running.
unsafe fn write_code(at: usize, bytes: &[u8]) -> Result<()> {
    let mut old = 0;
    // SAFETY: the caller's range.
    if unsafe { VirtualProtect(at as _, bytes.len(), PAGE_EXECUTE_READWRITE, &mut old) } == 0 {
        bail!("VirtualProtect(code) failed: {}", std::io::Error::last_os_error());
    }
    // SAFETY: writable now; see the caller's promise.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len());
        VirtualProtect(at as _, bytes.len(), old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as _, bytes.len());
    }
    Ok(())
}

fn rel32(from_end: usize, to: usize) -> Result<[u8; 4]> {
    let rel = to as i64 - from_end as i64;
    match i32::try_from(rel) {
        Ok(r) => Ok(r.to_le_bytes()),
        Err(_) => bail!("hook thunk out of rel32 reach"),
    }
}

/// Redirects the `call target` at `site` to a thunk that runs `before`,
/// then `target`. Refuses (and changes nothing) unless the 5 bytes there
/// are that call.
///
/// # Safety
/// `site` is mapped title code that no thread runs yet.
pub unsafe fn redirect_call(site: usize, target: usize, before: Before) -> Result<()> {
    // SAFETY: the caller's mapped code.
    let found = unsafe { std::slice::from_raw_parts(site as *const u8, 5) };
    if !is_call_to(found, site, target) {
        bail!("bytes at {site:#x} are {found:02x?}, not a call to {target:#x}");
    }
    let thunk = place(site, &before_thunk(before as usize, &[], target))?;
    let mut call = vec![0xE8];
    call.extend(rel32(site + 5, thunk)?);
    // SAFETY: the caller's promise.
    unsafe { write_code(site, &call) }
}

/// Turns the function entry at `entry`, whose first bytes must be
/// `prologue` (whole instructions, position independent, at least 5
/// bytes), into a jump to a thunk that runs `before`, then the prologue,
/// then the function from `entry + prologue.len()`. Refuses (and changes
/// nothing) if the bytes differ.
///
/// # Safety
/// `entry` is mapped title code that no thread runs yet, and no code jumps
/// into the middle of the prologue.
pub unsafe fn hook_entry(entry: usize, prologue: &[u8], before: Before) -> Result<()> {
    if prologue.len() < 5 {
        bail!("a prologue of {} bytes has no room for a jump", prologue.len());
    }
    // SAFETY: the caller's mapped code.
    let found = unsafe { std::slice::from_raw_parts(entry as *const u8, prologue.len()) };
    if found != prologue {
        bail!("bytes at {entry:#x} are {found:02x?}, expected {prologue:02x?}");
    }
    let thunk = place(entry, &before_thunk(before as usize, prologue, entry + prologue.len()))?;
    let mut jump = vec![0xE9];
    jump.extend(rel32(entry + 5, thunk)?);
    jump.resize(prologue.len(), 0x90);
    // SAFETY: the caller's promise.
    unsafe { write_code(entry, &jump) }
}

/// Writes `new` over the code at `at` if the bytes there are `expected`
/// (refuses, changing nothing, otherwise; the error names what is there).
///
/// # Safety
/// `at` is mapped title code that no thread runs yet.
pub unsafe fn patch_bytes(at: usize, expected: &[u8], new: &[u8]) -> Result<()> {
    // SAFETY: the caller's mapped code.
    let found = unsafe { std::slice::from_raw_parts(at as *const u8, expected.len()) };
    if found != expected {
        bail!("bytes at {at:#x} are {found:02x?}, expected {expected:02x?}");
    }
    // SAFETY: the caller's promise.
    unsafe { write_code(at, new) }
}

/// The address of a stub that calls `after` (see the module); one per
/// routine, made once.
pub fn after_stub(after: After) -> Result<usize> {
    static MADE: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());
    static NEAR: AtomicUsize = AtomicUsize::new(0);
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&(_, stub)) = made.iter().find(|m| m.0 == after as usize) {
        return Ok(stub);
    }
    // Anywhere does: the stub is reached by a return, not a rel32.
    let near_to = match NEAR.load(Ordering::Relaxed) {
        0 => after as usize,
        n => n,
    };
    let stub = place(near_to, &after_code(after as usize))?;
    NEAR.store(stub, Ordering::Relaxed);
    made.push((after as usize, stub));
    Ok(stub)
}

// --- larp's additions -------------------------------------------------------

/// The registers a [`redirect_branch`] routine sees, lowest address first:
/// xmm0-5 (each 16 bytes, written back when the routine returns, so an
/// argument passed in one can be changed), the caller's rsi, rdi and r12
/// (read only by contract: they belong to the caller), then [`Regs`].
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FullRegs {
    pub xmm: [[u32; 4]; 6],
    pub r12: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub regs: Regs,
}

const _: () = assert!(size_of::<FullRegs>() == 0x60 + 3 * 8 + size_of::<Regs>());

impl FullRegs {
    /// The low float of xmm `n` (a float argument in that register).
    pub fn float(&self, n: usize) -> f32 {
        f32::from_bits(self.xmm[n][0])
    }

    /// Sets the low float of xmm `n`.
    pub fn set_float(&mut self, n: usize, value: f32) {
        self.xmm[n][0] = value.to_bits();
    }
}

/// Called before the hooked branch's target, with [`FullRegs`].
pub type BeforeFull = unsafe extern "C" fn(*mut FullRegs);
/// Called when a function whose return an [`after_stub_rax`] took returns:
/// its `rax` (writable: the caller gets what is there), and the slot to
/// write the real return address into.
pub type AfterRax = unsafe extern "C" fn(*mut u64, *mut u64);

/// A rel32 branch in the title's code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Branch {
    /// `call rel32` (E8).
    Call,
    /// `jmp rel32` (E9): a tail call, whose target returns to the caller's caller.
    Jump,
}

impl Branch {
    fn opcode(self) -> u8 {
        match self {
            Branch::Call => 0xE8,
            Branch::Jump => 0xE9,
        }
    }
}

/// Whether `code` (5 bytes at address `site`) is a `kind` branch to `target`.
pub fn is_branch_to(kind: Branch, code: &[u8], site: usize, target: usize) -> bool {
    code.len() >= 5
        && code[0] == kind.opcode()
        && (site as i64 + 5 + i64::from(i32::from_le_bytes([code[1], code[2], code[3], code[4]]))) as usize == target
}

/// The full thunk: saves the volatile registers, the flags, rsi, rdi, r12
/// and xmm0-5, calls `before` with them ([`FullRegs`]), restores them (xmm
/// and the volatile registers as the routine left them) and jumps to
/// `resume`. Eleven pushes keep the stack as aligned as at entry; the
/// 0x80 below them hold the shadow space and the xmm slots. Position
/// independent.
fn full_thunk(before: usize, resume: usize) -> Vec<u8> {
    let mut c = vec![0x9C, 0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53];
    c.extend([0x56, 0x57, 0x41, 0x54]); // push rsi; push rdi; push r12
    c.extend([0x48, 0x81, 0xEC, 0x80, 0, 0, 0]); // sub rsp, 0x80
    for x in 0..6u8 {
        c.extend([0xF3, 0x0F, 0x7F, 0x44 | x << 3, 0x24, 0x20 + 0x10 * x]); // movdqu [rsp+..], xmmN
    }
    c.extend([0x48, 0x8D, 0x4C, 0x24, 0x20]); // lea rcx, [rsp+0x20]: the saved registers
    c.extend([0x48, 0xB8]);
    c.extend((before as u64).to_le_bytes()); // mov rax, before
    c.extend([0xFF, 0xD0]); // call rax
    for x in 0..6u8 {
        c.extend([0xF3, 0x0F, 0x6F, 0x44 | x << 3, 0x24, 0x20 + 0x10 * x]); // movdqu xmmN, [rsp+..]
    }
    c.extend([0x48, 0x81, 0xC4, 0x80, 0, 0, 0]); // add rsp, 0x80
    c.extend([0x41, 0x5C, 0x5F, 0x5E]); // pop r12; pop rdi; pop rsi
    c.extend([0x41, 0x5B, 0x41, 0x5A, 0x41, 0x59, 0x41, 0x58, 0x5A, 0x59, 0x58, 0x9D]);
    c.extend([0xFF, 0x25, 0, 0, 0, 0]); // jmp [rip]
    c.extend((resume as u64).to_le_bytes());
    c
}

/// Redirects the `kind` branch to `target` at `site` to a thunk that runs
/// `before` with [`FullRegs`], then goes on to `target`. Refuses (and
/// changes nothing) unless the 5 bytes there are that branch.
///
/// # Safety
/// `site` is mapped title code that no thread runs yet.
pub unsafe fn redirect_branch(kind: Branch, site: usize, target: usize, before: BeforeFull) -> Result<()> {
    // SAFETY: the caller's mapped code.
    let found = unsafe { std::slice::from_raw_parts(site as *const u8, 5) };
    if !is_branch_to(kind, found, site, target) {
        bail!("bytes at {site:#x} are {found:02x?}, not a {kind:?} to {target:#x}");
    }
    let thunk = place(site, &full_thunk(before as usize, target))?;
    let mut branch = vec![kind.opcode()];
    branch.extend(rel32(site + 5, thunk)?);
    // SAFETY: the caller's promise.
    unsafe { write_code(site, &branch) }
}

/// A [`redirect_branch`] thunk on its own, for code the title reaches
/// through a pointer (a vtable slot) rather than a branch: it runs `before`
/// with [`FullRegs`], then jumps to `resume` with every register, the flags
/// and the stack as the caller left them, so any number of arguments pass
/// through. The caller writes its address where the pointer was (and checks
/// what it replaces); placed near `near_to`.
pub fn full_thunk_to(near_to: usize, before: BeforeFull, resume: usize) -> Result<usize> {
    place(near_to, &full_thunk(before as usize, resume))
}

/// [`after_code`] whose routine gets a pointer to the saved `rax` instead
/// of its value, so it can change what the function returns.
fn after_rax_code(after: usize) -> Vec<u8> {
    let mut c = vec![0x48, 0x83, 0xEC, 0x08, 0x50, 0x48, 0x83, 0xEC, 0x30]; // sub rsp,8; push rax; sub rsp,0x30
    c.extend([0xF3, 0x0F, 0x7F, 0x44, 0x24, 0x20]); // movdqu [rsp+0x20], xmm0
    c.extend([0x48, 0x8D, 0x4C, 0x24, 0x30, 0x48, 0x8D, 0x54, 0x24, 0x38]); // lea rcx, [rsp+0x30]; lea rdx, [rsp+0x38]
    c.extend([0x48, 0xB8]);
    c.extend((after as u64).to_le_bytes());
    c.extend([0xFF, 0xD0]); // call rax
    c.extend([0xF3, 0x0F, 0x6F, 0x44, 0x24, 0x20]); // movdqu xmm0, [rsp+0x20]
    c.extend([0x48, 0x83, 0xC4, 0x30, 0x58, 0xC3]); // add rsp,0x30; pop rax; ret
    c
}

/// The address of a stub that calls `after` with a writable `rax` (see
/// [`AfterRax`]); one per routine, made once.
pub fn after_stub_rax(after: AfterRax) -> Result<usize> {
    static MADE: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&(_, stub)) = made.iter().find(|m| m.0 == after as usize) {
        return Ok(stub);
    }
    // Anywhere does: the stub is reached by a return, not a rel32.
    let stub = place(after as usize, &after_rax_code(after as usize))?;
    made.push((after as usize, stub));
    Ok(stub)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static SEEN: Mutex<Vec<Regs>> = Mutex::new(Vec::new());
    static ENTRY_SEEN: Mutex<Vec<Regs>> = Mutex::new(Vec::new());
    static RETURNED: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
    static STUB: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn target(a: u64, b: u64, c: u64, d: u64) -> u64 {
        a * 1000 + b * 100 + c * 10 + d
    }

    unsafe extern "C" fn record(regs: *mut Regs) {
        // SAFETY: the thunk's saved registers.
        let r = unsafe { *regs };
        SEEN.lock().unwrap().push(r);
    }

    thread_local! {
        static RETURNS: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    unsafe extern "C" fn take_return(regs: *mut Regs) {
        // SAFETY: the thunk's saved registers.
        let r = unsafe { &mut *regs };
        ENTRY_SEEN.lock().unwrap().push(*r);
        RETURNS.with(|s| s.borrow_mut().push(r.ret));
        r.ret = STUB.load(Ordering::Relaxed) as u64;
    }

    unsafe extern "C" fn returned(rax: u64, slot: *mut u64) {
        let ret = RETURNS.with(|s| s.borrow_mut().pop()).expect("a taken return");
        RETURNED.lock().unwrap().push((rax, ret));
        // SAFETY: the stub's slot.
        unsafe { *slot = ret };
    }

    /// Writable code of ours near `to`: `bytes` at its start.
    fn code_page(to: usize, bytes: &[u8]) -> usize {
        let page = crate::tls::near(to, 0).unwrap();
        // SAFETY: our fresh page.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), page, bytes.len()) };
        let mut old = 0;
        // SAFETY: our page.
        unsafe { VirtualProtect(page as _, 4096, PAGE_EXECUTE_READ, &mut old) };
        page as usize
    }

    #[test]
    fn a_call_is_recognised_by_its_bytes() {
        let site = 0x1_4000_1000usize;
        let target = 0x1_4000_1040usize;
        let mut code = vec![0xE8];
        code.extend(((target - site - 5) as i32).to_le_bytes());
        assert!(is_call_to(&code, site, target));
        assert!(!is_call_to(&code, site, target + 1));
        code[0] = 0xE9;
        assert!(!is_call_to(&code, site, target));
        assert!(!is_call_to(&code[..4], site, target));
    }

    #[test]
    fn a_redirected_call_runs_the_routine_then_the_target_with_the_same_registers() {
        let t = target as *const () as usize;
        // sub rsp,0x28; call target; add rsp,0x28; ret
        let mut code = vec![0x48, 0x83, 0xEC, 0x28, 0xE8, 0, 0, 0, 0, 0x48, 0x83, 0xC4, 0x28, 0xC3];
        let probe = crate::tls::near(t, 0).unwrap() as usize;
        code[5..9].copy_from_slice(&rel32(probe + 9, t).unwrap());
        // SAFETY: our fresh page.
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), probe as *mut u8, code.len()) };
        let mut old = 0;
        // SAFETY: our page.
        unsafe { VirtualProtect(probe as _, 4096, PAGE_EXECUTE_READ, &mut old) };
        let site = probe + 4;
        // SAFETY: our executable page with that four-argument Win64 routine.
        let f: extern "C" fn(u64, u64, u64, u64) -> u64 = unsafe { std::mem::transmute(probe) };
        // Wrong target: refused, nothing changed.
        // SAFETY: our page, not running.
        assert!(unsafe { redirect_call(site, t + 1, record) }.is_err());
        // SAFETY: our page, not running.
        unsafe { redirect_call(site, t, record) }.unwrap();
        SEEN.lock().unwrap().clear();
        assert_eq!(f(1, 2, 3, 4), 1234);
        assert_eq!(f(5, 6, 7, 8), 5678);
        let seen = SEEN.lock().unwrap().clone();
        assert_eq!(seen.len(), 2);
        assert_eq!((seen[0].rcx, seen[0].rdx, seen[0].r8, seen[0].r9), (1, 2, 3, 4));
        assert_eq!(seen[0].ret as usize, site + 5);
        assert_eq!((seen[1].rcx, seen[1].r9), (5, 8));
    }

    #[test]
    fn an_entry_hook_sees_the_arguments_and_the_return() {
        // push rsi; push rdi; push rbx; sub rsp,0x20 | lea rax,[rcx+rdx] |
        // add rsp,0x20; pop rbx; pop rdi; pop rsi; ret
        let prologue = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20];
        let mut code = prologue.to_vec();
        code.extend([0x48, 0x8D, 0x04, 0x11, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0xC3]);
        let entry = code_page(record as *const () as usize, &code);
        STUB.store(after_stub(returned).unwrap(), Ordering::Relaxed);
        // SAFETY: our page, not running.
        assert!(unsafe { hook_entry(entry, &[0x55, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20], take_return) }.is_err());
        // SAFETY: as above: refused, so the bytes are as they were.
        assert_eq!(unsafe { std::slice::from_raw_parts(entry as *const u8, 7) }, &prologue);
        // SAFETY: our page, not running.
        unsafe { hook_entry(entry, &prologue, take_return) }.unwrap();
        // SAFETY: our executable page with that two-argument Win64 routine.
        let f: extern "C" fn(u64, u64) -> u64 = unsafe { std::mem::transmute(entry) };
        ENTRY_SEEN.lock().unwrap().clear();
        RETURNED.lock().unwrap().clear();
        assert_eq!(f(40, 2), 42);
        assert_eq!(f(7, 8), 15);
        let seen = ENTRY_SEEN.lock().unwrap().clone();
        assert_eq!((seen[0].rcx, seen[0].rdx), (40, 2));
        let back = RETURNED.lock().unwrap().clone();
        assert_eq!(back.iter().map(|b| b.0).collect::<Vec<_>>(), [42, 15]);
        assert_eq!(back[0].1, seen[0].ret);
    }

    static FULL_SEEN: Mutex<Vec<(u64, u64, u64)>> = Mutex::new(Vec::new());
    static RAX_STUB: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn floats(a: f32, b: f32) -> f32 {
        a * 10.0 + b
    }

    unsafe extern "C" fn see_callee_saved(regs: *mut FullRegs) {
        // SAFETY: the thunk's saved registers.
        let r = unsafe { &mut *regs };
        FULL_SEEN.lock().unwrap().push((r.rdi, r.rsi, r.regs.rcx));
    }

    unsafe extern "C" fn second_float_is_seven(regs: *mut FullRegs) {
        // SAFETY: the thunk's saved registers.
        let r = unsafe { &mut *regs };
        assert_eq!(r.float(0), 1.0);
        r.set_float(1, 7.0);
    }

    thread_local! {
        static RAX_RETURNS: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    unsafe extern "C" fn take_return_full(regs: *mut FullRegs) {
        // SAFETY: the thunk's saved registers.
        let r = unsafe { &mut *regs };
        RAX_RETURNS.with(|s| s.borrow_mut().push(r.regs.ret));
        r.regs.ret = RAX_STUB.load(Ordering::Relaxed) as u64;
    }

    unsafe extern "C" fn returned_plus_one(rax: *mut u64, slot: *mut u64) {
        let ret = RAX_RETURNS.with(|s| s.borrow_mut().pop()).expect("a taken return");
        // SAFETY: the stub's saved rax and return slot.
        unsafe {
            *slot = ret;
            *rax += 1;
        }
    }

    /// Our executable code near `to` with `code`, and `call/jmp to` written at `at`.
    fn probe(to: usize, mut code: Vec<u8>, at: usize) -> usize {
        let page = crate::tls::near(to, 0).unwrap() as usize;
        let rel = rel32(page + at + 5, to).unwrap();
        code[at + 1..at + 5].copy_from_slice(&rel);
        // SAFETY: our fresh page.
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), page as *mut u8, code.len()) };
        let mut old = 0;
        // SAFETY: our page.
        unsafe { VirtualProtect(page as _, 4096, PAGE_EXECUTE_READ, &mut old) };
        page
    }

    #[test]
    fn a_full_redirect_sees_the_callers_rsi_and_rdi_and_can_change_a_float_argument() {
        let t = target as *const () as usize;
        // push rsi; push rdi; mov rdi, rcx; mov rsi, rdx; sub rsp,0x28; call target;
        // add rsp,0x28; pop rdi; pop rsi; ret
        let code = vec![
            0x56, 0x57, 0x48, 0x89, 0xCF, 0x48, 0x89, 0xD6, 0x48, 0x83, 0xEC, 0x28, 0xE8, 0, 0, 0, 0, 0x48, 0x83,
            0xC4, 0x28, 0x5F, 0x5E, 0xC3,
        ];
        let page = probe(t, code, 12);
        // SAFETY: our page, not running.
        assert!(unsafe { redirect_branch(Branch::Jump, page + 12, t, see_callee_saved) }.is_err());
        // SAFETY: our page, not running.
        unsafe { redirect_branch(Branch::Call, page + 12, t, see_callee_saved) }.unwrap();
        // SAFETY: our executable page with that four-argument Win64 routine.
        let f: extern "C" fn(u64, u64, u64, u64) -> u64 = unsafe { std::mem::transmute(page) };
        FULL_SEEN.lock().unwrap().clear();
        assert_eq!(f(1, 2, 3, 4), 1234);
        assert_eq!(FULL_SEEN.lock().unwrap().clone(), [(1, 2, 1)]);

        let fl = floats as *const () as usize;
        // sub rsp,0x28; call floats; add rsp,0x28; ret
        let code = vec![0x48, 0x83, 0xEC, 0x28, 0xE8, 0, 0, 0, 0, 0x48, 0x83, 0xC4, 0x28, 0xC3];
        let page = probe(fl, code, 4);
        // SAFETY: our page, not running.
        unsafe { redirect_branch(Branch::Call, page + 4, fl, second_float_is_seven) }.unwrap();
        // SAFETY: our executable page with that two-float Win64 routine.
        let g: extern "C" fn(f32, f32) -> f32 = unsafe { std::mem::transmute(page) };
        assert_eq!(g(1.0, 2.0), 17.0);
    }

    static POINTER_SEEN: Mutex<Vec<u64>> = Mutex::new(Vec::new());

    extern "C" fn six(a: u64, b: u64, c: u64, d: u64, e: u64, f: u64) -> u64 {
        a * 100_000 + b * 10_000 + c * 1000 + d * 100 + e * 10 + f
    }

    unsafe extern "C" fn see_this(regs: *mut FullRegs) {
        // SAFETY: the thunk's saved registers.
        let r = unsafe { &*regs };
        POINTER_SEEN.lock().unwrap().push(r.regs.rcx);
    }

    #[test]
    fn a_pointer_thunk_sees_the_first_argument_and_passes_stack_arguments_on() {
        let t = six as *const () as usize;
        let thunk = full_thunk_to(t, see_this, t).unwrap();
        // A two-slot "vtable" whose second slot points at the thunk.
        let slots = [0usize, thunk];
        // SAFETY: the thunk jumps on to `six`, a six-argument Win64 routine.
        let f: extern "C" fn(u64, u64, u64, u64, u64, u64) -> u64 =
            unsafe { std::mem::transmute(slots[1]) };
        POINTER_SEEN.lock().unwrap().clear();
        assert_eq!(f(1, 2, 3, 4, 5, 6), 123_456);
        assert_eq!(f(9, 8, 7, 6, 5, 4), 987_654);
        assert_eq!(POINTER_SEEN.lock().unwrap().clone(), [1, 9]);
    }

    #[test]
    fn a_tail_jump_is_redirected_and_an_after_stub_can_change_the_return_value() {
        let t = target as *const () as usize;
        // jmp target
        let page = probe(t, vec![0xE9, 0, 0, 0, 0], 0);
        RAX_STUB.store(after_stub_rax(returned_plus_one).unwrap(), Ordering::Relaxed);
        // SAFETY: our page, not running.
        assert!(unsafe { redirect_branch(Branch::Call, page, t, take_return_full) }.is_err());
        // SAFETY: our page, not running.
        unsafe { redirect_branch(Branch::Jump, page, t, take_return_full) }.unwrap();
        // SAFETY: our executable page: a tail call of that four-argument Win64 routine.
        let f: extern "C" fn(u64, u64, u64, u64) -> u64 = unsafe { std::mem::transmute(page) };
        assert_eq!(f(1, 2, 3, 4), 1235);
        assert_eq!(f(4, 3, 2, 1), 4322);
        assert!(RAX_RETURNS.with(|s| s.borrow().is_empty()));
        let code = [0xE9, 0x3B, 0, 0, 0];
        assert!(is_branch_to(Branch::Jump, &code, 0x1000, 0x1040));
        assert!(!is_branch_to(Branch::Call, &code, 0x1000, 0x1040));
        assert!(!is_branch_to(Branch::Jump, &code, 0x1000, 0x1041));
    }
}
