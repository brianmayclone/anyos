//! The way in for the graphics service, see drivers/gpu/service.rs. It is a
//! Linux program, because the open Vulkan drivers are written for Linux, and
//! uses syscall(0x41595653, a, b, c, op, 0, 0). Only a system process may be
//! the service or join as a worker. A worker then gives up its rights. What
//! it still may do here depends on the instance that the kernel gave it.
use super::*;
use crate::{
    drivers::gpu::service::{self, Memory, CAPS_BYTES, JOB_BYTES},
    fs::fd_table::FdKind,
    syscall::handlers::helpers,
    task::{abi::AbiPersonality, capabilities::CAP_SYSTEM, scheduler},
};

/// a: capabilities, b: their size
const REGISTER: u64 = 0;
/// a: where the job goes, b: its size. Waits. EINTR for a signal.
const NEXT: u64 = 1;
/// a: job, b: success, c: descriptor of the memory or -1
const ANSWER: u64 = 2;
/// Become a worker of the registered service.
const JOIN: u64 = 3;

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
            if service::register(caps) { 0 } else { linux_err(EBUSY) }
        }
        (JOIN, 0) if [a, c] == [0; 2] => if service::join() { 0 } else { linux_err(EBUSY) },
        (NEXT, n) if n == JOB_BYTES as u64 && c == 0 => {
            if !helpers::is_user_range_writable(a, n) {
                return linux_err(EFAULT);
            }
            match service::next() {
                Some(job) if helpers::copy_to_user_bytes(a, job.bytes(), JOB_BYTES) => 0,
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
