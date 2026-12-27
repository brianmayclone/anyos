use crate::arch::x86::acpi::ProcessorInfo;
/// SMP (Symmetric Multi-Processing) — AP startup and per-CPU management.
///
/// Starts Application Processors (APs) using the INIT-SIPI-SIPI sequence.
/// Each AP gets its own stack, GDT, TSS, and enters the scheduler loop.
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};

/// Logical CPU IDs occupy bit positions 0 through 63 in scheduler and IPI masks.
/// xAPIC hardware IDs need not be dense and 0xff is the broadcast destination.
pub const MAX_CPUS: usize = u64::BITS as usize;
const UNMAPPED: u8 = 0xff;
static CPU_COUNT: AtomicU8 = AtomicU8::new(0);
static CPU_TO_LAPIC: [AtomicU8; MAX_CPUS] = [const { AtomicU8::new(UNMAPPED) }; MAX_CPUS];
static LAPIC_TO_CPU: [AtomicU8; 256] = [const { AtomicU8::new(UNMAPPED) }; 256];

/// Map an online logical CPU (0 = BSP) to its physical APIC ID.
pub fn lapic_id_for_cpu(cpu: usize) -> Option<u8> {
    (cpu < cpu_count() as usize).then(|| CPU_TO_LAPIC[cpu].load(Ordering::Relaxed))
}

fn register_cpu(cpu: u8, lapic: u8) {
    CPU_TO_LAPIC[cpu as usize].store(lapic, Ordering::Relaxed);
    LAPIC_TO_CPU[lapic as usize].store(cpu, Ordering::Release);
}

/// The scheduler and syscall entry use the same verified logical CPU ID.
const IA32_TSC_AUX: u32 = 0xC0000103;
pub(super) const RDPID: u8 = 1;
pub(super) const RDTSCP: u8 = 2;
static AUX_MODE: AtomicU8 = AtomicU8::new(0);

pub(super) fn aux_mode() -> u8 {
    AUX_MODE.load(Ordering::Acquire)
}

fn init_cpu_index(cpu: u32) {
    use super::cpuid::cpuid;
    let rdpid = cpuid(0, 0).0 >= 7 && cpuid(7, 0).2 & (1 << 22) != 0;
    let rdtscp = cpuid(0x80000000, 0).0 >= 0x80000001
        && cpuid(0x80000001, 0).3 & (1 << 27) != 0;
    let mode = if cpu != 0 {
        aux_mode()
    } else if rdpid {
        RDPID
    } else if rdtscp {
        RDTSCP
    } else {
        0
    };
    // APs must support the shared scheduler path. Fall back globally
    // before running per-CPU code if a core lacks the chosen instruction.
    if (mode == RDPID && rdpid) || (mode == RDTSCP && rdtscp) {
        unsafe { write_tsc_aux(cpu) };
        if read_aux(mode) == cpu {
            if cpu == 0 {
                AUX_MODE.store(mode, Ordering::Release);
            }
            return;
        }
    }
    AUX_MODE.store(0, Ordering::Release);
}

/// Physical address of the AP trampoline code (must be < 1MB, page-aligned)
const AP_TRAMPOLINE_PHYS: u32 = 0x8000;

/// Communication area between BSP and AP (below trampoline)
/// Layout at 0x7F00 (64-bit):
///   0x7F00: u64 — stack pointer for the AP (virtual address)
///   0x7F08: u64 — CR3 (PML4 physical address)
///   0x7F10: u64 — entry point (Rust function pointer, virtual address)
///   0x7F18: u8  — AP ready flag (set by AP when initialized)
///   0x7F1C: u32 — cpu_id assigned to the AP
const AP_COMM_BASE: u64 = 0x7F00;
const AP_COMM_STACK: u64 = AP_COMM_BASE;
const AP_COMM_CR3: u64 = AP_COMM_BASE + 8;
const AP_COMM_ENTRY: u64 = AP_COMM_BASE + 16;
const AP_COMM_READY: u64 = AP_COMM_BASE + 24;
const AP_COMM_CPUID: u64 = AP_COMM_BASE + 28;

/// Temporary per-AP boot stack used until `ap_entry()` switches to the
/// scheduler-owned idle thread stack.
///
/// AP initialization runs a fair amount of Rust code before that switch:
/// GDT/IDT/TSS/LAPIC setup, feature init, serial/debug formatting, and finally
/// `register_ap_idle()`. The previous 16 KiB stack was too close to the edge
/// and could underflow into nearby heap allocations during verbose boot paths.
const AP_BOOT_STACK_SIZE: usize = 256 * 1024;

/// Initialize BSP's per-CPU data.
pub fn init_bsp() {
    let bsp_id = crate::arch::x86::apic::lapic_id();
    register_cpu(0, bsp_id);
    CPU_COUNT.store(1, Ordering::SeqCst);

    init_cpu_index(0);
}

/// Hardware LAPIC ID of the bootstrap processor.
pub fn bsp_lapic_id() -> u8 {
    CPU_TO_LAPIC[0].load(Ordering::Acquire)
}

/// Write the index once before this core can enter the scheduler.
unsafe fn write_tsc_aux(cpu_id: u32) {
    core::arch::asm!(
        "wrmsr",
        in("ecx") IA32_TSC_AUX,
        in("eax") cpu_id,
        in("edx") 0u32,
        options(nostack, preserves_flags),
    );
}

