//! The live title as the native binding pass's [`Mapper`]: the build's
//! mapper, keyboard device and functions at their checked addresses, and
//! the one-time memory check before the first write. Reads of the title's
//! heap go through the checked reader (an unreadable address is `None`).
//!
//! Ported in part from truekeys (crates/controls/src/lib.rs `push_key` and
//! the KEYBIND pass's calls; MIT, Copyright (c) 2026 the truekeys
//! contributors, github.com/FiveNine/truekeys @ af58f67). The licence is in
//! `super::super`. larp's own: the class and memory checks.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use larp_loader::callhook::FullRegs;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE,
    PAGE_WRITECOPY, VirtualQuery,
};

use super::super::state::{LiveTitle, Title};
use super::super::tick::Refusal;
use super::super::weapons::{LiveMem, Mem};
use super::{KeyEvent, Mapper};

/// A list was swapped since the title last heard of it, and where its
/// mappings-changed byte is (0: the hook is not in).
static CHANGED: AtomicBool = AtomicBool::new(false);
static CHANGED_AT: AtomicUsize = AtomicUsize::new(0);

/// Where the title's mappings-changed byte is, once, before the hook goes in.
pub fn set_changed_hook(at: usize) {
    CHANGED_AT.store(at, Ordering::Release);
}

/// Sets the title's mappings-changed byte if a pass asked for it: at the
/// control update's own call that sets it, after the update's clear of it.
///
/// # Safety
/// Called by that call's thunk, on the thread of the title's control update.
pub unsafe extern "C" fn changed_before(_regs: *mut FullRegs) {
    let at = CHANGED_AT.load(Ordering::Acquire);
    if at != 0 && CHANGED.swap(false, Ordering::AcqRel) {
        // SAFETY: the verified build's byte, written where the title writes it.
        unsafe { (at as *mut u8).write(1) };
    }
}

impl Mapper for LiveTitle {
    fn layout(&mut self) -> Result<(), Refusal> {
        let c = self.table;
        let vtable = |rva: u32| {
            // SAFETY: the first qword of an object in the verified build's data.
            unsafe { ((self.base + rva as usize) as *const usize).read_unaligned() }
        };
        if vtable(c.mapper) != self.base + c.mapper_class as usize {
            return Err(Refusal::MapperClass);
        }
        if vtable(c.keyboard_device) != self.base + c.keyboard_class as usize {
            return Err(Refusal::KeyboardClass);
        }
        Ok(())
    }

    fn rebinding(&mut self) -> bool {
        let at = self.base + self.table.mapper as usize + self.table.layout.mapper_rebinding;
        // SAFETY: a flag byte of the verified build's mapper.
        unsafe { (at as *const u8).read_volatile() != 0 }
    }

    fn action(&mut self, id: usize) -> Option<usize> {
        self.action_state(id)
            .map(|s| s - self.table.layout.action_state)
    }

    fn owns(&mut self, action: usize) -> bool {
        let (c, l) = (self.table, &self.table.layout);
        let pad = self.base + c.pad_one as usize;
        // SAFETY: the action array's head, in the verified build's player controls (image data).
        let (count, array) = unsafe {
            (
                ((pad + l.pad_action_count) as *const u32).read_unaligned() as usize,
                ((pad + l.pad_actions) as *const usize).read_unaligned(),
            )
        };
        let off = action.wrapping_sub(array);
        array != 0 && action >= array && off % l.action_stride == 0 && off / l.action_stride < count
    }

    fn mapping_class(&self, vtable: usize) -> bool {
        self.table
            .mapping_classes
            .iter()
            .any(|&c| vtable == self.base + c as usize)
    }

    fn read_u32(&mut self, at: usize) -> Option<u32> {
        let mut b = [0; 4];
        LiveMem.read(at, &mut b).then(|| u32::from_le_bytes(b))
    }

    fn read_ptr(&mut self, at: usize) -> Option<usize> {
        let mut b = [0; 8];
        LiveMem
            .read(at, &mut b)
            .then(|| u64::from_le_bytes(b) as usize)
    }

    unsafe fn write_ptr(&mut self, at: usize, value: usize) {
        // SAFETY: the caller's.
        unsafe { (at as *mut usize).write_unaligned(value) }
    }

    unsafe fn write_u32(&mut self, at: usize, value: u32) {
        // SAFETY: the caller's.
        unsafe { (at as *mut u32).write_unaligned(value) }
    }

    fn usable(&mut self, at: usize, len: usize, write: bool) -> bool {
        usable(at, len, write)
    }

    fn alloc(&mut self, size: usize) -> usize {
        let f: unsafe extern "system" fn(usize, usize) -> usize = self.call(self.table.alloc.at);
        // SAFETY: the verified build's allocator, (alignment, size).
        unsafe { f(8, size) }
    }

    fn keyboard_id(&mut self) -> u8 {
        let f: unsafe extern "system" fn(usize) -> u8 = self.call(self.table.get_device_id.at);
        // SAFETY: the verified build's device-id lookup on its keyboard device.
        unsafe { f(self.base + self.table.keyboard_device as usize) }
    }

    fn attach(&mut self, id: u8) {
        if id < 32 {
            let f: unsafe extern "system" fn(u8) = self.call(self.table.attach_device.at);
            // SAFETY: the verified build's attach, with a registered id (it takes 0-31).
            unsafe { f(id) }
        }
    }

    fn mark_dirty(&mut self) {
        let f: unsafe extern "system" fn(usize) = self.call(self.table.mark_routing_dirty.at);
        // SAFETY: the verified build's routing flag, on its mapper.
        unsafe { f(self.base + self.table.mapper as usize) }
    }

    fn sources_changed(&mut self) {
        CHANGED.store(true, Ordering::Release);
    }
}

impl LiveTitle {
    fn call<T>(&self, rva: u32) -> T {
        // SAFETY: a function of the verified build, called by its own signature.
        unsafe { std::mem::transmute_copy(&(self.base + rva as usize)) }
    }

    /// Puts a key event into the title's input queue (on its input thread).
    pub fn push_event(&mut self, ev: &KeyEvent) {
        let f: unsafe extern "system" fn(usize, *const KeyEvent) =
            self.call(self.table.push_event.at);
        // SAFETY: the verified build's queue push on its mapper, with an event on our stack.
        unsafe { f(self.base + self.table.mapper as usize, ev) }
    }
}

/// Whether `len` bytes at `at` are committed and readable (writable with `write`), in one region.
fn usable(at: usize, len: usize, write: bool) -> bool {
    // SAFETY: a plain query of our own address space.
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: as above.
    let n = unsafe { VirtualQuery(at as *const _, &mut info, size_of_val(&info)) };
    if n == 0 || info.State != MEM_COMMIT || info.Protect & (PAGE_GUARD | PAGE_NOACCESS) != 0 {
        return false;
    }
    let end = info.BaseAddress as usize + info.RegionSize;
    let writable =
        PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
    let wanted = if write {
        writable
    } else {
        writable | PAGE_READONLY | PAGE_EXECUTE_READ
    };
    at.checked_add(len).is_some_and(|e| e <= end) && info.Protect & wanted != 0
}

#[cfg(test)]
#[test]
fn our_own_memory_is_usable_and_null_is_not() {
    let mut x = [0u64; 4];
    let at = x.as_mut_ptr() as usize;
    assert!(usable(at, 32, true) && usable(at, 32, false));
    assert!(!usable(0, 8, false));
    let code = usable as fn(usize, usize, bool) -> bool as usize;
    assert!(usable(code, 1, false) && !usable(code, 1, true));
}
