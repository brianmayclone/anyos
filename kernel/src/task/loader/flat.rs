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
pub(crate) fn is_program(data: &[u8]) -> bool {
    let head = &data[..data.len().min(HEAD)];
    matches!(head, [0x50, 0x48 | 0x80.., ..]) && head.contains(&0)
}

pub(super) fn pages(size: u64) -> u64 {
    size.div_ceil(PAGE_SIZE)
}

/// Copy a program into its own writable pages.
pub(super) fn copy(data: &[u8], pd: PhysAddr) -> Result<u32, &'static str> {
    let mapped = virtual_mem::map_pages_range_in_pd(
        pd, VirtAddr::new(PROGRAM_LOAD_ADDR), pages(data.len() as u64), PAGE_WRITABLE | PAGE_USER, true,
    )?;
    for (i, bytes) in data.chunks(CHUNK).enumerate() {
        // SAFETY: the pages were just mapped writable, and nothing runs there.
        unsafe { copy_elf_chunk(pd, PROGRAM_LOAD_ADDR + (i * CHUNK) as u64, bytes, PF_X) };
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
    file_cow::Program::load(&file)
}
