use alloc::vec::Vec;

use super::{exit_reason, virtio, xhci, VmExitInfo};

const PCI_CONFIG_ADDRESS: u16 = 0x0cf8;
const PCI_CONFIG_DATA_START: u16 = 0x0cfc;
const PCI_CONFIG_DATA_END: u16 = 0x0cff;

const PCI_ADDRESS_ENABLE: u32 = 0x8000_0000;
const PCI_VENDOR_INVALID: u32 = 0xffff_ffff;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PciBus {
    config_address: u32,
    devices: Vec<PciDevice>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct PciIoAction {
    pub read_value: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PciDevice {
    bus: u8,
    device: u8,
    function: u8,
    config: [u8; 256],
    writable_mask: [u8; 256],
    bars: [PciBar; 6],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct PciBar {
    offset: u8,
    value: u32,
    size_mask: u32,
    probe: bool,
}

const TRAINING_SLOT: u8 = 6;
const NETWORK_SLOTS: [u8; 2] = [5, 7];
/// Capability of a virtio device for interrupt messages
const MESSAGES: u8 = 0x90;
/// Place of the capability for a window, and the kind of its BAR
const WINDOW: u8 = 0xa0;
const WINDOW_KIND: u32 = 0xc;
const DISK_SLOTS: [u8; 3] = [8, 9, 10];
const CHANNEL_SLOT: u8 = 11;
const USB_SLOT: u8 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TrainingSlot {
    pub base: u64,
    pub dma: bool,
    /// Address and data of its interrupt message.
    pub msi: Option<(u32, u32)>,
}

/// Where a network card answers now and what it may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NetworkSlot {
    pub memory: Option<u64>,
    pub ports: Option<u16>,
    pub dma: bool,
    pub line: Option<u8>,
}

/// Where a device with messages answers now and what it may do. That is every
/// virtio device and the USB controller of `xhci.rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct VirtioSlot {
    pub base: Option<u64>,
    pub dma: bool,
    pub line: Option<u8>,
    /// Set if the driver wants messages instead, and false if not right now.
    pub messages: Option<bool>,
}

impl Default for PciBus {
    fn default() -> Self {
        let mut bus = Self {
            config_address: 0,
            devices: Vec::new(),
        };
        bus.devices.push(PciDevice::host_bridge());
        bus.devices.push(PciDevice::isa_bridge());
        bus.devices.push(PciDevice::piix_ide());
        bus.devices.push(PciDevice::piix_usb(0));
        bus.devices.push(PciDevice::piix_usb(1));
        bus.devices.push(PciDevice::power_management());
        bus.devices.push(PciDevice::bochs_vga());
        bus
    }
}

impl PciBus {
    /// Decode assigned bus-master I/O only while the IDE function is enabled.
    /// PCI command bit 2 is independently required for guest memory access.
    pub(super) fn ide_bus_master(&self) -> Option<(u16, bool)> {
        let dev = self.find_device(0, 1, 1)?;
        let base = u16::try_from(dev.bars[4].value).ok()? & !15;
        (dev.config[4] & 1 != 0 && base != 0 && !dev.bars[4].probe)
            .then_some((base, dev.config[4] & 4 != 0))
    }

    pub(super) fn add_adapter(&mut self) {
        self.devices.push(PciDevice::piix_usb(2));
    }

    pub(super) fn add_network(&mut self, index: usize) {
        self.devices.push(PciDevice::network(NETWORK_SLOTS[index]));
    }

    /// Where the guest placed the video memory, if it is switched on.
    pub(super) fn video_memory(&self) -> Option<u64> {
        let dev = self.find_device(0, 2, 0)?;
        let base = dev.bars[0].value & dev.bars[0].size_mask;
        (dev.config[4] & 2 != 0 && base != 0 && !dev.bars[0].probe).then_some(base as u64)
    }

    /// Replace the graphics card by the one of `virtio/gpu.rs`, which is also
    /// the old one until the guest has a driver.
    pub(super) fn use_virtio_graphics(&mut self) {
        if let Some(dev) = self.find_device_mut(0, 2, 0) {
            dev.write_ro16(0, 0x1af4);
            dev.write_ro16(2, 0x1050);
            dev.write_ro8(8, 1);
            dev.write_ro16(0x2c, 0x1af4);
            dev.write_ro16(0x2e, 0x1100);
            dev.write_rw16(4, 0, 0x407);
            dev.write_rw16(0x3c, 0x0100, 0xff);
            dev.add_virtio_registers(1, 2);
        }
    }

    /// Let the virtio graphics card show memory in a window of its own, which
    /// can be anywhere in 64 bits. `virtio/gpu.rs` says what is where in it.
    pub(super) fn add_graphics_window(&mut self) {
        if let Some(dev) = self.find_device_mut(0, 2, 0) {
            dev.add_window(4, virtio::gpu::WINDOW_ID, virtio::gpu::WINDOW_BYTES);
        }
    }

    /// Where the guest placed that window, if it is switched on.
    pub(super) fn graphics_window(&self) -> Option<u64> {
        let dev = self.find_device(0, 2, 0)?;
        let [low, high] = [dev.bars[4], dev.bars[5]];
        let base = (low.value & !15) as u64 | (high.value as u64) << 32;
        (dev.config[4] & 2 != 0 && high.size_mask != 0 && base != 0 && !low.probe && !high.probe).then_some(base)
    }

    /// Where the registers of the virtio graphics card are now.
    pub(super) fn graphics(&self) -> Option<VirtioSlot> {
        self.virtio(2, 1)
    }

    /// A disk of `virtio/disk.rs`.
    pub(super) fn add_disk(&mut self, index: usize) {
        self.devices.push(PciDevice::virtio(DISK_SLOTS[index], 0x1042, 1, 1));
    }

    /// The channel of `virtio/console.rs`.
    pub(super) fn add_channel(&mut self) {
        self.devices.push(PciDevice::virtio(CHANNEL_SLOT, 0x1043, 7, 6));
    }

    pub(super) fn channel(&self) -> Option<VirtioSlot> {
        self.virtio(CHANNEL_SLOT, 0)
    }

    /// In the slot of the other card, so that systems keep the name.
    pub(super) fn add_virtio_network(&mut self, index: usize) {
        self.devices.push(PciDevice::virtio(NETWORK_SLOTS[index], 0x1041, 2, 2));
    }

    pub(super) fn virtio_network(&self, index: usize) -> Option<VirtioSlot> {
        self.virtio(NETWORK_SLOTS[index], 0)
    }

    pub(super) fn disk(&self, index: usize) -> Option<VirtioSlot> {
        self.virtio(DISK_SLOTS[index], 0)
    }

    fn virtio(&self, slot: u8, bar: usize) -> Option<VirtioSlot> {
        self.with_messages(self.find_device(0, slot, 0).filter(|dev| read_u16(&dev.config, 0) == 0x1af4)?, bar)
    }

    /// The controller of `xhci.rs`.
    pub(super) fn add_fast_usb(&mut self) {
        self.devices.push(PciDevice::fast_usb());
    }

    pub(super) fn fast_usb(&self) -> Option<VirtioSlot> {
        self.with_messages(self.find_device(0, USB_SLOT, 0)?, 0)
    }

    fn with_messages(&self, dev: &PciDevice, bar: usize) -> Option<VirtioSlot> {
        let slot = dev.device;
        let bar = &dev.bars[bar];
        let control = read_u16(&dev.config, MESSAGES + 2);
        let irq = self.find_device(0, 1, 0)?.config[0x60 + (slot as usize - 1) % 4];
        let line = matches!(irq, 3..=7 | 9..=12 | 14..=15) && dev.config[5] & 4 == 0;
        Some(VirtioSlot {
            base: (dev.config[4] & 2 != 0 && bar.value != 0 && !bar.probe).then_some(bar.value.into()),
            dma: dev.config[4] & 4 != 0,
            line: line.then_some(irq),
            messages: (control & 0x8000 != 0).then_some(control & 0x4000 == 0),
        })
    }

    pub(super) fn network(&self, index: usize) -> Option<NetworkSlot> {
        let slot = NETWORK_SLOTS[index];
        let dev = self.find_device(0, slot, 0).filter(|dev| read_u16(&dev.config, 0) == 0x8086)?;
        let place = |index: usize, enable: u8, mask: u32| {
            let bar = &dev.bars[index];
            let base = bar.value & mask;
            (dev.config[4] & enable != 0 && base != 0 && !bar.probe).then_some(base)
        };
        let irq = self.find_device(0, 1, 0)?.config[0x60 + (slot as usize - 1) % 4];
        let line = matches!(irq, 3..=7 | 9..=12 | 14..=15) && dev.config[5] & 4 == 0;
        Some(NetworkSlot {
            memory: place(0, 2, !15).map(u64::from),
            ports: place(1, 1, 0xffc0).map(|port| port as u16),
            dma: dev.config[4] & 4 != 0,
            line: line.then_some(irq),
        })
    }

    pub(super) fn add_training(&mut self) {
        self.devices.push(PciDevice::training());
    }

    /// Where the training device answers now and what it may do.
    pub(super) fn training(&self) -> Option<TrainingSlot> {
        let dev = self.find_device(0, TRAINING_SLOT, 0)?;
        let bar = &dev.bars[0];
        let msi = (dev.config[0x42] & 1 != 0)
            .then(|| (read_u32(&dev.config, 0x44), read_u32(&dev.config, 0x4c)));
        (dev.config[4] & 2 != 0 && bar.value != 0 && !bar.probe).then_some(TrainingSlot {
            base: bar.value.into(),
            dma: dev.config[4] & 4 != 0,
            msi,
        })
    }

    pub(super) fn usb(&self, index: usize) -> Option<(u16, bool, Option<u8>)> {
        let dev = if index > 0 {
            self.find_device(0, 2 + index as u8, 0)?
        } else {
            self.find_device(0, 1, 2)?
        };
        let base = u16::try_from(dev.bars[4].value).ok()? & !31;
        let irq = self.find_device(0, 1, 0)?.config[*[0x63, 0x62, 0x63].get(index)?];
        let line =
            (matches!(irq, 3..=7 | 9..=12 | 14..=15) && dev.config[5] & 4 == 0).then_some(irq);
        (dev.config[4] & 1 != 0 && base != 0 && !dev.bars[4].probe).then_some((
            base,
            dev.config[4] & 4 != 0,
            line,
        ))
    }

    pub(super) fn io_action(&mut self, exit: &VmExitInfo) -> Option<PciIoAction> {
        if exit.reason != exit_reason::IO_INSTRUCTION || !is_pci_config_port(exit.io_port) {
            return None;
        }

        if exit.is_read != 0 {
            return Some(PciIoAction {
                read_value: Some(self.read_port(exit.io_port, exit.access_size)),
            });
        }

        self.write_port(exit.io_port, exit.access_size, exit.io_data as u32);
        Some(PciIoAction { read_value: None })
    }

    fn read_port(&self, port: u16, access_size: u8) -> u32 {
        if port == PCI_CONFIG_ADDRESS {
            return mask_width(self.config_address, access_size);
        }

        let Some((bus, device, function, offset)) = self.selected_offset(port) else {
            return mask_width(PCI_VENDOR_INVALID, access_size);
        };
        let value = self
            .find_device(bus, device, function)
            .map(|dev| dev.read_config(offset) >> ((offset & 3) * 8))
            .unwrap_or(PCI_VENDOR_INVALID);
        mask_width(value, access_size)
    }

    fn write_port(&mut self, port: u16, access_size: u8, value: u32) {
        if port == PCI_CONFIG_ADDRESS {
            self.config_address = merge_width(self.config_address, 0, access_size, value);
            return;
        }

        let Some((bus, device, function, offset)) = self.selected_offset(port) else {
            return;
        };
        if let Some(dev) = self.find_device_mut(bus, device, function) {
            dev.write_config(offset, access_size, value);
        }
    }

    fn selected_offset(&self, port: u16) -> Option<(u8, u8, u8, u8)> {
        if (self.config_address & PCI_ADDRESS_ENABLE) == 0 {
            return None;
        }
        if !(PCI_CONFIG_DATA_START..=PCI_CONFIG_DATA_END).contains(&port) {
            return None;
        }

        let bus = ((self.config_address >> 16) & 0xff) as u8;
        let device = ((self.config_address >> 11) & 0x1f) as u8;
        let function = ((self.config_address >> 8) & 0x7) as u8;
        let register = (self.config_address & 0xfc) as u8;
        let port_offset = (port - PCI_CONFIG_DATA_START) as u8;
        Some((bus, device, function, register.wrapping_add(port_offset)))
    }

    fn find_device(&self, bus: u8, device: u8, function: u8) -> Option<&PciDevice> {
        self.devices
            .iter()
            .find(|dev| dev.bus == bus && dev.device == device && dev.function == function)
    }

    fn find_device_mut(&mut self, bus: u8, device: u8, function: u8) -> Option<&mut PciDevice> {
        self.devices
            .iter_mut()
            .find(|dev| dev.bus == bus && dev.device == device && dev.function == function)
    }
}

impl PciDevice {
    fn host_bridge() -> Self {
        let mut dev = Self::new(0, 0, 0);
        dev.write_ro16(0x00, 0x8086);
        dev.write_ro16(0x02, 0x1237);
        dev.write_ro8(0x08, 0x02);
        dev.write_ro8(0x0a, 0x00);
        dev.write_ro8(0x0b, 0x06);
        dev
    }

    fn isa_bridge() -> Self {
        let mut dev = Self::new(0, 1, 0);
        dev.write_ro16(0x00, 0x8086);
        dev.write_ro16(0x02, 0x7000);
        // Ports, memory and bus access cannot be switched off. UEFI looks for
        // the keyboard only behind a bridge that has them on.
        dev.write_ro16(0x04, 0x0007);
        dev.write_ro16(0x06, 0x0200);
        dev.write_ro8(0x08, 0x00);
        dev.write_ro8(0x0a, 0x01);
        dev.write_ro8(0x0b, 0x06);
        dev.write_ro8(0x0e, 0x80);
        // BIOS/ACPI programs PIRQ A through D in the ISA bridge.
        dev.write_rw32(0x60, 0x0b0b0a0a, 0x8f8f8f8f);
        dev
    }

    fn piix_ide() -> Self {
        // Both channels always decode the compatibility-mode ports.
        let mut dev = Self::new(0, 1, 1);
        dev.write_ro16(0, 0x8086);
        dev.write_ro16(2, 0x7010);
        dev.write_rw16(4, 1, 5);
        dev.write_ro8(9, 0x80);
        dev.write_rw32(0x20, 1, 0xffff_fff0);
        dev.bars[4] = PciBar {
            offset: 0x20,
            value: 1,
            size_mask: 0xffff_fff1,
            probe: false,
        };
        dev.write_ro8(0x0a, 1);
        dev.write_ro8(0x0b, 1);
        dev.write_rw16(0x40, 0x8000, 0xffff);
        dev.write_rw16(0x42, 0x8000, 0xffff);
        dev
    }

    fn piix_usb(index: u8) -> Self {
        let mut dev = if index > 0 {
            Self::new(0, 2 + index, 0)
        } else {
            Self::new(0, 1, 2)
        };
        dev.write_ro16(0, 0x8086);
        dev.write_ro16(2, 0x7020);
        dev.write_rw16(4, 0, 0x405);
        dev.write_ro8(8, 1);
        dev.write_ro8(10, 3);
        dev.write_ro8(11, 12);
        dev.write_rw32(0x20, 1, 0xffff_ffe0);
        dev.bars[4] = PciBar {
            offset: 0x20,
            value: 1,
            size_mask: 0xffff_ffe1,
            probe: false,
        };
        dev.write_rw16(0x3c, if index > 0 { 0x010b } else { 0x040b }, 255);
        dev.write_ro8(0x60, 0x10);
        dev.write_rw16(0xc0, 0, 0x2000);
        dev
    }

    fn power_management() -> Self {
        // PIIX4 ACPI PM function. The firmware programs PMBA during POST.
        let mut dev = Self::new(0, 1, 3);
        dev.write_ro16(0, 0x8086);
        dev.write_ro16(2, 0x7113);
        dev.write_rw16(4, 1, 1);
        dev.write_ro8(8, 3);
        dev.write_ro8(0x0a, 0x80);
        dev.write_ro8(0x0b, 6);
        dev.write_ro8(0x3c, 9);
        dev.write_ro8(0x3d, 1);
        dev.write_rw32(0x40, 0xb001, 0xffc0);
        dev.write_rw16(0x80, 1, 1);
        dev
    }

    fn bochs_vga() -> Self {
        let mut dev = Self::new(0, 2, 0);
        dev.write_ro16(0x00, 0x1234);
        dev.write_ro16(0x02, 0x1111);
        dev.write_rw16(0x04, 0x0000, 0x0007);
        dev.write_ro16(0x06, 0x0010);
        dev.write_ro8(0x08, 0x02);
        dev.write_ro8(0x0a, 0x00);
        dev.write_ro8(0x0b, 0x03);
        dev.write_ro8(0x0e, 0x00);
        dev.write_rw32(0x10, 0xfd00_0000, 0xff00_0000);
        dev.write_ro16(0x2c, 0x1234);
        dev.write_ro16(0x2e, 0x1111);
        dev.bars[0] = PciBar {
            offset: 0x10,
            value: 0xfd00_0000,
            size_mask: 0xff00_0000,
            probe: false,
        };
        dev
    }

    /// The card of `e1000.rs`: 128 KiB of registers, also through 64 ports.
    fn network(slot: u8) -> Self {
        let mut dev = Self::new(0, slot, 0);
        dev.write_ro16(0, 0x8086);
        dev.write_ro16(2, 0x100e);
        dev.write_rw16(4, 0, 0x407);
        dev.write_ro8(8, 2);
        dev.write_ro8(0x0b, 2);
        dev.write_ro16(0x2c, 0x8086);
        dev.write_ro16(0x2e, 0x001e);
        dev.write_rw16(0x3c, 0x0100, 0xff);
        dev.write_rw32(0x10, 0, 0xfffe_0000);
        dev.bars[0] = PciBar { offset: 0x10, value: 0, size_mask: 0xfffe_0000, probe: false };
        dev.write_rw32(0x14, 1, 0xffff_ffc0);
        dev.bars[1] = PciBar { offset: 0x14, value: 1, size_mask: 0xffff_ffc1, probe: false };
        dev
    }

    /// The device of `training.rs`: 1 MiB of registers and one MSI vector.
    fn training() -> Self {
        let mut dev = Self::new(0, TRAINING_SLOT, 0);
        dev.write_ro16(0, 0x1234);
        dev.write_ro16(2, 0x11e8);
        dev.write_rw16(4, 0, 0x406);
        dev.write_ro16(6, 0x10);
        dev.write_ro8(8, 0x10);
        dev.write_ro8(0x0b, 0xff);
        dev.write_rw32(0x10, 0, 0xfff0_0000);
        dev.bars[0] = PciBar { offset: 0x10, value: 0, size_mask: 0xfff0_0000, probe: false };
        dev.write_ro8(0x34, 0x40);
        dev.write_rw32(0x40, 0x0080_0005, 0x0001_0000);
        dev.write_rw32(0x44, 0, !3);
        dev.write_rw32(0x48, 0, !0);
        dev.write_rw32(0x4c, 0, 0xffff);
        dev
    }

    /// The controller of `xhci.rs` with its one message. Systems have a driver
    /// for every controller of this class.
    fn fast_usb() -> Self {
        let mut dev = Self::new(0, USB_SLOT, 0);
        dev.write_ro16(0, 0x1b36);
        dev.write_ro16(2, 0x000d);
        dev.write_rw16(4, 0, 0x406);
        dev.write_ro16(6, 0x10);
        dev.write_ro8(8, 1);
        dev.write_ro8(9, 0x30);
        dev.write_ro8(10, 3);
        dev.write_ro8(11, 12);
        dev.write_ro16(0x2c, 0x1af4);
        dev.write_ro16(0x2e, 0x1100);
        dev.write_rw16(0x3c, 0x0100, 0xff);
        let size_mask = !(xhci::BYTES as u32 - 1);
        dev.write_rw32(0x10, 0, size_mask);
        dev.bars[0] = PciBar { offset: 0x10, value: 0, size_mask, probe: false };
        // USB 3.0 and the usual length of a frame
        dev.write_ro16(0x60, 0x2030);
        dev.write_ro8(0x34, MESSAGES);
        dev.write_ro16(MESSAGES, 0x11);
        dev.write_rw16(MESSAGES + 2, 0, 0xc000);
        dev.write_ro32(MESSAGES + 4, xhci::MESSAGES);
        dev.write_ro32(MESSAGES + 8, xhci::WAITING);
        dev
    }

    /// A virtio device of its own, not one that is also something else.
    fn virtio(slot: u8, kind: u16, class: u8, queues: u16) -> Self {
        let mut dev = Self::new(0, slot, 0);
        dev.write_ro16(0, 0x1af4);
        dev.write_ro16(2, kind);
        dev.write_rw16(4, 0, 0x406);
        dev.write_ro8(8, 1);
        dev.write_ro8(0x0b, class);
        dev.write_ro16(0x2c, 0x1af4);
        dev.write_ro16(0x2e, 0x1100);
        dev.write_rw16(0x3c, 0x0100, 0xff);
        dev.add_virtio_registers(0, queues);
        dev
    }

    /// Add the registers of a virtio device, and say in which part of the BAR
    /// each group of them is.
    fn add_virtio_registers(&mut self, bar: u8, queues: u16) {
        let (offset, size_mask) = (0x10 + 4 * bar, !(virtio::BYTES as u32 - 1));
        self.write_rw32(offset, 0, size_mask);
        self.bars[bar as usize] = PciBar { offset, value: 0, size_mask, probe: false };
        let places = [(1, virtio::COMMON), (3, virtio::INTERRUPT), (4, virtio::DEVICE), (2, virtio::NOTIFY)];
        self.write_ro16(6, 0x10);
        self.write_ro8(0x34, 0x40);
        for (index, (kind, offset)) in places.into_iter().enumerate() {
            let at = 0x40 + 0x10 * index as u8;
            let last = index + 1 == places.len();
            // Vendor capability, next one, length, kind
            self.write_ro8(at, 9);
            self.write_ro8(at + 1, if last { 0 } else { at + 0x10 });
            self.write_ro8(at + 2, if last { 20 } else { 16 });
            self.write_ro8(at + 3, kind);
            self.write_ro8(at + 4, bar);
            write_u32(&mut self.config, at + 8, offset);
            write_u32(&mut self.config, at + 12, 0x1000);
        }
        write_u32(&mut self.config, 0x80, virtio::NOTIFY_STEP);
        // One message for each queue and one for changes of the device
        self.write_ro8(0x71, MESSAGES);
        self.write_ro16(MESSAGES, 0x11);
        self.write_rw16(MESSAGES + 2, queues, 0xc000);
        write_u32(&mut self.config, MESSAGES + 4, virtio::MESSAGES | bar as u32);
        write_u32(&mut self.config, MESSAGES + 8, virtio::WAITING | bar as u32);
    }

    /// Add shared memory (chapter 4.1.4.7) of `bytes`, a power of two of at
    /// least 4 GiB, in a BAR of 64 bits. It goes in front of the capabilities.
    fn add_window(&mut self, bar: u8, id: u8, bytes: u64) {
        let offset = 0x10 + 4 * bar;
        // The low half has no address bits, only its kind: 64 bits, prefetchable.
        self.write_ro32(offset, WINDOW_KIND);
        self.bars[bar as usize] = PciBar { offset, value: WINDOW_KIND, size_mask: WINDOW_KIND, probe: false };
        let size_mask = !((bytes >> 32) as u32 - 1);
        self.write_rw32(offset + 4, 0, size_mask);
        self.bars[bar as usize + 1] = PciBar { offset: offset + 4, value: 0, size_mask, probe: false };
        let next = self.config[0x34];
        for (at, value) in [9, next, 24, 8, bar, id].into_iter().enumerate() {
            self.write_ro8(WINDOW + at as u8, value);
        }
        self.write_ro32(WINDOW + 12, bytes as u32);
        self.write_ro32(WINDOW + 20, (bytes >> 32) as u32);
        self.write_ro8(0x34, WINDOW);
    }

    fn new(bus: u8, device: u8, function: u8) -> Self {
        Self {
            bus,
            device,
            function,
            config: [0; 256],
            writable_mask: [0; 256],
            bars: [PciBar::default(); 6],
        }
    }

    fn read_config(&self, offset: u8) -> u32 {
        let base = (offset & 0xfc) as usize;
        if let Some(bar) = self.probed_bar(base as u8) {
            return bar.size_mask;
        }
        u32::from_le_bytes([
            self.config[base],
            self.config[base + 1],
            self.config[base + 2],
            self.config[base + 3],
        ])
    }

    fn write_config(&mut self, offset: u8, access_size: u8, value: u32) {
        let base = (offset & 0xfc) as usize;
        let shift = ((offset & 3) * 8) as u32;
        let bytes = value.to_le_bytes();
        let count = access_size.min(4) as usize;

        if self.write_bar_probe(offset, access_size, value) {
            return;
        }

        for index in 0..count {
            let cfg_index = base + ((shift as usize / 8) + index);
            if cfg_index >= self.config.len() {
                break;
            }
            let mask = self.writable_mask[cfg_index];
            self.config[cfg_index] = (self.config[cfg_index] & !mask) | (bytes[index] & mask);
        }

        self.sync_bar_values();
    }

    fn write_bar_probe(&mut self, offset: u8, access_size: u8, value: u32) -> bool {
        if access_size != 4 {
            return false;
        }
        let Some(bar) = self
            .bars
            .iter_mut()
            .find(|bar| bar.offset == offset && bar.size_mask != 0)
        else {
            return false;
        };

        if value == 0xffff_ffff {
            bar.probe = true;
            return true;
        }

        bar.probe = false;
        // The lowest bits say what kind of BAR it is and cannot be written.
        let at = offset as usize;
        let writable = u32::from_le_bytes([0, 1, 2, 3].map(|i| self.writable_mask[at + i]));
        bar.value = value & writable | read_u32(&self.config, offset) & !writable;
        write_u32(&mut self.config, offset, bar.value);
        true
    }

    fn probed_bar(&self, offset: u8) -> Option<PciBar> {
        self.bars
            .iter()
            .copied()
            .find(|bar| bar.offset == offset && bar.probe)
    }

    fn sync_bar_values(&mut self) {
        let mut updates = [(0u8, 0u32); 6];
        let mut count = 0usize;
        for bar in self.bars.iter_mut().filter(|bar| bar.size_mask != 0) {
            let raw = read_u32(&self.config, bar.offset);
            bar.value = raw & bar.size_mask;
            updates[count] = (bar.offset, bar.value);
            count += 1;
        }
        for (offset, value) in updates.iter().copied().take(count) {
            write_u32(&mut self.config, offset, value);
        }
    }

    fn write_ro8(&mut self, offset: u8, value: u8) {
        self.config[offset as usize] = value;
    }

    fn write_ro16(&mut self, offset: u8, value: u16) {
        let bytes = value.to_le_bytes();
        self.write_ro8(offset, bytes[0]);
        self.write_ro8(offset + 1, bytes[1]);
    }

    fn write_rw16(&mut self, offset: u8, value: u16, mask: u16) {
        self.write_ro16(offset, value);
        let bytes = mask.to_le_bytes();
        self.writable_mask[offset as usize] = bytes[0];
        self.writable_mask[offset as usize + 1] = bytes[1];
    }

    fn write_rw32(&mut self, offset: u8, value: u32, mask: u32) {
        write_u32(&mut self.config, offset, value);
        let bytes = mask.to_le_bytes();
        self.writable_mask[offset as usize..offset as usize + 4].copy_from_slice(&bytes);
    }

    fn write_ro32(&mut self, offset: u8, value: u32) {
        write_u32(&mut self.config, offset, value);
    }
}

fn is_pci_config_port(port: u16) -> bool {
    port == PCI_CONFIG_ADDRESS || (PCI_CONFIG_DATA_START..=PCI_CONFIG_DATA_END).contains(&port)
}

fn mask_width(value: u32, access_size: u8) -> u32 {
    match access_size {
        1 => value & 0xff,
        2 => value & 0xffff,
        _ => value,
    }
}

fn merge_width(original: u32, offset: u8, access_size: u8, value: u32) -> u32 {
    let shift = ((offset & 3) * 8) as u32;
    let mask = match access_size {
        1 => 0xffu32,
        2 => 0xffffu32,
        _ => 0xffff_ffffu32,
    } << shift;
    (original & !mask) | ((value << shift) & mask)
}

fn read_u16(config: &[u8; 256], offset: u8) -> u16 {
    u16::from_le_bytes([config[offset as usize], config[offset as usize + 1]])
}

fn read_u32(buffer: &[u8; 256], offset: u8) -> u32 {
    let base = offset as usize;
    u32::from_le_bytes([
        buffer[base],
        buffer[base + 1],
        buffer[base + 2],
        buffer[base + 3],
    ])
}

fn write_u32(buffer: &mut [u8; 256], offset: u8, value: u32) {
    let base = offset as usize;
    buffer[base..base + 4].copy_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::{PciBus, PCI_CONFIG_ADDRESS, PCI_CONFIG_DATA_START};
    use crate::vm::{exit_reason, VmExitInfo};

    fn outl(bus: &mut PciBus, port: u16, value: u32) {
        let _ = bus.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: port,
            access_size: 4,
            io_data: value as u64,
            ..VmExitInfo::default()
        });
    }

    fn inl(bus: &mut PciBus, port: u16) -> u32 {
        bus.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: port,
            access_size: 4,
            is_read: 1,
            ..VmExitInfo::default()
        })
        .unwrap()
        .read_value
        .unwrap()
    }

    #[test]
    fn enumerates_attached_display_and_second_uhci() {
        let mut bus = PciBus::default();
        outl(&mut bus, PCI_CONFIG_ADDRESS, 0x8000_1000);
        assert_eq!(inl(&mut bus, PCI_CONFIG_DATA_START), 0x1111_1234);

        outl(&mut bus, PCI_CONFIG_ADDRESS, 0x8000_2000);
        assert_eq!(inl(&mut bus, PCI_CONFIG_DATA_START), u32::MAX);

        outl(&mut bus, PCI_CONFIG_ADDRESS, 0x8000_1800);
        assert_eq!(inl(&mut bus, PCI_CONFIG_DATA_START), 0x7020_8086);
    }

    #[test]
    fn the_usb_controller_says_what_it_is() {
        let mut bus = PciBus::default();
        assert_eq!(bus.fast_usb(), None);
        bus.add_fast_usb();
        let mut write = |reg: u32, value| {
            outl(&mut bus, PCI_CONFIG_ADDRESS, 0x8000_6000 | reg);
            let old = inl(&mut bus, PCI_CONFIG_DATA_START);
            outl(&mut bus, PCI_CONFIG_DATA_START, value);
            (old, bus.fast_usb().unwrap())
        };
        assert_eq!(write(8, u32::MAX).0, 0x0c03_3001);
        write(0x10, 0xe010_1234);
        let slot = write(4, 6).1;
        assert_eq!((slot.base, slot.dma, slot.line, slot.messages), (Some(0xe010_0000), true, Some(11), None));
        assert_eq!(write(0x90, 0x8000_0000).0, 0x11);
        assert_eq!(write(0, 0).1.messages, Some(true));
    }

    #[test]
    fn the_window_of_the_graphics_card_can_be_anywhere() {
        let mut bus = PciBus::default();
        bus.use_virtio_graphics();
        assert_eq!(bus.graphics_window(), None);
        bus.add_graphics_window();
        let read = |bus: &mut PciBus, at: u32| {
            outl(bus, PCI_CONFIG_ADDRESS, 0x8000_1000 | at);
            inl(bus, PCI_CONFIG_DATA_START)
        };
        let write = |bus: &mut PciBus, at: u32, value: u32| {
            outl(bus, PCI_CONFIG_ADDRESS, 0x8000_1000 | at);
            outl(bus, PCI_CONFIG_DATA_START, value);
        };
        // The new capability comes first and leads to the others.
        assert_eq!((read(&mut bus, 0x34) & 0xff, read(&mut bus, 0xa0)), (0xa0, 0x0818_4009));
        assert_eq!(read(&mut bus, 0xa4), 0x0104);
        let bytes = read(&mut bus, 0xac) as u64 | (read(&mut bus, 0xb4) as u64) << 32;
        assert_eq!(bytes, crate::vm::virtio::gpu::WINDOW_BYTES);
        // A driver asks for the size of both halves.
        write(&mut bus, 0x20, u32::MAX);
        write(&mut bus, 0x24, u32::MAX);
        let size = read(&mut bus, 0x20) as u64 | (read(&mut bus, 0x24) as u64) << 32;
        assert_eq!((size & 15, !(size & !15) + 1), (0xc, bytes));
        // Switched off, half written, then complete
        write(&mut bus, 0x20, 0);
        write(&mut bus, 4, 2);
        assert_eq!(bus.graphics_window(), None);
        write(&mut bus, 0x24, 0x30);
        assert_eq!(bus.graphics_window(), Some(0x30 << 32));
        assert_eq!(read(&mut bus, 0x20), 0xc);
        write(&mut bus, 4, 0);
        assert_eq!(bus.graphics_window(), None);
        assert_eq!(bus.graphics().unwrap().base, None);
    }

    #[test]
    fn virtio_graphics_say_where_their_registers_are() {
        let mut bus = PciBus::default();
        assert_eq!(bus.graphics(), None);
        bus.use_virtio_graphics();
        let read = |bus: &mut PciBus, at: u32| {
            outl(bus, PCI_CONFIG_ADDRESS, 0x8000_1000 | at);
            inl(bus, PCI_CONFIG_DATA_START)
        };
        assert_eq!(read(&mut bus, 0), 0x1050_1af4);
        let (mut at, mut kinds) = (read(&mut bus, 0x34) & 0xff, alloc::vec::Vec::new());
        while at != 0 {
            let head = read(&mut bus, at);
            if head & 0xff == 0x11 {
                assert_eq!((head >> 16, read(&mut bus, at + 4), read(&mut bus, at + 8)), (2, 0x4001, 0x5001));
                break;
            }
            assert_eq!((head & 0xff, read(&mut bus, at + 4)), (9, 1));
            kinds.push((head >> 24, read(&mut bus, at + 8)));
            at = head >> 8 & 0xff;
        }
        assert_eq!(kinds, [(1, 0), (3, 0x1000), (4, 0x2000), (2, 0x3000)]);
        // It answers only where and when the guest wants it.
        outl(&mut bus, PCI_CONFIG_ADDRESS, 0x8000_1014);
        outl(&mut bus, PCI_CONFIG_DATA_START, u32::MAX);
        assert_eq!(inl(&mut bus, PCI_CONFIG_DATA_START), !0x7fff);
        outl(&mut bus, PCI_CONFIG_DATA_START, 0xe000_1234);
        assert_eq!(bus.graphics().unwrap().base, None);
        outl(&mut bus, PCI_CONFIG_ADDRESS, 0x8000_1004);
        outl(&mut bus, PCI_CONFIG_DATA_START, 6);
        let slot = bus.graphics().unwrap();
        assert_eq!((slot.base, slot.dma, slot.line), (Some(0xe000_0000), true, Some(10)));
        for (control, messages) in [(0, None), (0x8000, Some(true)), (0xc000, Some(false))] {
            outl(&mut bus, PCI_CONFIG_ADDRESS, 0x8000_1090);
            outl(&mut bus, PCI_CONFIG_DATA_START, control << 16);
            assert_eq!(bus.graphics().unwrap().messages, messages);
        }
    }

    #[test]
    fn piix_bus_master_decode_follows_bar_and_command() {
        let mut bus = PciBus::default();
        assert_eq!(bus.ide_bus_master(), None);
        outl(&mut bus, PCI_CONFIG_ADDRESS, 0x8000_0920);
        outl(&mut bus, PCI_CONFIG_DATA_START, u32::MAX);
        assert_eq!(inl(&mut bus, PCI_CONFIG_DATA_START), 0xffff_fff1);
        assert_eq!(bus.ide_bus_master(), None);
        outl(&mut bus, PCI_CONFIG_DATA_START, 0xc00f);
        assert_eq!(bus.ide_bus_master(), Some((0xc000, false)));
        outl(&mut bus, PCI_CONFIG_ADDRESS, 0x8000_0904);
        outl(&mut bus, PCI_CONFIG_DATA_START, 5);
        assert_eq!(bus.ide_bus_master(), Some((0xc000, true)));
        outl(&mut bus, PCI_CONFIG_DATA_START, 4);
        assert_eq!(bus.ide_bus_master(), None);
    }

    #[test]
    fn supports_bar_size_probe_and_restore() {
        let mut bus = PciBus::default();
        outl(&mut bus, PCI_CONFIG_ADDRESS, 0x8000_1010);
        assert_eq!(inl(&mut bus, PCI_CONFIG_DATA_START), 0xfd00_0000);

        outl(&mut bus, PCI_CONFIG_DATA_START, 0xffff_ffff);
        assert_eq!(inl(&mut bus, PCI_CONFIG_DATA_START), 0xff00_0000);

        outl(&mut bus, PCI_CONFIG_DATA_START, 0xfe00_0000);
        assert_eq!(inl(&mut bus, PCI_CONFIG_DATA_START), 0xfe00_0000);
    }

    #[test]
    fn a_network_card_answers_where_the_guest_puts_it() {
        let mut bus = PciBus::default();
        assert_eq!(bus.network(0), None);
        bus.add_network(0);
        let mut write = |reg: u32, value| {
            outl(&mut bus, PCI_CONFIG_ADDRESS, 0x8000_2800 | reg);
            outl(&mut bus, PCI_CONFIG_DATA_START, value);
            bus.network(0).unwrap()
        };
        let slot = write(0x10, 0xe012_3456);
        assert_eq!((slot.memory, slot.ports, slot.dma, slot.line), (None, None, false, Some(10)));
        write(0x14, 0xc07f);
        let slot = write(4, 7);
        assert_eq!((slot.memory, slot.ports, slot.dma), (Some(0xe012_0000), Some(0xc040), true));
        assert_eq!(write(4, 0x407).line, None);
        assert_eq!(write(0x10, u32::MAX).memory, None);
        assert_eq!(bus.network(1), None);
        bus.add_virtio_network(1);
        assert_eq!((bus.network(1), bus.virtio_network(0)), (None, None));
        let slot = bus.virtio_network(1).unwrap();
        assert_eq!((slot.base, slot.dma, slot.messages), (None, false, None));
    }

    #[test]
    fn the_training_device_answers_once_it_is_set_up() {
        let mut bus = PciBus::default();
        assert_eq!(bus.training(), None);
        bus.add_training();
        let mut write = |reg: u32, value| {
            outl(&mut bus, PCI_CONFIG_ADDRESS, 0x8000_3000 | reg);
            outl(&mut bus, PCI_CONFIG_DATA_START, value);
            bus.training()
        };
        assert_eq!(write(0x10, 0xfe00_0000), None);
        let slot = super::TrainingSlot { base: 0xfe00_0000, dma: false, msi: None };
        assert_eq!(write(4, 2), Some(slot));
        assert_eq!(write(0x10, u32::MAX), None);
        write(0x10, 0xfe00_0000);
        write(0x44, 0xfee0_1000);
        write(0x4c, 0x55);
        let ready = super::TrainingSlot { dma: true, msi: Some((0xfee0_1000, 0x55)), ..slot };
        write(0x40, 0x0081_0005);
        assert_eq!(write(4, 6), Some(ready));
    }
}
