//! Early x86_64 boot parsing and boot-parameter handling.

use crate::boot::{set_boot_mode, NOGUI, SETUP_MODE};
use crate::boot_info::{self, BootInfo};
use crate::serial_println;
use core::sync::atomic::Ordering;

pub(super) fn early_output() {
    let version = option_env!("ANYOS_VERSION").unwrap_or("dev");
    serial_println!("");
    serial_println!("  .anyOS Kernel (x86_64) v{}", version);
    if let Some(switches) = option_env!("ANYOS_TEST_SWITCHES") {
        serial_println!("  {}", switches);
    }
}

pub(super) fn read_boot_info(boot_info_addr: u64) -> &'static BootInfo {
    let boot_info = unsafe { &*(boot_info_addr as *const BootInfo) };
    let magic = unsafe { core::ptr::addr_of!((*boot_info).magic).read_unaligned() };
    if magic != boot_info::BOOT_INFO_MAGIC {
        serial_println!("WARNING: BootInfo magic mismatch (got {:#010x})", magic);
    } else {
        serial_println!("BootInfo validated (magic OK)");
    }

    let boot_mode = unsafe { core::ptr::addr_of!((*boot_info).boot_mode).read_unaligned() };
    set_boot_mode(boot_mode);
    serial_println!(
        "Boot mode: {}",
        if boot_mode == 1 { "UEFI" } else { "BIOS" }
    );

    let kernel_phys_start =
        unsafe { core::ptr::addr_of!((*boot_info).kernel_phys_start).read_unaligned() };
    let kernel_phys_end =
        unsafe { core::ptr::addr_of!((*boot_info).kernel_phys_end).read_unaligned() };
    serial_println!(
        "Kernel loaded at {:#010x} - {:#010x}",
        kernel_phys_start,
        kernel_phys_end
    );

    unsafe {
        boot_info::capture_installed_memory(boot_info_addr);
    }
    if let Some(kib) = boot_info::installed_memory_kib() {
        serial_println!("SMBIOS: installed system memory {} KiB", kib);
    }
    parse_boot_params(boot_info);
    use boot_info::pmt;
    if boot_info.validate() && boot_mode == 1
        && matches!(boot_info._padding, pmt::TAG | pmt::WITH_LPSS)
    {
        let ptr = (boot_info_addr as usize + pmt::OFFSET) as *const pmt::Report;
        let report = unsafe { ptr.read_unaligned() };
        if let Some(entries) = report.entries() {
            serial_println!("[PMT] 8086:a77d BDF={:04x} endpoints={}", report.bdf, entries.len());
            for e in entries {
                serial_println!("[PMT] GUID={:08x} cap-rev={} BAR={} bytes={} decoder=unsupported",
                    e.guid, e.revision, e.bar, e.size);
            }
        } else {
            serial_println!("[PMT] 8086:a77d discovery unavailable");
        }
    }
    store_bootloader_edid(boot_info);
    boot_info
}

fn parse_boot_params(boot_info: &BootInfo) {
    let params = unsafe { core::ptr::addr_of!((*boot_info).boot_params).read_unaligned() };
    let len = params.iter().position(|&b| b == 0).unwrap_or(params.len());
    if len == 0 {
        return;
    }

    if let Ok(params_str) = core::str::from_utf8(&params[..len]) {
        serial_println!("Boot params: \"{}\"", params_str);
        for token in params_str.split_ascii_whitespace() {
            match token {
                "verbose" => {
                    crate::drivers::serial::set_verbose(true);
                    serial_println!("Verbose logging enabled via boot params");
                }
                "nopad" => crate::boot::NO_I2C_PAD.store(true, Ordering::Relaxed),
                "lp=0" | "lp=1" => crate::drivers::input::i2c_hid::note_firmware_bar(token == "lp=1"),
                "atkbd" => crate::boot::UEFI_AT_KEYBOARD.store(true, Ordering::Relaxed),
                "probeps2" => crate::boot::PROBE_PS2.store(true, Ordering::Relaxed),
                "nops2" => crate::boot::NO_PS2.store(true, Ordering::Relaxed),
                "gpu=off" | "nomaker" => crate::boot::NO_DISPLAY_DRIVERS.store(true, Ordering::Relaxed),
                "bootlog" => crate::drivers::rsod::enable_boot_log(),
                "nogui" => {
                    NOGUI.store(true, Ordering::Relaxed);
                    serial_println!("No-GUI mode enabled via boot params (textmode_console)");
                }
                "setup" => {
                    SETUP_MODE.store(true, Ordering::Relaxed);
                    serial_println!("Setup mode enabled (ISO installer)");
                }
                "wxe_trace" => {
                    crate::boot::WXE_TRACE.store(true, Ordering::Relaxed);
                    crate::drivers::serial::set_verbose(true);
                }
                "lxe_trace" | "lxetrace" => {
                    crate::syscall::linux::set_trace_enabled(true);
                    serial_println!("LXE syscall trace enabled via boot params");
                }
                "schedstress" => {
                    crate::boot::SCHED_STRESS.store(true, Ordering::Relaxed);
                    serial_println!("Scheduler SMP stress test enabled via boot params");
                }
                _ => parse_resolution_override(token),
            }
        }
    }
}

fn parse_resolution_override(token: &str) {
    let Some(resolution) = token.strip_prefix("res=") else {
        return;
    };
    let Some((width, height)) = resolution.split_once('x') else {
        return;
    };
    if let (Ok(width), Ok(height)) = (width.parse::<u32>(), height.parse::<u32>()) {
        if width >= 640 && height >= 480 {
            crate::drivers::gpu::set_preferred_resolution(width, height);
            serial_println!("Preferred resolution: {}x{}", width, height);
        }
    }
}

fn store_bootloader_edid(boot_info: &BootInfo) {
    let edid_valid = unsafe { core::ptr::addr_of!((*boot_info).edid_valid).read_unaligned() };
    if edid_valid == 1 {
        let edid_data = unsafe { core::ptr::addr_of!((*boot_info).edid_data).read_unaligned() };
        crate::drivers::monitor::store_bootloader_edid(edid_data);
        serial_println!("[OK] Bootloader EDID: 128 bytes from firmware");
    }
}
