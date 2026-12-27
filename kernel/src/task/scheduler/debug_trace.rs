//! What the debugger (`task::debug`) asks of the scheduler, and extended
//! thread information.

use super::{get_cpu_id, SCHEDULER};
use crate::memory::address::PhysAddr;
use crate::task::thread::ThreadState;
use alloc::vec::Vec;

/// The process a thread belongs to: its first thread and its address space.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Process {
    pub leader: u32,
    pub space: PhysAddr,
}

/// Process of a thread, if `debugger` may control it: the same user with at
/// least the same rights, or the administrator. Programs of the system with
/// rights of their own only belong to the administrator.
pub(crate) fn debuggable(debugger: u32, tid: u32) -> Option<Process> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let target = sched.find_idx(tid)?;
    let space = sched.threads[target].page_directory?;
    sched.may_debug(sched.find_idx(debugger)?, target)
        .then(|| Process { leader: super::thread_config::leader_tid(sched, target), space })
}

impl super::Scheduler {
    pub(super) fn may_debug(&self, debugger: usize, target: usize) -> bool {
        let (owner, thread) = (&self.threads[debugger], &self.threads[target]);
        let trusted = thread.system_image != 0 && thread.abi == crate::task::abi::AbiPersonality::AnyOs;
        // The process counts, also while one of its threads acts for a user.
        let allowed = (owner.uid == 0 && owner.limits.current.is_none())
            || (!trusted && owner.controlling_uid() == thread.home_identity().0 && thread.capabilities & !owner.capabilities == 0);
        // From a sandbox only programs with the same limits or tighter ones
        let limits = owner.limits.current;
        allowed
            && (limits.is_none() || limits.with(thread.limits.process) == thread.limits.process)
            && thread.is_user
            && !thread.is_idle
            && thread.state != ThreadState::Terminated
            && thread.page_directory.is_some()
            && owner.page_directory != thread.page_directory
    }
}

pub(crate) fn current_process() -> Option<Process> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let me = sched.current_idx(get_cpu_id())?;
    let space = sched.threads[me].page_directory?;
    Some(Process { leader: super::thread_config::leader_tid(sched, me), space })
}

/// The name of the current thread. The copy per CPU is only renewed by a
/// thread switch, so it is out of date right after an exec.
pub(crate) fn current_name() -> [u8; 32] {
    let guard = SCHEDULER.lock();
    let me = guard.as_ref().and_then(|s| s.current_idx(get_cpu_id()).map(|i| s.threads[i].name));
    me.unwrap_or([0; 32])
}

/// Whether the current thread descends from the thread `ancestor`.
pub(crate) fn current_descends_from(ancestor: u32) -> bool {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return false };
    let mut at = sched.current_idx(get_cpu_id());
    for _ in 0..16 {
        let Some(i) = at else { return false };
        if sched.threads[i].parent_tid == ancestor {
            return true;
        }
        at = sched.find_idx(sched.threads[i].parent_tid);
    }
    false
}

/// Live threads of an address space, and whether each one waits in the kernel.
pub(crate) fn members(space: PhysAddr) -> Vec<(u32, bool)> {
    let mut out = Vec::with_capacity(256);
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return out };
    for t in sched.threads.iter() {
        if t.page_directory == Some(space) && t.state != ThreadState::Terminated && out.len() < out.capacity() {
            let waits = matches!(t.state.get(), ThreadState::Blocked | ThreadState::Stopped);
            out.push((t.tid, waits));
        }
    }
    out
}

/// Run `f` with the page table of a live process. The scheduler lock keeps
/// the address space from being released. `f` must not allocate or wait.
pub(crate) fn with_space<R>(space: PhysAddr, f: impl FnOnce(u64) -> R) -> Option<R> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let thread = sched
        .threads
        .iter()
        .find(|t| t.page_directory == Some(space) && t.state != ThreadState::Terminated)?;
    Some(f(thread.context.get_page_table()))
}

/// Registers with which a thread that waits in the kernel will return. They
/// lie at the top of its kernel stack, in the frame of the way it came in.
#[cfg(target_arch = "x86_64")]
pub(crate) fn waiting_registers(tid: u32) -> Option<crate::task::debug::Regs> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let thread = &sched.threads[sched.find_idx(tid)?];
    if !thread.is_user || !matches!(thread.state.get(), ThreadState::Blocked | ThreadState::Stopped) {
        return None;
    }
    entry_registers(thread).map(|(regs, _)| regs)
}

