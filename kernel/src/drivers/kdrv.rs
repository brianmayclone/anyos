//! Loadable kernel driver system (.ddv bundles).
//!
//! Scans `/System/Drivers/{category}/` for `.ddv` bundles, parses their Info.conf
//! to match vendor/device IDs or class/subclass against **unbound** PCI devices,
//! and only loads matching KDRV binaries into kernel address space.
//!
//! ## Security
//! The `exec` binary must reside directly in the `.ddv` directory — subdirectory
//! traversal (`/`, `..`) in the exec field is rejected.

use crate::drivers::hal::{self, Driver, DriverError, DriverType};
use crate::drivers::pci::PciDevice;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

// ──────────────────────────────────────────────
// KDRV binary format
// ──────────────────────────────────────────────

mod abi;
mod image;
mod live;
pub(crate) use live::activate;
mod missing;
pub use abi::{DriverExports, KernelDriverApi, PciDeviceC, KDRV_ABI_VERSION};

/// Virtual address range for loaded external drivers: 0xFFFF_FFFF_B000_0000 — BFE0_0000
const KDRV_LOAD_BASE: u64 = 0xFFFF_FFFF_B000_0000;
const KDRV_LOAD_END: u64 = 0xFFFF_FFFF_BFE0_0000;
const PAGE_SIZE: u64 = image::PAGE as u64;

/// Next available virtual address for KDRV loading.
static NEXT_KDRV_VA: crate::sync::spinlock::Spinlock<u64> =
    crate::sync::spinlock::Spinlock::new(KDRV_LOAD_BASE);

/// Address range for a relocatable module, followed by one unmapped page.
pub(super) fn reserve_image(pages: usize) -> Option<u64> {
    let mut next = NEXT_KDRV_VA.lock();
    let base = *next;
    let end = base.checked_add((pages as u64 + 1) * PAGE_SIZE)?;
    if end > KDRV_LOAD_END {
        return None;
    }
    *next = end;
    Some(base)
}

// ──────────────────────────────────────────────
// Kernel ↔ Driver C ABI
// ──────────────────────────────────────────────

impl From<&PciDevice> for PciDeviceC {
    fn from(dev: &PciDevice) -> Self {
        PciDeviceC {
            bus: dev.bus,
            device: dev.device,
            function: dev.function,
            _pad: 0,
            vendor_id: dev.vendor_id,
            device_id: dev.device_id,
            class_code: dev.class_code,
            subclass: dev.subclass,
            prog_if: dev.prog_if,
            revision_id: dev.revision_id,
            interrupt_line: dev.interrupt_line,
            interrupt_pin: dev.interrupt_pin,
            _pad2: [0; 2],
            bars: dev.bars,
        }
    }
}

// ── API wrapper functions (extern "C" for driver calls) ──

