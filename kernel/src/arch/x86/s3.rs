// SPDX-License-Identifier: MIT
//! Suspend to RAM. Every CPU stores its registers and stops where it is. The
//! firmware starts the first CPU again at the trampoline of the additional
//! CPUs, and each of them goes on behind `anyos_cpu_suspend`.
//!
//! The caller has stopped the applications. From `enter` on only the first
//! CPU runs, without interrupts, so device state does not change under it.
use super::{apic, cpuid, gdt, idt, ioapic, pat, pit, port, smp, syscall_msr};
use crate::drivers::pci;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

const TSC: u32 = 0x10;
const TSC_ADJUST: u32 = 0x3B;
const EFER: u32 = 0xC000_0080;
/// SYSENTER, STAR, LSTAR, CSTAR, SFMASK and the bases of FS and GS
const REGISTERS: [u32; 10] = [
    0x174, 0x175, 0x176, 0xC000_0081, 0xC000_0082, 0xC000_0083, 0xC000_0084,
    0xC000_0100, 0xC000_0101, 0xC000_0102,
];
const FIXED_RANGES: [u32; 11] =
    [0x250, 0x258, 0x259, 0x268, 0x269, 0x26A, 0x26B, 0x26C, 0x26D, 0x26E, 0x26F];

core::arch::global_asm!(
    // (stack slot, function, argument) -> 0 the function came back, 1 woken
    ".global anyos_cpu_suspend",
    "anyos_cpu_suspend:",
    "push rbp", "push rbx", "push r12", "push r13", "push r14", "push r15",
    "pushfq",
    "mov [rdi], rsp",
    "mov rdi, rdx",
    "call rsi",
    "xor eax, eax",
    "jmp 2f",
    ".global anyos_cpu_continue",
    "anyos_cpu_continue:",
    "mov rsp, rdi",
    "mov eax, 1",
    "2:",
    "popfq",
    "pop r15", "pop r14", "pop r13", "pop r12", "pop rbx", "pop rbp",
    "ret",
);
extern "C" {
    fn anyos_cpu_suspend(slot: *mut u64, f: extern "C" fn(u64), arg: u64) -> u64;
    fn anyos_cpu_continue(rsp: u64) -> !;
}

macro_rules! read_register {
    ($name:literal) => {{
        let v: u64;
        core::arch::asm!(concat!("mov {}, ", $name), out(reg) v, options(nostack, nomem, preserves_flags));
        v
    }};
}
macro_rules! write_register {
    ($name:literal, $v:expr) => {
        core::arch::asm!(concat!("mov ", $name, ", {}"), in(reg) $v, options(nostack, preserves_flags))
    };
}
unsafe fn rdmsr(msr: u32) -> u64 {
    super::virt::rdmsr(msr)
}
unsafe fn wrmsr(msr: u32, value: u64) {
    super::virt::wrmsr(msr, value)
}

#[derive(Clone, Copy)]
struct Ranges {
    kind: u64,
    fixed: [u64; 11],
    variable: [u64; 32],
}
impl Ranges {
    const EMPTY: Self = Self { kind: 0, fixed: [0; 11], variable: [0; 32] };
    fn supported() -> bool {
        cpuid::cpuid(1, 0).3 & 1 << 12 != 0
    }
    unsafe fn read() -> Self {
        let mut r = Self::EMPTY;
        if !Self::supported() {
            return r;
        }
        let caps = rdmsr(0xFE);
        r.kind = rdmsr(0x2FF);
        if caps & 1 << 8 != 0 {
            for (v, msr) in r.fixed.iter_mut().zip(FIXED_RANGES) {
                *v = rdmsr(msr);
            }
        }
        for i in 0..((caps & 0xFF) as usize * 2).min(32) {
            r.variable[i] = rdmsr(0x200 + i as u32);
        }
        r
    }
    /// Firmware normally restores these. Correct a CPU that differs.
    unsafe fn restore(&self) {
        let now = Self::read();
        if !Self::supported()
            || (now.kind, now.fixed, now.variable) == (self.kind, self.fixed, self.variable)
        {
            return;
        }
        let caps = rdmsr(0xFE);
        let cr0 = read_register!("cr0");
        write_register!("cr0", (cr0 | 1 << 30) & !(1 << 29));
        core::arch::asm!("wbinvd", options(nostack));
        wrmsr(0x2FF, self.kind & !(1 << 11));
        if caps & 1 << 8 != 0 {
            for (v, msr) in self.fixed.iter().zip(FIXED_RANGES) {
                wrmsr(msr, *v);
            }
        }
        for i in 0..((caps & 0xFF) as usize * 2).min(32) {
            wrmsr(0x200 + i as u32, self.variable[i]);
        }
        wrmsr(0x2FF, self.kind);
        core::arch::asm!("wbinvd", options(nostack));
        write_register!("cr0", cr0);
        write_register!("cr3", read_register!("cr3"));
    }
}