/// The registers in the entry frame of a thread, and whether it came in by
/// SYSCALL. Only for threads that do not run in user mode.
#[cfg(target_arch = "x86_64")]
fn entry_registers(thread: &crate::task::thread::Thread) -> Option<(crate::task::debug::Regs, bool)> {
    use crate::{arch::x86::idt::InterruptFrame, syscall::SyscallRegs, task::debug::Regs};
    let top = thread.kernel_stack_top();
    // SAFETY: the stack stays allocated while its thread is in the list. Both
    // frames end at its top and any content is a valid number.
    let (call, interrupt) = unsafe {
        (
            ((top - core::mem::size_of::<SyscallRegs>() as u64) as *const SyscallRegs).read(),
            ((top - core::mem::size_of::<InterruptFrame>() as u64) as *const InterruptFrame).read(),
        )
    };
    // SYSCALL leaves the flags in R11, and its entry stores R10 twice. The
    // trap flag of a step is gone from the frame by now.
    let trap = 1 << 8;
    let fast = call.cs == 0x2b && (call.r11 ^ call.rflags) & !trap == 0 && call.rcx == call.r10;
    let regs = if fast { Regs::from(&call) } else { Regs::from(&interrupt) };
    (regs.cs & 3 == 3 && regs.rip < 1 << 47 && regs.rsp < 1 << 47).then_some((regs, fast))
}

/// What a request for the registers of a thread finds.
#[cfg(target_arch = "x86_64")]
pub(crate) enum Halt {
    /// Still on its way to a point where it stands still
    Moving,
    /// Runs and was not told to stop, or is gone
    Refused,
    /// Its registers, and whether it is inside a system call
    At(crate::task::debug::Regs, bool),
}

/// Read the registers of a suspended or waiting thread, or of the caller
/// itself. With `new` they are replaced, the general registers or those of
/// control (RIP, RSP and flags) only if asked for; one inside a system call still gets
/// the result of the call in RAX.
#[cfg(target_arch = "x86_64")]
pub(crate) fn halted_registers(tid: u32, new: Option<(&crate::task::debug::Regs, bool, bool)>) -> Halt {
    use crate::{arch::x86::idt::InterruptFrame, syscall::SyscallRegs, task::debug::{edit, UserFrame}};
    let own = tid == super::current_tid();
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return Halt::Refused };
    let Some(i) = sched.find_idx(tid) else { return Halt::Refused };
    let thread = &sched.threads[i];
    if !thread.is_user || thread.state == ThreadState::Terminated {
        return Halt::Refused;
    }
    let waits = matches!(thread.state.get(), ThreadState::Blocked | ThreadState::Stopped);
    // A processor may not have left the stack of the thread yet.
    let stands = waits || thread.state == ThreadState::Ready && super::frost::held(thread);
    if !own && (!stands || (0..sched.num_cpus()).any(|cpu| sched.current_idx(cpu) == Some(i))) {
        return if super::frost::suspended(thread) { Halt::Moving } else { Halt::Refused };
    }
    let Some((mut regs, fast)) = entry_registers(thread) else { return Halt::Refused };
    if let Some((new, control, general)) = new {
        let mut merged = if general { *new } else { regs };
        let from = if control { new } else { &regs };
        (merged.rip, merged.rsp, merged.rflags) = (from.rip, from.rsp, from.rflags);
        if !edit(&mut regs, &merged) {
            return Halt::Refused;
        }
        let top = thread.kernel_stack_top();
        // SAFETY: the frame that was just read. Its thread stands still while
        // the lock is held, or it is the caller, which uses it only later.
        unsafe {
            if fast {
                (*((top - core::mem::size_of::<SyscallRegs>() as u64) as *mut SyscallRegs)).load(&regs);
            } else {
                (*((top - core::mem::size_of::<InterruptFrame>() as u64) as *mut InterruptFrame)).load(&regs);
            }
        }
    }
    Halt::At(regs, fast)
}

