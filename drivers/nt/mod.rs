// SPDX-License-Identifier: MIT
//! Unmodified Windows kernel drivers. See docs/windows-drivers.md.
//!
//! A package is a folder below `/System/Drivers/nt` with the driver and a
//! `driver.conf`. A driver only gets a device that nothing else claims.
mod access;
mod asked;
mod callbacks;
mod cellar;
mod cng;
mod border;
mod context;
#[cfg(feature = "kunit")]
pub(crate) use context::{test_crashes, test_loop_beside_programs, test_new_thread, test_spare, test_thread_objects, test_turns, test_work_items};
#[cfg(feature = "kunit")]
pub(crate) use turns::test_line;
mod cx;
pub(crate) mod cards;
mod delay;
mod dpc;
mod dma;
mod etw;
mod executive;
mod firmware;
mod identities;
mod image;
mod images;
mod interrupt;
mod kernel;
mod library;
mod memory;
#[cfg(feature = "kunit")]
pub(crate) use wddm::messages::test_switches;
#[cfg(feature = "kunit")]
pub(crate) use memory::{test_blocks, test_copies, test_ranges};
mod native;
mod ndis;
#[cfg(feature = "kunit")]
pub(crate) use ndis::settings_test::{test_missing_setting, test_refused_question};
mod objects;
mod parameters;
mod places;
mod registry;
mod registers;
mod rtl;
mod seh;
pub(crate) mod spb;
mod storport;
mod support;
mod turns;
mod system;
mod text;
mod calls;
mod trace;
mod unwind;
pub(crate) mod usb;
mod wddm;
pub(crate) use wddm::{desktop::button_turns_off, display};
mod wdf;
mod wdfio;
mod wdfusb;
mod wdi;
mod wdm;
mod wmi;
mod workers;
mod wdinic;
mod wdisae;

pub(crate) use context::{brings, intercept, leave_loop, uses_fpu};
#[cfg(feature = "display-disguise-intel-test")]
pub(crate) use context::missing_register;
#[cfg(feature = "display-real-card-test")]
pub(crate) use delay::stood;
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

/// One folder per package: the files as the vendor delivers them. Device
/// Manager adds `install.conf` with the devices the user chose it for or removed.
const FOLDER: &str = "/System/Drivers/nt";
/// Counts starts that did not reach a running system.
const STARTS: &str = "/System/Drivers/nt.starts";

type Place = (u8, u8, u8);
fn place(p: &PciDevice) -> Place {
    (p.bus, p.device, p.function)
}
fn hardware(p: &PciDevice) -> libinf::Hardware {
    libinf::Hardware {
        usb: usb::is(p),
        vendor: p.vendor_id,
        device: p.device_id,
        subsystem: p.subsystem.filter(|_| !usb::is(p)),
        revision: match p.subsystem {
            Some([revision, _]) if usb::is(p) => revision,
            _ => p.revision_id.into(),
        },
    }
}

/// Everything that a package can be for
fn hardware_list() -> Vec<PciDevice> {
    let mut all = pci::devices();
    all.extend(usb::devices());
    all
}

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
    /// Quality of the match, and the place of the device, if an INF describes
    /// the package. It holds for this device only.
    inf: Option<(libinf::Match, Place)>,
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
        inf: None,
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
type DisplayPermit = alloc::sync::Arc<wddm::desktop::handoff::Permit<'static>>;
static JOBS: Spinlock<Vec<(Package, PciDevice, Option<DisplayPermit>)>> = Spinlock::new(Vec::new());

