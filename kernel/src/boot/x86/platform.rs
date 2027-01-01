//! CPU, memory, interrupt, and platform bring-up for x86_64 boot.

use crate::arch;
use crate::boot_info::BootInfo;
use crate::drivers;
use crate::graphics;
#[cfg(feature = "kunit")]
use crate::kunit;
use crate::memory;
use crate::net;
use crate::serial_println;
use crate::task;

pub(super) fn init_cpu() {
    arch::x86::gdt::init();
    serial_println!("[OK] GDT initialized");

    arch::x86::idt::init();
    serial_println!("[OK] IDT initialized (256 entries)");

    arch::x86::tss::init();
    arch::x86::pic::init();
    serial_println!("[OK] PIC remapped (IRQ 0-15 -> INT 32-47)");

    arch::x86::cpuid::detect();
    crate::memory::ops::init();
    arch::x86::syscall_msr::enable_nx();
    if arch::x86::cpuid::enable_xsave() {
        serial_println!("[OK] XSAVE, XCR0={:#x}", arch::x86::cpuid::user_xstate_mask());
    }
    arch::x86::cpuid::enable_smep();
    arch::x86::cpuid::enable_umip();
    arch::x86::speculation::init_cpu(true);
    arch::x86::cpuid::enable_write_protect();
    arch::x86::pit::init();
    serial_println!("[OK] PIT configured at {} Hz", arch::x86::pit::TICK_HZ);
    arch::x86::pit::calibrate_tsc();
    arch::x86::power::init();
}

pub(super) fn init_memory(boot_info: &BootInfo) {
    arch::x86::pat::init();
    // physical::init records usable RAM in the bootmem bitmap only.
    // The buddy backend writes intrusive link words into free pages,
    // which requires physmap, so the real buddy migration happens
    // below after physmap is established.
    memory::physical::init(boot_info);
    memory::virtual_mem::init(boot_info);
    memory::physmap::init(boot_info);
    // late_init migrates bootmem's free frames into the buddy zones now
    // that physmap can safely address every free page.
    memory::physical::late_init(boot_info);
    memory::heap::init();
    serial_println!("[OK] Heap allocator initialized");
}

pub(super) fn run_unit_tests() {
    #[cfg(feature = "kunit")]
    kunit::runner::run_unit_tests();

    graphics::cc_font::init();
}

pub(super) fn init_platform(boot_info: &BootInfo) -> Option<arch::x86::acpi::AcpiInfo> {
    let rsdp_addr = unsafe { core::ptr::addr_of!((*boot_info).rsdp_addr).read_unaligned() };
    let acpi_info = arch::x86::acpi::init(rsdp_addr);
    arch::x86::smbios::init();

    if arch::x86::pit::tsc_hz() == 0 {
        // Without a clock no delay ends and nothing is ever scheduled.
        arch::x86::acpi_pm::init(rsdp_addr);
        let port = arch::x86::acpi_pm::get_fadt().and_then(|f| u16::try_from(f.pm_tmr_blk).ok());
        if let Some(port) = port.filter(|&p| p != 0) {
            arch::x86::pit::calibrate_with_acpi(port);
            arch::x86::power::init();
        }
    }

    if let Some(ref info) = acpi_info {
        arch::x86::apic::init_bsp(info.lapic_address);
        // IOAPIC routing needs the physical ID of the BSP.
        arch::x86::smp::init_bsp();
        arch::x86::smp::expect_cpus(info.processors.len());
        arch::x86::ioapic::init(&info.io_apics, &info.isos);
        arch::x86::ioapic::disable_legacy_pic();
        arch::x86::smp::register_halt_ipi();
        arch::x86::smp::register_tlb_shootdown_ipi();
        arch::x86::smp::register_resched_ipi();
        arch::x86::syscall_msr::init_bsp();

        if info.mcfg_trusted {
            arch::x86::pad_host::set_ecam(info.mcfg_segments[0]);
        }
        drivers::pci_msi::init_ecam(&info.mcfg_segments);
    } else {
        serial_println!("  ACPI not found, using legacy PIC");
    }

    #[cfg(feature = "kunit")]
    {
        let ctx = kunit::integration::IntegrationCtx {
            acpi_present: acpi_info.is_some(),
            lapic_address: acpi_info.as_ref().map_or(0, |info| info.lapic_address),
            processor_count: acpi_info.as_ref().map_or(0, |info| info.processors.len()),
            ioapic_count: acpi_info.as_ref().map_or(0, |info| info.io_apics.len()),
            iso_count: acpi_info.as_ref().map_or(0, |info| info.isos.len()),
        };
        kunit::integration::set_context(ctx);
    }

    acpi_info
}