/// Address space of a live thread.
pub(crate) fn space_of(tid: u32) -> Option<PhysAddr> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let thread = &sched.threads[sched.find_idx(tid)?];
    (thread.state != ThreadState::Terminated).then_some(thread.page_directory)?
}

/// FS and GS base of a thread that does not run.
pub(crate) fn segment_bases(tid: u32) -> (u64, u64) {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return (0, 0) };
    sched.find_idx(tid).map_or((0, 0), |i| (sched.threads[i].linux_fs_base, sched.threads[i].user_gs_base))
}

/// The x87 and SSE registers of a thread that does not run, in FXSAVE layout.
pub(crate) fn saved_fpu(tid: u32, out: &mut [u8; 512]) -> bool {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return false };
    let Some(i) = sched.find_idx(tid) else { return false };
    if sched.threads[i].state == ThreadState::Running {
        return false;
    }
    let data = &sched.threads[i].fpu_state.data;
    out.copy_from_slice(&data[..512]);
    // Parts in their initial state are only marked, not written.
    if crate::arch::hal::has_xsave() {
        if data[512] & 1 == 0 {
            out[..24].fill(0);
            out[32..160].fill(0);
            out[..2].copy_from_slice(&0x37fu16.to_le_bytes());
        }
        if data[512] & 2 == 0 {
            out[160..416].fill(0);
        }
    }
    true
}

/// Replace them. The thread loads them when it runs again.
#[cfg(target_arch = "x86_64")]
pub(crate) fn set_saved_fpu(tid: u32, new: &[u8; 512]) -> bool {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return false };
    let Some(i) = sched.find_idx(tid) else { return false };
    if sched.threads[i].state == ThreadState::Running {
        return false;
    }
    let data = &mut sched.threads[i].fpu_state.data;
    // MXCSR has reserved bits that the processor refuses, and its mask of
    // valid bits behind it stays as saved.
    // The caller sees the initial state where nothing was in use, so both
    // parts are complete now.
    data[..24].copy_from_slice(&new[..24]);
    data[24..26].copy_from_slice(&new[24..26]);
    data[32..416].copy_from_slice(&new[32..416]);
    if crate::arch::hal::has_xsave() {
        data[512] |= 3; // x87 and SSE hold values now
    }
    true
}

/// Mapped regions of a process: start, end and page table flags.
pub(crate) fn memory_map(space: PhysAddr, max: usize) -> Vec<(u64, u64, u64)> {
    let mut regions = Vec::with_capacity(max);
    with_space(space, |cr3| walk_pages(cr3, &mut regions));
    regions
}

