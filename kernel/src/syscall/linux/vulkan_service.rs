//! The way in for the graphics service, see drivers/gpu/service.rs. It is a
//! Linux program, because the open Vulkan drivers are written for Linux, and
//! uses syscall(0x41595653, a, b, c, op, 0, 0). Only a system process may be
//! the service or join as a worker. A worker then gives up its rights. What
//! it still may do here depends on the instance that the kernel gave it.
use super::*;
use crate::{
    drivers::gpu::service_fences::Board,
    drivers::gpu::service::{self, Memory, CAPS_BYTES, COMMANDS, JOB_BYTES},
    fs::fd_table::FdKind,
    syscall::handlers::helpers,
    task::{abi::AbiPersonality, capabilities::CAP_SYSTEM, scheduler},
};

/// a: capabilities, b: their size
const REGISTER: u64 = 0;
/// a: where the job goes and behind it its commands, b: room for the longest
/// ones. Waits. EINTR for a signal.
const NEXT: u64 = 1;
/// a: job, b: success, c: descriptor of the memory or -1
const ANSWER: u64 = 2;
/// Become a worker of the registered service.
const JOIN: u64 = 3;
/// a: timeline, b: number up to which it is done
const REACHED: u64 = 4;

pub(super) fn dispatch([a, b, c, op, d, e]: [u64; 6]) -> u64 {
    let system = scheduler::current_thread_capabilities() & CAP_SYSTEM != 0
        && current_linux_id(true) == 0
        && !scheduler::current_linux_identity().sealed();
    let allowed = match op {
        REGISTER | JOIN => system,
        _ => service::is_worker(),
    };
    if scheduler::current_thread_abi() != AbiPersonality::LinuxX86_64 || !allowed {
        return linux_err(EPERM);
    }
    if [d, e] != [0; 2] {
        return linux_err(EINVAL);
    }
    match (op, b) {
        (REGISTER, n) if n == CAPS_BYTES as u64 && c == 0 => {
            let Some(data) = helpers::copy_user_bytes(a, CAPS_BYTES, CAPS_BYTES) else { return linux_err(EFAULT) };
            let mut caps = [0; CAPS_BYTES];
            caps.copy_from_slice(&data);
            if service::register(caps, None) { 0 } else { linux_err(EBUSY) }
        }
        (JOIN, 0) if [a, c] == [0; 2] => if service::join(None) { 0 } else { linux_err(EBUSY) },
        (NEXT, n) if n == (JOB_BYTES + COMMANDS) as u64 && c == 0 => {
            if !helpers::is_user_range_writable(a, JOB_BYTES as u64) {
                return linux_err(EFAULT);
            }
            match service::next() {
                Some(order) if helpers::copy_to_user_bytes(a, order.job.bytes(), JOB_BYTES)
                    && (order.data.is_empty()
                        || helpers::copy_to_user_bytes(a + JOB_BYTES as u64, &order.data, order.data.len())) => 0,
                Some(_) => linux_err(EFAULT),
                None => linux_err(EINTR),
            }
        }
        (ANSWER, 0 | 1) => {
            let memory = if c as i32 == -1 { None } else {
                match described(c as u32) {
                    Some(memory) => Some(memory),
                    None => return linux_err(EBADF),
                }
            };
            if service::answer(a as u32, b == 1, memory) { 0 } else { linux_err(ESRCH) }
        }
        (REACHED, number) if c == 0 => {
            service::reached(u32::try_from(a).unwrap_or(u32::MAX), number);
            0
        }
        _ => linux_err(EINVAL),
    }
}

fn described(fd: u32) -> Option<Memory> {
    if let Some(held) = module_dev::hold(fd) {
        return Some(Memory::Device(held));
    }
    match scheduler::current_fd_get(fd)?.kind {
        FdKind::File { global_id } => {
            let (file, mode) = crate::fs::vfs::shm::get(global_id)?;
            (mode.read && mode.write).then_some(Memory::File(file))
        }
        _ => None,
    }
}

/// Show pages of the service to the calling program, at an address the kernel
/// chooses. They stay valid when the service closes them or ends.
pub(in crate::syscall) fn show(memory: Memory, bytes: u64) -> Option<u64> {
    let base = match memory {
        Memory::File(file) => {
            let mut data = file.data.lock();
            if bytes > data.object.size.next_multiple_of(4096) || !data.may_write() || data.object.occupy(bytes).is_err() {
                return None;
            }
            memory::map_shm_object(&data.object, 0, bytes, LINUX_MAP_SHARED, LINUX_PROT_READ | LINUX_PROT_WRITE, 0, true, None)
        }
        Memory::Device(held) => module_dev::show(held, bytes),
    };
    (!linux_is_err(base)).then_some(base)
}

/// Show the page with an instance's progress, which the program only reads.
pub(in crate::syscall) fn show_board(board: &Board) -> Option<u64> {
    let bytes = crate::drivers::gpu::service_fences::BOARD_BYTES;
    let base = memory::map_shm_object(board.pages(), 0, bytes, LINUX_MAP_SHARED, LINUX_PROT_READ, 0, false, None);
    (!linux_is_err(base)).then_some(base)
}

/// Show memory that belongs to a card, pieces of (address, bytes), as one
/// range. `combine`: it lies on the card. The caller keeps the memory until
/// `hide_window` has found all of it, or the program has ended.
pub(in crate::syscall) fn show_window(pieces: &[(u64, u64)], write: bool, combine: bool) -> Option<u64> {
    use crate::memory::{address::{PhysAddr, VirtAddr}, virtual_mem, vma};
    let whole = |&(at, bytes): &(u64, u64)| (at | bytes) & 4095 == 0 && at.checked_add(bytes).is_some();
    let size = pieces.iter().try_fold(0u64, |sum, p| sum.checked_add(p.1)).filter(|&n| n != 0)?;
    if !pieces.iter().all(whole) {
        return None;
    }
    let pd = scheduler::current_thread_page_directory()?;
    let base = memory::region_for(scheduler::current_thread_abi(), pd, size)?;
    let caching = if combine { virtual_mem::PAGE_PWT } else { 0 };
    let mut at = base;
    for &(from, bytes) in pieces {
        for offset in (0..bytes).step_by(4096) {
            if !virtual_mem::map_device_page(VirtAddr::new(at), PhysAddr::new(from + offset), write, caching) {
                // Nobody knows the address yet.
                if virtual_mem::clear_device_pages(pd, base, base + size) {
                    crate::arch::x86::smp::flush_every_address_space();
                }
                vma::free_region64(pd, base, size);
                return None;
            }
            at += 4096;
        }
    }
    Some(base)
}

/// Take a part of a card's window out of the calling program. True if no
/// translation is left, so that the window may show something else there.
pub(in crate::syscall) fn hide_window(at: u64, phys: u64, bytes: u64) -> bool {
    let (gone, pieces) = crate::memory::virtual_mem::device_pages::take_window(at, phys, bytes);
    // A thread that still used the memory may have got empty pages there in
    // the meantime. They leave together with the reservation. Where the
    // program has put something else, that stays.
    for (start, length) in pieces {
        memory::linux_munmap(start, length);
    }
    gone
}

/// Take pages that `show` has mapped out of the calling program.
pub(in crate::syscall) fn hide(base: u64, bytes: u64) -> bool {
    memory::linux_munmap(base, bytes) == 0
}