/// The driver on this thread serves its device now.
fn running() {
    let (tid, own) = (scheduler::current_tid(), context::domain());
    let all = RUNNING.lock();
    let found = all.iter().find(|r| {
        r.thread == tid || matches!((r.domain, own), (Some(a), Some(b)) if core::ptr::eq(a, b))
    });
    let Some(device) = found.map(|r| r.device.clone()) else { return };
    drop(all);
    report(&device, "running".into());
}
/// Result per device for Device Manager
static REPORTS: Spinlock<Vec<(Place, String)>> = Spinlock::new(Vec::new());
fn report(p: &PciDevice, text: String) {
    let mut all = REPORTS.lock();
    all.retain(|(at, _)| *at != place(p));
    all.push((place(p), text));
    REVISION.fetch_add(1, core::sync::atomic::Ordering::Release);
}
/// Changes with every report
static REVISION: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
pub(crate) fn revision() -> u32 {
    REVISION.load(core::sync::atomic::Ordering::Acquire) & 0x7fff_ffff
}
/// Name of the device in its package, a line break, and what became of it
pub(crate) fn status(at: Place) -> Option<String> {
    let text = REPORTS.lock().iter().find(|(p, _)| *p == at).map(|(_, text)| text.clone())?;
    // Forgotten when another device lost its driver, then read again.
    let known = packages();
    let named = known.iter().filter_map(|k| k.inf.as_ref()).filter(|(_, p)| *p == at).min().map(|(fit, _)| fit.name.clone());
    Some(alloc::format!("{}\n{}", named.unwrap_or_default(), text))
}

/// A driver that stops the computer must not do so on every start. After two
/// starts without success one start leaves the Windows drivers out.
fn safe_to_start() -> bool {
    let failed = vfs::read_file_to_vec(STARTS).map_or(0, |b| b.len());
    if failed >= 2 {
        let _ = vfs::delete(STARTS);
        return false;
    }
    let marks = &b"xx"[..failed + 1];
    if let Ok(fd) = vfs::open(STARTS, crate::fs::file::FileFlags::CREATE_WRITE) {
        let _ = vfs::write(fd, marks);
        let _ = vfs::close(fd);
        vfs::sync_all();
        scheduler::spawn_worker(settled, 40, "nt_settled");
    }
    true
}
extern "C" fn settled() {
    let hz = crate::arch::hal::timer_frequency_hz() as u32;
    scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(30 * hz));
    let _ = vfs::delete(STARTS);
    scheduler::exit_current(0);
}

/// An orderly restart soon after the start is no failure.
pub(crate) fn leaving() {
    let _ = vfs::delete(STARTS);
    // What a graphics driver did until here did not end the computer.
    if vfs::lstat(CARDS).is_ok() {
        if let Ok(fd) = vfs::open(ENDED, crate::fs::file::FileFlags::CREATE_WRITE) {
            let _ = vfs::write(fd, b"x");
            let _ = vfs::close(fd);
        }
        vfs::sync_all();
    }
}
/// The drivers of graphics cards stop their cards before the computer goes off or restarts,
/// so that the firmware and the next start find them at rest. No program runs any more.
/// True if there was one.
pub(crate) fn stop_cards() -> bool {
    /// On a real card with its monitor the driver of NVIDIA never comes back from this, and
    /// without one it needs half a second. So whoever switches off does not wait for long:
    /// the card is reset as after a crash, and then again by the computer.
    /// A test waits longer, to see whether a card hangs or is only slow.
    const MOST_MS: u32 = if cfg!(feature = "display-sleep-test") { 45_000 } else { 4_000 };
    let cards = wddm::leave_all();
    if cards.is_empty() {
        return false;
    }
    crate::serial_println!("NT display: {} cards stop before the computer does", cards.len());
    // The last thread of a driver resets its card.
    if !context::within(MOST_MS, || !cards.iter().any(serves)) {
        cards.iter().filter(|p| serves(p)).for_each(cards::cut_off);
    }
    let done = !cards.iter().any(serves);
    crate::serial_println!("NT display: {}", if done { "all cards are at rest" } else { "a card did not stop in time" });
    for p in cards.iter().filter(|_| !done) {
        pci::bus_master(p, false);
    }
    true
}
/// The records of graphics drivers and the mark of an orderly end, see `cards.rs`
/// in libdevices
const CARDS: &str = "/System/Drivers/nt.cards";
const ENDED: &str = "/System/Drivers/nt.ended";

