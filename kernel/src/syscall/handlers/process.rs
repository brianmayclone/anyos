//! Process management syscall handlers.
//!
//! Covers process lifecycle (exit, kill, spawn, fork, exec),
//! scheduling (yield, sleep), memory (sbrk, mmap, munmap),
//! waiting (waitpid), and threading.

#[allow(unused_imports)]
use super::helpers::{
    copy_to_user_bytes, copy_user_bytes, is_user_range_accessible, is_valid_user_ptr,
    read_user_str, read_user_str_safe, resolve_path,
};
#[allow(unused_imports)]
use alloc::string::String;

#[inline(always)]
fn mmap_diag_mark(_mark: u8) {}

#[inline(always)]
fn mmap_diag_log(_label: &[u8], _tid: u32, _size: u32, _pd: u64, _addr: u32) {}

/// sys_exit - Terminate the current process
pub fn sys_exit(status: u32) -> u32 {
    // Single atomic lock acquisition — no TOCTOU gaps between reads
    let (tid, pd, _) = crate::task::scheduler::current_exit_info();
    crate::debug_println!("sys_exit({}) TID={}", status, tid);

    crate::syscall::linux::release_robust_list();
    let clear_child_tid = crate::task::scheduler::current_thread_linux_clear_child_tid();
    if clear_child_tid != 0 && super::helpers::is_user_range_writable(clear_child_tid, 4) {
        unsafe {
            (clear_child_tid as *mut u32).write_unaligned(0);
        }
        crate::syscall::linux::futex_wake_addr(clear_child_tid, 1);
    }

    // Close all open file descriptors and decref global resources.
    // Must happen before destroying the page directory.
    {
        use crate::fs::fd_table::FdKind;
        let closed = crate::task::scheduler::close_all_fds_for_thread(tid);
        for kind in closed.iter().map(|entry| &entry.kind) {
            match kind {
                FdKind::File { global_id } => {
                    crate::fs::vfs::decref(*global_id);
                }
                FdKind::PipeRead { pipe_id } => {
                    crate::ipc::anon_pipe::decref_read(*pipe_id);
                }
                FdKind::PipeWrite { pipe_id } => {
                    crate::ipc::anon_pipe::decref_write(*pipe_id);
                }
                FdKind::PipeReadWrite { pipe_id } => {
                    crate::ipc::anon_pipe::decref_duplex(*pipe_id);
                }
                FdKind::UnixPty { end } => { end.decref(); }
                FdKind::LinuxProc { file, pid, .. } => crate::syscall::linux::release_proc_fd(*file, *pid),
                FdKind::LinuxPath { id } => {
                    crate::syscall::linux::path_decref(*id);
                }
                FdKind::LinuxEvent { id } => {
                    crate::syscall::linux::event_decref(*id);
                }
                FdKind::LinuxSocket { socket_id } => {
                    crate::syscall::linux::socket_decref(*socket_id);
                }
                FdKind::Tty
                | FdKind::PtySlave { .. }
                | FdKind::LinuxFramebuffer { .. }
                | FdKind::None => {}
            }
        }
    }

    // Write back while the user's address space is still active.
    // The VMA registry drops backing metadata on final PD retirement.
    if let Some(pd_phys) = pd {
        crate::syscall::linux::shared_mmap_writeback_on_exit(pd_phys);
    }

    // Clean up TCP connections/listeners owned by this thread
    crate::net::tcp::cleanup_for_thread(tid);
    crate::net::udp::cleanup_for_thread(tid);

    // Switch to kernel CR3 before exit_current — the scheduler will destroy
    // the user page directory exclusively (in exit_current) after marking the
    // thread Terminated and setting page_directory = None.  Destroying here
    // would double-free the PML4 frame: exit_current still sees Some(pd) and
    // calls destroy_user_page_directory again, by which time the frame may
    // have been reallocated to a new process.
    if pd.is_some() {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            let kernel_cr3 = crate::memory::virtual_mem::kernel_cr3();
            core::arch::asm!("mov cr3, {}", in(reg) kernel_cr3);
        }
        #[cfg(target_arch = "aarch64")]
        unsafe {
            // ARM64: switch TTBR0_EL1 to kernel page table before destroying user PD
            let kernel_ttbr = crate::memory::virtual_mem::kernel_cr3();
            core::arch::asm!(
                "msr ttbr0_el1, {}",
                "isb",
                in(reg) kernel_ttbr,
                options(nostack),
            );
        }
    }

    crate::task::scheduler::exit_current(status);
    0 // unreachable
}

/// sys_kill - Send a signal to a thread.
/// If sig == 0: check existence only.
/// If sig == SIGKILL: force-kill (existing behavior).
/// Otherwise: set pending signal bit on the target thread.
/// Only root ends the programs of other users, see `scheduler::may_control`.
pub fn sys_kill(tid: u32, sig: u32) -> u32 {
    if crate::task::scheduler::may_control(tid) != Some(true) {
        return u32::MAX;
    }
    sys_kill_with_info(tid, sig, crate::ipc::signal::SignalInfo::empty())
}

pub(crate) fn sys_kill_with_info(tid: u32, sig: u32, info: crate::ipc::signal::SignalInfo) -> u32 {
    if tid == 0 {
        return u32::MAX;
    }

    // Backward compat: old callers pass sig=0 (only one arg set), treat as SIGKILL
    let effective_sig = if sig == 0 {
        crate::ipc::signal::SIGKILL
    } else {
        sig
    };

    if effective_sig == crate::ipc::signal::SIGKILL {
        if crate::task::scheduler::kill_linux_process(tid) {
            return 0;
        }
        // Force-kill — existing behavior
        crate::debug_println!("sys_kill({}, SIGKILL)", tid);
        return crate::task::scheduler::kill_thread_calmly(tid);
    }

    // Check if thread exists
    if !crate::task::scheduler::thread_exists(tid) {
        return u32::MAX;
    }

    // Send the signal (set pending bit)
    crate::debug_println!("sys_kill({}, {})", tid, effective_sig);
    if crate::task::scheduler::send_signal_to_thread_with_info(tid, effective_sig, info) {
        0
    } else {
        u32::MAX
    }
}

/// sys_getpid - Get current process ID
pub fn sys_getpid() -> u32 {
    crate::task::scheduler::current_tid()
}

/// sys_getppid - Get parent process ID
pub fn sys_getppid() -> u32 {
    crate::task::scheduler::current_parent_tid()
}

/// sys_detach - Detach a child process so it is not cascade-killed on parent exit.
/// arg1 = child TID. Only the direct parent may detach a child.
/// Sets the child's parent_tid to 0 so it becomes a root process.
/// Returns 0 on success, u32::MAX if child not found or not owned.
/// With 0 the caller gets what its Linux programs leave behind from now on, and
/// the services among those it already has go on without it. The result is the
/// number of the others.
pub fn sys_detach(child_tid: u32) -> u32 {
    let my_tid = crate::task::scheduler::current_tid();
    if child_tid == 0 {
        return crate::task::scheduler::release_services(my_tid);
    }
    crate::task::scheduler::detach_child(my_tid, child_tid)
}

/// sys_yield - Yield the CPU to another thread
pub fn sys_yield() -> u32 {
    crate::task::scheduler::schedule();
    0
}

/// sys_sleep - Sleep for N milliseconds (blocking sleep with timer wake).
/// The thread is blocked and does not consume CPU until the timer wakes it.
pub fn sys_sleep(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    let pit_hz = crate::arch::hal::timer_frequency_hz() as u32;
    let ticks = (ms as u64 * pit_hz as u64 / 1000) as u32;
    let ticks = if ticks == 0 { 1 } else { ticks };
    let now = crate::arch::hal::timer_current_ticks();
    let wake_at = now.wrapping_add(ticks);
    crate::task::scheduler::sleep_until(wake_at);
    0
}

/// sys_sleep_us - Sleep for N microseconds.
///
/// For durations >= 1 ms, uses scheduler-based sleep (non-busy).
/// For sub-ms durations, uses TSC-based busy-wait for precision.
pub fn sys_sleep_us(us: u32) -> u32 {
    if us == 0 {
        return 0;
    }
    // For >= 1ms, use scheduler sleep (non-busy, efficient).
    if us >= 1000 {
        let ms = us / 1000;
        let pit_hz = crate::arch::hal::timer_frequency_hz() as u32;
        let ticks = (ms as u64 * pit_hz as u64 / 1000) as u32;
        let ticks = if ticks == 0 { 1 } else { ticks };
        let now = crate::arch::hal::timer_current_ticks();
        let wake_at = now.wrapping_add(ticks);
        crate::task::scheduler::sleep_until(wake_at);
        // Handle remaining sub-ms fraction.
        let remainder_us = us % 1000;
        if remainder_us > 0 {
            busy_wait_us(remainder_us);
        }
    } else {
        // Sub-ms: TSC busy-wait.
        busy_wait_us(us);
    }
    0
}

