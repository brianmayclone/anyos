//! Hardware Abstraction Layer (HAL).
//!
//! Provides a unified [`Driver`] trait and a central device registry. Includes automatic
//! PCI-to-driver matching for device detection at boot, plus legacy device registration.
//!
//! PCI device-to-driver mappings are in [`super::pci_drivers`].

#[cfg(target_arch = "x86_64")]
use crate::drivers::pci::PciDevice;
use crate::sync::spinlock::Spinlock;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

// ──────────────────────────────────────────────
// Driver trait + types
// ──────────────────────────────────────────────

/// Classification of device drivers by hardware category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriverType {
    Block,
    Char,
    Network,
    Display,
    Input,
    Audio,
    Output,  // Speakers, printers, LEDs
    Sensor,  // Temperature, accelerometer, etc.
    Monitor, // Display monitors (EDID, resolution, color profile)
    Bus,
    Unknown,
}

/// Errors returned by driver operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriverError {
    NotSupported,
    NotInitialized,
    IoError,
    InvalidArgument,
    Timeout,
    DeviceBusy,
    NoDevice,
}

// ── Ioctl command ranges by device class ──

/// Display ioctl: get current mode as `width | (height << 16)`.
pub const IOCTL_DISPLAY_GET_MODE: u32 = 0x0100;
/// Display ioctl: flip the double buffer.
pub const IOCTL_DISPLAY_FLIP: u32 = 0x0101;
/// Display ioctl: returns 1 if double-buffered.
pub const IOCTL_DISPLAY_IS_DBLBUF: u32 = 0x0102;
/// Display ioctl: returns pitch in bytes.
pub const IOCTL_DISPLAY_GET_PITCH: u32 = 0x0103;
/// Display ioctl: set mode, arg = `width | (height << 16)`.
pub const IOCTL_DISPLAY_SET_MODE: u32 = 0x0104;
/// Display ioctl: returns count of supported modes.
pub const IOCTL_DISPLAY_LIST_MODES: u32 = 0x0105;
/// Display ioctl: returns 1 if 2D acceleration is available.
pub const IOCTL_DISPLAY_HAS_ACCEL: u32 = 0x0106;
/// Display ioctl: returns 1 if hardware cursor is available.
pub const IOCTL_DISPLAY_HAS_HW_CURSOR: u32 = 0x0107;

/// Audio ioctl: get sample rate.
pub const IOCTL_AUDIO_GET_SAMPLE_RATE: u32 = 0x0200;
/// Audio ioctl: set volume level.
pub const IOCTL_AUDIO_SET_VOLUME: u32 = 0x0201;
/// Audio ioctl: get current volume level.
pub const IOCTL_AUDIO_GET_VOLUME: u32 = 0x0202;

/// Network ioctl: get MAC address.
pub const IOCTL_NET_GET_MAC: u32 = 0x0300;
/// Network ioctl: get link status.
pub const IOCTL_NET_GET_LINK: u32 = 0x0301;

/// Sensor ioctl: read sensor value.
pub const IOCTL_SENSOR_READ: u32 = 0x0400;
/// Sensor ioctl: get sensor type identifier.
pub const IOCTL_SENSOR_GET_TYPE: u32 = 0x0401;

/// Output ioctl: get output device status.
pub const IOCTL_OUTPUT_STATUS: u32 = 0x0500;
/// Output ioctl: flush output buffer.
pub const IOCTL_OUTPUT_FLUSH: u32 = 0x0501;

/// Monitor ioctl: get monitor ID.
pub const IOCTL_MONITOR_GET_ID: u32 = 0x0600;
/// Monitor ioctl: get native resolution as `width | (height << 16)`.
pub const IOCTL_MONITOR_GET_NATIVE: u32 = 0x0601;
/// Monitor ioctl: get physical size as `width_mm | (height_mm << 16)`.
pub const IOCTL_MONITOR_GET_PHYS_SIZE: u32 = 0x0602;
/// Monitor ioctl: returns 1 if valid EDID is available.
pub const IOCTL_MONITOR_HAS_EDID: u32 = 0x0603;
/// Monitor ioctl: returns number of supported display modes.
pub const IOCTL_MONITOR_MODE_COUNT: u32 = 0x0604;
/// Monitor ioctl: returns display gamma × 100 (e.g. 220 = 2.20).
pub const IOCTL_MONITOR_GET_GAMMA: u32 = 0x0605;
/// Monitor ioctl: returns color depth in bits per primary color.
pub const IOCTL_MONITOR_GET_COLOR_DEPTH: u32 = 0x0606;