/// The number of this CPU for RDPID, after a loss of power
pub(super) fn restore_index(cpu: u32) {
    if aux_mode() != 0 {
        unsafe { write_tsc_aux(cpu) };
    }
}
/// Which CPU the trampoline has just started
pub(super) fn trampoline_cpu() -> usize {
    core::sync::atomic::fence(Ordering::SeqCst);
    unsafe { core::ptr::read_volatile(AP_COMM_CPUID as *const u32) as usize }
}
/// The next CPU at the trampoline goes to `entry` on the page tables of the
/// kernel. The caller runs on tables that contain low memory.
pub(super) fn prepare_trampoline(cpu: usize, entry: u64, stack: u64) {
    install_trampoline();
    unsafe {
        core::ptr::write_volatile(AP_COMM_STACK as *mut u64, stack);
        core::ptr::write_volatile(AP_COMM_CR3 as *mut u64, crate::memory::virtual_mem::kernel_cr3());
        core::ptr::write_volatile(AP_COMM_ENTRY as *mut u64, entry);
        core::ptr::write_volatile(AP_COMM_CPUID as *mut u32, cpu as u32);
    }
    core::sync::atomic::fence(Ordering::SeqCst);
}
pub(super) fn wake_address() -> u32 {
    AP_TRAMPOLINE_PHYS
}
/// Start CPUs that stopped for sleep, one after the other because they share
/// a stack. Each reports in `back`. Returns those that did not.
pub(super) fn start_again(mask: u64, entry: u64, stack: u64, back: &AtomicU64) -> u64 {
    use crate::arch::x86::{apic, pit};
    let mut missing = 0;
    for cpu in (0..MAX_CPUS).filter(|c| mask & 1 << c != 0) {
        prepare_trampoline(cpu, entry, stack);
        let id = CPU_TO_LAPIC[cpu].load(Ordering::Relaxed);
        apic::send_init(id);
        delay_ms(10);
        for _ in 0..2 {
            apic::send_sipi(id, (AP_TRAMPOLINE_PHYS >> 12) as u8);
            delay_ms(1);
        }
        let start = pit::rdtsc();
        while back.load(Ordering::Acquire) & 1 << cpu == 0 {
            if pit::rdtsc().wrapping_sub(start) > 2 * pit::tsc_hz() {
                missing |= 1 << cpu;
                break;
            }
            core::hint::spin_loop();
        }
        if missing != 0 {
            // It may still use the stack.
            return mask & !back.load(Ordering::Acquire);
        }
    }
    missing
}

/// Start all Application Processors.
pub fn start_aps(processors: &[ProcessorInfo]) {
    // Copy AP trampoline to physical address 0x8000
    install_trampoline();

    let cr3 = crate::memory::virtual_mem::kernel_cr3();

    // Serial startup needs only one temporary stack. Each AP publishes
    // READY from its own idle stack, so the next AP can reuse this area.
    // The trampoline jumps to an extern "C" function (no call instruction).
    // Present an ABI-aligned stack with a dummy return slot.
    let mut stack = alloc::vec![0u8; AP_BOOT_STACK_SIZE + 16];
    let stack_top = ((stack.as_mut_ptr() as u64 + stack.len() as u64) & !15) - 8;
    let state = unsafe { AtomicU8::from_ptr(AP_COMM_READY as *mut u8) };

    let mut cpu_id: u8 = 1; // BSP is 0

    for proc_info in processors {
        if !proc_info.enabled || proc_info.apic_id == UNMAPPED
            || LAPIC_TO_CPU[proc_info.apic_id as usize].load(Ordering::Acquire) != UNMAPPED
        {
            continue; // Disabled, broadcast, BSP or duplicate MADT entry
        }
        if cpu_id as usize >= MAX_CPUS {
            crate::serial_println!("  SMP: capped at {} logical CPUs", MAX_CPUS);
            break;
        }

        crate::serial_verbose_println!("  SMP: Starting AP (APIC_ID={})...", proc_info.apic_id);

        // Set up communication area (64-bit values).
        // Write all data fields first, then issue a store fence to ensure
        // they are globally visible before the AP can observe them after SIPI.
        unsafe {
            core::ptr::write_volatile(AP_COMM_STACK as *mut u64, stack_top);
            core::ptr::write_volatile(AP_COMM_CR3 as *mut u64, cr3);
            core::ptr::write_volatile(AP_COMM_ENTRY as *mut u64, ap_entry as u64);
            core::ptr::write_volatile(AP_COMM_CPUID as *mut u32, cpu_id as u32);
            // Release fence: guarantee all data writes above are globally visible
            // before the ready flag is cleared and SIPI is sent.  The AP reads
            // these fields after starting — without this barrier the compiler
            // (or a weakly-ordered future target) could reorder the stores.
            core::sync::atomic::fence(Ordering::SeqCst);
            state.store(0, Ordering::Release);
        }

        crate::serial_verbose_println!(
            "  SMP: stack=[{:#018x}..{:#018x}] ({} KiB), CR3={:#018x}",
            stack_top - AP_BOOT_STACK_SIZE as u64,
            stack_top,
            AP_BOOT_STACK_SIZE / 1024,
            cr3
        );

        // Send INIT IPI
        crate::arch::x86::apic::send_init(proc_info.apic_id);

        // Wait 10ms
        delay_ms(10);

        // Send SIPI (twice, as per Intel spec)
        let vector_page = (AP_TRAMPOLINE_PHYS >> 12) as u8;
        crate::serial_verbose_println!("  SMP: Sending SIPI (vector_page={:#x})", vector_page);
        crate::arch::x86::apic::send_sipi(proc_info.apic_id, vector_page);
        delay_ms(1);
        crate::arch::x86::apic::send_sipi(proc_info.apic_id, vector_page);

        // A slow AP can queue behind a scheduler lock during idle
        // registration. Race cancellation against the AP's READY transition
        // atomically, so a late AP never enters the scheduler uncounted.
        let start = crate::arch::x86::pit::get_ticks();
        let ready = loop {
            if state.load(Ordering::Acquire) == 1 {
                break true;
            }
            if crate::arch::x86::pit::get_ticks().wrapping_sub(start)
                >= 2 * crate::arch::x86::pit::TICK_HZ
            {
                break state.compare_exchange(0, 2, Ordering::AcqRel, Ordering::Acquire) == Err(1);
            }
            core::hint::spin_loop();
        };

        if ready {
            CPU_COUNT.store(cpu_id + 1, Ordering::SeqCst);
            crate::serial_verbose_println!(
                "  SMP: AP (APIC_ID={}) started as CPU#{}",
                proc_info.apic_id,
                cpu_id
            );
            cpu_id += 1;
        } else {
            // The late AP may still read our shared trampoline mailbox.
            // Never free its stack or hand its logical ID to a second AP.
            core::mem::forget(stack);
            crate::serial_println!(
                "  SMP: AP (APIC_ID={}) failed to start, stopping enumeration",
                proc_info.apic_id
            );
            break;
        }
    }

    crate::serial_println!("  SMP: {} CPU(s) online ({} APs)", cpu_count(), cpu_count() - 1);
}

