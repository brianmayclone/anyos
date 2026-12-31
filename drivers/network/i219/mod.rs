//! Intel 82577, 82579, I217, I218 and I219, single-queue polled Ethernet.
mod controller;
mod desktop;
mod pch;
use super::{dma::Ring, watch::{self, Sign}, NetworkDriver};
use crate::{
    arch::x86::{acpi::AcpiInfo, pad_host::DeviceMapping, pit},
    drivers::{pci::{self, PciDevice}, pci_msi},
    memory::physical::FrameAllocPolicy,
    sync::spinlock::Spinlock,
};
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};
use controller::{Controller, Queue, Stats};
use pch::Bus;

pub fn matches(p: &PciDevice) -> bool {
    p.vendor_id == 0x8086
        && (p.class_code, p.subclass, p.prog_if) == (2, 0, 0)
        && pch::name(p.device_id).is_some()
}

const BAR_LEN: usize = 0x6000;
type Bdf = (u8, u8, u8);
/// Registers for the interrupt handler, which must not take the lock.
static ARMED: AtomicU64 = AtomicU64::new(0);

fn interrupt(_vector: u8) {
    let base = ARMED.load(Ordering::Acquire);
    // SAFETY: the mapping of a registered adapter stays.
    if base != 0 && pch::received(unsafe { ((base + u64::from(pch::ICR)) as *const u32).read_volatile() }) && super::serves("i219") {
        crate::net::poll_primary_rx();
    }
}

static BOUND: Spinlock<Option<(Bdf, u16)>> = Spinlock::new(None);

struct Mmio {
    name: &'static str,
    family: pch::Family,
    regs: DeviceMapping,
    bdf: Bdf,
    original: u16,
}
impl Mmio {
    fn command(&self, cmd: u16) -> bool {
        let (b, d, f) = self.bdf;
        pci::pci_config_write32(b, d, f, 4, u32::from(cmd));
        pci::pci_config_read16(b, d, f, 4) == cmd
    }
    fn ptr(&self, reg: u32) -> *mut u32 {
        assert!((reg as usize) < BAR_LEN && reg & 3 == 0);
        (self.regs.base() + u64::from(reg)) as *mut u32
    }
}
impl Drop for Mmio {
    fn drop(&mut self) {
        self.command(self.original);
    }
}
impl Bus for Mmio {
    fn family(&self) -> pch::Family {
        self.family
    }
    fn read(&self, reg: u32) -> u32 {
        unsafe { self.ptr(reg).read_volatile() }
    }
    fn write(&mut self, reg: u32, value: u32) {
        unsafe { self.ptr(reg).write_volatile(value) }
    }
    fn set_bus_master(&mut self, enable: bool) -> bool {
        // Once the firmware rings have been surrendered, never restore its
        // old BME on failure or removal. The addresses no longer belong to it.
        let disabled = (self.original | 0x402) & !4;
        if !self.command(disabled | if enable { 4 } else { 0 }) {
            return false;
        }
        self.original &= !4;
        true
    }
    fn wait_us(&self, us: u64) {
        let start = pit::elapsed_100ns();
        for _ in 0..us * 1000 {
            if pit::elapsed_100ns().wrapping_sub(start) >= us * 10 {
                break;
            }
            core::hint::spin_loop();
        }
    }
}

impl NetworkDriver for Controller<Mmio> {
    fn name(&self) -> &str {
        self.bus.name
    }
    fn driver_name(&self) -> &str {
        "i219"
    }
    fn transmit(&mut self, data: &[u8]) -> bool {
        self.send(data)
    }
    fn get_mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link_up(&self) -> bool {
        self.link()
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        self.poll(out)
    }
    fn set_enabled(&mut self, on: bool) {
        self.enable(on)
    }
    fn is_enabled(&self) -> bool {
        self.enabled
    }
    fn get_stats(&self) -> Stats {
        self.stats
    }
    fn tend(&mut self, now: u32) -> bool {
        self.settle();
        let sign = self.sign();
        let due = self.watch.look(sign, now);
        if due {
            let why = if sign == Sign::Off { "had switched itself off" } else { "sent nothing for five seconds" };
            crate::serial_println!("[WARN] i219: the chip {}", why);
        }
        due
    }
    fn restart(&mut self) {
        let result = self.pause().and_then(|()| self.resume());
        // Without this the next look would take it for switched off on purpose.
        self.enabled |= result.is_err();
        crate::serial_println!("[WARN] i219: started anew: {:?}", result);
    }
    fn rest(&mut self) -> bool {
        match self.pause() {
            Ok(()) => true,
            Err(why) => {
                crate::serial_println!("i219: cannot rest: {}", why);
                false
            }
        }
    }
    fn wake(&mut self) -> bool {
        match self.resume() {
            Ok(()) => true,
            Err(why) => {
                crate::serial_verbose_println!("i219: not awake yet: {}", why);
                false
            }
        }
    }
}

