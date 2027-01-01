//! Intel PCIe WLAN identification. Keep the primary Ethernet path and
//! the Wi-Fi radio slot unchanged until firmware ALIVE and real TX/RX.
mod ax200;
mod ax200_pci;
mod gen3;
mod pages;
mod preflight;
mod runtime;
mod staging;

use crate::drivers::{
    firmware::File,
    pci::{self, PciDevice},
};
use super::dma_domain::Remappers;
use crate::memory::{address::PhysAddr, virtual_mem};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use preflight::Family;

// Count only validated frames on the first sweep. A completed command
// alone is not evidence that the receive path has seen a beacon.
static BOOT_BEACONS: AtomicU32 = AtomicU32::new(0);

// Even when there is no touchpad or battery, a staged QuZ device needs
// the same single AML namespace pass to publish its WRDS limits.
static REQUEST_BOARD: AtomicBool = AtomicBool::new(false);
pub(crate) fn needs_board() -> bool {
    REQUEST_BOARD.load(Ordering::Acquire)
}

static SCAN_BOOT: AtomicBool = AtomicBool::new(false);
pub(crate) fn scan_boot() -> bool {
    SCAN_BOOT.load(Ordering::Acquire)
}

type Location = (u8, u8, u8);
#[derive(Clone, Copy)]
struct Radio {
    family: Family,
    location: Location,
    device: u16,
    csr: u64,
    candidate: preflight::Candidate,
    checked: bool,
    phase: u8,
}
static RADIOS: Spinlock<Vec<Radio>> = Spinlock::new(Vec::new());
static PROBED: Spinlock<Vec<Location>> = Spinlock::new(Vec::new());
// Static diagnostic strings only. Never return firmware bytes or addresses.
static AX201_REASON: Spinlock<Option<&'static str>> = Spinlock::new(None);
pub(crate) fn ax201_reason() -> Option<&'static str> {
    if let Some(reason) = *AX201_REASON.lock() {
        return Some(reason);
    }
    let radio = RADIOS.lock().iter().find(|r| r.candidate.station() && r.phase == 6).copied()?;
    ax200_pci::board(&radio).err()
}
fn failure(why: &'static str) {
    *AX201_REASON.lock() = Some(why)
}

fn identify(p: &PciDevice) -> preflight::Result<Radio> {
    let config = |at| pci::pci_config_read32(p.bus, p.device, p.function, at);
    let chip = preflight::candidate(p.device_id, config)?;
    if chip.revision != p.revision_id
        || config(0x10) != p.bars[0]
        || (p.bars[0] & 4 != 0 && config(0x14) != p.bars[1])
    {
        return Err("PCI configuration changed");
    }
    let base = virtual_mem::map_mmio(PhysAddr::new(chip.base), 1)
        .ok_or("CSR mapping unavailable")?
        .as_u64();
    let family = preflight::identify(chip, |reg| {
        // Only aligned read-only CSR identity offsets in this single page.
        debug_assert!(matches!(reg, 0x28 | 0x9c));
        unsafe { core::ptr::read_volatile((base + u64::from(reg)) as *const u32) }
    })?;
    Ok(Radio {
        family,
        location: (p.bus, p.device, p.function),
        device: p.device_id,
        csr: base,
        candidate: chip,
        checked: false,
        phase: 0,
    })
}

/// PCI address of the radio with this index: bit 16, then bus, device and
/// function. Modules with different radios share their PCI IDs, so only the
/// address tells which adapter a diagnostic word belongs to.
pub(crate) fn location(index: usize) -> u32 {
    RADIOS.lock().get(index).map_or(0, |radio| {
        let (b, d, f) = radio.location;
        1 << 16 | u32::from(b) << 8 | u32::from(d) << 3 | u32::from(f)
    })
}

