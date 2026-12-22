// SPDX-License-Identifier: MIT
//! Memory for machine code. A block is either writable or executable, never
//! both. Only the thread that owns the engine fills and runs it.

use alloc::rc::Rc;
use core::cell::Cell;

const BLOCK: usize = 256 * 1024;
/// Keep pages that load ever new scripts from growing without limit.
const LIMIT: usize = 48 * 1024 * 1024;

#[cfg(feature = "host")]
mod system {
    extern "C" {
        fn mmap(addr: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut u8;
        fn mprotect(addr: *mut u8, len: usize, prot: i32) -> i32;
        fn munmap(addr: *mut u8, len: usize) -> i32;
    }
    pub fn map(size: usize) -> *mut u8 {
        // SAFETY: a new private anonymous mapping (Linux: 0x22).
        let at = unsafe { mmap(core::ptr::null_mut(), size, 3, 0x22, -1, 0) };
        if at as isize == -1 { core::ptr::null_mut() } else { at }
    }
    pub fn protect(at: *mut u8, size: usize, execute: bool) -> bool {
        // SAFETY: the range belongs to a block made by `map`.
        unsafe { mprotect(at, size, if execute { 5 } else { 3 }) == 0 }
    }
    pub fn unmap(at: *mut u8, size: usize) {
        // SAFETY: the last owner releases the block.
        unsafe { munmap(at, size) };
    }
}

#[cfg(not(feature = "host"))]
mod system {
    use anyos_std::process;
    pub fn map(size: usize) -> *mut u8 {
        process::mmap(size)
    }
    pub fn protect(at: *mut u8, size: usize, execute: bool) -> bool {
        process::protect_code(at, size, execute)
    }
    pub fn unmap(at: *mut u8, size: usize) {
        process::munmap(at, size);
    }
}

pub(super) struct Block {
    start: *mut u8,
    size: usize,
    used: Cell<usize>,
}

impl Drop for Block {
    fn drop(&mut self) {
        system::unmap(self.start, self.size);
    }
}

/// Code of one function. The block lives as long as any of its functions.
pub(super) struct Code {
    pub start: *const u8,
    _block: Rc<Block>,
}

/// The block that still has room, one per engine.
#[derive(Default)]
pub struct Arena {
    block: Option<Rc<Block>>,
    total: usize,
}

impl Arena {
    /// No machine code of this engine may be active during the call.
    pub(super) fn add(&mut self, code: &[u8]) -> Option<Code> {
        let need = code.len().checked_add(15)? & !15;
        let fits = |block: &Rc<Block>| block.size - block.used.get() >= need;
        if !self.block.as_ref().is_some_and(fits) {
            let size = need.max(BLOCK).checked_add(4095)? & !4095;
            if self.total + size > LIMIT {
                return None;
            }
            let start = system::map(size);
            if start.is_null() {
                self.total = LIMIT;
                return None;
            }
            self.total += size;
            self.block = Some(Rc::new(Block { start, size, used: Cell::new(0) }));
        }
        let block = self.block.clone()?;
        if !system::protect(block.start, block.size, false) {
            self.total = LIMIT;
            return None;
        }
        let at = block.used.get();
        // SAFETY: `need` bytes are free behind `at` and the block is writable.
        let start = unsafe {
            let target = block.start.add(at);
            core::ptr::copy_nonoverlapping(code.as_ptr(), target, code.len());
            target as *const u8
        };
        if !system::protect(block.start, block.size, true) {
            // Existing functions of this block could not run any more. This
            // system lacks the call, which the very first function finds out.
            assert!(at == 0, "machine code became unusable");
            self.block = None;
            self.total = LIMIT;
            return None;
        }
        block.used.set(at + need);
        Some(Code { start, _block: block })
    }
}