/// AP entry point — called by trampoline after switching to long mode.
/// Runs on the AP's own stack. Must never return.
extern "C" fn ap_entry() -> ! {
    // Acquire fence: ensure all communication-area reads below see the
    // data the BSP wrote before sending SIPI (pairs with the SeqCst fence
    // in start_aps() on the BSP side).
    core::sync::atomic::fence(Ordering::SeqCst);

    crate::arch::x86::apic::select_mode();

    // Read CPU ID first (trampoline wrote it before jumping here)
    let cpu_id = unsafe { core::ptr::read_volatile(AP_COMM_CPUID as *const u32) } as usize;
    // Establish the logical ID before *any* per-CPU work, including
    // serial tracing, heap allocations, power and virtualization setup.
    // The global RDPID fast path would otherwise see TSC_AUX = 0 (BSP).
    register_cpu(cpu_id as u8, crate::arch::x86::apic::lapic_id());
    init_cpu_index(cpu_id as u32);
    crate::debug_println!("  [SMP] AP#{}: ap_entry start", cpu_id);

    // Load the kernel's GDT (replace trampoline's minimal GDT)
    crate::arch::x86::gdt::reload();
    crate::debug_println!("  [SMP] AP#{}: GDT reloaded", cpu_id);

    // Load the kernel's IDT (AP starts with no valid IDT)
    crate::arch::x86::idt::reload();
    crate::debug_println!("  [SMP] AP#{}: IDT reloaded", cpu_id);

    // A migrating thread must see the same register file on every CPU.
    // Never publish an incompatible AP to the scheduler.
    if super::cpuid::HAS_XSAVE.load(Ordering::Acquire) && !super::cpuid::enable_xsave() {
        crate::serial_println!("SMP: AP#{} has an incompatible XSAVE layout", cpu_id);
        loop { unsafe { core::arch::asm!("cli", "hlt", options(nostack)); } }
    }

    // Program PAT MSR (must match BSP — all CPUs need identical PAT config)
    crate::arch::x86::pat::init();
    crate::debug_println!("  [SMP] AP#{}: PAT initialized", cpu_id);

    // Initialize per-CPU TSS (each AP gets its own TSS for correct RSP0)
    crate::arch::x86::tss::init_for_cpu(cpu_id);
    crate::debug_println!("  [SMP] AP#{}: TSS initialized", cpu_id);

    // Initialize this AP's LAPIC (starts periodic timer for scheduling)
    crate::arch::x86::apic::init_ap();
    crate::debug_println!("  [SMP] AP#{}: LAPIC initialized", cpu_id);

    crate::serial_verbose_println!(
        "  SMP: AP#{} entry point reached, LAPIC+TSS initialized",
        cpu_id
    );

    // Configure SYSCALL/SYSRET MSRs for this AP
    crate::arch::x86::syscall_msr::init_ap(cpu_id);
    crate::debug_println!("  [SMP] AP#{}: SYSCALL MSRs configured", cpu_id);

    // Enable SMEP on this AP (CPUID already detected by BSP; features() is global)
    crate::arch::x86::cpuid::enable_smep();
    crate::arch::x86::cpuid::enable_umip();
    crate::arch::x86::speculation::init_cpu(false);
    crate::arch::x86::cpuid::enable_write_protect();


    // Enable PCID on this AP (CR4.PCIDE is per-CPU, BSP already set the global state).
    // Without this, context_switch's `mov cr3, rax` with PCID bits would #GP.
    crate::memory::virtual_mem::enable_pcid();

    // Initialize per-AP power management (HWP / P-state)
    crate::arch::x86::power::init_ap();

    // Enable VMX/SVM on this AP core (global init already ran on BSP)
    crate::arch::x86::virt::per_cpu_init();

    crate::task::scheduler::register_ap_idle(cpu_id);
    let idle_kstack = crate::task::scheduler::idle_stack_top(cpu_id);
    assert!(crate::memory::stacks::plausible(idle_kstack), "missing AP idle stack");

    // This final transition must never use the temporary stack again,
    // including the frame pointer. Publish READY (0 -> 1) only after
    // switching RSP. If the BSP already cancelled (2), park with IF clear.
    // Otherwise wait for the BSP's online publication before enabling IRQs.
    unsafe {
        core::arch::asm!(
            "mov rsp, {stack}",
            "xor ebp, ebp",
            "lock cmpxchg byte ptr [{state}], cl",
            "jne 4f",
            "2:",
            "pause",
            "cmp byte ptr [{count}], {id}",
            "jbe 2b",
            "call {idle}",
            "ud2",
            "4:",
            "hlt",
            "jmp 4b",
            idle = sym crate::task::scheduler::idle_thread_entry,
            stack = in(reg) idle_kstack,
            state = in(reg) AP_COMM_READY,
            count = in(reg) &CPU_COUNT,
            id = in(reg_byte) cpu_id as u8,
            in("rax") 0u64,
            in("rcx") 1u64,
            options(noreturn)
        );
    }
}

