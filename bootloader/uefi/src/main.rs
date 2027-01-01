//! anyOS UEFI Bootloader
//!
//! Loads `/System/kernel.bin` from the EFI System Partition, sets up page tables,
//! fills the BootInfo struct (BIOS-compatible with UEFI extensions), and jumps
//! to the kernel entry point.
//!
//! Boot flow:
//!   1. UEFI firmware loads this EFI application from ESP
//!   2. Query/set GOP framebuffer
//!   3. Find data partition, read kernel.bin (fallback: kernel.bak)
//!   4. Copy flat binary to a low physical address compatible with the kernel LMA
//!   5. Convert UEFI memory map -> E820 format
//!   6. Fill BootInfo at 0x9000
//!   7. Build 4-level page tables (identity + higher-half)
//!   8. ExitBootServices, load CR3, jump to kernel

#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../../kernel/src/boot_info/smbios.rs"]
mod smbios;
#[path = "../../../kernel/src/boot_info/pci.rs"]
mod inventory;
#[path = "../../../kernel/src/boot_info/lpss.rs"]
mod lpss;
mod pmt;
#[path = "../../../kernel/src/boot_info/pmt.rs"]
mod pmt_info;
const _: () = assert!(inventory::OFFSET + core::mem::size_of::<inventory::Inventory>() <= smbios::OFFSET);
const _: () = assert!(pmt_info::OFFSET + core::mem::size_of::<pmt_info::Report>() <= smbios::OFFSET);
const _: () = assert!(lpss::OFFSET + core::mem::size_of::<lpss::Snapshot>() <= pmt_info::OFFSET);
mod pci;

use core::{arch::asm, fmt::Write, time::Duration};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use uefi::boot::{self, AllocateType, MemoryType};
use uefi::mem::memory_map::{MemoryAttribute, MemoryMap};
use uefi::prelude::*;
use uefi::proto::console::gop::{GraphicsOutput, ModeInfo, PixelFormat};
use uefi::proto::console::text::{Key, ScanCode};
use uefi::proto::media::file::{File, FileAttribute, FileInfo, FileMode};
use uefi::proto::loaded_image::LoadedImage;
use uefi::system;

// -- Constants (must match kernel expectations) --------------------------------

/// Preferred physical address where the kernel flat binary is loaded.
const KERNEL_LOAD_ADDR: u64 = 0x0010_0000;

/// Link-time physical base used by kernel/link.ld.
const KERNEL_LINK_PHYS_BASE: u64 = 0x0010_0000;

/// Physical address for the BootInfo struct.
const BOOT_INFO_ADDR: u64 = 0x9000;

/// Physical address for the E820 memory map entries.
///
/// Keep this away from page-table pages (0x3000..0xAFFF), the trampoline
/// (0x8000), and BootInfo (0x9000). The first 2 MiB are reserved by the kernel
/// physical allocator, so this remains stable after handoff.
const MEMORY_MAP_ADDR: u64 = 0x1_0000;

/// Maximum number of E820 entries we can store (fits in 0x1000..0x9000 = 32 KiB).
const MAX_E820_ENTRIES: usize = 1024;

/// BootInfo magic value ("ANYO").
const BOOT_INFO_MAGIC: u32 = 0x414E594F;

/// Page table physical addresses (same as BIOS protected_mode.asm).
const PML4_ADDR: u64 = 0x4000;
const PDPT_LOW_ADDR: u64 = 0x5000;
const PD_LOW_ADDR: u64 = 0x6000;
const PDPT_HIGH_ADDR: u64 = 0x7000;
const PD_FB_ADDR: u64 = 0x3000;
const PD_HIGH_ADDR: u64 = 0xA000;

/// Address for the trampoline code (between page tables and BootInfo).
const TRAMPOLINE_ADDR: u64 = 0x8000;

/// Page table entry flags.
const PT_PRESENT: u64 = 0x01;
const PT_RW: u64 = 0x02;
const PT_PS: u64 = 0x80; // 2 MiB page
const PT_BASE_FLAGS: u64 = PT_PRESENT | PT_RW;
const PT_PAGE_FLAGS: u64 = PT_PRESENT | PT_RW | PT_PS;

/// Amount of low physical memory identity-mapped for early execution.
const LOW_IDENTITY_MAP_SIZE: u64 = 128 * 1024 * 1024;

/// Size of the kernel higher-half physical window.
const KERNEL_HIGH_MAP_SIZE: u64 = 128 * 1024 * 1024;

/// Small enough to show progress
const READ_SIZE: usize = 256 * 1024;
/// In a row without any progress
const READ_ATTEMPTS: u64 = 12;

/// Candidate load addresses. They are all congruent to 1 MiB modulo 2 MiB so
/// the higher-half 2 MiB page mapping can preserve the kernel's 1 MiB LMA.
const KERNEL_LOAD_CANDIDATES: [u64; 4] = [KERNEL_LOAD_ADDR, 0x0110_0000, 0x0210_0000, 0x0410_0000];

mod language;
mod mode;
mod screen;

/// Splash timeout before booting the default entry.
const BOOT_TIMEOUT_SECONDS: u64 = 5;

/// Longer on installer media, where there is something to read and choose
const MEDIA_TIMEOUT_SECONDS: u64 = 10;

/// Kernel file paths (looked up on all volumes — ESP and data partition).
const KERNEL_PATH: &str = "\\System\\kernel.bin";
const KERNEL_FALLBACK: &str = "\\System\\kernel.bak";

/// Maximum kernel size: keep this comfortably above release kernels with
/// embedded assets and debug metadata stripped by mkimage's ELF-to-flat pass.
const MAX_KERNEL_SIZE: usize = 64 * 1024 * 1024;

/// Serial port for debug output.
const COM1: u16 = 0x3F8;

// -- E820 entry (matches kernel/src/boot_info.rs) -----------------------------

#[repr(C, packed)]
#[derive(Copy, Clone)]
struct E820Entry {
    base_addr: u64,
    length: u64,
    entry_type: u32,
    acpi_extended: u32,
}

const E820_USABLE: u32 = 1;
const E820_RESERVED: u32 = 2;
const E820_ACPI_RECLAIMABLE: u32 = 3;
const E820_ACPI_NVS: u32 = 4;

// -- BootInfo (matches kernel/src/boot_info.rs) -------------------------------

#[repr(C, packed)]
struct BootInfo {
    magic: u32,
    memory_map_addr: u32,
    memory_map_count: u32,
    framebuffer_addr: u32,
    framebuffer_pitch: u32,
    framebuffer_width: u32,
    framebuffer_height: u32,
    framebuffer_bpp: u8,
    boot_drive: u8,
    boot_mode: u8,
    _padding: u8,
    kernel_phys_start: u32,
    kernel_phys_end: u32,
    rsdp_addr: u32,
    boot_params: [u8; 64],
    edid_data: [u8; 128],
    edid_valid: u8,
    gop_pci: [u8; 3],
    framebuffer_addr64: u64,
    installed_memory_kib: u64,
}

const _: () = assert!(core::mem::offset_of!(BootInfo, installed_memory_kib) == 248);
const _: () = assert!(core::mem::size_of::<BootInfo>() == inventory::OFFSET);

struct KernelImage {
    phys_start: u64,
    size: usize,
}

use mode::FramebufferFormat;
type Framebuffer = (u64, u32, u32, u32, u8, FramebufferFormat);

struct BootEntry {
    title: &'static str,
    params: &'static [u8],
}