/// Unified device driver interface for the HAL registry.
pub trait Driver: Send {
    /// Human-readable driver name.
    fn name(&self) -> &str;
    /// The category of this driver.
    fn driver_type(&self) -> DriverType;
    /// Initialize the driver hardware. Called once during HAL probe.
    fn init(&mut self) -> Result<(), DriverError>;
    /// Read data from the device at the given byte offset.
    fn read(&self, offset: usize, buf: &mut [u8]) -> Result<usize, DriverError>;
    /// Write data to the device at the given byte offset.
    fn write(&self, offset: usize, buf: &[u8]) -> Result<usize, DriverError>;
    /// Perform a device-specific control operation.
    fn ioctl(&mut self, cmd: u32, arg: u32) -> Result<u32, DriverError>;
}

/// A device that the kernel serves by itself. It has to appear all the same:
/// one without a driver would get a second one from the system update.
#[cfg(target_arch = "x86_64")]
pub(crate) struct Served(pub &'static str, pub DriverType);

#[cfg(target_arch = "x86_64")]
impl Driver for Served {
    fn name(&self) -> &str { self.0 }
    fn driver_type(&self) -> DriverType { self.1 }
    fn init(&mut self) -> Result<(), DriverError> { Ok(()) }
    fn read(&self, _: usize, _: &mut [u8]) -> Result<usize, DriverError> { Err(DriverError::NotSupported) }
    fn write(&self, _: usize, _: &[u8]) -> Result<usize, DriverError> { Err(DriverError::NotSupported) }
    fn ioctl(&mut self, _: u32, _: u32) -> Result<u32, DriverError> { Err(DriverError::NotSupported) }
}

// ──────────────────────────────────────────────
// HAL Device Registry
// ──────────────────────────────────────────────

struct HalDevice {
    path: String,
    driver: Box<dyn Driver>,
    #[cfg(target_arch = "x86_64")]
    pci: Option<PciDevice>,
    #[cfg(target_arch = "x86_64")]
    init_failed: bool,
}

struct HalRegistry {
    devices: Vec<HalDevice>,
    #[cfg(target_arch = "x86_64")]
    live_claims: Vec<(u8, u8, u8)>,
}

static HAL: Spinlock<Option<HalRegistry>> = Spinlock::new(None);

/// Initialize the HAL registry
pub fn init() {
    let mut hal = HAL.lock();
    *hal = Some(HalRegistry {
        devices: Vec::new(),
        #[cfg(target_arch = "x86_64")]
        live_claims: Vec::new(),
    });
    crate::serial_verbose_println!("[OK] HAL initialized");
}

/// Reserve a free PCI function without holding HAL across KDRV init or I/O.
/// Callers exclude native probe candidates, including deferred workers.
#[cfg(target_arch = "x86_64")]
pub(crate) struct LiveClaim((u8, u8, u8));

#[cfg(target_arch = "x86_64")]
impl LiveClaim {
    pub(super) fn acquire(pci: &PciDevice) -> Option<Self> {
        let key = (pci.bus, pci.device, pci.function);
        let mut hal = HAL.lock();
        let registry = hal.as_mut()?;
        if registry.live_claims.contains(&key) || registry.devices.iter().any(|d|
            d.pci.as_ref().is_some_and(|p| (p.bus, p.device, p.function) == key))
        {
            return None;
        }
        registry.live_claims.push(key);
        Some(Self(key))
    }

    /// Reserved now, or served by a driver.
    pub(crate) fn taken(pci: &PciDevice) -> bool {
        let key = (pci.bus, pci.device, pci.function);
        let hal = HAL.lock();
        hal.as_ref().is_some_and(|r| r.live_claims.contains(&key) || r.devices.iter().any(|d|
            d.pci.as_ref().is_some_and(|p| (p.bus, p.device, p.function) == key)))
    }

    pub(super) fn publish(self, driver: Box<dyn Driver>, pci: PciDevice) {
        let dtype = driver.driver_type();
        let mut hal = HAL.lock();
        let registry = hal.as_mut().expect("HAL initialized before live claim");
        let mut index = registry.devices.iter().filter(|d| d.driver.driver_type() == dtype).count();
        let path = loop {
            let path = make_device_path(dtype, index);
            if registry.devices.iter().all(|d| d.path != path) { break path; }
            index += 1;
        };
        registry.devices.push(HalDevice { path, driver, pci: Some(pci), init_failed: false });
        drop(hal);
        drop(self);
        crate::fs::vfs::refresh_devfs();
        crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
            crate::ipc::event_bus::EVT_DEVICE_ATTACHED, dtype as u32, 0, 0, 0,
        ));
    }
}

