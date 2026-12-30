//! User program loader: reads ELF or flat binaries from the filesystem, creates an
//! isolated per-process PML4, maps code/stack/DLL pages, and spawns a kernel
//! trampoline thread that transitions to Ring 3 via `iretq`.

use crate::memory::address::VirtAddr;
use crate::memory::physical;
use crate::memory::user_vmap::{
    ASLR_MMAP_MAX_PAGES as VMAP_ASLR_MMAP_MAX_PAGES,
    ASLR_STACK_MAX_PAGES as VMAP_ASLR_STACK_MAX_PAGES, MMAP_BASE,
    PROGRAM_LOAD_ADDR as VMAP_PROGRAM_LOAD_ADDR,
    SIGRETURN_TRAMPOLINE_ADDR as VMAP_SIGRETURN_TRAMPOLINE_ADDR,
    USER_STACK_PAGES as VMAP_USER_STACK_PAGES, USER_STACK_TOP as VMAP_USER_STACK_TOP,
};
use crate::memory::virtual_mem;
use crate::sync::spinlock::Spinlock;

mod root;
pub(crate) use root::{load_as_root, load_command};
use root::Account;
mod anyos;
mod elf;
mod flat;
#[cfg(feature = "kunit")]
pub(crate) use flat::{is_program as is_flat_program, Parts};
mod image;
mod linux;
mod macos;
pub(crate) use macos::{spawn_mac, MXE_HOST};
#[cfg(all(target_arch = "x86_64", feature = "kunit"))]
pub(crate) use macos::test_mac_program;
mod windows;
#[cfg(target_arch = "x86_64")]
pub(crate) use windows::{
    inspection_image as windows_inspection_image, inspection_layout as windows_inspection_layout, inspection_image_size as windows_inspection_image_size,
};
#[cfg(target_arch = "x86_64")]
pub(crate) use windows::{contract_host, contract_library, foreign_library, load_plugin as load_windows_plugin, load_plugin32 as load_windows_plugin32, plugin_dependency32 as windows_plugin_dependency32};
#[cfg(target_arch = "x86_64")]
pub(crate) use windows::{args::CommandLine, load_and_run_with_args_x86_64 as load_windows_child};
#[cfg(target_arch = "x86_64")]
/// A new process would exceed the process limit of a job.
pub(crate) const JOB_FULL: &str = "wxe: job is full";
#[cfg(target_arch = "x86_64")]
pub(crate) use windows::shared::{forget as forget_image, reclaim as reclaim_images};
#[cfg(feature = "kunit")]
pub(crate) use windows::gaps::test as test_image_gaps;
pub(crate) use windows::temp as windows_temp;
#[cfg(target_arch = "x86_64")]
pub(crate) use windows::approval as windows_approval;
pub(crate) use windows::profile_environment as windows_profile_environment;
pub(crate) use windows::own_profile as windows_own_profile;
#[cfg(target_arch = "x86_64")]
pub(crate) use windows::service_environment;
pub(crate) use windows::split_command_line as split_windows_command_line;

pub use anyos::exec_current_process;
pub use linux::exec_current_linux_process;
pub use image::LinuxImage;

/// Default load address for flat binaries.
/// ELF binaries use their own vaddr from program headers.
const PROGRAM_LOAD_ADDR: u64 = VMAP_PROGRAM_LOAD_ADDR;

/// User stack is allocated below this address.  Stack grows downward.
const USER_STACK_TOP: u64 = VMAP_USER_STACK_TOP;

/// Fixed virtual address for the per-process signal return trampoline page.
pub const SIGRETURN_TRAMPOLINE_ADDR: u64 = VMAP_SIGRETURN_TRAMPOLINE_ADDR;

/// Number of pages for the user stack (8 MiB = 2048 pages).
const USER_STACK_PAGES: u64 = VMAP_USER_STACK_PAGES;

const PAGE_SIZE: u64 = 4096;
const PAGE_WRITABLE: u64 = 0x02;
const PAGE_USER: u64 = 0x04;

/// ELF program header flag: segment is executable.
const PF_X: u32 = 1;
/// ELF program header flag: segment is writable.
const PF_W: u32 = 2;

/// Maximum random page offset applied to the stack top (ASLR).
const ASLR_STACK_MAX_PAGES: u32 = VMAP_ASLR_STACK_MAX_PAGES;

/// Maximum random page offset applied to the mmap base (ASLR).
pub const ASLR_MMAP_MAX_PAGES: u32 = VMAP_ASLR_MMAP_MAX_PAGES;

#[cfg(target_arch = "x86_64")]
fn install_sigreturn_trampoline(
    pd_phys: crate::memory::address::PhysAddr,
) -> Result<u32, &'static str> {
    let mapped = virtual_mem::map_pages_range_in_pd(
        pd_phys,
        VirtAddr::new(SIGRETURN_TRAMPOLINE_ADDR),
        1,
        PAGE_USER | PAGE_WRITABLE,
        true,
    )?;

    unsafe {
        let saved_flags: u64;
        core::arch::asm!("pushfq; pop {}", out(reg) saved_flags, options(nomem));
        core::arch::asm!("cli", options(nostack));
        let old_pt = virtual_mem::current_cr3();
        core::arch::asm!("mov cr3, {}", in(reg) pd_phys.as_u64());

        let tramp = SIGRETURN_TRAMPOLINE_ADDR as *mut u8;
        // mov eax, 246 (SYS_SIGRETURN)
        tramp.offset(0).write_volatile(0xB8);
        tramp.offset(1).write_volatile(246);
        tramp.offset(2).write_volatile(0x00);
        tramp.offset(3).write_volatile(0x00);
        tramp.offset(4).write_volatile(0x00);
        // syscall
        tramp.offset(5).write_volatile(0x0F);
        tramp.offset(6).write_volatile(0x05);
        // nop (padding)
        tramp.offset(7).write_volatile(0x90);

        core::arch::asm!("mov cr3, {}", in(reg) old_pt);
        core::arch::asm!("push {}; popfq", in(reg) saved_flags);
    }

    if !virtual_mem::set_page_flags_in_pd(
        pd_phys,
        VirtAddr::new(SIGRETURN_TRAMPOLINE_ADDR),
        PAGE_USER,
    ) {
        return Err("Failed to protect signal trampoline page");
    }

    Ok(mapped)
}

#[cfg(not(target_arch = "x86_64"))]
fn install_sigreturn_trampoline(
    _pd_phys: crate::memory::address::PhysAddr,
) -> Result<u32, &'static str> {
    Ok(0)
}

#[cfg(target_arch = "aarch64")]
unsafe fn sync_user_text_range_for_exec(start: u64, len: usize) {
    if len == 0 {
        return;
    }

    let ctr_el0: u64;
    core::arch::asm!("mrs {}, ctr_el0", out(reg) ctr_el0, options(nomem, nostack));

    let dline = 4usize << ((ctr_el0 >> 16) & 0xF);
    let iline = 4usize << (ctr_el0 & 0xF);
    let dline = dline.max(16);
    let iline = iline.max(16);

    let start = start as usize;
    let end = start.saturating_add(len);
    let dstart = start & !(dline - 1);
    let istart = start & !(iline - 1);

    let mut addr = dstart;
    while addr < end {
        core::arch::asm!("dc cvau, {}", in(reg) addr, options(nostack, preserves_flags));
        addr += dline;
    }
    core::arch::asm!("dsb ish", options(nomem, nostack));

    let mut addr = istart;
    while addr < end {
        core::arch::asm!("ic ivau, {}", in(reg) addr, options(nostack, preserves_flags));
        addr += iline;
    }
    core::arch::asm!("dsb ish", options(nomem, nostack));
    core::arch::asm!("isb", options(nomem, nostack));
}

/// Generate a random page offset in `[0, max_pages)` using hardware RNG
/// with a counter-based fallback.
///
/// Returns a page count (multiply by PAGE_SIZE to get a byte offset).
pub fn random_page_offset(max_pages: u32) -> u32 {
    if max_pages == 0 {
        return 0;
    }
    let entropy: u64 = hw_entropy().unwrap_or_else(counter_entropy);
    (entropy % max_pages as u64) as u32
}