const BOOT_ENTRIES: [BootEntry; 22] = [
    BootEntry {
        title: "anyOS",
        params: b"",
    },
    BootEntry {
        title: "anyOS (Verbose)",
        params: b"verbose",
    },
    BootEntry {
        title: "anyOS (Textmode)",
        params: b"nogui",
    },
    BootEntry {
        title: "anyOS (Verbose + 1920x1080)",
        params: b"verbose res=1920x1080",
    },
    BootEntry {
        // Phase 4b safety net: runs the concurrent SMP scheduler stress test
        // after userspace init. Watch the serial log for "SCHEDSTRESS: PASS".
        title: "anyOS (Scheduler stress test)",
        params: b"schedstress",
    },
    BootEntry {
        title: "anyOS (Intel VT-d for E1000)",
        params: b"verbose vtd=e1000",
    },
    BootEntry {
        title: "anyOS (Check GPU firmware in RAM)",
        params: b"verbose gpu=stage",
    },
    BootEntry {
        title: "anyOS (AMD GPU initialization test)",
        params: b"verbose gpu=amd",
    },
    BootEntry {
        title: "anyOS (NVIDIA GPU initialization test)",
        params: b"verbose gpu=nvidia",
    },
    BootEntry {
        title: "anyOS (Verbose, skip PS/2)",
        params: b"bootlog nops2",
    },
    BootEntry {
        title: "anyOS (Verbose, skip I2C touchpad)",
        params: b"bootlog nopad",
    },
    BootEntry {
        title: "anyOS (Intel Wi-Fi passive scan test)",
        params: b"bootlog ax201=scan",
    },
    BootEntry {
        title: "anyOS (Intel Wi-Fi client test)",
        params: b"bootlog ax201=client",
    },
    BootEntry {
        title: "anyOS (Verbose, PS/2 notebook keyboard)",
        params: b"bootlog probeps2",
    },
    BootEntry {
        title: "anyOS (Second graphics chip asleep)",
        params: b"bootlog gpu=rest",
    },
    BootEntry {
        title: "anyOS (Intel 2D acceleration test)",
        params: b"bootlog gpu=intel2d",
    },
    BootEntry {
        title: "anyOS (Intel 3D driver test)",
        params: b"bootlog gpu=i915",
    },
    BootEntry {
        title: "anyOS (Intel hardware pointer test)",
        params: b"bootlog gpu=pointer",
    },
    BootEntry {
        title: "anyOS (AMD 3D driver test)",
        params: b"bootlog gpu=amdgpu",
    },
    BootEntry {
        title: "anyOS (No graphics acceleration)",
        params: b"bootlog gpu=off",
    },
    BootEntry {
        title: "anyOS (Without the manufacturer's graphics driver)",
        params: b"bootlog nomaker",
    },
    BootEntry {
        // Those of a visit and those installed for development.
        title: "anyOS (Without added drivers)",
        params: b"bootlog nodrivers",
    },
];

/// Driver modules of this image, from CMake: "i915.mod;amdgpu.mod"
const DRIVER_MODULES: &str = match option_env!("ANYOS_DRIVER_MODULES") {
    Some(names) => names,
    None => "",
};

/// Tests of a driver that is not in the image would test nothing.
fn offered(entry: &BootEntry) -> bool {
    let module = match entry.params {
        b"bootlog gpu=i915" => "i915.mod",
        b"bootlog gpu=amdgpu" => "amdgpu.mod",
        _ => return true,
    };
    DRIVER_MODULES.split(';').any(|name| name == module)
}

/// What starts by itself: the first entry. For a test computer without a
/// keyboard, tests/lab/direct.py names another one by its parameters.
fn usual_entry() -> usize {
    let wanted = option_env!("ANYOS_START_ENTRY").unwrap_or("");
    BOOT_ENTRIES
        .iter()
        .position(|entry| !wanted.is_empty() && entry.params == wanted.as_bytes() && offered(entry))
        .unwrap_or(0)
}

/// What installer media with a live system offer. The first one starts by
/// itself: a computer that boots such a medium by accident only shows the
/// installer, which asks before it changes anything.
const MEDIA_ENTRIES: [(&str, &str); 3] = [
    ("Install anyOS", "setup verbose"),
    ("Try anyOS without installing", "live"),
    ("anyOS with saved data", "live=save"),
];

/// What the user wants to start
struct Choice {
    entry: usize,
    /// For installer media, without the kind of the medium
    media: &'static str,
    /// Also show the messages of the kernel and the programs on the serial port
    log: bool,
}

enum BootDecision {
    Default,
    Menu,
    Entry(usize),
    /// This entry of MEDIA_ENTRIES, with all messages on the serial port
    Logged(usize),
    /// The installer with the parameters of this entry of BOOT_ENTRIES
    Installer(usize),
}

// -- Serial debug output ------------------------------------------------------

fn serial_init() {
    unsafe {
        outb(COM1 + 1, 0x00);
        outb(COM1 + 3, 0x80);
        outb(COM1 + 0, 0x01);
        outb(COM1 + 1, 0x00);
        outb(COM1 + 3, 0x03);
        outb(COM1 + 2, 0xC7);
        outb(COM1 + 4, 0x0B);
    }
}

fn serial_write_byte(b: u8) {
    unsafe {
        loop {
            if (inb(COM1 + 5) & 0x20) != 0 {
                break;
            }
        }
        outb(COM1, b);
    }
}

fn serial_print(s: &str) {
    for b in s.bytes() {
        if b == b'\n' {
            serial_write_byte(b'\r');
        }
        serial_write_byte(b);
    }
}

fn serial_print_hex(val: u64) {
    serial_print("0x");
    let mut started = false;
    for i in (0..16).rev() {
        let nibble = ((val >> (i * 4)) & 0xF) as u8;
        if nibble != 0 || started || i == 0 {
            started = true;
            let c = if nibble < 10 {
                b'0' + nibble
            } else {
                b'A' + nibble - 10
            };
            serial_write_byte(c);
        }
    }
}

unsafe fn outb(port: u16, val: u8) {
    asm!("out dx, al", in("dx") port, in("al") val, options(nomem, nostack));
}

unsafe fn inb(port: u16) -> u8 {
    let val: u8;
    asm!("in al, dx", out("al") val, in("dx") port, options(nomem, nostack));
    val
}

// -- Panic handler (serial output, works after ExitBootServices) --------------

/// Set as soon as there is a picture
static mut SCREEN: Option<screen::Screen> = None;

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    serial_print("\n[UEFI] PANIC: ");
    if let Some(loc) = info.location() {
        serial_print(loc.file());
        serial_print(":");
        serial_print_hex(loc.line() as u64);
    }
    serial_print("\n");
    if let Some(screen) = unsafe { SCREEN } {
        screen.failure("anyOS could not start", "Turn the computer off and on again");
    }
    loop {
        unsafe {
            asm!("cli; hlt");
        }
    }
}

// -- UEFI Entry Point ---------------------------------------------------------