#[repr(C, align(64))]
struct Cpu {
    fpu: [u8; crate::task::thread::FPU_STATE_SIZE],
    rsp: u64,
    cr0: u64,
    cr2: u64,
    cr3: u64,
    cr4: u64,
    efer: u64,
    debug: [u64; 5],
    registers: [u64; REGISTERS.len()],
    ranges: Ranges,
    apic: apic::Saved,
}
static mut CPUS: [Cpu; smp::MAX_CPUS] = [const {
    Cpu {
        fpu: [0; crate::task::thread::FPU_STATE_SIZE], rsp: 0, cr0: 0, cr2: 0, cr3: 0, cr4: 0, efer: 0, debug: [0; 5],
        registers: [0; REGISTERS.len()], ranges: Ranges::EMPTY, apic: apic::Saved::EMPTY,
    }
}; smp::MAX_CPUS];

fn xsave() -> bool {
    cpuid::HAS_XSAVE.load(Ordering::Acquire)
}
impl Cpu {
    unsafe fn save(&mut self) {
        self.cr0 = read_register!("cr0");
        self.cr2 = read_register!("cr2");
        self.cr3 = read_register!("cr3");
        self.cr4 = read_register!("cr4");
        self.efer = rdmsr(EFER);
        self.debug = [
            read_register!("dr0"), read_register!("dr1"), read_register!("dr2"),
            read_register!("dr3"), read_register!("dr7"),
        ];
        for (v, msr) in self.registers.iter_mut().zip(REGISTERS) {
            *v = rdmsr(msr);
        }
        self.ranges = Ranges::read();
        self.apic = apic::save();
        // The registers may still belong to a thread that ran here last.
        core::arch::asm!("clts", options(nostack));
        let p = self.fpu.as_mut_ptr();
        if xsave() {
            core::arch::asm!("xsave64 [{}]", in(reg) p, in("eax") cpuid::user_xstate_mask(), in("edx") 0, options(nostack));
        } else {
            core::arch::asm!("fxsave64 [{}]", in(reg) p, options(nostack));
        }
        write_register!("cr0", self.cr0);
    }
    /// On the page tables of the kernel. This CPU knows nothing of anyOS yet.
    unsafe fn restore(&self, cpu: usize) {
        wrmsr(EFER, self.efer);
        pat::program();
        // PCIDE needs a CR3 without a number, which the trampoline has loaded.
        write_register!("cr4", self.cr4);
        write_register!("cr3", self.cr3);
        gdt::reload();
        idt::reload();
        super::tss::load(cpu);
        for (v, msr) in self.registers.iter().zip(REGISTERS) {
            wrmsr(msr, *v);
        }
        super::speculation::init_cpu(false);
        smp::restore_index(cpu as u32);
        self.ranges.restore();
        core::arch::asm!("clts", options(nostack));
        let p = self.fpu.as_ptr();
        if xsave() {
            core::arch::asm!("xsetbv", in("ecx") 0, in("eax") cpuid::user_xstate_mask(), in("edx") 0, options(nostack));
            core::arch::asm!("xrstor64 [{}]", in(reg) p, in("eax") cpuid::user_xstate_mask(), in("edx") 0, options(nostack));
        } else {
            core::arch::asm!("fxrstor64 [{}]", in(reg) p, options(nostack));
        }
        write_register!("cr0", self.cr0);
        write_register!("cr2", self.cr2);
        write_register!("dr0", self.debug[0]);
        write_register!("dr1", self.debug[1]);
        write_register!("dr2", self.debug[2]);
        write_register!("dr3", self.debug[3]);
        write_register!("dr7", self.debug[4]);
        let shift = CLOCK_SHIFT.load(Ordering::Acquire);
        if shift != 0 {
            if has_adjust() {
                wrmsr(TSC_ADJUST, rdmsr(TSC_ADJUST).wrapping_add(shift));
            } else {
                wrmsr(TSC, pit::rdtsc().wrapping_add(shift));
            }
        }
        apic::restore(&self.apic);
    }
}
fn has_adjust() -> bool {
    cpuid::cpuid(0, 0).0 >= 7 && cpuid::cpuid(7, 0).1 & 2 != 0
}