#[cfg(target_arch = "x86_64")]
impl Drop for LiveClaim {
    fn drop(&mut self) {
        if let Some(registry) = HAL.lock().as_mut() {
            registry.live_claims.retain(|key| *key != self.0);
        }
    }
}

/// Register a device with the HAL (x86 variant with PCI info).
#[cfg(target_arch = "x86_64")]
pub fn register_device(path: &str, driver: Box<dyn Driver>, pci: Option<PciDevice>) {
    register_with_status(path, driver, pci, false, false);
}

/// Register a PCI function served exclusively by a kernel worker. There is no
/// device node because userspace cannot perform independent I/O on the bus.
#[cfg(target_arch = "x86_64")]
pub fn register_pci_binding(driver: Box<dyn Driver>, pci: PciDevice) {
    register_with_status("", driver, Some(pci), false, false);
}

/// Take the driver off a function to hand the device over. The caller has
/// stopped the device before.
#[cfg(target_arch = "x86_64")]
pub(crate) fn take_pci_driver(pci: &PciDevice) -> Option<Box<dyn Driver>> {
    let mut hal = HAL.lock();
    let devices = &mut hal.as_mut()?.devices;
    let index = devices.iter().position(|d| {
        d.pci.as_ref().is_some_and(|b| {
            (b.bus, b.device, b.function) == (pci.bus, pci.device, pci.function)
        })
    })?;
    Some(devices.remove(index).driver)
}
/// Name and place of every driver in use
#[cfg(target_arch = "x86_64")]
pub(crate) fn drivers() -> Vec<(String, Option<(u8, u8, u8)>)> {
    let hal = HAL.lock();
    hal.as_ref().map_or_else(Vec::new, |r| {
        r.devices
            .iter()
            .map(|d| (d.driver.name().into(), d.pci.as_ref().map(|p| (p.bus, p.device, p.function))))
            .collect()
    })
}
/// Name of the driver that serves a function
#[cfg(target_arch = "x86_64")]
pub(crate) fn pci_driver_name(pci: &PciDevice) -> Option<String> {
    let hal = HAL.lock();
    let device = hal.as_ref()?.devices.iter().find(|d| {
        d.pci.as_ref().is_some_and(|b| {
            (b.bus, b.device, b.function) == (pci.bus, pci.device, pci.function)
        })
    })?;
    Some(device.driver.name().into())
}

/// Remove a worker-owned PCI binding after the worker stops serving it.
#[cfg(target_arch = "x86_64")]
pub fn unregister_pci_binding(pci: &PciDevice) {
    unregister_pci(pci, |d| d.path.is_empty());
}

/// A controller enumerated at boot may have a DevFS path.
#[cfg(target_arch = "x86_64")]
pub(crate) fn unregister_pci_bus(pci: &PciDevice) {
    unregister_pci(pci, |d| matches!(d.driver.driver_type(), DriverType::Bus));
}