pub(super) fn init_virtualization() {
    arch::x86::virt::init();
    arch::x86::virt::per_cpu_init();
}

pub(super) fn init_early_drivers(boot_info: &BootInfo, acpi: Option<&arch::x86::acpi::AcpiInfo>) {
    crate::drivers::rsod::stage(&"Clock and ATA storage");
    drivers::rtc::init();
    drivers::storage::ata::init();
    drivers::storage::atapi::init();

    drivers::hal::init();
    if acpi.is_some_and(|info| info.tpm_supported) {
        crate::drivers::rsod::stage(&"TPM 2.0");
        arch::x86::acpi::tpm2::probe(arch::x86::acpi::tpm2_method());
    }
    drivers::boot_console::tick_spinner();
    crate::drivers::rsod::stage(&"PCI enumeration");
    drivers::pci::scan_all();
    drivers::pci::print_devices();
    drivers::framebuffer::note_owner(&drivers::pci::devices());
    arch::x86::vtd::take_from_firmware(acpi);
    #[cfg(not(test))]
    crate::drivers::rsod::stage(&"Firmware graphics handoff");
    drivers::gpu::video::handoff::early(boot_info, acpi);
    #[cfg(feature = "amdvi-guest-test")]
    if let Some(Ok(scope)) = acpi.and_then(|a| a.ivrs.as_ref()) {
        // Test images use a disposable virtual PCI EDU device on Q35.
        let result = unsafe { arch::x86::amdvi::edu::run(boot_info, scope) };
        serial_println!("[amd-vi] guest test {:?}", result);
    }
    drivers::boot_console::tick_spinner();

    let pci_list = drivers::pci::devices();
    crate::drivers::rsod::stage(&"ATA DMA");
    drivers::storage::ata::dma::init(&pci_list);
    crate::drivers::rsod::stage(&"SMBus controller");
    drivers::smbus::init(&pci_list);
    crate::drivers::rsod::stage(&"Thermal sensors");
    drivers::thermal::init(&pci_list);

    let rsdp_addr = unsafe { core::ptr::addr_of!((*boot_info).rsdp_addr).read_unaligned() };
    crate::drivers::rsod::stage(&"ACPI power management");
    arch::x86::acpi_pm::init(rsdp_addr);
    drivers::boot_console::tick_spinner();

    // Try E1000 legacy init (pre-PCI-probe path).
    // net::init() is called later, after PCI probe, so it picks up
    // whichever NIC was registered (E1000, VirtIO Net, etc.).
    crate::drivers::rsod::stage(&"Network controller");
    let request = arch::x86::vtd::e1000_request(boot_info, acpi);
    let _ = drivers::network::e1000::init(request);
    let _ = drivers::network::i219::init(acpi);
    drivers::boot_console::tick_spinner();
}

pub(super) fn init_scheduler() {
    crate::drivers::rsod::stage(&"Scheduler");
    task::scheduler::init();
    serial_println!("[OK] Scheduler initialized");
    drivers::boot_console::tick_spinner();
}

