//! The x86-64 interrupt descriptor table and the stack frame shared with assembly.
//! Boot code installs the gates once and each application processor reloads them.
//! The assembly stubs enter the exception and IRQ handlers re-exported here.

mod crash;
mod exceptions;
mod irq;
mod page_fault;

pub use crash::bad_kernel_iret_recovery;
pub(crate) use crash::finish_fault_recovery;
pub use exceptions::isr_handler;
pub use irq::irq_handler;

use core::arch::asm;
use core::mem::size_of;

/// Total IDT entries (covers the full x86 interrupt vector range).
const IDT_ENTRIES: usize = 256;

/// Saved DS/ES from the ISR/IRQ stub entry — captured BEFORE the stub
/// overwrites them with kernel segment 0x10.  Used by the #GP handler to
/// diagnose null-DS faults in 32-bit compat mode.
#[no_mangle]
pub static mut SAVED_FAULT_DS: u16 = 0;
#[no_mangle]
pub static mut SAVED_FAULT_ES: u16 = 0;

/// GDT selector for Ring 0 code segment.
const KERNEL_CODE_SEG: u16 = 0x08;

/// x86-64 IDT entry (16 bytes).
#[repr(C, packed)]
#[derive(Copy, Clone)]
struct IdtEntry {
    offset_low: u16,  // Handler address bits 0-15
    selector: u16,    // Kernel code segment selector
    ist: u8,          // IST index (bits 0-2), zero (bits 3-7)
    type_attr: u8,    // Gate type and attributes
    offset_mid: u16,  // Handler address bits 16-31
    offset_high: u32, // Handler address bits 32-63
    _reserved: u32,   // Must be zero
}

#[repr(C, packed)]
struct IdtDescriptor {
    size: u16,
    offset: u64,
}

static mut IDT: [IdtEntry; IDT_ENTRIES] = [IdtEntry {
    offset_low: 0,
    selector: 0,
    ist: 0,
    type_attr: 0,
    offset_mid: 0,
    offset_high: 0,
    _reserved: 0,
}; IDT_ENTRIES];

static mut IDT_DESC: IdtDescriptor = IdtDescriptor { size: 0, offset: 0 };

// Gate type attributes (interpreted as 64-bit gates in long mode)
const GATE_INTERRUPT: u8 = 0x8E; // Present, DPL=0, 64-bit interrupt gate
const GATE_TRAP_DPL3: u8 = 0xEF; // Present, DPL=3, 64-bit trap gate (for syscalls)

fn set_gate(num: usize, handler: unsafe extern "C" fn(), selector: u16, type_attr: u8) {
    set_gate_ist(num, handler, selector, type_attr, 0);
}

fn set_gate_ist(
    num: usize,
    handler: unsafe extern "C" fn(),
    selector: u16,
    type_attr: u8,
    ist: u8,
) {
    let handler = handler as *const () as u64;
    unsafe {
        IDT[num] = IdtEntry {
            offset_low: (handler & 0xFFFF) as u16,
            selector,
            ist: ist & 0x7, // IST index in bits 0-2
            type_attr,
            offset_mid: ((handler >> 16) & 0xFFFF) as u16,
            offset_high: ((handler >> 32) & 0xFFFFFFFF) as u32,
            _reserved: 0,
        };
    }
}

// External ISR/IRQ stubs from interrupts.asm
extern "C" {
    fn isr0();
    fn isr1();
    fn isr2();
    fn isr3();
    fn isr4();
    fn isr5();
    fn isr6();
    fn isr7();
    fn isr8();
    fn isr9();
    fn isr10();
    fn isr11();
    fn isr12();
    fn isr13();
    fn isr14();
    fn isr15();
    fn isr16();
    fn isr17();
    fn isr18();
    fn isr19();
    fn isr20();
    fn isr21();
    fn isr22();
    fn isr23();
    fn isr24();
    fn isr25();
    fn isr26();
    fn isr27();
    fn isr28();
    fn isr29();
    fn isr30();
    fn isr31();
    fn isr128();

    fn irq0();
    fn irq1();
    fn irq2();
    fn irq3();
    fn irq4();
    fn irq5();
    fn irq6();
    fn irq7();
    fn irq8();
    fn irq9();
    fn irq10();
    fn irq11();
    fn irq12();
    fn irq13();
    fn irq14();
    fn irq15();
    // LAPIC / APIC vectors
    fn irq16();
    fn irq17();
    fn irq18();
    fn irq19();
    fn irq20();
    fn irq21();
    fn irq22();
    fn irq23();
    // PCI MSI slots (vectors 56-87)
    fn irq24();
    fn irq25();
    fn irq26();
    fn irq27();
    fn irq28();
    fn irq29();
    fn irq30();
    fn irq31();
    fn irq32();
    fn irq33();
    fn irq34();
    fn irq35();
    fn irq36();
    fn irq37();
    fn irq38();
    fn irq39();
    fn irq40();
    fn irq41();
    fn irq42();
    fn irq43();
    fn irq44();
    fn irq45();
    fn irq46();
    fn irq47();
    fn irq48();
    fn irq49();
    fn irq50();
    fn irq51();
    fn irq52();
    fn irq53();
    fn irq54();
    fn irq55();
}