#[cfg(target_arch = "x86_64")]
fn unregister_pci(pci: &PciDevice, matches: impl Fn(&HalDevice) -> bool) {
    let removed = {
        let mut hal = HAL.lock();
        hal.as_mut().and_then(|registry| {
            let index = registry.devices.iter().position(|device| {
                matches(device) && device.pci.as_ref().is_some_and(|bound| {
                    (bound.bus, bound.device, bound.function, bound.vendor_id, bound.device_id)
                        == (pci.bus, pci.device, pci.function, pci.vendor_id, pci.device_id)
                })
            })?;
            Some(registry.devices.remove(index))
        })
    };
    if let Some(device) = removed {
        if !device.path.is_empty() {
            crate::fs::vfs::refresh_devfs();
        }
        crate::serial_verbose_println!(
            "  HAL: unregistered PCI {:02x}:{:02x}.{} ({})",
            pci.bus, pci.device, pci.function, device.driver.name()
        );
        crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
            crate::ipc::event_bus::EVT_DEVICE_DETACHED,
            device.driver.driver_type() as u32,
            0,
            0,
            0,
        ));
    }
}

#[cfg(target_arch = "x86_64")]
fn register_with_status(path: &str, driver: Box<dyn Driver>, pci: Option<PciDevice>, init_failed: bool, hotplug: bool) {
    let driver_type = driver.driver_type() as u32;
    let mut hal = HAL.lock();
    if let Some(registry) = hal.as_mut() {
        if path.is_empty() {
            if let Some(pci) = &pci {
                crate::serial_verbose_println!("  HAL: registered PCI {:02x}:{:02x}.{} ({})",
                    pci.bus, pci.device, pci.function, driver.name());
            }
        } else {
            crate::serial_verbose_println!("  HAL: registered {} ({})", path, driver.name());
        }
        registry.devices.push(HalDevice {
            path: String::from(path),
            driver,
            pci,
            init_failed,
        });
    }
    drop(hal);
    if hotplug {
        crate::fs::vfs::refresh_devfs();
    }

    crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
        crate::ipc::event_bus::EVT_DEVICE_ATTACHED,
        driver_type,
        0,
        0,
        0,
    ));
}

/// Register a device with the HAL (ARM64 variant without PCI info).
#[cfg(target_arch = "aarch64")]
pub fn register_device(path: &str, driver: Box<dyn Driver>, _pci: Option<u64>) {
    let driver_type = driver.driver_type() as u32;
    let mut hal = HAL.lock();
    if let Some(registry) = hal.as_mut() {
        crate::serial_verbose_println!("  HAL: registered {} ({})", path, driver.name());
        registry.devices.push(HalDevice {
            path: String::from(path),
            driver,
        });
    }
    drop(hal);

    crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
        crate::ipc::event_bus::EVT_DEVICE_ATTACHED,
        driver_type,
        0,
        0,
        0,
    ));
}

/// Publish a newly connected device before notifying its consumers.
pub(crate) fn register_hotplug_device(path: &str, driver: Box<dyn Driver>) {
    #[cfg(target_arch = "x86_64")]
    register_with_status(path, driver, None, false, true);
    #[cfg(target_arch = "aarch64")]
    register_device(path, driver, None);
}

/// Publish the driver of a PCI function that was plugged in.
#[cfg(target_arch = "x86_64")]
pub(crate) fn register_hotplug_pci(mut driver: Box<dyn Driver>, pci: PciDevice) {
    let kind = driver.driver_type();
    let path = {
        let hal = HAL.lock();
        let used = |path: &str| hal.as_ref().is_some_and(|r| r.devices.iter().any(|d| d.path == path));
        (0..).map(|i| make_device_path(kind, i)).find(|p| !used(p)).unwrap()
    };
    let failed = driver.init().is_err();
    register_with_status(&path, driver, Some(pci), failed, true);
}

/// Retire the exact character node without holding HAL across driver
/// destruction or event delivery. Worker-only PCI bindings have no path.
pub(crate) fn unregister_char_device(path: &str) {
    if path.is_empty() { return; }
    let removed = {
        let mut hal = HAL.lock();
        hal.as_mut().and_then(|registry| {
            let index = registry.devices.iter().position(|device| {
                device.path == path && matches!(device.driver.driver_type(), DriverType::Char)
            })?;
            Some(registry.devices.remove(index))
        })
    };
    if removed.is_some() {
        #[cfg(target_arch = "x86_64")]
        crate::fs::vfs::refresh_devfs();
        crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
            crate::ipc::event_bus::EVT_DEVICE_DETACHED, DriverType::Char as u32, 0, 0, 0,
        ));
    }
}

