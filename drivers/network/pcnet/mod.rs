// SPDX-License-Identifier: MIT
//! AMD PCnet-PCI II (Am79C970A), word I/O, software style 2.
//! The network worker polls RX and link state. All indexed register access
//! is serialized by the primary NIC lock once the device has been published.
use super::{dma::Ring, NetworkDriver};
use crate::arch::x86::port::{inb, inw, outw};
use crate::drivers::{
    hal::Driver,
    pci::{self, PciDevice},
};
use crate::memory::physical::FrameAllocPolicy;
use alloc::{boxed::Box, vec::Vec};
use core::{
    mem::ManuallyDrop,
    ptr::{read_volatile, write_volatile},
    sync::atomic::{fence, Ordering},
};

const NAME: &str = "AMD PCnet-PCI II";
const LOG: u8 = 6;
const N: usize = 1 << LOG;
const OWN: u16 = 0x8000;
const FRAME: u16 = 0x0300; // start and end in the same descriptor
const STOP: u16 = 4;
const START: u16 = 2;

#[repr(C)]
struct Descriptor {
    addr: u32,
    neg_size: u16,
    status: u16,
    result: u32,
    reserved: u32,
}
type Queue = Ring<Descriptor, N>;

fn prepare(ring: &Queue, i: usize, len: usize, flags: u16) {
    let d = ring.descriptor(i);
    unsafe {
        // The device sees ownership only after the buffer and length.
        write_volatile(
            d,
            Descriptor {
                addr: ring.buffer_address(i) as u32,
                neg_size: 0u16.wrapping_sub(len as u16),
                status: 0,
                result: 0,
                reserved: 0,
            },
        );
        fence(Ordering::Release);
        write_volatile(&raw mut (*d).status, OWN | flags);
    }
}

struct Adapter {
    io: u16,
    bdf: (u8, u8, u8),
    command: u16,
    mac: [u8; 6],
    rx: ManuallyDrop<Queue>,
    tx: ManuallyDrop<Queue>,
    head: usize,
    tail: usize,
    enabled: bool,
    carrier: bool,
}

impl Adapter {
    fn read(&self, index: u16, offset: u16) -> u16 {
        unsafe {
            outw(self.io + 0x12, index);
            inw(self.io + offset)
        }
    }
    fn write(&self, index: u16, offset: u16, value: u16) {
        unsafe {
            outw(self.io + 0x12, index);
            outw(self.io + offset, value);
        }
    }
    fn csr(&self, index: u16) -> u16 {
        self.read(index, 0x10)
    }
    fn set(&self, index: u16, value: u16) {
        self.write(index, 0x10, value)
    }
    fn wait(&self, bits: u16) -> bool {
        for _ in 0..100_000 {
            let state = self.csr(0);
            if state & 0x0800 != 0 {
                return false;
            }
            if state & bits == bits {
                return true;
            }
            core::hint::spin_loop();
        }
        false
    }
    fn init(&mut self, dev: &PciDevice) -> Option<()> {
        self.write(20, 0x16, 2);
        if self.read(20, 0x16) & 0xff != 2 {
            return None;
        }
        self.write(4, 0x16, 0xc0); // LED0 reports physical link
        for i in 0..N {
            prepare(&self.rx, i, 2048, 0);
            unsafe {
                write_volatile(&raw mut (*self.tx.descriptor(i)).status, 0);
            }
        }
        // INIT consumes the block before IDON. The first TX buffer can
        // then be reused, without allocating a separate permanent page.
        let mut block = [0u8; 28];
        block[2] = LOG << 4;
        block[3] = LOG << 4;
        block[4..10].copy_from_slice(&self.mac);
        block[20..24].copy_from_slice(&u32::try_from(self.rx.dma_base()).ok()?.to_le_bytes());
        block[24..28].copy_from_slice(&u32::try_from(self.tx.dma_base()).ok()?.to_le_bytes());
        unsafe {
            self.tx.transmit(0, &block);
        }
        let ptr = self.tx.buffer_address(0);
        self.set(1, ptr as u16);
        self.set(2, (ptr >> 16) as u16);
        self.set(4, self.csr(4) | 0x0800); // automatic TX padding
        fence(Ordering::Release);
        pci::enable_bus_master(dev);
        self.set(0, 1);
        if !self.wait(0x100) {
            return None;
        }
        self.set(0, 0x100 | START);
        if !self.wait(0x30) {
            return None;
        }
        self.enabled = true;
        self.carrier = self.link_up();
        Some(())
    }
}