pub(super) fn enable_interrupts_and_bind(has_acpi: bool) {
    drivers::rsod::stage(&"Timer IRQ routing");
    let unmask = if has_acpi {
        arch::x86::irq::register_irq(0, arch::x86::pit::irq_handler);
        arch::x86::irq::register_irq(16, arch::x86::apic::timer_irq_handler);
        arch::x86::ioapic::unmask_irq as fn(u8)
    } else {
        arch::x86::irq::register_irq(0, arch::x86::pit::irq_handler_with_schedule);
        arch::x86::pic::unmask
    };
    unmask(0);
    crate::drivers::rsod::stage(&"Interrupts and timer");
    arch::hal::enable_interrupts();
    serial_println!("[OK] Interrupts enabled");

    drivers::serial::enable_async();
    serial_println!("[OK] Serial TX now async (IRQ 4)");

    if has_acpi {
        arch::x86::apic::calibrate_timer(1000);
    }

    crate::drivers::rsod::stage(&"PCI drivers");
    drivers::hal::probe_and_bind_all();
    // USB legacy emulation can own ports 60/64 until the native PCI
    // drivers complete firmware handoff. Keep IRQ1/12 masked until then.
    register_input_irqs(has_acpi, false);
    crate::drivers::rsod::stage(&"Legacy devices");
    drivers::hal::register_legacy_devices();
    drivers::hal::print_devices();

    // Initialize network stack AFTER PCI probe — picks up whatever NIC
    // was registered (E1000, VirtIO Net, RTL8125, IGC, etc.)
    // Local TCP/UDP services need the connection tables even on a
    // machine without a network adapter. Loopback never touches a NIC.
    crate::drivers::rsod::stage(&"Network stack");
    net::init();
}

static ACPI_KEYBOARD_RETRY: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// Called by the AML worker after positive keyboard resource validation.
pub(crate) fn retry_acpi_keyboard() {
    if ACPI_KEYBOARD_RETRY.swap(false, core::sync::atomic::Ordering::AcqRel) {
        register_input_irqs(true, true);
    }
}

// Only sample the firmware AT endpoint on the explicit K path.
static EARLY_SPACE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

pub(super) fn early_space_probe() {
    use core::sync::atomic::Ordering::Relaxed;
    if crate::boot::PROBE_PS2.load(Relaxed)
        && arch::x86::pit::tsc_hz() != 0
        && crate::boot::UEFI_AT_KEYBOARD.load(Relaxed)
        && !crate::boot::NO_PS2.load(Relaxed)
        && drivers::pci::pci_config_read32(0, 0x15, 0, 0) == 0x51e8_8086
    {
        drivers::rsod::stage(&"1/2 Tap SPACE repeatedly on built-in keyboard");
        let found = drivers::input::ps2::space_probe(&mut Ps2Io);
        EARLY_SPACE.store(1 + u8::from(found), Relaxed);
    }
}

