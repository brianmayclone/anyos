// SPDX-License-Identifier: MIT
//! Memory for machine code. A block is either writable or executable, never
//! both. Only the thread that owns the engine fills and runs it.

use alloc::rc::Rc;
use core::cell::Cell;

const BLOCK: usize = 256 * 1024;
const PAGE: usize = 4096;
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
        let at = process::mmap(size);
        // Writable until `publish`.
        if !at.is_null() && !protect(at, size, false) {
            unmap(at, size);
            return core::ptr::null_mut();
        }
        at
    }
    pub fn protect(at: *mut u8, size: usize, execute: bool) -> bool {
        process::protect_code(at, size, execute)
    }
    pub fn unmap(at: *mut u8, size: usize) {
        process::munmap(at, size);
    }
}

pub struct Block {
    start: *mut u8,
    size: usize,
    used: Cell<usize>,
    /// Everything before this can run, everything behind it can be written.
    /// Always the beginning of a page.
    executable: Cell<usize>,
    /// The system refused to make a part executable.
    refused: Cell<bool>,
}

impl Drop for Block {
    fn drop(&mut self) {
        system::unmap(self.start, self.size);
    }
}

impl Block {
    /// Make the code written so far executable.
    fn publish(&self) -> bool {
        let first = self.executable.get();
        let end = (self.used.get() + PAGE - 1) & !(PAGE - 1);
        if first == end {
            return true;
        }
        // SAFETY: both offsets lie within the block.
        if !system::protect(unsafe { self.start.add(first) }, end - first, true) {
            self.refused.set(true);
            return false;
        }
        self.used.set(end);
        self.executable.set(end);
        true
    }
}

/// Code of one function. The block lives as long as any of its functions.
pub struct Code {
    pub start: *const u8,
    offset: usize,
    block: Rc<Block>,
}

/// The block that still has room, one per engine.
#[derive(Default)]
pub struct Arena {
    block: Option<Rc<Block>>,
    total: usize,
    /// Runs of functions whose code waits in the block.
    missed: u32,
}

impl Arena {
    /// Store code. It can run once `request` says so.
    pub fn add(&mut self, code: &[u8]) -> Option<Code> {
        let need = code.len().checked_add(15)? & !15;
        let fits = |block: &Rc<Block>| block.size - block.used.get() >= need;
        if !self.block.as_ref().is_some_and(fits) {
            self.publish();
            let size = need.max(BLOCK).checked_add(PAGE - 1)? & !(PAGE - 1);
            if self.total + size > LIMIT {
                return None;
            }
            let start = system::map(size);
            if start.is_null() {
                self.total = LIMIT;
                return None;
            }
            self.total += size;
            self.block = Some(Rc::new(Block {
                start,
                size,
                used: Cell::new(0),
                executable: Cell::new(0),
                refused: Cell::new(false),
            }));
        }
        let block = self.block.clone()?;
        let offset = block.used.get();
        // SAFETY: `need` bytes are free behind `offset`. They are writable
        // because `publish` moves `used` to the page behind the last code.
        let start = unsafe {
            let target = block.start.add(offset);
            core::ptr::copy_nonoverlapping(code.as_ptr(), target, code.len());
            target as *const u8
        };
        block.used.set(offset + need);
        Some(Code { start, offset, block })
    }

    /// Whether the code can run. Each time it can not, it becomes more urgent.
    /// None means never.
    #[inline]
    pub fn request(&mut self, code: &Code, patience: u32) -> Option<bool> {
        if code.offset >= code.block.executable.get() && !code.block.refused.get() {
            self.missed += 1;
            if self.missed <= patience {
                return Some(false);
            }
            // Code of an earlier page waits in a block of that page.
            if self.block.as_ref().is_some_and(|block| Rc::ptr_eq(block, &code.block)) {
                self.publish();
            } else {
                code.block.publish();
            }
        }
        let ready = code.offset < code.block.executable.get();
        ready.then_some(true)
    }

    fn publish(&mut self) {
        self.missed = 0;
        if self.block.as_ref().is_some_and(|block| !block.publish()) {
            // This system lacks the call.
            self.block = None;
            self.total = LIMIT;
        }
    }
}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use super::*;

    #[test]
    fn code_waits_and_becomes_executable_together() {
        // mov eax, n; ret
        let code = |n: u8| [0xb8, n, 0, 0, 0, 0xc3];
        let run = |code: &Code| {
            // SAFETY: the bytes are a complete function.
            let f: extern "sysv64" fn() -> u32 = unsafe { core::mem::transmute(code.start) };
            f()
        };
        let mut arena = Arena::default();
        let first = arena.add(&code(1)).unwrap();
        let second = arena.add(&code(2)).unwrap();
        assert_eq!(arena.request(&first, 2), Some(false));
        assert_eq!(arena.request(&second, 2), Some(false));
        assert_eq!(arena.request(&first, 2), Some(true));
        assert_eq!(arena.request(&second, 2), Some(true));
        // Later code starts on a page of its own, the earlier keeps working.
        let third = arena.add(&code(3)).unwrap();
        assert_eq!(third.offset % PAGE, 0);
        assert_eq!((run(&first), run(&second)), (1, 2));
        assert_eq!(arena.request(&third, 0), Some(true));
        assert_eq!(run(&third), 3);
        // A full block is made executable before the next one starts.
        let fourth = arena.add(&code(4)).unwrap();
        let large = arena.add(&[0xcc; BLOCK]).unwrap();
        assert_eq!(arena.request(&fourth, 9), Some(true));
        assert_eq!(arena.request(&large, 9), Some(false));
        assert_eq!(run(&fourth), 4);
    }

    /// The rights of the page at `at`, as the system lists them.
    #[cfg(target_os = "linux")]
    fn rights(at: *const u8) -> std::string::String {
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        let line = maps.lines().find(|line| {
            let (start, end) = line.split(' ').next().unwrap().split_once('-').unwrap();
            let number = |text| usize::from_str_radix(text, 16).unwrap();
            (number(start)..number(end)).contains(&(at as usize))
        });
        line.unwrap().split(' ').nth(1).unwrap()[..3].into()
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn no_page_is_writable_and_executable() {
        let mut arena = Arena::default();
        let mut codes = std::vec::Vec::new();
        for round in 0..40 {
            // Several sizes, so that blocks end and new ones begin.
            codes.push(arena.add(&std::vec![0xc3; 1 + round * 1777]).unwrap());
            assert_eq!(rights(codes[round].start), "rw-");
            if round % 3 == 0 {
                assert_eq!(arena.request(&codes[round], 0), Some(true));
            }
            for code in &codes {
                let runs = code.offset < code.block.executable.get();
                for page in (0..code.block.size).step_by(PAGE) {
                    // SAFETY: the page lies within the block.
                    let rights = rights(unsafe { code.block.start.add(page) });
                    assert_eq!(rights, if page < code.block.executable.get() { "r-x" } else { "rw-" });
                }
                assert_eq!(rights(code.start), if runs { "r-x" } else { "rw-" });
            }
        }
    }
}