/// Drivers get physical addresses for their devices.
static READY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Called once after the system volume is mounted, before any process runs.
pub(crate) fn start(acpi: Option<&crate::arch::x86::acpi::AcpiInfo>) {
    if !memory::prepare() {
        crate::serial_println!("NT driver: address space unavailable");
        return;
    }
    let units = Remappers::new(acpi);
    let idle = units.as_ref().is_some_and(|u| u.idle());
    let units = units.map(Remappers::into_owned);
    wddm::take(false);
    wddm::testing();
    let devices = hardware_list();
    let wanted: Vec<_> = devices
        .iter()
        .filter_map(|p| Some((p, choose(p)?)))
        .filter(|(p, package)| !served(p, package))
        .collect();
    if !idle || (!wanted.is_empty() && !safe_to_start()) {
        let why = match idle {
            true => "left out once after two failed starts",
            false => Remappers::obstacle(acpi),
        };
        crate::serial_println!("NT driver: none started, {}", why);
        for (p, _) in &wanted {
            report(p, why.into());
        }
        if let Some((p, _)) = wanted.iter().find(|(p, k)| k.replace && p.class_code == 2) {
            crate::drivers::network::wlan::resume(p, units.clone());
        }
        for (p, _) in &wanted {
            if crate::drivers::network::iwl_wifi::resume(p, units.clone()) {
                break;
            }
        }
        return;
    }
    *UNITS.lock() = units;
    READY.store(true, core::sync::atomic::Ordering::Release);
    for (p, package) in wanted {
        // One that hangs as it starts would stop a computer with one processor.
        if package.class == "display" || p.class_code == NETWORK || crate::drivers::input::i2c_hid::owns(p) {
            LATER.lock().push((package, p.clone()));
        } else {
            launch(package, p);
        }
    }
}
const NETWORK: u8 = 2;
/// Drivers of graphics cards, network cards and I2C controllers for `start_cards`
static LATER: Spinlock<Vec<(Package, PciDevice)>> = Spinlock::new(Vec::new());
pub(crate) fn waits(p: &PciDevice) -> bool {
    LATER.lock().iter().any(|(_, d)| place(d) == place(p))
}
/// Called once all processors work. These drivers wait in loops for what their own
/// work items and interrupts do, and with one processor each waits for the other.
pub(crate) fn start_cards() {
    for (package, p) in core::mem::take(&mut *LATER.lock()) {
        if !launch(package, &p) {
            // The search for other drivers left this card out.
            crate::drivers::kdrv::probe_device(&p);
        } else if p.class_code == 3 && !cards::watch(&p) {
            report(&p, "stopped, nobody could watch the driver".into());
        }
    }
}
/// Built-in radio drivers that run without being registered for their device
fn unregistered(p: &PciDevice) -> bool {
    use crate::drivers::network::{iwl_wifi, rtw89};
    iwl_wifi::uses(p) || rtw89::uses(p)
}
/// A built-in driver that works keeps its device unless the user decided
/// otherwise. One that left the device alone gives way.
fn served(p: &PciDevice, package: &Package) -> bool {
    use crate::drivers::network::{selection, wlan};
    if !usb::is(p) && selection::selected(p) && (unregistered(p) || wlan::uses(p)) {
        return true;
    }
    !package.replace && !usb::is(p) && (bound(p) || unregistered(p))
}
fn bound(p: &PciDevice) -> bool {
    hal::bound_pci_devices().iter().any(|b| place(b) == place(p))
}
fn launch(package: Package, p: &PciDevice) -> bool {
    launch_with(package, p, None)
}
fn launch_with(package: Package, p: &PciDevice, permit: Option<DisplayPermit>) -> bool {
    if usb::is(p) {
        usb::claim(p);
        report(p, "starting".into());
        JOBS.lock().push((package, p.clone(), permit));
        return scheduler::spawn_worker(worker, context::DRIVERS, "nt_driver") != 0;
    }
    if served(p, &package) {
        return false;
    }
    if package.class == "display" && !cards::empty(p) {
        report(p, cards::HELD.into());
        return false;
    }
    if bound(p) {
        if !take_over(&package, p) {
            report(p, "the built-in driver of this device cannot be replaced".into());
            return false;
        }
    }
    // The driver before may have changed them by ways that only the card knows.
    pci::measure_again(p);
    hal::register_pci_binding(Box::new(Bound(alloc::format!("Windows: {}", package.service))), p.clone());
    report(p, "starting".into());
    let priority = if package.class == "display" { context::CARDS } else { context::DRIVERS };
    JOBS.lock().push((package, p.clone(), permit));
    if scheduler::spawn_worker(worker, priority, "nt_driver") == 0 {
        // Another worker may already have picked this job up.
        let removed = {
            let mut jobs = JOBS.lock();
            jobs.iter().position(|(_, d, _)| place(d) == place(p)).map(|i| jobs.remove(i))
        };
        if removed.is_none() {
            return true;
        }
        hal::unregister_pci_binding(p);
        return false;
    }
    true
}
/// Make the current choice of driver work without a restart: the driver that
/// runs stops, the device is reset, and the package or the built-in driver
/// starts. A device whose driver cannot stop changes at the next start.
pub(crate) fn activate(at: Place, boot: bool) -> u32 {
    const NONE: u32 = (-19i32) as u32;
    const LATER: u32 = (-95i32) as u32;
    let Some(p) = hardware_list().into_iter().find(|p| place(p) == at) else { return NONE };
    if !READY.load(core::sync::atomic::Ordering::Acquire) {
        return LATER;
    }
    // One change at a time for the cards, there and back.
    let _one = (p.class_code == 3).then(|| cards::changes(at));
    let windows = RUNNING.lock().iter().any(|r| place(&r.device) == at);
    *PACKAGES.lock() = None;
    if p.class_code == 3 && !usb::is(&p) {
        return match windows {
            false => cards::start(&p, boot),
            // Its package was removed: the desktop moves back.
            true if wddm::desktop::on(&p) && !wddm::desktop::from_firmware() && !packages().iter().any(|k| {
                k.class == "display" && k.ids.contains(&(p.vendor_id, p.device_id))
            }) => {
                cards::return_desktop(&p);
                // Nothing went wrong.
                REPORTS.lock().retain(|(other, _)| *other != at);
                REVISION.fetch_add(1, core::sync::atomic::Ordering::Release);
                0
            }
            // Another driver for the card waits for the next start.
            true => LATER,
        };
    }
    let package = choose(&p);
    // Without a package only a Windows driver has to go.
    if package.is_none() && !windows {
        return NONE;
    }
    if usb::is(&p) {
        if windows {
            unplugged(&p);
            context::pause(100);
            usb::release(&p);
        }
        return match package {
            Some(package) if !launch(package.clone(), &p) => LATER,
            _ => 0,
        };
    }
    if unregistered(&p) {
        return LATER;
    }
    if windows {
        unplugged(&p);
        // Its threads leave the driver at their next wait.
        context::pause(100);
        if !pci::reset(&p, context::pause) {
            crate::serial_println!("NT driver: device has no reset, driver changes at restart");
            return LATER;
        }
    } else if crate::drivers::network::wlan::uses(&p) {
        if !package.as_ref().is_some_and(|k| k.replace) {
            return NONE;
        }
        if !crate::drivers::network::wlan::stop(&p) {
            return LATER;
        }
        pci::reset(&p, context::pause);
    }
    match package {
        Some(package) => {
            if launch(package, &p) { 0 } else { LATER }
        }
        None => {
            RETURNED.lock().push(p.clone());
            let units = UNITS.lock().clone();
            if !crate::drivers::network::wlan::resume(&p, units) {
                scheduler::spawn_worker(restore, context::DRIVERS, "nt_restore");
            }
            0
        }
    }
}
/// A Windows driver serves this device, or is about to.
fn serves(p: &PciDevice) -> bool {
    JOBS.lock().iter().any(|(_, d, _)| place(d) == place(p))
        || RUNNING.lock().iter().any(|r| place(&r.device) == place(p))
}
/// Devices whose Windows driver starts again after a sleep without power. For
/// the driver that is the same as unplugging the device and plugging it in.
static RESTING: Spinlock<Vec<PciDevice>> = Spinlock::new(Vec::new());
/// Whether a sleep like that is out of the question: disks keep their driver,
/// and each new start takes more of the address space for driver images.
pub(crate) fn needs_power() -> bool {
    memory::scarce()
        || RUNNING.lock().iter().any(|r| r.domain.is_none() && !usb::is(&r.device))
        // A display driver starts only on an order, and the desktop needs it.
        || RUNNING.lock().iter().any(|r| r.device.class_code == 3 && !usb::is(&r.device))
        || !JOBS.lock().is_empty()
}
pub(crate) fn rest() {
    let all: Vec<_> = RUNNING.lock().iter().map(|r| r.device.clone()).collect();
    for p in all.into_iter().filter(|p| !usb::is(p)) {
        unplugged(&p);
        RESTING.lock().push(p);
    }
    // Their threads leave the driver at their next wait.
    context::pause(100);
    for p in RESTING.lock().iter() {
        pci::bus_master(p, false);
    }
}
pub(crate) fn wake() {
    let all = core::mem::take(&mut *RESTING.lock());
    for p in all {
        pci::reset(&p, context::pause);
        match choose(&p) {
            Some(package) if launch(package.clone(), &p) => {}
            _ => crate::serial_println!("NT driver: the driver did not start after the sleep"),
        }
    }
}
/// A device was plugged in. The packages known so far were read without it.
pub(crate) fn plugging() {
    *PACKAGES.lock() = None;
}
/// No driver of anyOS took it. A package without a user's choice will do.
pub(crate) fn plugged(p: &PciDevice) {
    if READY.load(core::sync::atomic::Ordering::Acquire) {
        if let Some(package) = choose(p) {
            launch(package, p);
        }
    }
}
/// A device is gone. True if a Windows driver served it.
pub(crate) fn unplugged(p: &PciDevice) -> bool {
    let running = {
        let mut all = RUNNING.lock();
        let index = all.iter().position(|r| place(&r.device) == place(p));
        index.map(|i| all.swap_remove(i))
    };
    let Some(running) = running else { return false };
    match running.domain {
        Some(domain) => {
            domain.stop();
            wddm::gone(domain);
            ndis::quarantine(domain);
            wdf::quarantine(domain);
        }
        None => storport::unplug(running.thread),
    }
    if let Some(name) = hal::pci_driver_name(p) {
        crate::drivers::network::remove_wired_at(place(p));
    }
    hal::unregister_pci_binding(p);
    REPORTS.lock().retain(|(at, _)| *at != place(p));
    *PACKAGES.lock() = None;
    true
}