fn register_input_irqs(has_acpi: bool, dynamic: bool) {
    let disabled = crate::boot::NO_PS2.load(core::sync::atomic::Ordering::Relaxed);
    let fadt = arch::x86::acpi_pm::get_fadt();
    let uefi = crate::boot::UEFI_AT_KEYBOARD.load(core::sync::atomic::Ordering::Relaxed);
    let aml = arch::x86::acpi_pm::has_at_keyboard();
    let absent = fadt.and_then(|f| f.i8042_present) == Some(false);
    let requested = crate::boot::PROBE_PS2.load(core::sync::atomic::Ordering::Relaxed);
    let probe = drivers::input::ps2::should_probe(disabled, absent, uefi, aml || dynamic, requested);
    crate::serial_verbose_println!("[BOOT] PS/2 FADT absent={} UEFI keyboard={} AML keyboard={} requested={}", absent, uefi, aml || dynamic, requested);
    let mut detected = (false, false);
    let mut preserve = false;
    let mut keyboard = false;
    let mut mouse = false;
    if !probe {
        if !disabled && absent && !dynamic {
            ACPI_KEYBOARD_RETRY.store(true, core::sync::atomic::Ordering::Release);
        }
        drivers::rsod::stage(&"Skipping legacy PS/2 input");
        serial_println!(
            "[BOOT] PS/2 controller skipped ({})",
            if disabled { "boot option" } else { "ACPI reports absent" }
        );
    } else {
        drivers::rsod::stage(&"PS/2 controller status");
        // Install the handlers before activating either controller port.
        // Keep legacy service disabled while polling command replies, even
        // if a PCI device already uses a shared line.
        let keyboard_registered = arch::x86::irq::register_irq(1, drivers::input::keyboard::irq_handler);
        let mouse_registered = arch::x86::irq::register_irq(12, drivers::input::mouse::irq_handler);
        let handoff = (requested && uefi) || dynamic;
        let early = EARLY_SPACE.swap(0, core::sync::atomic::Ordering::Relaxed);
        if handoff && early != 0 {
            drivers::rsod::stage(&"2/2 Tap SPACE repeatedly on built-in keyboard");
            preserve = drivers::input::ps2::space_probe(&mut Ps2Io);
            crate::serial_verbose_println!(
                "PS/2 SPACE before ACPI={} after PCI={}", early == 2, preserve);
        }
        let devices = if preserve {
            // The firmware setup already delivers translated keys.
            // Leave both clocks and scanning untouched.
            Some(drivers::input::ps2::Devices { keyboard: true, mouse: None, pad: None, answers: [None; 2] })
        } else {
            start_controller(handoff, |stage| {
                drivers::rsod::stage(stage);
                if handoff {
                    serial_println!("[BOOT] {}", *stage);
                }
            })
        };
        if devices.is_some() {
            let kind = if preserve { 1 } else if handoff { 2 } else { 3 };
            LEGACY_START.store(kind, core::sync::atomic::Ordering::Relaxed);
        }
        if let Some(devices) = devices {
            detected = (devices.keyboard, devices.mouse.is_some());
            if devices.keyboard {
                keyboard = keyboard_registered;
                crate::serial_verbose_println!(
                    "[OK] PS/2 keyboard initialized (translated set 1, IRQ1 registered={})", keyboard
                );
            } else {
                serial_println!("[BOOT] PS/2 keyboard unavailable, leaving IRQ1 masked");
            }
            if let Some(id) = devices.mouse {
                drivers::input::mouse::set_device_id(id);
                drivers::input::mouse::set_pad(devices.pad);
                mouse = mouse_registered;
                serial_println!("[BOOT] PS/2 mouse initialized (IRQ12 registered={})", mouse);
                if cfg!(feature = "ps2-synaptics") {
                    serial_println!("PS/2 port: mouse {} answers {:02x?}", id, devices.answers);
                }
            } else {
                serial_println!("[BOOT] PS/2 mouse unavailable, leaving IRQ12 masked");
            }
        } else {
            serial_println!("[BOOT] PS/2 controller unavailable, leaving IRQ1/12 masked");
        }
        if keyboard_registered && !detected.0 {
            arch::x86::irq::unregister_handler(1, drivers::input::keyboard::irq_handler);
        }
        if mouse_registered && !detected.1 {
            arch::x86::irq::unregister_handler(12, drivers::input::mouse::irq_handler);
        }
    }

    let unmask = if has_acpi {
        arch::x86::ioapic::unmask_irq as fn(u8)
    } else {
        arch::x86::pic::unmask
    };
    drivers::input::legacy::enable(detected.0, detected.1);
    if keyboard {
        drivers::rsod::stage(&"Keyboard IRQ routing");
        unmask(1);
    }
    if mouse {
        drivers::rsod::stage(&"Mouse IRQ routing");
        unmask(12);
    }
    // A full IRQ chain can still use the timer-driven fallback.
    drivers::input::legacy::request_late_enable(
        !preserve && !PORT_ONLY.load(core::sync::atomic::Ordering::Relaxed)
            && (requested && uefi || dynamic) && detected.0,
    );
    drivers::input::legacy::service();
}