/// What the time stamp counters lost while they had no power
static CLOCK_SHIFT: AtomicU64 = AtomicU64::new(0);
static STOPPED_AT: AtomicU64 = AtomicU64::new(0);
static STOPPED_CLOCK: AtomicU32 = AtomicU32::new(0);

fn seconds_of_day() -> u32 {
    let t = crate::drivers::rtc::read_time();
    (t.hours as u32 * 60 + t.minutes as u32) * 60 + t.seconds as u32
}
/// Uptime goes on through the rest, as it does in the lighter sleep.
fn measure_rest() {
    let (now, before) = (pit::rdtsc(), STOPPED_AT.load(Ordering::Relaxed));
    let day = 24 * 60 * 60;
    let rest = (seconds_of_day() + day - STOPPED_CLOCK.load(Ordering::Relaxed)) % day;
    let target = before + rest as u64 * pit::tsc_hz();
    // A counter that kept its power is more precise than the clock.
    let kept = now >= before && now - before + 3 * pit::tsc_hz() >= rest as u64 * pit::tsc_hz();
    CLOCK_SHIFT.store(if kept { 0 } else { target.wrapping_sub(now) }, Ordering::Release);
}

#[repr(align(16))]
struct Stack([u8; 16384]);
static mut WAKE_STACK: Stack = Stack([0; 16384]);

/// First code of a CPU after the trampoline, on a borrowed stack
extern "C" fn woken() -> ! {
    unsafe {
        let cpu = smp::trampoline_cpu();
        if cpu == 0 {
            // The counter is needed to measure, so its own shift comes last.
            CLOCK_SHIFT.store(0, Ordering::Release);
            measure_rest();
        }
        let state = &*(&raw const CPUS[cpu]);
        state.restore(cpu);
        anyos_cpu_continue(state.rsp)
    }
}
fn stack_top() -> u64 {
    (&raw const WAKE_STACK) as u64 + size_of::<Stack>() as u64 - 8
}

// ── The other CPUs ──────────────────────────────────────────────────────────

static PARKING: AtomicBool = AtomicBool::new(false);
static PARKED: AtomicU64 = AtomicU64::new(0);
static BACK: AtomicU64 = AtomicU64::new(0);