/// Try to get hardware entropy (RDRAND on x86, RNDR on ARM64).
fn hw_entropy() -> Option<u64> {
    #[cfg(target_arch = "x86_64")]
    {
        if !crate::arch::x86::cpuid::features().rdrand {
            return None;
        }
        let raw: u64;
        let ok: u8;
        unsafe {
            core::arch::asm!(
                "rdrand {val}",
                "setc {ok}",
                val = out(reg) raw,
                ok  = out(reg_byte) ok,
                options(nostack, nomem),
            );
        }
        if ok != 0 {
            Some(raw)
        } else {
            None
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        if !crate::arch::arm64::cpu_features::HAS_RNG.load(core::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let val: u64;
        unsafe {
            // RNDR: random number; returns 0 on failure (FEAT_RNG required)
            core::arch::asm!("mrs {}, s3_3_c2_c4_0", out(reg) val, options(nomem, nostack));
        }
        if val != 0 {
            Some(val)
        } else {
            None
        }
    }
}

/// Counter-based entropy fallback (TSC on x86, CNTPCT on ARM64).
fn counter_entropy() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        let lo: u32;
        let hi: u32;
        unsafe {
            core::arch::asm!("rdtsc", out("eax") lo, out("edx") hi, options(nostack, nomem));
        }
        let tsc = ((hi as u64) << 32) | (lo as u64);
        tsc ^ (tsc >> 17) ^ (tsc << 31)
    }
    #[cfg(target_arch = "aarch64")]
    {
        let cnt: u64;
        unsafe {
            core::arch::asm!("mrs {}, cntpct_el0", out(reg) cnt, options(nomem, nostack));
        }
        cnt ^ (cnt >> 17) ^ (cnt << 31)
    }
}

/// Max concurrent pending programs (no heap allocation needed).
///
/// This must comfortably exceed bursty thread/process creation patterns such as
/// kstress, browser worker fan-out, and parallel child spawns at boot.
const MAX_PENDING_PROGRAMS: usize = 256;
const PENDING_LOOKUP_SPIN_LIMIT: usize = 65536;

/// Slot holding the entry point and stack pointer for a newly spawned user thread.
///
/// The trampoline thread looks up its TID in this table to learn where to jump
/// after the context switch into the new address space.
#[derive(Clone, Copy)]
struct PendingSlot {
    tid: u32,
    entry: u64,
    user_stack: u64,
    user_lr: u64,
    used: bool,
}

impl PendingSlot {
    const fn empty() -> Self {
        PendingSlot {
            tid: 0,
            entry: 0,
            user_stack: 0,
            user_lr: 0,
            used: false,
        }
    }
}

static PENDING_PROGRAMS: Spinlock<[PendingSlot; MAX_PENDING_PROGRAMS]> =
    Spinlock::new([PendingSlot::empty(); MAX_PENDING_PROGRAMS]);

fn try_store_pending_program(tid: u32, entry: u64, user_stack: u64, user_lr: u64) -> bool {
    let mut slots = PENDING_PROGRAMS.lock();
    let Some(slot) = slots.iter_mut().find(|s| !s.used) else {
        return false;
    };
    slot.tid = tid;
    slot.entry = entry;
    slot.user_stack = user_stack;
    slot.user_lr = user_lr;
    slot.used = true;
    true
}

fn take_pending_program(tid: u32, trampoline_name: &str) -> (u64, u64, u64) {
    let mut spins = 0usize;
    loop {
        {
            let mut slots = PENDING_PROGRAMS.lock();
            if let Some(slot) = slots.iter_mut().find(|s| s.used && s.tid == tid) {
                let e = slot.entry;
                let s = slot.user_stack;
                let lr = slot.user_lr;
                slot.used = false;
                return (e, s, lr);
            }

            if spins >= PENDING_LOOKUP_SPIN_LIMIT {
                let used = slots.iter().filter(|s| s.used).count();
                crate::serial_println!(
                    "[loader] {}: no pending slot for tid={} after {} spins (used_slots={})",
                    trampoline_name,
                    tid,
                    spins,
                    used,
                );
                for slot in slots.iter().filter(|s| s.used).take(8) {
                    crate::serial_println!(
                        "[loader]   pending tid={} entry={:#x} stack={:#x}",
                        slot.tid,
                        slot.entry,
                        slot.user_stack,
                    );
                }
                drop(slots);
                crate::serial_println!(
                    "[loader] terminating tid={} after missing pending-program slot ({})",
                    tid,
                    trampoline_name,
                );
                crate::task::scheduler::kill_thread(tid);
                loop {
                    crate::task::scheduler::schedule();
                }
            }
        }

        spins += 1;
        if (spins & 0xFF) == 0 {
            crate::task::scheduler::schedule();
        } else {
            core::hint::spin_loop();
        }
    }
}

// =========================================================================
// fork() child state — saved parent registers for child to resume from
// =========================================================================
//
// The fork mechanism uses architecture-specific register state and return
// paths (IRETQ on x86_64, ERET on AArch64).

/// User-mode register state saved by fork() for the child process.
/// The child's trampoline restores these via IRETQ (x86_64) or ERET (AArch64),
/// with the return register set to 0.
#[cfg(target_arch = "x86_64")]
#[repr(C)]
pub struct ForkChildRegs {
    pub rbx: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rsi: u64,
    pub rdi: u64,
    pub rbp: u64,
    pub r8: u64,
    pub r9: u64,
    pub r10: u64,
    pub r11: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
    // IRETQ frame
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
    pub fs_base: u64,
    pub child_tidptr: u64,
}

/// User-mode register state saved by fork() for the child process on AArch64.
#[cfg(target_arch = "aarch64")]
#[repr(C)]
pub struct ForkChildRegs {
    pub x: [u64; 31],
    pub sp_el0: u64,
    pub elr_el1: u64,
    pub spsr_el1: u64,
    pub tpidr_el0: u64,
}

/// Resume the child's saved user frame with the fork result set to zero.
pub extern "C" fn fork_child_trampoline() {
    use crate::task::scheduler;

    #[cfg(target_arch = "x86_64")]
    scheduler::stop_retired_user_thread();

    let Some((tid, regs)) = scheduler::take_current_fork() else {
        // A remote exit can win before this CPU reaches the trampoline.
        // Leave cleanup to its owner if the child has already been killed.
        #[cfg(target_arch = "x86_64")]
        scheduler::stop_retired_user_thread();
        let tid = scheduler::current_tid();
        if scheduler::thread_exists(tid) {
            crate::serial_println!("[loader] missing fork frame for tid={}", tid);
            scheduler::kill_thread(tid);
        }
        loop {
            scheduler::schedule();
        }
    };

    #[cfg(target_arch = "x86_64")]
    {
        if regs.child_tidptr != 0 {
            unsafe {
                (regs.child_tidptr as *mut u32).write_unaligned(scheduler::linux_pid_visible(tid));
            }
        }

        crate::serial_verbose_println!(
            "lxe fork-child: tid={} returning rax=0 rip={:#x} rsp={:#x} fs_base={:#x} child_tidptr={:#x}",
            tid,
            regs.rip,
            regs.rsp,
            regs.fs_base,
            regs.child_tidptr
        );

        scheduler::stop_retired_user_thread();
        unsafe {
            fork_return_to_user(&regs);
        }
    }

    #[cfg(target_arch = "aarch64")]
    unsafe {
        arm64_fork_return_to_user(&regs);
    }
}

