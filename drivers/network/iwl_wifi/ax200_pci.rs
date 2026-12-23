// SPDX-License-Identifier: MIT
//! Explicit Intel Wi-Fi 6 firmware-start diagnostic. Only a quiescent PCI function
//! with a known identity DMA domain may enter the loader.
use super::super::dma_domain::Remappers;
use super::{
    ax200,
    pages::Pages,
    preflight::{self, Result, Sections},
    Radio,
};
use crate::{
    arch::x86::{acpi::AcpiInfo, pad_host::DeviceMapping, pit},
    drivers::pci,
};

#[path = "quz_mac.rs"]
mod quz_mac;
extern "C" {
    fn anyos_quz_request(path: *const u32, depth: usize);
    fn anyos_quz_limits(path: *const u32, depth: usize, out: *mut u8, n: usize) -> u8;
}

/// ACPI addresses (_ADR) from the host bridge down to the radio. A plug-in
/// card hangs below its root port and any switch in between.
fn acpi_path(radio: &Radio) -> Option<([u32; 4], usize)> {
    let (mut bus, device, function) = radio.location;
    let mut path = [0; 4];
    path[3] = u32::from(device) << 16 | u32::from(function);
    let mut first = 3;
    let bridges = pci::devices();
    while bus != 0 {
        first = usize::checked_sub(first, 1)?;
        let mut above = bridges.iter().filter(|p| {
            p.class_code == 6
                && p.subclass == 4
                && pci::pci_config_read8(p.bus, p.device, p.function, 0x19) == bus
        });
        let bridge = above.next()?;
        if above.next().is_some() || bridge.bus >= bus {
            return None;
        }
        path[first] = u32::from(bridge.device) << 16 | u32::from(bridge.function);
        bus = bridge.bus;
    }
    path.rotate_left(first);
    Some((path, 4 - first))
}

// Only a device below segment 0 can use this profile. The AML worker
// publishes a copy once during late boot.
pub(super) fn board(radio: &Radio) -> Result<ax200::client::Board> {
    if !radio.candidate.station() {
        return Err("Intel WLAN TX requires a supported board");
    }
    let (path, depth) = acpi_path(radio).ok_or("Intel WLAN TX board topology not resolved")?;
    let mut limits = [0; 95];
    match unsafe { anyos_quz_limits(path.as_ptr(), depth, limits.as_mut_ptr(), limits.len()) } {
        3 => Ok(ax200::client::Board::from_acpi(&limits)),
        4 => Ok(ax200::client::Board::default()),
        0 => Err("Intel WLAN TX board policy not available"),
        _ => Err("Intel WLAN TX found malformed ACPI WRDS limits"),
    }
}

struct Mmio {
    regs: DeviceMapping,
    radio: Radio,
    command: u16,
    client: bool,
}
impl ax200::Bus for Mmio {
    fn phase(&mut self, value: u8) {
        super::phase(self.radio.location, value)
    }
    fn serve(&mut self, rings: &mut ax200::scan::Transport<'_>, info: ax200::Info) -> Result<()> {
        let mac = quz_mac::read(|reg| Some(self.read(reg)));
        rings.station(mac);
        let profile = self.client.then_some((self.radio, mac));
        super::runtime::run(self, rings, info, profile)
    }
    fn read(&self, reg: u32) -> u32 {
        assert!(reg < 0x2000 && reg & 3 == 0);
        unsafe { ((self.regs.base() + u64::from(reg)) as *const u32).read_volatile() }
    }
    fn write(&mut self, reg: u32, val: u32) {
        assert!(reg < 0x2000 && reg & 3 == 0);
        unsafe { ((self.regs.base() + u64::from(reg)) as *mut u32).write_volatile(val) }
    }
    fn delay(&self, us: u64) {
        let start = pit::elapsed_100ns();
        for _ in 0..us * 1000 {
            if pit::elapsed_100ns().wrapping_sub(start) >= us * 10 {
                break;
            }
            core::hint::spin_loop();
        }
    }
    fn master(&mut self, on: bool) -> bool {
        let (b, d, f) = self.radio.location;
        if on {
            let config = |off| pci::pci_config_read32(b, d, f, off);
            if config(4) as u16 != self.command | 0x400
                || preflight::loader_candidate(self.radio.device, config)
                    != Ok(self.radio.candidate)
                || preflight::identify(self.radio.candidate, |reg| self.read(reg))
                    != Ok(self.radio.family)
                || preflight::radio_blocked(|reg| self.read(reg)) != Some(false)
            {
                return false;
            }
        }
        let command = self.command | 0x400 | if on { 4 } else { 0 };
        pci::pci_config_write32(b, d, f, 4, u32::from(command));
        pci::pci_config_read16(b, d, f, 4) == command
    }
}

