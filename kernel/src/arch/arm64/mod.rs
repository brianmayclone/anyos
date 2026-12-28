//! ARM64 (AArch64) architecture-specific modules for QEMU virt machine.

mod acpi;
pub(crate) mod uefi;
pub mod boot;
pub mod context;
pub mod cpu_features;
pub(crate) mod entropy;
pub mod hwcap;
mod id_registers;
pub mod exceptions;
mod faults;
pub mod generic_timer;
pub mod gic;
pub(crate) mod membarrier;
pub mod mmu;
pub mod power;
pub mod psci;
pub mod pte;
pub mod serial;
pub mod smp;
pub mod syscall;
#[cfg(feature = "kunit")]
pub(crate) mod program_test;
#[cfg(feature = "kunit")]
mod linux_call_test;