#[entry]
fn main() -> Status {
    uefi::helpers::init().unwrap();

    serial_init();
    serial_print("\n[UEFI] anyOS UEFI Bootloader starting...\n");

    // -- Step 1: Set up GOP framebuffer ---------------------------------------
    serial_print("[UEFI] Querying GOP...\n");
    let picture = |handle| {
        let (handle, pci, real) = display_owner(handle);
        setup_gop(handle, real).map(|picture| (picture, pci, Some(handle)))
    };
    let first = boot::get_handle_for_protocol::<GraphicsOutput>().ok();
    // With two cards the first one may have no memory that can be drawn into.
    let found = first.and_then(picture).or_else(|| {
        let others = boot::find_handles::<GraphicsOutput>().unwrap_or_default();
        others.into_iter().filter(|handle| Some(*handle) != first).find_map(picture)
    });
    // Without a monitor some firmware has no picture at all. Only an entry
    // whose driver makes its own can go on then, see usual_entry.
    let own_picture = BOOT_ENTRIES[usual_entry()].params.windows(4).any(|part| part == b"gpu=");
    let ((fb_addr, fb_width, fb_height, fb_pitch, fb_bpp, fb_format), gop_pci, gop_handle) = match found {
        Some(found) => found,
        None if own_picture => ((0, 0, 0, 0, 32, FramebufferFormat::Bgr), [0; 3], None),
        None => return display_error(),
    };
    serial_print("[UEFI] Framebuffer: ");
    serial_print_hex(fb_addr);
    serial_print(" ");
    serial_print_hex(fb_width as u64);
    serial_print("x");
    serial_print_hex(fb_height as u64);
    serial_print(" pitch=");
    serial_print_hex(fb_pitch as u64);
    serial_print(" owner=");
    serial_print_hex(u32::from_be_bytes([0, gop_pci[0], gop_pci[1], gop_pci[2]]) as u64);
    serial_print("\n");

    let screen = screen::Screen {
        addr: fb_addr,
        width: fb_width,
        height: fb_height,
        pitch: fb_pitch,
        format: fb_format,
    };
    unsafe { SCREEN = Some(screen) };
    language::init();
    let boot_media = detect_media();
    let on_media = matches!(boot_media, BootMedia::Optical | BootMedia::InstallerDisk(_));
    let choice = run_boot_menu(screen, on_media && has_live_system());
    let selected_entry = choice.entry;
    if usual_entry() != 0 {
        // scripts/release.sh looks for these words.
        serial_print("[UEFI] This entry starts by itself in a test image\n");
    }
    serial_print("[UEFI] Boot entry: ");
    serial_print(BOOT_ENTRIES[selected_entry].title);
    if !BOOT_ENTRIES[selected_entry].params.is_empty() {
        serial_print(" params=\"");
        if let Ok(params) = core::str::from_utf8(BOOT_ENTRIES[selected_entry].params) {
            serial_print(params);
        }
        serial_print("\"");
    }
    if on_media {
        serial_print(" medium=\"");
        serial_print(choice.media);
        serial_print("\"");
    }
    serial_print("\n");

    // -- Step 2: Load kernel from data partition ------------------------------
    serial_print("[UEFI] Loading kernel...\n");
    let kernel = read_kernel(screen);
    serial_print("[UEFI] Kernel loaded, size=");
    serial_print_hex(kernel.size as u64);
    serial_print(" addr=");
    serial_print_hex(kernel.phys_start);
    serial_print("\n");

    // -- Step 2b: Find ACPI RSDP (must be before ExitBootServices) ------------
    let rsdp_addr = find_rsdp();
    if rsdp_addr != 0 {
        serial_print("[UEFI] RSDP found at ");
        serial_print_hex(rsdp_addr as u64);
        serial_print("\n");
    } else {
        serial_print("[UEFI] RSDP not found\n");
    }

    // -- Step 3: Fill BootInfo (before ExitBootServices) ----------------------
    let (installed_memory_kib, smbios_location) = find_smbios();
    let mut pci_inventory = None;
    if BOOT_ENTRIES[selected_entry].params.split(u8::is_ascii_whitespace)
        .any(|arg| matches!(arg, b"gpu=amd" | b"gpu=nvidia"))
    {
        pci_inventory = pci::capture(gop_pci);
        if pci_inventory.is_none() {
            serial_print("[UEFI] PCI handoff unavailable\n");
        }
    }
    let boot_info = unsafe { &mut *(BOOT_INFO_ADDR as *mut BootInfo) };
    boot_info.magic = BOOT_INFO_MAGIC;
    boot_info.memory_map_addr = MEMORY_MAP_ADDR as u32;
    boot_info.memory_map_count = 0; // filled after ExitBootServices
    boot_info.framebuffer_addr = fb_addr as u32;
    boot_info.framebuffer_pitch = fb_pitch;
    boot_info.framebuffer_width = fb_width;
    boot_info.framebuffer_height = fb_height;
    boot_info.framebuffer_bpp = fb_bpp;
    boot_info.boot_drive = 0;
    boot_info.boot_mode = 1; // UEFI
    boot_info._padding = smbios::MEMORY_TAG;
    boot_info.installed_memory_kib = installed_memory_kib.unwrap_or(0);
    boot_info.kernel_phys_start = kernel.phys_start as u32;
    boot_info.kernel_phys_end = kernel.phys_start as u32 + kernel.size as u32;
    boot_info.rsdp_addr = rsdp_addr;
    boot_info.boot_params = [0u8; 64];
    copy_boot_params(
        &mut boot_info.boot_params,
        BOOT_ENTRIES[selected_entry].params,
    );
    // Installer media owns setup and the transport. Keep user diagnostics
    // separate from the default serial logging and installed-only lab modes.
    let diagnostic = match BOOT_ENTRIES[selected_entry].params {
        b"bootlog ax201=scan" => " bootlog ax201=scan",
        b"bootlog ax201=client" => " bootlog ax201=client",
        b"bootlog nopad" => " bootlog nopad",
        b"bootlog probeps2" => " bootlog probeps2",
        b"bootlog nops2" => " bootlog nops2",
        b"nogui" => " nogui bootlog",
        b"verbose" | b"verbose res=1920x1080" => " bootlog",
        _ => "",
    };
    let log = if choice.log && !choice.media.contains("verbose") { " verbose" } else { "" };
    match boot_media {
        BootMedia::Optical => {
            serial_print("[UEFI] Installation disc selected\n");
            copy_boot_params(
                &mut boot_info.boot_params,
                alloc::format!("{}{log} iso_cd{diagnostic}", choice.media).as_bytes(),
            );
        }
        BootMedia::InstallerDisk(start) => {
            serial_print("[UEFI] Installation disk selected\n");
            copy_boot_params(
                &mut boot_info.boot_params,
                alloc::format!("{}{log} iso_disk esp={start}{diagnostic}", choice.media).as_bytes(),
            );
        }
        BootMedia::PrivateEsp(id) => {
            // Different disks can have an ESP at the exact same offset.
            let params = core::str::from_utf8(BOOT_ENTRIES[selected_entry].params).unwrap_or("");
            let guid = u128::from_le_bytes(id);
            copy_boot_params(
                &mut boot_info.boot_params,
                alloc::format!("espid={guid:032x} {params}").as_bytes(),
            );
        }
        BootMedia::Installed(Some(start)) => {
            let params = core::str::from_utf8(BOOT_ENTRIES[selected_entry].params).unwrap_or("");
            copy_boot_params(
                &mut boot_info.boot_params,
                alloc::format!("{params} esp={start}").as_bytes(),
            );
        }
        BootMedia::Installed(None) => {}
    }
    // Keep an affirmative firmware keyboard path across ExitBootServices.
    // Never infer an i8042 from the aggregate console or a USB keyboard.
    if has_at_keyboard() {
        let buf = &mut boot_info.boot_params;
        let n = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        let hint = b" atkbd";
        if n + hint.len() < buf.len() {
            buf[n..n + hint.len()].copy_from_slice(hint);
        }
    }
    let active = gop_handle.and_then(active_edid);
    boot_info.edid_valid = u8::from(active.is_some());
    boot_info.edid_data = active.unwrap_or([0; 128]);
    boot_info.gop_pci = gop_pci;
    boot_info.framebuffer_addr64 = fb_addr;

    let diagnostic = BOOT_ENTRIES[selected_entry].params == b"bootlog probeps2";
    let pmt = diagnostic.then(pci::pmt_snapshot).flatten();
    let (lpss_snapshot, lpss_hint) = if diagnostic {
        pci::lpss_snapshot().unwrap_or((None, None))
    } else {
        (None, None)
    };
    // The diagnostic hint remains independent of resource admission.
    if let Some(hint) = lpss_hint {
        let buf = &mut boot_info.boot_params;
        let n = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        if n + hint.len() < buf.len() {
            buf[n..n + hint.len()].copy_from_slice(hint);
        }
    }
    // -- Step 4: ExitBootServices ---------------------------------------------
    serial_print("[UEFI] Calling ExitBootServices...\n");
    let memory_map = unsafe { boot::exit_boot_services(Some(MemoryType::LOADER_DATA)) };

    // Now we have no more UEFI boot services. Only serial port for debug.

    // -- Step 5: Convert memory map to E820 -----------------------------------
    let e820_entries = unsafe {
        core::slice::from_raw_parts_mut(MEMORY_MAP_ADDR as *mut E820Entry, MAX_E820_ENTRIES)
    };

    let mut e820_count: u32 = 0;
    for desc in memory_map.entries() {
        if e820_count as usize >= MAX_E820_ENTRIES {
            break;
        }

        let e820_type = if desc.ty == MemoryType::CONVENTIONAL
            || desc.ty == MemoryType::BOOT_SERVICES_CODE
            || desc.ty == MemoryType::BOOT_SERVICES_DATA
        {
            E820_USABLE
        } else if desc.ty == MemoryType::ACPI_RECLAIM {
            E820_ACPI_RECLAIMABLE
        } else if desc.ty == MemoryType::ACPI_NON_VOLATILE {
            E820_ACPI_NVS
        } else {
            E820_RESERVED
        };

        let base = desc.phys_start;
        let length = desc.page_count * 4096;

        if length == 0 {
            continue;
        }

        e820_entries[e820_count as usize] = E820Entry {
            base_addr: base,
            length,
            entry_type: e820_type,
            // The common E820 reserved type also includes loader data,
            // runtime services and NVS. Preserve the two types the native
            // GPU driver needs without changing the boot info layout.
            acpi_extended: if desc.att.contains(MemoryAttribute::RUNTIME) {
                0
            } else if desc.ty == MemoryType::RESERVED {
                0x5545_0001
            } else if desc.ty == MemoryType::MMIO {
                0x5545_0003
            } else {
                0
            },
        };
        e820_count += 1;
    }

    // Update BootInfo with final memory map count
    unsafe {
        let bi = &mut *(BOOT_INFO_ADDR as *mut BootInfo);
        bi.memory_map_count = e820_count;
        let addr = BOOT_INFO_ADDR as usize + smbios::OFFSET;
        (addr as *mut smbios::Handoff).write(smbios::Handoff::new(smbios_location));
        if let Some(mut list) = pci_inventory {
            list.seal();
            let addr = BOOT_INFO_ADDR as usize + inventory::OFFSET;
            (addr as *mut inventory::Inventory).write(list);
            bi._padding = inventory::TAG;
        } else if let Some(snapshot) = lpss_snapshot {
            let addr = BOOT_INFO_ADDR as usize + lpss::OFFSET;
            (addr as *mut lpss::Snapshot).write(snapshot);
            bi._padding = lpss::TAG;
        }
        if let Some(report) = pmt.filter(|_| bi._padding != inventory::TAG) {
            let addr = BOOT_INFO_ADDR as usize + pmt_info::OFFSET;
            (addr as *mut pmt_info::Report).write(report);
            bi._padding = if lpss_snapshot.is_some() { pmt_info::WITH_LPSS } else { pmt_info::TAG };
        }
    }

    serial_print("[UEFI] E820 entries: ");
    serial_print_hex(e820_count as u64);
    serial_print("\n");

    // -- Step 6: Build page tables --------------------------------------------
    serial_print("[UEFI] Building page tables...\n");
    build_page_tables(fb_addr, fb_pitch, fb_height, kernel.phys_start);

    // -- Step 7: Enable FPU/SSE, load CR3, jump to kernel ---------------------
    serial_print("[UEFI] Jumping to kernel...\n");
    unsafe {
        jump_to_kernel(kernel.phys_start);
    }
}