/// Called by the halt interrupt. False if this is not about sleep.
pub(super) fn park() -> bool {
    if !PARKING.load(Ordering::Acquire) {
        return false;
    }
    extern "C" fn stop(bit: u64) {
        unsafe { core::arch::asm!("wbinvd", options(nostack)) };
        PARKED.fetch_or(bit, Ordering::AcqRel);
        loop {
            unsafe { core::arch::asm!("cli", "hlt", options(nostack)) };
        }
    }
    let cpu = smp::current_cpu_id() as usize;
    unsafe {
        super::virt::per_cpu_stop();
        let state = &mut *(&raw mut CPUS[cpu]);
        state.save();
        anyos_cpu_suspend(&mut state.rsp, stop, 1 << cpu);
        super::virt::per_cpu_restart();
    }
    BACK.fetch_or(1 << cpu, Ordering::AcqRel);
    while PARKING.load(Ordering::Acquire) {
        core::hint::spin_loop();
    }
    super::power::init_ap();
    true
}
fn wait_for(mask: &AtomicU64, want: u64, ms: u64) -> bool {
    let start = pit::rdtsc();
    while mask.load(Ordering::Acquire) & want != want {
        if pit::rdtsc().wrapping_sub(start) > pit::tsc_hz() / 1000 * ms {
            return false;
        }
        core::hint::spin_loop();
    }
    true
}

// ── Chips of the board ──────────────────────────────────────────────────────

struct Function {
    at: (u8, u8, u8),
    bridge: bool,
    config: [u32; 64],
}
/// Routing of interrupts and ports in the bridge to the ISA devices
const LPC: core::ops::Range<usize> = 0x60 / 4..0x94 / 4;

impl Function {
    fn read(&self, dword: usize) -> u32 {
        pci::pci_config_read32(self.at.0, self.at.1, self.at.2, dword as u8 * 4)
    }
    fn put(&self, dword: usize, value: u32) {
        if self.read(dword) != value {
            pci::pci_config_write32(self.at.0, self.at.1, self.at.2, dword as u8 * 4, value);
        }
    }
    fn capabilities(&self) -> impl Iterator<Item = (u8, usize)> + '_ {
        let byte = |o: usize| (self.config[o / 4] >> (o % 4 * 8)) as u8;
        let mut at = if self.config[1] & 1 << 20 != 0 { byte(0x34) as usize & !3 } else { 0 };
        let mut left = 48;
        core::iter::from_fn(move || {
            if at < 0x40 || left == 0 {
                return None;
            }
            left -= 1;
            let found = (byte(at), at / 4);
            at = byte(at + 1) as usize & !3;
            Some(found)
        })
    }
    fn restore(&self) {
        // Devices behind a port need a while after the power is back.
        let start = pit::rdtsc();
        while self.read(0) != self.config[0] {
            if pit::rdtsc().wrapping_sub(start) > pit::tsc_hz() {
                return;
            }
            core::hint::spin_loop();
        }
        // Full power first. A device may forget its registers on the way.
        for (_, at) in self.capabilities().filter(|c| c.0 == 1) {
            if self.read(at + 1) & 3 != 0 {
                self.put(at + 1, self.config[at + 1] & !(3 | 1 << 15));
                pit::delay_ms(10);
            }
        }
        for dword in 4..16 {
            // Bridge: the status half of these is cleared by writing it.
            let keep = if self.bridge && dword == 7 { 0xFFFF } else { u32::MAX };
            self.put(dword, self.config[dword] & keep);
        }
        for (kind, at) in self.capabilities() {
            match kind {
                5 => {
                    let words = [3, 4, 5, 6][(self.config[at] >> 23 & 1) as usize
                        | (self.config[at] >> 24 & 1) as usize * 2];
                    for i in 1..words {
                        self.put((at + i).min(63), self.config[(at + i).min(63)]);
                    }
                    self.put(at, self.config[at]);
                }
                0x10 => {
                    for i in [2, 4, 6, 7, 10, 12] {
                        if at + i < 64 {
                            self.put(at + i, self.config[at + i] & 0xFFFF);
                        }
                    }
                }
                0x11 => self.put(at, self.config[at]),
                _ => {}
            }
        }
        if self.config[2] >> 16 == 0x0601 {
            for dword in LPC {
                self.put(dword, self.config[dword]);
            }
        }
        self.put(1, self.config[1] & 0xFFFF);
    }
}

