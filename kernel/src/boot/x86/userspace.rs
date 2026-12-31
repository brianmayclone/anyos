//! Display setup and userspace launch for x86_64 boot.

use crate::arch;
use crate::boot::{GPU_ACCEL, GPU_HW_CURSOR, SCHED_STRESS, SETUP_MODE};
use crate::boot_info::BootInfo;
use crate::drivers;
use crate::serial_println;
use crate::task;
use alloc::string::String;
use core::sync::atomic::Ordering;

pub(super) fn start_userspace(boot_info: &BootInfo, nogui: bool) -> ! {
    let Some(framebuffer) = drivers::framebuffer::info() else {
        serial_println!("FATAL: No framebuffer available, cannot start userspace.");
        loop {
            arch::hal::halt();
        }
    };

    crate::drivers::rsod::stage(&"Display mode");
    if !drivers::gpu::is_available() {
        if drivers::gpu::bochs_vga::present() {
            drivers::gpu::bochs_vga::init_and_register(
                framebuffer.addr,
                framebuffer.width,
                framebuffer.height,
                framebuffer.pitch,
            );
        } else if !drivers::gpu::firmware::register_unowned(framebuffer) {
            serial_println!("GPU: the firmware's picture cannot be used");
        }
    }

    log_gpu_driver();
    log_display_routes(boot_info);
    apply_requested_resolution();
    auto_apply_native_resolution();

    if drivers::gpu::with_gpu(|gpu| gpu.has_accel()).unwrap_or(false) {
        GPU_ACCEL.store(true, Ordering::Relaxed);
    }

    arch::hal::disable_interrupts();
    // Must outrank normal user threads (priority 100): joined process/thread
    // churn otherwise retains 2 MiB kernel stacks faster than the heap can
    // recycle them.
    task::scheduler::spawn(
        task::scheduler::deferred_reaper_thread,
        120,
        "deferred_reaper",
    );
    task::scheduler::spawn(task::cpu_monitor::start, 10, "cpu_monitor");
    task::scheduler::spawn(drivers::audio::mixer::worker, 105, "audio_mix");
    task::scheduler::spawn(drivers::usb::poll_thread, 50, "usb_poll");
    task::scheduler::spawn(drivers::usb::input_thread, 110, "usb_input");
    task::scheduler::spawn(crate::net::worker::run, 110, "net_receive");
    for _ in 0..2 {
        task::scheduler::spawn(crate::sync::finish::worker, 100, "finish");
    }
    // The installer runs from its disc.
    if !crate::boot::SETUP_MODE.load(Ordering::Relaxed) {
        task::scheduler::spawn(drivers::storage::optical::worker, 50, "optical");
    }
    if drivers::storage::sdhci::present() {
        task::scheduler::spawn(drivers::storage::sdhci::worker, 50, "sdhci_hotplug");
    }
    if drivers::rts522a::native::enabled() {
        task::scheduler::spawn(drivers::rts522a::native::worker, 50, "rts522a_hotplug");
    }
    if drivers::storage::ahci::hotplug::enabled() {
        task::scheduler::spawn(drivers::storage::ahci::hotplug::worker, 50, "ahci_hotplug");
    }
    #[cfg(feature = "smbus-touchpad")]
    if drivers::input::smbus_pad::started() {
        task::scheduler::spawn(drivers::input::smbus_pad::worker, 50, "smbus_touchpad");
    }
    let skip_pad = crate::boot::NO_I2C_PAD.load(Ordering::Relaxed);
    if skip_pad {
        serial_println!("[BOOT] I2C touchpad skipped");
    }
    if !skip_pad && (cfg!(feature = "acpi-pad-guest-test") || drivers::input::i2c_hid::has_controller()) {
        task::scheduler::spawn(drivers::input::i2c_hid::worker, 50, "i2c_hid");
    } else if crate::arch::x86::pad_aml::has_usb4()
        || crate::arch::x86::acpi_pm::has_power_methods()
        || crate::arch::x86::acpi_pm::events::wanted()
        || drivers::network::iwl_wifi::needs_board()
        || (!crate::boot::NO_PS2.load(Ordering::Relaxed)
            && crate::arch::x86::acpi_pm::get_fadt().and_then(|f| f.i8042_present) == Some(false))
    {
        task::scheduler::spawn(crate::arch::x86::pad_aml::firmware_worker, 50, "acpi_aml");
    }
    // It holds the write gate of a disk while it waits for the drive. Below
    // the applications, a busy CPU would keep it from releasing the gate.
    task::scheduler::spawn(
        crate::fs::vfs::writeback_daemon,
        task::abi::NORMAL_USER_PRIORITY,
        "fs_writeback",
    );
    task::scheduler::spawn(crate::syscall::windows::hives::thread, task::abi::NORMAL_USER_PRIORITY, "wxe_registry");
    // Opt-in (boot param `schedstress`): concurrent SMP scheduler stress test,
    // the safety net for the Phase 4b run-queue lock split. Prints
    // SCHEDSTRESS: PASS/FAIL to serial. Never runs by default.
    if SCHED_STRESS.load(Ordering::Relaxed) {
        task::scheduler::spawn(task::stress_test::smp_stress_master, 40, "schedstress");
    }

    crate::drivers::rsod::stage(&"Starting user space");
    drivers::boot_console::stop_spinner();
    task::thread::scatter_numbers();

    if nogui {
        crate::fs::vfs::windows_shared::not_planned();
        start_textmode_console(true);
    } else {
        start_graphical_userspace(framebuffer.width, framebuffer.height);
    }

    crate::drivers::rsod::finish_boot();
    drivers::module::host::ready();
    task::scheduler::run();
}