/// Copy the AP trampoline code to physical address 0x8000.
fn install_trampoline() {
    // Include the pre-assembled trampoline binary (NASM flat binary)
    let trampoline: &[u8] = include_bytes!(env!("ANYOS_AP_TRAMPOLINE"));

    crate::serial_verbose_println!("  SMP: Trampoline size = {} bytes", trampoline.len());

    // Copy to physical address 0x8000 (identity-mapped)
    let dest = AP_TRAMPOLINE_PHYS as *mut u8;
    unsafe {
        // Kernel pages may use the no-execute bit, which is reserved until
        // this CPU has been told about it.
        let nx = (crate::arch::x86::cpuid::features().nx as u32) << 11;
        core::ptr::write_volatile((AP_COMM_BASE + 32) as *mut u32, nx);
        core::ptr::copy_nonoverlapping(trampoline.as_ptr(), dest, trampoline.len());
    }
}

static EXPECTED: AtomicU8 = AtomicU8::new(1);
/// Processors that the firmware lists. They start after the disks.
pub(crate) fn expect_cpus(count: usize) {
    EXPECTED.store(count.clamp(1, MAX_CPUS) as u8, Ordering::Relaxed);
}
pub(crate) fn expected_cpus() -> usize {
    EXPECTED.load(Ordering::Relaxed).into()
}

/// Get the number of online CPUs.
pub fn cpu_count() -> u8 {
    CPU_COUNT.load(Ordering::SeqCst)
}

#[inline(always)]
fn read_aux(mode: u8) -> u32 {
    let id: u32;
    if mode == RDPID {
        unsafe {
            core::arch::asm!(".byte 0xF3, 0x48, 0x0F, 0xC7, 0xF8", out("eax") id, options(nostack, nomem, preserves_flags));
        }
    } else if mode == RDTSCP {
        unsafe {
            core::arch::asm!("rdtscp", out("ecx") id, out("eax") _, out("edx") _,
                options(nostack, nomem, preserves_flags));
        }
    } else {
        return u32::MAX;
    }
    id
}

/// Get the current CPU's logical index (0 = BSP), including before SMP init.
#[inline]
pub fn current_cpu_id() -> u8 {
    let id = read_aux(aux_mode());
    if (id as usize) < MAX_CPUS {
        return id as u8;
    }

    if !crate::arch::x86::apic::is_initialized() {
        return 0; // Before APIC init, always BSP
    }

    // Medium path: LAPIC read + O(1) lookup table
    let lapic_id = crate::arch::x86::apic::lapic_id() as usize;
    let cpu = LAPIC_TO_CPU[lapic_id].load(Ordering::Acquire);
    if cpu == UNMAPPED { 0 } else { cpu }
}

/// Check if the current CPU is the BSP.
pub fn is_bsp() -> bool {
    current_cpu_id() == 0
}

/// Virtual address to invalidate in the TLB shootdown IPI handler.
/// `u64::MAX` means "full TLB flush" (invpcid/CR3 reload).
static TLB_FLUSH_VA: AtomicU64 = AtomicU64::new(u64::MAX);

/// PCID whose translations the shootdown targets. 0 = no specific PCID
/// (legacy full flush). With PCID + no-flush context switches, a process's
/// translations stay cached on every CPU it ever ran on — invalidating only
/// the receiving CPU's *current* PCID misses them. A nonzero value here lets
/// the receiver drop exactly the stale address space via INVPCID
/// single-context instead of nuking its whole TLB.
static TLB_FLUSH_PCID: AtomicU64 = AtomicU64::new(0);

/// Bitmask of logical CPUs that still need to acknowledge the TLB shootdown.
/// A mask (instead of a plain count) lets the timeout path re-send the IPI to
/// exactly the CPUs that have not flushed yet — re-sending to an already-acked
/// CPU with a counter would double-decrement and release the waiter while a
/// straggler still holds a stale translation.
static TLB_ACK_PENDING: AtomicU64 = AtomicU64::new(0);

