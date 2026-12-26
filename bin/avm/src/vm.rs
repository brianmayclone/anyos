use alloc::string::String;
use alloc::vec::Vec;

use crate::errors::VmError;

mod acpi;
mod agent;
mod apic;
mod assessment;
mod background;
#[cfg(not(target_os = "linux"))]
mod debug;
mod driver;
mod e1000;
pub mod dump;
mod bootstrap;
mod clock;
mod exit_reason;
mod firmware;
#[cfg(not(target_os = "linux"))]
mod graphics;
#[cfg(not(target_os = "linux"))]
pub use graphics::Worker as GraphicsWorker;
#[cfg(not(target_os = "linux"))]
pub use lending::Worker as UsbWorker;
mod flash;
#[cfg(not(target_os = "linux"))]
mod crew;
#[cfg(not(target_os = "linux"))]
pub use crew::Crew;
mod ide;
mod layout;
mod lending;
#[cfg(not(target_os = "linux"))]
mod mailbox;
mod memory;
mod mmio;
mod msr;
mod net;
#[cfg(not(target_os = "linux"))]
pub use net::host::Worker as NetworkWorker;
mod pci;
mod platform;
mod power;
mod ps2;
mod record;
mod registers;
mod serial;
mod smbios;
mod smp;
pub mod sound;
mod sparse;
mod storage;
mod tpm;
mod training;
#[cfg(test)]
mod tests;
mod uhci;
#[cfg(not(target_os = "linux"))]
mod vcpu;
mod vga;
mod virtio;
mod xhci;
use apic::ApicState;
#[cfg(not(target_os = "linux"))]
use apic::{apic_mmio_action, is_apic_mmio};
#[cfg(not(target_os = "linux"))]
use assessment::{assess_runtime_exit, describe_exit, RuntimeExitAssessment};
#[cfg(not(target_os = "linux"))]
use bootstrap::{configure_direct_linux_vcpu, configure_seabios_vcpu};
use ide::IdeController;
#[cfg(not(target_os = "linux"))]
use memory::{
    address_register_value, io_string_info, read_guest_bytes, update_address_register,
    write_guest_bytes, IoStringInfo,
};
#[cfg(not(target_os = "linux"))]
use mmio::handle_mmio_exit;
#[cfg(not(target_os = "linux"))]
pub use debug::Debugger;
use msr::MsrState;
#[cfg(not(target_os = "linux"))]
use msr::{msr_read, msr_write};
use pci::PciBus;
#[cfg(not(target_os = "linux"))]
use platform::platform_io_action;
use platform::PlatformIoState;
#[cfg(not(target_os = "linux"))]
use serial::serial_io_action;
use serial::SerialPortState;
#[cfg(not(target_os = "linux"))]
use vcpu::{
    advance_guest_rip, sync_guest_msr_side_effects, write_io_read_value, write_msr_read_value,
};