extern "C" fn api_pci_config_read32(bus: u8, dev: u8, func: u8, off: u8) -> u32 {
    crate::drivers::pci::pci_config_read32(bus, dev, func, off)
}
extern "C" fn api_pci_config_write32(bus: u8, dev: u8, func: u8, off: u8, val: u32) {
    crate::drivers::pci::pci_config_write32(bus, dev, func, off, val);
}
extern "C" fn api_pci_enable_bus_master(bus: u8, dev: u8, func: u8) {
    let pci_dev = PciDevice {
        bus,
        device: dev,
        function: func,
        vendor_id: 0,
        device_id: 0,
        subsystem: None,
        class_code: 0,
        subclass: 0,
        prog_if: 0,
        revision_id: 0,
        header_type: 0,
        interrupt_line: 0,
        interrupt_pin: 0,
        bars: [0; 6],
    };
    crate::drivers::pci::enable_bus_master(&pci_dev);
}
extern "C" fn api_alloc_frame() -> u64 {
    crate::memory::physical::alloc_frame()
        .map(|f| f.as_u64())
        .unwrap_or(0)
}
extern "C" fn api_free_frame(phys: u64) {
    crate::memory::physical::free_frame(crate::memory::address::PhysAddr::new(phys));
}
extern "C" fn api_map_mmio(phys: u64, pages: u32) -> u64 {
    // Allocate MMIO virtual range from KDRV space
    // Note: In practice MMIO should map to dedicated MMIO VA range.
    // For external drivers we use the MMIO range starting at 0xFFFF_FFFF_D00A_0000
    static NEXT_MMIO: crate::sync::spinlock::Spinlock<u64> =
        crate::sync::spinlock::Spinlock::new(0xFFFF_FFFF_D00A_0000);

    let mut next = NEXT_MMIO.lock();
    let base = *next;
    let size = pages as u64 * PAGE_SIZE;
    *next += size;
    drop(next);

    use crate::memory::address::{PhysAddr, VirtAddr};
    use crate::memory::virtual_mem::map_page;
    const PG_PRESENT: u64 = 1;
    const PG_WRITABLE: u64 = 1 << 1;
    const PG_PWT: u64 = 1 << 3; // Write-through (uncacheable for MMIO)
    for i in 0..pages as u64 {
        let virt = VirtAddr::new(base + i * PAGE_SIZE);
        let p = PhysAddr::new(phys + i * PAGE_SIZE);
        map_page(virt, p, PG_PRESENT | PG_WRITABLE | PG_PWT);
    }
    base
}
extern "C" fn api_inb(port: u16) -> u8 {
    unsafe { crate::arch::x86::port::inb(port) }
}
extern "C" fn api_outb(port: u16, val: u8) {
    unsafe { crate::arch::x86::port::outb(port, val) }
}
extern "C" fn api_inw(port: u16) -> u16 {
    unsafe { crate::arch::x86::port::inw(port) }
}
extern "C" fn api_outw(port: u16, val: u16) {
    unsafe { crate::arch::x86::port::outw(port, val) }
}
extern "C" fn api_inl(port: u16) -> u32 {
    unsafe { crate::arch::x86::port::inl(port) }
}
extern "C" fn api_outl(port: u16, val: u32) {
    unsafe { crate::arch::x86::port::outl(port, val) }
}
extern "C" fn api_log(msg: *const u8, len: u32) {
    if msg.is_null() {
        return;
    }
    let slice = unsafe { core::slice::from_raw_parts(msg, len as usize) };
    if let Ok(s) = core::str::from_utf8(slice) {
        crate::serial_verbose_println!("  KDRV: {}", s);
    }
}
extern "C" fn api_delay_ms(ms: u32) {
    crate::arch::x86::pit::delay_ms(ms);
}

/// Static kernel API table passed to all external drivers.
const KERNEL_API: KernelDriverApi = KernelDriverApi {
    api_version: KDRV_ABI_VERSION,
    pci_config_read32: api_pci_config_read32,
    pci_config_write32: api_pci_config_write32,
    pci_enable_bus_master: api_pci_enable_bus_master,
    alloc_frame: api_alloc_frame,
    free_frame: api_free_frame,
    map_mmio: api_map_mmio,
    inb: api_inb,
    outb: api_outb,
    inw: api_inw,
    outw: api_outw,
    inl: api_inl,
    outl: api_outl,
    log: api_log,
    delay_ms: api_delay_ms,
};

// ──────────────────────────────────────────────
// Driver Info.conf matching
// ──────────────────────────────────────────────

extern "C" fn monotonic_ms() -> u64 {
    use crate::arch::x86::pit;
    pit::get_ticks64().saturating_mul(1000) / pit::TICK_HZ as u64
}

unsafe extern "C" fn alloc_dma32(out: *mut *mut u8) -> u64 {
    use crate::memory::{physical, physmap};
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe { out.write(core::ptr::null_mut()) };
    let Some(frame) = physical::alloc_frame_low() else {
        return 0;
    };
    let Some(ptr) =
        physmap::phys_to_virt(frame).filter(|_| (1..=0xffff_f000).contains(&frame.as_u64()))
    else {
        physical::free_frame(frame);
        return 0;
    };
    unsafe {
        ptr.write_bytes(0, image::PAGE);
        out.write(ptr);
    }
    frame.as_u64()
}

static API_V1: KernelDriverApi = KERNEL_API;
static API_V2: abi::KernelDriverApiV2 = abi::KernelDriverApiV2 {
    base: KernelDriverApi {
        api_version: abi::ABI_V2,
        ..KERNEL_API
    },
    size: core::mem::size_of::<abi::KernelDriverApiV2>() as u32,
    minor: 0,
    capabilities: abi::CAP_CLOCK | abi::CAP_DMA32_PAGE,
    monotonic_ms,
    alloc_dma32,
};

mod catalog;