/// Restore all user-mode registers from a ForkChildRegs struct and IRETQ.
/// Sets RAX=0 (fork child return value). Never returns.
///
/// CRITICAL: Never hardcode register names (ax, rax, etc.) in asm! blocks when
/// `in(reg)` operands exist — LLVM may allocate the same register, causing
/// silent corruption of the pointer operand.
#[cfg(target_arch = "x86_64")]
unsafe fn fork_return_to_user(regs: *const ForkChildRegs) -> ! {
    crate::arch::x86::syscall_msr::ensure_gs_is_kernel_for_ring3();
    crate::arch::x86::syscall_msr::debug_assert_gs_is_kernel();
    // The scheduler already installed this child's per-CPU i386 descriptor.
    // Load it only after saving the kernel GS base for the next SWAPGS.
    let gs_base = crate::task::scheduler::current_thread_user_gs_base();
    let gs = if (*regs).cs == 0x1b && gs_base != 0 {
        (crate::arch::x86::gdt::TLS_INDEX << 3 | 3) as u16
    } else {
        0x23
    };
    core::arch::asm!(
        "cli",
        // Set data segments for user mode. Do not load GS yet: in long mode
        // `mov gs, ...` can replace GS.base with the descriptor base (0),
        // and prepare_gs_for_ring3_asm!() must still see GS.base=PERCPU.
        "mov ax, 0x23",
        "mov ds, ax",
        "mov es, ax",
        "mov fs, ax",
        // Build IRETQ frame from struct (field offsets in ForkChildRegs):
        // rbx=0, rcx=8, rdx=16, rsi=24, rdi=32, rbp=40,
        // r8=48, r9=56, r10=64, r11=72, r12=80, r13=88, r14=96, r15=104,
        // rip=112, cs=120, rflags=128, rsp=136, ss=144, fs_base=152
        "push qword ptr [r15 + 144]",   // SS
        "push qword ptr [r15 + 136]",   // RSP
        "push qword ptr [r15 + 128]",   // RFLAGS
        "or qword ptr [rsp], 0x200",    // Ensure IF set (no hardcoded reg)
        "push qword ptr [r15 + 120]",   // CS
        "push qword ptr [r15 + 112]",   // RIP
        // Preserve PERCPU invariant across ring 3 transition.
        crate::prepare_gs_for_ring3_asm!(),
        "mov gs, r14w",
        // Loading the selector cleared the base a 64-bit program chose.
        "mov ecx, 0xC0000101",
        "mov eax, r13d",
        "mov rdx, r13",
        "shr rdx, 32",
        "wrmsr",
        // Linux TLS lives behind FS.base. Loading the FS selector above may
        // reset the hidden base on some CPUs, so restore the inherited value
        // explicitly before returning to userspace.
        "mov ecx, 0xC0000100",
        "mov rax, [r15 + 152]",
        "mov rdx, rax",
        "shr rdx, 32",
        "wrmsr",
        // Restore GPRs after prepare_gs_for_ring3_asm!(), which clobbers
        // RAX/RCX/RDX. r15 keeps the frame pointer until its own restore.
        "mov r14, [r15 + 96]",
        "mov r13, [r15 + 88]",
        "mov r12, [r15 + 80]",
        "mov r11, [r15 + 72]",
        "mov r10, [r15 + 64]",
        "mov r9,  [r15 + 56]",
        "mov r8,  [r15 + 48]",
        "mov rbp, [r15 + 40]",
        "mov rdi, [r15 + 32]",
        "mov rsi, [r15 + 24]",
        "mov rdx, [r15 + 16]",
        "mov rcx, [r15 + 8]",
        "mov rbx, [r15]",
        "mov r15, [r15 + 104]",
        "xor eax, eax",             // RAX = 0 (fork child return value)
        "iretq",
        in("r13") gs_base,
        in("r14") gs,
        in("r15") regs,
        options(noreturn)
    );
}

#[cfg(target_arch = "aarch64")]
extern "C" {
    fn arm64_fork_return_to_user(regs: *const ForkChildRegs) -> !;
}

// =========================================================================
// ELF structures
// =========================================================================

const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
const PT_LOAD: u32 = 1;
/// ELF class constants (EI_CLASS byte at offset 4).
const ELFCLASS32: u8 = 1;
const ELFCLASS64: u8 = 2;

/// ELF64 file header layout (64 bytes, packed to match on-disk format).
#[repr(C, packed)]
struct Elf64Header {
    e_ident: [u8; 16],
    e_type: u16,
    e_machine: u16,
    e_version: u32,
    e_entry: u64,
    e_phoff: u64,
    e_shoff: u64,
    e_flags: u32,
    e_ehsize: u16,
    e_phentsize: u16,
    e_phnum: u16,
    e_shentsize: u16,
    e_shnum: u16,
    e_shstrndx: u16,
}

/// ELF64 program header layout (56 bytes, packed to match on-disk format).
#[repr(C, packed)]
struct Elf64Phdr {
    p_type: u32,
    p_flags: u32,
    p_offset: u64,
    p_vaddr: u64,
    p_paddr: u64,
    p_filesz: u64,
    p_memsz: u64,
    p_align: u64,
}

/// Result of loading an ELF: entry point and brk address.
struct ElfLoadResult {
    entry: u64,
    brk: u64,
    /// Total user pages mapped (code + data + BSS segments).
    pages_mapped: u32,
}

/// Load an ELF64 binary into a user PML4.
/// Returns the entry point and the brk (end of last segment, page-aligned).
fn load_elf64(
    data: &[u8],
    pd_phys: crate::memory::address::PhysAddr,
    min_user_vaddr: u64,
    load_bias: u64,
) -> Result<ElfLoadResult, &'static str> {
    load_elf_from(data, None, pd_phys, min_user_vaddr, load_bias)
}