/// TSC-based busy-wait for microsecond precision.
fn busy_wait_us(us: u32) {
    #[cfg(target_arch = "x86_64")]
    {
        let tsc_hz = crate::arch::x86::pit::tsc_hz();
        if tsc_hz == 0 {
            // No TSC calibration — fall back to yield.
            crate::task::scheduler::schedule();
            return;
        }
        let wait_cycles = us as u64 * tsc_hz / 1_000_000;
        let start = crate::arch::x86::pit::rdtsc();
        while crate::arch::x86::pit::rdtsc().wrapping_sub(start) < wait_cycles {
            core::hint::spin_loop();
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        // AArch64: just yield — no TSC.
        let _ = us;
        crate::task::scheduler::schedule();
    }
}

/// Release pages removed by sbrk shrink and munmap. A concurrent fork or
/// write fault can change both the frame and the CoW bit, so account the
/// exact PTE removed under the page-table lock. Siblings can still read via
/// a cached TLB entry until the shootdown has completed.
fn release_process_pages(start: u64, end: u64) {
    let freed = discard_process_pages(start, end);
    if freed != 0 {
        crate::task::scheduler::adjust_current_user_pages(-freed);
    }
}

/// Also used by failed mmap operations, before accounting was published.
pub(crate) fn discard_process_pages(start: u64, end: u64) -> i32 {
    use crate::memory::{address::VirtAddr, virtual_mem as vm};
    use crate::task::scheduler;

    let mut freed = 0i32;
    #[cfg(target_arch = "x86_64")]
    let mut device = 0i32; // never counted as memory of the process
    #[cfg(target_arch = "x86_64")]
    let (shared, mut pending, mut count) =
        (scheduler::has_live_pd_siblings(), [0u64; 128], 0usize);
    let mut addr = start;
    while addr < end {
        let virt = VirtAddr::new(addr);
        #[cfg(target_arch = "x86_64")]
        {
            if let Some(block) = vm::blocks::take(virt, end) {
                vm::flush_user_translations();
                vm::blocks::release(block);
                freed += vm::blocks::PAGES as i32;
                addr += vm::blocks::SIZE;
                continue;
            }
            let (pte, next) = vm::take_page_and_next(virt);
            addr = next;
            if pte & 1 == 0 {
                continue;
            }
            device += vm::is_private_device(pte) as i32;
            pending[count] = pte;
            count += 1;
            if count == pending.len() {
                if shared {
                    vm::flush_user_translations();
                }
                vm::release_user_frames(&pending);
                count = 0;
            }
        }
        #[cfg(target_arch = "aarch64")]
        {
            addr += crate::memory::FRAME_SIZE as u64;
            let Some(phys) = vm::virt_to_phys(virt) else { continue };
            vm::unmap_page(virt);
            crate::memory::physical::free_frame(crate::memory::address::PhysAddr::new(phys));
        }
        freed += 1;
    }
    if freed == 0 {
        return 0;
    }
    #[cfg(target_arch = "x86_64")]
    {
        vm::reclaim_empty_user_tables(VirtAddr::new(start), end - start, shared);
        vm::release_user_frames(&pending[..count]);
        freed -= device;
    }
    #[cfg(target_arch = "aarch64")]
    vm::reclaim_empty_user_tables(VirtAddr::new(start), end - start);
    freed
}

mod break_guard;

/// sys_sbrk_u64 - Grow/shrink the process heap (full 64-bit ABI).
///
/// This is the SYS_SBRK entry point used by syscall_dispatch_64. brk
/// addresses can live anywhere in the canonical-low half (including
/// above 4 GiB, once programs are relinked into the upper half).
pub fn sys_sbrk_u64(increment: i64) -> u64 {
    break_guard::update(break_guard::Request::Increment(increment), change_program_break)
}

pub(crate) fn sys_linux_brk_u64(target: u64) -> u64 {
    break_guard::update(break_guard::Request::Absolute(target), change_program_break)
}

// Called only while the matching page directory's break guard is held.
fn change_program_break(old_brk: u64, increment: i64) -> u64 {
    use crate::memory::address::{PhysAddr, VirtAddr};
    use crate::memory::physical;
    use crate::memory::user_vmap::{DLIB_REGION_START, HEAP_LIMIT};
    use crate::memory::virtual_mem;

    if old_brk == 0 {
        if crate::task::scheduler::current_thread_abi()
            == crate::task::abi::AbiPersonality::LinuxX86_64
        {
            crate::serial_verbose_println!("lxe linux sbrk: reject old_brk=0 inc={}", increment);
        }
        return u64::MAX;
    }
    if increment == 0 {
        return old_brk;
    }

    const PAGE_SIZE: u64 = 4096;

    if increment > 0 {
        let new_brk = match old_brk.checked_add(increment as u64) {
            Some(v) => v,
            None => {
                if crate::task::scheduler::current_thread_abi()
                    == crate::task::abi::AbiPersonality::LinuxX86_64
                {
                    crate::serial_verbose_println!(
                        "lxe linux sbrk: reject overflow old={:#x} inc={}",
                        old_brk,
                        increment
                    );
                }
                return u64::MAX;
            }
        };

        if old_brk < HEAP_LIMIT {
            // Prevent low legacy heaps from growing into the DLIB region.
            // DLLs are demand-paged there; heap writes would corrupt their
            // export tables.
            if old_brk < DLIB_REGION_START && new_brk >= DLIB_REGION_START {
                if crate::task::scheduler::current_thread_abi()
                    == crate::task::abi::AbiPersonality::LinuxX86_64
                {
                    crate::serial_verbose_println!(
                        "lxe linux sbrk: reject dlib-cross old={:#x} new={:#x} inc={}",
                        old_brk,
                        new_brk,
                        increment
                    );
                }
                return u64::MAX;
            }

            // Prevent low legacy heaps from growing into the mmap region
            // (guard gap). Linux PIE/ET_DYN binaries have a high brk and are
            // handled by the high-heap guard below.
            if new_brk >= HEAP_LIMIT {
                if crate::task::scheduler::current_thread_abi()
                    == crate::task::abi::AbiPersonality::LinuxX86_64
                {
                    crate::serial_verbose_println!(
                        "lxe linux sbrk: reject low-limit old={:#x} new={:#x} inc={} limit={:#x}",
                        old_brk,
                        new_brk,
                        increment,
                        HEAP_LIMIT
                    );
                }
                return u64::MAX;
            }
        } else {
            // Linux ET_DYN/PIE binaries are loaded high in the canonical-low
            // half. Their brk must be allowed to grow there, but stop before
            // the fixed dynamic-loader area at 0x7000_0000_0000.
            const HIGH_HEAP_LIMIT: u64 = 0x0000_7000_0000_0000;
            if new_brk >= HIGH_HEAP_LIMIT {
                if crate::task::scheduler::current_thread_abi()
                    == crate::task::abi::AbiPersonality::LinuxX86_64
                {
                    crate::serial_verbose_println!(
                        "lxe linux sbrk: reject high-limit old={:#x} new={:#x} inc={} limit={:#x}",
                        old_brk,
                        new_brk,
                        increment,
                        HIGH_HEAP_LIMIT
                    );
                }
                return u64::MAX;
            }
        }

        let old_page_end = (old_brk + PAGE_SIZE - 1) & !(PAGE_SIZE - 1);
        let new_page_end = (new_brk + PAGE_SIZE - 1) & !(PAGE_SIZE - 1);

        // Shared memory lies in the way of low heaps. Its pages count as mapped
        // below, so the heap would silently share them with their owner.
        if new_page_end > old_page_end
            && crate::task::scheduler::current_thread_page_directory().is_some_and(|pd| {
                crate::ipc::shared_memory::is_mapped_within(pd, old_page_end, new_page_end)
            })
        {
            return u64::MAX;
        }

        let mut addr = old_page_end;
        let mut pages_mapped = 0u32;
        while addr < new_page_end {
            // Skip pages already mapped (another thread sharing this PD
            // may have mapped them).
            if !virtual_mem::is_page_mapped(VirtAddr::new(addr)) {
                if let Some(phys) = physical::alloc_frame_with(physical::FrameAllocPolicy::Any) {
                    if !virtual_mem::zero_frame(phys) {
                        physical::free_frame(phys);
                        if crate::task::scheduler::current_thread_abi()
                            == crate::task::abi::AbiPersonality::LinuxX86_64
                        {
                            crate::serial_verbose_println!(
                                "lxe linux sbrk: reject zero-frame old={:#x} new={:#x} addr={:#x}",
                                old_brk,
                                new_brk,
                                addr
                            );
                        }
                        return u64::MAX;
                    }
                    if !virtual_mem::map_page(VirtAddr::new(addr), phys, 0x02 | 0x04) {
                        physical::free_frame(phys);
                        if crate::task::scheduler::current_thread_abi()
                            == crate::task::abi::AbiPersonality::LinuxX86_64
                        {
                            crate::serial_verbose_println!(
                                "lxe linux sbrk: reject map-page old={:#x} new={:#x} addr={:#x}",
                                old_brk,
                                new_brk,
                                addr
                            );
                        }
                        return u64::MAX;
                    }
                    pages_mapped += 1;
                } else {
                    if crate::task::scheduler::current_thread_abi()
                        == crate::task::abi::AbiPersonality::LinuxX86_64
                    {
                        crate::serial_verbose_println!(
                            "lxe linux sbrk: reject phys-oom old={:#x} new={:#x} addr={:#x}",
                            old_brk,
                            new_brk,
                            addr
                        );
                    }
                    return u64::MAX;
                }
            }
            addr += PAGE_SIZE;
        }

        if pages_mapped > 0 {
            crate::task::scheduler::adjust_current_user_pages(pages_mapped as i32);
        }

        // set_current_thread_brk also syncs brk across all sibling
        // threads sharing the same page directory.
        crate::task::scheduler::set_current_thread_brk(new_brk);
        old_brk
    } else {
        let decrement = match increment.checked_neg() {
            Some(v) => v as u64,
            None => return u64::MAX,
        };
        let new_brk = match old_brk.checked_sub(decrement) {
            Some(v) => v,
            None => return u64::MAX,
        };
        let brk_start = crate::task::scheduler::current_thread_brk_start();
        if brk_start != 0 && new_brk < brk_start {
            if crate::task::scheduler::current_thread_abi()
                == crate::task::abi::AbiPersonality::LinuxX86_64
            {
                crate::serial_verbose_println!(
                    "lxe linux sbrk: reject below-start old={:#x} new={:#x} inc={} start={:#x}",
                    old_brk,
                    new_brk,
                    increment,
                    brk_start
                );
            }
            return u64::MAX;
        }

        let old_page_end = match old_brk.checked_add(PAGE_SIZE - 1) {
            Some(v) => v & !(PAGE_SIZE - 1),
            None => return u64::MAX,
        };
        let new_page_end = match new_brk.checked_add(PAGE_SIZE - 1) {
            Some(v) => v & !(PAGE_SIZE - 1),
            None => return u64::MAX,
        };

        release_process_pages(new_page_end, old_page_end);
        crate::task::scheduler::set_current_thread_brk(new_brk);
        old_brk
    }
}

/// sys_sbrk - Legacy u32 ABI (kept for in-kernel call sites that go
/// through dispatch_inner directly). Truncates to 32 bits — only valid
/// while user-space brk lives below 4 GiB.
pub fn sys_sbrk(increment: i32) -> u32 {
    let r = sys_sbrk_u64(increment as i64);
    if r == u64::MAX {
        u32::MAX
    } else {
        r as u32
    }
}

/// sys_mmap - Map anonymous pages into user address space.
/// arg1=size (bytes, rounded up to page boundary). Returns virtual address or u32::MAX on error.
///
/// Allocates physical frames, maps them with PAGE_USER|PAGE_WRITABLE, zeroes them.
/// Virtual addresses are found via the per-process VMA gap-finder, which reuses
/// freed regions (unlike the old bump-pointer allocator).
///
/// NOTE: kept for the legacy in-kernel u32-only call sites. The 64-bit
/// SYSCALL ABI for SYS_MMAP routes through `sys_mmap_u64` instead.
pub fn sys_mmap(size: u32) -> u32 {
    let addr = sys_mmap_impl(size as u64, false, 0);
    if addr > u32::MAX as u64 {
        u32::MAX
    } else {
        addr as u32
    }
}

/// sys_mmap_u64 - Map anonymous pages, returning a full 64-bit user address.
///
/// This is the SYS_MMAP entry point used by syscall_dispatch_64. It routes
/// through the high-VA allocator (MMAP64 region, above 4 GiB) so the result
/// always fits in u64 but never collides with the legacy 32-bit
/// PROGRAM_LOAD_ADDR / DLIB region. Callers must propagate the address as
/// u64 throughout (libsyscall::mmap and stdlib::process::mmap).
pub fn sys_mmap_u64(size: u64) -> u64 {
    sys_mmap_impl(size, true, 0)
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn map_thread_storage(size: u64, high: bool) -> u64 {
    sys_mmap_impl(size, high, crate::memory::virtual_mem::page_nx_flag())
}

/// The same for a stack. Its pages appear on first use.
#[cfg(target_arch = "x86_64")]
pub(crate) fn map_thread_stack(size: u64, high: bool) -> u64 {
    use crate::memory::vma;
    let Some(size) = size.checked_add(4095).map(|end| end & !4095).filter(|&size| size != 0) else {
        return u64::MAX;
    };
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else { return u64::MAX };
    let base = if high {
        vma::alloc_region64(pd, size)
    } else {
        u32::try_from(size).ok().and_then(|size| vma::alloc_region(pd, size)).map(u64::from)
    };
    let Some(base) = base else { return u64::MAX };
    // Readable and writable, never executable
    vma::edit_maps(pd, |maps| maps.insert(base, size, 3, false, 0, None));
    base
}

/// sys_munmap_u64 - Unmap pages mapped via sys_mmap_u64 (high-VA region).
pub fn sys_munmap_u64(addr: u64, size: u64) -> u64 {
    sys_munmap_impl(addr, size, true)
}

/// sys_mmap64 - Map anonymous pages above 4 GiB for native 64-bit callers.
///
/// This is intentionally separate from `sys_mmap`: many existing syscalls still
/// take user pointers as `u32`, so the general allocator must keep returning
/// low addresses. Large native-only buffers, such as AVM guest RAM, can use this
/// high-VA path and pass the resulting pointer to 64-bit-aware syscalls.
pub fn sys_mmap64(size: u64) -> u64 {
    sys_mmap_impl(size, true, 0)
}

/// Reserve native 64-bit mmap address space without immediately backing it
/// with physical frames. Pages are allocated by the user page-fault handler on
/// first touch. This matches Linux anonymous mmap behaviour closely enough for
/// large LXE arenas such as APT's DynamicMMap cache.
pub fn sys_mmap_reserve_u64(size: u64) -> u64 {
    mmap_diag_mark(b'R');

    if size == 0 {
        return u64::MAX;
    }

    const PAGE_SIZE: u64 = 4096;
    const MMAP64_BASE: u64 = 0x0000_0001_0000_0000;
    const MMAP64_LIMIT: u64 = 0x0000_4000_0000_0000;

    let aligned_size = match size.checked_add(PAGE_SIZE - 1) {
        Some(v) => v & !(PAGE_SIZE - 1),
        None => return u64::MAX,
    };

    let pd = match crate::task::scheduler::current_thread_page_directory() {
        Some(pd) => pd,
        None => return u64::MAX,
    };

    let base = match crate::memory::vma::alloc_region64(pd, aligned_size) {
        Some(addr) => addr,
        None => return u64::MAX,
    };

    let valid_range = base >= MMAP64_BASE
        && base
            .checked_add(aligned_size)
            .map_or(false, |end| end <= MMAP64_LIMIT);
    if !valid_range {
        crate::serial_println!(
            "sys_mmap_reserve_u64: BUG: VMA returned invalid range base={:#x} size={:#x} pd={:#x}",
            base,
            aligned_size,
            pd.as_u64()
        );
        crate::memory::vma::free_region64(pd, base, aligned_size);
        return u64::MAX;
    }

    base
}

/// Shared pages must carry their inheritance flag from the moment their
/// PTE is published, even when a sibling thread forks during mmap.
pub(crate) fn mmap_shared(size: u64) -> u64 {
    #[cfg(target_arch = "x86_64")]
    let extra_flags = crate::memory::virtual_mem::PTE_SHARED;
    #[cfg(not(target_arch = "x86_64"))]
    let extra_flags = 0;
    sys_mmap_impl(size, true, extra_flags)
}

/// Low-address mapping for i386 clients, with the same shared-page rules.
pub(crate) fn mmap_compat(size: u64, shared: bool) -> u64 {
    #[cfg(target_arch = "x86_64")]
    let extra_flags = if shared { crate::memory::virtual_mem::PTE_SHARED } else { 0 };
    #[cfg(not(target_arch = "x86_64"))]
    let extra_flags = 0;
    sys_mmap_impl(size, false, extra_flags)
}

fn sys_mmap_impl(size: u64, high: bool, extra_flags: u64) -> u64 {
    use crate::memory::address::VirtAddr;
    use crate::memory::physical;
    use crate::memory::virtual_mem;

    mmap_diag_mark(b'A');

    if size == 0 {
        mmap_diag_mark(b'Z');
        return u64::MAX;
    }

    const PAGE_SIZE: u64 = 4096;

    let aligned_size = match size.checked_add(PAGE_SIZE - 1) {
        Some(v) => v & !(PAGE_SIZE - 1),
        None => return u64::MAX,
    };
    let num_pages = aligned_size / PAGE_SIZE;
    let tid = crate::task::scheduler::debug_current_tid();
    mmap_diag_mark(b'B');

    // Find a free gap in the mmap virtual address space via the VMA registry.
    let pd = match crate::task::scheduler::current_thread_page_directory() {
        Some(pd) => pd,
        None => {
            crate::serial_verbose_println!("sys_mmap: no page directory for current thread");
            mmap_diag_log(b"!mm-no-pd", tid, aligned_size as u32, 0, u32::MAX);
            return u64::MAX;
        }
    };
    mmap_diag_mark(b'C');
    let base = match if high {
        crate::memory::vma::alloc_region64(pd, aligned_size)
    } else {
        crate::memory::vma::alloc_region(pd, aligned_size as u32).map(|addr| addr as u64)
    } {
        Some(addr) => addr,
        None => {
            crate::serial_verbose_println!("sys_mmap: out of mmap virtual address space");
            mmap_diag_log(
                b"!mm-vma-full",
                tid,
                aligned_size as u32,
                pd.as_u64(),
                u32::MAX,
            );
            return u64::MAX;
        }
    };
    mmap_diag_mark(b'D');
    let valid_range = if high {
        base >= 0x0000_0001_0000_0000
            && base
                .checked_add(aligned_size)
                .map_or(false, |end| end <= 0x0000_4000_0000_0000)
    } else {
        let (low, limit) = crate::memory::vma::low_window(pd);
        base >= low && base.checked_add(aligned_size).is_some_and(|end| end <= limit)
    };
    if !valid_range {
        crate::serial_println!(
            "sys_mmap: BUG: VMA returned invalid range base={:#x} size={:#x} pd={:#x}",
            base,
            aligned_size,
            pd.as_u64()
        );
        crate::memory::vma::free_region64(pd, base, aligned_size);
        mmap_diag_log(
            b"!mm-vma-bad",
            tid,
            aligned_size as u32,
            pd.as_u64(),
            base as u32,
        );
        return u64::MAX;
    }

    // Allocate and map physical pages.
    let mut frames = physical::UserFrames::new(num_pages);
    let mut addr = base;
    while addr < base + aligned_size {
        #[cfg(target_arch = "x86_64")]
        if extra_flags & !virtual_mem::PAGE_NX == 0
            && virtual_mem::blocks::populate(VirtAddr::new(addr), base + aligned_size, extra_flags)
        {
            addr += virtual_mem::blocks::SIZE;
            continue;
        }
        let mapped = frames.take().is_some_and(|phys| {
            if virtual_mem::zero_frame(phys)
                && virtual_mem::map_page(VirtAddr::new(addr), phys, 0x06 | extra_flags)
            {
                return true;
            }
            physical::free_frame(phys);
            false
        });
        if !mapped {
            // A sibling may have forked while the range was being built.
            // Roll back using exact PTE ownership, including shared refs.
            discard_process_pages(base, addr);
            crate::memory::vma::free_region64(pd, base, aligned_size);
            crate::serial_verbose_println!("sys_mmap: allocation failed at {:#x}", addr);
            mmap_diag_log(b"!mm-map-fail", tid, aligned_size as u32, pd.as_u64(), addr as u32);
            return u64::MAX;
        }
        addr += PAGE_SIZE;
    }

    mmap_diag_mark(b'E');
    crate::task::scheduler::adjust_current_user_pages(num_pages as i32);
    // Keep mmap_next in sync (threads sharing this PD read it).
    if !high {
        crate::task::scheduler::set_current_thread_mmap_next(base + aligned_size);
    }
    mmap_diag_mark(b'F');
    mmap_diag_log(
        b"+mm-ok",
        tid,
        aligned_size as u32,
        pd.as_u64(),
        base as u32,
    );

    // No TLB shootdown needed for mmap: x86-64 does not cache non-present
    // TLB entries (Intel SDM Vol. 3A §4.10.2.1).  When a sibling thread on
    // another CPU accesses a newly mapped address, the hardware page walker
    // will find the freshly installed PTE.  Only munmap (present→not-present
    // transitions) requires a remote TLB flush.

    base
}

/// sys_munmap - Unmap pages from user address space, freeing physical frames.
/// arg1=addr (must be page-aligned), arg2=size (bytes, rounded up to pages).
/// Returns 0 on success, u32::MAX on error.
pub fn sys_munmap(addr: u32, size: u32) -> u32 {
    if sys_munmap_impl(addr as u64, size as u64, false) == 0 {
        0
    } else {
        u32::MAX
    }
}

/// sys_munmap64 - Unmap pages from the native 64-bit high mmap region.
pub fn sys_munmap64(addr: u64, size: u64) -> u64 {
    sys_munmap_impl(addr, size, true)
}

/// sys_protect_code - Make pages from the high mmap region executable and
/// read-only, or writable and not executable. Programs that generate machine
/// code never need both at once.
#[cfg(target_arch = "x86_64")]
pub fn sys_protect_code(addr: u64, size: u64, execute: bool) -> u64 {
    use crate::memory::user_vmap::MMAP64_BASE;
    const LIMIT: u64 = 0x0000_4000_0000_0000;
    let end = size.checked_add(4095).and_then(|size| addr.checked_add(size & !4095));
    let Some(end) = end.filter(|&end| addr >= MMAP64_BASE && end > addr && end <= LIMIT) else {
        return u64::MAX;
    };
    if crate::memory::virtual_mem::protect_user_pages(addr, end, if execute { 5 } else { 3 }) {
        0
    } else {
        u64::MAX
    }
}

fn sys_munmap_impl(addr: u64, size: u64, high: bool) -> u64 {
    use crate::memory::user_vmap::{MMAP64_BASE, MMAP_BASE, MMAP_LIMIT};
    let pd = crate::task::scheduler::current_thread_page_directory();
    const MMAP64_LIMIT: u64 = 0x0000_4000_0000_0000;
    const PAGE_SIZE: u64 = 4096;

    if size == 0 || addr & (PAGE_SIZE - 1) != 0 {
        return u64::MAX;
    }

    // Validate the range is within the mmap region
    let (range_base, range_limit) = if high {
        (MMAP64_BASE, MMAP64_LIMIT)
    } else {
        pd.map_or((MMAP_BASE, MMAP_LIMIT), crate::memory::vma::low_window)
    };
    if addr < range_base || addr >= range_limit {
        return u64::MAX;
    }
    let aligned_size = match size.checked_add(PAGE_SIZE - 1) {
        Some(v) => v & !(PAGE_SIZE - 1),
        None => return u64::MAX,
    };
    if addr
        .checked_add(aligned_size)
        .map_or(true, |end| end > range_limit)
    {
        return u64::MAX;
    }

    #[cfg(target_arch = "x86_64")]
    if pd.is_some_and(|pd| !crate::memory::vma::begin_unmap(pd, addr, addr + aligned_size)) {
        return u64::MAX;
    }
    #[cfg(target_arch = "x86_64")]
    let _areas = pd.map(|pd| crate::memory::vma::devices::detach(pd, addr, addr + aligned_size));
    release_process_pages(addr, addr + aligned_size);

    // Update VMA bookkeeping so the freed virtual addresses can be reused.
    if let Some(pd) = pd {
        #[cfg(target_arch = "x86_64")]
        crate::memory::vma::finish_unmap(pd, addr, addr + aligned_size);
        #[cfg(not(target_arch = "x86_64"))]
        crate::memory::vma::free_region64(pd, addr, aligned_size);
    }

    0
}

/// sys_waitpid - Wait for a process to exit. Returns exit code.
/// arg1 = tid (u32::MAX = -1 = wait for any child)
/// arg2 = child_tid_ptr (optional: if non-zero and tid==-1, write actual child TID here)
/// arg3 = options (bit 0 = WNOHANG)
pub fn sys_waitpid(tid: u32, child_tid_ptr: u64, options: u32) -> u32 {
    let wnohang = (options & 1) != 0;
    if tid == u32::MAX {
        // waitpid(-1): wait for any child
        let (child_tid, code) = if wnohang {
            crate::task::scheduler::try_waitpid_any()
        } else {
            crate::task::scheduler::waitpid_any()
        };
        // Write actual child TID to user pointer (if provided).
        // copy_to_user_bytes performs its own mapping-validated range check;
        // a bad/unmapped pointer is silently skipped (same as before) while
        // waitpid still returns the exit code.
        if child_tid_ptr != 0 && child_tid != u32::MAX && child_tid != u32::MAX - 1 {
            let _ = copy_to_user_bytes(child_tid_ptr, &child_tid.to_le_bytes(), 4);
        }
        code
    } else if wnohang {
        crate::task::scheduler::try_waitpid(tid)
    } else {
        crate::task::scheduler::waitpid(tid)
    }
}

/// sys_try_waitpid - Non-blocking check if process exited.
/// Returns exit code if terminated, or u32::MAX-1 if still running.
pub fn sys_try_waitpid(tid: u32) -> u32 {
    crate::task::scheduler::try_waitpid(tid)
}

/// Sentinel return value from sys_spawn: the .app needs a permission dialog first.
const PERM_NEEDED: u32 = u32::MAX - 2;

/// Instead of a pipe: pass on the input and output of the caller.
const INHERIT_STDIO: u32 = u32::MAX;

fn create_spawn_stdio(
    stdout_pipe: u32,
    stdin_pipe: u32,
    inherit_parent_pty: bool,
) -> (crate::task::loader::SpawnStdio, bool) {
    let inherited_pty = if inherit_parent_pty {
        crate::task::scheduler::current_thread_pty_id()
    } else {
        0
    };

    let (pty_id, created_pty) = if inherited_pty != 0 {
        (inherited_pty, false)
    } else if stdout_pipe != 0 && stdin_pipe != 0 {
        let pty_id = crate::ipc::pty::create(stdin_pipe, stdout_pipe);
        (pty_id, pty_id != 0)
    } else {
        (0, false)
    };

    (
        crate::task::loader::SpawnStdio {
            stdout_pipe,
            stdin_pipe,
            pty_id,
            ..crate::task::loader::SpawnStdio::NONE
        },
        created_pty,
    )
}

fn destroy_created_spawn_stdio(stdio: crate::task::loader::SpawnStdio, created_pty: bool) {
    if created_pty {
        crate::ipc::pty::destroy(stdio.pty_id);
    }
}

/// sys_spawn - Spawn a new process from a filesystem path.
/// arg1=path_ptr, arg2=stdout_pipe_id (0=none, u32::MAX=input and output of the caller), arg3=args_ptr (0=none), arg4=stdin_pipe_id (0=none)
/// Returns TID, u32::MAX on error, or PERM_NEEDED if a permission dialog is required.
pub fn sys_spawn(path_ptr: u64, stdout_pipe: u32, args_ptr: u64, stdin_pipe: u32) -> u32 {
    spawn_with_stdio(path_ptr, stdout_pipe, args_ptr, stdin_pipe, Stdio::Terminal)
}

/// Start a program in a terminal with one output, or both, going to a pipe
/// unchanged.
/// arg2=output pipe of the terminal, arg4=stdin pipe,
/// arg5=redirected descriptor (1, 2 or 3 for both) << 32 | its pipe
pub fn sys_spawn_redirected(path_ptr: u64, terminal: u32, args_ptr: u64, stdin_pipe: u32, redirect: u64) -> u32 {
    let (fd, pipe) = ((redirect >> 32) as u32, redirect as u32);
    let pipes = [terminal, stdin_pipe, pipe];
    if !matches!(fd, 1..=3) || pipes.iter().any(|&p| p == 0 || p == u32::MAX)
        || terminal == stdin_pipe || terminal == pipe || stdin_pipe == pipe
    {
        return u32::MAX;
    }
    spawn_with_stdio(path_ptr, terminal, args_ptr, stdin_pipe, Stdio::Redirected { fd, pipe })
}

/// Start a program whose output or errors go to files that the caller has
/// open for writing. It shares the position in them and gets nothing else.
/// arg2=output pipe, arg4=stdin pipe. With u32::MAX and 0, everything that is
/// not in a file is what the caller has itself.
/// arg5=descriptor for 1, plus 1 | the same for 2 << 16 | 1 << 32 for pipes
/// as they are, otherwise the program has a terminal over both. With pipes as
/// they are, << 33 is one more that a terminal reads, for errors without a
/// file: they must not get into the input of the next program. Then both files
/// can be missing.
pub fn sys_spawn_files(path_ptr: u64, stdout_pipe: u32, args_ptr: u64, stdin_pipe: u32, files: u64) -> u32 {
    let pipes = [stdout_pipe, stdin_pipe];
    let file = |shift: u32| (files >> shift & 0xFFFF).checked_sub(1).map(|fd| fd as u32);
    let (output, errors) = (file(0), file(16));
    let streams = files >> 32 & 1 != 0;
    let shown = (files >> 33) as u32;
    let inherits = pipes == [INHERIT_STDIO, 0] && !streams;
    if !inherits && (pipes.iter().any(|&p| p == 0 || p == u32::MAX) || stdout_pipe == stdin_pipe)
        || shown != 0 && (!streams || shown == stdin_pipe) || output.is_none() && errors.is_none() && shown == 0
    {
        return u32::MAX;
    }
    spawn_with_stdio(path_ptr, stdout_pipe, args_ptr, stdin_pipe, Stdio::Files { output, errors, streams, shown })
}

enum Stdio {
    /// A terminal over both pipes.
    Terminal,
    /// The same, except for one descriptor or, with 3, for 1 and 2.
    Redirected { fd: u32, pipe: u32 },
    /// The pipes as they are.
    Streams,
    /// One of both, with files of the caller for 1 and 2.
    Files { output: Option<u32>, errors: Option<u32>, streams: bool, shown: u32 },
}

/// Start a protocol peer with byte streams. A PTY would echo requests
/// into stdout and translate newlines, corrupting framed protocols.
pub fn sys_spawn_streams(path_ptr: u64, stdout_pipe: u32, args_ptr: u64, stdin_pipe: u32) -> u32 {
    if stdout_pipe == 0 || stdin_pipe == 0 || stdout_pipe == stdin_pipe {
        return u32::MAX;
    }
    spawn_with_stdio(path_ptr, stdout_pipe, args_ptr, stdin_pipe, Stdio::Streams)
}

// Sessionhost and the compositor can start a bundle concurrently. Serialize
// admission through publication of its TID, never through a permission prompt.
// The yielding lock is taken only for bundles explicitly requesting reuse.
mod instances;
static APP_INSTANCES: instances::Registry = instances::Registry::new();

fn activate_instance(tid: u32) {
    use crate::ipc::event_bus::{channel_create, channel_emit, EventData, KERNEL};
    const CMD_FOCUS_BY_TID: u32 = 0x100A;
    channel_emit(channel_create(b"compositor"), KERNEL, EventData::new(CMD_FOCUS_BY_TID, tid, 0, 0, 0));
}

fn spawn_with_stdio(path_ptr: u64, stdout_pipe: u32, args_ptr: u64, stdin_pipe: u32, kind: Stdio) -> u32 {
    // The question about an app and its start have to mean the same place.
    let Some(owned_path) = read_user_str_safe(path_ptr).map(crate::task::app_id::real_path) else { return u32::MAX; };
    let path = owned_path.as_str();
    let args = if args_ptr != 0 {
        unsafe { read_user_str(args_ptr) }
    } else {
        ""
    };
    crate::debug_println!(
        "sys_spawn: path='{}' pipe={} args_ptr={:#x} stdin_pipe={}",
        path,
        stdout_pipe,
        args_ptr,
        stdin_pipe
    );
    let raw_name = path.rsplit('/').next().unwrap_or(path);
    // Strip ".app" suffix so process name is clean (e.g. "Calculator" not "Calculator.app")
    let name = if raw_name.ends_with(".app") {
        &raw_name[..raw_name.len() - 4]
    } else {
        raw_name
    };

    // ── .app bundles may only be spawned by the Sessionhost ──
    if path.ends_with(".app") {
        let caller_tid = crate::task::scheduler::current_tid();
        // Allow: Sessionhost, init (tid 1), and the compositor (system services)
        let is_allowed =
            caller_tid == 1 || super::is_sessionhost(caller_tid) || super::is_compositor();
        if !is_allowed {
            crate::serial_verbose_println!(
                "sys_spawn: DENIED .app spawn from TID {} (not sessionhost) path='{}'",
                caller_tid,
                path
            );
            return u32::MAX;
        }
    }

    // ── Runtime permission check for .app bundles ──
    // On ISO 9660 (live-CD) boot the root filesystem is read-only, so permission
    // files cannot be persisted.  Skip the dialog and auto-grant all declared
    // capabilities — the user already chose to boot the live image.
    let mut single_instance = false;
    let live_cd = crate::fs::vfs::root_is_iso9660();

    if path.ends_with(".app") {
        if let Some(config) = crate::task::app_config::parse_info_conf(path) {
            single_instance = config.single_instance;
            let declared = if let Some(ref cap_str) = config.capabilities {
                crate::task::capabilities::parse_capabilities(cap_str)
            } else {
                crate::task::capabilities::CAP_DEFAULT
            };
            // Only a bundle that belongs to the system starts without a question.
            let system = crate::task::permissions::system_bundle(&resolve_path(path));
            let declared = if system { declared } else { crate::task::capabilities::of_user(declared) };
            let unrestricted = system && declared == crate::task::capabilities::CAP_ALL;
            let sensitive_requested = declared & crate::task::capabilities::CAP_SENSITIVE;

            // System apps (capabilities=all) bypass the dialog entirely
            if !unrestricted
                && sensitive_requested != 0
                && !live_cd
            {
                let uid = crate::task::scheduler::current_thread_uid();
                let app_id = &config.app_id(path);

                use crate::task::capabilities::Decision;
                let decision = crate::task::permissions::read_decision(uid, app_id);
                // Only the session can ask. A direct start with an earlier decision,
                // such as after sign-in, goes on without the new rights.
                let can_ask = super::is_sessionhost(crate::task::scheduler::current_tid());
                if decision.map_or(true, |d| can_ask && d.leaves_open(declared)) {
                    // Not asked about everything yet — store pending info and return PERM_NEEDED
                    let app_name = config.name.as_deref().unwrap_or(app_id);
                    // An earlier decision follows: what it grants and what was asked.
                    let caps_hex = match decision {
                        Some(Decision { granted, asked: Some(asked) }) => {
                            alloc::format!("{:x},{:x},{:x}", declared, granted, asked)
                        }
                        Some(d) => alloc::format!("{:x},{:x}", declared, d.granted),
                        None => alloc::format!("{:x}", declared),
                    };
                    // Format: "app_id\x1Fapp_name\x1Fcaps_hex\x1Fbundle_path"
                    let pending =
                        alloc::format!("{}\x1F{}\x1F{}\x1F{}", app_id, app_name, caps_hex, path);
                    crate::task::scheduler::set_current_perm_pending(pending.as_bytes());
                    crate::serial_verbose_println!(
                        "sys_spawn: PERM_NEEDED for '{}' (app_id={}, caps={:#x})",
                        path,
                        app_id,
                        declared
                    );
                    return PERM_NEEDED;
                }
            } else if !unrestricted
                && sensitive_requested == 0
                && !live_cd
            {
                // Only auto-granted caps — auto-create empty permission file
                let uid = crate::task::scheduler::current_thread_uid();
                let app_id = &config.app_id(path);
                if crate::task::permissions::read_stored_perms(uid, app_id).is_none() {
                    crate::task::permissions::write_stored_perms(uid, app_id, 0, 0);
                }
            }
        }
    }

    let admission = if single_instance {
        use crate::task::scheduler;
        let uid = scheduler::current_thread_uid();
        let resolved = resolve_path(path);
        let start = crate::fs::vfs::exfat_name_start(&resolved);
        let key = instances::Key::new(resolved, start);
        match APP_INSTANCES.reserve(uid, key, |tid, owner| {
            scheduler::thread_exists(tid)
                && scheduler::thread_app_identity(tid).is_some_and(|(_, user, ..)| user == owner)
        }) {
            Ok(slot) => Some(slot),
            Err(tid) => {
                // Do not overwrite another process's environment, pipes or parent.
                activate_instance(tid);
                return tid;
            }
        }
    } else {
        None
    };

    // Held until the program is loaded, also if another thread closes them.
    let mut held = None;
    if let Stdio::Files { output, errors, .. } = kind {
        held = crate::task::scheduler::InheritedFiles::outputs([output, errors]);
        if held.is_none() {
            return u32::MAX;
        }
    }
    let mut _held_own = None;
    let (mut stdio, created_pty) = if matches!(kind, Stdio::Terminal | Stdio::Files { .. }) && stdout_pipe == INHERIT_STDIO {
        // The child talks to the same terminal or pipes as its parent.
        let (stdio, files) = crate::task::loader::SpawnStdio::of_caller();
        _held_own = files;
        (stdio, false)
    } else if let Stdio::Redirected { fd, pipe } = kind {
        let pty_id = crate::ipc::pty::create_redirected(stdin_pipe, stdout_pipe, fd);
        (crate::task::loader::SpawnStdio { stdout_pipe: pipe, stdin_pipe, pty_id, ..crate::task::loader::SpawnStdio::NONE }, true)
    } else if matches!(kind, Stdio::Terminal | Stdio::Files { streams: false, .. }) {
        create_spawn_stdio(stdout_pipe, stdin_pipe, false)
    } else {
        let errors_pty = match kind {
            Stdio::Files { shown, .. } => {
                // They are seen where the errors of the caller are seen.
                crate::ipc::pty::create_errors(shown, super::io::sys_isatty(2) != 0)
            }
            _ => 0,
        };
        (crate::task::loader::SpawnStdio { stdout_pipe, stdin_pipe, errors_pty, ..crate::task::loader::SpawnStdio::NONE }, false)
    };

    if let Some(held) = &held {
        stdio.choose_files(held.output_files());
    }

    match crate::task::loader::load_and_run_with_args_stdio(path, name, args, stdio) {
        Ok(tid) => {
            if let Some(slot) = admission {
                slot.publish(tid);
            }
            crate::debug_println!("sys_spawn: returning TID={}", tid);
            tid
        }
        Err(e) => {
            destroy_created_spawn_stdio(stdio, created_pty);
            crate::serial_verbose_println!("sys_spawn: FAILED path='{}': {}", path, e);
            u32::MAX
        }
    }
}

/// sys_lxe_spawn - Spawn a Linux x86_64 process through lxe.
/// arg1=path_ptr, arg2=args_ptr (0=none). Returns TID or u32::MAX on error.
pub fn sys_lxe_spawn(path_ptr: u64, args_ptr: u64) -> u32 {
    let path = match read_user_str_safe(path_ptr) {
        Some(path) if !path.is_empty() => path,
        _ => return u32::MAX,
    };
    let args = if args_ptr != 0 {
        read_user_str_safe(args_ptr).unwrap_or("")
    } else {
        ""
    };
    let name = path.rsplit('/').next().unwrap_or("linux");

    // A caller with both pipes but no terminal talks a protocol over them
    // (SYS_SPAWN_STREAMS). Its child needs the same untouched bytes.
    let (stdio, _held) = crate::task::loader::SpawnStdio::of_caller();

    match crate::task::loader::load_and_run_linux_with_args_stdio(path, name, args, stdio) {
        Ok(tid) => {
            crate::task::scheduler::set_thread_cwd(tid, "/");
            tid
        }
        Err(e) => {
            crate::serial_verbose_println!("sys_lxe_spawn: FAILED path='{}': {}", path, e);
            u32::MAX
        }
    }
}

/// Start a protected AXE runtime image. No native environment, PTY
/// transformations or extra file descriptors are passed to an activity.
pub fn sys_axe_spawn(path_ptr: u64, args_ptr: u64, input: u32, output: u32) -> u32 {
    let Some(path) = read_user_str_safe(path_ptr) else { return u32::MAX };
    let path = alloc::string::String::from(path);
    let args = if args_ptr == 0 { "" } else {
        let Some(args) = read_user_str_safe(args_ptr) else { return u32::MAX };
        args
    };
    if args.len() > 256 || input == u32::MAX || output == u32::MAX || (input != 0 && input == output) {
        return u32::MAX;
    }
    let (own, _held) = crate::task::loader::SpawnStdio::of_caller();
    let stdio = crate::task::loader::SpawnStdio {
        stdin_pipe: if input == 0 { own.stdin_pipe } else { input },
        stdout_pipe: if output == 0 { own.stdout_pipe } else { output },
        pty_id: if input == 0 && output == 0 { own.pty_id } else { 0 },
        files: if output == 0 { own.files } else { [None; 2] },
        errors_pty: if output == 0 { own.errors_pty } else { 0 },
    };
    crate::task::loader::spawn_android(&path, &alloc::string::String::from(args), stdio, None, None).unwrap_or(u32::MAX)
}

/// Start the fixed activity host. The request names a system package, never
/// a host executable, writable mapping or arbitrary filesystem path.
pub fn sys_axe_activity(package: u64, offset: u32, len: u32, input: u32, output: u32) -> u32 {
    if input == output || [input, output].iter().any(|&p| p == 0 || p == u32::MAX) {
        return u32::MAX;
    }
    let Some(name) = read_user_str_safe(package) else { return u32::MAX };
    let name = alloc::string::String::from(name);
    let streams = crate::task::loader::SpawnStdio {
        stdin_pipe: input, stdout_pipe: output, ..crate::task::loader::SpawnStdio::NONE
    };
    crate::task::loader::spawn_android(
        "/System/axe/system/bin/activity", "", streams, Some((&name, offset, len)), None,
    ).unwrap_or(u32::MAX)
}

/// Only the system runtime can launch an Android framework window.
/// Userspace selects a registered package by ID, never by executable path.
pub fn sys_axe_window(input: u32, frames: u32, id: u64, notices: u64) -> u32 {
    let Some(package) = read_user_str_safe(id).map(alloc::string::String::from) else {
        return u32::MAX;
    };
    if !crate::task::abi::valid_android_package(&package) {
        return u32::MAX;
    }
    let Some(files) = crate::task::scheduler::InheritedFiles::axe_window(input, frames, notices) else {
        return u32::MAX;
    };
    crate::task::loader::spawn_android(
        "/System/axe/system/bin/linker64", &alloc::format!("/system/bin/axe-runtime {}", package),
        crate::task::loader::SpawnStdio::NONE, None, Some(files),
    ).unwrap_or(u32::MAX)
}

/// Start a macOS program in the MXE host. Both blocks hold strings that end
/// with NUL: the host's arguments (program first) and its environment.
pub fn sys_mxe_spawn(args_ptr: u64, args_len: u64, env_ptr: u64, env_len: u64) -> u32 {
    let strings = |ptr, len: u64, max: usize| -> Option<alloc::vec::Vec<alloc::string::String>> {
        if len == 0 {
            return Some(alloc::vec::Vec::new());
        }
        let bytes = copy_user_bytes(ptr, usize::try_from(len).ok()?, max)?;
        let text = core::str::from_utf8(&bytes).ok()?.strip_suffix('\0')?;
        let list: alloc::vec::Vec<_> = text.split('\0').map(alloc::string::String::from).collect();
        (list.len() <= 1024).then_some(list)
    };
    let (Some(args), Some(env)) = (strings(args_ptr, args_len, 64 << 10), strings(env_ptr, env_len, 32 << 10)) else {
        return u32::MAX;
    };
    let (stdio, _held) = crate::task::loader::SpawnStdio::of_caller();
    match crate::task::loader::spawn_mac(args, env, stdio) {
        Ok(tid) => tid,
        Err(e) => {
            crate::serial_verbose_println!("sys_mxe_spawn: {}", e);
            u32::MAX
        }
    }
}

/// sys_wxe_spawn - Spawn a Windows x86_64 process through wxe.
/// arg1=path_ptr, arg2=args_ptr (0=none). Returns TID or u32::MAX on error.
pub fn sys_wxe_spawn(path_ptr: u64, args_ptr: u64, service: u32) -> u32 {
    let account = match service {
        0 => None,
        1 => match crate::task::users::windows_setup::for_service() {
            Some(account) => Some(account),
            None => return u32::MAX,
        },
        _ => return u32::MAX,
    };
    let path = match read_user_str_safe(path_ptr) {
        Some(path) if !path.is_empty() => path,
        _ => return u32::MAX,
    };
    let args = if args_ptr != 0 {
        read_user_str_safe(args_ptr).unwrap_or("")
    } else {
        ""
    };
    let name = path
        .rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or("windows");

    // A service neither reads nor writes where its starter does. Everything
    // else keeps the streams of the caller: its terminal, or plain pipes
    // without one, whose bytes must arrive unchanged.
    let (own, _held) = crate::task::loader::SpawnStdio::of_caller();
    let stdio = if account.is_some() { crate::task::loader::SpawnStdio::NONE } else { own };

    match crate::task::loader::load_and_run_windows_with_args_stdio(path, name, args, stdio, account) {
        Ok(tid) => {
            tid
        }
        Err(e) => {
            crate::serial_verbose_println!("sys_wxe_spawn: FAILED path='{}': {}", path, e);
            u32::MAX
        }
    }
}

/// sys_getargs - Get command-line arguments for the current process.
/// arg1=buf_ptr, arg2=buf_size. Returns bytes written.
pub fn sys_getargs(buf_ptr: u64, buf_size: u32) -> u32 {
    if buf_ptr == 0 || buf_size == 0 {
        return 0;
    }
    let Some(args) = crate::task::scheduler::current_thread_args() else { return 0 };
    let n = args.len().min(buf_size as usize);
    if copy_to_user_bytes(buf_ptr, &args.as_bytes()[..n], n) { n as u32 } else { 0 }
}

/// sys_fork - Create a child process that is a copy of the parent.
/// Called with the full SyscallRegs frame so we can save/restore all user
/// registers in the child. The child returns 0, the parent returns child TID.
///
/// `regs` is the register frame pushed by the INT 0x80 or SYSCALL stub.
///
/// Currently x86_64-only: relies on IRETQ to restore the child's register
/// state. ARM64 fork will use ERET with a separate register save/restore path.
#[cfg(target_arch = "x86_64")]
pub fn sys_fork(regs: &super::super::SyscallRegs) -> u32 {
    sys_fork_with_child_tidptr(regs, 0, 0)
}

#[cfg(target_arch = "x86_64")]
pub fn sys_fork_with_child_tidptr(
    regs: &super::super::SyscallRegs,
    child_tidptr: u64,
    clear_child_tidptr: u64,
) -> u32 {
    sys_fork_scoped(regs, child_tidptr, clear_child_tidptr, None, None, None)
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn sys_fork_scoped(
    regs: &super::super::SyscallRegs,
    child_tidptr: u64,
    clear_child_tidptr: u64,
    identity: Option<crate::task::linux_identity::LinuxIdentity>,
    child_tls: Option<u64>,
    clone_parent: Option<u32>,
) -> u32 {
    use crate::memory::virtual_mem;
    use crate::task::dll;
    use crate::task::env;
    use crate::task::loader::{fork_child_trampoline, ForkChildRegs};
    use crate::task::scheduler;

    // 1. Capture parent state in a single lock
    // The other threads change neither pages nor mappings until all is copied.
    let gate = scheduler::current_thread_page_directory().map(virtual_mem::ForkGate::close);
    let snap = match scheduler::current_thread_fork_snapshot() {
        Some(s) => s,
        None => {
            crate::serial_verbose_println!("sys_fork: failed to snapshot current thread");
            return u32::MAX;
        }
    };

    if let Some(ns) = &snap.linux_identity.child_pids {
        let init = ns.init_tid();
        if init != 0 && !scheduler::thread_exists(init) { return u32::MAX; }
    }
    let t_fork0 = crate::arch::hal::timer_current_ticks();
    let parent_tid = scheduler::current_tid();

    // 2. Clone user address space
    let child_pd = match if snap.abi.is_linux() {
        virtual_mem::clone_user_page_directory_no_low_identity(snap.pd)
    } else {
        virtual_mem::clone_user_page_directory(snap.pd)
    } {
        Some(pd) => pd,
        None => {
            crate::serial_verbose_println!("sys_fork: clone_user_page_directory failed (OOM)");
            return u32::MAX;
        }
    };
    let t_fork_cloned = crate::arch::hal::timer_current_ticks();

    // Clone VMA table from parent to child process.
    crate::memory::vma::clone_for_fork(snap.pd, child_pd);
    let absent: u64 = crate::memory::vma::parent_only(snap.pd).iter()
        .map(|&(start, end)| virtual_mem::current_resident_pages(start, end)).sum();
    drop(gate);

    // 3. Build child name: "parent_name(fork)"
    let name_len = snap
        .name
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(snap.name.len());
    let parent_name = core::str::from_utf8(&snap.name[..name_len]).unwrap_or("?");

    // 4. Spawn child thread in Blocked state (prevents SMP race)
    let child_priority = if snap.abi.is_linux() {
        snap.priority.min(crate::task::abi::LINUX_MAX_USER_PRIORITY)
    } else {
        snap.priority
    };
    let child_tid = scheduler::spawn_blocked_fork(fork_child_trampoline, child_priority, parent_name);
    if child_tid == 0 {
        crate::memory::vma::destroy_process(child_pd);
        crate::memory::virtual_mem::destroy_user_page_directory(child_pd);
        crate::serial_verbose_println!("sys_fork: child thread allocation failed");
        return u32::MAX;
    }

    // 5. Copy thread metadata to child
    scheduler::set_thread_user_info(child_tid, child_pd, snap.brk);
    scheduler::set_thread_brk_start(child_tid, snap.brk_start);

    // CWD
    let cwd_len = snap.cwd.iter().position(|&b| b == 0).unwrap_or(0);
    if cwd_len > 0 {
        if let Ok(cwd) = core::str::from_utf8(&snap.cwd[..cwd_len]) {
            scheduler::set_thread_cwd(child_tid, cwd);
        }
    }

    if let Some(exe) = &snap.linux_exe {
        scheduler::set_thread_linux_exe(child_tid, exe.clone());
    }
    let linux_rootfs_len = snap.linux_rootfs.iter().position(|&b| b == 0).unwrap_or(0);
    if linux_rootfs_len > 0 {
        if let Ok(rootfs) = core::str::from_utf8(&snap.linux_rootfs[..linux_rootfs_len]) {
            scheduler::set_thread_linux_rootfs(child_tid, rootfs);
        }
    }

    // Args
    if let Some(args) = &snap.args {
        scheduler::set_thread_args(child_tid, args);
    }

    // Capabilities, identity
    scheduler::set_thread_capabilities(child_tid, snap.capabilities);
    scheduler::set_system_image(child_tid, snap.system_image);
    scheduler::set_thread_app_id(child_tid, core::str::from_utf8(&snap.app_id[..snap.app_id.iter().position(|b| *b == 0).unwrap_or(snap.app_id.len())]).unwrap_or(""));
    if let Some(origin) = &snap.origin {
        scheduler::set_thread_origin(child_tid, origin.clone());
    }
    scheduler::set_thread_identity(child_tid, snap.uid, snap.gid);
    scheduler::set_process_linux_ids(
        child_tid,
        true,
        Some(snap.linux_real_uid),
        Some(snap.uid),
        Some(snap.linux_saved_uid),
        Some(snap.linux_fs_uid),
    );
    scheduler::set_process_linux_ids(
        child_tid,
        false,
        Some(snap.linux_real_gid),
        Some(snap.gid),
        Some(snap.linux_saved_gid),
        Some(snap.linux_fs_gid),
    );
    scheduler::set_thread_abi(child_tid, snap.abi);
    if snap.abi.is_linux() {
        scheduler::set_thread_linux_fs_base(child_tid, child_tls.unwrap_or(snap.linux_fs_base));
        scheduler::set_thread_user_gs_base(child_tid, snap.user_gs_base);
        scheduler::set_thread_linux_clear_child_tid(child_tid, clear_child_tidptr);
        let mut child_identity = identity.unwrap_or_else(|| snap.linux_identity.forked());
        if let Some(ns) = child_identity.child_pids.take() {
            child_identity.pids = Some(ns);
        }
        child_identity.copy_oom_score();
        scheduler::set_linux_identity(child_tid, child_identity);
    }

    // Pipes
    if snap.stdout_pipe != 0 {
        scheduler::set_thread_stdout_pipe(child_tid, snap.stdout_pipe);
    }
    if snap.stdin_pipe != 0 {
        scheduler::set_thread_stdin_pipe(child_tid, snap.stdin_pipe);
    }
    if snap.pty_id != 0 {
        scheduler::set_thread_pty_id(child_tid, snap.pty_id);
    }

    // FPU state, mmap_next, user_pages
    scheduler::set_thread_fpu_state(child_tid, &snap.fpu_data);
    scheduler::set_thread_mmap_next(child_tid, snap.mmap_next);
    scheduler::set_thread_user_pages(child_tid, snap.user_pages.saturating_sub(absent as u32));

    // Transfer the already-pinned snapshot to the blocked child.
    snap.files.install(child_tid);

    // CLONE_PARENT must establish the wait relationship before wakeup.
    scheduler::set_thread_parent_tid(child_tid, clone_parent.unwrap_or(parent_tid));
    // Inherit dispositions and blocked mask, but not pending signals. POSIX
    // fork starts the child with an empty pending-signal set.
    let mut child_signals = snap.signals.clone();
    child_signals.clear_pending(u64::MAX);
    scheduler::set_thread_signals(child_tid, child_signals);

    // 6. Clone environment
    env::clone_env(snap.pd.0, child_pd.0);

    // 7. Native DLL addresses can overlap Linux guest mappings.
    if !snap.abi.is_linux() {
        dll::map_all_dlls_into(child_pd);
    }

    // 8. Build ForkChildRegs from parent's register frame
    let child_regs = ForkChildRegs {
        rbx: regs.rbx,
        rcx: regs.rcx,
        rdx: regs.rdx,
        rsi: regs.rsi,
        rdi: regs.rdi,
        rbp: regs.rbp,
        r8: regs.r8,
        r9: regs.r9,
        r10: regs.r10,
        r11: regs.r11,
        r12: regs.r12,
        r13: regs.r13,
        r14: regs.r14,
        r15: regs.r15,
        // IRETQ frame from parent's interrupt/SYSCALL frame
        rip: regs.rip,
        cs: regs.cs,
        rflags: regs.rflags,
        rsp: regs.rsp,
        ss: regs.ss,
        fs_base: child_tls.unwrap_or(snap.linux_fs_base),
        child_tidptr,
    };
    if !scheduler::store_pending_fork(child_tid, child_regs) {
        // The child was cancelled or woke prematurely. Never wake it again.
        return u32::MAX;
    }

    // 9. Wake child — it will run fork_child_trampoline and IRETQ with RAX=0
    scheduler::wake_thread(child_tid);
    let t_fork_total = crate::arch::hal::timer_current_ticks();
    crate::serial_verbose_println!(
        "sys_fork: T{} → T{} clone={}ms total={}ms",
        parent_tid,
        child_tid,
        t_fork_cloned.wrapping_sub(t_fork0),
        t_fork_total.wrapping_sub(t_fork0)
    );

    // Parent returns child TID
    child_tid
}

/// sys_fork - Create a child process that is a copy of the parent on AArch64.
///
/// The child returns via `eret` using the saved EL0 exception frame, with X0=0.
#[cfg(target_arch = "aarch64")]
pub fn sys_fork(frame: &crate::arch::arm64::exceptions::ExceptionFrame) -> u32 {
    use crate::memory::virtual_mem;
    use crate::task::dll;
    use crate::task::env;
    use crate::task::loader::{fork_child_trampoline, ForkChildRegs};
    use crate::task::scheduler;

    // The other threads change neither pages nor mappings until all is copied.
    let gate = scheduler::current_thread_page_directory().map(virtual_mem::ForkGate::close);
    let snap = match scheduler::current_thread_fork_snapshot() {
        Some(s) => s,
        None => {
            crate::serial_verbose_println!("sys_fork: failed to snapshot current thread");
            return u32::MAX;
        }
    };

    let t_fork0 = crate::arch::hal::timer_current_ticks();
    let parent_tid = scheduler::current_tid();

    let child_pd = match virtual_mem::clone_user_page_directory(snap.pd) {
        Some(pd) => pd,
        None => {
            crate::serial_verbose_println!("sys_fork: clone_user_page_directory failed (OOM)");
            return u32::MAX;
        }
    };
    let t_fork_cloned = crate::arch::hal::timer_current_ticks();

    crate::memory::vma::clone_for_fork(snap.pd, child_pd);
    drop(gate);

    let name_len = snap
        .name
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(snap.name.len());
    let parent_name = core::str::from_utf8(&snap.name[..name_len]).unwrap_or("?");

    let child_priority = if snap.abi.is_linux64() {
        snap.priority.min(crate::task::abi::LINUX_MAX_USER_PRIORITY)
    } else {
        snap.priority
    };
    let child_tid = scheduler::spawn_blocked_fork(fork_child_trampoline, child_priority, parent_name);
    if child_tid == 0 {
        crate::memory::vma::destroy_process(child_pd);
        crate::memory::virtual_mem::destroy_user_page_directory(child_pd);
        crate::serial_verbose_println!("sys_fork: child thread allocation failed");
        return u32::MAX;
    }

    scheduler::set_thread_user_info(child_tid, child_pd, snap.brk);
    scheduler::set_thread_brk_start(child_tid, snap.brk_start);

    let cwd_len = snap.cwd.iter().position(|&b| b == 0).unwrap_or(0);
    if cwd_len > 0 {
        if let Ok(cwd) = core::str::from_utf8(&snap.cwd[..cwd_len]) {
            scheduler::set_thread_cwd(child_tid, cwd);
        }
    }

    if let Some(exe) = &snap.linux_exe {
        scheduler::set_thread_linux_exe(child_tid, exe.clone());
    }
    let linux_rootfs_len = snap.linux_rootfs.iter().position(|&b| b == 0).unwrap_or(0);
    if linux_rootfs_len > 0 {
        if let Ok(rootfs) = core::str::from_utf8(&snap.linux_rootfs[..linux_rootfs_len]) {
            scheduler::set_thread_linux_rootfs(child_tid, rootfs);
        }
    }

    if let Some(args) = &snap.args {
        scheduler::set_thread_args(child_tid, args);
    }

    scheduler::set_thread_capabilities(child_tid, snap.capabilities);
    scheduler::set_system_image(child_tid, snap.system_image);
    scheduler::set_thread_app_id(child_tid, core::str::from_utf8(&snap.app_id[..snap.app_id.iter().position(|b| *b == 0).unwrap_or(snap.app_id.len())]).unwrap_or(""));
    if let Some(origin) = &snap.origin {
        scheduler::set_thread_origin(child_tid, origin.clone());
    }
    scheduler::set_thread_identity(child_tid, snap.uid, snap.gid);
    scheduler::set_process_linux_ids(
        child_tid,
        true,
        Some(snap.linux_real_uid),
        Some(snap.uid),
        Some(snap.linux_saved_uid),
        Some(snap.linux_fs_uid),
    );
    scheduler::set_process_linux_ids(
        child_tid,
        false,
        Some(snap.linux_real_gid),
        Some(snap.gid),
        Some(snap.linux_saved_gid),
        Some(snap.linux_fs_gid),
    );
    scheduler::set_thread_abi(child_tid, snap.abi);
    if snap.abi.is_linux64() {
        scheduler::set_thread_linux_fs_base(child_tid, snap.linux_fs_base);
        scheduler::set_linux_identity(child_tid, snap.linux_identity);
    }

    if snap.stdout_pipe != 0 {
        scheduler::set_thread_stdout_pipe(child_tid, snap.stdout_pipe);
    }
    if snap.stdin_pipe != 0 {
        scheduler::set_thread_stdin_pipe(child_tid, snap.stdin_pipe);
    }
    if snap.pty_id != 0 {
        scheduler::set_thread_pty_id(child_tid, snap.pty_id);
    }

    scheduler::set_thread_fpu_state(child_tid, &snap.fpu_data);
    scheduler::set_thread_mmap_next(child_tid, snap.mmap_next);
    scheduler::set_thread_user_pages(child_tid, snap.user_pages);

    snap.files.install(child_tid);

    scheduler::set_thread_parent_tid(child_tid, scheduler::current_tid());
    scheduler::set_thread_signals(child_tid, snap.signals.clone());

    env::clone_env(snap.pd.0, child_pd.0);
    dll::map_all_dlls_into(child_pd);

    let tpidr_el0: u64;
    unsafe {
        core::arch::asm!(
            "mrs {}, tpidr_el0",
            out(reg) tpidr_el0,
            options(nomem, nostack),
        );
    }

    let child_regs = ForkChildRegs {
        x: frame.x,
        sp_el0: frame.sp_el0,
        elr_el1: frame.elr_el1,
        spsr_el1: frame.spsr_el1,
        tpidr_el0,
    };
    if !scheduler::store_pending_fork(child_tid, child_regs) {
        // The child was cancelled or woke prematurely. Never wake it again.
        return u32::MAX;
    }

    scheduler::wake_thread(child_tid);
    let t_fork_total = crate::arch::hal::timer_current_ticks();
    crate::serial_verbose_println!(
        "sys_fork: T{} -> T{} clone={}ms total={}ms",
        parent_tid,
        child_tid,
        t_fork_cloned.wrapping_sub(t_fork0),
        t_fork_total.wrapping_sub(t_fork0),
    );

    child_tid
}

/// sys_exec - Replace the current process with a new program.
/// arg1 = path_ptr (null-terminated), arg2 = args_ptr (null-terminated, 0=none).
/// On success, never returns (process is replaced).
/// On failure, returns u32::MAX.
pub fn sys_exec(path_ptr: u64, args_ptr: u64) -> u32 {
    let path = resolve_path(unsafe { read_user_str(path_ptr) });
    let args_str;
    let args = if args_ptr != 0 {
        args_str = unsafe { read_user_str(args_ptr) };
        args_str
    } else {
        ""
    };

    crate::serial_verbose_println!(
        "sys_exec: T{} path='{}'",
        crate::task::scheduler::current_tid(),
        path
    );

    // Read the binary from the filesystem
    if !crate::fs::vfs::get_permissions(&path).is_ok_and(|(uid, gid, mode)| {
        crate::fs::permissions::check_permission(uid, gid, mode, crate::fs::permissions::PERM_READ)
    }) {
        return u32::MAX;
    }
    let data = match crate::fs::vfs::read_file_to_vec(&path) {
        Ok(d) => d,
        Err(e) => {
            crate::serial_verbose_println!(
                "sys_exec: read_file_to_vec('{}') failed: {:?}",
                path,
                e
            );
            return u32::MAX;
        }
    };

    // exec_current_process only returns on error (on success it jumps to user mode)
    drop(path);
    let err = crate::task::loader::exec_current_process(data, args);
    crate::serial_verbose_println!("sys_exec: FAILED: {}", err);
    u32::MAX
}

/// sys_thread_create - Create a new thread within the current process.
/// arg1=entry_rip, arg2=user_rsp, arg3=name_ptr, arg4=name_len, arg5=priority.
/// Returns TID of new thread, or 0 on error.
pub fn sys_thread_create(
    entry_rip: u64,
    user_rsp: u64,
    name_ptr: u64,
    name_len: u32,
    priority: u32,
) -> u32 {
    let entry = entry_rip;
    let rsp = user_rsp;
    let mut user_lr = 0u64;

    // Basic validation: entry must be mapped user memory, rsp must point
    // at a mapped user stack slot and obey the platform ABI alignment.
    if entry == 0 || !is_user_range_accessible(entry, 1) {
        return 0;
    }
    #[cfg(target_arch = "x86_64")]
    let stack_ok = rsp != 0 && rsp < 0x0000_8000_0000_0000 && (rsp & 7) == 0;
    #[cfg(target_arch = "aarch64")]
    let stack_ok = rsp != 0 && rsp < 0x0000_8000_0000_0000 && (rsp & 0xF) == 0;
    if !stack_ok {
        return 0;
    }

    #[cfg(target_arch = "x86_64")]
    {
        if !is_user_range_accessible(rsp, 8) {
            return 0;
        }
        let return_pc = unsafe { core::ptr::read_unaligned(rsp as *const u64) };
        if return_pc == 0 || !is_user_range_accessible(return_pc, 1) {
            return 0;
        }
    }

    #[cfg(target_arch = "aarch64")]
    {
        let lr_ptr = rsp.wrapping_sub(8);
        if !is_user_range_accessible(lr_ptr, 8) {
            return 0;
        }
        unsafe {
            user_lr = core::ptr::read_unaligned(lr_ptr as *const u64);
        }
        if user_lr == 0 || !is_user_range_accessible(user_lr, 1) {
            return 0;
        }
    }

    // Read thread name from user space (max 31 chars)
    let mut name_buf = [0u8; 32];
    let len = (name_len as usize).min(31);
    if name_ptr != 0 && len > 0 {
        if let Some(bytes) = copy_user_bytes(name_ptr, len, 31) {
            name_buf[..bytes.len()].copy_from_slice(&bytes);
        }
    }
    let name = core::str::from_utf8(&name_buf[..len]).unwrap_or("thread");

    // Priority: 0 means inherit from parent (handled by scheduler), 1-255 = explicit
    let pri = if priority > 0 && priority <= 255 {
        priority as u8
    } else {
        0
    };

    let tid =
        crate::task::scheduler::create_thread_in_current_process(entry, rsp, user_lr, name, pri);
    crate::debug_println!(
        "sys_thread_create: entry={:#x} rsp={:#x} name={} pri={} -> TID={}",
        entry,
        rsp,
        name,
        pri,
        tid
    );
    tid
}

/// SYS_SET_PRIORITY: Change the priority of a thread.
/// arg1 = tid (0 = self), arg2 = new priority (1-255)
/// Returns 0 on success, u32::MAX on error.
pub fn sys_set_priority(tid: u32, priority: u32) -> u32 {
    if priority > 127 {
        return u32::MAX;
    }
    let target_tid = if tid == 0 {
        crate::task::scheduler::current_tid()
    } else {
        tid
    };
    if target_tid == 0 {
        return u32::MAX;
    }
    if crate::task::scheduler::may_control(target_tid) != Some(true) {
        return u32::MAX;
    }
    crate::task::scheduler::set_thread_priority(target_tid, priority as u8);
    0
}

/// SYS_SET_CRITICAL: Mark the calling thread as critical (won't be killed by RSP recovery).
pub fn sys_set_critical() -> u32 {
    let tid = crate::task::scheduler::current_tid();
    if tid == 0 {
        return u32::MAX;
    }
    crate::task::scheduler::set_thread_critical(tid);
    0
}
