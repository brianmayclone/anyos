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
pub use abi::{DriverExports, KernelDriverApi, PciDeviceC, KDRV_ABI_VERSION};

/// Virtual address range for loaded external drivers: 0xFFFF_FFFF_B000_0000 — BFE0_0000
const KDRV_LOAD_BASE: u64 = 0xFFFF_FFFF_B000_0000;
const KDRV_LOAD_END: u64 = 0xFFFF_FFFF_BFE0_0000;
const PAGE_SIZE: u64 = image::PAGE as u64;

/// Next available virtual address for KDRV loading.
static NEXT_KDRV_VA: crate::sync::spinlock::Spinlock<u64> =
    crate::sync::spinlock::Spinlock::new(KDRV_LOAD_BASE);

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
static KERNEL_API: KernelDriverApi = KernelDriverApi {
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

/// Match rule parsed from a driver's Info.conf.
enum DriverMatchRule {
    /// Match specific vendor:device ID pair.
    VendorDevice { vendor: u16, device: u16 },
    /// Match PCI class:subclass.
    Class { class: u8, subclass: u8 },
}

/// Parsed driver bundle info.
struct DriverBundleInfo {
    exec: String,
    driver_type_str: String,
    match_rules: Vec<DriverMatchRule>,
}

/// Parse a driver's Info.conf from a .ddv bundle path.
fn parse_driver_info_conf(bundle_path: &str) -> Option<DriverBundleInfo> {
    let conf_path = alloc::format!("{}/Info.conf", bundle_path);
    let data = crate::fs::vfs::read_file_to_vec(&conf_path).ok()?;
    let text = core::str::from_utf8(&data).ok()?;

    let mut exec: Option<String> = None;
    let mut dtype = String::new();
    let mut matches = Vec::new();

    for line in text.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(idx) = line.find('=') {
            let key = line[..idx].trim();
            let val = line[idx + 1..].trim();
            if val.is_empty() {
                continue;
            }

            match key {
                "exec" => exec = Some(String::from(val)),
                "type" => dtype = String::from(val),
                "match" => {
                    // Format: "VVVV:DDDD" (vendor:device in hex)
                    if let Some(colon) = val.find(':') {
                        let vendor = u16::from_str_radix(&val[..colon], 16).ok();
                        let device = u16::from_str_radix(&val[colon + 1..], 16).ok();
                        if let (Some(v), Some(d)) = (vendor, device) {
                            matches.push(DriverMatchRule::VendorDevice {
                                vendor: v,
                                device: d,
                            });
                        }
                    }
                }
                "match_class" => {
                    // Format: "CC:SS" (class:subclass in hex)
                    if let Some(colon) = val.find(':') {
                        let class = u8::from_str_radix(&val[..colon], 16).ok();
                        let subclass = u8::from_str_radix(&val[colon + 1..], 16).ok();
                        if let (Some(c), Some(s)) = (class, subclass) {
                            matches.push(DriverMatchRule::Class {
                                class: c,
                                subclass: s,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let exec_name = exec?;

    // Security: exec must be a plain filename — no path separators or ".."
    if exec_name.contains('/') || exec_name.contains("..") {
        crate::serial_verbose_println!(
            "  KDRV: SECURITY - rejected exec '{}' in {} (path traversal)",
            exec_name,
            bundle_path
        );
        return None;
    }

    if matches.is_empty() {
        return None; // No match rules → can't bind
    }

    Some(DriverBundleInfo {
        exec: exec_name,
        driver_type_str: dtype,
        match_rules: matches,
    })
}

/// Check if a PCI device matches any of the driver's match rules.
fn matches_pci_device(rules: &[DriverMatchRule], dev: &PciDevice) -> bool {
    rules.iter().any(|rule| match rule {
        DriverMatchRule::VendorDevice { vendor, device } => {
            dev.vendor_id == *vendor && dev.device_id == *device
        }
        DriverMatchRule::Class { class, subclass } => {
            dev.class_code == *class && dev.subclass == *subclass
        }
    })
}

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

/// During the single-threaded boot scan, release all frames on an allocation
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
        for (page, frame) in self.frames.drain(..).enumerate() {
            virtual_mem::unmap_page(VirtAddr::new(self.base + page as u64 * PAGE_SIZE));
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
    exec: &str,
    dev: &PciDevice,
) -> Result<(DriverExports, String), &'static str> {
    use crate::memory::{address::VirtAddr, physical, physmap, virtual_mem};
    let path = alloc::format!("{}/{}", bundle, exec);
    let mut data = crate::fs::vfs::read_file_to_vec(&path).map_err(|_| "read failed")?;
    let mut next = NEXT_KDRV_VA.lock();
    let base = *next;
    let layout = image::prepare(&mut data, base, KDRV_LOAD_END)?;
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
        None => String::from(exec),
    };
    crate::serial_verbose_println!(
        "  KDRV: mapped {} at {:#x} ({} pages)",
        path,
        base,
        layout.pages
    );
    let ret = (exports.init)(&KERNEL_API, &PciDeviceC::from(dev));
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

// Only publish devices with no matching driver after the boot probe.
// A failed driver init is a different problem. Never expose BARs, IRQs,
// serials or a kernel pointer through this advisory interface.
static MISSING: crate::sync::spinlock::Spinlock<Vec<[u8; 8]>> =
    crate::sync::spinlock::Spinlock::new(Vec::new());

pub fn missing_pci_devices() -> Vec<[u8; 8]> {
    MISSING.lock().clone()
}

/// Probe `/System/Drivers/` for .ddv bundles and load only those whose
/// match rules correspond to PCI devices that are NOT already bound by
/// the built-in HAL driver table.
///
/// Called from main.rs after filesystem init (Phase 7e) and after
/// built-in HAL probe (Phase 7d).
pub fn probe_external_drivers() {
    // Collect PCI devices already bound by built-in drivers
    let bound_devices = hal::bound_pci_devices();

    // All PCI devices on the system
    let all_pci = crate::drivers::pci::devices();

    // Filter to unbound devices (excluding bridges)
    let unbound: Vec<&PciDevice> = all_pci
        .iter()
        .filter(|d| d.class_code != 0x06)
        .filter(|d| {
            !bound_devices
                .iter()
                .any(|b| b.bus == d.bus && b.device == d.device && b.function == d.function)
        })
        .collect();

    use crate::drivers::pci_drivers::{matches_pci, PCI_DRIVER_TABLE};
    let mut missing: Vec<_> = unbound
        .iter()
        .copied()
        .filter(|dev| {
            !PCI_DRIVER_TABLE
                .iter()
                .any(|entry| matches_pci(&entry.match_rule, dev))
        })
        .collect();
    if unbound.is_empty() {
        MISSING.lock().clear();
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

    let mut bound = alloc::vec![false; unbound.len()];
    let mut loaded = 0u32;

    for category in &categories {
        let dir_path = alloc::format!("/System/Drivers/{}", category);

        // Read directory listing via kernel VFS
        let entries = match crate::fs::vfs::read_dir(&dir_path) {
            Ok(e) => e,
            Err(_) => continue,
        };

        for entry in &entries {
            // Only process .ddv bundles (directories)
            if entry.file_type != crate::fs::file::FileType::Directory
                || !entry.name.ends_with(".ddv")
            {
                continue;
            }

            let name = &entry.name;
            let bundle_path = alloc::format!("{}/{}", dir_path, name);

            // Parse driver Info.conf
            let info = match parse_driver_info_conf(&bundle_path) {
                Some(i) => i,
                None => continue,
            };

            // Account for every match, even if the bundle fails to load
            // or only initializes one of several identical devices.
            missing.retain(|d| !matches_pci_device(&info.match_rules, d));
            // Find matching unbound PCI device(s)
            for (index, pci_dev) in unbound.iter().enumerate() {
                if bound[index] || !matches_pci_device(&info.match_rules, pci_dev) {
                    continue;
                }

                crate::serial_verbose_println!(
                    "  KDRV: matched {} for PCI {:04x}:{:04x}",
                    name,
                    pci_dev.vendor_id,
                    pci_dev.device_id
                );

                let (exports, driver_name) = match load_kdrv(&bundle_path, &info.exec, pci_dev) {
                    Ok(driver) => driver,
                    Err(error) => {
                        crate::serial_verbose_println!("  KDRV: {}: {}", name, error);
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
                bound[index] = true;
            }
        }
    }

    if loaded != 0 {
        crate::fs::vfs::refresh_devfs();
    }

    let mut records = Vec::new();
    for dev in missing {
        let [v0, v1] = dev.vendor_id.to_le_bytes();
        let [d0, d1] = dev.device_id.to_le_bytes();
        let key = [
            v0,
            v1,
            d0,
            d1,
            dev.class_code,
            dev.subclass,
            dev.prog_if,
            dev.revision_id,
        ];
        if !records.contains(&key) {
            records.push(key);
        }
    }
    *MISSING.lock() = records;
    crate::serial_verbose_println!("  KDRV: loaded {} external driver(s)", loaded);
}
