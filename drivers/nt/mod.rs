// SPDX-License-Identifier: MIT
//! Unmodified Windows kernel drivers. See docs/windows-drivers.md.
//!
//! A package is a folder below `/System/Drivers/nt` with the driver and a
//! `driver.conf`. A driver only gets a device that nothing else claims.
mod cng;
mod context;
mod cx;
mod image;
mod interrupt;
mod kernel;
mod library;
mod memory;
mod ndis;
mod objects;
mod storport;
mod system;
mod trace;
mod wdf;
mod wdfio;
mod wdi;
mod wdinic;

pub(crate) use context::{intercept, uses_fpu};
pub(crate) use memory::tick;
pub(crate) use storport::flush;

use crate::{
    drivers::{
        hal::{self, Driver, DriverError, DriverType},
        network::dma_domain::Remappers,
        pci::{self, PciDevice},
    },
    fs::vfs,
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{boxed::Box, string::String, vec::Vec};

const FOLDER: &str = "/System/Drivers/nt";

#[derive(Clone)]
struct Package {
    service: String,
    path: String,
    class: String,
    ids: Vec<(u16, u16)>,
    /// Parameters of the driver as text
    values: Vec<(String, String)>,
    /// Chosen over the built-in driver
    replace: bool,
    /// Detail of the driver's trace messages, zero for none
    trace: u8,
}

fn parse(folder: &str, text: &str) -> Option<Package> {
    let mut package = Package {
        service: String::new(),
        path: String::new(),
        class: String::new(),
        ids: Vec::new(),
        values: Vec::new(),
        replace: false,
        trace: 0,
    };
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let (key, value) = line.split_once('=')?;
        let value = value.trim();
        match key.trim() {
            "service" => package.service = value.into(),
            // A plain file name in the package folder
            "image" if !value.contains(['/', '\\']) && value != ".." => {
                package.path = alloc::format!("{}/{}", folder, value)
            }
            "class" => package.class = value.into(),
            "replace" => package.replace = value == "yes",
            "trace" => package.trace = value.parse().ok()?,
            "value" => {
                let (name, number) = value.split_once(':')?;
                package.values.push((name.into(), number.into()));
            }
            "match" => {
                let (vendor, device) = value.split_once(':')?;
                package.ids.push((
                    u16::from_str_radix(vendor, 16).ok()?,
                    u16::from_str_radix(device, 16).ok()?,
                ));
            }
            _ => return None,
        }
    }
    let complete = !package.service.is_empty() && !package.path.is_empty() && !package.ids.is_empty();
    complete.then_some(package)
}

struct Bound(String);
impl Driver for Bound {
    fn name(&self) -> &str {
        &self.0
    }
    fn driver_type(&self) -> DriverType {
        DriverType::Block
    }
    fn init(&mut self) -> Result<(), DriverError> {
        Ok(())
    }
    fn read(&self, _: usize, _: &mut [u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported)
    }
    fn write(&self, _: usize, _: &[u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported)
    }
    fn ioctl(&mut self, _: u32, _: u32) -> Result<u32, DriverError> {
        Err(DriverError::NotSupported)
    }
}

/// For the built-in Wi-Fi driver, in case it has to take over
static UNITS: Spinlock<Option<Remappers<'static>>> = Spinlock::new(None);
static JOBS: Spinlock<Vec<(Package, PciDevice)>> = Spinlock::new(Vec::new());