fn log_display_routes(boot_info: &BootInfo) {
    // GPU initialization can replace the firmware framebuffer. Its live
    // ownership no longer identifies the original GOP PCI function.
    let owner = boot_info.gop_owner();
    let pci = drivers::pci::devices();
    let hosts = pci.iter()
        .filter(|d| (d.class_code, d.subclass, d.prog_if) == (12, 3, 0x40))
        .count();
    serial_println!("[USB4] PCI host interfaces: {}, native connection manager inactive", hosts);
    for d in pci.iter().filter(|d| d.class_code == 3) {
        serial_println!(
            "[DP] graphics {:02x}:{:02x}.{} {:04x}:{:04x} GOP owner={}",
            d.bus, d.device, d.function, d.vendor_id, d.device_id,
            owner == Some((d.bus, d.device, d.function))
        );
    }
}

fn log_gpu_driver() {
    if let Some(name) = drivers::gpu::with_gpu(|gpu| {
        let mut name = String::new();
        name.push_str(gpu.name());
        name
    }) {
        serial_println!("[OK] GPU driver: {}", name);
    }
}

fn apply_requested_resolution() {
    if let Some((width, height)) = drivers::gpu::preferred_resolution() {
        if let Some(Some((new_w, new_h, pitch, addr))) =
            drivers::gpu::with_gpu(|gpu| gpu.set_mode(width, height, 32))
        {
            update_display_geometry(new_w, new_h, pitch, addr);
            serial_println!("[OK] Applied boot resolution: {}x{}", new_w, new_h);
        }
    }
}

fn auto_apply_native_resolution() {
    drivers::monitor::detect_and_register();

    let auto_native_resolution = false;
    if !auto_native_resolution {
        crate::serial_verbose_println!(
            "  GPU: automatic native monitor resolution switch disabled"
        );
        return;
    }

    let is_3d = drivers::gpu::with_gpu(|gpu| gpu.has_3d()).unwrap_or(false);
    if is_3d || drivers::gpu::preferred_resolution().is_some() {
        return;
    }

    let mut target = None;
    if let Some(monitor) = drivers::monitor::get_monitor(0) {
        let width = monitor.edid.preferred_width;
        let height = monitor.edid.preferred_height;
        if width >= 1024 && height >= 768 {
            target = Some((width, height));
        }
    }

    if target.is_none() {
        if let Some((width, height, true)) =
            drivers::gpu::with_gpu(|gpu| gpu.display_info(0)).flatten()
        {
            if width >= 1024 && height >= 768 {
                target = Some((width, height));
            }
        }
    }

    let Some((target_w, target_h)) = target else {
        return;
    };
    let Some((active_w, active_h, _, _)) = drivers::gpu::with_gpu(|gpu| gpu.get_mode()) else {
        return;
    };
    if (active_w, active_h) == (target_w, target_h) {
        return;
    }

    if let Some(Some((new_w, new_h, pitch, addr))) =
        drivers::gpu::with_gpu(|gpu| gpu.set_mode(target_w, target_h, 32))
    {
        serial_println!(
            "[OK] Applied native monitor resolution: {}x{}",
            new_w,
            new_h
        );
        update_display_geometry(new_w, new_h, pitch, addr);
    }
}

