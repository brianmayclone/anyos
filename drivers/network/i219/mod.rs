//! Intel Comet Lake I219-V (10), single-queue polled Ethernet.
mod controller;
mod pch;
use super::{dma::Ring, NetworkDriver};
use crate::{
    arch::x86::{acpi::AcpiInfo, pad_host::DeviceMapping, pit},
    drivers::pci::{self, PciDevice},
    memory::physical::FrameAllocPolicy,
    sync::spinlock::Spinlock,
};
use alloc::{boxed::Box, vec::Vec};
use controller::{Controller, Queue, Stats};
use pch::Bus;

const NAME: &str = "Intel Ethernet Connection (10) I219-V";
const BAR_LEN: usize = 0x6000;
type Bdf = (u8, u8, u8);
static BOUND: Spinlock<Option<Bdf>> = Spinlock::new(None);

struct Mmio {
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
        NAME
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
    let bus = Mmio {
        regs,
        bdf,
        original,
    };
    let cmd = original | 0x402; // mask INTx, enable MMIO
    if !bus.command(cmd) {
        return Err("PCI command readback failed");
    }
    let mut nic = Controller::new(bus, rx, tx)?;
    nic.start()?;
    if !super::register_wired_if_absent(Box::new(nic)) {
        return Err("primary NIC already installed");
    }
    *BOUND.lock() = Some(bdf);
    Ok(())
}

pub fn init(acpi: Option<&AcpiInfo>) -> bool {
    let Some(p) = pci::find_by_id(0x8086, 0x0d4f) else {
        return false;
    };
    if super::is_available() || BOUND.lock().is_some() {
        return false;
    }
    match attach(&p, acpi) {
        Ok(()) => {
            crate::serial_verbose_println!("  i219: {} ready (poll)", NAME);
            true
        }
        Err(reason) => {
            crate::serial_verbose_println!("  i219: skipped: {}", reason);
            false
        }
    }
}
pub fn probe(p: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if p.vendor_id != 0x8086
        || p.device_id != 0x0d4f
        || *BOUND.lock() != Some((p.bus, p.device, p.function))
        || !super::is_primary_driver("i219")
    {
        return None;
    }
    super::create_hal_driver(NAME)
}