impl NetworkDriver for Adapter {
    fn name(&self) -> &str {
        NAME
    }
    fn driver_name(&self) -> &str {
        "pcnet"
    }
    fn place(&self) -> Option<(u8, u8, u8)> {
        Some(self.bdf)
    }
    fn get_mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link_up(&self) -> bool {
        self.enabled && self.read(4, 0x16) & 0x8000 != 0
    }
    fn is_enabled(&self) -> bool {
        self.enabled
    }
    fn set_enabled(&mut self, enabled: bool) {
        if self.enabled != enabled {
            // Suspend at a packet boundary without resetting ring indices.
            self.set(5, (self.csr(5) & !1) | u16::from(!enabled));
            self.enabled = enabled;
        }
    }
    fn transmit(&mut self, data: &[u8]) -> bool {
        if !(14..=1518).contains(&data.len()) || !self.link_up() {
            return false;
        }
        let i = self.tail;
        unsafe {
            if read_volatile(&raw const (*self.tx.descriptor(i)).status) & OWN != 0 {
                return false;
            }
            fence(Ordering::Acquire);
            self.tx.transmit(i, data);
        }
        prepare(&self.tx, i, data.len(), FRAME);
        self.tail = (i + 1) % N;
        self.set(0, 8);
        true
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        if !self.enabled {
            return;
        }
        let link = self.link_up();
        if link != self.carrier {
            self.carrier = link;
            crate::serial_verbose_println!(
                "  PCnet: link status changed: {}",
                if link { "UP" } else { "DOWN" }
            );
        }
        let status = self.csr(0);
        if status & 0x7f00 != 0 {
            self.set(0, status & 0x7f00);
        }
        for _ in 0..N {
            let i = self.head;
            let d = self.rx.descriptor(i);
            unsafe {
                let flags = read_volatile(&raw const (*d).status);
                if flags & OWN != 0 {
                    break;
                }
                fence(Ordering::Acquire);
                let len = (read_volatile(&raw const (*d).result) & 0xfff) as usize;
                if flags & (0x4000 | FRAME) == FRAME && (18..=1522).contains(&len) {
                    self.rx.receive(i, len - 4, out);
                }
            }
            prepare(&self.rx, i, 2048, 0);
            self.head = (i + 1) % N;
        }
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        self.set(0, STOP);
        let stopped = self.wait(STOP);
        let (b, d, f) = self.bdf;
        pci::pci_config_write32(b, d, f, 4, (self.command & !4) as u32);
        if stopped && pci::pci_config_read16(b, d, f, 4) & 4 == 0 {
            unsafe {
                ManuallyDrop::drop(&mut self.rx);
                ManuallyDrop::drop(&mut self.tx);
            }
        } else {
            crate::serial_println!("PCnet: DMA stop unconfirmed, retaining rings");
        }
    }
}

pub fn probe(dev: &PciDevice) -> Option<Box<dyn Driver>> {
    if dev.class_code != 2 || dev.subclass != 0 || dev.bars[0] & 3 != 1 {
        return None;
    }
    let io = u16::try_from(dev.bars[0] & !3).ok()?;
    if io < 0x100 || io & 31 != 0 {
        return None;
    }
    let rx = Queue::allocate_with(FrameAllocPolicy::LowIdentity)?;
    let tx = Queue::allocate_with(FrameAllocPolicy::LowIdentity)?;
    for ring in [&rx, &tx] {
        if (0..N).any(|i| ring.buffer_address(i) > u32::MAX as u64) {
            return None;
        }
    }
    let (b, d, f) = (dev.bus, dev.device, dev.function);
    let command = pci::pci_config_read16(b, d, f, 4);
    pci::pci_config_write32(b, d, f, 4, ((command | 1) & !4) as u32);
    unsafe {
        let _ = inw(io + 0x14);
    }
    let mac = core::array::from_fn(|i| unsafe { inb(io + i as u16) });
    let mut adapter = Box::new(Adapter {
        io,
        command,
        bdf: (b, d, f),
        mac,
        rx: ManuallyDrop::new(rx),
        tx: ManuallyDrop::new(tx),
        head: 0,
        tail: 0,
        enabled: false,
        carrier: false,
    });
    if adapter.csr(0) != STOP
        || adapter.csr(88) != 0x1003
        || adapter.csr(89) != 0x0262
        || mac == [0; 6]
        || mac[0] & 1 != 0
    {
        return None;
    }
    adapter.init(dev)?;
    crate::serial_verbose_println!(
        "  PCnet: MAC = {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        mac[0],
        mac[1],
        mac[2],
        mac[3],
        mac[4],
        mac[5]
    );
    super::register(adapter);
    super::create_hal_driver(NAME)
}
