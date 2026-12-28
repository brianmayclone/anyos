//! ARM64 boot flow orchestration.

use crate::arch;
use crate::arch::arm64::uefi;
use crate::boot::{self, GPU_ACCEL, GPU_HW_CURSOR, NOGUI, SETUP_MODE};
use crate::drivers;
use crate::fs;
use crate::graphics;
use crate::ipc;
use crate::memory;
use crate::net;
use crate::serial_println;
use crate::task;
use core::sync::atomic::Ordering;

pub(super) fn kernel_main(firmware: u64) -> ! {
    crate::drivers::serial::init();
    crate::drivers::serial::set_verbose(true);

    let gop = if firmware == uefi::HANDOFF {
        let handoff = uefi::read().expect("Invalid ARM64 UEFI BootInfo");
        let (count, rsdp) = (handoff.info.memory_map_count, handoff.info.rsdp_addr);
        boot::set_boot_mode(1);
        serial_println!("[ARM64] UEFI BootInfo: E820={} RSDP={:#x} ram_end={:#x}",
            count, rsdp, handoff.ram_end);
        boot_params(&handoff.info.boot_params);
        handoff.fb
    } else {
        boot::set_boot_mode(0);
        None
    };

    serial_println!("  .anyOS Kernel (arm64) v{}", env!("CARGO_PKG_VERSION"));

    init_cpu();
    init_memory(firmware);
    arch::arm64::boot::seed_random(firmware);
    let hw = arch::arm64::boot::discover(firmware).expect("Invalid ARM64 firmware description");
    arch::arm64::power::init();
    run_unit_tests();
    init_platform();
    init_devices(hw.pci, gop);
    init_scheduler();
    enable_interrupts();
    start_processors(hw.cpus.len());
    init_storage();
    for dev in drivers::pci::devices() {
        if (dev.class_code, dev.subclass, dev.prog_if) == (0x0c, 3, 0x30)
            && drivers::usb::init(&dev) {
            task::scheduler::spawn(drivers::usb::poll_thread, 50, "usb_poll");
            break;
        }
    }
    for dev in drivers::pci::devices() {
        if (dev.class_code, dev.subclass) == (4, 3) && drivers::audio::hda::probe(&dev).is_some() {
            break;
        }
    }
    run_integration_tests();
    init_userspace();
}

fn boot_params(params: &[u8; 64]) {
    let n = params.iter().position(|&b| b == 0).unwrap_or(params.len());
    let Ok(text) = core::str::from_utf8(&params[..n]) else { return };
    if !text.is_empty() {
        serial_println!("Boot params: \"{}\"", text);
    }
    for token in text.split_ascii_whitespace() {
        match token {
            "verbose" | "bootlog" => drivers::serial::set_verbose(true),
            "nogui" => NOGUI.store(true, Ordering::Relaxed),
            "setup" => SETUP_MODE.store(true, Ordering::Relaxed),
            "lxe_trace" | "lxetrace" => crate::syscall::linux::set_trace_enabled(true),
            _ => {}
        }
    }
}

fn init_cpu() {
    arch::arm64::exceptions::init();
    arch::arm64::cpu_features::detect();
}

fn init_memory(addr: u64) {
    let (ram_base, ram_size) = arch::arm64::boot::detect_memory(addr).expect("Invalid ARM64 memory map");
    memory::physical::init_arm64(ram_base, ram_size);
    memory::physmap::init_arm64(ram_base, ram_size);
    memory::physical::late_init_arm64(ram_base, ram_size);
    memory::heap::init();
    serial_println!("[OK] Heap allocator initialized");
}

fn run_unit_tests() {
    #[cfg(feature = "kunit")]
    crate::kunit::runner::run_unit_tests();
}

/// The tests also use all of them.
fn start_processors(count: usize) {
    let count = count.min(arch::hal::MAX_CPUS);
    if count > 1 {
        arch::arm64::smp::start_aps(count);
    }
}

fn run_integration_tests() {
    #[cfg(feature = "kunit")]
    crate::kunit::runner::run_integration_tests();
}