fn prepare(
    radio: &Radio,
    domain: &Remappers<'_>,
    sections: &Sections<'_>,
    extra: Option<(&[u8], &[u8])>,
    mode: ax200::Mode,
) -> Result<Work> {
    use ax200::Bus;
    let (b, d, f) = radio.location;
    let config = |off| pci::pci_config_read32(b, d, f, off);
    if preflight::loader_candidate(radio.device, config)? != radio.candidate
        || matches!(
            radio.family,
            preflight::Family::Ax210 | preflight::Family::Ax211
        ) != extra.is_some()
    {
        return Err("Intel WLAN PCI identity or loader changed");
    }
    let command = config(4) as u16;
    if command & 4 != 0 || !domain.idle() {
        return Err("Intel WLAN DMA busy or remapped");
    }
    let regs =
        DeviceMapping::new(radio.candidate.base, 8192).ok_or("Intel WLAN register aperture")?;
    let bus = Mmio {
        regs,
        radio: *radio,
        command,
        client: mode == ax200::Mode::Client,
    };
    preflight::identify(radio.candidate, |reg| bus.read(reg))?;
    if preflight::radio_blocked(|reg| bus.read(reg)) != Some(false) {
        return Err("Intel WLAN switch blocked");
    }
    let revision = bus.read(0x28);
    if matches!(revision, 0x331 | 0x332 | 0x351) != radio.family.integrated() {
        return Err("Intel WLAN transport changed");
    }
    let mut context =
        ax200::Context::stage_mode(revision, sections, extra, mode, Pages::allocate)?;
    context.soc = preflight::soc(radio.device);
    crate::serial_verbose_println!("Intel WLAN: {} pinned DMA blocks", context.blocks());
    if preflight::loader_candidate(radio.device, config)? != radio.candidate
        || config(4) as u16 != command
    {
        return Err("Intel WLAN device changed during staging");
    }
    preflight::identify(radio.candidate, |reg| bus.read(reg))?;
    if !domain.idle() {
        return Err("Intel WLAN DMA remapping changed during staging");
    }
    Ok(Work { bus, context })
}