/// Per-radio diagnostic word. Revalidate PCI identity, D0 and the BAR before
/// sampling the hardware switch. No kernel addresses are exported.
pub(crate) fn diagnostic(index: usize) -> u32 {
    let Some(radio) = RADIOS.lock().get(index).copied() else {
        return 0;
    };
    let (b, d, f) = radio.location;
    let switch = if preflight::candidate(radio.device, |at| pci::pci_config_read32(b, d, f, at))
        == Ok(radio.candidate)
    {
        preflight::radio_blocked(|at| unsafe {
            core::ptr::read_volatile((radio.csr + u64::from(at)) as *const u32)
        })
    } else {
        None
    };
    let model = match radio.family {
        Family::Ac9260 => 9260,
        Family::Ax200 => 200,
        Family::Ac9560 | Family::Ac9560QuB | Family::Ac9560QuC | Family::Ac9560So => 9560,
        Family::Ax201 | Family::Ax201QuB | Family::Ax201QuC | Family::Ax201So
            if radio.candidate.single_chain() => 101,
        Family::Ax201 | Family::Ax201QuB | Family::Ax201QuC | Family::Ax201So => 201,
        Family::Ax210 => 210,
        Family::Ax211 => 211,
    };
    let received = if radio.candidate.station() && radio.phase == 6 {
        BOOT_BEACONS.load(Ordering::Acquire).min(511)
    } else {
        0
    };
    model
        | (received << 22)
        | ((radio.checked as u32) << 16)
        | (u32::from(radio.phase) << 19)
        | match switch {
            None => 0,
            Some(false) => 1 << 17,
            Some(true) => 2 << 17,
        }
}

pub fn probe(p: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if p.vendor_id != 0x8086
        || p.class_code != 2
        || p.subclass != 0x80
        || preflight::pci_family(p.device_id).is_none()
    {
        return None;
    }
    let location = (p.bus, p.device, p.function);
    {
        // Both vendor and generic class matches can reach this probe.
        let mut seen = PROBED.lock();
        if seen.contains(&location) || seen.len() >= 8 {
            return None;
        }
        seen.push(location);
    }
    match identify(p) {
        Ok(radio) => RADIOS.lock().push(radio),
        Err(why) => {
            if preflight::pci_family(p.device_id)
                .is_some_and(|f| f != Family::Ac9260)
            {
                failure(why)
            }
            crate::serial_verbose_println!(
                "Intel WLAN {:04x}: {}, radio inactive",
                p.device_id,
                why
            );
        }
    }
    None
}

fn load_image(family: Family) -> preflight::Result<Vec<u8>> {
    let name = family.file().0;
    let path = alloc::format!("/System/Drivers/wifi/{}", name);
    let f = File::open(&path).ok_or("firmware missing")?;
    if f.size != family.bytes() {
        return Err("unexpected file size");
    }
    f.contents(family.bytes()).ok_or("firmware read failed")
}

/// Platform NVM of the Gen3 adapters, checked against its digest and SKU by
/// the loader before the firmware may see it.
fn platform_data(family: Family) -> preflight::Result<Option<Vec<u8>>> {
    if !family.gen3() {
        return Ok(None);
    }
    // HR and JF radios have no platform data. Their firmware reports an empty SKU.
    let Ok(name) = gen3::filename(family) else {
        return Ok(Some(Vec::new()));
    };
    let path = alloc::format!("/System/Drivers/wifi/{}", name);
    File::open(&path)
        .and_then(|f| f.contents(65536))
        .map(Some)
        .ok_or("Intel PNVM missing or unreadable")
}