// -- GOP setup ----------------------------------------------------------------

/// EFI_PCI_IO_PROTOCOL through GetBarAttributes (UEFI 2.10, section 14.4).
/// PollMem/PollIo, three pairs of Read/Write, CopyMem, Map, Unmap,
/// AllocateBuffer, FreeBuffer and Flush precede GetLocation.
#[repr(C)]
#[uefi::proto::unsafe_protocol("4cf5b200-68b8-4ca5-9eec-b23e3f50029a")]
struct PciIo {
    poll: [usize; 2],
    mem_read: unsafe extern "efiapi" fn(*const Self, u32, u8, u64, usize, *mut u32) -> Status,
    mem_write_and_io: [usize; 3],
    read: unsafe extern "efiapi" fn(*const Self, u32, u32, usize, *mut u32) -> Status,
    write_and_mapping: [usize; 6],
    flush: unsafe extern "efiapi" fn(*const Self) -> Status,
    get_location: unsafe extern "efiapi" fn(
        *const Self, *mut usize, *mut usize, *mut usize, *mut usize,
    ) -> Status,
    attributes: usize,
    get_bar_attributes: unsafe extern "efiapi" fn(
        *const Self, u8, *mut u64, *mut *mut u8,
    ) -> Status,
}

#[repr(C)]
#[uefi::proto::unsafe_protocol("bd8c1056-9f36-44ec-92a8-a6337f817986")]
struct EdidActive {
    size: u32,
    data: *const u8,
}

/// Only accept the selected GOP's active output. A global protocol search
/// can return a different GPU or the laptop panel instead of the dock.
fn active_edid(handle: Handle) -> Option<[u8; 128]> {
    let params = boot::OpenProtocolParams {
        handle,
        agent: boot::image_handle(),
        controller: None,
    };
    // Read synchronously before ExitBootServices, without changing GOP ownership.
    let protocol = unsafe {
        boot::open_protocol::<EdidActive>(params, boot::OpenProtocolAttributes::GetProtocol).ok()?
    };
    let active = protocol.get()?;
    if active.size < 128 || active.data.is_null() {
        return None;
    }
    // The protocol guarantees SizeOfEdid readable bytes while open.
    let base = unsafe { active.data.cast::<[u8; 128]>().read_unaligned() };
    (base[..8] == [0, 255, 255, 255, 255, 255, 255, 0]
        && base.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)) == 0).then_some(base)
}

// A virtual console GOP may lack a PCI device path. Only follow it to a
// unique real card if both already display the very same linear buffer.
fn display_owner(console: Handle) -> (Handle, [u8; 3], bool) {
    if let Some((owner, real)) = gop_location(console) {
        return (console, owner, real);
    }
    let unknown = (console, [0; 3], false);
    let Some(base) = current_buffer(console) else { return unknown };
    let mut matched = None;
    for handle in boot::find_handles::<GraphicsOutput>().unwrap_or_default() {
        if handle == console || current_buffer(handle) != Some(base) {
            continue;
        }
        let Some((owner, true)) = gop_location(handle) else { return unknown };
        if matched.is_some() {
            return unknown;
        }
        matched = Some((handle, owner, true));
    }
    matched.unwrap_or(unknown)
}

fn current_buffer(handle: Handle) -> Option<(u64, usize, (usize, usize), PixelFormat)> {
    let params = boot::OpenProtocolParams {
        handle,
        agent: boot::image_handle(),
        controller: None,
    };
    // No intervening firmware calls while borrowing the protocol. Only
    // inspect mode metadata, never read or write the framebuffer here.
    let mut protocol = unsafe {
        boot::open_protocol::<GraphicsOutput>(params, boot::OpenProtocolAttributes::GetProtocol).ok()?
    };
    let gop = protocol.get_mut()?;
    let info = gop.current_mode_info();
    if !matches!(info.pixel_format(), PixelFormat::Bgr | PixelFormat::Rgb) {
        return None;
    }
    let base = gop.frame_buffer().as_mut_ptr() as u64;
    (base != 0).then_some((base, info.stride(), info.resolution(), info.pixel_format()))
}

fn gop_location(gop: Handle) -> Option<([u8; 3], bool)> {
    use uefi::proto::device_path::DevicePath;
    let params = |handle| boot::OpenProtocolParams {
        handle,
        agent: boot::image_handle(),
        controller: None,
    };
    // GET_PROTOCOL leaves the firmware display driver attached. Restrict
    // both borrows to this synchronous lookup, before any GOP mode switch.
    let get = boot::OpenProtocolAttributes::GetProtocol;
    let path = unsafe { boot::open_protocol::<DevicePath>(params(gop), get).ok()? };
    let mut remaining = path.get()?;
    let handle = boot::locate_device_path::<PciIo>(&mut remaining).ok()?;
    let pci = unsafe {
        boot::open_protocol::<PciIo>(params(handle), boot::OpenProtocolAttributes::GetProtocol).ok()?
    };
    let io = pci.get()?;
    let owner = pci_location(io)?;
    let mut id = 0;
    let real = unsafe { (io.read)(io, 2, 0, 1, &mut id) } == Status::SUCCESS && mode::real_card(id as u16);
    if real {
        serial_print("[UEFI] GOP PCI ID=");
        serial_print_hex(id as u64);
        for (reg, label) in [(4, " command="), (0x18, " BAR2="), (0x1c, " BAR3=")] {
            let mut value = 0;
            if unsafe { (io.read)(io, 2, reg, 1, &mut value) } == Status::SUCCESS {
                serial_print(label);
                serial_print_hex(if reg == 4 { value as u16 as u64 } else { value as u64 });
            }
        }
        serial_print("\n");
    }
    Some((owner, real))
}

fn pci_location(io: &PciIo) -> Option<[u8; 3]> {
    let (mut segment, mut bus, mut slot, mut function) = (usize::MAX, usize::MAX, usize::MAX, usize::MAX);
    let status = unsafe { (io.get_location)(io, &mut segment, &mut bus, &mut slot, &mut function) };
    if status != Status::SUCCESS || segment != 0 || bus > 255 || slot > 31 || function > 7 {
        return None;
    }
    Some([0xb7, bus as u8, (slot << 3 | function) as u8])
}

fn display_error() -> Status {
    let message = "anyOS requires a usable 32-bit UEFI framebuffer. Check firmware display settings.\r\n";
    serial_print(message);
    // with_stdout asserts on headless systems. Boot services and the
    // firmware system table are still live here.
    if uefi::table::system_table_raw().is_some_and(|st| unsafe { !st.as_ref().stdout.is_null() }) {
        system::with_stdout(|out| {
            let _ = out.write_str(message);
        });
    }
    Status::UNSUPPORTED
}

fn pixel_layout(info: &ModeInfo) -> Option<FramebufferFormat> {
    match info.pixel_format() {
        PixelFormat::Rgb => Some(FramebufferFormat::Rgb),
        PixelFormat::Bgr => Some(FramebufferFormat::Bgr),
        PixelFormat::Bitmask => {
            let m = info.pixel_bitmask()?;
            mode::masked_format([m.red, m.green, m.blue, m.reserved])
        }
        PixelFormat::BltOnly => None,
    }
}

fn active_framebuffer(gop: &mut GraphicsOutput) -> Option<Framebuffer> {
    let info = gop.current_mode_info();
    // The UEFI wrapper panics on frame_buffer() in a BltOnly mode.
    let format = pixel_layout(&info)?;
    let mut fb = gop.frame_buffer();
    let base = fb.as_mut_ptr() as u64;
    let (w, h) = info.resolution();
    let pitch = mode::active_pitch((w, h), info.stride(), base, fb.size())?;
    Some((base, w as u32, h as u32, pitch, 32, format))
}