pub(crate) struct Board {
    functions: Vec<Function>,
    lines: ioapic::Saved,
    triggers: [u8; 2],
}
impl Board {
    /// Memory is allocated here, before the other CPUs stop.
    fn new() -> Self {
        let functions = pci::devices()
            .iter()
            .map(|d| {
                let mut f = Function {
                    at: (d.bus, d.device, d.function),
                    bridge: d.class_code == 6 && d.subclass == 4,
                    config: [0; 64],
                };
                f.config = core::array::from_fn(|i| f.read(i));
                f
            })
            .collect();
        Self { functions, lines: ioapic::Saved::new(), triggers: [0; 2] }
    }
    fn save(&mut self) {
        for f in &mut self.functions {
            f.config = core::array::from_fn(|i| f.read(i));
        }
        self.lines.fill();
        self.triggers = unsafe { [port::inb(0x4D0), port::inb(0x4D1)] };
    }
    fn restore(&self) {
        super::pic::init();
        ioapic::disable_legacy_pic();
        unsafe {
            port::outb(0x4D0, self.triggers[0]);
            port::outb(0x4D1, self.triggers[1]);
        }
        self.lines.restore();
        pit::init();
        crate::drivers::serial::init();
        for f in &self.functions {
            f.restore();
        }
    }
}

extern "C" {
    fn anyos_sleep_enter(state: u32) -> u32;
    fn anyos_sleep_leave(state: u32);
}

/// Sleep until the firmware wakes the computer. On the first CPU, called by
/// the thread that owns the interpreter. True after a real sleep. If somebody
/// woke the computer meanwhile, everything starts again without one.
#[inline(never)]
pub(crate) fn enter(devices: &crate::drivers::suspend::Set) -> bool {
    extern "C" fn sleep(_: u64) {
        unsafe {
            core::arch::asm!("wbinvd", options(nostack));
            anyos_sleep_enter(3);
        }
    }
    CLOCK_SHIFT.store(0, Ordering::Release);
    let mut board = Board::new();
    let others = (u64::MAX >> (64 - smp::cpu_count().max(1) as u32)) & !1;
    let interrupts = crate::arch::hal::save_and_disable_interrupts();
    debug_assert!(smp::is_bsp());
    PARKED.store(0, Ordering::Release);
    BACK.store(0, Ordering::Release);
    PARKING.store(true, Ordering::Release);
    smp::interrupt_others(apic::VECTOR_IPI_HALT);
    if !wait_for(&PARKED, others, 1000) {
        // Nobody has lost anything: those that stopped only need a start.
        let parked = PARKED.load(Ordering::Acquire);
        smp::start_again(parked, woken as u64, stack_top(), &BACK);
        PARKING.store(false, Ordering::Release);
        crate::arch::hal::restore_interrupt_state(interrupts);
        crate::serial_println!("[sleep] a CPU did not stop ({:#x} of {:#x})", parked, others);
        return false;
    }
    let (ready, stopped) = devices.stop();
    let mut slept = false;
    if ready && !super::acpi_pm::sleep::called() {
        board.save();
        STOPPED_AT.store(pit::rdtsc(), Ordering::Relaxed);
        STOPPED_CLOCK.store(seconds_of_day(), Ordering::Relaxed);
        unsafe {
            super::virt::per_cpu_stop();
            let state = &mut *(&raw mut CPUS[0]);
            state.save();
            smp::prepare_trampoline(0, woken as u64, stack_top());
            slept = anyos_cpu_suspend(&mut state.rsp, sleep, 0) == 1;
            super::virt::per_cpu_restart();
            anyos_sleep_leave(3);
        }
        if slept {
            board.restore();
        }
    }
    let missing = smp::start_again(others, woken as u64, stack_top(), &BACK);
    devices.start(stopped);
    PARKING.store(false, Ordering::Release);
    super::power::init_ap();
    crate::arch::hal::restore_interrupt_state(interrupts);
    if missing != 0 {
        // Threads that ran there are lost. Continuing would corrupt data.
        panic!("CPUs {:#x} did not return from sleep", missing);
    }
    slept
}