fn check_image(
    radio: &Radio,
    station: bool,
    client: bool,
    acpi: Option<&crate::arch::x86::acpi::AcpiInfo>,
    domain: Option<Remappers<'static>>,
) -> preflight::Result<()> {
    let family = radio.family;
    let name = family.file().0;
    let bytes = load_image(family)?;
    let plan = preflight::verify(family, &bytes)?;
    let entries = plan.sections.as_ref().map_or(0, |s| s.count());
    // Exercise the page allocator and DRAM layout only in verbose boots.
    // Resource pressure must not change the result of firmware validation.
    let ax200 = family == Family::Ax200 && option_env!("ANYOS_AX200_DIAGNOSTIC") == Some("1");

    let newer = family.gen3()
        && option_env!("ANYOS_IWL_GEN3_DIAGNOSTIC") == Some("1");
    if ax200 || station || newer {
        let sections = plan
            .sections
            .as_ref()
            .ok_or("Intel firmware sections missing")?;
        let platform = platform_data(family)?;
        let extra = match &platform {
            Some(pnvm) => Some((gen3::loader(&bytes)?, pnvm.as_slice())),
            None => None,
        };
        if station {
            return ax200_pci::start_scan(radio, acpi, domain, sections, extra, client);
        }
        match ax200_pci::run(radio, acpi, sections, extra) {
            Ok(Some(info))=>crate::serial_println!(
                "Intel WLAN: firmware ALIVE, INIT_COMPLETE, NVM {} channels {} chains {}/{}, diagnostic stopped",
                info.version,info.channels,info.tx,info.rx
            ),
            Ok(None) => crate::serial_println!(
                "Intel {:?}: firmware ALIVE{}, diagnostic stopped",
                family,
                if newer { " and PNVM accepted" } else { "" }
            ),
            Err(why) => crate::serial_println!("Intel {:?}: diagnostic stopped: {}", family, why),
        }
    } else if crate::drivers::serial::is_verbose() {
        if let Some(sections) = &plan.sections {
            match staging::stage(sections, pages::Pages::allocate) {
                Ok(image) => crate::serial_println!(
                    "Intel WLAN {:?}: staged {} blocks, {} map bytes, no submission",
                    family,
                    image.blocks.len(),
                    image.map.len()
                ),
                Err(why) => crate::serial_println!("Intel WLAN {:?}: {}", family, why),
            }
        }
    }
    crate::serial_println!(
        "Intel WLAN {:?}: {} verified, API {}, CPU sections {}/{} ({}+{} bytes), paging {} + CSS {} bytes, Gen2 entries {}, radio inactive",
        family, name, plan.image.api, plan.image.cpu_sections[0],
        plan.image.cpu_sections[1], plan.cpu_bytes[0], plan.cpu_bytes[1],
        plan.paging_bytes, plan.paging_css_bytes, entries
    );
    Ok(())
}