fn load_elf_from(
    data: &[u8],
    image: Option<&LinuxImage>,
    pd_phys: crate::memory::address::PhysAddr,
    min_user_vaddr: u64,
    load_bias: u64,
) -> Result<ElfLoadResult, &'static str> {
    let layout = elf::Layout::parse(data)?;
    if layout.i386 && image.is_none() {
        return Err("ELF32 requires the Linux ABI");
    }
    let entry = layout.entry;
    let ph_off = layout.offset;
    let ph_num = layout.count;
    let table_size = layout.table_size();
    let table = match image {
        Some(file) => file.program_headers(ph_off, table_size)?,
        None => data.get(ph_off..).and_then(|bytes| bytes.get(..table_size))
            .ok_or("Invalid ELF64 program header table")?,
    };
    let file_size = image.map_or(data.len() as u64, |file| file.size);
    let mut max_vaddr_end: u64 = 0;
    let limit = if layout.i386 {
        // Keep executable, heap, mmap arena, interpreter and stack disjoint.
        if load_bias == linux::I386_INTERP_BASE {
            linux::I386_INTERP_BASE + 0x0800_0000
        } else {
            crate::memory::user_vmap::HEAP_LIMIT
        }
    } else {
        0x0000_8000_0000_0000
    };
    let mut total_pages: u32 = 0;
    // Electron starts a dozen processes from one 220 MiB program. Share the
    // whole file pages between them instead of copying the file each time.
    #[cfg(target_arch = "x86_64")]
    let page_tag = image
        .filter(|_| whole_pages_disjoint(layout.segments(table)))
        .and_then(|file| file.page_tag());
    #[cfg(target_arch = "x86_64")]
    let sharing = page_tag.is_some();
    #[cfg(not(target_arch = "x86_64"))]
    let sharing = false;

    // Iterate program headers and load PT_LOAD segments
    for phdr in layout.segments(table) {

        if phdr.p_type != PT_LOAD {
            continue;
        }

        let vaddr = phdr.p_vaddr;
        let effective_vaddr = vaddr
            .checked_add(load_bias)
            .ok_or("ELF64 segment load bias overflow")?;
        let memsz = phdr.p_memsz;
        if phdr.p_filesz > memsz || (phdr.p_filesz != 0 && phdr.p_offset
            .checked_add(phdr.p_filesz).is_none_or(|end| end > file_size)) {
            return Err("Invalid ELF64 segment file size");
        }

        if memsz == 0 {
            continue;
        }

        // Validate: vaddr must be in user space (lower canonical half)
        if effective_vaddr >= 0x0000_8000_0000_0000 {
            return Err("ELF64 segment in kernel space");
        }

        // Validate: vaddr must be above the kernel identity-mapped region.
        // The kernel identity-maps the first 128 MiB (0x0 - 0x08000000) of
        // physical memory. User programs link at 0x08000000 (stdlib/link.ld).
        // If a broken binary has segments below this boundary, loading it
        // would write to physical addresses used by kernel data structures
        // (via the identity mapping), causing silent memory corruption and
        // spinlock deadlocks. Reject early with a clear error.
        if effective_vaddr < min_user_vaddr {
            return Err("ELF64 segment below ABI minimum user address");
        }

        // Allocate pages for this segment
        let page_start = effective_vaddr & !0xFFF;
        let seg_total = match effective_vaddr
            .checked_add(memsz)
            .and_then(|v| v.checked_add(PAGE_SIZE - 1))
        {
            Some(v) => v,
            None => return Err("ELF64 segment vaddr+memsz overflow"),
        };
        let page_end = seg_total & !0xFFF;
        if page_end > limit {
            return Err("ELF64 segment extends beyond user space");
        }
        let num_pages = (page_end - page_start) / PAGE_SIZE;
        // This loader backs every PT_LOAD page eagerly. A single segment
        // larger than all usable RAM can never fit, even after reclaim. Fail
        // before consuming the machine's free frames in a doomed exec.
        if num_pages > physical::total_frames() as u64 {
            return Err("ELF64 out of memory");
        }

        // Derive PTE flags from ELF p_flags:
        //   PF_W set              → data/bss: writable + non-executable
        //   PF_X set, no PF_W    → code: executable, read-only
        //   PF_X | PF_W (rare)   → RWX (e.g. JIT buffers): writable, executable
        let seg_flags = phdr.p_flags;
        let is_writable = (seg_flags & PF_W) != 0;
        let is_exec = (seg_flags & PF_X) != 0;
        let pte_flags: u64 = PAGE_USER
            | if is_writable { PAGE_WRITABLE } else { 0 }
            | if !is_exec {
                virtual_mem::page_nx_flag()
            } else {
                0
            };

        #[cfg(target_arch = "x86_64")]
        {
            // Whole file pages follow below, straight from the file.
            let (first, last) = whole_file_pages(&phdr, sharing);
            let (first, last) = (first + load_bias, last + load_bias);
            let private = if first < last {
                [(page_start, first), (last, page_end)]
            } else {
                [(page_start, page_end), (0, 0)]
            };
            for (start, end) in private {
                total_pages += virtual_mem::map_elf_pages_in_pd(
                    pd_phys, VirtAddr::new(start), (end - start) / PAGE_SIZE, pte_flags | PAGE_WRITABLE,
                )?;
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        for p in 0..num_pages {
            let page_virt = VirtAddr::new(page_start + p * PAGE_SIZE);
            if !virtual_mem::is_mapped_in_pd(pd_phys, page_virt) {
                let phys = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)
                    .ok_or("Failed to allocate frame for ELF64 segment")?;
                let load_flags = pte_flags | PAGE_WRITABLE;
                // Two PT_LOAD segments can share part of a page. Clear each
                // frame exactly once, before copying any file-backed bytes.
                if !virtual_mem::zero_frame(phys)
                    || !virtual_mem::map_page_in_pd(pd_phys, page_virt, phys, load_flags)
                {
                    physical::free_frame(phys);
                    return Err("Failed to map frame for ELF64 segment");
                }
                total_pages += 1;
            }
        }

        let seg_end = match effective_vaddr.checked_add(memsz) {
            Some(v) => v,
            None => return Err("ELF64 segment vaddr+memsz overflow"),
        };
        if seg_end > max_vaddr_end {
            max_vaddr_end = seg_end;
        }
    }

    // Keep the original address space active during VFS reads. The short
    // foreign-PD copy below never allocates, performs I/O or sleeps.
    const CHUNK: usize = 256 * 1024;
    let mut scratch = if let Some(file) = image {
        image::buffer(file.size.min(CHUNK as u64) as usize)?
    } else {
        alloc::vec::Vec::new()
    };
    for ph in layout.segments(table) {
        if ph.p_type != PT_LOAD || ph.p_memsz == 0 {
            continue;
        }
        // Segment address and file bounds were validated before mapping.
        let start = ph.p_vaddr + load_bias;
        let (first, last) = whole_file_pages(&ph, sharing);
        let mut copied = 0;
        while copied < ph.p_filesz {
            let at = ph.p_offset + copied;
            let mut n = (ph.p_filesz - copied).min(CHUNK as u64) as usize;
            let vaddr = ph.p_vaddr + copied;
            if vaddr < first {
                n = n.min((first - vaddr) as usize);
            }
            #[cfg(target_arch = "x86_64")]
            if let (Some(file), Some(tag), true) = (image, &page_tag, vaddr >= first && vaddr < last) {
                n = n.min((last - vaddr) as usize) & !0xFFF;
                file.read_exact(at, &mut scratch[..n])?;
                let prot = (ph.p_flags & PF_W) as u64 | if ph.p_flags & PF_X != 0 { 4 } else { 0 };
                let pages = (n as u64 / PAGE_SIZE) as u32;
                let mut frames = physical::UserFrames::new(pages as u64);
                if !virtual_mem::file_cow::map_image(
                    pd_phys, start + copied, prot, |page| tag(at + page * PAGE_SIZE),
                    &scratch[..n], &mut frames,
                ) {
                    return Err("Failed to allocate frame for ELF64 segment");
                }
                total_pages += pages;
                copied += n as u64;
                continue;
            }
            let bytes = if let Some(file) = image {
                file.read_exact(at, &mut scratch[..n])?;
                &scratch[..n]
            } else {
                &data[at as usize..at as usize + n]
            };
            // SAFETY: all destination pages are writable in this private
            // page directory and the source is backed by the kernel heap.
            unsafe { copy_elf_chunk(pd_phys, start + copied, bytes, ph.p_flags) };
            copied += n as u64;
        }
    }

    // Restore the caller's page table and interrupt state before any
    // fallible protection changes. PT_LOAD entries are ordered by virtual
    // address. On shared boundaries both segments must remain accessible.
    #[cfg(target_arch = "x86_64")]
    {
        let mut last_page = None;
        let mut last_flags = 0;
        for phdr in layout.segments(table) {
            if phdr.p_type != PT_LOAD || phdr.p_memsz == 0 { continue; }
            let start = phdr.p_vaddr + load_bias;
            let end = (start + phdr.p_memsz + PAGE_SIZE - 1) & !0xFFF;
            let mut page = start & !0xFFF;
            while page < end {
                // Only the first page can share the previous segment's
                // permissions. Protect the rest in one range operation.
                let shared = last_page == Some(page);
                let flags = phdr.p_flags | if shared { last_flags } else { 0 };
                let (first, last) = whole_file_pages(&phdr, sharing);
                let (first, last) = (first + load_bias, last + load_bias);
                if first < last && page == first {
                    // Shared pages already carry their final protection.
                    // They never coincide with a page of another segment.
                    last_page = Some(last - PAGE_SIZE);
                    last_flags = phdr.p_flags;
                    page = last;
                    continue;
                }
                let next = if shared { page + PAGE_SIZE }
                    else if first < last && page < first { first }
                    else { end };
                let final_flags = PAGE_USER
                    | if flags & PF_W != 0 { PAGE_WRITABLE } else { 0 }
                    | if flags & PF_X == 0 { virtual_mem::page_nx_flag() } else { 0 };
                if !virtual_mem::set_range_flags_in_pd(
                    pd_phys, VirtAddr::new(page), (next - page) / PAGE_SIZE, final_flags,
                ) {
                    return Err("Failed to protect ELF64 segment page");
                }
                last_page = Some(next - PAGE_SIZE);
                last_flags = flags;
                page = next;
            }
        }
    }

    let brk = (max_vaddr_end + PAGE_SIZE - 1) & !0xFFF;

    // Validate entry point: must be above identity-map boundary
    let entry = entry
        .checked_add(load_bias)
        .ok_or("ELF64 entry point load bias overflow")?;
    if entry < min_user_vaddr || entry >= limit {
        return Err("ELF64 entry point outside valid user address range");
    }
    if !virtual_mem::is_mapped_in_pd(pd_phys, VirtAddr::new(entry & !0xFFF)) {
        crate::serial_verbose_println!(
            "ELF64 loader: entry page not mapped entry={:#x} load_bias={:#x} phnum={} brk={:#x}",
            entry,
            load_bias,
            ph_num,
            brk
        );
        return Err("ELF64 entry point page is not mapped");
    }

    Ok(ElfLoadResult {
        entry,
        brk,
        pages_mapped: total_pages,
    })
}

/// Unbiased addresses of the pages filled completely by file contents, or
/// an empty range if they cannot be shared with other processes.
fn whole_file_pages(ph: &Elf64Phdr, sharing: bool) -> (u64, u64) {
    if !sharing || (ph.p_vaddr ^ ph.p_offset) & 0xFFF != 0 {
        return (0, 0);
    }
    let first = (ph.p_vaddr + 0xFFF) & !0xFFF;
    let last = (ph.p_vaddr + ph.p_filesz) & !0xFFF;
    if first < last { (first, last) } else { (0, 0) }
}

/// Segments may only meet in a partially filled boundary page. Damaged or
/// unusual files with real overlaps keep using private copies.
#[cfg(target_arch = "x86_64")]
fn whole_pages_disjoint(segments: impl Iterator<Item = Elf64Phdr>) -> bool {
    let mut end = 0u64;
    for ph in segments {
        if ph.p_type != PT_LOAD || ph.p_memsz == 0 {
            continue;
        }
        let Some(next) = ph.p_vaddr.checked_add(ph.p_memsz) else { return false };
        if ph.p_filesz > ph.p_memsz || ph.p_vaddr < end || next > 1 << 47 {
            return false;
        }
        end = next;
    }
    true
}