/// Packages for the devices of this computer
static PACKAGES: Spinlock<Option<Vec<Package>>> = Spinlock::new(None);
fn packages() -> Vec<Package> {
    if let Some(known) = PACKAGES.lock().as_ref() {
        return known.clone();
    }
    let devices = hardware_list();
    let mut found = Vec::new();
    for e in vfs::read_dir(FOLDER).unwrap_or_default() {
        let folder = alloc::format!("{}/{}", FOLDER, e.name);
        match vfs::read_file_to_vec(&alloc::format!("{}/driver.conf", folder)) {
            Ok(text) => found.extend(core::str::from_utf8(&text).ok().and_then(|t| parse(&folder, t))),
            Err(_) => described(&folder, &devices, &mut found),
        }
    }
    found.sort_by(|a, b| a.service.cmp(&b.service));
    *PACKAGES.lock() = Some(found.clone());
    found
}
/// Packages of a folder as its INF files describe them
fn described(folder: &str, devices: &[PciDevice], found: &mut Vec<Package>) {
    let all: Vec<_> = devices.iter().map(hardware).collect();
    let choice = vfs::read_file_to_vec(&alloc::format!("{}/install.conf", folder)).unwrap_or_default();
    let (chosen, skipped) = (libinf::chosen(&choice), libinf::skipped(&choice));
    let graphics = choice.split(|b| *b == b'\n').any(|line| line == b"class=display");
    for e in vfs::read_dir(folder).unwrap_or_default() {
        if !e.name.to_ascii_lowercase().ends_with(".inf") || e.size as usize > libinf::LIMIT {
            continue;
        }
        let Ok(bytes) = vfs::read_file_to_vec(&alloc::format!("{}/{}", folder, e.name)) else {
            continue;
        };
        if !libinf::mentions(&bytes, &all) {
            continue;
        }
        let Some(inf) = libinf::Inf::parse(&bytes) else {
            crate::serial_println!("NT driver: {} is not a valid INF file", e.name);
            continue;
        };
        for p in devices {
            if skipped.contains(&(p.vendor_id, p.device_id)) {
                continue;
            }
            let Some(fit) = inf.find(&hardware(p)) else { continue };
            let Some(setup) = inf.setup(&fit) else { continue };
            let Some(path) = locate(folder, &setup.image) else { continue };
            let Some(class) = vfs::read_file_to_vec(&path).ok().and_then(|f| image::model(&f)) else {
                report(p, alloc::format!("{} is no driver of a supported kind", setup.image));
                continue;
            };
            // Only the driver of the card, and that waits for its order.
            if graphics && class != "display" {
                continue;
            }
            // The registry interface hands out numbers and text only.
            let mut values = setup.values;
            values.retain(|(_, v)| !v.starts_with("hex:"));
            // INF directory ID 13 and IoQueryFullDriverPath use the same path.
            let here = system::files::repository(folder);
            for (_, v) in values.iter_mut().filter(|(_, v)| v.contains("%13%")) {
                *v = v.replace("%13%", &here);
            }
            // A test may ask the driver for more messages.
            #[cfg(feature = "display-real-card-test")]
            if let Ok(more) = vfs::read_file_to_vec("/System/Drivers/nt.settings") {
                let lines = core::str::from_utf8(&more).unwrap_or("").lines();
                values.extend(lines.filter_map(|l| l.split_once('=')).map(|(k, v)| (k.into(), v.into())));
            }
            found.push(Package {
                service: setup.service,
                path,
                class: class.into(),
                ids: alloc::vec![(p.vendor_id, p.device_id)],
                values,
                replace: chosen.contains(&(p.vendor_id, p.device_id)),
                inf: Some((fit, place(p))),
                trace: 0,
            });
        }
    }
}
/// Full path of a package file. Windows names have no fixed case.
fn locate(folder: &str, name: &str) -> Option<String> {
    let entries = vfs::read_dir(folder).ok()?;
    let entry = entries.iter().find(|e| e.name.eq_ignore_ascii_case(name))?;
    Some(alloc::format!("{}/{}", folder, entry.name))
}
/// Contents of a file from the package of the driver on this thread
fn package_file(name: &str) -> Option<Vec<u8>> {
    vfs::read_file_to_vec(&locate(&folder()?, name)?).ok()
}
/// The user's choice first, then the closest match
fn choose(p: &PciDevice) -> Option<Package> {
    let fits = |k: &Package| {
        (k.class != "display" || wddm::allows(p))
            && k.ids.contains(&(p.vendor_id, p.device_id))
            && k.inf.as_ref().is_none_or(|(_, at)| *at == place(p))
    };
    packages()
        .into_iter()
        .filter(fits)
        .min_by(|a, b| (!a.replace, &a.inf).cmp(&(!b.replace, &b.inf)))
}
/// A package replaces the built-in driver of this device.
pub(crate) fn claims(p: &PciDevice) -> bool {
    choose(p).is_some_and(|k| k.replace)
}

