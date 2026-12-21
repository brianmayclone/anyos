// SPDX-License-Identifier: MIT
//! AX200 context information and first notification ring. AX210 and
//! newer parts require the separate peripheral scratch and IML protocol.
//! Register formats: Intel iwl-context-info.h, iwl-fh.h and fw/api/alive.h.
extern crate alloc;
use super::{
    preflight::{Result, Sections},
    staging::{self, Block, Staged},
};
use alloc::vec::Vec;

const CONTEXT_BYTES: usize = 1792;
const DRAM: usize = 192;
const PAGE: usize = 4096;
// Queue 0 posts complete batches of eight buffers. Keep at least one
// descriptor unused so that the producer never catches the consumer.
const RX_LOG: usize = 8;
const RX_COUNT: usize = 1 << RX_LOG;
pub(super) const POSTED: usize = RX_COUNT - 8;
const COMMAND_LOG: usize = 5;
const COMMAND_PAGES: usize = (1 << COMMAND_LOG) * 256 / PAGE;
const CTX: usize = 0;
const FREE: usize = 1;
const USED: usize = 2;
const STATUS: usize = 3;
const CMD: usize = 4;
const DATA: usize = 5;

pub(super) struct Context<B> {
    pins: Vec<B>,
    image: Staged<B>,
    next: usize,
    seen: [bool; POSTED],
}

fn interval(address: u64, pages: usize) -> Result<core::ops::Range<u64>> {
    let end = address
        .checked_add((pages * PAGE) as u64)
        .ok_or("AX200 DMA overflow")?;
    // The device requires every individual allocation to fit within a
    // single 4 GiB window even when 64-bit addresses are in use.
    if address == 0 || address % 4096 != 0 || address >> 32 != (end - 1) >> 32 || end > 1 << 46 {
        return Err("AX200 DMA window");
    }
    Ok(address..end)
}

impl<B: Block> Context<B> {
    pub(super) fn build(
        revision: u32,
        sections: &Sections<'_>,
        mut allocate: impl FnMut(usize) -> Option<B>,
    ) -> Result<Self> {
        if (revision >> 4) & 0xfff != 0x34 {
            return Err("not an AX200");
        }
        let mut ranges = Vec::<core::ops::Range<u64>>::new();
        ranges
            .try_reserve_exact(sections.count() + DATA + POSTED)
            .map_err(|_| "AX200 map metadata")?;
        let mut pin = |pages: usize| {
            let mut item = allocate(pages)?;
            let range = interval(item.address(), pages).ok()?;
            if item.bytes().len() != pages * PAGE
                || ranges
                    .iter()
                    .any(|r| r.start < range.end && range.start < r.end)
            {
                return None;
            }
            ranges.push(range);
            item.bytes().fill(0);
            Some(item)
        };
        let image = staging::stage(sections, &mut pin)?;
        let mut pins = Vec::new();
        pins.try_reserve_exact(DATA + POSTED)
            .map_err(|_| "AX200 ring metadata")?;
        for i in 0..DATA + POSTED {
            pins.push(pin(if i == CMD { COMMAND_PAGES } else { 1 }).ok_or("AX200 ring mapping")?);
        }
        let addresses = [FREE, USED, STATUS, CMD].map(|i| pins[i].address());
        let ctx = pins[CTX].bytes();
        ctx[..2].copy_from_slice(&(revision as u16).to_le_bytes());
        ctx[4..6].copy_from_slice(&((CONTEXT_BYTES / 4) as u16).to_le_bytes());
        let flags = 0x100u32 | ((RX_LOG as u32) << 4) | (4 << 9);
        ctx[8..12].copy_from_slice(&flags.to_le_bytes());
        for (i, address) in addresses.iter().enumerate() {
            ctx[24 + 8 * i..32 + 8 * i].copy_from_slice(&address.to_le_bytes());
        }
        ctx[56] = (COMMAND_LOG - 3) as u8;
        ctx[DRAM..DRAM + image.map.len()].copy_from_slice(&image.map);
        for i in 0..POSTED {
            let entry = pins[DATA + i].address() | (i + 1) as u64;
            pins[FREE].bytes()[i * 8..i * 8 + 8].copy_from_slice(&entry.to_le_bytes());
        }
        Ok(Self {
            pins,
            image,
            next: 0,
            seen: [false; POSTED],
        })
    }
    pub(super) fn address(&self) -> u64 {
        self.pins[CTX].address()
    }
    pub(super) fn blocks(&self) -> usize {
        self.pins.len() + self.image.blocks.len()
    }

    /// Obtain the register-facing view before handing ownership to the NIC.
    /// No Rust byte slice can remain live over concurrent DMA.
    fn receiver(&mut self) -> Result<Receiver> {
        let mut buffers = Vec::new();
        buffers
            .try_reserve_exact(POSTED)
            .map_err(|_| "AX200 receive metadata")?;
        for block in &mut self.pins[DATA..] {
            buffers.push(block.bytes().as_mut_ptr());
        }
        let status = self.pins[STATUS].bytes().as_mut_ptr();
        let used = self.pins[USED].bytes().as_mut_ptr();
        if !status.cast::<u16>().is_aligned() || !used.cast::<u32>().is_aligned() {
            return Err("AX200 misaligned RX control pages");
        }
        Ok(Receiver {
            status,
            used,
            buffers,
        })
    }
}

struct Receiver {
    status: *mut u8,
    used: *mut u8,
    buffers: Vec<*mut u8>,
}