/// Copy only while using the foreign page table. The caller must guarantee
/// that the range was mapped writable and that the source is kernel-local.
unsafe fn copy_elf_chunk(
    pd_phys: crate::memory::address::PhysAddr,
    vaddr: u64,
    bytes: &[u8],
    _flags: u32,
) {
    unsafe {
        #[cfg(target_arch = "x86_64")]
        let saved_flags: u64;
        #[cfg(target_arch = "x86_64")]
        {
            core::arch::asm!("pushfq; pop {}", out(reg) saved_flags, options(nomem));
            core::arch::asm!("cli", options(nostack));
        }
        #[cfg(target_arch = "aarch64")]
        let saved_daif: u64;
        #[cfg(target_arch = "aarch64")]
        {
            core::arch::asm!("mrs {}, daif", out(reg) saved_daif, options(nomem, nostack));
            core::arch::asm!("msr daifset, #0xf", options(nomem, nostack));
        }
        let old_pt = virtual_mem::current_cr3();
        #[cfg(target_arch = "x86_64")]
        core::arch::asm!("mov cr3, {}", in(reg) pd_phys.as_u64());
        #[cfg(target_arch = "aarch64")]
        {
            core::arch::asm!("msr ttbr0_el1, {}", in(reg) pd_phys.as_u64(), options(nomem, nostack));
            core::arch::asm!("isb", options(nomem, nostack));
        }

        core::ptr::copy_nonoverlapping(bytes.as_ptr(), vaddr as *mut u8, bytes.len());
        #[cfg(target_arch = "aarch64")]
        if _flags & PF_X != 0 {
            sync_user_text_range_for_exec(vaddr, bytes.len());
        }

        #[cfg(target_arch = "x86_64")]
        {
            core::arch::asm!("mov cr3, {}", in(reg) old_pt);
            core::arch::asm!("push {}; popfq", in(reg) saved_flags);
        }
        #[cfg(target_arch = "aarch64")]
        {
            core::arch::asm!("msr ttbr0_el1, {}", in(reg) old_pt, options(nomem, nostack));
            core::arch::asm!("isb", options(nomem, nostack));
            core::arch::asm!("msr daif, {}", in(reg) saved_daif, options(nomem, nostack));
        }
    }
}

/// Check if data starts with ELF magic bytes.
fn is_elf(data: &[u8]) -> bool {
    data.len() >= 4 && data[0..4] == ELF_MAGIC
}

/// Return the ELF class (1=ELF32, 2=ELF64) or 0 if not an ELF.
fn elf_class(data: &[u8]) -> u8 {
    if data.len() >= 5 && data[0..4] == ELF_MAGIC {
        data[4]
    } else {
        0
    }
}

// =========================================================================
// Shared binary loading (used by both spawn and exec)
// =========================================================================

/// Result of loading a binary into a page directory.
pub struct LoadResult {
    pub entry: u64,
    pub brk: u64,
    pub user_pages: u32,
    /// Initial user stack pointer (ASLR-randomized, ABI-aligned: `stack_top % 16 == 8`).
    pub stack_top: u64,
}

/// Load a flat binary from the filesystem and run it in Ring 3.
/// Creates a per-process PML4 with isolated user-space mappings.
/// Returns the TID of the spawned thread.
pub fn load_and_run(path: &str, name: &str) -> Result<u32, &'static str> {
    load_and_run_with_args(path, name, "")
}

#[derive(Clone, Copy)]
pub struct SpawnStdio {
    pub stdout_pipe: u32,
    pub stdin_pipe: u32,
    pub pty_id: u32,
    /// Global numbers of open files for output and errors instead. The creator
    /// holds them until the program is loaded.
    pub(crate) files: [Option<u32>; 2],
    /// Without a terminal of its own: one for the errors, see
    /// `pty::create_errors`. 0 sends them where the output goes.
    pub errors_pty: u32,
}

impl SpawnStdio {
    /// The terminal, pipes and files that the current program has itself. The
    /// second value holds the files, it must live until the program is loaded.
    pub(crate) fn of_caller() -> (Self, Option<crate::task::scheduler::InheritedFiles>) {
        let held = crate::task::scheduler::InheritedFiles::own_outputs();
        let pty_id = crate::task::scheduler::current_thread_pty_id();
        let errors_pty = match crate::task::scheduler::current_fd_get(2).map(|entry| entry.kind) {
            Some(crate::fs::fd_table::FdKind::PtySlave { pty_id: errors }) if pty_id == 0 => errors,
            _ => 0,
        };
        let stdio = Self {
            stdout_pipe: crate::task::scheduler::current_thread_stdout_pipe(),
            stdin_pipe: crate::task::scheduler::current_thread_stdin_pipe(),
            pty_id,
            errors_pty,
            files: held.as_ref().map_or([None; 2], |held| held.output_files()),
        };
        (stdio, held)
    }

    /// Output or errors go to these files, the rest stays as it is.
    pub(crate) fn choose_files(&mut self, chosen: [Option<u32>; 2]) {
        for (file, chosen) in self.files.iter_mut().zip(chosen) {
            *file = chosen.or(*file);
        }
    }

    /// Descriptors 0 to 2 of a program with these streams
    fn descriptors(&self) -> [crate::fs::fd_table::FdKind; 3] {
        use crate::fs::fd_table::FdKind;
        match self.pty_id {
            0 if self.errors_pty != 0 => [FdKind::Tty, FdKind::Tty, FdKind::PtySlave { pty_id: self.errors_pty }],
            0 => [FdKind::Tty; 3],
            id => crate::ipc::pty::stdio(id),
        }
    }

    pub const NONE: Self = Self {
        stdout_pipe: 0,
        stdin_pipe: 0,
        pty_id: 0,
        files: [None; 2],
        errors_pty: 0,
    };
}

/// Give a blocked child the environment of its creator. Must run before the
/// child is woken: programs read LANG and HOME in their first instructions.
pub(crate) fn inherit_environment(child: crate::memory::address::PhysAddr) {
    if let Some(parent) = crate::task::scheduler::current_thread_page_directory() {
        crate::task::env::clone_env(parent.as_u64(), child.as_u64());
    }
}

pub(crate) fn apply_spawn_stdio(tid: u32, stdio: SpawnStdio) {
    if stdio.stdout_pipe != 0 {
        crate::task::scheduler::set_thread_stdout_pipe(tid, stdio.stdout_pipe);
    }
    if stdio.stdin_pipe != 0 {
        crate::task::scheduler::set_thread_stdin_pipe(tid, stdio.stdin_pipe);
    }
    if stdio.pty_id != 0 {
        crate::task::scheduler::attach_thread_pty(tid, stdio.pty_id);
    }
    if stdio.files != [None; 2] || stdio.errors_pty != 0 {
        crate::task::scheduler::InheritedFiles::with_outputs(stdio.descriptors(), stdio.files).install(tid);
    }
}

/// Load a flat binary or ELF and run it with command-line arguments.
/// If `path` ends with `.app`, it is treated as a bundle directory:
/// the binary is resolved from Info.conf `exec=` field, or derived from the folder name.
/// The exec binary MUST reside directly inside the .app directory (no subdirectories).
pub fn load_and_run_with_args(path: &str, name: &str, args: &str) -> Result<u32, &'static str> {
    load_and_run_with_args_stdio(path, name, args, SpawnStdio::NONE)
}

pub fn load_and_run_with_args_stdio(
    path: &str,
    name: &str,
    args: &str,
    stdio: SpawnStdio,
) -> Result<u32, &'static str> {
    load_and_run_with_args_abi_stdio(
        path,
        name,
        args,
        crate::task::abi::AbiPersonality::AnyOs,
        stdio,
        None,
        None,
    )
}

/// The program of a visit, with the account that only the kernel gives.
#[cfg(feature = "driver-visit")]
pub(crate) fn load_for_visit(path: &str) -> Result<u32, &'static str> {
    crate::task::users::driver_visit::begins();
    load_and_run_with_args_abi_stdio(
        path, "driver-visit", "driverassist visit", crate::task::abi::AbiPersonality::AnyOs, SpawnStdio::NONE, None, Some(Account::Visit),
    )
}

pub(crate) fn load_with_files(
    path: &str,
    name: &str,
    args: &str,
    files: crate::task::scheduler::InheritedFiles,
) -> Result<u32, &'static str> {
    load_and_run_with_args_abi_stdio(
        path, name, args, crate::task::abi::AbiPersonality::AnyOs, SpawnStdio::NONE, Some(files), None,
    )
}

/// Load and run a Linux x86_64 ELF through lxe.
pub fn load_and_run_linux_with_args(
    path: &str,
    name: &str,
    args: &str,
) -> Result<u32, &'static str> {
    linux::load_and_run_with_args_stdio(path, name, args, SpawnStdio::NONE)
}

pub fn load_and_run_linux_with_args_stdio(
    path: &str,
    name: &str,
    args: &str,
    stdio: SpawnStdio,
) -> Result<u32, &'static str> {
    linux::load_and_run_with_args_stdio(path, name, args, stdio)
}

/// Load and run a Windows x86_64 PE through wxe.
pub fn load_and_run_windows_with_args(
    path: &str,
    name: &str,
    args: &str,
) -> Result<u32, &'static str> {
    windows::load_and_run_with_args_stdio(path, name, args, SpawnStdio::NONE, None)
}