/// Read from a device by path
pub fn device_read(path: &str, offset: usize, buf: &mut [u8]) -> Result<usize, DriverError> {
    let hal = HAL.lock();
    if let Some(registry) = hal.as_ref() {
        if let Some(dev) = registry.devices.iter().find(|d| d.path == path) {
            return dev.driver.read(offset, buf);
        }
    }
    Err(DriverError::NoDevice)
}

/// Write to a device by path
pub fn device_write(path: &str, offset: usize, buf: &[u8]) -> Result<usize, DriverError> {
    let hal = HAL.lock();
    if let Some(registry) = hal.as_ref() {
        if let Some(dev) = registry.devices.iter().find(|d| d.path == path) {
            return dev.driver.write(offset, buf);
        }
    }
    Err(DriverError::NoDevice)
}

/// Send ioctl to a device by path
pub fn device_ioctl(path: &str, cmd: u32, arg: u32) -> Result<u32, DriverError> {
    let mut hal = HAL.lock();
    if let Some(registry) = hal.as_mut() {
        if let Some(dev) = registry.devices.iter_mut().find(|d| d.path == path) {
            return dev.driver.ioctl(cmd, arg);
        }
    }
    Err(DriverError::NoDevice)
}

/// Send ioctl to the first device matching a given DriverType.
pub fn device_ioctl_by_type(dtype: DriverType, cmd: u32, arg: u32) -> Result<u32, DriverError> {
    let mut hal = HAL.lock();
    if let Some(registry) = hal.as_mut() {
        if let Some(dev) = registry
            .devices
            .iter_mut()
            .find(|d| d.driver.driver_type() == dtype)
        {
            return dev.driver.ioctl(cmd, arg);
        }
    }
    Err(DriverError::NoDevice)
}

/// List all registered device paths
pub fn list_devices() -> Vec<(String, String, DriverType)> {
    let hal = HAL.lock();
    let mut result = Vec::new();
    if let Some(registry) = hal.as_ref() {
        for dev in registry.devices.iter().filter(|dev| !dev.path.is_empty()) {
            result.push((
                dev.path.clone(),
                String::from(dev.driver.name()),
                dev.driver.driver_type(),
            ));
        }
    }
    result
}

/// Count devices of a given type
pub fn count_by_type(dtype: DriverType) -> usize {
    let hal = HAL.lock();
    if let Some(registry) = hal.as_ref() {
        registry
            .devices
            .iter()
            .filter(|d| d.driver.driver_type() == dtype)
            .count()
    } else {
        0
    }
}