/// Get extended thread information.
///
/// Layout (128 bytes):
///   0: parent_tid (u32)
///   4: state (u32)
///   8: priority (u32)
///  12: cpu_ticks (u32)
///  16: last_cpu (u32)
///  20: user_pages (u32)
///  24: brk (u32)
///  28: mmap_next (u32)
///  32: rip (u64)
///  40: rsp (u64)
///  48: cr3 (u64)
///  56: io_read_bytes (u64)
///  64: io_write_bytes (u64)
///  72: capabilities (u32)
///  76: uid (u16)
///  78: gid (u16)
///  80: debug_attached_by (u32)
///  84: name (32 bytes)
/// 116: arch_mode (u32, reserved — always 0 since 32-bit user space removed)
/// 120: reserved (8 bytes)
///
/// Returns number of bytes written.
pub fn thread_info_ex(target_tid: u32, buf_ptr: u64, size: u32) -> u32 {
    // Not under the scheduler lock, which the debugger takes itself.
    #[cfg(target_arch = "x86_64")]
    let debugger = crate::task::debug::owner_of(target_tid);
    #[cfg(not(target_arch = "x86_64"))]
    let debugger = 0;
    let guard = SCHEDULER.lock();
    let sched = match guard.as_ref() {
        Some(s) => s,
        None => return u32::MAX,
    };

    let thread = match sched.threads.iter().find(|t| t.tid == target_tid) {
        Some(t) => t,
        None => return u32::MAX,
    };

    let write_len = (size as usize).min(128);
    let mut buf = [0u8; 128];

    // Pack fields into buffer
    let state_u32: u32 = match thread.state.get() {
        ThreadState::Ready => 0,
        ThreadState::Running => 1,
        ThreadState::Blocked => 2,
        ThreadState::Terminated => 3,
        ThreadState::Stopped => 4,
    };

    // Helper to write u32 LE at offset
    fn put_u32(buf: &mut [u8], off: usize, val: u32) {
        if off + 4 <= buf.len() {
            buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
        }
    }
    fn put_u64(buf: &mut [u8], off: usize, val: u64) {
        if off + 8 <= buf.len() {
            buf[off..off + 8].copy_from_slice(&val.to_le_bytes());
        }
    }
    fn put_u16(buf: &mut [u8], off: usize, val: u16) {
        if off + 2 <= buf.len() {
            buf[off..off + 2].copy_from_slice(&val.to_le_bytes());
        }
    }

    put_u32(&mut buf, 0, thread.parent_tid);
    put_u32(&mut buf, 4, state_u32);
    put_u32(&mut buf, 8, thread.priority as u32);
    put_u32(&mut buf, 12, thread.cpu_ticks);
    put_u32(&mut buf, 16, thread.last_cpu as u32);
    put_u32(&mut buf, 20, thread.user_pages);
    // brk/mmap_next are u64 internally; layout still exposes the low 32 bits
    // because user space currently lives below 4 GiB. Kept as u32 for ABI.
    put_u32(&mut buf, 24, thread.brk as u32);
    put_u32(&mut buf, 28, thread.mmap_next as u32);
    // Extract user-space RIP/RSP from kernel stack IRET frame (kernel_stack_top - 40/16)
    // context.rip/rsp contain kernel-internal addresses from context_switch.
    let ktop = thread.kernel_stack_top();
    let user_rip = unsafe { *((ktop - 40) as *const u64) };
    let user_cs = unsafe { *((ktop - 32) as *const u64) };
    let user_rsp = unsafe { *((ktop - 16) as *const u64) };
    // Use user-space values if the IRET frame looks valid (CS has RPL=3)
    let (rip_val, rsp_val) = if (user_cs & 3) == 3 && user_rip < 0x0000_8000_0000_0000 {
        (user_rip, user_rsp)
    } else {
        (thread.context.get_pc(), thread.context.get_sp())
    };
    put_u64(&mut buf, 32, rip_val);
    put_u64(&mut buf, 40, rsp_val);
    put_u64(&mut buf, 48, thread.context.get_page_table());
    put_u64(&mut buf, 56, thread.io_read_bytes);
    put_u64(&mut buf, 64, thread.io_write_bytes);
    put_u32(&mut buf, 72, thread.capabilities);
    put_u16(&mut buf, 76, thread.uid);
    put_u16(&mut buf, 78, thread.gid);
    put_u32(&mut buf, 80, debugger);
    // Copy name (32 bytes at offset 84)
    let name_end = 84 + 32;
    if name_end <= buf.len() {
        buf[84..name_end].copy_from_slice(&thread.name);
    }
    // arch_mode field reserved (always 0 = native 64-bit since 32-bit user
    // space was removed). Kept in the layout for ABI compatibility.
    put_u32(&mut buf, 116, 0);

    // Copy to user buffer
    unsafe {
        let dst = buf_ptr as *mut u8;
        core::ptr::copy_nonoverlapping(buf.as_ptr(), dst, write_len);
    }

    write_len as u32
}

