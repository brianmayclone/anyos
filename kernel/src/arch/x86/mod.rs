//! x86-64 architecture support.
//!
//! Provides GDT, IDT, TSS, PIC/APIC interrupt controllers, PIT timer,
//! I/O port access, IRQ management, ACPI parsing, and SMP startup.

pub mod acpi;
pub mod acpi_pm;
pub mod smbios;
pub(crate) mod pad_aml;
pub(crate) mod pad_host;
pub mod apic;
pub(crate) mod local_timer;
pub mod cache;
pub mod cpuid;
pub mod gdt;
pub mod idt;
pub mod ioapic;
pub mod irq;
pub mod pat;
pub mod pic;
pub mod pit;
pub mod port;
pub mod power;
pub(crate) mod s3;
pub mod smp;
pub mod speculation;
pub(crate) mod stolen;
pub mod syscall_msr;
pub mod threednow;
pub mod tss;
pub mod umip;
pub mod virt;
pub(crate) mod vtd;
pub(crate) mod amdvi;