pub fn load_and_run_windows_with_args_stdio(
    path: &str,
    name: &str,
    args: &str,
    stdio: SpawnStdio,
    service: Option<(u16, u16)>,
) -> Result<u32, &'static str> {
    #[cfg(target_arch = "x86_64")]
    let account = service.map(|ids| windows::approval::Account { ids, approved: None });
    #[cfg(not(target_arch = "x86_64"))]
    let account = service;
    windows::load_and_run_with_args_stdio(path, name, args, stdio, account)
}

/// A Windows program that an administrator has agreed to. It gets nothing of
/// its creator but the language: no variables, handles, streams or jobs.
/// Returns its number and a handle with which the creator can wait for it.
#[cfg(target_arch = "x86_64")]
pub(crate) fn load_approved_windows(
    path: &str, args: &str, folder: &str, approved: windows::approval::Approved, show: Option<u8>,
) -> Result<(u32, u64), &'static str> {
    use crate::task::users::windows_setup::{available, GID, UID};
    if !available() {
        return Err("the account of installations is taken");
    }
    let environment = crate::syscall::windows::environment_of_approved().ok_or("its variables cannot be read")?;
    let mut handle = 0;
    let name = path.rsplit('/').next().unwrap_or("windows");
    let tid = windows::load_and_run_with_args_x86_64(
        path, name, CommandLine::of(args), SpawnStdio::NONE, None, Some(folder), Some(environment), 0,
        Some(&mut handle), false, None, show, None,
        Some(windows::approval::Account { ids: (UID, GID), approved: Some(approved) }), false,
    )?;
    Ok((tid, handle))
}

