// SPDX-License-Identifier: BSD-3-Clause
//! 8852BE PCI host interface. Register and descriptor layouts follow
//! Linux rtw89 pci.c/pci.h and rtw8852be.c (GPL-2.0 OR BSD-3-Clause).
use super::super::dma::Ring;
use crate::arch::x86::{acpi::AcpiInfo, pad_host::DeviceMapping, pit};
use crate::drivers::pci::PciDevice;
use crate::drivers::{pci, pci_msi};
use crate::memory::physical::FrameAllocPolicy;
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;
use core::sync::atomic::{fence, AtomicBool, Ordering};

const SLOTS: usize = 32;
const BUFFER: usize = 4096;
// AX BB and RF direct access extends through offset 0x1ffff. The
// documented 1 MiB register BAR is mapped only over the required span.
const APERTURE: usize = 128 * 1024;
const INIT: u32 = 0x1000;
const STOP: u32 = 0x1010;
const BUSY: u32 = 0x101c;
const TX_HCI: u32 = 1 << 11;
const RX_HCI: u32 = 1 << 13;
const STOP_IO: u32 = 1 << 20;
const STOP_WP: u32 = 1 << 19;
const STOP_ALL_TX: u32 = 0x7ff00;
const STOP_FW: u32 = 1 << 18;
const STOP_RX: u32 = 3;
const IRQ_MASK: u32 = 0x10b0;
const IRQ_STATUS: u32 = 0x10b4;
const IRQ_EVENTS: u32 = (1 << 0) | (1 << 2) | (1 << 13);
const DMA_HALT: u32 = 0x007f_ff03;

#[repr(C)]
#[derive(Clone, Copy)]
struct Descriptor {
    length: u16,
    flags: u16,
    address: u32,
}

#[derive(Clone, Copy)]
struct Registers {
    count: u32,
    index: u32,
    base: u32,
    ram: u32,
    ram_value: u32,
}

const TX_CHANNELS: [u8; 7] = [0, 1, 2, 3, 8, 9, 12];
const TX_REGS: [Registers; 7] = [
    Registers {
        count: 0x1024,
        index: 0x1058,
        base: 0x1110,
        ram: 0x1200,
        ram_value: 0x020500,
    },
    Registers {
        count: 0x1026,
        index: 0x105c,
        base: 0x1118,
        ram: 0x1204,
        ram_value: 0x020505,
    },
    Registers {
        count: 0x1028,
        index: 0x1060,
        base: 0x1120,
        ram: 0x1208,
        ram_value: 0x02050a,
    },
    Registers {
        count: 0x102a,
        index: 0x1064,
        base: 0x1128,
        ram: 0x120c,
        ram_value: 0x02050f,
    },
    Registers {
        count: 0x1034,
        index: 0x1078,
        base: 0x1150,
        ram: 0x1220,
        ram_value: 0x010414,
    },
    Registers {
        count: 0x1036,
        index: 0x107c,
        base: 0x1158,
        ram: 0x1224,
        ram_value: 0x010418,
    },
    Registers {
        count: 0x1038,
        index: 0x1080,
        base: 0x1160,
        ram: 0x1228,
        ram_value: 0x01041c,
    },
];
const RX_REGS: [Registers; 2] = [
    Registers {
        count: 0x1020,
        index: 0x1050,
        base: 0x1100,
        ram: 0,
        ram_value: 0,
    },
    Registers {
        count: 0x1022,
        index: 0x1054,
        base: 0x1108,
        ram: 0,
        ram_value: 0,
    },
];

struct Queue {
    ring: Ring<Descriptor, SLOTS>,
    next: usize,
    pending: [bool; SLOTS],
}
impl Queue {
    fn new() -> Option<Self> {
        let ring = Ring::allocate_with(FrameAllocPolicy::LowIdentity)?;
        if ring.dma_base() > u32::MAX as u64
            || (0..SLOTS).any(|i| ring.buffer_address(i) > u32::MAX as u64)
        {
            return None;
        }
        Some(Self {
            ring,
            next: 0,
            pending: [false; SLOTS],
        })
    }
}

pub struct RxPacket {
    /// Packet type 0 = 802.11, 10 = C2H firmware event.
    pub packet_type: u8,
    pub bytes: Vec<u8>,
    pub descriptor: [u8; 32],
}

fn queue_channel(qsel: u8) -> Option<u8> {
    match qsel {
        0..=3 => Some(qsel),
        0x12 => Some(8),
        0x11 => Some(9),
        _ => None,
    }
}

