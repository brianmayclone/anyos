use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::errors::AsldError;
use crate::model::{DistroConfig, VmRunState};

mod apic;
mod aslnet;
mod assessment;
mod bootstrap;
mod e1000;
mod exit_reason;
mod firmware;
mod ide;
mod memory;
mod mmio;
mod msr;
mod pci;
mod platform;
mod ps2;
mod registers;
mod runtime_io;
mod serial;
mod smp;
#[cfg(test)]
mod tests;
#[cfg(not(target_os = "linux"))]
mod vcpu;
mod vga;
mod virtio;
use apic::ApicState;
#[cfg(not(target_os = "linux"))]
use apic::{apic_mmio_action, is_apic_mmio};
use aslnet::AslNetDevice;
#[cfg(not(target_os = "linux"))]
use assessment::{assess_boot_exit, assess_runtime_exit, describe_exit, RuntimeExitAssessment};
#[cfg(not(target_os = "linux"))]
use bootstrap::{configure_boot_vcpu, configure_direct_linux_vcpu, configure_seabios_vcpu};
#[cfg(not(target_os = "linux"))]
use e1000::is_e1000_mmio_region;
use e1000::E1000Device;
use ide::IdeController;
#[cfg(not(target_os = "linux"))]
use memory::{
    address_register_value, io_string_info, read_guest_bytes, read_guest_physical,
    update_address_register, write_guest_bytes, write_guest_physical, IoStringInfo,
};
#[cfg(not(target_os = "linux"))]
use mmio::{complete_mmio_read, prepare_mmio_exit};
use msr::MsrState;
#[cfg(not(target_os = "linux"))]
use msr::{msr_read, msr_write};
use pci::PciBus;
#[cfg(not(target_os = "linux"))]
use platform::platform_io_action;
use platform::PlatformIoState;
use runtime_io::{align_guest_memory_size, ensure_pipe};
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
const E1000_IRQ: u8 = 11;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VmInstance {
    pub distro_name: String,
    pub boot_mode: String,
    pub vm_id: u32,
    pub vcpu_id: u32,
    pub vm_handle: u64,
    pub vcpu_handle: u64,
    pub backend: String,
    pub console_pipe_name: String,
    pub input_pipe_name: String,
    direct_console: Option<Vec<u8>>,
    pub guest_memory_addr: usize,
    pub guest_memory_size: usize,
    allocation_size: usize,
    pub total_vm_exits: u64,
    pub last_vm_exit_summary: String,
    pub run_state: VmRunState,
    pub halted: bool,
    serial: SerialPortState,
    platform_io: PlatformIoState,
    pci: PciBus,
    ide: IdeController,
    net: AslNetDevice,
    e1000: E1000Device,
    display: vga::GuestFramebuffer,
    virtio_gpu: virtio::VirtioGpuDevice,
    apic: ApicState,
    msrs: MsrState,
    processors: Vec<smp::Processor>,
    firmware: firmware::Firmware,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VmBootReport {
    pub ready: bool,
    pub halted: bool,
    pub summary: String,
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

pub fn start_vm(config: &DistroConfig) -> Result<VmInstance, AsldError> {
    start_vm_impl(config)
}

pub fn boot_probe(instance: &mut VmInstance) -> Result<VmBootReport, AsldError> {
    boot_probe_impl(instance)
}

pub fn poll_runtime(instance: &mut VmInstance) -> Result<Option<VmRuntimeEvent>, AsldError> {
    poll_runtime_impl(instance)
}

pub fn stop_vm(instance: &VmInstance) -> Result<(), AsldError> {
    stop_vm_impl(instance)
}

#[cfg(target_os = "linux")]
fn start_vm_impl(config: &DistroConfig) -> Result<VmInstance, AsldError> {
    let console_pipe_name = format!("asl-console-{}", config.name);
    let input_pipe_name = format!("asl-input-{}", config.name);
    ensure_pipe(&console_pipe_name)?;
    ensure_pipe(&input_pipe_name)?;
    Ok(VmInstance {
        distro_name: config.name.clone(),
        boot_mode: crate::boot::build_boot_plan(config).mode,
        vm_id: 1,
        vcpu_id: 0,
        vm_handle: 1,
        vcpu_handle: 1,
        backend: String::from("host-stub"),
        console_pipe_name,
        input_pipe_name,
        direct_console: None,
        guest_memory_addr: 0,
        allocation_size: 0,
        guest_memory_size: align_guest_memory_size(config.resources.memory_mb),
        total_vm_exits: 0,
        last_vm_exit_summary: String::new(),
        run_state: VmRunState::Provisioned,
        halted: false,
        serial: SerialPortState::default(),
        platform_io: PlatformIoState::default(),
        pci: PciBus::default(),
        ide: IdeController::disabled(),
        net: AslNetDevice::default(),
        e1000: E1000Device::default(),
        display: vga::GuestFramebuffer::default(),
        virtio_gpu: virtio::VirtioGpuDevice::default(),
        apic: ApicState::default(),
        msrs: MsrState::default(),
        processors: Vec::new(),
        firmware: firmware::Firmware::default(),
    })
}

#[cfg(target_os = "linux")]
fn stop_vm_impl(_instance: &VmInstance) -> Result<(), AsldError> {
    Ok(())
}

#[cfg(target_os = "linux")]
fn boot_probe_impl(instance: &mut VmInstance) -> Result<VmBootReport, AsldError> {
    instance.run_state = VmRunState::BootReady;
    Ok(VmBootReport {
        ready: true,
        halted: false,
        summary: format!("boot probe skipped on {}", instance.backend),
    })
}

#[cfg(target_os = "linux")]
fn poll_runtime_impl(_instance: &mut VmInstance) -> Result<Option<VmRuntimeEvent>, AsldError> {
    Ok(None)
}

#[cfg(not(target_os = "linux"))]
fn start_vm_impl(config: &DistroConfig) -> Result<VmInstance, AsldError> {
    let disk = if crate::boot::is_seabios(config) {
        config.storage.base_image_path.as_str()
    } else {
        ""
    };
    let options = MachineOptions {
        memory_mb: config.resources.memory_mb,
        cpus: 1,
        disk,
        disk2: &config.storage.seed_image_path,
        ..Default::default()
    };
    start_with_plan(
        &config.name,
        options,
        crate::boot::build_boot_plan(config),
        false,
    )
}

/// Foreground VMs use the same machine and device model as ASL. Serial
/// data stays in the caller, independent of the ASL session broker.
#[derive(Clone, Copy, Debug, Default)]
pub struct MachineOptions<'a> {
    pub memory_mb: u32,
    pub cpus: u32,
    pub kernel: &'a str,
    pub initrd: &'a str,
    pub cmdline: &'a str,
    pub disk: &'a str,
    pub disk2: &'a str,
    pub iso: &'a str,
    pub boot_iso: bool,
    pub read_only: bool,
}

#[cfg(not(target_os = "linux"))]
pub fn start_machine(options: MachineOptions<'_>) -> Result<VmInstance, AsldError> {
    let plan = crate::boot::BootPlan {
        mode: if options.kernel.is_empty() {
            "firmware-seabios".into()
        } else {
            "direct-linux".into()
        },
        rootfs_mode: "foreground".into(),
        firmware_path: crate::boot::SEABIOS_FIRMWARE_PATH.into(),
        kernel_path: options.kernel.into(),
        initrd_path: options.initrd.into(),
        cmdline: options.cmdline.into(),
        startable: true,
        message: String::new(),
    };
    start_with_plan(
        &format!("avm-{}", anyos_std::process::getpid()),
        options,
        plan,
        true,
    )
}

impl VmInstance {
    pub fn reset_requested(&self) -> bool {
        self.direct_console.is_some() && self.platform_io.reset
    }
    pub fn powered_off(&self) -> bool {
        self.platform_io.powered_off
    }
    pub fn console_bytes(&mut self) -> Option<&mut Vec<u8>> {
        self.direct_console.as_mut()
    }

    pub fn key_input(&mut self, code: u8) {
        self.platform_io.ps2.key(code);
    }
    pub fn mouse_input(&mut self, buttons: u8, x: i8, y: i8) {
        self.platform_io.ps2.mouse(buttons, x, y);
    }

    pub fn console_input(&mut self, data: &[u8]) {
        self.serial.push_input(data);
    }
}

#[cfg(not(target_os = "linux"))]
fn start_with_plan(
    name: &str,
    options: MachineOptions,
    boot_plan: crate::boot::BootPlan,
    direct: bool,
) -> Result<VmInstance, AsldError> {
    let MachineOptions {
        memory_mb,
        disk,
        disk2,
        iso,
        cpus,
        ..
    } = options;
    if !(1..=16).contains(&cpus) {
        return Err(AsldError::InvalidArgument("invalid CPU count"));
    }
    let avm = libavm::Avm::new();
    avm.require_api_version()
        .map_err(|_| AsldError::BackendUnavailable("avm api unavailable"))?;
    let info = avm
        .backend_info()
        .map_err(|_| AsldError::BackendUnavailable("avm backend info failed"))?;
    if info.backend_kind == 0 {
        return Err(AsldError::BackendUnavailable(
            "hardware virtualization not available",
        ));
    }

    let vm = avm
        .create_vm()
        .map_err(|_| AsldError::BackendUnavailable("avm create_vm failed"))?;
    let vm_id = (vm.raw_handle() & 0xFFFF_FFFF) as u32;

    let guest_memory_size = align_guest_memory_size(memory_mb);
    let video_bytes = if direct && boot_plan.mode == "firmware-seabios" {
        vga::VGA_FB_SIZE as usize
    } else {
        0
    };
    let allocation_size = guest_memory_size + 4096 + video_bytes;
    let guest_memory = anyos_std::process::mmap_large(allocation_size);
    if guest_memory.is_null() {
        let _ = vm.destroy();
        return Err(AsldError::BackendUnavailable(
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
        memory_size: guest_memory_size as u64,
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
    if vm.set_user_memory_region(&memory_region).is_err()
        || vm.set_user_memory_region(&absent_hpet).is_err()
        || (video_bytes != 0 && vm.set_user_memory_region(&framebuffer).is_err())
        || vm.set_user_memory_region(&pmio).is_err()
        || (boot_plan.mode == "firmware-seabios" && vm.set_user_memory_region(&rom).is_err())
    {
        return Err(AsldError::BackendUnavailable(
            "avm set_user_memory_region failed",
        ));
    }

    let vcpu_id = 0u32;
    let vcpu = vm
        .create_vcpu(vcpu_id)
        .map_err(|_| AsldError::BackendUnavailable("avm create_vcpu failed"))?;
    let processors = smp::create(vm, vcpu, cpus)?;
    let boot_result = if boot_plan.mode == crate::boot::SMOKE_TEST_KERNEL_PROFILE {
        configure_boot_vcpu(&vcpu, guest_memory, guest_memory_size)
    } else if boot_plan.mode == "firmware-seabios" {
        configure_seabios_vcpu(&vcpu, guest_memory, guest_memory_size)
    } else {
        configure_direct_linux_vcpu(&boot_plan, &vcpu, guest_memory, guest_memory_size).and_then(
            |_| {
                if direct && cpus > 1 {
                    let ram =
                        unsafe { core::slice::from_raw_parts_mut(guest_memory, guest_memory_size) };
                    smp::write_mp(ram, cpus)?;
                }
                Ok(())
            },
        )
    };
    boot_result?;

    let console_pipe_name = format!("asl-console-{}", name);
    let input_pipe_name = format!("asl-input-{}", name);
    if !direct {
        ensure_pipe(&console_pipe_name)?;
        ensure_pipe(&input_pipe_name)?;
    }
    let ide = if !disk.is_empty() || !iso.is_empty() {
        let open = if direct && options.read_only {
            IdeController::open_read_only(disk)
        } else if direct {
            IdeController::open_vm_disks(disk, disk2, iso)
        } else {
            IdeController::open_asl_disks(disk, disk2)
        };
        open?
    } else {
        IdeController::disabled()
    };

    let firmware = if direct && boot_plan.mode == "firmware-seabios" {
        let video = anyos_std::fs::read_to_vec("/System/firmware/avm/vgabios-stdvga.bin")
            .unwrap_or_default();
        firmware::Firmware::new(cpus, memory_mb, video)
    } else {
        firmware::Firmware::default()
    };
    let mut platform_io = PlatformIoState::default();
    platform_io.setup(memory_mb, cpus, options.boot_iso);
    core::mem::forget(setup);
    Ok(VmInstance {
        distro_name: String::from(name),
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
        console_pipe_name,
        input_pipe_name,
        direct_console: direct.then(Vec::new),
        guest_memory_addr: guest_memory as usize,
        guest_memory_size,
        allocation_size,
        total_vm_exits: 0,
        last_vm_exit_summary: String::new(),
        run_state: VmRunState::Provisioned,
        halted: false,
        serial: SerialPortState::default(),
        platform_io,
        pci: if direct {
            PciBus::foreground()
        } else {
            PciBus::default()
        },
        ide,
        net: AslNetDevice::default(),
        e1000: E1000Device::default(),
        display: vga::GuestFramebuffer::default(),
        virtio_gpu: virtio::VirtioGpuDevice::default(),
        apic: ApicState::default(),
        msrs: {
            let mut msrs = MsrState::default();
            msrs.apic_base |= 1 << 8;
            msrs
        },
        processors,
        firmware,
    })
}

#[cfg(not(target_os = "linux"))]
fn boot_probe_impl(instance: &mut VmInstance) -> Result<VmBootReport, AsldError> {
    const MAX_BOOT_EXITS: usize = 512;

    let mut last_exit = VmExitInfo::default();
    let vcpu = libavm::AvmVcpu::from_raw_handle(instance.vcpu_handle);
    for _ in 0..MAX_BOOT_EXITS {
        drain_serial_input(instance);
        poll_e1000_rx(instance)?;
        let _ = inject_pending_device_irqs(instance, &vcpu)?;
        let mut exit = VmExitInfo::default();
        if vcpu.run(&mut exit).is_err() {
            instance.halted = true;
            instance.run_state = VmRunState::Degraded;
            return Err(AsldError::BackendUnavailable("avm vcpu run failed"));
        }
        record_vm_exit_sample(instance, &exit);
        if handle_emulated_exit(instance, &vcpu, &exit)? {
            if instance.powered_off() || instance.reset_requested() {
                break;
            }
            continue;
        }
        if matches!(exit.reason, exit_reason::HLT | exit_reason::HLT_EMULATED)
            && inject_pending_device_irqs(instance, &vcpu)?
        {
            continue;
        }
        let mut assessment = assess_boot_exit(&exit);
        if assessment.ready
            && assessment.halted
            && instance.boot_mode != crate::boot::SMOKE_TEST_KERNEL_PROFILE
        {
            if instance.serial.output_bytes() == 0 {
                assessment.ready = false;
                assessment.summary = format!(
                    "guest halted before serial output ({})",
                    describe_exit(&exit)
                );
            } else {
                let _ = vcpu.resume();
                assessment.halted = false;
                assessment.summary = format!(
                    "guest reached idle halt; runtime remains active ({})",
                    describe_exit(&exit)
                );
            }
        }
        last_exit = exit;
        if !assessment.should_continue {
            instance.halted = assessment.halted;
            instance.run_state = if assessment.ready {
                if assessment.halted {
                    VmRunState::Halted
                } else {
                    VmRunState::BootReady
                }
            } else {
                VmRunState::Degraded
            };
            return Ok(VmBootReport {
                ready: assessment.ready,
                halted: assessment.halted,
                summary: assessment.summary,
            });
        }
    }

    instance.run_state = VmRunState::Degraded;
    Ok(VmBootReport {
        ready: false,
        halted: false,
        summary: format!(
            "boot probe exceeded exit budget on {} (last exit: {})",
            instance.backend,
            describe_exit(&last_exit)
        ),
    })
}

#[cfg(not(target_os = "linux"))]
fn poll_runtime_impl(instance: &mut VmInstance) -> Result<Option<VmRuntimeEvent>, AsldError> {
    let max_exits = if instance.direct_console.is_some() {
        32
    } else {
        4
    };

    if instance.halted {
        return Ok(None);
    }

    let mut idle = 0;
    for _ in 0..max_exits {
        smp::schedule(instance);
        let vcpu = libavm::AvmVcpu::from_raw_handle(instance.vcpu_handle);
        drain_serial_input(instance);
        poll_e1000_rx(instance)?;
        let interrupted = inject_pending_device_irqs(instance, &vcpu)?;
        let current = &mut instance.processors[instance.vcpu_id as usize];
        if current.halted && !interrupted {
            idle += 1;
            if idle >= instance.processors.len() {
                anyos_std::process::sleep(1);
                break;
            }
            continue;
        }
        idle = 0;
        current.halted = false;
        let mut exit = VmExitInfo::default();
        if vcpu.run(&mut exit).is_err() {
            instance.halted = true;
            instance.run_state = VmRunState::Degraded;
            return Err(AsldError::BackendUnavailable("avm vcpu run failed"));
        }
        record_vm_exit_sample(instance, &exit);
        if handle_emulated_exit(instance, &vcpu, &exit)? {
            if instance.powered_off() || instance.reset_requested() {
                break;
            }
            continue;
        }
        if is_runtime_idle_hlt(instance, &exit) {
            // HLT remains asleep until an actual IRQ, INIT or SIPI arrives.
            // In particular a CPU with IF=0 must not execute past the halt.
            instance.processors[instance.vcpu_id as usize].halted = true;
            continue;
        }
        match assess_runtime_exit(&exit) {
            RuntimeExitAssessment::Continue => continue,
            RuntimeExitAssessment::Record(event) => {
                instance.halted = event.halted;
                instance.run_state = if event.fatal {
                    VmRunState::Degraded
                } else if event.halted {
                    VmRunState::Halted
                } else {
                    VmRunState::Running
                };
                return Ok(Some(event));
            }
        }
    }

    instance.run_state = VmRunState::Running;
    Ok(None)
}

#[cfg(not(target_os = "linux"))]
fn record_vm_exit_sample(instance: &mut VmInstance, exit: &VmExitInfo) {
    instance.total_vm_exits = instance.total_vm_exits.saturating_add(1);
    if instance.direct_console.is_none() || instance.total_vm_exits % 256 == 0 {
        instance.last_vm_exit_summary = describe_exit(exit);
    }
}

#[cfg(not(target_os = "linux"))]
fn is_runtime_idle_hlt(instance: &VmInstance, exit: &VmExitInfo) -> bool {
    instance.boot_mode != crate::boot::SMOKE_TEST_KERNEL_PROFILE
        && matches!(exit.reason, exit_reason::HLT | exit_reason::HLT_EMULATED)
}

#[cfg(not(target_os = "linux"))]
fn stop_vm_impl(instance: &VmInstance) -> Result<(), AsldError> {
    instance.ide.close();
    let vm = libavm::AvmVm::from_raw_handle(instance.vm_handle);
    if vm.destroy().is_err() {
        return Err(AsldError::BackendUnavailable("avm destroy_vm failed"));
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
) -> Result<bool, AsldError> {
    if matches!(exit.reason, exit_reason::INVD | exit_reason::WBINVD) {
        // Guest memory is coherent. Never execute a global host flush.
        advance_guest_rip(vcpu, exit.instruction_len.max(2))?;
        return Ok(true);
    }
    if firmware::Firmware::handle(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_serial_io_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_ide_io_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if instance.direct_console.is_none() && handle_asl_net_io_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_pci_io_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_platform_io_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if vga::handle_vga_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if instance.direct_console.is_none() && virtio::handle_virtio_gpu_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if instance.direct_console.is_none() && handle_e1000_mmio_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_apic_mmio_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if handle_msr_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    if instance.direct_console.is_some() && exit.reason == exit_reason::IO_INSTRUCTION {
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
            instance
                .direct_console
                .as_mut()
                .unwrap()
                .push(exit.io_data as u8);
        }
        advance_guest_rip(vcpu, exit.instruction_len)?;
        return Ok(true);
    }
    if handle_xsetbv_exit(instance, vcpu, exit)? {
        return Ok(true);
    }
    Ok(false)
}

#[cfg(not(target_os = "linux"))]
fn handle_serial_io_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, AsldError> {
    let Some(action) = serial_io_action(&mut instance.serial, exit) else {
        return Ok(false);
    };

    if !action.output.is_empty() {
        if let Some(output) = instance.direct_console.as_mut() {
            output.extend_from_slice(&action.output);
        } else {
            let _ = crate::broker::write_console_bytes(&instance.distro_name, &action.output);
        }
    }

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
) -> Result<bool, AsldError> {
    if handle_ide_string_io_exit(instance, vcpu, exit)? {
        return Ok(true);
    }

    let Some(action) = instance.ide.io_action(exit) else {
        return Ok(false);
    };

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
) -> Result<bool, AsldError> {
    let Some(string_io) = io_string_info(exit) else {
        return Ok(false);
    };
    if !matches!(exit.io_port, 0x170 | 0x1f0) || !matches!(exit.access_size, 2 | 4) {
        return Ok(false);
    }
    if exit.is_read == 0 {
        return handle_ide_string_write_exit(instance, vcpu, exit, string_io);
    }

    let mut regs = vcpu
        .regs()
        .map_err(|_| AsldError::BackendUnavailable("avm get_regs failed"))?;
    let sregs = vcpu
        .sregs()
        .map_err(|_| AsldError::BackendUnavailable("avm get_sregs failed"))?;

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
        return Err(AsldError::InvalidState("short IDE read"));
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
        .map_err(|_| AsldError::BackendUnavailable("avm set_regs failed"))?;

    if !string_io.rep || copied_units >= requested_units {
        advance_guest_rip(vcpu, exit.instruction_len)?;
    }
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn handle_ide_string_write_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
    string_io: IoStringInfo,
) -> Result<bool, AsldError> {
    let mut regs = vcpu
        .regs()
        .map_err(|_| AsldError::BackendUnavailable("avm get_regs failed"))?;
    let sregs = vcpu
        .sregs()
        .map_err(|_| AsldError::BackendUnavailable("avm get_sregs failed"))?;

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
    let Some(copied) = instance
        .ide
        .data_string_write_from(exit, &buffer[..byte_count])
    else {
        return Ok(false);
    };
    let copied_units = copied / exit.access_size as usize;

    if copied == 0 {
        return Err(AsldError::InvalidState("short IDE write"));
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
        .map_err(|_| AsldError::BackendUnavailable("avm set_regs failed"))?;

    if !string_io.rep || copied_units >= requested_units {
        advance_guest_rip(vcpu, exit.instruction_len)?;
    }
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn handle_asl_net_io_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, AsldError> {
    let Some(action) = instance.net.io_action(exit) else {
        return Ok(false);
    };

    if let Some(frame) = action
        .tx_frame
        .filter(|_| instance.direct_console.is_none())
    {
        crate::broker::network_tx_frame(&instance.distro_name, &frame)?;
    }
    if action.rx_poll && instance.direct_console.is_none() {
        if let Some(frame) = crate::broker::network_rx_frame(&instance.distro_name, 1518)? {
            instance.net.load_rx_frame(frame);
        }
    }
    if let Some(value) = action.read_value {
        write_io_read_value(vcpu, exit.access_size, value)?;
    }
    advance_guest_rip(vcpu, exit.instruction_len)?;
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn handle_pci_io_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, AsldError> {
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
) -> Result<bool, AsldError> {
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
) -> Result<bool, AsldError> {
    if exit.reason != exit_reason::EPT_VIOLATION || !is_apic_mmio(exit.guest_phys_addr) {
        return Ok(false);
    };
    let prepared = prepare_mmio_exit(instance, vcpu, exit)?;
    let Some(action) = apic_mmio_action(&mut instance.apic, &prepared.exit) else {
        return Ok(false);
    };

    if let Some(value) = action.read_value {
        complete_mmio_read(vcpu, &prepared, value)?;
    } else if exit.guest_phys_addr == apic::LAPIC_MMIO_BASE + 0x300 {
        smp::send(instance, prepared.exit.io_data as u32)?;
    }
    advance_guest_rip(vcpu, prepared.instruction_len())?;

    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn handle_e1000_mmio_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, AsldError> {
    if exit.reason != exit_reason::EPT_VIOLATION || !is_e1000_mmio_region(exit.guest_phys_addr) {
        return Ok(false);
    }
    let prepared = prepare_mmio_exit(instance, vcpu, exit)?;
    let memory_addr = instance.guest_memory_addr;
    let memory_size = instance.guest_memory_size;
    let Some(action) = instance.e1000.mmio_action(
        &prepared.exit,
        |gpa, dest| read_guest_physical(memory_addr, memory_size, gpa, dest),
        |gpa, bytes| write_guest_physical(memory_addr, memory_size, gpa, bytes),
    ) else {
        return Ok(false);
    };

    for frame in action.tx_frames {
        crate::broker::network_tx_frame(&instance.distro_name, &frame)?;
    }
    if action.rx_poll && instance.direct_console.is_none() {
        if let Some(frame) = crate::broker::network_rx_frame(&instance.distro_name, 1518)? {
            let memory_addr = instance.guest_memory_addr;
            let memory_size = instance.guest_memory_size;
            let _ = instance.e1000.inject_rx_frame(
                &frame,
                |gpa, dest| read_guest_physical(memory_addr, memory_size, gpa, dest),
                |gpa, bytes| write_guest_physical(memory_addr, memory_size, gpa, bytes),
            );
        }
    }
    if let Some(value) = action.read_value {
        complete_mmio_read(vcpu, &prepared, value)?;
    }
    advance_guest_rip(vcpu, prepared.instruction_len())?;

    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn poll_e1000_rx(instance: &mut VmInstance) -> Result<(), AsldError> {
    if instance.direct_console.is_some() || !instance.e1000.wants_rx_poll() {
        return Ok(());
    }
    if let Some(frame) = crate::broker::network_rx_frame(&instance.distro_name, 1518)? {
        let memory_addr = instance.guest_memory_addr;
        let memory_size = instance.guest_memory_size;
        let _ = instance.e1000.inject_rx_frame(
            &frame,
            |gpa, dest| read_guest_physical(memory_addr, memory_size, gpa, dest),
            |gpa, bytes| write_guest_physical(memory_addr, memory_size, gpa, bytes),
        );
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn inject_pending_device_irqs(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
) -> Result<bool, AsldError> {
    // Latch routed edges before considering the running CPU's IF and
    // priority. Linux may assign the two IDE channels to different CPUs.
    let [timer, ps2, rtc] = instance
        .platform_io
        .pending_irqs(anyos_std::sys::uptime_ms());
    let [ata, cd] = instance.ide.pending_irqs();
    let serial = instance.serial.pending_irq().then_some(SERIAL_IRQ);
    let net = instance.e1000.interrupt_pending().then_some(E1000_IRQ);
    let gpu = instance
        .virtio_gpu
        .irq_pending
        .then_some(virtio::VIRTIO_GPU_IRQ);
    let mut pic = None;
    for line in [timer, ps2, rtc, serial, ata, cd, net, gpu]
        .into_iter()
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
    if inject_pending_local_apic_irq(instance, vcpu)? {
        return Ok(true);
    }
    if let Some((line, vector)) = pic {
        if deliver_interrupt(instance, vcpu, vector, false)? {
            ack_device_irq(instance, line);
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(not(target_os = "linux"))]
fn ack_device_irq(instance: &mut VmInstance, line: u8) {
    match line {
        SERIAL_IRQ => instance.serial.ack_irq(),
        14 | 15 => instance.ide.ack_irq(line),
        virtio::VIRTIO_GPU_IRQ => instance.virtio_gpu.irq_pending = false,
        E1000_IRQ => {} // Level set by the NIC until the guest reads ICR.
        _ => instance.platform_io.ack_irq(line),
    }
}

#[cfg(not(target_os = "linux"))]
fn inject_pending_local_apic_irq(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
) -> Result<bool, AsldError> {
    if let Some(vector) = instance.apic.pending_local_irq() {
        instance.apic.lapic.raise(vector);
        instance.apic.ack_local_irq(vector);
    }
    let Some(vector) = instance.apic.lapic.pending_ipi() else {
        return Ok(false);
    };
    deliver_interrupt(instance, vcpu, vector, true)
}

#[cfg(not(target_os = "linux"))]
fn deliver_interrupt(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    vector: u8,
    lapic: bool,
) -> Result<bool, AsldError> {
    let s = vcpu
        .sregs()
        .map_err(|_| AsldError::BackendUnavailable("cannot read CPU state"))?;
    if s.rflags & 512 == 0
        || s.interrupt_shadow != 0
        || (lapic && !instance.apic.lapic.eligible(vector, s.cr8))
    {
        return Ok(false);
    }
    vcpu.inject_irq(vector)
        .map_err(|_| AsldError::BackendUnavailable("avm inject_irq failed"))?;
    if lapic {
        instance.apic.lapic.accept(vector);
    }
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
fn drain_serial_input(instance: &mut VmInstance) {
    if instance.direct_console.is_some() {
        return;
    }
    let pipe = anyos_std::ipc::pipe_open(&instance.input_pipe_name);
    if pipe == 0 || pipe == u32::MAX {
        return;
    }
    let mut buf = [0u8; 128];
    loop {
        let n = anyos_std::ipc::pipe_read(pipe, &mut buf);
        if n == 0 || n == u32::MAX {
            break;
        }
        instance.serial.push_input(&buf[..n as usize]);
        if n < buf.len() as u32 {
            break;
        }
    }
    let _ = anyos_std::ipc::pipe_close(pipe);
}

#[cfg(not(target_os = "linux"))]
fn handle_msr_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, AsldError> {
    match exit.reason {
        exit_reason::RDMSR => {
            let value = msr_read(&instance.msrs, exit.msr_index);
            write_msr_read_value(vcpu, value)?;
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
) -> Result<bool, AsldError> {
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