/// Called once after the system volume is mounted, before any process runs.
pub(crate) fn start(acpi: Option<&crate::arch::x86::acpi::AcpiInfo>) {
    if !memory::prepare() {
        crate::serial_println!("NT driver: address space unavailable");
        return;
    }
    let Ok(entries) = vfs::read_dir(FOLDER) else { return };
    // Drivers get physical addresses for their devices.
    let units = Remappers::new(acpi);
    if !units.as_ref().is_some_and(|u| u.idle()) {
        crate::serial_println!("NT driver: DMA remapping is active or unknown, none started");
        let units = units.map(Remappers::into_owned);
        if let Some(p) = pci::devices().iter().find(|p| p.class_code == 2 && claims(p)) {
            crate::drivers::network::wlan::resume(p, units);
        }
        return;
    }
    drop(entries);
    *UNITS.lock() = units.map(Remappers::into_owned);
    let packages = packages();
    let bound = hal::bound_pci_devices();
    for p in pci::devices() {
        let taken = bound
            .iter()
            .any(|b| (b.bus, b.device, b.function) == (p.bus, p.device, p.function));
        let found = packages.iter().find(|k| k.ids.contains(&(p.vendor_id, p.device_id)));
        let Some(package) = found else { continue };
        if taken || crate::drivers::pci_drivers::has_exact_driver(&p) {
            if !package.replace || !take_over(package, &p) {
                continue;
            }
        }
        hal::register_pci_binding(Box::new(Bound(alloc::format!("Windows: {}", package.service))), p.clone());
        JOBS.lock().push((package.clone(), p.clone()));
        if scheduler::spawn_worker(worker, 60, "nt_driver") == 0 {
            JOBS.lock().pop();
            hal::unregister_pci_binding(&p);
        }
    }
}
fn packages() -> Vec<Package> {
    let Ok(entries) = vfs::read_dir(FOLDER) else { return Vec::new() };
    let mut packages: Vec<Package> = entries
        .iter()
        .filter_map(|e| {
            let folder = alloc::format!("{}/{}", FOLDER, e.name);
            let text = vfs::read_file_to_vec(&alloc::format!("{}/driver.conf", folder)).ok()?;
            parse(&folder, core::str::from_utf8(&text).ok()?)
        })
        .collect();
    packages.sort_by(|a, b| a.service.cmp(&b.service));
    packages
}
/// A package replaces the built-in driver of this device.
pub(crate) fn claims(p: &PciDevice) -> bool {
    packages().iter().any(|k| k.replace && k.ids.contains(&(p.vendor_id, p.device_id)))
}

/// Stop the built-in driver. Its class has to support that.
fn take_over(package: &Package, p: &PciDevice) -> bool {
    let name = hal::pci_driver_name(p);
    let stopped = package.class == "ndis"
        && name.is_some_and(|n| crate::drivers::network::retire_wired(&n));
    if stopped {
        drop(hal::take_pci_driver(p));
    } else {
        crate::serial_println!("NT driver {}: built-in driver stays", package.service);
    }
    stopped
}
/// Give the device back to its built-in driver after a failure.
static RETURNED: Spinlock<Vec<PciDevice>> = Spinlock::new(Vec::new());
extern "C" fn restore() {
    let device = RETURNED.lock().pop();
    if let Some(p) = device {
        if let Some(driver) = crate::drivers::pci_drivers::probe_exact(&p) {
            crate::serial_println!("NT driver: {} serves its device again", driver.name());
            hal::register_device("/dev/net0", driver, Some(p));
        }
    }
    scheduler::exit_current(0);
}

struct Running {
    folder: String,
    thread: u32,
    domain: Option<&'static context::Domain>,
    device: PciDevice,
    replaced: bool,
}
static RUNNING: Spinlock<Vec<Running>> = Spinlock::new(Vec::new());
/// Package folder of the driver on this thread
fn folder() -> Option<String> {
    let own = context::domain()?;
    let running = RUNNING.lock();
    let found = running.iter().find(|r| r.domain.is_some_and(|d| core::ptr::eq(d, own)));
    found.map(|r| r.folder.clone())
}
/// Take the device of this driver thread out of service.
fn release() {
    let tid = scheduler::current_tid();
    let device = {
        let mut running = RUNNING.lock();
        let own = context::domain();
        let index = running.iter().position(|r| {
            r.thread == tid
                || matches!((r.domain, own), (Some(a), Some(b)) if core::ptr::eq(a, b))
        });
        index.map(|i| running.swap_remove(i))
    };
    if let Some(Running { device, replaced, .. }) = device {
        pci::bus_master(&device, false);
        hal::unregister_pci_binding(&device);
        let units = UNITS.lock().take();
        if crate::drivers::network::wlan::resume(&device, units) {
            crate::serial_println!("NT driver: the built-in Wi-Fi driver takes the device");
        }
        if replaced {
            RETURNED.lock().push(device);
            scheduler::spawn_worker(restore, 50, "nt_restore");
        }
    }
    context::leave();
}

extern "C" fn worker() {
    let job = JOBS.lock().pop();
    if let Some((package, device)) = job {
        RUNNING.lock().push(Running {
            folder: package.path.rsplit_once('/').map_or("", |(f, _)| f).into(),
            thread: scheduler::current_tid(),
            domain: None,
            device: device.clone(),
            replaced: package.replace && crate::drivers::pci_drivers::has_exact_driver(&device),
        });
        let why = match run(&package, &device) {
            Ok(why) => why,
            Err(why) => why,
        };
        crate::serial_println!("NT driver {}: {}", package.service, why);
        release();
    }
    scheduler::exit_current(1);
}