/// One sanitized row per enumerated function. Match HAL registrations by
/// bus address, never by product ID. Do not copy BARs, pointers or DMA data.
#[cfg(target_arch = "x86_64")]
pub fn pci_inventory(devices: &[PciDevice], extended: bool) -> Vec<u8> {
    let stride = if extended { 88 } else { 80 };
    let mut out = alloc::vec![0; devices.len() * stride];
    // The driver of the firmware's picture may be registered for that card as well.
    let desktop = crate::drivers::gpu::picture::driver();
    let module = |card| desktop.as_ref().filter(|(at, _)| *at == card).map(|(_, name)| name.as_str());
    for (dev, row) in devices.iter().zip(out.chunks_exact_mut(stride)) {
        row[..3].copy_from_slice(&[dev.bus, dev.device, dev.function]);
        let place = (dev.bus, dev.device, dev.function);
        let served = super::pci_served::without_driver(dev.vendor_id, [dev.class_code, dev.subclass], place);
        row[3] = if served { 0 } else { 2 };
        row[4..6].copy_from_slice(&dev.vendor_id.to_le_bytes());
        row[6..8].copy_from_slice(&dev.device_id.to_le_bytes());
        row[8..12].copy_from_slice(&[dev.class_code, dev.subclass, dev.prog_if, dev.revision_id]);
        // Loaded modules, for example for graphics, do not register devices.
        #[cfg(target_arch = "x86_64")]
        if row[3] == 2 {
            if let Some(runs) = crate::drivers::gpu::picture::module_runs(dev) {
                row[3] = if runs { 1 } else { 3 };
                let name = module(place).unwrap_or("Driver module").as_bytes();
                let n = name.len().min(35);
                row[12..12 + n].copy_from_slice(&name[..n]);
            } else if crate::drivers::module::own::serves((dev.bus, dev.device, dev.function)) {
                row[3] = 1;
                row[12..25].copy_from_slice(b"Driver module");
            }
        }
        if extended {
            row[80..83].copy_from_slice(&[dev.header_type, dev.interrupt_pin, dev.interrupt_line]);
            if let Some([vendor, device]) = dev.subsystem {
                row[83] = 1;
                row[84..86].copy_from_slice(&vendor.to_le_bytes());
                row[86..88].copy_from_slice(&device.to_le_bytes());
            }
            if crate::drivers::gpu::firmware::lost((dev.bus, dev.device, dev.function)) {
                row[83] |= 2;
            }
        }
    }
    let hal = HAL.lock();
    if let Some(registry) = hal.as_ref() {
        for entry in &registry.devices {
            let Some(pci) = &entry.pci else { continue };
            // scan_all enumerates buses, slots and functions in ascending order.
            let key = (pci.bus, pci.device, pci.function);
            let Ok(i) = devices.binary_search_by_key(&key, |d| (d.bus, d.device, d.function))
                else { continue };
            if (devices[i].vendor_id, devices[i].device_id) != (pci.vendor_id, pci.device_id) {
                continue;
            }
            let row = &mut out[i * stride..][..80];
            let module = module(key);
            row[3] = if entry.init_failed && module.is_none() { 3 } else { 1 };
            row[12..].fill(0);
            let name = module.unwrap_or(entry.driver.name()).as_bytes();
            let n = name.len().min(35);
            row[12..12 + n].copy_from_slice(&name[..n]);
            let path = entry.path.as_bytes();
            let n = path.len().min(31);
            row[48..48 + n].copy_from_slice(&path[..n]);
        }
    }
    out
}

/// A module shows the desktop on a card that has a driver of the kernel too.
#[cfg(all(feature = "kunit", target_arch = "x86_64"))]
pub(crate) fn test_card_of_a_module(ctx: &mut crate::kunit::TestContext) {
    use crate::drivers::gpu::picture;
    let name = "Intel firmware display";
    let (vendor_id, device_id) = (0x8086, 0x9b41);
    let pci = PciDevice {
        bus: 255, device: 2, function: 0, vendor_id, device_id, subsystem: None, class_code: 3, subclass: 0,
        prog_if: 0, revision_id: 2, header_type: 0, interrupt_line: 0, interrupt_pin: 0, bars: [0; 6],
    };
    register_pci_binding(Box::new(Served(name, DriverType::Display)), pci.clone());
    let listed = || {
        let row = pci_inventory(core::slice::from_ref(&pci), false);
        (row[3], row[12..].starts_with(name.as_bytes()), row[48..].to_vec())
    };
    let before = listed();
    let shown = picture::test_show(Some((pci.bus, pci.device, pci.function)));
    let during = listed();
    picture::test_show(shown);
    unregister_pci_binding(&pci);
    ctx.expect_true(before.0 == 1 && before.1, "the driver of the kernel");
    ctx.expect_true(during.0 == 1 && !during.1, "the module instead");
    ctx.expect_true(before.2 == during.2, "the path stays");
}

/// Return all PCI devices that already have bound drivers.
#[cfg(target_arch = "x86_64")]
pub fn bound_pci_devices() -> Vec<PciDevice> {
    let hal = HAL.lock();
    let mut result = Vec::new();
    if let Some(registry) = hal.as_ref() {
        for dev in &registry.devices {
            if let Some(ref pci) = dev.pci {
                result.push(pci.clone());
            }
        }
    }
    result
}