/// Serializes concurrent TLB shootdown requests.
///
/// Without this lock, two CPUs calling `tlb_shootdown()` simultaneously can
/// corrupt `TLB_ACK_PENDING` (the second `store` overwrites the first), leading
/// to either indefinite waits or missed flushes.
static TLB_SHOOTDOWN_LOCK: AtomicBool = AtomicBool::new(false);

/// After this many spin iterations waiting for remote TLB ACKs, emit a
/// lock-free serial diagnostic and give up instead of freezing the machine.
const TLB_SHOOTDOWN_TIMEOUT_SPINS: u32 = 50_000_000;

#[inline(never)]
fn diag_putc(c: u8) {
    unsafe {
        while crate::arch::x86::port::inb(0x3FD) & 0x20 == 0 {
            core::hint::spin_loop();
        }
        crate::arch::x86::port::outb(0x3F8, c);
    }
}

fn diag_puts(s: &[u8]) {
    for &c in s {
        if c == b'\n' {
            diag_putc(b'\r');
        }
        diag_putc(c);
    }
}

fn diag_hex(mut n: u64) {
    diag_puts(b"0x");
    if n == 0 {
        diag_putc(b'0');
        return;
    }
    let mut buf = [0u8; 16];
    let mut i = 0usize;
    while n > 0 {
        let d = (n & 0xF) as u8;
        buf[i] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
        n >>= 4;
        i += 1;
    }
    while i > 0 {
        i -= 1;
        diag_putc(buf[i]);
    }
}

fn diag_dec(mut n: u32) {
    if n == 0 {
        diag_putc(b'0');
        return;
    }
    let mut buf = [0u8; 10];
    let mut i = 0usize;
    while n > 0 {
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        i += 1;
    }
    while i > 0 {
        i -= 1;
        diag_putc(buf[i]);
    }
}

/// Register the TLB shootdown IPI handler (IRQ 20 = INT 52).
/// Must be called after IDT is initialized (same time as halt IPI).
pub fn register_tlb_shootdown_ipi() {
    crate::arch::x86::irq::register_irq(20, tlb_shootdown_ipi_handler);
}

/// Per-CPU bitmap of PCIDs whose TLB entries must be flushed before this CPU
/// next switches onto them with the no-flush bit set. 4096 PCIDs / 64 = 64
/// words per CPU.
///
/// This is the asynchronous half of PCID-correct invalidation: a CPU that is
/// NOT currently running the modified address space cannot use its stale
/// entries until a context switch brings the PCID back — so instead of a
/// synchronous all-CPU IPI broadcast (which can wedge behind a CPU spinning
/// with interrupts disabled and freeze every munmap-ing process in the
/// system), the modifier just marks the PCID here and the scheduler flushes
/// it lazily right before the switch.
const PCID_PENDING_WORDS: usize = 4096 / 64;
static PCID_FLUSH_PENDING: [[AtomicU64; PCID_PENDING_WORDS]; MAX_CPUS] = {
    const WORD: AtomicU64 = AtomicU64::new(0);
    const ROW: [AtomicU64; PCID_PENDING_WORDS] = [WORD; PCID_PENDING_WORDS];
    [ROW; MAX_CPUS]
};

#[inline]
fn pcid_bit(pcid: u16) -> (usize, u64) {
    ((pcid as usize / 64) % PCID_PENDING_WORDS, 1u64 << (pcid % 64))
}

/// Mark `pcid` as needing a flush on every other CPU (lock-free, no IPI).
pub(crate) fn pcid_mark_flush_pending_all_cpus(pcid: u16) {
    let (word, bit) = pcid_bit(pcid);
    let me = current_cpu_id() as usize;
    let count = (cpu_count() as usize).min(MAX_CPUS);
    for cpu in 0..count {
        if cpu != me {
            PCID_FLUSH_PENDING[cpu][word].fetch_or(bit, Ordering::SeqCst);
        }
    }
}

/// Forget the user translations of all address spaces on all processors, for
/// pages that may be mapped in processes other than the current one.
pub(crate) fn flush_every_address_space() {
    let count = (cpu_count() as usize).min(MAX_CPUS);
    for word in PCID_FLUSH_PENDING[..count].iter().flatten() {
        word.store(u64::MAX, Ordering::SeqCst);
    }
    // A switch after this point flushes, everybody else gets the interrupt.
    unsafe {
        let cr3: u64;
        core::arch::asm!("mov {0}, cr3", "mov cr3, {0}", out(reg) cr3, options(nostack));
        let _ = cr3;
    }
    tlb_shootdown_full();
}

/// Consume the pending-flush bit for (`cpu`, `pcid`). Returns true when the
/// caller must flush the PCID before running on it. Called by the scheduler
/// with interrupts disabled immediately before the context switch.
pub fn pcid_take_pending_flush(cpu: usize, page_table: u64) -> bool {
    let pcid = (page_table & 0xFFF) as u16;
    // PCID 0 loads always flush in context_switch (no-flush is never used
    // with the fallback tag), so there is nothing to consume.
    if pcid == 0 || cpu >= MAX_CPUS {
        return false;
    }
    let (word, bit) = pcid_bit(pcid);
    PCID_FLUSH_PENDING[cpu][word].fetch_and(!bit, Ordering::AcqRel) & bit != 0
}