/// Every device gets its own copy of the driver. A fault in one leaves the
/// data of the others alone.
fn run(package: &Package, device: &PciDevice) -> image::Result<String> {
    if !matches!(package.class.as_str(), "storport" | "ndis" | "wdf") {
        return Err(alloc::format!("class {} is not supported yet", package.class));
    }
    let file = vfs::read_file_to_vec(&package.path).map_err(|_| "driver file missing")?;
    trace::level(package.trace);
    if package.trace > 0 {
        scheduler::spawn_worker(context::watch, 70, "nt_watch");
    }
    let base = memory::reserve(image::size(&file)?).ok_or("driver address space is full")?;
    let mut seed = [0; 8];
    crate::crypto::random::fill_from_rng(&mut seed);
    let wifi = core::cell::Cell::new(false);
    let image = image::load(&file, base, u64::from_le_bytes(seed), |module, name| match module {
        "ntoskrnl.exe" | "hal.dll" => kernel::find(name),
        "storport.sys" => storport::find(name),
        "ndis.sys" => {
            wifi.set(wifi.get() || name == "NdisMRegisterWdiMiniportDriver");
            ndis::find(name).or_else(|| objects::find_file(name))
        }
        "wdfldr.sys" => wdf::find(name),
        "cng.sys" => cng::find(name),
        "netio.sys" => system::find_network(name),
        // Crash reports, an optional part of Windows
        "ext-ms-win-ntos-werkernel-l1-1-1.dll" => kernel::find(name),
        "wpprecorder.sys" => kernel::recorder(name),
        _ => None,
    })?;
    drop(file);
    memory::install(&image, base)?;
    crate::serial_println!("NT driver {}: loaded at {:#x}", package.service, base);
    // DriverEntry runs under a context too, so that a fault in it is caught.
    static LOADING: context::Context = context::Context::new();
    let nic = (package.class == "ndis").then(|| {
        ndis::prepare(device, &package.service, &package.values, wifi.get())
    });
    let host = (package.class != "storport").then(|| {
        let domain = nic.map(|n| &n.domain);
        wdf::prepare(device, &package.service, &package.values, domain)
    });
    let domain = host.map(|h| h.domain);
    match domain {
        Some(domain) => {
            let tid = scheduler::current_tid();
            if let Some(r) = RUNNING.lock().iter_mut().find(|r| r.thread == tid) {
                r.domain = Some(domain);
            }
            context::Context::join(domain);
        }
        None => context::replace(&LOADING),
    }
    let registry = alloc::format!(
        "\\Registry\\Machine\\System\\CurrentControlSet\\Services\\{}",
        package.service
    );
    // DRIVER_OBJECT, its extension, and a counted UTF-16 string
    let page = memory::Run::new(8192).ok_or("not enough memory")?;
    if !memory::leave_low_memory() {
        return Err("not enough memory".into());
    }
    let status = unsafe {
        let (object, extension, string) = (page.ptr, page.ptr.add(0x200), page.ptr.add(0x300));
        storport::set(object, 0x00, 4u16);
        storport::set(object, 0x02, 0x150u16);
        storport::set(object, 0x18, base);
        storport::set(object, 0x20, image.bytes.len() as u32);
        storport::set(object, 0x30, extension as u64);
        storport::set(extension, 0, object as u64);
        let text = string.add(16);
        let mut n = 0;
        for c in registry.encode_utf16().take(1024) {
            storport::set(text, n, c);
            n += 2;
        }
        storport::set(string, 0, n as u16);
        storport::set(string, 2, n as u16 + 2);
        storport::set(string, 8, text as u64);
        let entry: extern "win64" fn(*mut u8, *mut u8) -> i32 =
            core::mem::transmute(base + image.entry as u64);
        entry(object, string)
    };
    drop(image);
    core::mem::forget(page);
    if status < 0 {
        if let Some(domain) = domain {
            domain.stop();
            domain.exit();
        }
        return Err(alloc::format!("DriverEntry failed with {:#x}", status));
    }
    if let Some(host) = host.filter(|_| nic.is_none()) {
        let why = wdf::control(host);
        host.domain.exit();
        wdf::quarantine(host.domain);
        return Ok(why);
    }
    let Some(nic) = nic else {
        return Ok(storport::serve(device.clone(), context::replace).into());
    };
    let why = ndis::control(nic);
    nic.domain.exit();
    ndis::quarantine(&nic.domain);
    Ok(why)
}