impl Receiver {
    /// The caller must retain the original context and coherent mappings
    /// until the controller has stopped and no longer owns these pages.
    unsafe fn alive<B: Block>(&self, context: &mut Context<B>) -> Result<bool> {
        use core::sync::atomic::{fence, Ordering};
        let producer = u16::from_le(self.status.cast::<u16>().read_volatile()) as usize & 0xfff;
        if producer > POSTED || producer < context.next {
            return Err("AX200 invalid RX producer");
        }
        fence(Ordering::Acquire);
        while context.next < producer {
            let slot = self.used.cast::<u32>().add(context.next);
            let id = u32::from_le(slot.read_volatile()) as usize & 0xfff;
            if id == 0 || id > POSTED || core::mem::replace(&mut context.seen[id - 1], true) {
                return Err("AX200 invalid RX buffer");
            }
            context.next += 1;
            let ptr = self.buffers[id - 1];
            let header: [u8; 12] = core::array::from_fn(|i| ptr.add(i).read_volatile());
            let size = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize & 0x3fff;
            if !(4..=PAGE - 4).contains(&size) {
                return Err("AX200 invalid RX length");
            }
            if header[4] != 1 || header[5] > 1 {
                continue;
            }
            if !matches!(size, 72 | 120 | 132) || header[7] & 0x80 == 0 {
                return Err("AX200 malformed ALIVE");
            }
            if header[8..10] != [0xfe, 0xca] || header[10] & 1 != 0 {
                return Err("AX200 firmware rejected or radio blocked");
            }
            return Ok(true);
        }
        Ok(false)
    }
}

/// A single, polled loader transaction. INTx is disabled in PCI config and
/// preflight excludes active MSI/MSI-X. Never post RX descriptors before
/// the firmware has initialized its receive engine.
pub(super) trait Bus {
    fn read(&self, reg: u32) -> u32;
    fn write(&mut self, reg: u32, val: u32);
    fn delay(&self, us: u64);
    fn master(&mut self, on: bool) -> bool;
}

fn set(bus: &mut impl Bus, reg: u32, mask: u32) -> Result<()> {
    let v = bus.read(reg);
    if v == u32::MAX {
        return Err("AX200 inaccessible register");
    }
    bus.write(reg, v | mask);
    Ok(())
}
fn poll(bus: &impl Bus, reg: u32, mask: u32, want: u32, iterations: usize) -> bool {
    for _ in 0..iterations {
        let v = bus.read(reg);
        if v == u32::MAX {
            return false;
        }
        if v & mask == want {
            return true;
        }
        bus.delay(10);
    }
    false
}

const RF_ON: u32 = 1 << 27;
const CLOCK: u32 = 1;
const SLEEP: u32 = 16;
const OWN: u32 = 1 << 22;
const RESET: u32 = 0x20;
const GP: u32 = 0x24;
const INTA: u32 = 8;
const MASK: u32 = 12;

pub(super) fn diagnose<B: Block>(bus: &mut impl Bus, mut context: Context<B>) -> Result<()> {
    let receiver = context.receiver()?;
    if bus.read(MASK) != 0 || bus.read(GP) & (RF_ON | 4 | 8) != RF_ON || bus.read(0) & OWN != 0 {
        return Err("AX200 already in use or RF blocked");
    }
    set(bus, 0, OWN)?;
    if !poll(bus, 0, OWN, OWN, 5) {
        return Err("AX200 ownership unavailable");
    }
    let mut submitted = false;
    let result = (|| {
        set(bus, 0x88, 1 << 5)?;
        bus.write(INTA, u32::MAX);
        bus.write(0x5c, 2);
        bus.write(0x5c, 4);
        set(bus, 0x100, 1 << 23)?;
        set(bus, 0x240, 0xffff0000)?;
        set(bus, 0, 1 << 19)?;
        set(bus, GP, 4 | 8)?;
        if !poll(bus, GP, RF_ON | CLOCK | SLEEP, RF_ON | CLOCK, 2500) {
            return Err("AX200 clock timeout");
        }
        set(bus, 0xa8, 0x800fffff)?;
        let base = context.address();
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
        submitted = true;
        if !bus.master(true) {
            return Err("AX200 bus master unavailable");
        }
        bus.write(MASK, 0x80000001);
        bus.write(0x40, base as u32);
        bus.write(0x44, (base >> 32) as u32);
        // Pre-AX210 PRPH register aperture exposes only 20 address bits.
        bus.write(0x444, 0x03005c44);
        bus.write(0x44c, 1);
        let mut posted = false;
        for _ in 0..10_000 {
            let irq = bus.read(INTA);
            let gp = bus.read(GP);
            if irq & 0x22000000 != 0 || gp == u32::MAX || gp & RF_ON == 0 {
                return Err("AX200 firmware fault or blocked");
            }
            if !posted && irq & 1 != 0 {
                bus.write(INTA, 1);
                bus.write(0x1c80, POSTED as u32);
                posted = true;
            }
            // All mappings are retained until DMA shutdown below.
            if posted && unsafe { receiver.alive(&mut context)? } {
                return Ok(());
            }
            bus.delay(50);
        }
        Err("AX200 firmware ALIVE timeout")
    })();
    bus.write(MASK, 0);
    let stopped = set(bus, RESET, 0x200).is_ok() && poll(bus, RESET, 0x100, 0x100, 500);
    let disabled = bus.master(false);
    if submitted && (!stopped || !disabled) {
        core::mem::forget(context);
        return Err("AX200 DMA stop unconfirmed, pages quarantined");
    }
    core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
    bus.write(RESET, 0x80);
    bus.delay(100);
    let ctl = bus.read(0);
    if ctl != u32::MAX {
        bus.write(0, ctl & !OWN);
    }
    result
}

#[cfg(all(test, not(target_os = "none")))]
#[path = "../../../tests/drivers/ax200.rs"]
mod tests;