fn setup_gop(gop_handle: Handle, real: bool) -> Option<Framebuffer> {
    let edid = active_edid(gop_handle);
    let mut gop = boot::open_protocol_exclusive::<GraphicsOutput>(gop_handle).ok()?;
    let native = if real { mode::native(edid.as_ref(), gop.current_mode_info().resolution()) } else { None };
    let modes = gop.modes().filter_map(|m| {
        let info = m.info();
        pixel_layout(info)?;
        Some((info.resolution(), info.stride(), m))
    });
    for candidate in mode::candidates(real, native, modes).into_iter().flatten() {
        let current = gop.current_mode_info();
        let requested = candidate.info();
        if current.resolution() == requested.resolution()
            && current.stride() == requested.stride()
            && pixel_layout(&current) == pixel_layout(requested)
        {
            if let Some(fb) = active_framebuffer(&mut gop) {
                return Some(fb);
            }
        }
        if gop.set_mode(&candidate).is_ok() {
            if let Some(fb) = active_framebuffer(&mut gop) {
                return Some(fb);
            }
        }
        serial_print("[UEFI] GOP rejected mode or returned unusable framebuffer\n");
    }
    active_framebuffer(&mut gop)
}

// -- Boot menu ----------------------------------------------------------------

fn run_boot_menu(screen: screen::Screen, live: bool) -> Choice {
    let mut choice = Choice { entry: usual_entry(), media: MEDIA_ENTRIES[0].1, log: false };
    if screen.width == 0 {
        return choice;
    }
    // A test computer without a keyboard starts what it was told to.
    if live && usual_entry() == 0 {
        flush_keyboard();
        match show_media_menu(&screen) {
            BootDecision::Default => {}
            BootDecision::Entry(index) => choice.media = MEDIA_ENTRIES[index].1,
            BootDecision::Logged(index) => {
                choice.media = MEDIA_ENTRIES[index].1;
                choice.log = true;
            }
            BootDecision::Installer(index) => choice.entry = index,
            BootDecision::Menu => choice.entry = show_interactive_menu(&screen),
        }
        screen.leave();
        return choice;
    }
    screen.splash();
    flush_keyboard();
    choice.entry = match wait_for_splash_choice(&screen) {
        BootDecision::Default => usual_entry(),
        BootDecision::Entry(index) | BootDecision::Logged(index) | BootDecision::Installer(index) => index,
        BootDecision::Menu => show_interactive_menu(&screen),
    };
    screen.leave();
    choice
}

fn show_media_menu(screen: &screen::Screen) -> BootDecision {
    serial_print("[UEFI] Media menu:");
    let titles = MEDIA_ENTRIES.map(|(title, _)| {
        serial_print(" | ");
        serial_print(title);
        language::t(title)
    });
    serial_print("\n");
    let mut selected = 0usize;
    // Until a key is pressed, 50 polls a second
    let mut left = Some(MEDIA_TIMEOUT_SECONDS * 50);
    screen.media_menu(&titles, selected);
    loop {
        let Some(key) = poll_menu_key() else {
            left = match left {
                Some(0) => return BootDecision::Default,
                Some(left) => {
                    if left % 50 == 0 {
                        screen.countdown((left / 50) as u32);
                    }
                    Some(left - 1)
                }
                None => None,
            };
            boot::stall(Duration::from_millis(20));
            continue;
        };
        if left.take().is_some() {
            screen.countdown(0);
        }
        let previous = selected;
        match key {
            MenuKey::Up => selected = selected.saturating_sub(1),
            MenuKey::Down => selected = (selected + 1).min(titles.len() - 1),
            MenuKey::Select => return BootDecision::Entry(selected),
            MenuKey::Entry(index) if index < titles.len() => return BootDecision::Entry(index),
            MenuKey::Shortcut(index) => return BootDecision::Installer(index),
            MenuKey::Log => return BootDecision::Logged(selected),
            MenuKey::Cancel => return BootDecision::Menu,
            _ => {}
        }
        if selected != previous {
            screen.select(&titles, previous, selected);
        }
    }
}

fn wait_for_splash_choice(screen: &screen::Screen) -> BootDecision {
    // Ten steps a second
    let steps = BOOT_TIMEOUT_SECONDS as u32 * 10;
    for step in 1..=steps {
        if let Some(decision) = poll_splash_key() {
            return decision;
        }
        boot::stall(Duration::from_millis(100));
        screen.advance(step * 100 / steps);
    }

    BootDecision::Default
}

/// Entries for problems with a computer have a letter in every menu.
fn shortcut(letter: char) -> Option<usize> {
    match letter.to_ascii_lowercase() {
        'v' => Some(1),
        't' => Some(10),
        'k' => Some(13),
        'p' => Some(9),
        'n' => Some(2),
        _ => None,
    }
}

fn poll_splash_key() -> Option<BootDecision> {
    system::with_stdin(|stdin| match stdin.read_key().ok().flatten() {
        Some(Key::Special(ScanCode::ESCAPE)) => Some(BootDecision::Menu),
        Some(Key::Printable(ch)) => match char::from(ch) {
            '\r' | '\n' => Some(BootDecision::Default),
            '1' => Some(BootDecision::Entry(0)),
            '2' => Some(BootDecision::Entry(1)),
            '3' => Some(BootDecision::Entry(2)),
            '4' => Some(BootDecision::Entry(3)),
            '6' => Some(BootDecision::Entry(5)),
            // Active hardware tests require entering the menu explicitly.
            '7' => Some(BootDecision::Entry(6)),
            letter => shortcut(letter).map(BootDecision::Entry),
        },
        _ => None,
    })
}

fn show_interactive_menu(screen: &screen::Screen) -> usize {
    let mut titles = [""; BOOT_ENTRIES.len()];
    let mut entries = [0; BOOT_ENTRIES.len()];
    let mut count = 0;
    serial_print("[UEFI] Start menu:");
    for (index, entry) in BOOT_ENTRIES.iter().enumerate().filter(|(_, entry)| offered(entry)) {
        serial_print(if count == 0 { " " } else { " | " });
        serial_print(entry.title);
        titles[count] = language::t(entry.title);
        entries[count] = index;
        count += 1;
    }
    serial_print("\n");
    let titles = &titles[..count];
    let mut selected = 0usize;
    screen.menu(titles, selected);
    loop {
        let previous = selected;
        match wait_for_menu_key() {
            MenuKey::Up => selected = selected.saturating_sub(1),
            MenuKey::Down => selected = (selected + 1).min(count - 1),
            MenuKey::Select => return entries[selected],
            MenuKey::Entry(index) => return entries[index],
            MenuKey::Shortcut(index) => return index,
            MenuKey::Cancel => return 0,
            MenuKey::Log | MenuKey::Ignored => {}
        }
        if selected != previous {
            screen.select(titles, previous, selected);
        }
    }
}

enum MenuKey {
    Up,
    Down,
    Select,
    Cancel,
    Entry(usize),
    /// Index of BOOT_ENTRIES
    Shortcut(usize),
    /// L: the selected entry of installer media with all messages
    Log,
    Ignored,
}

fn wait_for_menu_key() -> MenuKey {
    loop {
        if let Some(key) = poll_menu_key() {
            return key;
        }
        boot::stall(Duration::from_millis(20));
    }
}

fn poll_menu_key() -> Option<MenuKey> {
    let key = system::with_stdin(|stdin| stdin.read_key().ok().flatten())?;
    Some(match key {
        Key::Special(ScanCode::UP) => MenuKey::Up,
        Key::Special(ScanCode::DOWN) => MenuKey::Down,
        Key::Special(ScanCode::ESCAPE) => MenuKey::Cancel,
        Key::Printable(ch) => match char::from(ch) {
            '\r' | '\n' => MenuKey::Select,
            digit @ '1'..='9' => MenuKey::Entry(digit as usize - '1' as usize),
            'l' | 'L' => MenuKey::Log,
            letter => shortcut(letter).map_or(MenuKey::Ignored, MenuKey::Shortcut),
        },
        _ => MenuKey::Ignored,
    })
}

fn flush_keyboard() {
    loop {
        let had_key = system::with_stdin(|stdin| stdin.read_key().ok().flatten().is_some());
        if !had_key {
            break;
        }
    }
}

// EFI_SIMPLE_TEXT_INPUT_EX_PROTOCOL. Only its GUID is used to locate handles.
#[repr(C)]
#[uefi::proto::unsafe_protocol("dd9e7534-7762-4698-8c14-f58517a625aa")]
struct TextInputEx([usize; 6]);