/// The keyboard was started without touching a mouse port.
static PORT_ONLY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn start_controller(
    handoff: bool,
    mut stage: impl FnMut(&'static &'static str),
) -> Option<drivers::input::ps2::Devices> {
    use drivers::input::ps2;
    let only = ps2::keyboard_port_first(
        arch::x86::acpi_pm::keyboard_port_only(),
        crate::boot::PROBE_PS2.load(core::sync::atomic::Ordering::Relaxed),
    );
    let devices = if only { ps2::probe_keyboard_port(&mut Ps2Io, &mut stage) } else { None };
    PORT_ONLY.store(devices.is_some(), core::sync::atomic::Ordering::Relaxed);
    if only {
        crate::serial_verbose_println!("PS/2 port: no mouse port in the tables, keyboard {}",
            if devices.is_some() { "started alone" } else { "refused, trying both ports" });
    }
    devices.or_else(|| if handoff {
        ps2::probe_translated_keyboard(&mut Ps2Io, stage)
    } else {
        ps2::probe(&mut Ps2Io, stage)
    })
}

/// How the start talked to the keyboard controller: 1 firmware setup left
/// alone, 2 handed over by the firmware, 3 normal
static LEGACY_START: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// Notebook controllers may hold keys back until the system has switched to
/// ACPI and answers their events. If no key has arrived by then, set the
/// keyboard up once more, now in the usual order.
pub(crate) fn repeat_legacy_input() {
    if LEGACY_START.load(core::sync::atomic::Ordering::Relaxed) >= 2
        && !drivers::input::legacy::received()
    {
        wake_legacy_input();
        crate::serial_verbose_println!("[OK] PS/2 keyboard set up again after ACPI");
    }
}

/// The controller lost its power in sleep. Set keyboard and mouse up again.
pub(crate) fn wake_legacy_input() {
    use arch::x86::ioapic;
    let kind = LEGACY_START.load(core::sync::atomic::Ordering::Relaxed);
    if kind < 2 {
        return;
    }
    ioapic::mask_irq(1);
    ioapic::mask_irq(12);
    drivers::input::legacy::release();
    let devices = start_controller(kind == 2, |_| {});
    let Some(devices) = devices else {
        serial_println!("[sleep] keyboard controller did not answer");
        return;
    };
    if let Some(id) = devices.mouse {
        drivers::input::mouse::set_device_id(id);
        drivers::input::mouse::set_pad(devices.pad);
    }
    drivers::input::legacy::enable(devices.keyboard, devices.mouse.is_some());
    if devices.keyboard {
        ioapic::unmask_irq(1);
    }
    if devices.mouse.is_some() {
        ioapic::unmask_irq(12);
    }
    drivers::input::legacy::service();
    if drivers::input::vmmouse::is_active() {
        // The host forgot that it should report positions.
        drivers::input::vmmouse::init();
    }
}

struct Ps2Io;

impl drivers::input::ps2::Io for Ps2Io {
    fn millis(&self) -> u64 {
        arch::x86::pit::elapsed_100ns() / 10_000
    }

    fn computer(&self) -> Option<(&'static [u8], &'static [u8])> {
        arch::x86::smbios::computer()
    }

    #[cfg(feature = "smbus-touchpad")]
    fn start_on_smbus(&mut self, clickpad: bool, stick_buttons: bool) -> bool {
        drivers::input::smbus_pad::start(clickpad, stick_buttons)
    }

    fn config_read_delay(&mut self) {
        // A stalled PIT before IRQ setup cannot time a per-sample wait.
        if arch::x86::pit::tsc_hz() == 0 { return; }
        // Like Linux i8042, allow 50 us between command-byte reads.
        // Bound the delay even when the boot time source stops.
        let start = arch::x86::pit::elapsed_100ns();
        for _ in 0..100_000 {
            if arch::x86::pit::elapsed_100ns().wrapping_sub(start) >= 500 {
                break;
            }
            core::hint::spin_loop();
        }
    }

    fn status(&mut self) -> u8 {
        unsafe { arch::x86::port::inb(0x64) }
    }

    fn read_data(&mut self) -> u8 {
        unsafe { arch::x86::port::inb(0x60) }
    }

    fn write_command(&mut self, byte: u8) {
        unsafe { arch::x86::port::outb(0x64, byte) }
    }

    fn write_data(&mut self, byte: u8) {
        unsafe { arch::x86::port::outb(0x60, byte) }
    }
}

pub(super) fn run_integration_tests() {
    #[cfg(feature = "kunit")]
    kunit::runner::run_integration_tests();
}