/// Flush all non-global TLB entries of `pcid` on the local CPU.
pub fn pcid_flush_local(page_table: u64) {
    let pcid = (page_table & 0xFFF) as u16;
    unsafe {
        if crate::arch::x86::cpuid::features().invpcid {
            invpcid_single_context(pcid);
        } else {
            // No INVPCID: toggle CR4.PGE — flushes every PCID incl. globals.
            let cr4: u64;
            core::arch::asm!("mov {}, cr4", out(reg) cr4, options(nostack, nomem));
            core::arch::asm!("mov cr4, {}", in(reg) cr4 & !(1u64 << 7), options(nostack, nomem));
            core::arch::asm!("mov cr4, {}", in(reg) cr4, options(nostack, nomem));
        }
    }
}

/// INVPCID type 1 (single-context): drop all non-global TLB entries tagged
/// with `pcid`, regardless of the CPU's current PCID.
#[inline]
unsafe fn invpcid_single_context(pcid: u16) {
    let desc: [u64; 2] = [(pcid & 0xFFF) as u64, 0];
    core::arch::asm!(
        "invpcid {ty}, [{desc}]",
        ty = in(reg) 1u64,
        desc = in(reg) desc.as_ptr(),
        options(nostack)
    );
}

/// A lock owner can be waiting for this CPU's invalidation acknowledgement.
/// Call only with IF clear. Service just the mailbox, without sending an EOI.
/// The real IPI may still arrive later and will recheck the pending bit.
#[inline]
pub(crate) fn poll_tlb_shootdown() {
    if TLB_ACK_PENDING.load(Ordering::Relaxed) != 0 {
        tlb_shootdown_ipi_handler(0);
    }
}

/// Called with interrupts disabled. CR3 only invalidates the current PCID.
/// A shared kernel mapping can have translations under every process tag.
unsafe fn flush_local_contexts() {
    if crate::memory::virtual_mem::pcid_enabled() {
        let cr4: u64;
        core::arch::asm!("mov {}, cr4", out(reg) cr4, options(nostack));
        core::arch::asm!("mov cr4, {}", in(reg) cr4 ^ (1u64 << 7), options(nostack));
        core::arch::asm!("mov cr4, {}", in(reg) cr4, options(nostack));
    } else {
        let cr3: u64;
        core::arch::asm!("mov {}, cr3", out(reg) cr3, options(nostack));
        core::arch::asm!("mov cr3, {}", in(reg) cr3, options(nostack));
    }
}

/// Retire non-global kernel mappings before reusing their physical frames.
/// Keep the sender on the same CPU until all other CPUs have acknowledged.
pub(crate) fn flush_shared_kernel_mappings() {
    let saved = crate::arch::hal::save_and_disable_interrupts();
    unsafe { flush_local_contexts() };
    tlb_shootdown_full();
    crate::arch::hal::restore_interrupt_state(saved);
}

/// IRQ 20 handler: invalidate the TLB entry for `TLB_FLUSH_VA` and acknowledge.
fn tlb_shootdown_ipi_handler(_irq: u8) {
    // A retry or a contender that serviced its own request can leave an
    // extra IPI in the APIC. Synchronize with publication of the target mask
    // before sampling the payload. Only the target CPU clears its own bit.
    let my_bit = 1u64 << current_cpu_id();
    if TLB_ACK_PENDING.load(Ordering::Acquire) & my_bit == 0 {
        return;
    }
    let va = TLB_FLUSH_VA.load(Ordering::Acquire);
    let pcid = TLB_FLUSH_PCID.load(Ordering::Acquire) as u16;
    unsafe {
        if va == u64::MAX {
            if pcid != 0
                && crate::memory::virtual_mem::pcid_enabled()
                && crate::arch::x86::cpuid::features().invpcid
            {
                // Targeted: drop only the modified address space's entries;
                // every other process keeps its warm TLB. The lazy pending
                // bit set by the sender is satisfied by this flush too.
                let me = current_cpu_id() as usize;
                if me < MAX_CPUS {
                    let (word, bit) = pcid_bit(pcid);
                    PCID_FLUSH_PENDING[me][word].fetch_and(!bit, Ordering::AcqRel);
                }
                // A concurrent mark after this point must survive for the
                // next context switch.
                invpcid_single_context(pcid);
            } else {
                flush_local_contexts();
            }
        } else {
            core::arch::asm!("invlpg [{}]", in(reg) va, options(nostack, preserves_flags));
        }
    }
    TLB_ACK_PENDING.fetch_and(!my_bit, Ordering::AcqRel);
}

/// Send a TLB shootdown IPI to all other online CPUs and wait for acknowledgment.
///
/// `va` is the virtual address to invalidate.  Pass `u64::MAX` to request a
/// full TLB flush on each remote CPU.  The caller must have already performed
/// its own `invlpg` (or CR3 reload) for the same address.
///
/// Do not hold locks needed by another target CPU. Concurrent initiators
/// service one another's invalidations even while interrupts are masked.
pub fn tlb_shootdown(va: u64) {
    tlb_shootdown_mask(va, u64::MAX);
}