/// Convert driver type string from Info.conf to DriverType enum.
fn parse_driver_type(s: &str) -> DriverType {
    match s {
        "gpu" | "display" => DriverType::Display,
        "storage" | "block" => DriverType::Block,
        "network" | "ethernet" => DriverType::Network,
        "input" => DriverType::Input,
        "audio" => DriverType::Audio,
        "bus" | "hostbus" => DriverType::Bus,
        "char" | "serial" => DriverType::Char,
        "output" => DriverType::Output,
        "sensor" => DriverType::Sensor,
        _ => DriverType::Unknown,
    }
}

// ──────────────────────────────────────────────
// KDRV Loader
// ──────────────────────────────────────────────

/// During boot and live activation, release all frames on an allocation
/// or init failure. A successful driver stays resident until power-off.
struct PendingImage {
    base: u64,
    end: u64,
    frames: Vec<crate::memory::address::PhysAddr>,
    committed: bool,
}

impl Drop for PendingImage {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        use crate::memory::{address::VirtAddr, physical, virtual_mem};
        for page in 0..self.frames.len() {
            virtual_mem::unmap_page(VirtAddr::new(self.base + page as u64 * PAGE_SIZE));
        }
        // A live probe may migrate between CPUs. Retire the entire range
        // before returning any frame or reusing the virtual address.
        #[cfg(target_arch = "x86_64")]
        if !self.frames.is_empty() {
            crate::arch::x86::smp::flush_shared_kernel_mappings();
        }
        for frame in self.frames.drain(..) {
            physical::free_frame(frame);
        }
        let mut next = NEXT_KDRV_VA.lock();
        if *next == self.end {
            *next = self.base;
        }
    }
}

/// Validate, relocate, map and probe exactly one device instance.
fn load_kdrv(
    bundle: &str,
    info: &catalog::DriverBundleInfo,
    dev: &PciDevice,
) -> Result<(DriverExports, String), &'static str> {
    let exec = info.exec.as_str();
    let path = alloc::format!("{}/{}", bundle, exec);
    let data = crate::fs::vfs::read_file_to_vec(&path).map_err(|_| "read failed")?;
    load_bytes(bundle, info, dev, data)
}

/// Load the exact private buffer authenticated by the runtime path. Never
/// reopen an executable after checking its signature and digest.
fn load_bytes(
    bundle: &str,
    info: &catalog::DriverBundleInfo,
    dev: &PciDevice,
    mut data: Vec<u8>,
) -> Result<(DriverExports, String), &'static str> {
    use crate::memory::{address::VirtAddr, physical, physmap, virtual_mem};
    let mut next = NEXT_KDRV_VA.lock();
    let base = *next;
    let layout = image::prepare(&mut data, base, KDRV_LOAD_END)?;
    if !info.accepts_image(layout.abi) {
        return Err("manifest and image ABI differ");
    }
    let end = base + layout.pages as u64 * PAGE_SIZE;
    *next = end;
    drop(next);
    let mut image = PendingImage {
        base,
        end,
        frames: Vec::new(),
        committed: false,
    };
    image
        .frames
        .try_reserve_exact(layout.pages)
        .map_err(|_| "out of memory")?;
    let nx = virtual_mem::page_nx_flag();
    for page in 0..layout.pages {
        let va = VirtAddr::new(base + page as u64 * PAGE_SIZE);
        if virtual_mem::read_pte(va) != 0 {
            return Err("KDRV page already mapped");
        }
        let frame = physical::alloc_frame().ok_or("frame allocation failed")?;
        let Some(dst) = physmap::phys_to_virt(frame) else {
            physical::free_frame(frame);
            return Err("missing physical mapping");
        };
        // Fill a private frame through physmap before installing it with its
        // final permissions. Never write into a read-only kernel mapping.
        unsafe {
            let off = page * image::PAGE;
            if off < data.len() {
                core::ptr::copy_nonoverlapping(data.as_ptr().add(off), dst, image::PAGE);
            } else {
                core::ptr::write_bytes(dst, 0, image::PAGE);
            }
        }
        let flags = if page == 0 {
            nx
        } else if page <= layout.code_pages {
            0
        } else {
            nx | (1 << 1) // x86 PTE writable
        };
        if !virtual_mem::map_page(va, frame, flags) {
            physical::free_frame(frame);
            return Err("page mapping failed");
        }
        image.frames.push(frame);
    }
    // SAFETY: prepare validated table alignment, bounds and callback fields.
    // Copy the table once, independently of the driver's writable memory.
    let exports = unsafe { ((base + layout.exports as u64) as *const DriverExports).read() };
    let driver_name = match layout.name {
        Some(range) => {
            String::from(core::str::from_utf8(&data[range]).map_err(|_| "invalid name")?)
        }
        None => info.exec.clone(),
    };
    crate::serial_verbose_println!(
        "  KDRV: mapped {}/{} at {:#x} ({} pages)",
        bundle, info.exec,
        base,
        layout.pages
    );
    let api = if layout.abi == abi::ABI_V2 {
        &API_V2.base
    } else {
        &API_V1
    };
    let ret = (exports.init)(api, &PciDeviceC::from(dev));
    if ret != 0 {
        // ABI 1 requires an unsuccessful init to release its own resources
        // and leave no callbacks registered before returning an error.
        crate::serial_verbose_println!("  KDRV: {} init returned {}", bundle, ret);
        return Err("driver declined device");
    }
    image.committed = true;
    Ok((exports, driver_name))
}