fn load_and_run_with_args_abi_stdio(
    path: &str,
    name: &str,
    args: &str,
    abi: crate::task::abi::AbiPersonality,
    stdio: SpawnStdio,
    files: Option<crate::task::scheduler::InheritedFiles>,
    account: Option<Account>,
) -> Result<u32, &'static str> {
    if abi.is_linux() {
        return linux::load_and_run_with_args_stdio(path, name, args, stdio);
    }

    // From here on, what is loaded, what belongs to it and the identifier all
    // come from one place. A link could lead elsewhere between two of them.
    let path = &*super::app_id::real_path(path);

    // .app bundle resolution
    let resolved_path: alloc::string::String;
    let bundle_cwd: Option<alloc::string::String>;
    let bundle_caps: Option<crate::task::capabilities::CapSet>;
    let bundle_app_id: Option<alloc::string::String>;
    let actual_path = if path.ends_with(".app") {
        // Parse Info.conf for exec field and working_dir
        let config = crate::task::app_config::parse_info_conf(path);

        // Determine binary name: prefer Info.conf exec=, fallback to folder name
        let binary_name: alloc::string::String = if let Some(ref cfg) = config {
            if let Some(ref exec) = cfg.exec {
                // SECURITY: exec must be a plain filename — no '/' or '..' allowed.
                // The binary MUST reside directly inside the .app directory.
                if exec.contains('/') || exec.contains("..") {
                    return Err(".app exec must be a plain filename (no path separators)");
                }
                alloc::string::String::from(exec.as_str())
            } else {
                // Fallback: derive from folder name minus ".app"
                let folder_name = path.rsplit('/').next().unwrap_or(path);
                alloc::string::String::from(&folder_name[..folder_name.len() - 4])
            }
        } else {
            let folder_name = path.rsplit('/').next().unwrap_or(path);
            alloc::string::String::from(&folder_name[..folder_name.len() - 4])
        };

        if binary_name.is_empty() {
            return Err("Invalid .app bundle: empty exec name");
        }

        resolved_path = alloc::format!("{}/{}", path, binary_name);

        // Determine CWD from working_dir field (default: bundle directory)
        bundle_cwd = if let Some(ref cfg) = config {
            match cfg.working_dir.as_deref() {
                Some("home") => Some(alloc::string::String::from("/")),
                Some(explicit) if explicit != "bundle" => {
                    Some(alloc::string::String::from(explicit))
                }
                _ => Some(alloc::string::String::from(path)), // "bundle" or unset
            }
        } else {
            Some(alloc::string::String::from(path))
        };

        // Extract capabilities from Info.conf
        bundle_caps = if let Some(ref cfg) = config {
            if let Some(ref cap_str) = cfg.capabilities {
                Some(crate::task::capabilities::parse_capabilities(cap_str))
            } else {
                Some(crate::task::capabilities::CAP_DEFAULT)
            }
        } else {
            Some(crate::task::capabilities::CAP_DEFAULT)
        };

        // Extract app_id for permission lookup (id field from Info.conf, or folder name)
        bundle_app_id = Some(super::app_id::of(path, config.as_ref().and_then(|cfg| cfg.id.as_deref())));

        resolved_path.as_str()
    } else {
        bundle_cwd = None;
        bundle_caps = None;
        bundle_app_id = None;
        path
    };

    let load_path = actual_path;
    if crate::task::scheduler::current_system_image() == 6
        && load_path.starts_with("/System/bin/") && load_path.ends_with("mcpd")
        && !crate::fs::vfs::tmpfs::native_path(load_path)
    {
        return Err("MCP providers require native system binaries");
    }

    // Permission check: caller must have read permission on the binary
    if let Ok((uid, gid, mode)) = crate::fs::vfs::get_permissions(load_path) {
        if !crate::fs::permissions::check_permission(
            uid,
            gid,
            mode,
            crate::fs::permissions::PERM_READ,
        ) {
            return Err("Permission denied");
        }
    }

    if crate::fs::vfs::tmpfs::volume(load_path).is_some_and(|(v, _)| v.quota.noexec) {
        return Err("Execution disabled on this mount");
    }

    // Pages that an earlier start has left, or the whole file.
    #[cfg(target_arch = "x86_64")]
    let kept = flat::open(load_path);
    #[cfg(not(target_arch = "x86_64"))]
    let kept: Option<()> = None;
    let data = match if kept.is_some() { Ok(alloc::vec::Vec::new()) } else { crate::fs::vfs::read_file_to_vec(load_path) } {
        Ok(d) => d,
        Err(e) => {
            crate::serial_verbose_println!(
                "  load_and_run: read_file_to_vec('{}') failed: {:?}",
                load_path,
                e
            );
            return Err("Failed to read program file");
        }
    };

    if data.is_empty() && kept.is_none() {
        return Err("Program file is empty");
    }
    #[cfg(target_arch = "x86_64")]
    if kept.is_none() && !is_elf(&data) && !flat::is_program(&data) {
        return Err(flat::REFUSED);
    }

    // Create per-process PML4 (clones kernel mappings, empty user space).
    let pd_phys =
        virtual_mem::create_user_page_directory().ok_or("Failed to create user page directory")?;

    let (entry_point, brk);
    let mut total_user_pages: u32 = 0;

    // ASLR: randomize the stack top within the 8 MiB region.
    let stack_aslr_offset = random_page_offset(ASLR_STACK_MAX_PAGES) as u64 * PAGE_SIZE;
    let aslr_stack_top = USER_STACK_TOP - stack_aslr_offset;
    // Stack is data — writable but never executed.
    let stack_flags = PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag();

    #[cfg(target_arch = "x86_64")]
    {
        // Map signal-return trampoline page (same as load_binary_into_pd).
        let tramp_mapped = install_sigreturn_trampoline(pd_phys)?;
        total_user_pages += tramp_mapped;
    }

    let class = elf_class(&data);
    if class == ELFCLASS64 {
        // ---- ELF64 binary path ----
        // Allocate, map, and zero stack pages (single CR3 switch)
        let stack_bottom = aslr_stack_top - USER_STACK_PAGES * PAGE_SIZE;
        let stack_mapped = virtual_mem::map_pages_range_in_pd(
            pd_phys,
            VirtAddr::new(stack_bottom),
            USER_STACK_PAGES,
            stack_flags,
            true,
        )?;

        // Pre-map DLIB shared RO pages into the new address space.
        // Without this, every first DLIB access triggers a page fault inside
        // the kernel's demand-page handler (which holds LOADED_DLLS + ALLOCATOR
        // locks). Pre-mapping avoids that fragile nested-lock path for RO code.
        // Per-process .data/.bss pages are still demand-paged on first access.
        crate::task::dll::map_all_dlls_into(pd_phys);

        // Load ELF64 segments
        let elf_result = load_elf64(&data, pd_phys, 0x0800_0000, 0)?;
        entry_point = elf_result.entry;
        brk = elf_result.brk;
        total_user_pages += elf_result.pages_mapped + stack_mapped;
    } else if class == ELFCLASS32 {
        return Err("ELF32 binaries are no longer supported (32-bit user space removed)");
    } else if is_elf(&data) {
        return Err("Unknown ELF class (only ELF64 is supported)");
    } else {
        // ---- Flat binary path (no ELF headers, rights of the pages: `flat::Parts`) ----
        #[cfg(target_arch = "x86_64")]
        let (code_pages, code_mapped) = match kept {
            Some(program) => (program.pages(), program.map(pd_phys, PROGRAM_LOAD_ADDR)?),
            None => (flat::pages(data.len() as u64), flat::copy(&data, pd_phys)?),
        };
        #[cfg(not(target_arch = "x86_64"))]
        let (code_pages, code_mapped) = (flat::pages(data.len() as u64), flat::copy(&data, pd_phys)?);

        let stack_bottom = aslr_stack_top - USER_STACK_PAGES * PAGE_SIZE;
        let stack_mapped = virtual_mem::map_pages_range_in_pd(
            pd_phys,
            VirtAddr::new(stack_bottom),
            USER_STACK_PAGES,
            stack_flags,
            true,
        )?;

        // Pre-map DLIB shared RO pages (same as ELF64/ELF32 paths above)
        crate::task::dll::map_all_dlls_into(pd_phys);

        entry_point = PROGRAM_LOAD_ADDR;
        brk = PROGRAM_LOAD_ADDR + code_pages * PAGE_SIZE;
        total_user_pages += code_mapped + stack_mapped;
    }

    // Spawn in Blocked state — the thread cannot be picked up by any CPU
    // (including APs) until we explicitly wake it.  This prevents the SMP race
    // where an AP runs the trampoline before we store pending-program data.
    let tid = crate::task::scheduler::spawn_blocked(user_thread_trampoline, 100, name);
    if tid == 0 {
        crate::memory::virtual_mem::destroy_user_page_directory(pd_phys);
        crate::memory::vma::destroy_process(pd_phys);
        return Err("Failed to create thread");
    }
    // ASLR: randomize mmap base for each new process so mmap allocations
    // land at a different address than the previous run.
    let mmap_rand = random_page_offset(ASLR_MMAP_MAX_PAGES);
    let mmap_start: u64 = MMAP_BASE.wrapping_add(mmap_rand as u64 * 4096);
    crate::task::scheduler::set_thread_mmap_next(tid, mmap_start);
    // Initialize VMA table for this process (gap-finding allocator).
    crate::memory::vma::init_process(pd_phys, mmap_start);
    crate::task::scheduler::set_thread_user_info(tid, pd_phys, brk);
    crate::task::scheduler::set_thread_abi(tid, abi);
    if total_user_pages > 0 {
        crate::task::scheduler::adjust_thread_user_pages(tid, total_user_pages as i32);
    }

    // Store pending program info keyed by TID (after spawn so we know the TID).
    // x86_64 enters userspace via `iretq` into a call-like ABI state and
    // therefore wants RSP % 16 == 8. AArch64 enters EL0 via `eret` and
    // requires SP to remain 16-byte aligned.
    #[cfg(target_arch = "x86_64")]
    let pending_user_stack = aslr_stack_top - 8;
    #[cfg(target_arch = "aarch64")]
    let pending_user_stack = aslr_stack_top;

    if !try_store_pending_program(tid, entry_point, pending_user_stack, 0) {
        crate::serial_println!(
            "load_and_run: pending-program table full for '{}' (tid={})",
            path,
            tid
        );
        crate::task::scheduler::kill_thread(tid);
        return Err("Too many pending programs");
    }
    if !args.is_empty() {
        crate::task::scheduler::set_thread_args(tid, args);
    }

    // Set CWD for .app bundle processes
    if let Some(ref cwd) = bundle_cwd {
        crate::task::scheduler::set_thread_cwd(tid, cwd);
    } else if !path.ends_with(".app") {
        let mut buf = [0u8; 512];
        let len = crate::task::scheduler::current_thread_cwd(&mut buf);
        if let Some(cwd) = buf.get(..len).and_then(|b| core::str::from_utf8(b).ok()) {
            if !cwd.is_empty() {
                crate::task::scheduler::set_thread_cwd(tid, cwd);
            }
        }
    }

    // Set capabilities: .app bundles use Info.conf intersected with stored permissions,
    // non-.app binaries inherit parent's caps.
    // The permission boundary is at the .app bundle level — CLI tools and system services
    // inherit whatever their parent has (compositor children get CAP_ALL, etc.).
    let caps = if let Some(declared) = bundle_caps {
        use crate::task::capabilities::*;
        let system = crate::task::permissions::system_bundle(path);
        let declared = if system { declared } else { of_user(declared) };
        if system && declared == CAP_ALL || crate::fs::vfs::root_is_iso9660() {
            // System apps are not restricted. On a live CD, permission files
            // cannot be stored: grant all declared capabilities directly.
            declared
        } else {
            let uid = crate::task::scheduler::current_thread_uid();
            let app_id = bundle_app_id.as_deref().unwrap_or(name);
            of_bundle(
                declared,
                crate::task::permissions::read_decision(uid, app_id),
                crate::task::scheduler::current_thread_capabilities() == CAP_ALL,
            )
        }
    } else {
        let parent_caps = crate::task::scheduler::current_thread_capabilities();
        if parent_caps == 0 {
            // Kernel thread spawning user process (e.g. compositor at boot) — full access
            crate::task::capabilities::CAP_ALL
        } else if actual_path == "/System/permdialog" {
            // Kernel allowlist: PermissionDialog needs MANAGE_PERMS + FILESYSTEM
            // regardless of parent's caps, so it can write permission files.
            parent_caps
                | crate::task::capabilities::CAP_MANAGE_PERMS
                | crate::task::capabilities::CAP_FILESYSTEM
        } else {
            // Non-.app binary: inherit parent's caps PLUS the always-on
            // auto-granted set (DLL, THREAD, SHM, EVENT, PIPE). Without
            // this, a child spawned by an .app whose Info.conf doesn't
            // declare every auto-granted cap (e.g. forgot to list `pipe`)
            // can't open pipes, fire events, or use SHM — even though
            // those caps are auto-granted to .app bundles themselves.
            // Bringing the child up to the same baseline matches what
            // .apps get and removes a class of "I forgot to declare
            // pipe in Info.conf" silent breakage.
            let caps = parent_caps | crate::task::capabilities::CAP_AUTO_GRANTED;
            // The desktop also starts single programs, with all of its rights.
            // One that is no part of the system gets what a bundle there may ask for.
            if crate::task::permissions::system_bundle(actual_path) { caps } else { crate::task::capabilities::of_user(caps) }
        }
    };
    let caps = Account::enter(&account, tid, caps);
    crate::task::scheduler::set_thread_capabilities(tid, caps);
    let immutable_app_id = bundle_app_id.unwrap_or_else(|| super::app_id::of(path, None));
    crate::task::scheduler::set_thread_app_id(tid, &immutable_app_id);
    crate::task::scheduler::set_thread_origin(tid, path.into());
    let image = crate::fs::vfs::system_image(load_path);
    crate::task::scheduler::set_system_image(tid, image);

    let fmt = if is_elf(&data) { "elf64" } else { "flat" };
    crate::serial_verbose_println!(
        "spawn: '{}' -> T{} ({}, {} pages, entry={:#x})",
        path,
        tid,
        fmt,
        total_user_pages,
        entry_point
    );

    // Stdio must be visible before the first userspace instruction. Shells
    // probe fd 0/1/2 during startup and cache TTY/termios behavior.
    apply_spawn_stdio(tid, stdio);
    if let Some(files) = files {
        files.install(tid);
    }

    Account::set_variables(&account, pd_phys);

    // All setup complete (CR3, pending data, args, CWD, environment, caps). Now make the thread runnable.
    crate::task::scheduler::wake_thread(tid);

    Ok(tid)
}

/// Trampoline: runs as a kernel thread, then transitions to user mode.
/// At this point, context_switch.asm has already loaded our CR3 (user PD).
pub(crate) extern "C" fn user_thread_trampoline() {
    enable_irqs_before_user_entry();
    #[cfg(target_arch = "x86_64")]
    crate::serial_verbose_println!(
        "  [TRAMPOLINE] entered, tid={}",
        crate::task::scheduler::current_tid()
    );
    let tid = crate::task::scheduler::current_tid();
    let (entry, user_stack, user_lr) = take_pending_program(tid, "trampoline");
    // Consume the launch record even if a job was closed before first dispatch.
    #[cfg(target_arch = "x86_64")]
    crate::task::scheduler::stop_retired_user_thread();
    #[cfg(target_arch = "x86_64")]
    if crate::syscall::windows::console::at_start() {
        // Opening the window takes a while. The process may be gone by now.
        crate::task::scheduler::stop_retired_user_thread();
    }

    #[cfg(target_arch = "x86_64")]
    crate::serial_verbose_println!(
        "  [TRAMPOLINE] tid={} entry={:#x} stack={:#x}",
        tid,
        entry,
        user_stack
    );
    let _ = user_lr;
    #[cfg(target_arch = "x86_64")]
    unsafe {
        crate::task::debug::program_start(entry);
        jump_to_user_mode(entry, user_stack);
    }
    #[cfg(target_arch = "aarch64")]
    unsafe {
        jump_to_user_mode(entry, user_stack, user_lr);
    }
}