/// Whether an adapter of this name belongs to this driver
pub(crate) fn named(name: &str) -> bool {
    pch::NAMES.contains(&name)
}

fn attach(p: &PciDevice, acpi: Option<&AcpiInfo>) -> pch::Result<()> {
    let bdf = (p.bus, p.device, p.function);
    let read = |offset| pci::pci_config_read32(p.bus, p.device, p.function, offset);
    let base = pch::pci_base(read).ok_or("PCI resource, power or interrupt state")?;
    if !super::dma_domain::identity_dma_available(acpi) {
        return Err("no verified DMA domain");
    }
    let regs = DeviceMapping::new(base, BAR_LEN).ok_or("BAR0 mapping failed")?;
    let rx = Queue::allocate_with(FrameAllocPolicy::LowIdentity).ok_or("RX allocation")?;
    let tx = Queue::allocate_with(FrameAllocPolicy::LowIdentity).ok_or("TX allocation")?;
    let original = read(4) as u16;
    if original == u16::MAX
        || read(0) != u32::from(p.vendor_id) | (u32::from(p.device_id) << 16)
        || pch::pci_base(read) != Some(base)
    {
        return Err("PCI identity or resources changed");
    }
    let bus = Mmio {
        name: pch::name(p.device_id).ok_or("unrecognized PCH")?,
        family: pch::family(p.device_id).ok_or("unrecognized PCH")?,
        regs,
        bdf,
        original,
    };
    let cmd = original | 0x402; // mask INTx, enable MMIO
    if !bus.command(cmd) {
        return Err("PCI command readback failed");
    }
    let mut line = alloc::string::String::new();
    for (name, value) in pch::found(&bus) {
        let _ = core::fmt::Write::write_fmt(&mut line, format_args!(" {name}={value:x}"));
    }
    crate::serial_println!("[i219] 8086:{:04x} from the firmware:{}", p.device_id, line);
    let mut nic = Controller::new(bus, rx, tx)?;
    let registers = nic.bus.regs.base();
    // Without it `net::worker` fetches the frames, a little later.
    let vector = pci_msi::enable_msi(p);
    nic.announces = vector.is_some();
    if let Some(vector) = vector {
        pci_msi::register_msi_handler(vector, interrupt);
    }
    if let Err(why) = nic.start() {
        if let Some(vector) = vector {
            pci_msi::disable_msi(p, vector);
        }
        return Err(why);
    }
    super::register(Box::new(nic));
    *BOUND.lock() = Some((bdf, p.device_id));
    ARMED.store(registers, Ordering::Release);
    Ok(())
}

pub fn init(acpi: Option<&AcpiInfo>) -> bool {
    let Some(p) = pci::devices().into_iter().find(matches) else {
        return false;
    };
    if BOUND.lock().is_some() {
        return false;
    }
    match attach(&p, acpi) {
        Ok(()) => {
            crate::serial_verbose_println!("  i219: 8086:{:04x} ready", p.device_id);
            true
        }
        Err(reason) => {
            crate::serial_println!("[WARN] i219: 8086:{:04x} not started: {}", p.device_id, reason);
            false
        }
    }
}
pub fn probe(p: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if !matches(p)
        || *BOUND.lock() != Some(((p.bus, p.device, p.function), p.device_id))
        || !super::serves("i219")
    {
        return None;
    }
    super::create_hal_driver(pch::name(p.device_id)?)
}