/// Invalidate every TLB entry of `pcid` on all CPUs — without a synchronous
/// all-CPU broadcast.
///
/// Under PCID with no-flush context switches a process's translations stay
/// alive on every CPU it ever ran on. Correctness needs all of them gone,
/// but only the CPUs *currently running* the address space can use the stale
/// entries right now — every other CPU must pass through a context switch
/// first. So: mark the PCID flush-pending on all CPUs (lock-free, consumed
/// by the scheduler right before the switch via `pcid_take_pending_flush`),
/// and send the synchronous IPI only to the active CPUs. A synchronous
/// broadcast to ALL CPUs is exactly the "most fragile SMP path" the old
/// munmap code warned about: one CPU spinning with interrupts disabled
/// stalls the shootdown lock and freezes every munmap-ing process behind it.
pub fn tlb_shootdown_pcid(pcid: u16) {
    if pcid == 0 {
        // Fallback tag: switch-in always flushes PCID 0, only currently
        // running CPUs matter.
        let mask = crate::task::scheduler::current_pd_active_cpu_mask();
        tlb_shootdown_mask_pcid(u64::MAX, mask, 0);
        return;
    }
    pcid_mark_flush_pending_all_cpus(pcid);
    core::sync::atomic::fence(Ordering::SeqCst);
    // Mask snapshot AFTER marking: a CPU switching onto this PCID
    // concurrently either shows up in the mask (gets the IPI) or performs
    // its switch after the mark (consumes the pending bit). Either way no
    // CPU runs the address space with stale entries.
    let mask = crate::task::scheduler::current_pd_active_cpu_mask();
    tlb_shootdown_mask_pcid(u64::MAX, mask, pcid);
}

/// Send a TLB shootdown IPI to a selected set of CPUs and wait for
/// acknowledgment. `cpu_mask` uses logical CPU IDs; the current CPU is skipped
/// because callers have already flushed locally.
pub fn tlb_shootdown_mask(va: u64, cpu_mask: u64) {
    tlb_shootdown_mask_pcid(va, cpu_mask, 0);
}

fn tlb_shootdown_mask_pcid(va: u64, cpu_mask: u64, pcid: u16) {
    if !crate::arch::x86::apic::is_initialized() {
        return; // Single-CPU or APIC not yet up
    }
    let count = cpu_count() as u32;
    if count <= 1 {
        return; // Nothing to shoot down
    }

    // A timer or reschedule IPI must not deschedule the owner of the
    // single global mailbox. In particular, exit_group may retire a
    // preempted thread permanently, stranding the lock after the last ACK.
    let irq_state = crate::arch::hal::save_and_disable_interrupts();
    let my_cpu = current_cpu_id();
    // count is in 2..=64. Avoid shifting by 64 at full capacity.
    let online_mask = u64::MAX >> (u64::BITS - count);
    let target_mask = cpu_mask & online_mask & !(1u64 << my_cpu);
    if target_mask == 0 {
        crate::arch::hal::restore_interrupt_state(irq_state);
        return;
    }

    // Serialize concurrent shootdowns.  Without this, two CPUs can corrupt
    // TLB_ACK_PENDING (store/store race → lost bits → missed flushes).
    while TLB_SHOOTDOWN_LOCK.load(Ordering::Relaxed)
        || TLB_SHOOTDOWN_LOCK
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
    {
        poll_tlb_shootdown();
        core::hint::spin_loop();
    }

    TLB_FLUSH_VA.store(va, Ordering::Release);
    TLB_FLUSH_PCID.store(pcid as u64, Ordering::Release);
    TLB_ACK_PENDING.store(target_mask, Ordering::Release);

    // Ensure the stores are visible to other CPUs before IPIs arrive
    core::sync::atomic::fence(Ordering::SeqCst);

    let send_ipis = |mut mask: u64| {
        while mask != 0 {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            let lapic_id = CPU_TO_LAPIC[i].load(Ordering::Relaxed);
            crate::arch::x86::apic::send_ipi(lapic_id, crate::arch::x86::apic::VECTOR_IPI_TLB);
        }
    };
    send_ipis(target_mask);

    // Spin until all remote CPUs have acknowledged. On timeout, re-send the
    // IPI to exactly the CPUs that have not acked (the original IPI may have
    // been lost). Continuing with a stale remote TLB entry is NOT an option:
    // the page may be reused by another process, and the straggler CPU would
    // silently read/write foreign memory. If the stragglers stay silent
    // through all retries, the machine state is no longer trustworthy — halt
    // loudly instead of corrupting memory quietly.
    const TLB_SHOOTDOWN_MAX_RETRIES: u32 = 4;
    let mut retries = 0u32;
    let mut spin_count = 0u32;
    while TLB_ACK_PENDING.load(Ordering::Acquire) != 0 {
        core::hint::spin_loop();
        spin_count = spin_count.saturating_add(1);
        if spin_count >= TLB_SHOOTDOWN_TIMEOUT_SPINS {
            let pending = TLB_ACK_PENDING.load(Ordering::Acquire);
            diag_puts(b"\n!!! TLB SHOOTDOWN TIMEOUT cpu=");
            diag_dec(my_cpu as u32);
            diag_puts(b" pending_mask=");
            diag_hex(pending);
            diag_puts(b" va=");
            diag_hex(va);
            diag_puts(b" retry=");
            diag_dec(retries);
            diag_putc(b'\n');
            retries += 1;
            if retries > TLB_SHOOTDOWN_MAX_RETRIES {
                panic!(
                    "TLB shootdown: CPUs {:#x} unresponsive after {} retries (va={:#x}) — \
                     cannot guarantee TLB coherence, stale translations would corrupt memory",
                    pending, TLB_SHOOTDOWN_MAX_RETRIES, va
                );
            }
            send_ipis(pending);
            spin_count = 0;
        }
    }

    TLB_SHOOTDOWN_LOCK.store(false, Ordering::Release);
    crate::arch::hal::restore_interrupt_state(irq_state);
}