/// Print all registered devices to serial
pub fn print_devices() {
    let devices = list_devices();
    crate::serial_verbose_println!("  HAL: {} device(s) registered:", devices.len());
    for (path, name, dtype) in &devices {
        crate::serial_verbose_println!("    {} - {} ({:?})", path, name, dtype);
    }
}

// ──────────────────────────────────────────────
// Device path generation
// ──────────────────────────────────────────────

/// Auto-generate a device path from driver type and index.
pub fn make_device_path(dtype: DriverType, index: usize) -> String {
    let prefix = match dtype {
        DriverType::Block => "/dev/blk",
        DriverType::Network => "/dev/net",
        DriverType::Display => "/dev/fb",
        DriverType::Audio => "/dev/audio",
        DriverType::Char => "/dev/char",
        DriverType::Bus => "/dev/bus",
        DriverType::Input => "/dev/input",
        DriverType::Output => "/dev/output",
        DriverType::Sensor => "/dev/sensor",
        DriverType::Monitor => "/dev/monitor",
        DriverType::Unknown => "/dev/misc",
    };
    let mut path = String::from(prefix);
    if index < 10 {
        path.push((b'0' + index as u8) as char);
    } else {
        path.push((b'0' + (index / 10) as u8) as char);
        path.push((b'0' + (index % 10) as u8) as char);
    }
    path
}

// ──────────────────────────────────────────────
// PCI probe (delegates to pci_drivers table)
// ──────────────────────────────────────────────

/// Probe all PCI devices and bind matching drivers.
/// Skips bridges (class 0x06) since they don't need a user-facing driver.
#[cfg(target_arch = "x86_64")]
pub fn probe_and_bind_all() {
    use crate::drivers::pci_drivers::{matches_pci, PCI_DRIVER_TABLE};

    let pci_devices = crate::drivers::pci::devices();
    let mut bound = 0u32;
    let mut type_counters = [0usize; 11]; // indexed by DriverType discriminant (11 variants)

    crate::serial_verbose_println!(
        "  HAL: Probing {} PCI device(s) for drivers...",
        pci_devices.len()
    );

    for pci_dev in &pci_devices {
        // Skip bridges — they don't need a user-facing driver
        if pci_dev.class_code == 0x06 {
            continue;
        }

        // Find best matching driver entry (highest specificity wins)
        let mut best: Option<&crate::drivers::pci_drivers::PciDriverEntry> = None;
        for entry in PCI_DRIVER_TABLE {
            if matches_pci(&entry.match_rule, pci_dev) {
                if best.is_none() || entry.specificity > best.unwrap().specificity {
                    best = Some(entry);
                }
            }
        }

        if let Some(entry) = best {
            #[cfg(target_arch = "x86_64")]
            crate::drivers::rsod::probe(&"PCI driver", pci_dev.vendor_id, pci_dev.device_id);
            crate::serial_println!("  HAL: probing {:02x}:{:02x}.{} ({:04x}:{:04x} class {:02x}:{:02x}) -> driver match",
                pci_dev.bus, pci_dev.device, pci_dev.function,
                pci_dev.vendor_id, pci_dev.device_id,
                pci_dev.class_code, pci_dev.subclass);
            if let Some(mut driver) = (entry.factory)(pci_dev) {
                let dtype = driver.driver_type();
                let type_idx = dtype as usize;
                let dev_index = type_counters[type_idx];
                type_counters[type_idx] += 1;

                let path = make_device_path(dtype, dev_index);

                // Initialize the driver
                let init = driver.init();
                if let Err(e) = init {
                    crate::serial_verbose_println!(
                        "  HAL: WARN - driver '{}' init failed: {:?}",
                        driver.name(),
                        e
                    );
                }

                register_with_status(&path, driver, Some(pci_dev.clone()), init.is_err(), false);
                bound += 1;
            }
        } else {
            crate::debug_println!(
                "  HAL: no driver for PCI {:02x}:{:02x}.{} ({:04x}:{:04x} class {:02x}:{:02x})",
                pci_dev.bus,
                pci_dev.device,
                pci_dev.function,
                pci_dev.vendor_id,
                pci_dev.device_id,
                pci_dev.class_code,
                pci_dev.subclass
            );
        }
    }

    crate::serial_verbose_println!("  HAL: Bound {} PCI driver(s)", bound);
}