// ──────────────────────────────────────────────
// External Driver HAL wrapper
// ──────────────────────────────────────────────

/// HAL Driver implementation that delegates to KDRV DriverExports function pointers.
struct ExternalDriver {
    name_str: String,
    dtype: DriverType,
    exports: DriverExports,
}

unsafe impl Send for ExternalDriver {}

impl Driver for ExternalDriver {
    fn name(&self) -> &str {
        &self.name_str
    }

    fn driver_type(&self) -> DriverType {
        self.dtype
    }

    fn init(&mut self) -> Result<(), DriverError> {
        // init() was already called during probe — no-op here
        Ok(())
    }

    fn read(&self, offset: usize, buf: &mut [u8]) -> Result<usize, DriverError> {
        let ret = (self.exports.read)(offset as u64, buf.as_mut_ptr(), buf.len() as u64);
        if ret < 0 || ret as usize > buf.len() {
            Err(DriverError::IoError)
        } else {
            Ok(ret as usize)
        }
    }

    fn write(&self, offset: usize, buf: &[u8]) -> Result<usize, DriverError> {
        let ret = (self.exports.write)(offset as u64, buf.as_ptr(), buf.len() as u64);
        if ret < 0 || ret as usize > buf.len() {
            Err(DriverError::IoError)
        } else {
            Ok(ret as usize)
        }
    }

    fn ioctl(&mut self, cmd: u32, arg: u32) -> Result<u32, DriverError> {
        let ret = (self.exports.ioctl)(cmd, arg);
        if ret < 0 {
            Err(DriverError::IoError)
        } else {
            Ok(ret as u32)
        }
    }
}

// ──────────────────────────────────────────────
// Probe & Bind External Drivers
// ──────────────────────────────────────────────

// The advisory report becomes available after the boot driver scan. Deferred
// workers can subsequently acquire or release PCI functions.
static PROBE_COMPLETE: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

pub fn missing_pci_devices() -> Vec<[u8; 8]> {
    if !PROBE_COMPLETE.load(core::sync::atomic::Ordering::Acquire) {
        return Vec::new();
    }
    use crate::drivers::pci_drivers::{matches_pci, PCI_DRIVER_TABLE};
    let devices = crate::drivers::pci::devices();
    #[allow(unused_mut)]
    let mut bound = hal::bound_pci_devices();
    // Not even a graphics driver that gave up is missing.
    #[cfg(target_arch = "x86_64")]
    bound.extend(devices.iter().filter(|d| {
        crate::drivers::gpu::picture::module_runs(d).is_some()
            || crate::drivers::module::own::serves((d.bus, d.device, d.function))
    }).cloned());
    missing::records(
        &devices,
        &bound,
        |dev| PCI_DRIVER_TABLE.iter().any(|entry| matches_pci(&entry.match_rule, dev)),
    )
}

/// Probe `/System/Drivers/` for .ddv bundles and load only those whose
/// match rules correspond to PCI devices that are NOT already bound by
/// the built-in HAL driver table.
///
/// Called from main.rs after filesystem init (Phase 7e) and after
/// built-in HAL probe (Phase 7d).
pub fn probe_external_drivers() {
    probe(None);
}

/// The same for one device, whose other driver did not start after all
pub fn probe_device(device: &PciDevice) {
    probe(Some((device.bus, device.device, device.function)));
}