/// Store a pending entry point and user stack for a new intra-process thread.
/// Called by `scheduler::create_thread_in_current_process()`.
pub fn store_pending_thread(tid: u32, entry: u64, user_stack: u64, user_lr: u64) -> bool {
    try_store_pending_program(tid, entry, user_stack, user_lr)
}

/// Roll back a worker whose parent left before the PD could be published.
pub(crate) fn discard_pending_thread(tid: u32) {
    let mut slots = PENDING_PROGRAMS.lock();
    if let Some(slot) = slots.iter_mut().find(|s| s.used && s.tid == tid) {
        slot.used = false;
    }
}

/// Entry point and stack of a thread that has not run yet. `new` replaces them.
#[cfg(target_arch = "x86_64")]
pub(crate) fn pending_start(tid: u32, new: Option<(u64, u64)>) -> Option<(u64, u64)> {
    let mut slots = PENDING_PROGRAMS.lock();
    let slot = slots.iter_mut().find(|s| s.used && s.tid == tid)?;
    if let Some((entry, stack)) = new {
        (slot.entry, slot.user_stack) = (entry, stack);
    }
    Some((slot.entry, slot.user_stack))
}

/// Trampoline for intra-process threads created via SYS_THREAD_CREATE.
/// Identical to `user_thread_trampoline` — looks up the pending slot and jumps to user mode.
pub extern "C" fn thread_create_trampoline() {
    enable_irqs_before_user_entry();
    let tid = crate::task::scheduler::current_tid();
    let (entry, user_stack, user_lr) = take_pending_program(tid, "thread_create trampoline");
    // A worker may have been retired before first dispatch, including one
    // created suspended. Release its pending slot but never enter user code.
    #[cfg(target_arch = "x86_64")]
    crate::task::scheduler::stop_retired_user_thread();

    let _ = user_lr;
    #[cfg(target_arch = "x86_64")]
    unsafe {
        jump_to_user_mode(entry, user_stack);
    }
    #[cfg(target_arch = "aarch64")]
    unsafe {
        jump_to_user_mode(entry, user_stack, user_lr);
    }
}

/// Transition to Ring 3 (user mode).
///
/// On x86_64: use CS=0x1B for i386 processes or 0x2B for native 64-bit, SS=0x23.
/// On AArch64: sets ELR_EL1/SP_EL0/SPSR_EL1 and issues `eret` to EL0.
#[cfg(target_arch = "x86_64")]
unsafe fn jump_to_user_mode(entry: u64, user_stack: u64) -> ! {
    crate::arch::x86::syscall_msr::ensure_gs_is_kernel_for_ring3();
    crate::arch::x86::syscall_msr::debug_assert_gs_is_kernel();
    // GS.base holds the Windows TEB or Linux i386 TLS, otherwise zero.
    let user_gs_base = crate::task::scheduler::current_thread_user_gs_base();
    let compat = crate::task::scheduler::current_thread_abi().is_i386();
    let fs_base = if compat { crate::task::scheduler::current_thread_linux_fs_base() } else { 0 };
    // Use explicit R14/R15 to avoid `mov ax, 0x23` clobbering an in(reg) operand
    // (MEMORY.md: hardcoded AX in asm! corrupts any in(reg) that the compiler
    //  allocates to RAX — and `pop rax` would clobber it too)
    core::arch::asm!(
        "cli",
        // Set data segment registers to user data segment
        "mov ax, 0x23",
        "mov ds, ax",
        "mov es, ax",
        "mov fs, ax",
        // Loading FS cleared the base set during the context switch.
        // Restore the 32-bit TEB after loading the selector.
        "test r11, r11",
        "jz 2f",
        "mov eax, r11d",
        "xor edx, edx",
        "mov ecx, 0xC0000100",
        "wrmsr",
        "2:",
        // Build iretq frame on the kernel stack:
        //   SS, RSP, RFLAGS, CS, RIP
        "push 0x23",       // SS = user data segment
        "push r14",        // RSP = user stack pointer
        "pushfq",          // RFLAGS
        "pop rax",
        "or rax, 0x200",   // Set IF (interrupts enabled)
        "push rax",
        "push r12",        // Ring 3, 32-bit compatibility or native 64-bit
        "push r15",        // RIP = program entry point
        // Preserve the PERCPU invariant across the ring 3 transition:
        // KERNEL_GS_BASE ← PERCPU, GS.base ← 0. See CLAUDE.md.
        crate::prepare_gs_for_ring3_asm!(),
        "mov ax, 0x23",
        "mov gs, ax",
        // Override the ring-3 GS.base with the thread's user GS base (TEB for
        // Windows, 0 otherwise). KERNEL_GS_BASE still holds PERCPU from the macro
        // above, so the next user→kernel `swapgs` still recovers PERCPU correctly.
        "mov rax, r13",
        "mov rdx, r13",
        "shr rdx, 32",
        "mov ecx, 0xC0000101", // IA32_GS_BASE
        "wrmsr",
        // Clear all GPRs to prevent kernel address leaks to user mode
        // (critical for exec: INT 0x80 frame leaves kernel values in regs)
        "xor eax, eax",
        "xor ebx, ebx",
        "xor ecx, ecx",
        "xor edx, edx",
        "xor esi, esi",
        "xor edi, edi",
        "xor ebp, ebp",
        "xor r8d, r8d",
        "xor r9d, r9d",
        "xor r10d, r10d",
        "xor r11d, r11d",
        "xor r12d, r12d",
        "xor r13d, r13d",
        "xor r14d, r14d",
        "xor r15d, r15d",
        "iretq",           // Enter Ring 3!
        in("r14") user_stack,
        in("r15") entry,
        in("r13") user_gs_base,
        in("r12") if compat { 0x1bu64 } else { 0x2bu64 },
        in("r11") fs_base,
        options(noreturn)
    );
}

#[cfg(target_arch = "x86_64")]
#[inline(never)]
fn enable_irqs_before_user_entry() {
    crate::arch::hal::enable_interrupts();
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
fn enable_irqs_before_user_entry() {}

/// Transition to EL0 (user mode) for 64-bit AArch64 programs.
///
/// Sets ELR_EL1 to the entry point, SP_EL0 to the user stack, and
/// SPSR_EL1 to 0x0 (EL0t with all exceptions unmasked). Then clears
/// all general-purpose registers to prevent kernel address leaks and
/// issues `eret`.
#[cfg(target_arch = "aarch64")]
unsafe fn jump_to_user_mode(entry: u64, user_stack: u64, user_lr: u64) -> ! {
    core::arch::asm!(
        // Set the return address (ELR_EL1) and user stack (SP_EL0)
        "msr elr_el1, {entry}",
        "msr sp_el0, {sp}",
        // SPSR_EL1 = 0x0: EL0t (AArch64, EL0, SP_EL0), all DAIF unmasked
        "msr spsr_el1, xzr",
        // Ensure the updated exception return state is visible to `eret`.
        "isb",
        // Clear all general-purpose registers to prevent kernel leaks
        "mov x0, #0",
        "mov x1, #0",
        "mov x2, #0",
        "mov x3, #0",
        "mov x4, #0",
        "mov x5, #0",
        "mov x6, #0",
        "mov x7, #0",
        "mov x8, #0",
        "mov x9, #0",
        "mov x10, #0",
        "mov x11, #0",
        "mov x12, #0",
        "mov x13, #0",
        "mov x14, #0",
        "mov x15, #0",
        "mov x16, #0",
        "mov x17, #0",
        "mov x18, #0",
        "mov x19, #0",
        "mov x20, #0",
        "mov x21, #0",
        "mov x22, #0",
        "mov x23, #0",
        "mov x24, #0",
        "mov x25, #0",
        "mov x26, #0",
        "mov x27, #0",
        "mov x28, #0",
        "mov x29, #0",
        "mov x30, {lr}",
        "eret",
        entry = in(reg) entry,
        sp = in(reg) user_stack,
        lr = in(reg) user_lr,
        options(noreturn)
    );
}