fn init_platform() {
    graphics::cc_font::init();
    arch::arm64::gic::init_distributor();
    arch::arm64::smp::init_bsp();
    arch::arm64::gic::init_cpu(arch::hal::cpu_id());
    arch::arm64::exceptions::register_irq(0, halt_ipi_handler);
    arch::arm64::exceptions::register_irq(1, resched_ipi_handler);
    arch::arm64::membarrier::init();
    arch::arm64::exceptions::register_irq(
        arch::arm64::boot::timer_irq(),
        arch::arm64::generic_timer::irq_handler_with_schedule,
    );
    arch::arm64::generic_timer::init();
    arch::arm64::syscall::init_bsp();
    serial_println!("[OK] ARM64 platform initialized");
}

fn init_devices(pci: Option<drivers::pci::dt::Host>, gop: Option<uefi::RamFb>) {
    drivers::hal::init();
    drivers::hal::register_legacy_devices();

    for dev in drivers::arm::probe_all() {
        match dev.device_id() {
            1 => drivers::network::virtio_mmio::init_mmio(&dev),
            2 => drivers::arm::blk::init(&dev),
            16 => drivers::arm::gpu::init(&dev),
            18 => drivers::arm::input::init(&dev),
            other => serial_println!("  [ARM64] Unhandled VirtIO MMIO device id={}", other),
        }
    }

    if let Some(fb) = gop {
        if !drivers::arm::gpu::is_available() {
            drivers::arm::gpu::init_gop(fb);
        }
    }
    drivers::pci::arm::init(pci);
    drivers::boot_console::init();
}

fn init_scheduler() {
    task::scheduler::init();
    serial_println!("[OK] Scheduler initialized");
}

fn enable_interrupts() {
    arch::hal::enable_interrupts();
    serial_println!("[OK] Interrupts enabled");
}

fn init_storage() {
    use drivers::storage::blockdev;
    use fs::partition::PartitionType;

    // Keep an existing VirtIO boot disk as disk 0. Only select an NVMe
    // namespace when the firmware left us no MMIO boot disk.
    let mut capacity = drivers::arm::blk::capacity();
    let mut transport = blockdev::Transport::Other;
    let mut label = [0; 40];
    if capacity == 0 {
        for dev in drivers::pci::devices() {
            if (dev.class_code, dev.subclass, dev.prog_if) != (1, 8, 2) { continue; }
            drivers::storage::nvme::init_and_register(&dev);
            if let Some((sectors, model)) = drivers::storage::primary_nvme() {
                transport = blockdev::Transport::Nvme;
                capacity = sectors;
                label = model;
                drivers::storage::nvme::spread_interrupts();
                break;
            }
        }
    }
    if capacity == 0 {
        serial_println!("  [ARM64] No block device detected");
        fs::vfs::init();
        fs::vfs::mount_devfs();
        return;
    }

    blockdev::register_device(blockdev::BlockDevice {
        transport,
        id: 0,
        disk_id: 0,
        partition: None,
        part_type: PartitionType::Empty,
        start_lba: 0,
        size_sectors: capacity,
        label,
    });
    blockdev::scan_and_register_partitions(0);
    if drivers::arm::blk::capacity() != 0 {
        for dev in drivers::pci::devices() {
            if (dev.class_code, dev.subclass, dev.prog_if) != (1, 8, 2) { continue; }
            drivers::storage::nvme::init_and_register(&dev);
            if let Some(ok) = drivers::storage::nvme::check_secondary() {
                serial_println!("[ARM64] secondary NVMe read+flush={}", ok);
                drivers::storage::nvme::spread_interrupts();
                break;
            }
        }
    }

    let devices = blockdev::list_devices();
    let mut found_root_lba = false;
    for dev in &devices {
        if dev.disk_id == 0 && dev.partition.is_some() {
            serial_println!(
                "  Partition sda{}: start_lba={} type={}",
                dev.partition.unwrap() + 1,
                dev.start_lba,
                dev.part_type.label()
            );
            if !found_root_lba && dev.part_type != PartitionType::GptEsp {
                fs::vfs::set_root_partition_lba(dev.start_lba as u32);
                fs::vfs::set_root_blockdev_id(dev.id);
                found_root_lba = true;
            }
        }
    }

    fs::blockcache::init();
    fs::vfs::init();
    fs::vfs::mount("/", fs::vfs::FsType::Fat, 0);
    fs::vfs::mount_devfs();
    boot::reset_root_tmp_dir_or_halt();
}