fn read_word(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn decode_rx(bytes: &[u8], report_queue: bool) -> Option<RxPacket> {
    let info = read_word(bytes, 0)?;
    // This implementation consumes one complete packet per RXBD. Segmented
    // packets are discarded, never delivered as a partial network frame.
    if info & 0xc000 != 0xc000 {
        return None;
    }
    let written = (info & 0x3fff) as usize;
    let bytes = bytes.get(..written)?;
    let dword0 = read_word(bytes, 4)?;
    let dword3 = read_word(bytes, 16)?;
    if !report_queue && dword3 & ((1 << 9) | (1 << 10)) != 0 {
        return None;
    }

    let desc_len = if dword0 & (1 << 31) != 0 { 32 } else { 16 };
    let offset =
        4 + desc_len + (((dword0 >> 14) & 3) as usize * 2) + (((dword0 >> 28) & 7) as usize * 8);
    let size = if report_queue {
        written.checked_sub(offset)?
    } else {
        (dword0 & 0x3fff) as usize
    };
    if size == 0 || (report_queue && size % 4 != 0) {
        return None;
    }
    let mut descriptor = [0; 32];
    descriptor[..desc_len].copy_from_slice(bytes.get(4..4 + desc_len)?);
    let packet_type = ((dword0 >> 24) & 15) as u8;
    let payload = bytes.get(offset..offset.checked_add(size)?)?;
    // AX hardware appends FCS to MPDUs (Linux advertises RX_INCLUDES_FCS).
    // anyOS station parsing expects the frame without the trailing CRC.
    let payload = if !report_queue && packet_type == 0 {
        payload.get(..payload.len().checked_sub(4)?)?
    } else {
        payload
    };
    Some(RxPacket {
        packet_type,
        bytes: payload.to_vec(),
        descriptor,
    })
}

// Synchronize teardown and IRQ acknowledgement. Handler never borrows ring
// state, so the caller may poll/submit while it clears interrupt status.
static IRQ_MAPPING: Spinlock<Option<(u64, u8)>> = Spinlock::new(None);
// The RTL8852BE driver owns one adapter. Refuse later probes after an
// unconfirmed shutdown, even if its Transport was subsequently dropped.
static QUARANTINED: AtomicBool = AtomicBool::new(false);
fn irq(vector: u8) {
    let guard = IRQ_MAPPING.lock();
    if let Some((base, expected)) = *guard {
        if vector != expected {
            return;
        }
        unsafe {
            let ptr = (base + u64::from(IRQ_STATUS)) as *mut u32;
            let status = ptr.read_volatile() & IRQ_EVENTS;
            if status != 0 {
                ptr.write_volatile(status);
            }
        }
    }
}

// During boot the platform may have left DMA remapping enabled. LowIdentity
// describes physical allocation, not the requester translation policy.
// Inspect every remapping unit advertised by the validated DMAR table.
// Reject unfamiliar topology or live translation rather than submitting raw
// physical addresses to an unknown domain. No remapper registers are written.
fn identity_dma_available(acpi: Option<&AcpiInfo>) -> bool {
    let Some(acpi) = acpi else { return false };
    if !acpi.dma_tables_complete {
        return false;
    }
    if let Some(result) = &acpi.dmar_registers {
        let Ok(registers) = result else { return false };
        if !crate::arch::x86::vtd::all_units_idle(registers, |base| {
            let mapping = DeviceMapping::new(base, 4096)?;
            Some(unsafe { ((mapping.base() + 0x1c) as *const u32).read_volatile() })
        }) {
            return false;
        }
    }
    if let Some(result) = &acpi.ivrs {
        let Ok(scope) = result else { return false };
        let Some(mapping) = DeviceMapping::new(scope.unit.registers, 4096) else {
            return false;
        };
        // AMD-Vi control: IommuEn.
        let control = unsafe { ((mapping.base() + 0x18) as *const u64).read_volatile() };
        if control == u64::MAX || control & 1 != 0 {
            return false;
        }
    }
    true
}

pub struct Transport {
    dev: PciDevice,
    original_command: u16,
    mmio: DeviceMapping,
    tx: Vec<Queue>,
    rx: Vec<Queue>,
    powered: bool,
    power_attempted: bool,
    running: bool,
    data_enabled: bool,
    vector: Option<u8>,
    shutdown_result: Option<bool>,
}
impl Transport {
    pub fn probe(dev: &PciDevice, acpi: Option<&AcpiInfo>) -> Option<Self> {
        if dev.vendor_id != 0x10ec || dev.device_id != 0xb852 || QUARANTINED.load(Ordering::Acquire)
        {
            return None;
        }
        if !identity_dma_available(acpi) {
            crate::serial_println!("RTL8852BE: cannot establish untranslated DMA");
            return None;
        }
        // BAR2 must be a complete register BAR (not the high half of BAR1).
        if dev.bars[0] & 7 != 4 && dev.bars[1] & 7 == 4 {
            return None;
        }
        let flags = dev.bars[2] & 15;
        if flags & 8 != 0 {
            return None;
        }
        let high = match flags & 7 {
            0 => 0,
            4 => u64::from(dev.bars[3]) << 32,
            _ => return None,
        };
        let bar = high | u64::from(dev.bars[2] & !15);
        if bar < 0x100000 || bar & (0x100000 - 1) != 0 {
            return None;
        }
        let command = pci::pci_config_read16(dev.bus, dev.device, dev.function, 4);
        if command == u16::MAX {
            return None;
        }
        let original_command = command;
        let mmio = DeviceMapping::new(bar, APERTURE)?;
        // Enable memory decoding and disable legacy INTx and bus mastering.
        // Use a 16-bit write to avoid clearing PCI status W1C bits.
        pci::config_access(
            dev.bus,
            dev.device,
            dev.function,
            4,
            2,
            Some(u32::from((command | 2 | (1 << 10)) & !4)),
        )?;
        let command = pci::pci_config_read16(dev.bus, dev.device, dev.function, 4);
        if command == u16::MAX || command & 6 != 2 {
            return None;
        }
        let mut transport = Self {
            dev: dev.clone(),
            original_command,
            mmio,
            tx: Vec::new(),
            rx: Vec::new(),
            powered: false,
            power_attempted: false,
            running: false,
            data_enabled: false,
            vector: None,
            shutdown_result: None,
        };
        if transport.read32(INIT) == u32::MAX {
            return None;
        }
        // Contain a transmitter potentially inherited from firmware as soon
        // as registers are accessible, before waiting on the DMA engines.
        let bb = transport.read8(0x0002);
        let platform = transport.read8(0x0088);
        if bb == u8::MAX || platform == u8::MAX {
            return None;
        }
        let warm = bb & 3 != 0 || platform & 2 != 0;
        transport.power_attempted = warm;
        if !transport.contain_tx_before_power() || !transport.stop_dma() {
            transport.power_attempted = true;
            return None;
        }
        if warm {
            // Return the inherited WLAN power state to reset before normal
            // initialization. A failed shutdown leaves the probe quarantined.
            if !transport.power_off() {
                return None;
            }
            transport.power_attempted = false;
        }
        Some(transport)
    }

    pub(super) fn is_shutdown(&self) -> bool {
        self.shutdown_result.is_some()
    }

    pub fn chip_cut(&self) -> Option<u8> {
        let value = self.read32(0xf0);
        (value != u32::MAX).then_some(((value >> 12) & 15) as u8)
    }

    fn ptr<T>(&self, offset: u32) -> *mut T {
        assert!((offset as usize) + core::mem::size_of::<T>() <= APERTURE);
        assert!(offset as usize % core::mem::align_of::<T>() == 0);
        (self.mmio.base() + u64::from(offset)) as *mut T
    }
    pub fn read8(&self, offset: u32) -> u8 {
        unsafe { self.ptr::<u8>(offset).read_volatile() }
    }
    pub fn read16(&self, offset: u32) -> u16 {
        unsafe { self.ptr::<u16>(offset).read_volatile() }
    }
    pub fn read32(&self, offset: u32) -> u32 {
        unsafe { self.ptr::<u32>(offset).read_volatile() }
    }
    pub fn write8(&mut self, offset: u32, value: u8) {
        unsafe { self.ptr::<u8>(offset).write_volatile(value) }
    }
    pub fn write16(&mut self, offset: u32, value: u16) {
        unsafe { self.ptr::<u16>(offset).write_volatile(value) }
    }
    pub fn write32(&mut self, offset: u32, value: u32) {
        unsafe { self.ptr::<u32>(offset).write_volatile(value) }
    }
    pub fn update32(&mut self, offset: u32, clear: u32, set: u32) {
        let value = self.read32(offset);
        self.write32(offset, (value & !clear) | set);
    }
    fn wait(&self, reg: u32, mask: u32, expected: u32, timeout_us: u64) -> bool {
        let start = pit::elapsed_100ns();
        for _ in 0..2_000_000 {
            let value = self.read32(reg);
            if value == u32::MAX {
                return false;
            }
            if value & mask == expected {
                return true;
            }
            if pit::elapsed_100ns().wrapping_sub(start) >= timeout_us * 10 {
                break;
            }
            core::hint::spin_loop();
        }
        false
    }

    fn xtal_write(&mut self, register: u8, value: u8, mask: u8) -> bool {
        if !self.wait(0x270, 1 << 31, 0, 20_000) {
            return false;
        }
        let command =
            (1 << 31) | (u32::from(mask) << 16) | (u32::from(value) << 8) | u32::from(register);
        self.write32(0x270, command);
        self.wait(0x270, 1 << 31, 0, 20_000)
    }

    // Keep normal MAC transmit unavailable before and during calibration.
    // PMAC is independently controlled by the RF calibration sequence.
    fn close_mac_tx(&mut self) -> bool {
        const TX_FUNCTIONS: u32 = (1 << 29) | (1 << 1);
        if self.read32(0xc000) == u32::MAX {
            return false;
        }
        self.write16(0xc348, 0); // scheduler contention TX enables
        self.update32(0xc000, TX_FUNCTIONS, 0);
        let functions = self.read32(0xc000);
        functions != u32::MAX && functions & TX_FUNCTIONS == 0 && self.read16(0xc348) == 0
    }

    fn contain_tx_before_power(&mut self) -> bool {
        // Warm handoff can leave the firmware or BB transmitting. Reset both
        // before changing WLAN power, and close CMAC TX when accessible.
        let bb = self.read8(0x0002);
        let platform = self.read8(0x0088);
        if bb == u8::MAX || platform == u8::MAX {
            return false;
        }
        self.write8(0x0002, bb & !3);
        self.write8(0x0088, platform & !(1 << 1));
        if self.read8(0x0002) & 3 != 0 || self.read8(0x0088) & 2 != 0 {
            return false;
        }
        if self.read32(0xc000) != u32::MAX && !self.close_mac_tx() {
            return false;
        }
        if (bb & 3 != 0 || platform & 2 != 0)
            && (!self.xtal_write(0x80, 0, 7) || !self.xtal_write(0x81, 0, 7))
        {
            return false;
        }
        true
    }

    /// Initial 8852B MAC power-on, before OTP has been decoded. Voltage
    /// trims and board-specific RF initialization follow the OTP stage.
    pub fn power_on(&mut self) -> bool {
        if self.running || self.power_attempted || self.shutdown_result.is_some() {
            return false;
        }
        self.power_attempted = true;
        if !self.contain_tx_before_power() {
            return false;
        }
        self.update32(
            0x0004,
            (1 << 12) | (1 << 11) | (1 << 15) | (1 << 10),
            1 << 18,
        );
        self.update32(0x0090, 0, 1 << 1);
        if !self.wait(0x0004, 1 << 17, 1 << 17, 20_000) {
            return false;
        }
        self.update32(0x0020, 0, 1 << 23);
        if !self.wait(0x0020, 1 << 23, 1 << 23, 20_000) {
            return false;
        }
        self.update32(0x0400, 0x33, 0x31);
        self.update32(0x0004, 0, (1 << 16) | (1 << 8));
        if !self.wait(0x0004, 1 << 8, 0, 20_000) {
            return false;
        }
        for enabled in [true, false, true, false, true] {
            let platform = self.read8(0x0088);
            self.write8(0x0088, (platform & !1) | u8::from(enabled));
        }
        self.update32(0x0070, 1 << 12, 0);
        self.update32(0x0018, 0, 1 << 6);
        if !self.xtal_write(0x90, 1 << 6, 1 << 6) {
            return false;
        }
        self.update32(0x0018, 0, 1 << 5);
        for (register, value, mask) in [
            (0x90, 1 << 5, 1 << 5),
            (0x90, 1 << 2, 1 << 2),
            (0x90, 1 << 3, 1 << 3),
            (0x90, 0, 1 << 4),
            (0x90, 1, 1),
            (0x90, 2, 2),
            (0x90, 0, 1 << 7),
            (0xa1, 0, 2),
            (0x24, 0, 0x70),
            (0x26, 0, 0x0f),
        ] {
            if !self.xtal_write(register, value, mask) {
                return false;
            }
        }
        // Both RF paths remain disabled at the crystal interface; later RF
        // initialization may release them only after BB tables are safe.
        if !self.xtal_write(0x80, 0, 7) || !self.xtal_write(0x81, 0, 7) {
            return false;
        }
        self.update32(0x00cc, 0, 1 << 2);
        self.update32(0x0000, 1 << 15, 1 << 8);
        super::firmware::delay_us(1000);
        self.update32(0x0000, 1 << 14, 0);
        self.update32(0x00cc, 1 << 2, 0);
        self.update32(0x8400, 0, 0x7fff_8000);
        self.update32(0xc000, (1 << 29) | (1 << 1), 0x5000_803d);
        if !self.close_mac_tx() {
            return false;
        }
        self.update32(0x02d8, 0xf0, 0x10);
        let dmac = self.read32(0x8400);
        let cmac = self.read32(0xc000);
        self.powered = dmac != u32::MAX
            && cmac != u32::MAX
            && dmac & 0x7fff_8000 == 0x7fff_8000
            && cmac & 0x7000_803f == 0x5000_803d;
        self.powered
    }

    /// Configure AX DLE memory and host flow-control quotas for firmware
    /// download or single-channel station operation. Quota values are the
    /// 8852B PCIe profiles in Linux rtw8852b.c and mac.c.
    fn configure_queues(&mut self, download: bool) -> bool {
        const DLE: u32 = (1 << 26) | (1 << 23);
        if download {
            self.write32(0x8400, (1 << 30) | (1 << 29) | (1 << 18) | (1 << 22));
            self.write32(0x8404, 1 << 18);
        }
        self.update32(0x8400, DLE, 0);
        self.update32(0x8404, 0, DLE);
        let (wde_pages, ple_bound, ple_pages) = if download { (0, 8, 64) } else { (510, 4, 496) };
        let size_fields = (0x1fff << 16) | (0x3f << 8) | 3;
        self.update32(0x8c08, size_fields, wde_pages << 16);
        self.update32(
            0x9008,
            size_fields,
            (ple_pages << 16) | (ple_bound << 8) | 1,
        );

        let wde_min = if download {
            [0, 48, 0, 0]
        } else {
            [446, 48, 0, 16]
        };
        let wde_max = if download { [0; 4] } else { wde_min };
        for (i, reg) in [0x8c40, 0x8c44, 0x8c4c, 0x8c50].into_iter().enumerate() {
            self.write32(reg, wde_min[i] | (wde_max[i] << 16));
        }
        let ple_min = if download {
            [0, 0, 16, 48, 0, 0, 0, 0, 0, 0, 0]
        } else {
            [147, 0, 16, 20, 17, 13, 89, 0, 32, 14, 8]
        };
        let ple_max = if download {
            ple_min
        } else {
            [147, 0, 16, 20, 157, 13, 229, 0, 172, 14, 24]
        };
        for i in 0..ple_min.len() {
            self.write32(0x9040 + 4 * i as u32, ple_min[i] | (ple_max[i] << 16));
        }
        self.update32(0x8400, 0, DLE);
        if !self.wait(0x8d00, 3, 3, 2000) || !self.wait(0x9100, 3, 3, 2000) {
            return false;
        }

        self.update32(0x8a00, 9, 0);
        if download {
            self.write32(0x8a04, 40 << 16);
            self.update32(0x8a00, (3 << 10), 1 << 3);
        } else {
            for (ch, min, max) in [
                (0, 5, 341),
                (1, 5, 341),
                (2, 4, 342),
                (3, 4, 342),
                (8, 4, 342),
                (9, 4, 342),
            ] {
                self.write32(0x8a10 + 4 * ch, min | (max << 16));
            }
            self.write32(0x8a90, 446);
            self.write32(0x8aa4, 0);
            self.write32(0x8a04, (40 << 16) | 2);
            self.write32(0x8a94, 446);
            self.write32(0x8aa0, 0);
            self.update32(0x8a00, 0xfff, 9 | (1 << 4));
        }
        super::firmware::delay_us(10);
        let value = self.read32(0x8a00);
        value != u32::MAX && value & 9 == if download { 8 } else { 9 }
    }

    // The PHY MDIO portal uses one of four pages, selected by link
    // generation and register bit 5. Transfer-ready bits are self-clearing.
    fn mdio(&mut self, addr: u8, gen: u8, write: Option<u16>) -> Option<u16> {
        if addr >= 64 || !matches!(gen, 1 | 2) {
            return None;
        }
        let page = u16::from((gen - 1) * 2 + (addr >> 5));
        if !self.wait(0x10a0, 3 << 8, 0, 2000) {
            return None;
        }
        let flag = if let Some(value) = write {
            self.write16(0x10a4, value);
            1 << 8
        } else {
            1 << 9
        };
        self.write16(0x10a0, (page << 12) | u16::from(addr & 31) | flag as u16);
        if !self.wait(0x10a0, flag, 0, 2000) {
            return None;
        }
        Some(if write.is_some() {
            0
        } else {
            self.read16(0x10a6)
        })
    }

    fn mdio_update(&mut self, addr: u8, gen: u8, clear: u16, set: u16) -> bool {
        let Some(value) = self.mdio(addr, gen, None) else {
            return false;
        };
        self.mdio(addr, gen, Some((value & !clear) | set)).is_some()
    }

    // DesignWare DBI accesses chip-specific extended PCI configuration
    // bytes even on firmware without a validated ECAM aperture.
    fn dbi(&mut self, addr: u16, write: Option<u8>) -> Option<u8> {
        if addr >= 4096 || !self.wait(0x1090, 3 << 16, 0, 2000) {
            return None;
        }
        let lane = u32::from(addr & 3);
        let flag = if let Some(value) = write {
            self.write8(0x1094 + lane, value);
            self.write16(0x1090, (addr & !3) | (1 << (12 + lane)));
            1
        } else {
            self.write16(0x1090, addr & !3);
            2
        };
        self.write8(0x1092, flag);
        if !self.wait(0x1090, 0xff << 16, 0, 2000) {
            return None;
        }
        Some(if write.is_some() {
            0
        } else {
            self.read8(0x1098 + lane)
        })
    }

    fn prepare_link(&mut self) -> bool {
        // 8852BE-specific PCIe pre-init from rtw89_pci_ops_mac_pre_init_ax.
        self.update32(0x1008, 1 << 5, 0); // prevent L1-off power removal
        self.update32(0x0004, 1 << 14, 0);
        self.update32(0x0070, 1 << 14, 1 << 15);
        if !self.mdio_update(0x1b, 1, 0xf000, 0x1000) || !self.mdio_update(0x1d, 1, 3 << 2, 3 << 2)
        {
            return false;
        }
        let gen = pci::pci_config_read8(self.dev.bus, self.dev.device, self.dev.function, 0x82) & 3;
        if !matches!(gen, 1 | 2) {
            return false;
        }
        // 8852BE disables automatic refclock calibration. Temporarily
        // disable the L1 backdoor while modifying the PHY counter.
        let Some(l1) = self.dbi(0x719, None) else {
            return false;
        };
        if l1 & 8 != 0 && self.dbi(0x719, Some(l1 & !8)).is_none() {
            return false;
        }
        let calibrated = self.mdio_update(0x30, gen, 1 << 13, 0);
        let restored = l1 & 8 == 0 || self.dbi(0x719, Some(l1)).is_some();
        if !calibrated || !restored {
            return false;
        }
        self.update32(0x0074, 0, 1 << 5);
        self.update32(0x13f0, 1 << 4, 0);
        self.update32(0x11d8, 15 << 4, (7 << 4) | 3);
        self.update32(0x11c0, 0, 3);
        self.update32(INIT, 0, (1 << 22) | (1 << 23));
        true
    }

    fn stop_dma(&mut self) -> bool {
        // Disable device IRQs before stopping the engine. If the function
        // is gone, avoid RMW of an inaccessible register aperture.
        let accessible = self.read32(INIT) != u32::MAX;
        if accessible {
            self.write32(IRQ_MASK, 0);
            self.write32(0x13b0, 0);
            self.update32(STOP, 0, STOP_IO | STOP_WP | STOP_ALL_TX | STOP_RX);
            self.update32(INIT, TX_HCI | RX_HCI, 0);
        }
        let stopped = accessible && self.wait(BUSY, DMA_HALT, 0, 100_000);
        let old = pci::pci_config_read16(self.dev.bus, self.dev.device, self.dev.function, 4);
        if old == u16::MAX
            || pci::config_access(
                self.dev.bus,
                self.dev.device,
                self.dev.function,
                4,
                2,
                Some(u32::from(old & !4)),
            )
            .is_none()
        {
            return false;
        }
        stopped
            && pci::pci_config_read16(self.dev.bus, self.dev.device, self.dev.function, 4) & 4 == 0
    }

    pub fn setup_rings(&mut self) -> bool {
        if self.running || !self.powered || self.shutdown_result.is_some() {
            return false;
        }
        if !self.stop_dma() || !self.configure_queues(true) || !self.prepare_link() {
            return false;
        }
        let mut tx = Vec::new();
        let mut rx = Vec::new();
        for _ in TX_CHANNELS {
            let Some(q) = Queue::new() else { return false };
            tx.push(q);
        }
        for _ in RX_REGS {
            let Some(q) = Queue::new() else { return false };
            for i in 0..SLOTS {
                unsafe {
                    q.ring.descriptor(i).write_volatile(Descriptor {
                        length: BUFFER as u16,
                        flags: 0,
                        address: q.ring.buffer_address(i) as u32,
                    })
                }
            }
            rx.push(q);
        }
        self.write32(0x10f0, 0);
        self.write32(0x10f4, 0);
        self.write32(0x1014, 0x7ff);
        self.write32(0x1018, 3);
        // Packet RX mode, 2048-byte TX bursts, 128-byte RX bursts, multi-tag.
        self.update32(
            INIT,
            (1 << 18) | (7 << 14) | (7 << 8),
            (3 << 14) | (7 << 8) | (1 << 12),
        );
        self.update32(0x13f0, 7 << 16, 7 << 16);
        self.update32(0x1004, (15 << 24) | (15 << 16), (1 << 24) | (1 << 16));
        for (r, q) in TX_REGS.iter().zip(&tx).chain(RX_REGS.iter().zip(&rx)) {
            self.write16(r.count, SLOTS as u16);
            if r.ram != 0 {
                self.write32(r.ram, r.ram_value);
            }
            self.write32(r.base, q.ring.dma_base() as u32);
            self.write32(r.base + 4, 0);
            self.write16(r.index, 0);
        }
        self.update32(INIT, 0, 1 << 3);
        if !self.wait(INIT, 1 << 3, 0, 10_000) {
            return false;
        }
        self.tx = tx;
        self.rx = rx;
        fence(Ordering::SeqCst);
        // Own all ring pages before attempting bus mastering. If the
        // command write/readback fails, Drop still drains or quarantines.
        self.running = true;
        let command = pci::pci_config_read16(self.dev.bus, self.dev.device, self.dev.function, 4);
        if command == u16::MAX
            || pci::config_access(
                self.dev.bus,
                self.dev.device,
                self.dev.function,
                4,
                2,
                Some(u32::from(command | 4)),
            )
            .is_none()
        {
            return false;
        }
        let command = pci::pci_config_read16(self.dev.bus, self.dev.device, self.dev.function, 4);
        if command == u16::MAX || command & 6 != 6 {
            return false;
        }
        self.update32(STOP, STOP_IO | STOP_FW | STOP_RX, 0);
        self.update32(INIT, 0, TX_HCI | RX_HCI);
        true
    }

    // Firmware download enables only the dispatcher and packet buffer. The
    // normal AX MAC needs station scheduling, packet processing, security,
    // and their clocks before the DLE and data scheduler are initialized.
    // Linux rtw89/mac.c: dmac_func_en_ax, cmac_func_en_ax, chip_func_en_ax.
    fn enable_mac_functions(&mut self) -> bool {
        // DLE packet-buffer engines are enabled by configure_queues after
        // their normal page quotas are installed.
        const DMAC_FUNCTIONS: u32 = 0xfb7d_0000;
        const DMAC_CLOCKS: u32 = 0x0b1f_0000;
        const CMAC_FUNCTIONS: u32 = 0xd000_003d;
        const CMAC_CLOCKS: u32 = 0x4000_003f;
        const SPS_OCP_L1: u32 = 7 << 13;
        self.write32(0x8400, DMAC_FUNCTIONS);
        self.write32(0x8404, DMAC_CLOCKS);
        self.update32(0xc004, 0, CMAC_CLOCKS);
        self.update32(0xc000, (1 << 29) | (1 << 1), CMAC_FUNCTIONS);
        if !self.close_mac_tx() {
            return false;
        }
        self.update32(0x0200, 0, SPS_OCP_L1);
        for (reg, mask) in [
            (0x8400, DMAC_FUNCTIONS),
            (0x8404, DMAC_CLOCKS),
            (0xc004, CMAC_CLOCKS),
            (0xc000, CMAC_FUNCTIONS),
            (0x0200, SPS_OCP_L1),
        ] {
            let value = self.read32(reg);
            if value == u32::MAX || value & mask != mask {
                return false;
            }
        }
        true
    }

    fn configure_data_dma(&mut self) -> bool {
        // Station scheduler and MPDU dispatcher must be ready before
        // releasing the data rings; route MAC transmission reports to RPQ.
        self.update32(0x9e10, 0, 1);
        if !self.wait(0x9e10, 1 << 31, 1 << 31, 2000) {
            return false;
        }
        self.update32(0x9e10, 1 << 28, 1 << 29);
        self.write32(0x9c04, 0x02a95a95);
        self.write32(0x9c14, 0x0000aa55);
        self.update32(0x9c00, 0, 3);
        self.write32(0x9c40, 0x010e05f0);
        self.update32(0x9408, 3, 0);
        self.update32(0x9410, 0, 15 << 24);
        self.update32(0x9414, (255 << 16) | 255, (255 << 16) | 30);
        // Address CAM reset. The station controller will populate its
        // entries using firmware commands after RF configuration.
        self.update32(0xce34, 255 << 16, (127 << 16) | (1 << 8) | 1);
        if !self.wait(0xce34, 1 << 8, 0, 2000) {
            return false;
        }
        for reg in [0xce24, 0xce28, 0xce2c] {
            self.write32(reg, 0x55555555);
        }
        // PCI LTR host request latencies (8852B defaults).
        for reg in [0x8410, 0x8414, 0x8418, 0x841c] {
            if self.read32(reg) == u32::MAX {
                return false;
            }
        }
        self.update32(
            0x8410,
            (3 << 12) | (7 << 8),
            (2 << 12) | (7 << 8) | (1 << 6) | 3,
        );
        self.update32(0x8414, (0xfff << 16) | 0xfff, (0x28 << 16) | 0x28);
        self.write32(0x8418, 0x90039003);
        self.write32(0x841c, 0x880b880b);
        true
    }

    pub fn enable_data(&mut self) -> bool {
        if !self.running {
            return false;
        }
        // Firmware must be idle before the chip switches to its normal page
        // quota configuration. Firmware traffic has a separate DMA ring.
        if self.hardware_index(TX_REGS[6].index) != Some(self.tx[6].next) {
            return false;
        }
        if !self.enable_mac_functions()
            || !self.configure_queues(false)
            || !self.configure_data_dma()
        {
            return false;
        }
        // Eight byte address entries for the 8852B TX descriptor format.
        self.update32(0x8810, 0, 1);
        self.update32(0x9a00, 1 << 1, 0);
        self.update32(STOP, STOP_WP | STOP_IO | STOP_FW | STOP_RX | 0x30f00, 0);
        self.data_enabled = true;
        true
    }
    pub fn enable_interrupts(&mut self) -> bool {
        if !self.running || self.vector.is_some() {
            return false;
        }
        let mut guard = IRQ_MAPPING.lock();
        if guard.is_some() {
            return false;
        }
        let Some(vector) = pci_msi::enable_msi(&self.dev) else {
            return false;
        };
        *guard = Some((self.mmio.base(), vector));
        pci_msi::register_msi_handler(vector, irq);
        self.vector = Some(vector);
        self.write32(IRQ_STATUS, IRQ_EVENTS);
        self.write32(IRQ_MASK, IRQ_EVENTS);
        true
    }

    fn hardware_index(&self, reg: u32) -> Option<usize> {
        let value = self.read32(reg);
        let index = ((value >> 16) & 0xfff) as usize;
        (index < SLOTS).then_some(index)
    }

    pub fn tx_firmware(&mut self, payload: &[u8], raw_download: bool) -> bool {
        if !self.running || payload.is_empty() || payload.len() > BUFFER - 24 {
            return false;
        }
        let idx = 6;
        let reg = TX_REGS[idx].index;
        let Some(hw) = self.hardware_index(reg) else {
            return false;
        };
        let q = &mut self.tx[idx];
        let slot = q.next;
        let next = (slot + 1) % SLOTS;
        // Keep eight already consumed firmware buffers available for
        // multi-tag completion, as required by the hardware.
        let occupied = (slot + SLOTS - hw) % SLOTS;
        if occupied >= SLOTS - 9 {
            return false;
        }
        unsafe {
            let ptr = q.ring.buffer_ptr(slot);
            ptr.write_bytes(0, 24);
            ptr.cast::<u32>()
                .write((12 << 16) | if raw_download { 1 << 20 } else { 0 });
            ptr.add(8).cast::<u32>().write(payload.len() as u32);
            core::ptr::copy_nonoverlapping(payload.as_ptr(), ptr.add(24), payload.len());
            q.ring.descriptor(slot).write_volatile(Descriptor {
                length: (payload.len() + 24) as u16,
                flags: 1 << 14,
                address: q.ring.buffer_address(slot) as u32,
            });
        }
        q.next = next;
        fence(Ordering::SeqCst);
        self.write16(reg, next as u16);
        let start = pit::elapsed_100ns();
        for _ in 0..2_000_000 {
            if self.hardware_index(reg) == Some(next) {
                return true;
            }
            if pit::elapsed_100ns().wrapping_sub(start) >= 2_000_000 {
                break;
            }
            core::hint::spin_loop();
        }
        false
    }

    /// Submit an 8852B TXWD body (24 bytes, or 48 with WD info) and MPDU.
    /// The descriptor's DMA channel and queue must refer to the same hardware
    /// queue. The caller supplies MAC ID, sequence, rate and crypto fields.
    pub fn tx_frame_raw(&mut self, txwd: &[u8], frame: &[u8]) -> bool {
        if !self.data_enabled
            || !matches!(txwd.len(), 24 | 48)
            || frame.is_empty()
            || frame.len() > BUFFER - 64
        {
            return false;
        }
        let Some(word0) = read_word(txwd, 0) else {
            return false;
        };
        if (word0 & (1 << 22) != 0) != (txwd.len() == 48) {
            return false;
        }
        let word2 = read_word(txwd, 8).unwrap();
        let channel = ((word0 >> 16) & 15) as u8;
        if queue_channel(((word2 >> 17) & 0x3f) as u8) != Some(channel)
            || word2 & 0x3fff != frame.len() as u32
        {
            return false;
        }
        let Some(idx) = TX_CHANNELS.iter().position(|c| *c == channel && *c != 12) else {
            return false;
        };
        if self.reclaim().is_none() { return false; }
        let reg = TX_REGS[idx].index;
        let Some(hw) = self.hardware_index(reg) else {
            return false;
        };
        let q = &mut self.tx[idx];
        let slot = q.next;
        let next = (slot + 1) % SLOTS;
        if next == hw || q.pending[slot] {
            return false;
        }
        let addr = q.ring.buffer_address(slot);
        unsafe {
            let ptr = q.ring.buffer_ptr(slot);
            core::ptr::copy_nonoverlapping(txwd.as_ptr(), ptr, txwd.len());
            ptr.cast::<u32>().write(word0 | (1 << 7));
            ptr.add(txwd.len())
                .cast::<u16>()
                .write((slot as u16) | 0x8000);
            ptr.add(txwd.len() + 2).write_bytes(0, 6);
            let info = ptr.add(txwd.len() + 8);
            info.cast::<u16>().write(frame.len() as u16);
            info.add(2).cast::<u16>().write(0x8001);
            info.add(4).cast::<u32>().write((addr + 64) as u32);
            core::ptr::copy_nonoverlapping(frame.as_ptr(), ptr.add(64), frame.len());
            q.ring.descriptor(slot).write_volatile(Descriptor {
                length: (txwd.len() + 16) as u16,
                flags: 1 << 14,
                address: addr as u32,
            });
        }
        q.pending[slot] = true;
        q.next = next;
        fence(Ordering::SeqCst);
        self.write16(reg, next as u16);
        true
    }

    fn available(&self, idx: usize) -> Option<usize> {
        let producer = self.hardware_index(RX_REGS[idx].index)?;
        super::rx_ring::ready(self.rx.get(idx)?.next, producer, SLOTS)
    }

    // Consume only descriptors counted by available() in this drain.
    fn receive_queue(&mut self, idx: usize) -> Option<RxPacket> {
        let q = &mut self.rx[idx];
        let slot = q.next;
        fence(Ordering::Acquire);
        let packet = unsafe {
            decode_rx(
                core::slice::from_raw_parts(q.ring.buffer_ptr(slot), BUFFER),
                idx == 1,
            )
        };
        self.release_rx(idx);
        packet
    }

    fn release_rx(&mut self, idx: usize) {
        let reg = RX_REGS[idx].index;
        let q = &mut self.rx[idx];
        let slot = q.next;
        fence(Ordering::Acquire);
        unsafe {
            q.ring.buffer_ptr(slot).cast::<u32>().write_volatile(0);
        }
        let next = (slot + 1) % SLOTS;
        q.next = next;
        fence(Ordering::SeqCst);
        self.write16(reg, next as u16);
    }
    fn reclaim(&mut self) -> Option<()> {
        // RPQ contains MAC transmission reports. A descriptor's DMA read
        // pointer alone does not establish that the payload is done.
        for _ in 0..self.available(1)? {
            let Some(report) = self.receive_queue(1) else {
                continue;
            };
            for word in report.bytes.chunks_exact(4) {
                let value = u32::from_le_bytes(word.try_into().unwrap());
                if value & (1 << 31) != 0 {
                    continue;
                }
                let seq = ((value >> 16) & 0x7fff) as usize;
                let qsel = ((value >> 8) & 31) as u8;
                let Some(channel) = queue_channel(qsel) else {
                    continue;
                };
                let Some(idx) = TX_CHANNELS.iter().position(|c| *c == channel) else {
                    continue;
                };
                if seq < SLOTS {
                    self.tx[idx].pending[seq] = false;
                }
            }
        }
        Some(())
    }

    /// Called only with the receiver stopped. Do not allocate packet
    /// buffers or chase a producer that keeps advancing during a retune.
    pub(super) fn discard_pending_rx(&mut self) -> bool {
        if !self.running {
            return false;
        }
        let Some(count) = self.available(0) else { return false };
        for _ in 0..count {
            self.release_rx(0);
        }
        self.available(0) == Some(0)
    }

    pub(super) fn checked_rx_frame(&mut self) -> Result<Option<RxPacket>, ()> {
        if !self.running {
            return Err(());
        }
        self.reclaim().ok_or(())?;
        for _ in 0..self.available(0).ok_or(())? {
            if let Some(packet) = self.receive_queue(0) {
                return Ok(Some(packet));
            }
        }
        Ok(None)
    }

    pub fn rx_frame(&mut self) -> Option<RxPacket> {
        self.checked_rx_frame().ok().flatten()
    }
}

impl Transport {
    // The 8852B WLAN-only power-off sequence (rtw8852b_pwr_off_func).
    // Best-effort containment also resets the CPU and BB when a preceding
    // power-on failed. Do not short-circuit remaining steps on XTAL failure.
    fn power_off(&mut self) -> bool {
        if !self.power_attempted || self.read32(INIT) == u32::MAX {
            return !self.power_attempted;
        }
        self.update32(0x0088, 1 << 1, 0); // WCPU enable
        self.update32(0x0008, 1 << 14, 0); // CPU clock
        let mut ok = true;
        for (reg, value, mask) in [
            (0x90, 0x10, 0x10),
            (0x90, 0, 8),
            (0x90, 0, 4),
            (0x80, 0, 1),
            (0x81, 0, 1),
            (0x90, 0x80, 0x80),
            (0x90, 0, 2),
            (0x90, 0, 1),
        ] {
            ok &= self.xtal_write(reg, value, mask);
        }
        self.update32(0x0004, 0, 1 << 16); // WLAN on request
        self.write8(0x0002, self.read8(0x0002) & !3); // SYS_FUNC_EN: BB resets
        self.update32(0x0018, 1 << 5, 0);
        ok &= self.xtal_write(0x90, 0, 1 << 5);
        self.update32(0x0018, 1 << 6, 0);
        ok &= self.xtal_write(0x90, 0, 1 << 6);
        self.update32(0x0004, 0, 1 << 9); // APFM_OFFMAC
        if !self.wait(0x0004, 1 << 9, 0, 20_000) {
            return false;
        }
        self.write32(0x0090, 0x0001a0b2);
        self.update32(0x0010, 0, 1 << 10);
        self.update32(0x0200, 3 << 17, 3 << 17);
        self.update32(0x0004, 0, 1 << 10);
        self.powered = false;
        ok
    }
}

impl Transport {
    /// Terminal shutdown for calibration or runtime failures. This does
    /// not depend on the station worker or network receive path. Keep a
    /// cached result so Drop cannot re-energize a radio already powered off.
    pub(super) fn shutdown_radio(&mut self) -> bool {
        if let Some(result) = self.shutdown_result {
            return result;
        }
        let dma_started = self.running;
        self.data_enabled = false;
        self.running = false;
        // Shut down intentional test transmission before waiting for the
        // host DMA engine. PHY0 PMAC is the single active PHY on this driver.
        if self.power_attempted && self.read32(INIT) != u32::MAX {
            if self.read8(0x0002) & 3 == 3 && self.read32(0x109c4) != u32::MAX {
                self.update32(0x109c4, 0x11, 0); // stop continuous and packet TX
                self.update32(0x10980, 1, 0); // revoke PMAC TX grant
            }
            self.update32(0x0088, 1 << 1, 0); // stop WCPU-generated TX
        }
        let stopped = self.stop_dma();
        if self.vector.take().is_some() {
            // Disable MSI but retain its vector through boot. An already
            // issued interrupt may arrive after this function returns; the
            // handler's mapping lock makes the stale interrupt harmless.
            if let Some(cap) = pci_msi::find_msi_cap(&self.dev) {
                let word = pci::pci_config_read32(
                    self.dev.bus,
                    self.dev.device,
                    self.dev.function,
                    cap.offset,
                );
                if word != u32::MAX {
                    pci::pci_config_write32(
                        self.dev.bus,
                        self.dev.device,
                        self.dev.function,
                        cap.offset,
                        word & !(1 << 16),
                    );
                }
            }
            *IRQ_MAPPING.lock() = None;
        }
        let powered_off = self.power_off();
        if !powered_off {
            crate::serial_println!("RTL8852BE: MAC power-off not confirmed");
        }
        if stopped && powered_off {
            // Return the original memory-decode state, but keep mastering
            // disabled and INTx masked on the unowned WLAN function.
            pci::config_access(
                self.dev.bus,
                self.dev.device,
                self.dev.function,
                4,
                2,
                Some(u32::from((self.original_command | (1 << 10)) & !4)),
            );
        }
        if !stopped && dma_started {
            // DMA state is unknown. Never return its potentially live buffers
            // to the allocator. Keep this failed device quarantined for boot.
            core::mem::forget(core::mem::take(&mut self.tx));
            core::mem::forget(core::mem::take(&mut self.rx));
        }
        let result = stopped && powered_off;
        if !result {
            QUARANTINED.store(true, Ordering::Release);
        }
        self.shutdown_result = Some(result);
        result
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        self.shutdown_radio();
    }
}
