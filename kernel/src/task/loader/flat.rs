//! Programs without ELF headers. Everything in `/System/bin` is one, and some
//! are started again and again, so all processes use the same pages until they
//! write to them. The pages stay with the file for the next start.
use super::*;
use crate::memory::address::PhysAddr;

/// Large enough to be quick, small enough to keep interrupts waiting briefly.
const CHUNK: usize = 64 * 1024;

/// Bytes that are enough to recognize a program
const HEAD: usize = 512;
pub(crate) const REFUSED: &str = "This file is not a program";

/// Without this check, any text, picture or download would run as machine
/// code. Every flat program begins with the entry of `anyos_std`: `push rax`
/// and a longer instruction. Text has no zero bytes. `anyelf` refuses to
/// write a program that does not pass here.
#[cfg(target_arch = "x86_64")]
pub(crate) fn is_program(data: &[u8]) -> bool {
    let head = &data[..data.len().min(HEAD)];
    matches!(head, [0x50, 0x48 | 0x80.., ..]) && head.contains(&0)
}

/// The same for ARM64, where the entry of `anyos_std` is `mov x9, sp`,
/// `and sp, x9, #-16` and a branch.
#[cfg(target_arch = "aarch64")]
pub(crate) fn is_program(data: &[u8]) -> bool {
    matches!(data, [0xe9, 0x03, 0x00, 0x91, 0x3f, 0xed, 0x7c, 0x92, _, _, _, 0x14..=0x17, ..])
}

/// Pages of a program: code up to `constants`, from there on constants, from
/// `data` on what it may write. `anyelf` writes both numbers behind it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Parts {
    pub constants: u64,
    pub data: u64,
}

impl Parts {
    pub const SIZE: usize = 16;
    /// Programs of earlier tools do not say it: everything can be written and run.
    pub const NONE: Self = Self { constants: u64::MAX, data: 0 };

    /// `end`: the last bytes of the file
    pub fn read(end: &[u8], pages: u64) -> Self {
        let Some((numbers, b"anyPARTS")) = end.last_chunk::<{ Self::SIZE }>().and_then(|e| e.split_at_checked(8)) else {
            return Self::NONE;
        };
        let number = |at: usize| u32::from_le_bytes([numbers[at], numbers[at + 1], numbers[at + 2], numbers[at + 3]]) as u64;
        let parts = Self { constants: number(0), data: number(4) };
        if parts.constants > 0 && parts.constants <= parts.data && parts.data <= pages { parts } else { Self::NONE }
    }

    /// Whether a page can be (written, run)
    pub fn rights(self, page: u64) -> (bool, bool) {
        (page >= self.data, page < self.constants)
    }
}

pub(super) fn pages(size: u64) -> u64 {
    size.div_ceil(PAGE_SIZE)
}

/// Copy a program into its own writable pages.
pub(super) fn copy(data: &[u8], pd: PhysAddr) -> Result<u32, &'static str> {
    let count = pages(data.len() as u64);
    let mapped = virtual_mem::map_pages_range_in_pd(
        pd, VirtAddr::new(PROGRAM_LOAD_ADDR), count, PAGE_WRITABLE | PAGE_USER, true,
    )?;
    for (i, bytes) in data.chunks(CHUNK).enumerate() {
        // SAFETY: the pages were just mapped writable, and nothing runs there.
        unsafe { copy_elf_chunk(pd, PROGRAM_LOAD_ADDR + (i * CHUNK) as u64, bytes, PF_X) };
    }
    #[cfg(target_arch = "x86_64")]
    {
        let parts = Parts::read(data, count);
        if parts != Parts::NONE {
            for (from, to) in [(0, parts.constants), (parts.constants, parts.data), (parts.data, count)] {
                let (write, run) = parts.rights(from);
                let flags = PAGE_USER
                    | if write { PAGE_WRITABLE } else { 0 }
                    | if run { 0 } else { virtual_mem::page_nx_flag() };
                let at = VirtAddr::new(PROGRAM_LOAD_ADDR + from * PAGE_SIZE);
                if from < to && !virtual_mem::set_range_flags_in_pd(pd, at, to - from, flags) {
                    return Err("Failed to protect the pages of a program");
                }
            }
        }
    }
    Ok(mapped)
}

/// The kept pages of a program, None if it has to be read as a whole: ELF,
/// other file systems, or somebody may write to the file.
#[cfg(target_arch = "x86_64")]
pub(super) fn open(path: &str) -> Option<virtual_mem::file_cow::Program> {
    use crate::fs::{file::FileFlags, vfs};
    use virtual_mem::file_cow;
    if !file_cow::prepare() {
        return None;
    }
    let fd = vfs::open(path, FileFlags::READ_ONLY).ok()?;
    let file = vfs::mapped::of(fd);
    vfs::decref(fd);
    let file = file?;
    let mut head = [0u8; HEAD];
    let length = file.read(0, 0, &mut head)?;
    if !is_program(&head[..length]) {
        return None;
    }
    let mut end = [0u8; Parts::SIZE];
    let size = file.size();
    if file.read(size.checked_sub(Parts::SIZE as u64)?, size - 1, &mut end)? != Parts::SIZE {
        return None;
    }
    let mut program = file_cow::Program::load(&file)?;
    let parts = Parts::read(&end, program.pages());
    if parts != Parts::NONE {
        program.protect(|page| parts.rights(page));
    }
    Some(program)
}