/// There is a package for this device, chosen by the user or not.
pub(crate) fn fits(p: &PciDevice) -> bool {
    choose(p).is_some()
}

/// Stop the built-in driver. Its class has to support that.
fn take_over(package: &Package, p: &PciDevice) -> bool {
    let name = hal::pci_driver_name(p);
    let stopped = match package.class.as_str() {
        "ndis" => name.is_some_and(|n| crate::drivers::network::retire_wired(&n)),
        "storport" => crate::drivers::storage::ahci::release_secondary(p),
        _ => false,
    };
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
    /// Its last thread is resetting the device.
    leaving: bool,
}
static RUNNING: Spinlock<Vec<Running>> = Spinlock::new(Vec::new());
/// Package folder of the driver on this thread
fn folder() -> Option<String> {
    let own = context::domain()?;
    let running = RUNNING.lock();
    let found = running.iter().find(|r| r.domain.is_some_and(|d| core::ptr::eq(d, own)));
    found.map(|r| r.folder.clone())
}
/// Take an I2C controller from a driver that does not get it to work, so that
/// the built-in driver can have it. False if the driver still runs code.
pub(crate) fn give_up(at: Place) -> bool {
    let found = RUNNING.lock().iter().find(|r| place(&r.device) == at).map(|r| (r.device.clone(), r.domain));
    let Some((device, domain)) = found else { return true };
    let Some(domain) = domain else { return false };
    // One that was just asked for joins later. After `close` no other one comes.
    if !context::within(5000, || context::end(domain) && context::close(domain)) {
        crate::serial_println!("NT driver: a thread of the driver does not end, its device stays off");
        report(&device, "stopped, a part of it still runs".into());
        return false;
    }
    release(Some(domain));
    // Its own thread may have been first and is still at it.
    let free = context::within(3000, || !serves(&device));
    report(&device, "did not work, the built-in driver has the device".into());
    free
}
/// Take the device of this driver thread out of service.
fn release(own: Option<&'static context::Domain>) {
    let tid = scheduler::current_tid();
    let device = {
        let mut running = RUNNING.lock();
        let found = running.iter_mut().find(|r| {
            !r.leaving && (r.thread == tid
                || matches!((r.domain, own), (Some(a), Some(b)) if core::ptr::eq(a, b)))
        });
        found.map(|r| {
            r.leaving = true;
            (r.device.clone(), r.replaced)
        })
    };
    if let Some((device, replaced)) = device {
        if let Some(domain) = own {
            system::end_notifications(domain);
            system::bugcheck::end(domain);
            system::sections::end(domain);
            system::files::end(domain);
            wddm::gone(domain);
            domain.etw.end();
        }
        // Others see the device as taken until it has been reset.
        let gone = || RUNNING.lock().retain(|r| !(r.leaving && place(&r.device) == place(&device)));
        if usb::is(&device) {
            usb::release(&device);
            gone();
            return context::leave();
        }
        // Whatever state the driver left behind, the next one starts afresh.
        let kept = wddm::desktop::untouched(&device);
        let reset = !kept && !cards::stuck(&device) && pci::reset(&device, context::pause);
        if !reset && !cards::stuck(&device) && (!kept || wddm::desktop::touched(&device)) {
            pci::bus_master(&device, false);
        }
        if let Some(domain) = own {
            images::ended(domain, &device, reset);
            support::devices::end(core::ptr::from_ref(domain) as usize);
            wddm::keys::end(core::ptr::from_ref(domain) as usize);
        }
        hal::unregister_pci_binding(&device);
        gone();
        let units = UNITS.lock().clone();
        use crate::drivers::network::{iwl_wifi, wlan};
        if wlan::resume(&device, units.clone()) || iwl_wifi::resume(&device, units) {
            crate::serial_println!("NT driver: the built-in Wi-Fi driver takes the device");
        }
        if replaced {
            RETURNED.lock().push(device);
            scheduler::spawn_worker(restore, context::DRIVERS, "nt_restore");
        }
    }
    context::leave();
}