const MAX_STRING_IO_BYTES: usize = 4096;
const BOOT_PML4_ADDR: usize = 0x1000;
const BOOT_PDPT_ADDR: usize = 0x2000;
const BOOT_PD_ADDR: usize = 0x3000;
const BOOT_CODE_ADDR: usize = 0x20_0000;
const BOOT_STACK_GUARD: usize = 0x2000;
const SERIAL_IRQ: u8 = 4;
/// Places of guest memory: 0 to 4 are fixed, from 5 on follows the memory above
/// 4 GiB, then the UEFI firmware and the addresses of the video memory.
const CHIP_SLOT: u32 = 24;
const VIDEO_SLOTS: core::ops::Range<u32> = 25..32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VmInstance {
    pub boot_mode: String,
    pub vm_id: u32,
    pub vcpu_id: u32,
    pub vm_handle: u64,
    pub vcpu_handle: u64,
    pub backend: String,
    direct_console: Vec<u8>,
    driver_test: driver::DriverTest,
    training: training::Training,
    recorder: Option<record::Recorder>,
    pub guest_memory_addr: usize,
    pub guest_memory_size: usize,
    /// End of the memory below 4 GiB
    guest_low_memory: u64,
    allocation_size: usize,
    pub total_vm_exits: u64,
    pub last_vm_exit_summary: String,
    pub halted: bool,
    serial: SerialPortState,
    platform_io: PlatformIoState,
    pci: PciBus,
    usb: Vec<uhci::Controller>,
    /// For devices that the user lends to the guest
    fast_usb: Option<xhci::Controller>,
    /// Lent devices and their ports
    lent: Vec<(u32, usize)>,
    /// Devices that the user wants to hand over (true) or have back
    lend_wishes: Vec<(u32, bool)>,
    networks: Vec<Network>,
    ide: IdeController,
    display: vga::GuestFramebuffer,
    /// The graphics card of guests with a virtio driver
    gpu: Option<virtio::gpu::Gpu>,
    /// Disks of guests with a virtio driver, the others are in `ide`
    disks: Vec<virtio::disk::Disk>,
    /// Channel for the clipboard, and who speaks there
    channel: Option<virtio::console::Console>,
    agent: agent::Agent,
    apic: ApicState,
    msrs: MsrState,
    processors: Vec<smp::Processor>,
    turn: smp::Turn,
    firmware: firmware::Firmware,
    flash: flash::Flash,
    tpm: Option<tpm::Chip>,
    /// Where AVM sees the chip, or 0 without UEFI
    flash_memory_addr: usize,
    /// Addresses at which the guest already reaches the video memory
    video_at: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Card {
    Intel(e1000::Card),
    Virtio(virtio::network::Network),
}

/// A network card and where it is plugged in.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Network {
    slot: usize,
    card: Card,
    #[cfg(not(target_os = "linux"))]
    cable: net::cable::Cable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VmRuntimeEvent {
    pub reason: String,
    pub summary: String,
    pub fatal: bool,
    pub qualification: u64,
    pub guest_phys_addr: u64,
    pub guest_virt_addr: u64,
    pub halted: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MachineOptions<'a> {
    pub memory_mb: u32,
    pub cpus: u32,
    pub kernel: &'a str,
    pub initrd: &'a str,
    pub cmdline: &'a str,
    pub disk: &'a str,
    pub nics: [u8; 2],
    /// The clock shows the time of day instead of UTC.
    pub local_clock: bool,
    /// See [`VmInstance::clock_shift`]
    pub clock_shift: i64,
    pub disk2: &'a str,
    pub disk3: &'a str,
    pub iso: &'a str,
    pub boot_iso: bool,
    /// File with the settings of the UEFI firmware. Empty for a BIOS.
    pub uefi: &'a str,
    /// The settings of a new machine allow only signed systems.
    pub secure: bool,
    /// File of the security chip (TPM 2.0), or empty.
    pub tpm: &'a str,
    /// Offer the virtio graphics card.
    pub virtio_graphics: bool,
    /// Offer 3D on this card. Without Vulkan in anyOS it does without.
    pub acceleration: bool,
    /// Size of the window that a virtio graphics card fills, see [`VmInstance::window`].
    pub window: (u32, u32),
    /// Programs in the guest can share the clipboard.
    pub clipboard: bool,
    /// The guest can record. anyOS asks the user when it does.
    pub microphone: bool,
    /// Virtio network cards instead of the Intel ones.
    pub virtio_network: bool,
    /// Attach the disks as virtio disks. The DVD drive stays an IDE one.
    pub virtio_disks: bool,
    pub read_only: bool,
    /// Driver file that anyOS as the guest loads at its start.
    pub driver: &'a str,
    /// Linux program that uses this driver, or empty.
    pub program: &'a str,
    /// Words for this program.
    pub arguments: &'a str,
    /// The disk holds an anyOS kernel under development, which reports its
    /// crashes to the debugger.
    pub kernel_test: bool,
}

#[cfg(not(target_os = "linux"))]
pub fn start_machine(options: MachineOptions<'_>) -> Result<VmInstance, VmError> {
    let plan = crate::boot::BootPlan {
        mode: match (options.kernel, options.uefi) {
            ("", "") => "firmware-seabios".into(),
            ("", _) => "firmware-uefi".into(),
            _ => "direct-linux".into(),
        },
        kernel_path: options.kernel.into(),
        initrd_path: options.initrd.into(),
        cmdline: options.cmdline.into(),
    };
    start_with_plan(options, plan)
}

impl VmInstance {
    pub fn reset_requested(&self) -> bool {
        self.platform_io.reset
    }
    /// Seconds by which the guest set its clock ahead. A restart keeps them.
    pub fn clock_shift(&mut self) -> i64 {
        self.platform_io.set_clock()
    }
    /// Mistakes in the use of the training device since the last call.
    pub fn training_notes(&mut self) -> Vec<String> {
        self.training.news()
    }

    /// Record where the processor spends its time, for a driver from the moment
    /// it is loaded. The file gets what `recorded` returns.
    #[cfg(not(target_os = "linux"))]
    pub fn record(&mut self, file: &str, driver: bool) -> Option<anyos_std::fs::File> {
        use anyos_std::fs::Write;
        let mut file = anyos_std::fs::File::create(file).ok()?;
        file.write_all(record::HEAD).ok()?;
        self.recorder = Some(record::Recorder::new(anyos_std::sys::uptime_ms(), driver));
        Some(file)
    }

    /// What was recorded since the last call, to be added to the file.
    pub fn recorded(&mut self) -> Vec<u8> {
        let Some(recorder) = &mut self.recorder else { return Vec::new() };
        recorder.loaded(&self.driver_test.libraries, anyos_std::sys::uptime_ms());
        recorder.take()
    }

    /// Adds a line of the driver, or a mistake of it, to the recording.
    pub fn record_text(&mut self, kind: &str, text: &str) {
        let Some(recorder) = &mut self.recorder else { return };
        let now = anyos_std::sys::uptime_ms();
        recorder.loaded(&self.driver_test.libraries, now);
        text.lines().for_each(|line| recorder.event(now, kind, &[], line));
    }

    /// After a crash of the guest's kernel: which code ran and who had called
    /// it, and where the sections of the drivers are. A debugger's symbols
    /// turn that into source lines.
    #[cfg(not(target_os = "linux"))]
    pub fn crash_places(&self) -> String {
        if self.driver_test.crash.is_empty() {
            return String::new();
        }
        driver::crash_places(&self.driver_test.crash, &self.driver_test.libraries)
    }

    /// Keeps the state of the guest at the crash of its kernel in a file.
    #[cfg(not(target_os = "linux"))]
    pub fn save_crash(&self, file: &str) -> bool {
        dump::save(self, file)
    }

    /// The same after a crash of the test program.
    pub fn program_places(&self) -> String {
        driver::program_places(&self.driver_test.failure, &self.driver_test.returns)
    }

    /// Ask anyOS as the guest to unload the driver and to switch off.
    pub fn finish_driver(&mut self) {
        self.driver_test.finish = true;
    }
    pub fn powered_off(&self) -> bool {
        self.platform_io.power.off
    }
    pub fn console_bytes(&mut self) -> &mut Vec<u8> {
        &mut self.direct_console
    }

    /// Hand a USB device of the computer to the guest, or take it back.
    pub fn lend_usb(&mut self, number: u32, lend: bool) {
        self.lend_wishes.push((number, lend));
    }
    pub fn take_lend_wishes(&mut self) -> Vec<(u32, bool)> {
        core::mem::take(&mut self.lend_wishes)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn select_pad(&mut self, token: u32) {
        if let Some(bus) = self.usb.get_mut(2) {
            bus.select_pad(token);
        }
    }
    #[cfg(not(target_os = "linux"))]
    pub fn pad_token(&self) -> u32 {
        self.usb.get(2).map_or(0, uhci::Controller::pad_token)
    }
    pub fn key_input(&mut self, code: u8) {
        if !self.usb[0].key(code) {
            self.platform_io.ps2.key(code);
        }
    }
    /// Asks the guest to shut down.
    pub fn press_power_button(&mut self) {
        self.platform_io.power.press();
    }
    /// The guest removed the medium that the machine started with.
    pub fn dvd_ejected(&self) -> bool {
        self.ide.dvd_ejected()
    }

    pub fn insert_dvd(&mut self, data: alloc::vec::Vec<u8>) -> bool {
        self.ide.insert_dvd(data)
    }

    /// Text of this computer that the guest may paste
    pub fn offer_text(&mut self, text: alloc::string::String) {
        self.agent.offer(text);
    }

    /// Text that was copied in the guest
    pub fn copied_text(&mut self) -> Option<alloc::string::String> {
        self.agent.take()
    }

    pub fn mouse_input(&mut self, buttons: u8, x: i8, y: i8) {
        if !self.usb[0].mouse(buttons) {
            self.platform_io.ps2.mouse(buttons, x, y);
        }
    }

    pub fn pointer_position(&mut self, x: u16, y: u16) {
        self.usb[0].position(x, y);
    }

    pub fn console_input(&mut self, data: &[u8]) {
        self.serial.push_input(data);
    }
}

#[cfg(not(target_os = "linux"))]
fn start_with_plan(
    options: MachineOptions,
    boot_plan: crate::boot::BootPlan,
) -> Result<VmInstance, VmError> {
    let MachineOptions {
        memory_mb,
        disk,
        disk2,
        iso,
        cpus,
        ..
    } = options;
    if !(1..=16).contains(&cpus) {
        return Err(VmError::InvalidArgument("invalid CPU count"));
    }
    clock::start();
    let avm = libavm::Avm::new();
    avm.require_api_version()
        .map_err(|_| VmError::BackendUnavailable("avm api unavailable"))?;
    let info = avm
        .backend_info()
        .map_err(|_| VmError::BackendUnavailable("avm backend info failed"))?;
    if info.backend_kind == 0 {
        return Err(VmError::BackendUnavailable(
            "hardware virtualization not available",
        ));
    }

    let vm = avm
        .create_vm()
        .map_err(|_| VmError::BackendUnavailable("avm create_vm failed"))?;
    let vm_id = (vm.raw_handle() & 0xFFFF_FFFF) as u32;
    let leaves = clock::LEAVES.map(|(function, [eax, ebx, ecx, edx])| libavm::AvmCpuidEntry {
        function,
        eax,
        ebx,
        ecx,
        edx,
        ..Default::default()
    });
    vm.set_cpuid(&leaves).map_err(|_| VmError::BackendUnavailable("cannot describe the processor"))?;

    let layout = layout::Layout::new(memory_mb);
    let bios = boot_plan.mode == "firmware-seabios";
    let uefi = boot_plan.mode == "firmware-uefi";
    if layout.high_mib != 0 && !bios && !uefi {
        return Err(VmError::InvalidArgument("a directly started kernel gets at most 3 GiB"));
    }
    let guest_memory_size = layout.span();
    let chip = if uefi { Some(crate::boot::read_uefi(options.uefi, options.secure)?) } else { None };
    let chip_bytes = chip.as_ref().map_or(0, |(settings, program)| settings.len() + program.len());
    let video_bytes = if bios || uefi {
        vga::VGA_FB_SIZE as usize
    } else {
        0
    };
    let chip_at = guest_memory_size + 4096 + video_bytes;
    let allocation_size = chip_at + chip_bytes;
    // The kernel provides and holds the pages when they join the machine.
    let guest_memory = anyos_std::process::mmap_pageable(allocation_size);
    if guest_memory.is_null() {
        let _ = vm.destroy();
        return Err(VmError::BackendUnavailable(
            "guest memory allocation failed",
        ));
    }
    // Keep host pages mapped until the kernel has retired every NPT/EPT
    // entry. This covers all partially initialized machines as well.
    struct Setup {
        vm: libavm::AvmVm,
        ram: *mut u8,
        bytes: usize,
    }
    impl Drop for Setup {
        fn drop(&mut self) {
            if self.vm.destroy().is_ok() {
                anyos_std::process::munmap_large(self.ram, self.bytes);
            }
        }
    }
    let setup = Setup {
        vm,
        ram: guest_memory,
        bytes: allocation_size,
    };
    unsafe {
        *guest_memory = 0xf4;
    }

    let memory_region = libavm::AvmUserspaceMemoryRegion {
        slot: 0,
        flags: 0,
        guest_phys_addr: 0,
        memory_size: layout.low() as u64,
        userspace_addr: guest_memory as u64,
    };
    // SeaBIOS transitions from segment F000 to its 32-bit alias at the top
    // of the physical address space before chipset initialization.
    let rom = libavm::AvmUserspaceMemoryRegion {
        slot: 1,
        flags: 0,
        guest_phys_addr: 0xfffc_0000,
        memory_size: 0x40000,
        userspace_addr: guest_memory as u64 + 0xc_0000,
    };
    // AMD guests probe the PMIO configuration block, even with no ACPI
    // tables. Supply private, reset-zero scratch registers for that page.
    let pmio = libavm::AvmUserspaceMemoryRegion {
        slot: 2,
        flags: 0,
        guest_phys_addr: 0xfed8_0000,
        memory_size: 4096,
        userspace_addr: guest_memory as u64 + guest_memory_size as u64,
    };
    let framebuffer = libavm::AvmUserspaceMemoryRegion {
        slot: 3,
        flags: 0,
        guest_phys_addr: vga::VGA_FB_BASE,
        memory_size: video_bytes as u64,
        userspace_addr: guest_memory as u64 + guest_memory_size as u64 + 4096,
    };
    let absent_hpet = libavm::AvmUserspaceMemoryRegion {
        slot: 4,
        flags: 0,
        guest_phys_addr: 0xfed00000,
        memory_size: 4096,
        userspace_addr: guest_memory as u64 + guest_memory_size as u64,
    };
    let high = layout.high().into_iter().zip(5..).all(|((start, length), slot)| {
        vm.set_user_memory_region(&libavm::AvmUserspaceMemoryRegion {
            slot,
            flags: 0,
            guest_phys_addr: start,
            memory_size: length,
            userspace_addr: guest_memory as u64 + start,
        })
        .is_ok()
    });
    if !high
        || vm.set_user_memory_region(&memory_region).is_err()
        || vm.set_user_memory_region(&absent_hpet).is_err()
        || (bios && vm.set_user_memory_region(&framebuffer).is_err())
        || vm.set_user_memory_region(&pmio).is_err()
        || (bios && vm.set_user_memory_region(&rom).is_err())
    {
        return Err(VmError::BackendUnavailable(
            "avm set_user_memory_region failed",
        ));
    }

    let mut flash = flash::Flash::default();
    if let Some((settings, program)) = &chip {
        flash = flash::Flash::new(options.uefi, (1 << 32) - chip_bytes as u64, settings.len());
        let memory =
            unsafe { core::slice::from_raw_parts_mut(guest_memory.add(chip_at), chip_bytes) };
        memory[..settings.len()].copy_from_slice(settings);
        memory[settings.len()..].copy_from_slice(program);
        let region = libavm::AvmUserspaceMemoryRegion {
            slot: CHIP_SLOT,
            flags: libavm::MEMORY_READ_ONLY,
            guest_phys_addr: flash.start,
            memory_size: chip_bytes as u64,
            userspace_addr: guest_memory as u64 + chip_at as u64,
        };
        if vm.set_user_memory_region(&region).is_err() {
            return Err(VmError::BackendUnavailable("cannot place the UEFI firmware"));
        }
    }

    let vcpu_id = 0u32;
    let vcpu = vm
        .create_vcpu(vcpu_id)
        .map_err(|_| VmError::BackendUnavailable("avm create_vcpu failed"))?;
    let processors = smp::create(vm, vcpu, cpus)?;
    let boot_result = if uefi {
        bootstrap::configure_uefi_vcpu(&vcpu)
    } else if bios {
        configure_seabios_vcpu(&vcpu, guest_memory, layout.low())
    } else {
        configure_direct_linux_vcpu(&boot_plan, &vcpu, guest_memory, guest_memory_size).and_then(
            |_| {
                if cpus > 1 {
                    let ram =
                        unsafe { core::slice::from_raw_parts_mut(guest_memory, guest_memory_size) };
                    smp::write_mp(ram, cpus)?;
                }
                Ok(())
            },
        )
    };
    boot_result?;

    let mut pci = PciBus::default();
    let mut usb = alloc::vec![uhci::Controller::default()];
    if options.kernel.is_empty() {
        usb.push(uhci::Controller::sound(options.microphone));
        // The third bus also exposes a hot-pluggable gamepad slot.
        pci.add_adapter();
        usb.push(uhci::Controller::peripherals(false));
    }
    let fast_usb = options.kernel.is_empty().then(|| {
        pci.add_fast_usb();
        lending::new_machine();
        xhci::Controller::default()
    });
    let gpu = options.virtio_graphics.then(|| {
        pci.use_virtio_graphics();
        let mut gpu = virtio::gpu::Gpu::new(options.window.0, options.window.1);
        if let Some(abilities) = options.acceleration.then(graphics::abilities).flatten() {
            pci.add_graphics_window();
            gpu.accelerate(abilities);
        }
        gpu
    });
    let mut networks = Vec::new();
    if options.kernel.is_empty() {
        for (slot, mode) in options.nics.into_iter().enumerate().filter(|(_, mode)| *mode != 0) {
            let cable = net::cable::Cable::open(mode)?;
            let card = if options.virtio_network {
                pci.add_virtio_network(slot);
                Card::Virtio(virtio::network::Network::new(cable.mac()))
            } else {
                pci.add_network(slot);
                Card::Intel(e1000::Card::new(cable.mac()))
            };
            networks.push(Network { slot, card, cable });
        }
    }
    let channel = options.clipboard.then(|| {
        pci.add_channel();
        virtio::console::Console::new()
    });
    if !options.driver.is_empty() {
        pci.add_training();
    }
    let mut disks = Vec::new();
    let ide = if !disk.is_empty() || !iso.is_empty() {
        let open = if options.read_only {
            IdeController::open_read_only(disk)
        } else if options.virtio_disks {
            storage::distinct(&[disk, disk2, options.disk3, iso])?;
            let paths = [disk, disk2, options.disk3];
            for (index, path) in paths.into_iter().filter(|path| !path.is_empty()).enumerate() {
                pci.add_disk(index);
                disks.push(virtio::disk::Disk::new(storage::open_file_disk(path, true)?, index));
            }
            IdeController::open_drives("", "", "", iso)
        } else {
            IdeController::open_drives(disk, disk2, options.disk3, iso)
        };
        open?
    } else {
        IdeController::disabled()
    };

    let security = tpm::open(options.tpm)?;
    let mut driver_test = driver::DriverTest::new(options.kernel_test, ("", &[]));
    let firmware = if uefi {
        let mut files = acpi::files(cpus, layout.low() as u32, power::BASE, security.is_some());
        files.push(firmware::boot_order(options.boot_iso, options.virtio_disks));
        files.extend(smbios::files(cpus, layout));
        firmware::Firmware::new(cpus, memory_mb, Vec::new(), files)
    } else if bios {
        // Each card has its own, which knows where the video memory is.
        let video = anyos_std::fs::read_to_vec(if options.virtio_graphics {
            "/System/firmware/avm/vgabios-virtio.bin"
        } else {
            "/System/firmware/avm/vgabios-stdvga.bin"
        })
        .unwrap_or_default();
        let mut extra = if options.kernel_test {
            driver::DriverTest::reports()
        } else if options.driver.is_empty() {
            Vec::new()
        } else {
            let file = anyos_std::fs::read_to_vec(options.driver)
                .map_err(|_| VmError::InvalidState("cannot read the driver"))?;
            let program = match options.program {
                "" => Vec::new(),
                path => anyos_std::fs::read_to_vec(path)
                    .map_err(|_| VmError::InvalidState("cannot read the test program"))?,
            };
            driver_test = driver::DriverTest::new(true, (options.program, &program));
            driver::DriverTest::files(options.driver, file, program, options.arguments)
        };
        extra.extend(acpi::files(cpus, layout.low() as u32, power::BIOS_BASE, security.is_some()));
        firmware::Firmware::new(cpus, memory_mb, video, extra)
    } else {
        firmware::Firmware::default()
    };
    let mut platform_io = PlatformIoState::default();
    platform_io.setup(layout, cpus, options.boot_iso);
    platform_io.zone = options.local_clock.then(anyos_std::timezone::system);
    platform_io.keep_clock(options.clock_shift);
    core::mem::forget(setup);
    Ok(VmInstance {
        boot_mode: boot_plan.mode,
        vm_id,
        vcpu_id,
        vm_handle: vm.raw_handle(),
        vcpu_handle: vcpu.raw_handle(),
        backend: match info.backend_kind {
            1 => String::from("avm-vmx"),
            2 => String::from("avm-svm"),
            _ => String::from("avm-unknown"),
        },
        direct_console: Vec::new(),
        guest_memory_addr: guest_memory as usize,
        guest_memory_size,
        guest_low_memory: layout.low() as u64,
        allocation_size,
        total_vm_exits: 0,
        last_vm_exit_summary: String::new(),
        halted: false,
        serial: SerialPortState::default(),
        platform_io,
        pci,
        usb,
        fast_usb,
        lent: Vec::new(),
        lend_wishes: Vec::new(),
        networks,
        ide,
        display: vga::GuestFramebuffer::default(),
        gpu,
        disks,
        channel,
        agent: agent::Agent::default(),
        apic: ApicState::default(),
        msrs: {
            let mut msrs = MsrState::default();
            msrs.apic_base |= 1 << 8;
            msrs
        },
        processors,
        turn: smp::Turn::default(),
        firmware,
        flash,
        tpm: security,
        flash_memory_addr: if uefi { guest_memory as usize + chip_at } else { 0 },
        video_at: if bios { alloc::vec![vga::VGA_FB_BASE] } else { Vec::new() },
        driver_test,
        training: training::Training::default(),
        recorder: None,
    })
}

#[cfg(not(target_os = "linux"))]
pub fn poll_runtime(
    mut instance: &mut VmInstance,
    mut debugger: Option<&mut Debugger>,
) -> Result<Option<VmRuntimeEvent>, VmError> {
    let max_exits = 32;

    if instance.halted {
        return Ok(None);
    }
    if debugger.as_mut().is_some_and(|d| d.poll(instance)) {
        return Ok(None);
    }

    background::tidy(false);
    let mut idle = 0;
    for _ in 0..max_exits {
        let only = debugger.as_ref().and_then(|d| d.only());
        match only {
            Some(cpu) => smp::select(instance, cpu),
            None => smp::schedule(instance, anyos_std::sys::uptime_ms()),
        }
        let result = step(&mut instance, debugger.as_deref_mut(), |_, vcpu, exit, window| {
            if window { vcpu.run_to_window(exit) } else { vcpu.run(exit) }
        })?;
        match result {
            Step::Idle => {
                idle += 1;
                instance.turn.end();
                if only.is_some() || idle >= instance.processors.len() {
                    anyos_std::process::sleep(1);
                    if let Some(recorder) = &mut instance.recorder {
                        recorder.idle(anyos_std::sys::uptime_ms());
                    }
                    break;
                }
            }
            Step::Ran => {
                idle = 0;
                if instance.powered_off() || instance.reset_requested() {
                    break;
                }
            }
            Step::Debug => return Ok(None),
            Step::Event(event) => return Ok(Some(event)),
        }
    }

    Ok(None)
}

/// What the selected processor did.
#[cfg(not(target_os = "linux"))]
enum Step {
    Ran,
    /// It waits for an interrupt or for its start.
    Idle,
    /// The debugger has the machine now.
    Debug,
    /// Something that AVM cannot handle.
    Event(VmRuntimeEvent),
}

/// Let the selected processor execute the guest once and carry out what ended
/// it. `run` enters the guest and may give the machine to others meanwhile.
#[cfg(not(target_os = "linux"))]
fn step<M: core::ops::DerefMut<Target = VmInstance>>(
    access: &mut M,
    mut debugger: Option<&mut Debugger>,
    run: impl FnOnce(&mut M, &libavm::AvmVcpu, &mut VmExitInfo, bool) -> Result<(), libavm::AvmError>,
) -> Result<Step, VmError> {
    let instance = &mut **access;
    let cpu = instance.vcpu_id as usize;
    if !instance.processors[cpu].online() {
        return Ok(Step::Idle);
    }
    smp::start(instance)?;
    let vcpu = libavm::AvmVcpu::from_raw_handle(instance.vcpu_handle);
    // An interrupt would lead a single step into its handler. A halted
    // CPU continues with nothing else.
    let stepping = debugger.as_ref().is_some_and(|d| d.stepping());
    let halted = instance.processors[cpu].halted;
    let injection = if !stepping || halted {
        inject_pending_device_irqs(instance, &vcpu)?
    } else {
        Injection::None
    };
    if halted && injection != Injection::Done {
        return Ok(Step::Idle);
    }
    instance.processors[cpu].halted = false;
    let mut exit = VmExitInfo::default();
    let entered = run(access, &vcpu, &mut exit, injection == Injection::Later);
    let instance = &mut **access;
    if entered.is_err() {
        instance.halted = true;
        return Err(VmError::BackendUnavailable("avm vcpu run failed"));
    }
    if instance.processors[cpu].restarted() {
        return Ok(Step::Ran);
    }
    record_vm_exit_sample(instance, &exit);
    if matches!(exit.reason, exit_reason::EXTERNAL_INTERRUPT | exit_reason::PAUSE) {
        instance.turn.end();
    }
    if exit.reason == exit_reason::EXTERNAL_INTERRUPT && instance.recorder.is_some() {
        record::interrupted(instance, anyos_std::sys::uptime_ms());
    }
    if exit.reason == exit_reason::GUEST_DEBUG {
        let Some(d) = debugger else {
            return Err(VmError::InvalidState("debug event without a debugger"));
        };
        return Ok(if d.event(instance, &exit)? { Step::Debug } else { Step::Ran });
    }
    let done = handle_emulated_exit(instance, &vcpu, &exit)?;
    record::failed(instance);
    if debugger.as_mut().is_some_and(|d| d.exited(instance)) {
        return Ok(Step::Debug);
    }
    // Instructions that AVM carries out itself raise no debug event.
    if stepping && debugger.is_some_and(|d| d.moved(instance)) {
        instance.processors[cpu].halted = is_runtime_idle_hlt(&exit);
        return Ok(Step::Debug);
    }
    if done {
        return Ok(Step::Ran);
    }
    if is_runtime_idle_hlt(&exit) {
        // HLT remains asleep until an actual IRQ, INIT or SIPI arrives.
        // In particular a CPU with IF=0 must not execute past the halt.
        instance.processors[cpu].halted = true;
        instance.turn.end();
        return Ok(Step::Ran);
    }
    Ok(match assess_runtime_exit(&exit) {
        RuntimeExitAssessment::Continue => Step::Ran,
        RuntimeExitAssessment::Record(event) => {
            instance.halted = event.halted;
            Step::Event(event)
        }
    })
}

#[cfg(not(target_os = "linux"))]
fn record_vm_exit_sample(instance: &mut VmInstance, exit: &VmExitInfo) {
    instance.total_vm_exits = instance.total_vm_exits.saturating_add(1);
    if instance.total_vm_exits % 256 == 0 {
        instance.last_vm_exit_summary = describe_exit(exit);
    }
}

#[cfg(not(target_os = "linux"))]
fn is_runtime_idle_hlt(exit: &VmExitInfo) -> bool {
    matches!(exit.reason, exit_reason::HLT | exit_reason::HLT_EMULATED)
}

#[cfg(not(target_os = "linux"))]
pub fn stop_vm(instance: &mut VmInstance) -> Result<(), VmError> {
    for disk in &mut instance.disks {
        disk.close();
    }
    instance.ide.close();
    instance.save_flash(true);
    if let Some(chip) = &mut instance.tpm {
        chip.save(true);
    }
    let vm = libavm::AvmVm::from_raw_handle(instance.vm_handle);
    if vm.destroy().is_err() {
        return Err(VmError::BackendUnavailable("avm destroy_vm failed"));
    }
    if instance.guest_memory_addr != 0 && instance.guest_memory_size != 0 {
        let _ = anyos_std::process::munmap_large(
            instance.guest_memory_addr as *mut u8,
            instance.allocation_size,
        );
    }
    Ok(())
}

type VmExitInfo = libavm::AvmExitInfo;

#[cfg(not(target_os = "linux"))]
fn handle_emulated_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, VmError> {
    if matches!(exit.reason, exit_reason::INVD | exit_reason::WBINVD) {
        // Guest memory is coherent. Never execute a global host flush.
        advance_guest_rip(vcpu, exit.instruction_len.max(2))?;
        return Ok(true);
    }
    if firmware::Firmware::handle(instance, vcpu, exit)? {
        return Ok(true);
    }
    if flash::handle(instance, vcpu, exit)? || tpm::handle(instance, vcpu, exit)? || vga::place_memory(instance, exit)? {
        return Ok(true);
    }
    if handle_serial_io_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_ide_io_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_pci_io_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_platform_io_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if exit.reason == exit_reason::IO_INSTRUCTION && instance.driver_test.owns(exit.io_port) {
        if exit.is_read != 0 {
            write_io_read_value(vcpu, exit.access_size, instance.driver_test.read())?;
        } else {
            instance.driver_test.write(exit.io_data as u8);
        }
        advance_guest_rip(vcpu, exit.instruction_len)?;
        return Ok(true);
    }
    if vga::handle_vga_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_apic_mmio_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_virtio_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_fast_usb_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_network_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_training_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_msr_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if exit.reason == exit_reason::IO_INSTRUCTION {
        // Unpopulated ISA ports float high. No guest I/O reaches the host.
        if exit.is_read != 0 {
            write_io_read_value(
                vcpu,
                exit.access_size,
                if exit.io_port == 0x402 {
                    0xe9
                } else {
                    u32::MAX
                },
            )?;
        } else if exit.io_port == 0x402 || exit.io_port == 0xe9 {
            instance.direct_console.push(exit.io_data as u8);
        }
        advance_guest_rip(vcpu, exit.instruction_len)?;
        return Ok(true);
    }
    if handle_xsetbv_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    // Nobody answers between the memory and 4 GiB. Systems look there for
    // devices such as a TPM and find all bits set, writes have no effect.
    let gap = instance.guest_low_memory..1 << 32;
    if exit.reason == exit_reason::EPT_VIOLATION && gap.contains(&exit.guest_phys_addr) {
        handle_mmio_exit(instance, vcpu, exit, |_, access| {
            Ok((access.is_read != 0).then_some(u32::MAX))
        })?;
        return Ok(true);
    }
    Ok(false)
}

#[cfg(not(target_os = "linux"))]
fn handle_serial_io_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, VmError> {
    if serial::is_com1_port(exit.io_port) && exit.is_read == 0 {
        if let Some(string_io) = io_string_info(exit) {
            return handle_string_write_exit(instance, vcpu, exit, string_io);
        }
    }
    let Some(action) = serial_io_action(&mut instance.serial, exit) else {
        return Ok(false);
    };

    instance.direct_console.extend_from_slice(&action.output);

    if let Some(value) = action.read_value {
        write_io_read_value(vcpu, exit.access_size, value)?;
    }
    advance_guest_rip(vcpu, exit.instruction_len)?;

    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn handle_ide_io_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, VmError> {
    if handle_ide_string_io_exit(instance, vcpu, exit)? {
        return Ok(true);
    }

    if exit.reason != exit_reason::IO_INSTRUCTION {
        return Ok(false);
    }
    let bus = instance.pci.ide_bus_master();
    let action =
        if let Some((base, _)) = bus.filter(|(base, _)| exit.io_port.wrapping_sub(*base) < 16) {
            instance.ide.bus_master_io(exit.io_port - base, exit)
        } else if let Some(action) = instance.ide.io_action(exit) {
            action
        } else {
            return Ok(false);
        };
    run_ide(instance);

    if let Some(value) = action.read_value {
        write_io_read_value(vcpu, exit.access_size, value)?;
    }
    advance_guest_rip(vcpu, exit.instruction_len)?;
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn handle_ide_string_io_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, VmError> {
    let Some(string_io) = io_string_info(exit) else {
        return Ok(false);
    };
    if !matches!(exit.io_port, 0x170 | 0x1f0) || !matches!(exit.access_size, 2 | 4) {
        return Ok(false);
    }
    if exit.is_read == 0 {
        return handle_string_write_exit(instance, vcpu, exit, string_io);
    }

    let mut regs = vcpu
        .regs()
        .map_err(|_| VmError::BackendUnavailable("avm get_regs failed"))?;
    let sregs = vcpu
        .sregs()
        .map_err(|_| VmError::BackendUnavailable("avm get_sregs failed"))?;

    let requested_units = if string_io.rep {
        address_register_value(regs.rcx, string_io.address_size) as usize
    } else {
        1
    };
    if requested_units == 0 {
        advance_guest_rip(vcpu, exit.instruction_len)?;
        return Ok(true);
    }

    let max_units = MAX_STRING_IO_BYTES / exit.access_size as usize;
    let units = requested_units.min(max_units);
    let byte_count = units * exit.access_size as usize;
    let mut buffer = [0u8; MAX_STRING_IO_BYTES];
    let Some(copied) = instance
        .ide
        .data_string_read_into(exit, &mut buffer[..byte_count])
    else {
        return Ok(false);
    };
    let copied_units = copied / exit.access_size as usize;

    let mut index = address_register_value(regs.rdi, string_io.address_size);
    let step = exit.access_size as u64;
    if copied == 0 {
        return Err(VmError::InvalidState("short IDE read"));
    }
    if sregs.rflags & (1 << 10) == 0 {
        write_guest_bytes(
            instance,
            vcpu,
            sregs.es_base.wrapping_add(index),
            &buffer[..copied],
        )?;
        index = index.wrapping_add(copied as u64);
    } else {
        for chunk in buffer[..copied].chunks_exact(exit.access_size as usize) {
            let linear = sregs.es_base.wrapping_add(index);
            write_guest_bytes(instance, vcpu, linear, chunk)?;
            index = if (sregs.rflags & (1 << 10)) != 0 {
                index.wrapping_sub(step)
            } else {
                index.wrapping_add(step)
            };
        }
    }
    regs.rdi = update_address_register(regs.rdi, string_io.address_size, index);
    if string_io.rep {
        let remaining = requested_units.saturating_sub(copied_units) as u64;
        regs.rcx = update_address_register(regs.rcx, string_io.address_size, remaining);
    }
    vcpu.set_regs(&regs)
        .map_err(|_| VmError::BackendUnavailable("avm set_regs failed"))?;

    if !string_io.rep || copied_units >= requested_units {
        advance_guest_rip(vcpu, exit.instruction_len)?;
    }
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn handle_string_write_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
    string_io: IoStringInfo,
) -> Result<bool, VmError> {
    let mut regs = vcpu
        .regs()
        .map_err(|_| VmError::BackendUnavailable("avm get_regs failed"))?;
    let sregs = vcpu
        .sregs()
        .map_err(|_| VmError::BackendUnavailable("avm get_sregs failed"))?;

    let requested_units = if string_io.rep {
        address_register_value(regs.rcx, string_io.address_size) as usize
    } else {
        1
    };
    if requested_units == 0 {
        advance_guest_rip(vcpu, exit.instruction_len)?;
        return Ok(true);
    }

    let max_units = MAX_STRING_IO_BYTES / exit.access_size as usize;
    let units = requested_units.min(max_units);
    let byte_count = units * exit.access_size as usize;
    let mut buffer = [0u8; MAX_STRING_IO_BYTES];
    let mut insn = [0u8; 15];
    let length = exit.instruction_len.min(15) as usize;
    read_guest_bytes(
        instance,
        vcpu,
        sregs.cs_base.wrapping_add(sregs.rip),
        &mut insn[..length],
    )?;
    let source = string_source(&sregs, &insn[..length]);
    let mut index = address_register_value(regs.rsi, string_io.address_size);
    let step = exit.access_size as u64;

    if sregs.rflags & (1 << 10) == 0 {
        read_guest_bytes(
            instance,
            vcpu,
            source.wrapping_add(index),
            &mut buffer[..byte_count],
        )?;
    } else {
        for chunk in buffer[..byte_count].chunks_exact_mut(exit.access_size as usize) {
            let linear = source.wrapping_add(index);
            read_guest_bytes(instance, vcpu, linear, chunk)?;
            index = if (sregs.rflags & (1 << 10)) != 0 {
                index.wrapping_sub(step)
            } else {
                index.wrapping_add(step)
            };
        }
    }
    let bytes = &buffer[..byte_count];
    let copied = if serial::is_com1_port(exit.io_port) {
        for unit in bytes.chunks_exact(exit.access_size as usize) {
            let single = VmExitInfo { io_data: unit[0] as u64, ..*exit };
            if let Some(action) = serial_io_action(&mut instance.serial, &single) {
                instance.direct_console.extend_from_slice(&action.output);
            }
        }
        byte_count
    } else if let Some(copied) = instance.ide.data_string_write_from(exit, bytes) {
        copied
    } else {
        return Ok(false);
    };
    let copied_units = copied / exit.access_size as usize;

    if copied == 0 {
        return Err(VmError::InvalidState("short string write"));
    }
    let index = if sregs.rflags & (1 << 10) != 0 {
        regs.rsi.wrapping_sub(copied as u64)
    } else {
        regs.rsi.wrapping_add(copied as u64)
    };
    regs.rsi = update_address_register(regs.rsi, string_io.address_size, index);
    if string_io.rep {
        let remaining = requested_units.saturating_sub(copied_units) as u64;
        regs.rcx = update_address_register(regs.rcx, string_io.address_size, remaining);
    }
    vcpu.set_regs(&regs)
        .map_err(|_| VmError::BackendUnavailable("avm set_regs failed"))?;

    if !string_io.rep || copied_units >= requested_units {
        advance_guest_rip(vcpu, exit.instruction_len)?;
    }
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn handle_pci_io_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, VmError> {
    if exit.reason == exit_reason::IO_INSTRUCTION {
        for (i, controller) in instance.usb.iter_mut().enumerate() {
            if let Some((base, _, _)) = instance
                .pci
                .usb(i)
                .filter(|(base, _, _)| exit.io_port.wrapping_sub(*base) < 32)
            {
                let v = controller.io(
                    exit.io_port - base,
                    exit.access_size,
                    (exit.is_read == 0).then_some(exit.io_data as u32),
                );
                if exit.is_read != 0 {
                    write_io_read_value(vcpu, exit.access_size, v)?;
                }
                advance_guest_rip(vcpu, exit.instruction_len)?;
                return Ok(true);
            }
        }
    }
    let Some(action) = instance.pci.io_action(exit) else {
        return Ok(false);
    };

    if let Some(value) = action.read_value {
        write_io_read_value(vcpu, exit.access_size, value)?;
    }
    advance_guest_rip(vcpu, exit.instruction_len)?;
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn handle_platform_io_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, VmError> {
    let Some(action) = platform_io_action(&mut instance.platform_io, exit) else {
        return Ok(false);
    };

    if let Some(value) = action.read_value {
        write_io_read_value(vcpu, exit.access_size, value)?;
    }
    advance_guest_rip(vcpu, exit.instruction_len)?;
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn handle_apic_mmio_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, VmError> {
    if exit.reason != exit_reason::EPT_VIOLATION || !is_apic_mmio(exit.guest_phys_addr) {
        return Ok(false);
    };
    handle_mmio_exit(instance, vcpu, exit, |instance, access| {
        let action = apic_mmio_action(&mut instance.apic, access).unwrap_or_default();
        if access.is_read == 0 && access.guest_phys_addr == apic::LAPIC_MMIO_BASE + 0x300 {
            smp::send(instance, access.io_data as u32)?;
        }
        Ok(action.read_value)
    })?;
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn handle_training_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, VmError> {
    let Some(slot) = instance.pci.training() else { return Ok(false) };
    if exit.reason != exit_reason::EPT_VIOLATION
        || exit.guest_phys_addr.wrapping_sub(slot.base) >= training::BYTES
    {
        return Ok(false);
    }
    handle_mmio_exit(instance, vcpu, exit, |instance, access| {
        let offset = access.guest_phys_addr - slot.base;
        let now = anyos_std::sys::uptime_ms();
        if access.is_read != 0 {
            let value = instance.training.read(offset, access.access_size);
            record::access(instance, now, "read", &alloc::format!("{offset:#x} = {value:#x}"));
            return Ok(Some(value));
        }
        record::access(instance, now, "write", &alloc::format!("{offset:#x} = {:#x}", access.io_data));
        instance.training.write(offset, access.access_size, access.io_data, now);
        Ok(None)
    })?;
    Ok(true)
}

/// Lets the network cards work and returns their interrupt lines.
#[cfg(not(target_os = "linux"))]
fn run_networks(instance: &mut VmInstance, now: u32) -> [Option<u8>; 2] {
    let mut lines = [None; 2];
    let mut sent = Vec::new();
    for network in &mut instance.networks {
        let card = match &mut network.card {
            Card::Intel(card) => card,
            Card::Virtio(card) => {
                let Some(slot) = instance.pci.virtio_network(network.slot) else { continue };
                let ram = if slot.dma && instance.guest_memory_addr != 0 {
                    // One thread at a time works on the devices.
                    unsafe {
                        core::slice::from_raw_parts_mut(
                            instance.guest_memory_addr as *mut u8,
                            instance.guest_memory_size,
                        )
                    }
                } else {
                    &mut []
                };
                card.collect(ram);
                let room = card.room();
                for frame in network.cable.exchange(now, &mut card.outgoing, room) {
                    card.receive(frame);
                }
                card.deliver(ram);
                let (line, messages) = virtio_interrupts(&mut card.transport, &slot);
                lines[network.slot] = line;
                sent.extend(messages);
                continue;
            }
        };
        let Some(slot) = instance.pci.network(network.slot) else { continue };
        if slot.dma && instance.guest_memory_addr != 0 {
            // One thread at a time works on the devices.
            let ram = unsafe {
                core::slice::from_raw_parts_mut(
                    instance.guest_memory_addr as *mut u8,
                    instance.guest_memory_size,
                )
            };
            let room = card.room();
            for frame in network.cable.exchange(now, &mut card.outgoing, room) {
                card.receive(frame);
            }
            card.tick(ram);
        }
        lines[network.slot] = slot.line.filter(|_| card.irq());
    }
    for (address, data) in sent {
        smp::message(instance, address, data);
    }
    lines
}

#[cfg(not(target_os = "linux"))]
fn handle_network_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, VmError> {
    for index in 0..instance.networks.len() {
        let Some(slot) = instance.pci.network(instance.networks[index].slot) else { continue };
        if exit.reason == exit_reason::EPT_VIOLATION {
            let Some(base) = slot.memory else { continue };
            if exit.guest_phys_addr.wrapping_sub(base) >= e1000::BYTES {
                continue;
            }
            handle_mmio_exit(instance, vcpu, exit, |instance, access| {
                let Card::Intel(card) = &mut instance.networks[index].card else { return Ok(None) };
                let offset = access.guest_phys_addr - base;
                if access.is_read != 0 {
                    return Ok(Some(card.read(offset) >> ((offset & 3) * 8)));
                }
                card.write(offset, access.io_data as u32);
                Ok(None)
            })?;
            return Ok(true);
        }
        let port = slot.ports.map(|base| exit.io_port.wrapping_sub(base));
        if let Some(offset) = port.filter(|&offset| {
            exit.reason == exit_reason::IO_INSTRUCTION && offset < 64
        }) {
            let Card::Intel(card) = &mut instance.networks[index].card else { continue };
            if exit.is_read != 0 {
                let value = card.io(offset, None) >> ((offset & 3) * 8);
                write_io_read_value(vcpu, exit.access_size, value)?;
            } else {
                card.io(offset, Some(exit.io_data as u32));
            }
            advance_guest_rip(vcpu, exit.instruction_len)?;
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(not(target_os = "linux"))]
fn handle_virtio_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, VmError> {
    if exit.reason != exit_reason::EPT_VIOLATION {
        return Ok(false);
    }
    let within = |slot: Option<pci::VirtioSlot>| {
        slot?.base.filter(|base| exit.guest_phys_addr.wrapping_sub(*base) < virtio::BYTES)
    };
    let pci = &instance.pci;
    let found = within(pci.graphics())
        .map(|base| (VirtioDevice::Graphics, base))
        .or_else(|| Some((VirtioDevice::Channel, within(pci.channel())?)))
        .or_else(|| (0..3).find_map(|i| Some((VirtioDevice::Disk(i), within(pci.disk(i))?))))
        .or_else(|| (0..2).find_map(|i| Some((VirtioDevice::Network(i), within(pci.virtio_network(i))?))));
    let Some((device, base)) = found else { return Ok(false) };
    handle_mmio_exit(instance, vcpu, exit, |instance, access| {
        let (offset, width) = ((access.guest_phys_addr - base) as u32, access.access_size);
        macro_rules! access {
            ($device:expr) => {
                match $device {
                    Some(device) if access.is_read != 0 => Some(device.read(offset, width)),
                    Some(device) => {
                        device.write(offset, width, access.io_data);
                        None
                    }
                    None => None,
                }
            };
        }
        Ok(match device {
            VirtioDevice::Graphics => access!(&mut instance.gpu),
            VirtioDevice::Channel => access!(&mut instance.channel),
            VirtioDevice::Disk(index) => access!(instance.disks.get_mut(index)),
            VirtioDevice::Network(slot) => access!(instance.networks.iter_mut().find_map(|network| match &mut network.card {
                Card::Virtio(card) if network.slot == slot => Some(card),
                _ => None,
            })),
        })
    })?;
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn handle_fast_usb_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, VmError> {
    let base = instance.pci.fast_usb().and_then(|slot| slot.base);
    let Some(base) = base.filter(|base| {
        exit.reason == exit_reason::EPT_VIOLATION && exit.guest_phys_addr.wrapping_sub(*base) < xhci::BYTES
    }) else {
        return Ok(false);
    };
    handle_mmio_exit(instance, vcpu, exit, |instance, access| {
        let Some(controller) = &mut instance.fast_usb else { return Ok(None) };
        let (offset, width) = ((access.guest_phys_addr - base) as u32, access.access_size);
        if access.is_read != 0 {
            return Ok(Some(controller.read(offset, width)));
        }
        controller.write(offset, width, access.io_data);
        Ok(None)
    })?;
    Ok(true)
}

/// Lets the controller for lent devices work and returns its interrupt line.
#[cfg(not(target_os = "linux"))]
fn run_fast_usb(instance: &mut VmInstance, now: u32) -> Option<u8> {
    let controller = instance.fast_usb.as_mut()?;
    let slot = instance.pci.fast_usb()?;
    if instance.guest_memory_addr == 0 {
        return None;
    }
    // One thread at a time works on the devices.
    let ram = unsafe {
        core::slice::from_raw_parts_mut(instance.guest_memory_addr as *mut u8, instance.guest_memory_size)
    };
    let lent = &mut instance.lent;
    for news in lending::news() {
        match news {
            lending::News::Here(number, speed) => match controller.plug(speed) {
                Some(port) => lent.push((number, port)),
                None => lending::order([lending::Order::Back(number)]),
            },
            lending::News::Gone(number) => {
                if let Some(at) = lent.iter().position(|l| l.0 == number) {
                    controller.unplug(lent.swap_remove(at).1, ram);
                }
            }
            lending::News::Answer(id, answer) => controller.answer(id, answer, ram),
        }
    }
    if !slot.dma {
        return None;
    }
    controller.tick(now, ram);
    for (number, port) in instance.lent.iter() {
        let asks = controller.take_asks(*port).into_iter();
        lending::order(asks.map(|(id, ask)| lending::Order::Do(*number, id, ask)));
    }
    match slot.messages {
        Some(allowed) => {
            if let Some((address, data)) = controller.take_message(allowed) {
                smp::message(instance, address, data);
            }
            None
        }
        None => slot.line.filter(|_| controller.irq()),
    }
}

#[cfg(not(target_os = "linux"))]
#[derive(Clone, Copy)]
enum VirtioDevice {
    Graphics,
    Channel,
    Disk(usize),
    Network(usize),
}

/// Lets the channel for the clipboard work and returns its interrupt line.
#[cfg(not(target_os = "linux"))]
fn run_channel(instance: &mut VmInstance) -> Option<u8> {
    let console = instance.channel.as_mut()?;
    let slot = instance.pci.channel()?;
    let ram = if slot.dma && instance.guest_memory_addr != 0 {
        // One thread at a time works on the devices.
        unsafe {
            core::slice::from_raw_parts_mut(
                instance.guest_memory_addr as *mut u8,
                instance.guest_memory_size,
            )
        }
    } else {
        &mut []
    };
    let agent = &mut instance.agent;
    console.collect(ram, |news| match news {
        Ok(data) => agent.feed(data),
        Err(event) => agent.restart(event == virtio::console::Event::Opened),
    });
    console.outgoing.extend(agent.output.drain(..));
    console.deliver(ram);
    let (line, messages) = virtio_interrupts(&mut console.transport, &slot);
    for (address, data) in messages {
        smp::message(instance, address, data);
    }
    line
}

/// Lets the virtio graphics card work and returns its interrupt line.
#[cfg(not(target_os = "linux"))]
fn run_graphics(instance: &mut VmInstance) -> Option<u8> {
    let gpu = instance.gpu.as_mut()?;
    let slot = instance.pci.graphics()?;
    let ram = if slot.dma && instance.guest_memory_addr != 0 {
        // One thread at a time works on the devices.
        unsafe {
            core::slice::from_raw_parts_mut(
                instance.guest_memory_addr as *mut u8,
                instance.guest_memory_size,
            )
        }
    } else {
        &mut []
    };
    if gpu.accelerated() {
        gpu.place_window(instance.pci.graphics_window());
        if !ram.is_empty() {
            for done in graphics::results() {
                gpu.finish(done, ram);
            }
        }
    }
    gpu.tick(ram);
    graphics::send(gpu.take_orders());
    let (line, messages) = virtio_interrupts(&mut gpu.transport, &slot);
    for (address, data) in messages {
        smp::message(instance, address, data);
    }
    line
}

/// The interrupt line of a virtio device, or the messages that it sends instead.
#[cfg(not(target_os = "linux"))]
fn virtio_interrupts(device: &mut virtio::Transport, slot: &pci::VirtioSlot) -> (Option<u8>, Vec<(u32, u32)>) {
    match slot.messages {
        Some(allowed) => (None, device.take_messages(allowed)),
        None => (slot.line.filter(|_| device.irq()), Vec::new()),
    }
}

/// Lets the virtio disks work and returns their interrupt lines.
#[cfg(not(target_os = "linux"))]
fn run_disks(instance: &mut VmInstance) -> [Option<u8>; 3] {
    let mut lines = [None; 3];
    let mut sent = Vec::new();
    for (index, disk) in instance.disks.iter_mut().enumerate() {
        let Some(slot) = instance.pci.disk(index) else { continue };
        let ram = if slot.dma && instance.guest_memory_addr != 0 {
            // One thread at a time works on the devices.
            unsafe {
                core::slice::from_raw_parts_mut(
                    instance.guest_memory_addr as *mut u8,
                    instance.guest_memory_size,
                )
            }
        } else {
            &mut []
        };
        disk.tick(ram);
        let (line, messages) = virtio_interrupts(&mut disk.transport, &slot);
        lines[index] = line;
        sent.extend(messages);
    }
    for (address, data) in sent {
        smp::message(instance, address, data);
    }
    lines
}

/// Lets the training device work and passes on its interrupt.
#[cfg(not(target_os = "linux"))]
fn run_training(instance: &mut VmInstance, now: u32) {
    let Some(slot) = instance.pci.training() else { return };
    let ram = if slot.dma && instance.guest_memory_addr != 0 {
        // One thread at a time works on the devices.
        unsafe {
            core::slice::from_raw_parts_mut(
                instance.guest_memory_addr as *mut u8,
                instance.guest_memory_size,
            )
        }
    } else {
        &mut []
    };
    if instance.training.tick(now, ram) {
        if let Some((address, data)) = slot.msi {
            smp::message(instance, address, data);
        }
        if let Some(recorder) = &mut instance.recorder {
            recorder.event(now, "interrupt", &[], if slot.msi.is_some() { "" } else { "off" });
        }
    }
}

/// Start transfers and take over what the background has finished.
#[cfg(not(target_os = "linux"))]
fn run_ide(instance: &mut VmInstance) {
    if !instance.ide.dma_ready() {
        return;
    }
    // One thread at a time works on the devices. The guest may change its
    // memory meanwhile, as with a real drive.
    // Never map MMIO, display storage or any bytes beyond guest RAM.
    let allowed = matches!(instance.pci.ide_bus_master(), Some((_, true)));
    let ram = if allowed && instance.guest_memory_addr != 0 {
        unsafe {
            core::slice::from_raw_parts_mut(
                instance.guest_memory_addr as *mut u8,
                instance.guest_memory_size,
            )
        }
    } else {
        &mut []
    };
    instance.ide.run_dma(ram);
}

#[cfg(not(target_os = "linux"))]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Injection {
    None,
    Done,
    /// The guest does not accept the waiting interrupt at the moment.
    Later,
}

#[cfg(not(target_os = "linux"))]
fn inject_pending_device_irqs(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
) -> Result<Injection, VmError> {
    // Latch routed edges before considering the running CPU's IF and
    // priority. Linux may assign the two IDE channels to different CPUs.
    let cpu = instance.vcpu_id as usize;
    if instance.processors[cpu].has_nmi() && processor_state(vcpu)?.interrupt_shadow == 0 {
        instance.processors[cpu].take_nmi();
        vcpu.inject_nmi()
            .map_err(|_| VmError::BackendUnavailable("cannot interrupt the processor"))?;
        return Ok(Injection::Done);
    }
    let now = anyos_std::sys::uptime_ms();
    if cpu == 0 {
        instance.save_flash(false);
        if let Some(chip) = &mut instance.tpm {
            chip.save(false);
        }
        sound::tend(now);
    }
    run_training(instance, now);
    let networks = run_networks(instance, now);
    let graphics = run_graphics(instance);
    let disks = run_disks(instance);
    let channel = run_channel(instance);
    let fast_usb = run_fast_usb(instance, now);
    let [timer, ps2, rtc, power] = instance.platform_io.pending_irqs(now);
    let mut usb = [None; 3];
    for (i, controller) in instance.usb.iter_mut().enumerate() {
        if let Some((_, true, line)) = instance.pci.usb(i) {
            if instance.guest_memory_addr != 0 {
                // One thread at a time works on the devices.
                let ram = unsafe {
                    core::slice::from_raw_parts_mut(
                        instance.guest_memory_addr as *mut u8,
                        instance.guest_memory_size,
                    )
                };
                controller.tick(now, ram);
                if controller.irq() {
                    usb[i] = line;
                }
            }
        }
    }
    run_ide(instance);
    let [ata, cd] = instance.ide.pending_irqs();
    let serial = instance.serial.pending_irq().then_some(SERIAL_IRQ);
    let mut pic = None;
    for line in [timer, ps2, rtc, power, serial, ata, cd, usb[0], usb[1], usb[2], networks[0], networks[1], graphics, channel, fast_usb]
        .into_iter()
        .chain(disks)
        .flatten()
    {
        if let Some(route) = instance.apic.route(line) {
            if smp::route_device(
                instance.vcpu_id as usize,
                &mut instance.apic.lapic,
                &mut instance.processors,
                route,
            ) {
                ack_device_irq(instance, line);
            }
        } else if instance.vcpu_id == 0 && pic.is_none() {
            pic = instance
                .platform_io
                .irq_vector(line)
                .map(|vector| (line, vector));
        }
    }
    let local = inject_pending_local_apic_irq(instance, vcpu)?;
    let Some((line, vector)) = pic.filter(|_| local == Injection::None) else {
        return Ok(local);
    };
    let result = deliver_interrupt(instance, vcpu, vector, false)?;
    if result == Injection::Done {
        ack_device_irq(instance, line);
    }
    Ok(result)
}

#[cfg(not(target_os = "linux"))]
fn processor_state(vcpu: &libavm::AvmVcpu) -> Result<libavm::AvmSregs, VmError> {
    vcpu.sregs().map_err(|_| VmError::BackendUnavailable("cannot read CPU state"))
}

#[cfg(not(target_os = "linux"))]
fn ack_device_irq(instance: &mut VmInstance, line: u8) {
    match line {
        SERIAL_IRQ => instance.serial.ack_irq(),
        14 | 15 => instance.ide.ack_irq(line),
        _ => instance.platform_io.ack_irq(line),
    }
}

#[cfg(not(target_os = "linux"))]
fn inject_pending_local_apic_irq(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
) -> Result<Injection, VmError> {
    if let Some(vector) = instance.apic.pending_local_irq() {
        instance.apic.lapic.raise(vector);
        instance.apic.ack_local_irq(vector);
    }
    let Some(vector) = instance.apic.lapic.pending_ipi() else {
        return Ok(Injection::None);
    };
    deliver_interrupt(instance, vcpu, vector, true)
}

#[cfg(not(target_os = "linux"))]
fn deliver_interrupt(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    vector: u8,
    lapic: bool,
) -> Result<Injection, VmError> {
    let s = processor_state(vcpu)?;
    if lapic && !instance.apic.lapic.eligible(vector, s.cr8) {
        return Ok(Injection::None);
    }
    if s.rflags & 512 == 0 || s.interrupt_shadow != 0 {
        return Ok(Injection::Later);
    }
    vcpu.inject_irq(vector)
        .map_err(|_| VmError::BackendUnavailable("avm inject_irq failed"))?;
    if lapic {
        instance.apic.lapic.accept(vector);
    }
    Ok(Injection::Done)
}

#[cfg(not(target_os = "linux"))]
fn handle_msr_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, VmError> {
    match exit.reason {
        exit_reason::RDMSR => {
            let value = msr_read(&instance.msrs, exit.msr_index);
            write_msr_read_value(vcpu, value)?;
            advance_guest_rip(vcpu, exit.instruction_len)?;
            Ok(true)
        }
        exit_reason::WRMSR if matches!(exit.msr_index, clock::WALL | clock::SYSTEM) => {
            // One thread at a time works on the devices.
            let ram = unsafe {
                core::slice::from_raw_parts_mut(
                    instance.guest_memory_addr as *mut u8,
                    instance.guest_memory_size,
                )
            };
            clock::write(ram, exit.msr_index, exit.io_data, anyos_std::timezone::now_utc());
            advance_guest_rip(vcpu, exit.instruction_len)?;
            Ok(true)
        }
        exit_reason::WRMSR => {
            msr_write(&mut instance.msrs, exit.msr_index, exit.io_data);
            sync_guest_msr_side_effects(vcpu, exit.msr_index, &instance.msrs)?;
            advance_guest_rip(vcpu, exit.instruction_len)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

#[cfg(not(target_os = "linux"))]
fn handle_xsetbv_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, VmError> {
    if exit.reason != exit_reason::XSETBV {
        return Ok(false);
    }
    if exit.msr_index == 0 {
        instance.msrs.xcr0 = exit.io_data;
    }
    advance_guest_rip(vcpu, exit.instruction_len)?;
    Ok(true)
}

fn string_source(s: &libavm::AvmSregs, insn: &[u8]) -> u64 {
    let mut base = s.ds_base;
    for &prefix in insn {
        match prefix {
            0x26 => base = s.es_base,
            0x2e => base = s.cs_base,
            0x36 => base = s.ss_base,
            0x3e => base = s.ds_base,
            0x64 => base = s.fs_base,
            0x65 => base = s.gs_base,
            0x66 | 0x67 | 0xf2 | 0xf3 => {}
            _ => break,
        }
    }
    base
}