/// Populate the IDT with exception, IRQ, and syscall gates, then load via `lidt`.
pub fn init() {
    // CPU Exceptions (ISR 0-31)
    set_gate(0, isr0, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate_ist(1, isr1, KERNEL_CODE_SEG, GATE_INTERRUPT, 2); // see there
    set_gate(2, isr2, KERNEL_CODE_SEG, GATE_INTERRUPT);
    // User INT3 must reach #BP, including for attached debuggers. Start
    // with interrupts masked until the common entry stub has saved state.
    set_gate(3, isr3, KERNEL_CODE_SEG, GATE_INTERRUPT | 0x60);
    set_gate(4, isr4, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(5, isr5, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(6, isr6, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(7, isr7, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate_ist(8, isr8, KERNEL_CODE_SEG, GATE_INTERRUPT, 1); // #DF uses IST1
    set_gate(9, isr9, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(10, isr10, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(11, isr11, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(12, isr12, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(13, isr13, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(14, isr14, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(15, isr15, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(16, isr16, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(17, isr17, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(18, isr18, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(19, isr19, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(20, isr20, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(21, isr21, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(22, isr22, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(23, isr23, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(24, isr24, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(25, isr25, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(26, isr26, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(27, isr27, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(28, isr28, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(29, isr29, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(30, isr30, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(31, isr31, KERNEL_CODE_SEG, GATE_INTERRUPT);

    // Hardware IRQs (remapped to INT 32-47)
    set_gate(32, irq0, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(33, irq1, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(34, irq2, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(35, irq3, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(36, irq4, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(37, irq5, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(38, irq6, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(39, irq7, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(40, irq8, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(41, irq9, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(42, irq10, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(43, irq11, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(44, irq12, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(45, irq13, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(46, irq14, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(47, irq15, KERNEL_CODE_SEG, GATE_INTERRUPT);

    // LAPIC / APIC vectors (INT 48-55)
    set_gate(48, irq16, KERNEL_CODE_SEG, GATE_INTERRUPT); // LAPIC Timer
    set_gate(49, irq17, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(50, irq18, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(51, irq19, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(52, irq20, KERNEL_CODE_SEG, GATE_INTERRUPT); // IPI: TLB
    set_gate(53, irq21, KERNEL_CODE_SEG, GATE_INTERRUPT); // IPI: Halt
    set_gate(54, irq22, KERNEL_CODE_SEG, GATE_INTERRUPT); // IPI: Reschedule
    set_gate(55, irq23, KERNEL_CODE_SEG, GATE_INTERRUPT); // Reserved APIC slot
                                                          // PCI MSI slots (vectors 56-87)
    set_gate(56, irq24, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(57, irq25, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(58, irq26, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(59, irq27, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(60, irq28, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(61, irq29, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(62, irq30, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(63, irq31, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(64, irq32, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(65, irq33, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(66, irq34, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(67, irq35, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(68, irq36, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(69, irq37, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(70, irq38, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(71, irq39, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(72, irq40, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(73, irq41, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(74, irq42, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(75, irq43, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(76, irq44, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(77, irq45, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(78, irq46, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(79, irq47, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(80, irq48, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(81, irq49, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(82, irq50, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(83, irq51, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(84, irq52, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(85, irq53, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(86, irq54, KERNEL_CODE_SEG, GATE_INTERRUPT);
    set_gate(87, irq55, KERNEL_CODE_SEG, GATE_INTERRUPT);

    // Keep IF clear until the common stub has switched GS and saved registers.
    set_gate(128, isr128, KERNEL_CODE_SEG, GATE_INTERRUPT | 0x60);

    // Load IDT
    unsafe {
        IDT_DESC = IdtDescriptor {
            size: (IDT_ENTRIES * size_of::<IdtEntry>() - 1) as u16,
            offset: (&raw const IDT) as *const _ as u64,
        };

        asm!(
            "lidt [{}]",
            in(reg) &raw const IDT_DESC,
            options(nostack, preserves_flags)
        );
    }
}

/// Reload the IDT on the current CPU.
/// Used by APs to load the kernel IDT after trampoline startup.
pub fn reload() {
    unsafe {
        asm!(
            "lidt [{}]",
            in(reg) &raw const IDT_DESC,
            options(nostack, preserves_flags)
        );
    }
}

/// Interrupt stack frame for x86-64 long mode.
///
/// In 64-bit mode the CPU always pushes SS and RSP (even for same-privilege
/// interrupts). Our assembly stubs push all 15 GPRs individually (no pushad
/// in 64-bit mode).
#[repr(C)]
pub struct InterruptFrame {
    // Pushed by stub (last push = lowest address = first field)
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rbx: u64,
    pub rax: u64,
    // Pushed by stub
    pub int_no: u64,
    pub err_code: u64,
    // Pushed by CPU
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}