/// Batch TLB shootdown: invalidates ALL TLB entries on remote CPUs.
/// More efficient than N individual shootdowns when unmapping many pages.
/// Use `tlb_shootdown(u64::MAX)` which triggers a full CR3 reload on receivers.
#[inline]
pub fn tlb_shootdown_full() {
    tlb_shootdown(u64::MAX);
}

/// Register the reschedule IPI handler (IRQ 22 = INT 54).
/// Must be called after IDT is initialized.
pub fn register_resched_ipi() {
    crate::arch::x86::irq::register_irq(22, resched_ipi_handler);
}

/// IRQ 22 handler: force an immediate scheduler pass on this CPU.
///
/// This is used to wake idle remote CPUs promptly when new work is queued for
/// their run queue, instead of waiting for the next local timer tick.
fn resched_ipi_handler(_irq: u8) {
    super::power::quiet::match_timer();
    crate::task::scheduler::schedule_from_ipi();
}

/// Register the halt IPI handler (IRQ 21 = INT 53).
/// Must be called after IDT is initialized.
pub fn register_halt_ipi() {
    crate::arch::x86::irq::register_irq(21, halt_ipi_handler);
}

/// IRQ 21 handler: halt this CPU permanently.
/// Triggered by `halt_other_cpus()` via IPI during panic/fatal exception.
fn halt_ipi_handler(_irq: u8) {
    if super::s3::park() {
        return;
    }
    unsafe {
        core::arch::asm!("cli");
    }
    HALTED.fetch_add(1, Ordering::Release);
    loop {
        unsafe {
            core::arch::asm!("hlt");
        }
    }
}

/// Processors that `halt_other_cpus` has stopped
static HALTED: AtomicU32 = AtomicU32::new(0);

/// Wait until the others stand still. Until then their threads go on. One
/// that does not answer must not keep the computer on.
pub(crate) fn wait_for_halted_cpus() {
    if !crate::arch::x86::apic::is_initialized() {
        return;
    }
    let others = cpu_count().saturating_sub(1) as u32;
    let start = super::pit::rdtsc();
    let limit = super::pit::tsc_hz() / 5;
    while HALTED.load(Ordering::Acquire) < others {
        if super::pit::rdtsc().wrapping_sub(start) > limit {
            crate::serial_println!("kernel: {} of {} other processors stopped", HALTED.load(Ordering::Relaxed), others);
            return;
        }
        core::hint::spin_loop();
    }
}

/// Halt all other CPUs by sending a halt IPI to each one.
/// Used during panic/fatal exception to prevent cascading crashes
/// and serial output interleaving.
pub fn halt_other_cpus() {
    if !crate::arch::x86::apic::is_initialized() {
        return; // Single CPU or APIC not ready
    }
    interrupt_others(crate::arch::x86::apic::VECTOR_IPI_HALT);
}
pub(super) fn interrupt_others(vector: u8) {
    let my_cpu = current_cpu_id();
    let count = cpu_count();

    for i in 0..count as usize {
        if i as u8 == my_cpu {
            continue;
        }
        let lapic_id = CPU_TO_LAPIC[i].load(Ordering::Relaxed);
        crate::arch::x86::apic::send_ipi(lapic_id, vector);
    }
}

/// Every other CPU looks at its work again.
pub(crate) fn resched_others() {
    for cpu in 0..cpu_count() as usize {
        resched_cpu(cpu);
    }
}

/// Request a remote CPU to run the scheduler immediately.
///
/// Used when a thread becomes runnable on another CPU and we don't want that
/// CPU to sleep in `hlt` until its next local timer interrupt.
pub fn resched_cpu(cpu_id: usize) {
    let count = cpu_count() as usize;
    if cpu_id >= count {
        return;
    }
    // A device interrupt that ends an idle wait returns straight to `hlt`.
    // Without an interrupt of its own the CPU would start the thread it just
    // woke only at the next timer tick, up to 1 ms later. A running thread is
    // left alone, it reaches a scheduling point by itself.
    if cpu_id == current_cpu_id() as usize && crate::task::scheduler::cpu_has_active_thread(cpu_id) {
        return;
    }
    let lapic_id = CPU_TO_LAPIC[cpu_id].load(Ordering::Relaxed);
    crate::arch::x86::apic::send_ipi(lapic_id, crate::arch::x86::apic::VECTOR_IPI_RESCHED);
}

fn delay_ms(ms: u32) {
    let pit_hz = crate::arch::x86::pit::TICK_HZ;
    let ms_per_tick = 1000 / pit_hz;
    let ticks = ms / ms_per_tick;
    let ticks = if ticks == 0 { 1 } else { ticks };
    let start = crate::arch::x86::pit::get_ticks();
    while crate::arch::x86::pit::get_ticks().wrapping_sub(start) < ticks {
        core::hint::spin_loop();
    }
}