fn has_at_keyboard() -> bool {
    use uefi::proto::console::text::Input;
    use uefi::proto::device_path::{DevicePath, DeviceSubType, DeviceType};
    let inputs = boot::find_handles::<Input>().unwrap_or_default();
    let extended = boot::find_handles::<TextInputEx>().unwrap_or_default();
    for handle in inputs.into_iter().chain(extended) {
        let params = boot::OpenProtocolParams {
            handle, agent: boot::image_handle(), controller: None,
        };
        // SAFETY: inspect only, while boot services still own the path.
        let Ok(path) = (unsafe {
            boot::open_protocol::<DevicePath>(params, boot::OpenProtocolAttributes::GetProtocol)
        }) else { continue };
        let Some(node) = path.node_iter().last() else { continue };
        // EISA PNP0303 (AT) or PNP030B (enhanced keyboard).
        let id = |bytes: &[u8]| matches!(bytes, [0xd0, 0x41, 0x03 | 0x0b, 0x03, ..]);
        let data = node.data();
        match node.full_type() {
            (DeviceType::ACPI, DeviceSubType::ACPI) if data.len() == 8 && id(data) => return true,
            (DeviceType::ACPI, DeviceSubType::ACPI_EXPANDED) if data.len() >= 12 => {
                // HID, UID, CID followed by their optional NUL-terminated strings.
                if id(data) || id(&data[8..]) {
                    return true;
                }
                let mut fields = data[12..].split(|&b| b == 0);
                let keyboard = |s: Option<&[u8]>| matches!(s, Some(b"PNP0303" | b"PNP030B"));
                if keyboard(fields.next()) || keyboard(fields.nth(1)) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn copy_boot_params(dst: &mut [u8; 64], params: &[u8]) {
    *dst = [0u8; 64];
    let len = core::cmp::min(params.len(), dst.len() - 1);
    dst[..len].copy_from_slice(&params[..len]);
}

// -- Kernel loading -----------------------------------------------------------

enum BootMedia {
    Optical,
    InstallerDisk(u64),
    Installed(Option<u64>),
    PrivateEsp([u8; 16]),
}

fn detect_media() -> BootMedia {
    use uefi::proto::device_path::{DevicePath, DeviceSubType, DeviceType};
    use uefi::proto::device_path::media::{HardDrive, PartitionSignature};

    // Stay on the device selected by firmware. An installed ESP can be
    // enumerated before the installation disc, or vice versa.
    let handle = boot::image_handle();
    {
        let image = boot::open_protocol_exclusive::<LoadedImage>(handle).expect("Loaded image");
        let device = image.device().expect("Boot device");
        let path = boot::open_protocol_exclusive::<DevicePath>(device).expect("Boot device path");
        let cd = path.node_iter().any(|node| {
            node.full_type() == (DeviceType::MEDIA, DeviceSubType::MEDIA_CD_ROM)
        });
        let partition = path.node_iter().find_map(|node| <&HardDrive>::try_from(node).ok());
        // mkimage tags the ISO's MBR, leaving the FAT partition contents
        // identical to the ESP copied by the installer onto the target disk.
        match (cd, partition) {
            (true, _) => installer_disk_esp(device, &path)
                .map(BootMedia::InstallerDisk)
                .unwrap_or(BootMedia::Optical),
            (false, Some(hd)) if hd.partition_signature() == PartitionSignature::Mbr(*b"ANYO") => {
                BootMedia::InstallerDisk(hd.partition_start())
            }
            (false, Some(hd)) if hd.partition_size() == 31 * 2048 => {
                match hd.partition_signature() {
                    PartitionSignature::Guid(guid) => BootMedia::PrivateEsp(guid.to_bytes()),
                    _ => BootMedia::Installed(Some(hd.partition_start())),
                }
            }
            (false, partition) => BootMedia::Installed(partition.map(HardDrive::partition_start)),
        }
    }
}

/// mkimage leaves this file on media with a live system.
fn has_live_system() -> bool {
    boot::get_image_file_system(boot::image_handle())
        .ok()
        .and_then(|mut fs| fs.open_volume().ok())
        .is_some_and(|mut root| {
            root.open(uefi::cstr16!("\\System\\live"), FileMode::Read, FileAttribute::empty()).is_ok()
        })
}

/// Some firmware discovers the El Torito image before the MBR partition
/// even when booting from a USB disk. Resolve the underlying physical
/// device and inspect its MBR to distinguish those paths from optical media.
fn installer_disk_esp(boot_device: Handle, path: &uefi::proto::device_path::DevicePath) -> Option<u64> {
    use uefi::boot::{OpenProtocolAttributes, OpenProtocolParams};
    use uefi::proto::device_path::{DevicePath, DeviceSubType, DeviceType};
    use uefi::proto::media::block::BlockIO;

    let parent_len: usize = path.node_iter()
        .take_while(|node| node.full_type() != (DeviceType::MEDIA, DeviceSubType::MEDIA_CD_ROM))
        .map(|node| usize::from(node.length()))
        .sum();
    let parent = &path.as_bytes()[..parent_len];
    for handle in boot::find_handles::<BlockIO>().ok()? {
        // Its device path is already open in the caller. Only the parent
        // can describe the physical sector size.
        if handle == boot_device {
            continue;
        }
        let params = OpenProtocolParams {
            handle,
            agent: boot::image_handle(),
            controller: None,
        };
        // SAFETY: Startup applications run with stable device handles here.
        // Borrow protocols for read-only inspection without disconnecting
        // firmware's partition and filesystem drivers.
        let Ok(candidate) = (unsafe {
            boot::open_protocol::<DevicePath>(params, OpenProtocolAttributes::GetProtocol)
        }) else {
            continue;
        };
        let bytes = candidate.as_bytes();
        if bytes.len() != parent_len + 4 || &bytes[..parent_len] != parent {
            continue;
        }
        let disk = unsafe {
            boot::open_protocol::<BlockIO>(params, OpenProtocolAttributes::GetProtocol)
        }.expect("Cannot open installer parent disk");
        let media = disk.media();
        if media.is_logical_partition() || media.block_size() != 512 {
            return None;
        }
        #[repr(align(4096))]
        struct Mbr([u8; 512]);
        let mut mbr = Mbr([0; 512]);
        assert!(media.io_align() <= 4096, "Unsupported installer disk alignment");
        disk.read_blocks(media.media_id(), 0, &mut mbr.0).expect("Cannot read installer MBR");
        assert!(mbr.0[440..444] == *b"ANYO" && mbr.0[510..512] == [0x55, 0xaa],
            "Missing installer disk signature");
        // mkimage puts the installer ESP in MBR partition 1.
        let entry = &mbr.0[446..462];
        let start = u64::from(u32::from_le_bytes(entry[8..12].try_into().ok()?));
        let count = u64::from(u32::from_le_bytes(entry[12..16].try_into().ok()?));
        assert!(entry[4] == 0xef && start != 0 && count != 0 &&
            start + count - 1 <= media.last_block(), "Invalid installer EFI partition");
        return Some(start);
    }
    None
}

enum LoadError {
    Missing,
    Unreadable,
}

/// How far loading has come. Kept while the drive is opened again.
#[derive(Default)]
struct Loading {
    path: Option<&'static str>,
    addr: u64,
    size: usize,
    done: usize,
}

impl Loading {
    /// One attempt with everything opened anew. Goes on where the last one failed.
    fn attempt(&mut self, wait: &Patience) -> Result<KernelImage, LoadError> {
        let mut fs = boot::get_image_file_system(boot::image_handle()).map_err(|_| LoadError::Unreadable)?;
        let mut root = fs.open_volume().map_err(|_| LoadError::Unreadable)?;
        let mut result = Err(LoadError::Missing);
        for path in [KERNEL_PATH, KERNEL_FALLBACK] {
            if self.path.is_some_and(|started| started != path) {
                continue;
            }
            result = self.read(&mut root, path, wait);
            // The other file only stands in for one that is not there.
            if !matches!(result, Err(LoadError::Missing)) {
                break;
            }
        }
        result
    }

    fn read(
        &mut self,
        root: &mut uefi::proto::media::file::Directory,
        path: &'static str,
        wait: &Patience,
    ) -> Result<KernelImage, LoadError> {
        let mut name = [0u16; 64];
        for (to, from) in name[..63].iter_mut().zip(path.bytes()) {
            *to = from as u16;
        }
        let name = uefi::CStr16::from_u16_with_nul(&name[..path.len() + 1]).map_err(|_| LoadError::Missing)?;
        let file = root.open(name, FileMode::Read, FileAttribute::empty()).map_err(|e| {
            if e.status() == Status::NOT_FOUND { LoadError::Missing } else { LoadError::Unreadable }
        })?;
        let Ok(uefi::proto::media::file::FileType::Regular(mut file)) = file.into_type() else {
            return Err(LoadError::Missing);
        };
        let mut info = [0u8; 256];
        let size = file.get_info::<FileInfo>(&mut info).map_err(|_| LoadError::Unreadable)?.file_size() as usize;
        if size == 0 || size > MAX_KERNEL_SIZE {
            return Err(LoadError::Missing);
        }
        if self.path.is_none() {
            self.addr = allocate_kernel_region(size).expect("Memory for the kernel");
            (self.path, self.size) = (Some(path), size);
            serial_print("[UEFI] Found kernel: ");
            serial_print(path);
            serial_print(" (");
            serial_print_hex(size as u64);
            serial_print(" bytes)\n[UEFI] Kernel load address: ");
            serial_print_hex(self.addr);
            serial_print("\n");
        } else if self.size != size {
            return Err(LoadError::Unreadable);
        }

        let buffer = unsafe { core::slice::from_raw_parts_mut(self.addr as *mut u8, size) };
        file.set_position(self.done as u64).map_err(|_| LoadError::Unreadable)?;
        while self.done < size {
            let end = size.min(self.done + READ_SIZE);
            // Part of a kernel must never start.
            match file.read(&mut buffer[self.done..end]) {
                Ok(n) if n > 0 => self.done += n,
                _ => return Err(LoadError::Unreadable),
            }
            wait.progress(self.done, size);
        }
        Ok(KernelImage { phys_start: self.addr, size })
    }
}

/// Tells the user when loading takes unusually long. A timer does it, because
/// the firmware may stay in a single read for a long time.
struct Patience {
    screen: screen::Screen,
    timer: Option<uefi::Event>,
}
static SLOW: AtomicBool = AtomicBool::new(false);
static PERCENT: AtomicU32 = AtomicU32::new(0);

impl Patience {
    fn new(screen: screen::Screen) -> Self {
        SLOW.store(false, Ordering::Relaxed);
        PERCENT.store(0, Ordering::Relaxed);
        // Visible from the start: some drives block timers during a read.
        screen.advance(0);
        // Above the level at which file systems and drives work
        let timer = unsafe {
            boot::create_event(boot::EventType::TIMER | boot::EventType::NOTIFY_SIGNAL, boot::Tpl::NOTIFY,
                Some(loading_is_slow), None)
        }.ok();
        if let Some(timer) = &timer {
            // In units of 100 ns
            let _ = boot::set_timer(timer, boot::TimerTrigger::Relative(5 * 10_000_000));
        }
        Self { screen, timer }
    }
    fn progress(&self, done: usize, size: usize) {
        PERCENT.store((done * 100 / size.max(1)) as u32, Ordering::Relaxed);
        let percent = PERCENT.load(Ordering::Relaxed);
        if SLOW.load(Ordering::Relaxed) {
            self.screen.slow(percent);
        } else {
            self.screen.advance(percent);
        }
    }
    fn show(&self, done: usize, size: usize) {
        SLOW.store(true, Ordering::Relaxed);
        self.progress(done, size);
    }
}
impl Drop for Patience {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.take() {
            let _ = boot::close_event(timer);
        }
        self.screen.leave();
    }
}
unsafe extern "efiapi" fn loading_is_slow(_: uefi::Event, _: Option<core::ptr::NonNull<core::ffi::c_void>>) {
    SLOW.store(true, Ordering::Relaxed);
    if let Some(screen) = unsafe { SCREEN } {
        screen.slow(PERCENT.load(Ordering::Relaxed));
    }
}

fn read_kernel(screen: screen::Screen) -> KernelImage {
    let mut loading = Loading::default();
    loop {
        let wait = Patience::new(screen);
        let mut failures = 0;
        let error = loop {
            let before = loading.done;
            let error = match loading.attempt(&wait) {
                Ok(kernel) => return kernel,
                Err(error) => error,
            };
            // A drive that still delivers something gets all the time it needs.
            failures = if loading.done > before { 1 } else { failures + 1 };
            serial_print("[UEFI] Reading the kernel failed at ");
            serial_print_hex(loading.done as u64);
            serial_print(", trying again\n");
            if failures >= READ_ATTEMPTS {
                break error;
            }
            wait.show(loading.done, loading.size);
            boot::stall(core::time::Duration::from_millis(250 * failures.min(8)));
        };
        drop(wait);
        serial_print("[UEFI] Kernel not loaded\n");
        screen.failure(
            match error {
                LoadError::Missing => "anyOS was not found on this drive",
                LoadError::Unreadable => "The startup drive cannot be read",
            },
            "Check the drive, then press Enter to try again or Esc to restart",
        );
        flush_keyboard();
        loop {
            match wait_for_menu_key() {
                MenuKey::Select => break,
                MenuKey::Cancel => uefi::runtime::reset(uefi::runtime::ResetType::COLD, Status::SUCCESS, None),
                _ => (),
            }
        }
        screen.leave();
    }
}

fn allocate_kernel_region(file_size: usize) -> Option<u64> {
    let pages_needed = (file_size + 4095) / 4096;

    for &addr in &KERNEL_LOAD_CANDIDATES {
        if !kernel_load_addr_is_valid(addr, file_size) {
            continue;
        }

        if boot::allocate_pages(
            AllocateType::Address(addr),
            MemoryType::LOADER_DATA,
            pages_needed,
        )
        .is_ok()
        {
            return Some(addr);
        }
    }

    allocate_relocatable_kernel_region(file_size, pages_needed)
}

fn allocate_relocatable_kernel_region(file_size: usize, pages_needed: usize) -> Option<u64> {
    let slack_pages = (0x20_0000 / 4096) + 1;
    let raw_pages = pages_needed.checked_add(slack_pages)?;
    let raw = boot::allocate_pages(
        AllocateType::MaxAddress(LOW_IDENTITY_MAP_SIZE - 1),
        MemoryType::LOADER_DATA,
        raw_pages,
    )
    .ok()?;

    let raw_start = raw.as_ptr() as u64;
    let raw_end = raw_start + raw_pages as u64 * 4096;
    let load_addr = align_kernel_load_addr(raw_start);
    let load_end = load_addr.checked_add(file_size as u64)?;

    if load_addr >= raw_start
        && load_end <= raw_end
        && kernel_load_addr_is_valid(load_addr, file_size)
    {
        return Some(load_addr);
    }

    None
}

fn kernel_load_addr_is_valid(addr: u64, file_size: usize) -> bool {
    let end = match addr.checked_add(file_size as u64) {
        Some(end) => end,
        None => return false,
    };

    addr >= KERNEL_LINK_PHYS_BASE
        && end <= LOW_IDENTITY_MAP_SIZE
        && ((addr - KERNEL_LINK_PHYS_BASE) & 0x1F_FFFF) == 0
}

fn align_kernel_load_addr(addr: u64) -> u64 {
    let base = addr & !0x1F_FFFF;
    let candidate = base + KERNEL_LINK_PHYS_BASE;
    if candidate >= addr {
        candidate
    } else {
        candidate + 0x20_0000
    }
}

// -- Page table construction --------------------------------------------------

fn build_page_tables(fb_addr: u64, fb_pitch: u32, fb_height: u32, kernel_phys_start: u64) {
    let kernel_high_phys_base = kernel_phys_start - KERNEL_LINK_PHYS_BASE;
    if (kernel_high_phys_base & 0x1F_FFFF) != 0 {
        panic!("Kernel physical load address is not compatible with 2 MiB higher-half mapping");
    }

    // Clear page table pages. Keep this explicit because the low boot layout is
    // intentionally sparse around the trampoline and BootInfo pages.
    zero_page(PD_FB_ADDR);
    zero_page(PML4_ADDR);
    zero_page(PDPT_LOW_ADDR);
    zero_page(PD_LOW_ADDR);
    zero_page(PDPT_HIGH_ADDR);
    zero_page(PD_HIGH_ADDR);

    let write64 = |addr: u64, val: u64| unsafe {
        core::ptr::write_volatile(addr as *mut u64, val);
    };

    // PML4[0] -> PDPT_LOW (identity map)
    write64(PML4_ADDR + 0 * 8, PDPT_LOW_ADDR | PT_BASE_FLAGS);
    // PML4[511] -> PDPT_HIGH (higher-half kernel)
    write64(PML4_ADDR + 511 * 8, PDPT_HIGH_ADDR | PT_BASE_FLAGS);

    // PDPT_LOW[0] -> PD_LOW (first 1 GiB)
    write64(PDPT_LOW_ADDR + 0 * 8, PD_LOW_ADDR | PT_BASE_FLAGS);

    // PD_LOW: identity map first 128 MiB with 2 MiB pages. This matches the
    // BIOS Stage 2 window and leaves room for the current kernel plus BSS/stack.
    for i in 0u64..(LOW_IDENTITY_MAP_SIZE / 0x20_0000) {
        write64(PD_LOW_ADDR + i * 8, (i * 0x20_0000) | PT_PAGE_FLAGS);
    }

    // PDPT_HIGH[510] -> dedicated kernel high-half PD.
    write64(PDPT_HIGH_ADDR + 510 * 8, PD_HIGH_ADDR | PT_BASE_FLAGS);

    // Higher-half kernel mapping. The kernel is linked as if its physical LMA
    // starts at 1 MiB, but UEFI may reserve that exact address. Map the linked
    // virtual window onto the actual selected physical load region.
    for i in 0u64..(KERNEL_HIGH_MAP_SIZE / 0x20_0000) {
        write64(
            PD_HIGH_ADDR + i * 8,
            (kernel_high_phys_base + i * 0x20_0000) | PT_PAGE_FLAGS,
        );
    }

    // Framebuffer mapping: dynamically determine the correct PDPT entry and
    // map enough 2 MiB pages for the active GOP mode. The old fixed 16 MiB
    // window was too small for larger modes and also truncated UEFI framebuffers
    // that firmware placed above 4 GiB.
    if fb_addr != 0 {
        let pdpt_index = fb_addr >> 30; // which 1 GiB block
        if pdpt_index >= 512 {
            return;
        }

        // Link PD_FB to the correct PDPT entry (skip if PDPT[0] — PD_LOW is there)
        if pdpt_index > 0 {
            write64(PDPT_LOW_ADDR + pdpt_index * 8, PD_FB_ADDR | PT_BASE_FLAGS);
        }

        let fb_aligned = fb_addr & !0x1F_FFFF; // 2 MiB align down
        let pd_index = (fb_addr & 0x3FFF_FFFF) >> 21;
        let fb_bytes = (fb_pitch as u64).saturating_mul(fb_height as u64);
        let fb_offset = fb_addr.saturating_sub(fb_aligned);
        let pages_2m =
            ((fb_offset.saturating_add(fb_bytes).saturating_add(0x1F_FFFF)) / 0x20_0000).max(1);

        // Use PD_FB for non-zero PDPT entries, PD_LOW for PDPT[0]
        let target_pd = if pdpt_index == 0 {
            PD_LOW_ADDR
        } else {
            PD_FB_ADDR
        };

        for i in 0u64..pages_2m {
            let idx = pd_index + i;
            if idx < 512 {
                write64(
                    target_pd + idx * 8,
                    (fb_aligned + i * 0x20_0000) | PT_PAGE_FLAGS,
                );
            }
        }
    }
}

fn zero_page(addr: u64) {
    unsafe {
        core::ptr::write_bytes(addr as *mut u8, 0, 4096);
    }
}

// -- ACPI RSDP discovery ------------------------------------------------------

/// ACPI 1.0 RSDP GUID: eb9d2d30-2d88-11d3-9a16-0090273fc14d
const ACPI_GUID: uefi::Guid = uefi::Guid::parse_or_panic("eb9d2d30-2d88-11d3-9a16-0090273fc14d");

/// ACPI 2.0+ RSDP GUID: 8868e871-e4f1-11d3-bc22-0080c73c8881
const ACPI2_GUID: uefi::Guid = uefi::Guid::parse_or_panic("8868e871-e4f1-11d3-bc22-0080c73c8881");

/// Parse while the firmware still owns the tables. No pointer to boot
/// services memory survives ExitBootServices.
/// Returns the installed memory and where the structure table is.
fn find_smbios() -> (Option<u64>, Option<smbios::Location>) {
    use uefi::table::cfg::ConfigTableEntry as Table;

    let Ok(map) = boot::memory_map(MemoryType::LOADER_DATA) else { return (None, None) };
    let read = |address: u64, length: usize| {
        let end = address.checked_add(length as u64)?;
        if address < 4096 || end > 1 << 47 {
            return None;
        }
        let readable = map.entries().any(|d| {
            matches!(d.ty, MemoryType::BOOT_SERVICES_DATA | MemoryType::RUNTIME_SERVICES_DATA
                | MemoryType::ACPI_RECLAIM | MemoryType::ACPI_NON_VOLATILE)
                && !d.att.contains(MemoryAttribute::READ_PROTECT)
                && d.phys_start <= address
                && d.page_count.checked_mul(4096).and_then(|n| d.phys_start.checked_add(n))
                    .is_some_and(|limit| end <= limit)
        });
        if !readable {
            return None;
        }
        // SAFETY: the entire span is inside one firmware data descriptor
        // in the x64 UEFI identity map. Reject MMIO, gaps and loader pages.
        Some(unsafe { core::slice::from_raw_parts(address as *const u8, length) })
    };
    system::with_config_table(|tables| {
        let mut location = None;
        for (guid, len) in [(Table::SMBIOS3_GUID, smbios::HEADER_V3), (Table::SMBIOS_GUID, smbios::HEADER_V2)] {
            if let Some(entry) = tables.iter().find(|t| t.guid == guid) {
                let Some(header) = read(entry.address as u64, len) else { continue };
                location = location.or_else(|| smbios::locate(header)
                    .filter(|l| read(l.address, l.length).is_some()));
                if let Some(kib) = smbios::installed_kib(header, &read) {
                    return (Some(kib), location);
                }
            }
        }
        (None, location)
    })
}

/// Find the ACPI RSDP from UEFI configuration tables.
/// Returns the physical address of the RSDP, or 0 if not found.
fn find_rsdp() -> u32 {
    let st = uefi::table::system_table_raw().expect("No system table");
    let st = unsafe { st.as_ref() };

    let count = st.number_of_configuration_table_entries;
    if count == 0 {
        return 0;
    }

    let entries = st.configuration_table;
    if entries.is_null() {
        return 0;
    }

    // Prefer ACPI 2.0 (XSDT), fall back to 1.0 (RSDT)
    let mut rsdp1: u32 = 0;

    for i in 0..count {
        let entry = unsafe { &*entries.add(i) };
        if entry.vendor_guid == ACPI2_GUID {
            return entry.vendor_table as u32;
        }
        if entry.vendor_guid == ACPI_GUID {
            rsdp1 = entry.vendor_table as u32;
        }
    }

    rsdp1
}

// -- Jump to kernel -----------------------------------------------------------

unsafe fn jump_to_kernel(kernel_entry_phys: u64) -> ! {
    asm!("cli", options(nomem, nostack, preserves_flags));

    // Build a small trampoline at TRAMPOLINE_ADDR (0x8000), which is within
    // the identity-mapped first 128 MiB. We MUST switch CR3 from code that is
    // mapped in BOTH the old (UEFI) and new (our) page tables. The UEFI
    // bootloader's code is at a UEFI-allocated address (likely above 128 MiB)
    // which is NOT in our identity map — switching CR3 here would triple-fault.
    //
    // Trampoline expects:
    //   RDI = PML4 physical address (for CR3)
    //   RSI = new stack pointer
    //   RDX = boot_info address (passed to kernel in RDI)
    //   RCX = kernel entry address
    //
    // Trampoline code:
    //   cli               ; FA           — firmware must not leak IF=1 to kernel
    //   mov cr3, rdi      ; 0F 22 DF     — switch to our page tables
    //   mov rsp, rsi      ; 48 89 F4     — set up kernel stack
    //   mov rdi, rdx      ; 48 89 D7     — RDI = boot_info for kernel
    //   jmp rcx           ; FF E1        — jump to kernel entry
    let trampoline: [u8; 12] = [
        0xFA, // cli
        0x0F, 0x22, 0xDF, // mov cr3, rdi
        0x48, 0x89, 0xF4, // mov rsp, rsi
        0x48, 0x89, 0xD7, // mov rdi, rdx
        0xFF, 0xE1, // jmp rcx
    ];

    core::ptr::copy_nonoverlapping(
        trampoline.as_ptr(),
        TRAMPOLINE_ADDR as *mut u8,
        trampoline.len(),
    );

    // CR0: clear EM (bit 2) and TS (bit 3), set MP (bit 1) and NE (bit 5)
    asm!(
        "mov rax, cr0",
        "and eax, ~0x0C",
        "or eax, 0x22",
        "mov cr0, rax",
        out("rax") _,
        options(nomem, nostack),
    );

    // CR4: set OSFXSR (bit 9) and OSXMMEXCPT (bit 10)
    asm!(
        "mov rax, cr4",
        "or eax, 0x600",
        "mov cr4, rax",
        out("rax") _,
        options(nomem, nostack),
    );

    // Initialize FPU
    asm!("fninit", options(nomem, nostack));

    // Jump to trampoline — it will switch CR3 and jump to the kernel.
    // Use explicit register constraints so the compiler knows exactly which
    // registers are in use and won't allocate conflicting operands.
    asm!(
        "jmp {trampoline}",
        in("rdi") PML4_ADDR,
        in("rsi") 0x200000u64,
        in("rdx") BOOT_INFO_ADDR,
        in("rcx") kernel_entry_phys,
        trampoline = in(reg) TRAMPOLINE_ADDR,
        options(noreturn),
    );
}