// ──────────────────────────────────────────────
// Legacy (non-PCI) device drivers
// ──────────────────────────────────────────────

struct Ps2KeyboardDriver;

impl Driver for Ps2KeyboardDriver {
    fn name(&self) -> &str {
        "PS/2 Keyboard"
    }
    fn driver_type(&self) -> DriverType {
        DriverType::Input
    }
    fn init(&mut self) -> Result<(), DriverError> {
        Ok(())
    }
    fn read(&self, _offset: usize, _buf: &mut [u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported)
    }
    fn write(&self, _offset: usize, _buf: &[u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported)
    }
    fn ioctl(&mut self, _cmd: u32, _arg: u32) -> Result<u32, DriverError> {
        Err(DriverError::NotSupported)
    }
}

struct Ps2MouseDriver;

impl Driver for Ps2MouseDriver {
    fn name(&self) -> &str {
        "PS/2 Mouse"
    }
    fn driver_type(&self) -> DriverType {
        DriverType::Input
    }
    fn init(&mut self) -> Result<(), DriverError> {
        Ok(())
    }
    fn read(&self, _offset: usize, _buf: &mut [u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported)
    }
    fn write(&self, _offset: usize, _buf: &[u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported)
    }
    fn ioctl(&mut self, _cmd: u32, _arg: u32) -> Result<u32, DriverError> {
        Err(DriverError::NotSupported)
    }
}

struct SerialDriver;

impl Driver for SerialDriver {
    fn name(&self) -> &str {
        "Serial Port (COM1)"
    }
    fn driver_type(&self) -> DriverType {
        DriverType::Char
    }
    fn init(&mut self) -> Result<(), DriverError> {
        Ok(())
    }
    fn read(&self, _offset: usize, _buf: &mut [u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported)
    }
    fn write(&self, _offset: usize, buf: &[u8]) -> Result<usize, DriverError> {
        crate::drivers::serial::write_bytes(buf);
        Ok(buf.len())
    }
    fn ioctl(&mut self, _cmd: u32, _arg: u32) -> Result<u32, DriverError> {
        Err(DriverError::NotSupported)
    }
}

/// ATAPI CD-ROM/DVD-ROM driver wrapper (x86-only).
#[cfg(target_arch = "x86_64")]
struct AtapiDriver;

#[cfg(target_arch = "x86_64")]
impl Driver for AtapiDriver {
    fn name(&self) -> &str {
        "ATAPI CD/DVD-ROM"
    }
    fn driver_type(&self) -> DriverType {
        DriverType::Block
    }
    fn init(&mut self) -> Result<(), DriverError> {
        Ok(())
    }
    fn read(&self, offset: usize, buf: &mut [u8]) -> Result<usize, DriverError> {
        let lba = offset / 2048;
        let blocks = (buf.len() + 2047) / 2048;
        if crate::drivers::storage::atapi::read_sectors(lba as u32, blocks as u32, buf) {
            Ok(blocks * 2048)
        } else {
            Err(DriverError::IoError)
        }
    }
    fn write(&self, _offset: usize, _buf: &[u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported) // Read-only
    }
    fn ioctl(&mut self, _cmd: u32, _arg: u32) -> Result<u32, DriverError> {
        Err(DriverError::NotSupported)
    }
}

/// Register legacy (non-PCI) devices that are always present on x86.
#[cfg(target_arch = "x86_64")]
pub fn register_legacy_devices() {
    register_device("/dev/kbd", Box::new(Ps2KeyboardDriver), None);
    register_device("/dev/mouse", Box::new(Ps2MouseDriver), None);
    register_device("/dev/ttyS0", Box::new(SerialDriver), None);

    // Register ATAPI CD/DVD-ROM if detected
    if crate::drivers::storage::atapi::is_present() {
        register_device("/dev/cdrom0", Box::new(AtapiDriver), None);
    }
}

/// Register legacy devices on ARM64.
#[cfg(target_arch = "aarch64")]
pub fn register_legacy_devices() {
    register_device("/dev/ttyS0", Box::new(SerialDriver), None);
}