/// Walk page tables under page-table-base switch to enumerate mapped memory regions.
///
/// Fills the spare capacity of `regions` with (start_addr, end_addr, flags).
/// Never allocates: the caller holds the scheduler lock.
fn walk_pages(target_cr3: u64, regions: &mut Vec<(u64, u64, u64)>) {
    let max_regions = regions.capacity();
    if max_regions == 0 {
        return;
    }

    #[cfg(target_arch = "x86_64")]
    unsafe {
        let rflags = crate::arch::hal::save_and_disable_interrupts();
        let old_cr3 = crate::arch::hal::current_page_table();
        crate::arch::hal::switch_page_table(target_cr3);

        // Walk PML4 entries 0..255 (user-space half only)
        let pml4 = 0xFFFF_FF7F_BFDF_E000u64 as *const u64; // RECURSIVE_PML4_BASE

        let mut cur_start: u64 = 0;
        let mut cur_flags: u64 = 0;
        let mut cur_end: u64 = 0;
        let mut in_region = false;

        'outer: for pml4i in 0..256usize {
            let pml4e = pml4.add(pml4i).read_volatile();
            if pml4e & 1 == 0 {
                // PAGE_PRESENT
                if in_region {
                    regions.push((cur_start, cur_end, cur_flags));
                    in_region = false;
                    if regions.len() >= max_regions {
                        break 'outer;
                    }
                }
                continue;
            }

            // PDPT entries
            let pdpt_base = 0xFFFF_FF7F_BFC0_0000u64 + (pml4i as u64) * 0x1000;
            let pdpt = pdpt_base as *const u64;

            for pdpti in 0..512usize {
                let pdpte = pdpt.add(pdpti).read_volatile();
                if pdpte & 1 == 0 {
                    if in_region {
                        regions.push((cur_start, cur_end, cur_flags));
                        in_region = false;
                        if regions.len() >= max_regions {
                            break 'outer;
                        }
                    }
                    continue;
                }

                // PD entries
                let pd_base =
                    0xFFFF_FF7F_8000_0000u64 + (pml4i as u64) * 0x20_0000 + (pdpti as u64) * 0x1000;
                let pd = pd_base as *const u64;

                for pdi in 0..512usize {
                    let pde = pd.add(pdi).read_volatile();
                    if pde & 1 == 0 {
                        if in_region {
                            regions.push((cur_start, cur_end, cur_flags));
                            in_region = false;
                            if regions.len() >= max_regions {
                                break 'outer;
                            }
                        }
                        continue;
                    }

                    // Check for 2 MiB huge page (PS bit)
                    if pde & 0x80 != 0 {
                        let page_start =
                            ((pml4i as u64) << 39) | ((pdpti as u64) << 30) | ((pdi as u64) << 21);
                        let page_end = page_start + 0x20_0000; // 2 MiB
                        let page_flags = pde & 0x8000_0000_0000_001F; // P|RW|US|PWT|PCD + NX

                        if in_region && page_flags == cur_flags && page_start == cur_end {
                            cur_end = page_end;
                        } else {
                            if in_region {
                                regions.push((cur_start, cur_end, cur_flags));
                                if regions.len() >= max_regions {
                                    break 'outer;
                                }
                            }
                            cur_start = page_start;
                            cur_end = page_end;
                            cur_flags = page_flags;
                            in_region = true;
                        }
                        continue;
                    }

                    // PT entries
                    let pt_base = 0xFFFF_FF00_0000_0000u64
                        + (pml4i as u64) * 0x4000_0000
                        + (pdpti as u64) * 0x20_0000
                        + (pdi as u64) * 0x1000;
                    let pt = pt_base as *const u64;

                    for pti in 0..512usize {
                        let pte = pt.add(pti).read_volatile();
                        if pte & 1 == 0 {
                            if in_region {
                                regions.push((cur_start, cur_end, cur_flags));
                                in_region = false;
                                if regions.len() >= max_regions {
                                    break 'outer;
                                }
                            }
                            continue;
                        }

                        let page_start = ((pml4i as u64) << 39)
                            | ((pdpti as u64) << 30)
                            | ((pdi as u64) << 21)
                            | ((pti as u64) << 12);
                        let page_end = page_start + 0x1000; // 4 KiB
                        let page_flags = pte & 0x8000_0000_0000_001F;

                        if in_region && page_flags == cur_flags && page_start == cur_end {
                            cur_end = page_end;
                        } else {
                            if in_region {
                                regions.push((cur_start, cur_end, cur_flags));
                                if regions.len() >= max_regions {
                                    break 'outer;
                                }
                            }
                            cur_start = page_start;
                            cur_end = page_end;
                            cur_flags = page_flags;
                            in_region = true;
                        }
                    }
                }
            }
        }

        if in_region && regions.len() < max_regions {
            regions.push((cur_start, cur_end, cur_flags));
        }

        crate::arch::hal::switch_page_table(old_cr3);
        crate::arch::hal::restore_interrupt_state(rflags);
    }

    #[cfg(target_arch = "aarch64")]
    {
        // TODO: implement ARM64 page table walking for debug memory map.
        // For now return empty regions.
        let _ = target_cr3;
    }
}
