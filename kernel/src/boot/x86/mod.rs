//! x86_64 boot flow orchestration.
//!
//! This module keeps the architecture-specific boot entry short by delegating
//! each phase to a focused submodule.

mod early;
mod live;
pub(crate) mod platform;
pub(crate) use platform::{repeat_legacy_input, retry_acpi_keyboard};
mod storage;
mod userspace;

pub(super) fn kernel_main(boot_info_addr: u64) -> ! {
    crate::drivers::serial::init();
    crate::drivers::module::host::init();

    early::early_output();
    let boot_info = early::read_boot_info(boot_info_addr);

    platform::init_cpu();
    platform::init_memory(boot_info);
    // The kernel mappings are live. Make faults visible before ACPI and ATA.
    crate::drivers::framebuffer::init(boot_info);
    crate::drivers::boot_console::init();
    platform::run_unit_tests();
    platform::early_space_probe();
    crate::drivers::rsod::stage(&"ACPI and interrupt controllers");
    let acpi_info = platform::init_platform(boot_info);
    crate::drivers::rsod::stage(&"CPU virtualization");
    platform::init_virtualization();
    crate::arch::x86::pad_host::init(boot_info);
    platform::init_early_drivers(boot_info, acpi_info.as_ref());
    platform::init_scheduler();
    platform::enable_interrupts_and_bind(acpi_info.is_some());
    platform::run_integration_tests();
    storage::init_storage_and_userspace(boot_info, acpi_info);
}