// Work holds exclusive ownership of all coherent allocations and the BAR
// mapping. This transfer happens before the first MMIO write or DMA setup.
struct Work {
    bus: Mmio,
    context: ax200::Context<Pages>,
}
unsafe impl Send for Work {}
static WORK: crate::sync::spinlock::Spinlock<Option<(Work, Remappers<'static>)>> =
    crate::sync::spinlock::Spinlock::new(None);

pub(super) fn run(
    radio: &Radio,
    acpi: Option<&AcpiInfo>,
    sections: &Sections<'_>,
    extra: Option<(&[u8], &[u8])>,
) -> Result<Option<ax200::Info>> {
    if radio.family.integrated() {
        return Err("Intel WLAN requires dedicated worker");
    }
    let domain = Remappers::new(acpi).ok_or("Intel WLAN DMA topology unavailable")?;
    execute(prepare(radio, &domain, sections, extra, ax200::Mode::Boot)?)
}

/// Boot queues discovery only after storage initialization. No worker calls
/// into the AML interpreter once the namespace has been released.
pub(super) fn request_board(radio: &Radio) {
    if let Some((path, depth)) = acpi_path(radio) {
        unsafe { anyos_quz_request(path.as_ptr(), depth) };
        super::REQUEST_BOARD.store(true, core::sync::atomic::Ordering::Release);
    }
}
pub(super) fn start_scan(
    radio: &Radio,
    acpi: Option<&AcpiInfo>,
    domain: Option<Remappers<'static>>,
    sections: &Sections<'_>,
    extra: Option<(&[u8], &[u8])>,
    client: bool,
) -> Result<()> {
    let late = domain.is_some();
    if !radio.candidate.station() || crate::net::wifi::available() {
        return Err("Intel WLAN radio unavailable");
    }
    let domain = match domain {
        Some(known) => known,
        None => Remappers::new(acpi).ok_or("Intel WLAN DMA topology unavailable")?.into_owned(),
    };
    let mode = if client { ax200::Mode::Client } else { ax200::Mode::Scan };
    let work = prepare(radio, &domain, sections, extra, mode)?;
    let mut slot = WORK.lock();
    if slot.is_some() {
        return Err("Intel WLAN worker queued");
    }
    if !late {
        request_board(radio);
    }
    *slot = Some((work, domain));
    drop(slot);
    if crate::task::scheduler::spawn_worker(worker, 50, "ax201_scan") == 0 {
        let unused = WORK.lock().take();
        drop(unused);
        return Err("Intel WLAN worker allocation failed");
    }
    Ok(())
}

pub(super) fn queued() -> bool {
    WORK.lock().is_some()
}
extern "C" fn worker() {
    let work = {
        // Never neither queued nor working for an observer
        let mut slot = WORK.lock();
        super::WORKING.store(slot.is_some(), core::sync::atomic::Ordering::Release);
        slot.take()
    };
    if let Some((work, domain)) = work {
        if let Err(why) = sessions(work, &domain) {
            super::failure(why);
            crate::serial_println!("Intel WLAN: worker stopped: {}", why);
        }
        super::WORKING.store(false, core::sync::atomic::Ordering::Release);
    }
    crate::task::scheduler::exit_current(0);
}

// Only a clean station teardown returns Ok(Some(_)). Firmware, DMA and
// ownership failures terminate the worker. Never preserve a credential or
// retry a join. The next association requires a fresh explicit selection.
fn sessions(mut work: Work, domain: &Remappers<'_>) -> Result<()> {
    let radio = work.bus.radio;
    let client = work.bus.client;
    let mut faults = 0;
    loop {
        if !domain.idle() {
            return Err("Intel WLAN DMA remapping enabled before startup");
        }
        let started = pit::elapsed_100ns();
        match execute(work) {
            Ok(None) => return Ok(()),
            Ok(Some(_)) if !client && !super::held() => return Ok(()),
            Ok(Some(_)) => faults = 0,
            // A cleanly stopped adapter may be started again. Quarantined
            // DMA pages, lost ownership and thermal cutoff stay final.
            Err(why) if client && ax200::restartable(why) => {
                if pit::elapsed_100ns().wrapping_sub(started) > 600_000_000 {
                    faults = 0;
                }
                faults += 1;
                super::failure(why);
                crate::serial_println!("Intel WLAN: firmware session ended: {}", why);
                if faults > 3 {
                    return Err(why);
                }
            }
            Err(why) => return Err(why),
        }
        super::phase(radio.location, 1);
        while super::held() {
            super::RESTING.store(true, core::sync::atomic::Ordering::Release);
            super::pause(5);
        }
        super::RESTING.store(false, core::sync::atomic::Ordering::Release);
        if crate::net::wifi::available() {
            return Err("Intel WLAN radio slot no longer available");
        }
        let bytes = super::load_image(radio.family)?;
        let plan = preflight::verify(radio.family, &bytes)?;
        let sections = plan
            .sections
            .as_ref()
            .ok_or("Intel WLAN missing restart image")?;
        let platform = super::platform_data(radio.family)?;
        let extra = match &platform {
            Some(pnvm) => Some((super::gen3::loader(&bytes)?, pnvm.as_slice())),
            None => None,
        };
        let mode = if client { ax200::Mode::Client } else { ax200::Mode::Scan };
        work = prepare(&radio, domain, sections, extra, mode)?;
    }
}

fn execute(work: Work) -> Result<Option<ax200::Info>> {
    use ax200::Bus;
    let Work { mut bus, context } = work;
    let radio = bus.radio;
    let command = bus.command;
    let (b, d, f) = radio.location;
    let config = |off| pci::pci_config_read32(b, d, f, off);
    if (context.is_station() && crate::net::wifi::available())
        || preflight::loader_candidate(radio.device, config)? != radio.candidate
        || config(4) as u16 != command
        || preflight::identify(radio.candidate, |reg| bus.read(reg))? != radio.family
    {
        return Err("Intel WLAN device changed before worker start");
    }
    // Mask INTx before the first reset, not just at bus-master enable.
    let result = if bus.master(false) {
        ax200::diagnose(&mut bus, context)
    } else {
        Err("Intel WLAN INTx masking failed")
    };
    if config(4) as u16 == command | 0x400 {
        pci::pci_config_write32(b, d, f, 4, u32::from(command));
    }
    if result.is_ok() && config(4) as u16 != command {
        return Err("Intel WLAN PCI state not restored");
    }
    result
}