fn init_userspace() -> ! {
    task::users::init();
    // Frees the stacks of ended threads. Before every program, as on x86-64.
    task::scheduler::spawn(task::scheduler::deferred_reaper_thread, 120, "deferred_reaper");
    task::scheduler::spawn(task::cpu_monitor::start, 10, "cpu_monitor");
    task::scheduler::spawn(drivers::audio::mixer::worker, 105, "audio_mix");
    // Writes changed files to the disk when programs stop writing.
    task::scheduler::spawn(fs::vfs::writeback_daemon, task::abi::NORMAL_USER_PRIORITY, "fs_writeback");
    // Programs for Windows wait for their registry.
    task::scheduler::spawn(crate::syscall::windows::hives::thread, task::abi::NORMAL_USER_PRIORITY, "wxe_registry");

    // Also without a network card: programs talk to each other over loopback.
    net::init();
    net::load_config_files();

    ipc::event_bus::system_emit(ipc::event_bus::EventData::new(
        ipc::event_bus::EVT_BOOT_COMPLETE,
        0,
        0,
        0,
        0,
    ));

    if !NOGUI.load(Ordering::Relaxed) {
        load_boot_dlls();
    }

    drivers::boot_console::stop_spinner();
    let amid_ok = spawn_amid();
    let confd_ok = spawn_confd();
    if !amid_ok || !confd_ok {
        serial_println!(
            "  WARN: Graphical boot aborted: amid_ok={}, confd_ok={}. Falling back to text mode.",
            amid_ok,
            confd_ok
        );
        start_textmode_console();
        task::scheduler::run();
    }

    if drivers::framebuffer::is_available() && !NOGUI.load(Ordering::Relaxed) {
        GPU_ACCEL.store(false, Ordering::Relaxed);
        GPU_HW_CURSOR.store(drivers::arm::gpu::has_hw_cursor(), Ordering::Relaxed);
        spawn_compositor(SETUP_MODE.load(Ordering::Relaxed));
    } else {
        start_textmode_console();
    }

    task::scheduler::run();
}

fn spawn_amid() -> bool {
    match task::loader::load_and_run("/System/bin/amid", "amid") {
        Ok(tid) => {
            serial_println!("[OK] AMID spawned (TID={})", tid);
            true
        }
        Err(err) => {
            serial_println!("  WARN: Failed to load AMID: {}", err);
            false
        }
    }
}

fn spawn_confd() -> bool {
    match task::loader::load_and_run("/System/bin/confd", "confd") {
        Ok(tid) => {
            serial_println!("[OK] CONFD spawned (TID={})", tid);
            true
        }
        Err(err) => {
            serial_println!("  WARN: Failed to load CONFD: {}", err);
            false
        }
    }
}

fn spawn_compositor(setup_mode: bool) {
    let result = if setup_mode {
        task::loader::load_and_run_with_args(
            "/System/compositor/compositor",
            "compositor",
            "compositor setupmode",
        )
    } else {
        task::loader::load_and_run("/System/compositor/compositor", "compositor")
    };

    match result {
        Ok(tid) => serial_println!("[OK] Userspace compositor spawned (TID={})", tid),
        Err(err) => {
            serial_println!("  WARN: Failed to load compositor: {}", err);
            start_textmode_console();
        }
    }
}

fn start_textmode_console() {
    #[cfg(target_arch = "x86_64")]
    drivers::textcon::init();
    serial_println!("[OK] Text mode: skipping compositor/init");
    match task::loader::load_and_run("/System/bin/textmode_console", "textmode_console") {
        Ok(tid) => serial_println!("[OK] textmode_console spawned (TID={})", tid),
        Err(err) => serial_println!("  WARN: Failed to load textmode_console: {}", err),
    }
}

fn load_boot_dlls() {
    const DLLS: [(&str, u64); 4] = [
        ("/Libraries/uisys.dlib", 0x0400_0000u64),
        ("/Libraries/libimage.dlib", 0x0410_0000u64),
        ("/Libraries/librender.dlib", 0x0430_0000u64),
        ("/Libraries/libcompositor.dlib", 0x0438_0000u64),
    ];

    for (path, base) in DLLS {
        let name = path.rsplit('/').next().unwrap_or(path);
        match task::dll::load_dll(path, base) {
            Ok(pages) => serial_println!("[OK] {}: {} pages", name, pages),
            Err(err) => serial_println!("[WARN] {} not loaded: {}", name, err),
        }
    }
}

fn halt_ipi_handler() {
    arch::hal::disable_interrupts();
    loop {
        arch::hal::halt();
    }
}

fn resched_ipi_handler() {
    task::scheduler::schedule_from_ipi();
}