fn phase(at: Location, value: u8) {
    if let Some(r) = RADIOS.lock().iter_mut().find(|r| r.location == at) {
        r.phase = value
    }
}
/// The computer is about to sleep without power for its devices. The worker
/// ends its firmware session and starts another one afterwards.
static HOLD: AtomicBool = AtomicBool::new(false);
static RESTING: AtomicBool = AtomicBool::new(false);
static WORKING: AtomicBool = AtomicBool::new(false);
pub(crate) fn working() -> bool {
    WORKING.load(Ordering::Acquire)
}
fn held() -> bool {
    HOLD.load(Ordering::Acquire)
}
fn pause(ticks: u32) {
    crate::task::scheduler::sleep_until(crate::arch::x86::pit::get_ticks().wrapping_add(ticks));
}
pub(crate) fn rest() {
    HOLD.store(true, Ordering::Release);
    for _ in 0..800 {
        if rested() {
            break;
        }
        pause(10);
    }
}
pub(crate) fn rested() -> bool {
    !working() || RESTING.load(Ordering::Acquire)
}
pub(crate) fn wake() {
    HOLD.store(false, Ordering::Release);
}
/// The built-in driver switched this radio on.
pub(crate) fn uses(p: &PciDevice) -> bool {
    let at = (p.bus, p.device, p.function);
    RADIOS.lock().iter().any(|r| r.location == at && r.phase != 0)
}
/// Its radio runs and has looked for networks.
pub(crate) fn runs(p: &PciDevice) -> bool {
    let at = (p.bus, p.device, p.function);
    working() && RADIOS.lock().iter().any(|r| r.location == at && r.phase == 6)
}
/// The Windows package of this adapter ended with an error. Serve the adapter
/// as a client. The device was reset and has no memory access.
pub(crate) fn resume(p: &PciDevice, units: Option<Remappers<'static>>) -> bool {
    // A failed Windows start alone is not consent for a client test.
    if !super::selection::selected(p) {
        return false;
    }
    let at = (p.bus, p.device, p.function);
    let found = RADIOS.lock().iter().find(|r| r.location == at).copied();
    let Some(radio) = found.filter(|r| r.candidate.station()) else { return false };
    let Some(units) = units else { return false };
    phase(at, 1);
    match check_image(&radio, true, true, None, Some(units)) {
        Ok(()) if working_or_queued() => {
            if let Some(r) = RADIOS.lock().iter_mut().find(|r| r.location == at) {
                r.checked = true;
            }
            true
        }
        result => {
            if let Err(why) = result {
                failure(why);
                crate::serial_println!("Intel WLAN: takeover refused: {}", why);
            }
            phase(at, 0);
            false
        }
    }
}
fn working_or_queued() -> bool {
    working() || ax200_pci::queued()
}
impl preflight::Function for &PciDevice {
    fn read(&self, at: u8) -> u32 {
        pci::pci_config_read32(self.bus, self.device, self.function, at)
    }
    fn write(&mut self, at: u8, value: u32) {
        pci::pci_config_write32(self.bus, self.device, self.function, at, value)
    }
    fn wait(&mut self) {
        crate::arch::x86::pit::delay_ms(1)
    }
}
/// End what the firmware of the computer left running.
fn quiet(mut p: &PciDevice, radio: &Radio) -> preflight::Result<()> {
    if crate::drivers::hal::pci_driver_name(p).is_some() {
        return Err("Intel WLAN is served by another driver");
    }
    if preflight::quiet(radio.device, radio.candidate, &mut p)? {
        crate::serial_println!("Intel WLAN: was still active at the start, made quiet");
    }
    Ok(())
}
/// Only offer a trial after PCI board and radio identification.
pub(crate) fn can_try(p: &PciDevice) -> bool {
    RADIOS.lock().iter().any(|r| r.location == (p.bus, p.device, p.function)
        && r.device == p.device_id && p.vendor_id == 0x8086 && r.candidate.station())
}
/// Run once after mounting the root filesystem. No lock over I/O or hashing.
pub(crate) fn inspect_installed(acpi: Option<&crate::arch::x86::acpi::AcpiInfo>, params: &str) {
    let client = preflight::client_requested(params);
    let requested = preflight::scan_requested(params) || client;
    SCAN_BOOT.store(requested, Ordering::Release);
    let snapshot = RADIOS.lock().clone();
    let devices = pci::devices();
    for (i, radio) in snapshot.iter().enumerate() {
        let own = |p: &&PciDevice| (p.bus, p.device, p.function) == radio.location;
        let Some(device) = devices.iter().find(own) else { continue };
        let trial = super::selection::selected(device);
        if !trial && (preflight::trial_only(radio.device) || crate::drivers::nt::claims(device)) {
            continue;
        }
        let family = radio.family;
        let filename = family.file().0;
        let client = trial || client;
        let scan = radio.candidate.station() && super::selection::permitted(device, requested);
        if scan {
            phase(radio.location, 1);
        }
        let result = if scan { quiet(device, radio) } else { Ok(()) }
            .and_then(|()| check_image(radio, scan, client, acpi, None));
        if scan && result.is_err() {
            phase(radio.location, 0);
        }
        match result {
            Ok(()) => RADIOS.lock()[i].checked = true,
            Err(why) => {
                if radio.candidate.station() {
                    failure(why)
                }
                crate::serial_println!(
                    "Intel WLAN {:?}: {} {}, radio inactive",
                    family,
                    filename,
                    why
                );
            }
        }
    }
}