fn update_display_geometry(width: u32, height: u32, pitch: u32, addr: u32) {
    let kernel_addr =
        drivers::gpu::with_gpu(|gpu| gpu.framebuffer_kernel_addr()).unwrap_or(addr as u64);
    // CRITICAL: the boot-time framebuffer map only covers pitch*height of the
    // INITIAL UEFI GOP resolution. A set_mode to a taller native mode leaves
    // the new lower rows UNMAPPED — drawing them (boot console/splash, then the
    // compositor) hit unmapped pages: garbage pixels in the bottom of the
    // screen, then a fatal kernel #PF. Extend the FB map to the new geometry
    // BEFORE anyone draws to it (framebuffer::update fires the boot-console
    // redraw hook). Runs in kernel-CR3 boot context, so mutating the lower-half
    // FB identity map is correct.
    let fb_size = (pitch as u64).saturating_mul(height as u64);
    if !crate::memory::virtual_mem::map_framebuffer_region(kernel_addr, fb_size) {
        serial_println!(
            "WARN: framebuffer remap to {}x{} (pitch={}) failed — drawing may fault",
            width,
            height,
            pitch
        );
    }
    drivers::framebuffer::update(kernel_addr, pitch, width, height, 32);
    drivers::gpu::update_cursor_bounds(width, height);
    drivers::input::vmmouse::update_screen_size(width, height);
    drivers::vmmdev::set_screen_size(width as u16, height as u16);
}

fn start_textmode_console(spawn_core_services: bool) {
    if spawn_core_services {
        spawn_amid();
        spawn_confd();
    }
    drivers::textcon::init();

    if let Some((width, height, _, _)) = drivers::gpu::with_gpu(|gpu| gpu.get_mode()) {
        drivers::gpu::with_gpu(|gpu| {
            gpu.transfer_rect(0, 0, width, height);
            gpu.flush_display(0, 0, width, height);
        });
    }

    serial_println!("[OK] NOGUI mode: skipping compositor/init");
    match task::loader::load_and_run("/System/bin/textmode_console", "textmode_console") {
        Ok(tid) => serial_println!("[OK] textmode_console spawned (TID={})", tid),
        // The small system that tests a driver consists of the kernel only.
        Err(_) if drivers::module::live::enabled() => serial_println!("Driver test system is ready"),
        Err(err) => panic!("Cannot start the text console: {}", err),
    }
}

fn start_graphical_userspace(fallback_width: u32, fallback_height: u32) {
    let (display_width, display_height) = drivers::gpu::with_gpu(|gpu| {
        let (width, height, _, _) = gpu.get_mode();
        (width, height)
    })
    .unwrap_or((fallback_width, fallback_height));

    if drivers::gpu::with_gpu(|gpu| gpu.has_hw_cursor()).unwrap_or(false) {
        GPU_HW_CURSOR.store(true, Ordering::Relaxed);
        drivers::gpu::enable_splash_cursor(display_width, display_height);
    }

    let amid_ok = spawn_amid();
    let confd_ok = spawn_confd();
    if !amid_ok || !confd_ok {
        serial_println!(
            "  WARN: Graphical boot aborted: amid_ok={}, confd_ok={}. Falling back to text mode.",
            amid_ok,
            confd_ok
        );
        start_textmode_console(false);
        return;
    }
    flush_gpu_before_compositor();

    let setup_mode = SETUP_MODE.load(Ordering::Relaxed);
    spawn_compositor(setup_mode);

    if setup_mode {
        serial_println!("[SETUP] Setup mode - compositor will launch installer");
    } else {
        serial_println!("[OK] Init will be started by compositor after wallpaper");
    }

    serial_println!("Userspace started, entering scheduler...");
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

fn flush_gpu_before_compositor() {
    if let Some((width, height, _, _)) = drivers::gpu::with_gpu(|gpu| gpu.get_mode()) {
        drivers::gpu::with_gpu(|gpu| {
            gpu.transfer_rect(0, 0, width, height);
            gpu.flush_display(0, 0, width, height);
        });
        serial_println!("[OK] Pre-compositor GPU flush ({}x{})", width, height);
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
        Ok(tid) if setup_mode => {
            serial_println!("[OK] Compositor spawned in setup mode (TID={})", tid)
        }
        Ok(tid) => serial_println!("[OK] Userspace compositor spawned (TID={})", tid),
        Err(err) => panic!("Cannot start the compositor: {}", err),
    }
}