fn probe(only: Option<(u8, u8, u8)>) {
    // Collect PCI devices already bound by built-in drivers
    let bound_devices = hal::bound_pci_devices();

    // All PCI devices on the system
    let all_pci = crate::drivers::pci::devices();

    // Filter to unbound devices (excluding bridges)
    let unbound: Vec<&PciDevice> = all_pci
        .iter()
        .filter(|d| d.class_code != 0x06)
        .filter(|d| only.is_none_or(|place| place == (d.bus, d.device, d.function)))
        // A graphics card whose Windows driver starts later in this start
        .filter(|d| {
            #[cfg(all(target_arch = "x86_64", not(test)))]
            return !super::nt::waits(d);
            #[cfg(not(all(target_arch = "x86_64", not(test))))]
            return d.class_code != 0x06;
        })
        .filter(|d| {
            !bound_devices
                .iter()
                .any(|b| b.bus == d.bus && b.device == d.device && b.function == d.function)
        })
        .collect();

    if unbound.is_empty() {
        PROBE_COMPLETE.store(true, core::sync::atomic::Ordering::Release);
        crate::serial_verbose_println!(
            "  KDRV: all PCI devices already bound, skipping external probe"
        );
        return;
    }

    crate::serial_verbose_println!(
        "  KDRV: {} unbound PCI device(s), scanning /System/Drivers/ ...",
        unbound.len()
    );

    let categories = [
        "gpu", "storage", "network", "input", "audio", "bus", "system",
    ];

    let mut bundles = Vec::new();
    let mut loaded = 0u32;

    for category in &categories {
        let dir_path = alloc::format!("/System/Drivers/{}", category);

        // Read directory listing via kernel VFS
        let mut entries = match crate::fs::vfs::read_dir(&dir_path) {
            Ok(e) => e,
            Err(_) => continue,
        };

        entries.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        for entry in &entries {
            // Only process .ddv bundles (directories)
            if entry.file_type != crate::fs::file::FileType::Directory
                || !entry.name.ends_with(".ddv")
            {
                continue;
            }

            let name = &entry.name;
            let bundle_path = alloc::format!("{}/{}", dir_path, name);

            let Ok(bytes) =
                crate::fs::vfs::read_file_to_vec(&alloc::format!("{}/Info.conf", bundle_path))
            else {
                continue;
            };
            let Ok(text) = core::str::from_utf8(&bytes) else {
                continue;
            };
            if let Some(info) = catalog::parse(text) {
                bundles.push((bundle_path, info));
            }
        }
    }

    for pci_dev in unbound {
        let mut candidates: Vec<_> = bundles
            .iter()
            .filter_map(|(path, info)| {
                let priority = info.rank(
                    (pci_dev.vendor_id, pci_dev.device_id),
                    (pci_dev.class_code, pci_dev.subclass, pci_dev.prog_if),
                )?;
                Some((core::cmp::Reverse(priority), path, info))
            })
            .collect();
        // Keep category precedence and lexical bundle order on ties.
        candidates.sort_by_key(|candidate| candidate.0);
        for (_, bundle_path, info) in candidates {
            #[cfg(target_arch = "x86_64")]
            crate::drivers::rsod::probe(&"External driver", pci_dev.vendor_id, pci_dev.device_id);
            crate::serial_verbose_println!(
                "  KDRV: matched {} for PCI {:04x}:{:04x}",
                bundle_path,
                pci_dev.vendor_id,
                pci_dev.device_id
            );

            let (exports, driver_name) = match load_kdrv(bundle_path, info, pci_dev) {
                Ok(driver) => driver,
                Err(error) => {
                    crate::serial_verbose_println!("  KDRV: {}: {}", bundle_path, error);
                    continue;
                }
            };

            let dtype = parse_driver_type(&info.driver_type_str);
            let dev_index = hal::count_by_type(dtype);
            let path = hal::make_device_path(dtype, dev_index);

            let ext_driver = ExternalDriver {
                name_str: driver_name,
                dtype,
                exports,
            };

            hal::register_device(&path, Box::new(ext_driver), Some((*pci_dev).clone()));
            loaded += 1;
            break;
        }
    }

    if loaded != 0 {
        crate::fs::vfs::refresh_devfs();
    }

    PROBE_COMPLETE.store(true, core::sync::atomic::Ordering::Release);
    crate::serial_verbose_println!("  KDRV: loaded {} external driver(s)", loaded);
}