extern "C" fn worker() {
    // One lock for both, so that `serves` never misses the device in between.
    let mut jobs = JOBS.lock();
    let job = jobs.pop();
    if let Some((package, device, _)) = &job {
        RUNNING.lock().push(Running {
            folder: package.path.rsplit_once('/').map_or("", |(f, _)| f).into(),
            thread: scheduler::current_tid(),
            domain: None,
            device: device.clone(),
            replaced: package.replace && package.class != "display" && crate::drivers::pci_drivers::has_exact_driver(device),
            leaving: false,
        });
    }
    drop(jobs);
    scheduler::affinity::avoid_first_cpu();
    if let Some((package, device, permit)) = job {
        let why = match run(&package, &device, permit) {
            Ok(why) => why,
            Err(why) => why,
        };
        crate::serial_println!("NT driver {}: {}", package.service, why);
        // An unplugged device needs no report.
        let tid = scheduler::current_tid();
        if RUNNING.lock().iter().any(|r| r.thread == tid) {
            report(&device, why);
        }
        release(context::domain());
    }
    scheduler::exit_current(1);
}

/// Every device gets its own copy of the driver. A fault in one leaves the
/// data of the others alone.
fn run(package: &Package, device: &PciDevice, permit: Option<DisplayPermit>) -> image::Result<String> {
    if !matches!(package.class.as_str(), "storport" | "ndis" | "wdf" | "wdm" | "display") {
        return Err(alloc::format!("class {} is not supported yet", package.class));
    }
    let file = vfs::read_file_to_vec(&package.path).map_err(|_| "driver file missing")?;
    if package.class == "display" && !wddm::verified(&file) {
        return Err("driver file is not the one that was ordered".into());
    }
    // A package without an INF file names its class itself.
    if package.class != "display" && image::display(&file) {
        return Err("a display driver starts on an order only".into());
    }
    let detail = if package.class == "display" && wddm::traces() { 6 } else { package.trace };
    trace::level(detail);
    if detail > 0 {
        scheduler::spawn_worker(context::watch, context::WATCHERS, "nt_watch");
    }
    let bytes = image::size(&file)?;
    let display = package.class == "display";
    let base = if display {
        images::place(place(device), &crate::crypto::sha256::sha256(&file), bytes, &package.service)?
    } else {
        memory::reserve(bytes).ok_or("driver address space is full")?
    };
    let mut seed = [0; 8];
    crate::crypto::random::fill_from_rng(&mut seed);
    let wifi = core::cell::Cell::new(false);
    let image = image::load(&file, base, u64::from_le_bytes(seed), |module, name| {
        let target = match module {
            "ntoskrnl.exe" | "hal.dll" if package.class == "display" => wddm::find(name),
            "ntoskrnl.exe" | "hal.dll" if package.class == "wdm" => {
                wdm::find(name).or_else(|| kernel::find(name))
            }
            "ntoskrnl.exe" if name == "IoGetCurrentProcess" => wdm::find(name),
            "ntoskrnl.exe" | "hal.dll" => kernel::find(name),
            "usbd.sys" => wdm::find_usb(name),
            "hidparse.sys" => wdm::find_reports(name),
            "storport.sys" => storport::find(name),
            "ndis.sys" => {
                wifi.set(wifi.get() || name == "NdisMRegisterWdiMiniportDriver");
                ndis::find(name).or_else(|| objects::find_file(name))
            }
            "wdfldr.sys" => wdf::find(name),
            "cng.sys" | "ksecdd.sys" => cng::find(name),
            "netio.sys" => system::find_network(name),
            // Crash reports, an optional part of Windows
            "ext-ms-win-ntos-werkernel-l1-1-1.dll" => kernel::find(name),
            "wpprecorder.sys" => kernel::recorder(name),
            _ => None,
        }?;
        let target = if package.class == "display" { border::through(name, target) } else { target };
        Some(if detail > 5 { calls::follow(name, target) } else { target })
    });
    drop(file);
    let installed = image.and_then(|image| {
        if display {
            images::install(&image, base)?;
        } else {
            let mut frames = Vec::new();
            if let Err(why) = memory::install(&image, base, &mut frames) {
                memory::release(frames);
                return Err(why);
            }
        }
        Ok(image)
    });
    if display && installed.is_err() {
        images::unused(base);
    }
    let image = installed?;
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
            domain.etw.level.store(detail, core::sync::atomic::Ordering::Relaxed);
            domain.apart.store(package.class == "display", core::sync::atomic::Ordering::Relaxed);
            *domain.card.lock() = (package.class == "display").then(|| place(device));
            if display {
                domain.mark.lies(base);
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
        if package.class == "wdm" {
            wdm::prepare(object);
        }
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
        if let Some(domain) = domain {
            system::sections::bind(domain, base, image.sections.iter().map(|s| (s.start, s.end)));
            system::files::bind(domain, object as u64, &package.path);
            domain.mark.loaded(true);
        }
        if display {
            if let Some(host) = host {
                host.parameters.bind(object as u64, &package.values);
            }
        }
        if permit.is_some_and(|job| !job.before_entry(|| context::pause(10))) {
            return Err("display handoff cancelled".into());
        }
        entry(object, string)
    };
    drop(image);
    let object = if package.class == "wdm" { page.ptr } else { core::ptr::null_mut() };
    core::mem::forget(page);
    if status < 0 {
        wddm::unregister();
        if let Some(domain) = domain {
            domain.mark.loaded(false);
            domain.stop();
            domain.exit();
        }
        return Err(alloc::format!("DriverEntry failed with {:#x}", status));
    }
    if let Some(host) = host.filter(|_| package.class == "display") {
        let why = wddm::control(host);
        host.domain.exit();
        return Ok(why);
    }
    if let Some(host) = host.filter(|_| nic.is_none()) {
        let why = wdf::control(host, object);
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
