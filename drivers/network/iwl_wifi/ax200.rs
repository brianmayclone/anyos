// SPDX-License-Identifier: MIT
//! AX200, AX201 and Gen3 context information and first notification ring.
//! Register formats: Intel iwl-context-info.h, iwl-fh.h and fw/api/alive.h.
extern crate alloc;
#[path = "ax201.rs"]
mod ax201;
#[path = "client.rs"]
pub(super) mod client;
#[path = "scan.rs"]
pub(super) mod scan;
#[path = "traffic.rs"]
mod traffic;
use super::{
    preflight::{Result, Sections},
    staging::{self, Block, Staged},
};
use alloc::vec::Vec;
pub(super) use ax201::Info;

const CONTEXT_BYTES: usize = 1792;
const DRAM: usize = 192;
const PAGE: usize = 4096;
// Queue 0 posts complete batches of eight buffers. Keep at least one
// descriptor unused so that the producer never catches the consumer.
const RX_LOG: usize = 8;
/// Adapters before AX210 pack several packets into one receive buffer.
/// Each starts on a 64-byte boundary and a marker follows the last one.
const FRAME_ALIGN: usize = 64;
const FRAME_END: u32 = 0x55550000;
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
    gen3: Option<super::gen3::Boot<B>>,
    quz: Option<ax201::Init>,
    revision: u32,
    /// SOC_CONFIGURATION flags and crystal latency of this platform
    pub(super) soc: [u32; 2],
    /// Profiles in the regional power table
    pub(super) regions: usize,
    next: usize,
    seen: [bool; POSTED],
}

/// How far a started adapter goes. Only `Client` owns transmit queues.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Boot,
    Scan,
    Client,
}

fn interval(address: u64, pages: usize) -> Result<core::ops::Range<u64>> {
    let end = address
        .checked_add((pages * PAGE) as u64)
        .ok_or("Intel WLAN DMA overflow")?;
    // The device requires every individual allocation to fit within a
    // single 4 GiB window even when 64-bit addresses are in use.
    if address == 0 || address % 4096 != 0 || address >> 32 != (end - 1) >> 32 || end > 1 << 46 {
        return Err("Intel WLAN DMA window");
    }
    Ok(address..end)
}

impl<B: Block> Context<B> {
    pub(super) fn build(
        revision: u32,
        sections: &Sections<'_>,
        allocate: impl FnMut(usize) -> Option<B>,
    ) -> Result<Self> {
        Self::prepare(revision, sections, None, allocate)
    }
    pub(super) fn prepare(
        revision: u32,
        sections: &Sections<'_>,
        extra: Option<(&[u8], &[u8])>,
        allocate: impl FnMut(usize) -> Option<B>,
    ) -> Result<Self> {
        Self::stage_mode(revision, sections, extra, Mode::Boot, allocate)
    }
    pub(super) fn stage_mode(
        revision: u32,
        sections: &Sections<'_>,
        extra: Option<(&[u8], &[u8])>,
        mode: Mode,
        mut allocate: impl FnMut(usize) -> Option<B>,
    ) -> Result<Self> {
        let client = mode == Mode::Client;
        // The station protocol runs on the integrated QuZ MAC and on the
        // discrete AX200. The latter also keeps its plain boot diagnostic.
        let discrete = (revision >> 4) & 0xfff == 0x34;
        let station = if extra.is_some() || discrete {
            mode != Mode::Boot
        } else {
            ax201::integrated(revision)
        };
        if client && !station {
            return Err("Intel WLAN client requires a supported MAC");
        }
        let tx = traffic::pages(extra.is_some());
        let tx_count = if client { tx.len() } else { 0 };
        if !station
            && !matches!(
                ((revision >> 4) & 0xfff, extra.is_some()),
                (0x34, false) | (0x42 | 0x37, true)
            )
        {
            return Err("Intel WLAN: wrong boot protocol");
        }
        let mut ranges = Vec::<core::ops::Range<u64>>::new();
        ranges
            .try_reserve_exact(sections.count() + DATA + POSTED + 7 + tx_count)
            .map_err(|_| "Intel WLAN map metadata")?;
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
        pins.try_reserve_exact(DATA + POSTED + usize::from(station) + tx_count)
            .map_err(|_| "Intel WLAN ring metadata")?;
        for i in 0..DATA + POSTED {
            let pages = match (i, extra.is_some()) {
                (CMD, true) => 8,  // 128 command slots
                (USED, true) => 2, // 256 32-byte completions
                (CMD, false) => COMMAND_PAGES,
                _ => 1,
            };
            pins.push(pin(pages).ok_or("Intel WLAN ring mapping")?);
        }
        let addresses = [FREE, USED, STATUS, CMD].map(|i| pins[i].address());
        let ctx = pins[CTX].bytes();
        let gen3 = if let Some((iml, pnvm)) = extra {
            let boot =
                super::gen3::Boot::build(revision, iml, pnvm, &image.map, addresses[0], &mut pin)?;
            boot.context(ctx, addresses[1], addresses[2], addresses[3]);
            for i in 0..POSTED {
                let base = pins[DATA + i].address();
                let entry = &mut pins[FREE].bytes()[i * 16..i * 16 + 16];
                entry[..2].copy_from_slice(&((i + 1) as u16).to_le_bytes());
                entry[8..].copy_from_slice(&base.to_le_bytes());
            }
            Some(boot)
        } else {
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
            None
        };
        let quz = if station {
            let mut payload = pin(1).ok_or("Intel WLAN command payload allocation failed")?;
            let base = payload.address();
            ax201::stage(pins[CMD].bytes(), payload.bytes(), base);
            pins.push(payload);
            if client {
                for n in tx {
                    pins.push(pin(n).ok_or("Intel WLAN TX queue allocation")?);
                }
            }
            Some(ax201::Init::default())
        } else {
            None
        };
        Ok(Self {
            quz,
            revision,
            soc: [0; 2],
            regions: 8,
            pins,
            image,
            gen3,
            next: 0,
            seen: [false; POSTED],
        })
    }
    /// Runs the NVM, scan and station protocol after ALIVE.
    pub(super) fn is_station(&self) -> bool {
        self.quz.is_some()
    }
    pub(super) fn address(&self) -> u64 {
        self.pins[CTX].address()
    }
    pub(super) fn blocks(&self) -> usize {
        self.pins.len() + self.image.blocks.len() + self.gen3.as_ref().map_or(0, |boot| boot.blocks())
    }

    /// Obtain the register-facing view before handing ownership to the NIC.
    /// No Rust byte slice can remain live over concurrent DMA.
    fn receiver(&mut self) -> Result<Receiver> {
        let mut buffers = Vec::new();
        buffers
            .try_reserve_exact(POSTED)
            .map_err(|_| "Intel WLAN receive metadata")?;
        for block in &mut self.pins[DATA..DATA + POSTED] {
            buffers.push(block.bytes().as_mut_ptr());
        }
        let status = self.pins[STATUS].bytes().as_mut_ptr();
        let used = self.pins[USED].bytes().as_mut_ptr();
        if !status.cast::<u16>().is_aligned() || !used.cast::<u32>().is_aligned() {
            return Err("Intel WLAN misaligned RX control pages");
        }
        let pnvm = self.gen3.as_mut().map(|boot| boot.config_ptr());
        let mut free = core::ptr::null_mut();
        let mut commands = core::ptr::null_mut();
        let mut payload = core::ptr::null_mut();
        let mut payload_address = 0;
        if self.quz.is_some() {
            free = self.pins[FREE].bytes().as_mut_ptr().cast::<u64>();
            if !free.is_aligned() {
                return Err("Intel WLAN unaligned free ring");
            }
            commands = self.pins[CMD].bytes().as_mut_ptr();
            payload_address = self.pins[DATA + POSTED].address();
            payload = self.pins[DATA + POSTED].bytes().as_mut_ptr();
        }
        let tx = if self.quz.is_some() && self.pins.len() > DATA + POSTED + 1 {
            Some(traffic::Buffers::from(
                &mut self.pins[DATA + POSTED + 1..],
                self.gen3.is_some(),
            )?)
        } else {
            None
        };
        Ok(Receiver {
            gen3: self.gen3.is_some(),
            six_ghz: self.gen3.as_ref().is_some_and(|boot| boot.six_ghz()),
            tx,
            free,
            commands,
            payload,
            payload_address,
            pnvm,
            status,
            used,
            buffers,
        })
    }
}

struct Receiver {
    /// 32-byte completions, 16-byte free entries, one packet per buffer.
    gen3: bool,
    /// Power tables with the sub-bands of 6 GHz
    six_ghz: bool,
    tx: Option<traffic::Buffers>,
    free: *mut u64,
    commands: *mut u8,
    payload: *mut u8,
    payload_address: u64,
    pnvm: Option<*mut u8>,
    status: *mut u8,
    used: *mut u8,
    buffers: Vec<*mut u8>,
}

impl Receiver {
    /// The caller must retain the original context and coherent mappings
    /// until the controller has stopped and no longer owns these pages.
    unsafe fn alive<B: Block>(&self, context: &mut Context<B>, bus: &mut impl Bus) -> Result<bool> {
        use core::sync::atomic::{fence, Ordering};
        let closed = u16::from_le(self.status.cast::<u16>().read_volatile()) as usize;
        let producer = if context.gen3.is_some() {
            closed
        } else {
            closed & 0xfff
        };
        if producer > POSTED || producer < context.next {
            return Err("Intel WLAN invalid RX producer");
        }
        fence(Ordering::Acquire);
        let mut advance = false;
        while context.next < producer {
            let id = if context.gen3.is_some() {
                let slot = self.used.add(context.next * 32);
                if slot.add(6).read_volatile() != 0 {
                    return Err("Intel WLAN fragmented completion");
                }
                u16::from_le(slot.add(4).cast::<u16>().read_volatile()) as usize
            } else {
                let slot = self.used.cast::<u32>().add(context.next);
                u32::from_le(slot.read_volatile()) as usize & 0xfff
            };
            if id == 0 || id > POSTED || core::mem::replace(&mut context.seen[id - 1], true) {
                return Err("Intel WLAN invalid RX buffer");
            }
            context.next += 1;
            let ptr = self.buffers[id - 1];
            if let Some(init) = &mut context.quz {
                let mut offset = 0;
                while let Some((header, size, next)) = packet(ptr, offset)? {
                    let ptr = ptr.add(core::mem::replace(&mut offset, next));
                    if let Some(boot) = context.gen3.as_mut() {
                        // Gen3 firmware waits for its platform data between
                        // ALIVE and the first command.
                        offset = PAGE;
                        match (header[4], header[5]) {
                            (1, 0 | 1) => {
                                init.consume(header, size, || unreachable!())?;
                                let sku = core::array::from_fn(|i| ptr.add(124 + i).read_volatile());
                                if sku == [0; 12] {
                                    advance = true;
                                } else {
                                    boot.publish(sku, self.pnvm.ok_or("Intel PNVM mapping lost")?)?;
                                    fence(Ordering::Release);
                                    bus.write(0x444, 0x03d05c04);
                                    bus.write(0x44c, 1 << 20);
                                }
                                continue;
                            }
                            (0xfe, 0x0c) => {
                                if !boot.complete(&header, size) || advance {
                                    return Err("Intel WLAN unexpected PNVM completion");
                                }
                                advance = true;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    advance |= init.consume(header, size, || {
                        core::array::from_fn(|i| ptr.add(8 + i).read_volatile())
                    })?;
                    if init.info.is_some() {
                        let prefix: [u8; 28] = core::array::from_fn(|i| ptr.add(i + 8).read_volatile());
                        init.channels = scan::Channels::nvm(&prefix, |idx| {
                            u32::from_le_bytes(core::array::from_fn(|j| {
                                ptr.add(36 + 4 * idx + j).read_volatile()
                            }))
                        });
                        return Ok(true);
                    }
                }
                continue;
            }
            let (header, size, _) =
                packet(ptr, 0)?.ok_or("Intel WLAN empty receive buffer")?;
            if header[4..6] == [0xfe, 0x0c] {
                if !context.gen3.as_mut().is_some_and(|g| g.complete(&header, size)) {
                    return Err("Intel WLAN unexpected PNVM completion");
                }
                return Ok(true);
            }
            if header[4] != 1 || header[5] > 1 {
                continue;
            }
            if !matches!(size, 72 | 120 | 132 | 148) || header[7] & 0x80 == 0 {
                return Err("Intel WLAN malformed ALIVE");
            }
            if header[8..10] != [0xfe, 0xca] || header[10] & 1 != 0 {
                return Err("Intel WLAN firmware rejected or radio blocked");
            }
            if let Some(boot) = context.gen3.as_mut() {
                if !matches!(size, 132 | 148) {
                    return Err("Intel WLAN missing SKU");
                }
                // The device cannot complete our PNVM request before we
                // have published it. Reject queued, unsolicited replies.
                if context.next != producer {
                    return Err("Intel WLAN unexpected early reply");
                }
                let sku = core::array::from_fn(|i| ptr.add(124 + i).read_volatile());
                boot.publish(sku, self.pnvm.ok_or("Intel PNVM mapping lost")?)?;
                fence(Ordering::Release);
                bus.write(0x444, 0x03d05c04);
                bus.write(0x44c, 1 << 20);
                return Ok(false);
            }
            return Ok(true);
        }
        // Drain the producer snapshot before submission so a response
        // already in the ring can never satisfy a newly posted command.
        if advance {
            scan::owned(bus)?;
            context
                .quz
                .as_mut()
                .ok_or("Intel WLAN command state missing")?
                .advance(bus)?;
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
    fn phase(&mut self, _value: u8) {}
    fn serve(&mut self, _rings: &mut scan::Transport<'_>, _info: Info) -> Result<()> {
        Ok(())
    }
}

fn set(bus: &mut impl Bus, reg: u32, mask: u32) -> Result<()> {
    let v = bus.read(reg);
    if v == u32::MAX {
        return Err("Intel WLAN inaccessible register");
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

/// True only for failures after which `diagnose` confirmed the DMA stop and
/// released the function. Never retry against hardware we no longer own.
pub(super) fn restartable(why: &str) -> bool {
    !why.contains("quarantined")
        && !matches!(
            why,
            scan::LOST
                | "Intel WLAN thermal shutdown"
                | "Intel WLAN firmware persistence active"
                | "Intel WLAN device changed before worker start"
                | "Intel WLAN INTx masking failed"
                | "Intel WLAN radio switched off"
                | "Intel WLAN held by the management engine"
                | "another radio already selected"
        )
}

/// Offset, header with four payload bytes, and length of the packet that
/// starts at `offset`. `None` ends the walk through a receive buffer. The
/// length counts from after the four-byte status word.
///
/// The caller owns `ptr` for one page and the device is done writing it.
unsafe fn packet(ptr: *const u8, offset: usize) -> Result<Option<([u8; 12], usize, usize)>> {
    if offset > PAGE - 12 {
        return Ok(None);
    }
    let header: [u8; 12] = core::array::from_fn(|i| ptr.add(offset + i).read_volatile());
    let status = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    if status == FRAME_END {
        return if offset == 0 {
            Err("Intel WLAN empty receive buffer")
        } else {
            Ok(None)
        };
    }
    let length = status as usize & 0x3fff;
    if length < 4 || length > PAGE - 4 - offset {
        // Memory behind the last packet is not guaranteed to be cleared.
        return if offset == 0 {
            Err("Intel WLAN invalid RX length")
        } else {
            Ok(None)
        };
    }
    Ok(Some((header, length, offset + (length + 4).next_multiple_of(FRAME_ALIGN))))
}

const RF_ON: u32 = 1 << 27;
const CLOCK: u32 = 1;
const SLEEP: u32 = 16;
const OWN: u32 = 1 << 22;
const RESET: u32 = 0x20;
const GP: u32 = 0x24;
const INTA: u32 = 8;
const MASK: u32 = 12;

pub(super) fn diagnose<B: Block>(
    bus: &mut impl Bus,
    mut context: Context<B>,
) -> Result<Option<Info>> {
    let receiver = context.receiver()?;
    // The firmware of the computer may have used the radio and left interrupts,
    // clock and ownership on. Memory access is off since `quiet`, and the
    // resets below end the rest.
    let gp = bus.read(GP);
    if gp == u32::MAX || gp & RF_ON == 0 {
        return Err("Intel WLAN radio switched off");
    }
    ax201::claim(bus)?;
    bus.write(MASK, 0);
    let station = context.quz.is_some();
    let integrated = station && ax201::integrated(context.revision);
    if integrated {
        if let Err(why) = ax201::forget(bus) {
            let ctl = bus.read(0);
            if ctl != u32::MAX {
                bus.write(0, ctl & !OWN)
            }
            return Err(why);
        }
    }
    let mut submitted = false;
    let result = (|| {
        if integrated {
            ax201::power(bus)?;
        } else {
            // In every mode: an earlier firmware must not write to memory
            // once the bus master is on again.
            ax201::reset(bus)?;
        }
        bus.write(INTA, u32::MAX);
        bus.write(0x5c, 2);
        bus.write(0x5c, 4);
        set(bus, 0x100, 1 << 23)?;
        set(bus, 0x240, 0xffff0000)?;
        set(bus, 0, 1 << 19)?;
        if !integrated {
            // The clock state machine may still be leaving the last reset.
            bus.delay(2000);
        }
        set(bus, GP, 4 | 8)?;
        if integrated {
            bus.delay(2);
        }
        if !poll(bus, GP, RF_ON | CLOCK | SLEEP, RF_ON | CLOCK, 2500) {
            return Err("Intel WLAN clock timeout");
        }
        if !integrated {
            bus.delay(200);
        }
        ax201::interrupts(bus, context.gen3.is_some());
        if station {
            // AX210 takes radio and latency settings from its scratch area.
            if context.gen3.is_none() {
                ax201::configure(bus, context.revision)?;
            }
        }
        set(bus, 0xa8, 0x800fffff)?;
        let base = context.address();
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
        if station {
            scan::owned(bus)?;
            bus.phase(2);
        }
        submitted = true;
        if !bus.master(true) {
            return Err("Intel WLAN bus master unavailable");
        }
        if station {
            scan::owned(bus)?;
        }
        bus.write(MASK, 0x80000001);
        if let Some(boot) = &context.gen3 {
            bus.write(0x118, base as u32);
            bus.write(0x11c, (base >> 32) as u32);
            let iml = boot.iml_address();
            bus.write(0x120, iml as u32);
            bus.write(0x124, (iml >> 32) as u32);
            bus.write(0x128, boot.iml_size);
            set(bus, 0, 2)?;
            bus.write(0x444, 0x03d05c44);
        } else {
            bus.write(0x40, base as u32);
            bus.write(0x44, (base >> 32) as u32);
            // Pre-AX210 PRPH register aperture exposes only 20 address bits.
            bus.write(0x444, 0x03005c44);
        }
        bus.write(0x44c, 1);
        if context.gen3.is_some() {
            // The boot ROM does not program its latency tolerance. Keep the
            // link busy while it fetches the loader, about 20 ms.
            for _ in 0..60_000 {
                if bus.read(0xdc) == u32::MAX || bus.read(INTA) & 1 != 0 {
                    break;
                }
            }
        }
        let mut posted = false;
        for _ in 0..if station { 80_000 } else { 10_000 } {
            if station {
                scan::owned(bus)?;
            }
            let irq = bus.read(INTA);
            let gp = bus.read(GP);
            if irq & 0x22000000 != 0 || gp == u32::MAX || gp & RF_ON == 0 {
                return Err("Intel WLAN firmware fault or blocked");
            }
            if !posted && irq & 1 != 0 {
                bus.write(INTA, 1);
                if station {
                    scan::owned(bus)?;
                }
                bus.write(0x1c80, POSTED as u32);
                posted = true;
            }
            // All mappings are retained until DMA shutdown below.
            if posted && unsafe { receiver.alive(&mut context, bus)? } {
                let info = context.quz.as_ref().and_then(|init| init.info);
                if let Some(valid) = info {
                    bus.phase(4);
                    let mut rings = scan::Transport::new(&receiver, &context, bus)?;
                    bus.serve(&mut rings, valid)?;
                }
                return Ok(info);
            }
            bus.delay(50);
        }
        if let Some(init) = &context.quz {
            Err(init.timeout())
        } else if context.gen3.as_ref().is_some_and(|g| g.requested) {
            Err("Intel WLAN PNVM timeout")
        } else {
            Err("Intel WLAN firmware ALIVE timeout")
        }
    })();
    if station {
        let control = bus.read(0);
        if result == Err(scan::LOST) || control == u32::MAX || control & OWN == 0 {
            // Do not touch shared CSRs after losing ownership. PCI master
            // disable cannot prove all in-flight DMA has quiesced.
            if submitted {
                let _ = bus.master(false);
                core::mem::forget(context);
                return Err("Intel WLAN lost ownership, DMA pages quarantined");
            }
            return result;
        }
    }
    bus.write(MASK, 0);
    let stopped = set(bus, RESET, 0x200).is_ok() && poll(bus, RESET, 0x100, 0x100, 500);
    let disabled = bus.master(false);
    if submitted && (!stopped || !disabled) {
        core::mem::forget(context);
        return Err("Intel WLAN DMA stop unconfirmed, pages quarantined");
    }
    core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
    bus.write(RESET, 0x80);
    bus.delay(if station { 5500 } else { 100 });
    let ctl = bus.read(0);
    if ctl != u32::MAX {
        bus.write(0, ctl & !OWN);
    }
    result
}

#[cfg(all(test, not(target_os = "none")))]
#[path = "../../../tests/drivers/ax200.rs"]
mod tests;

#[cfg(all(test, not(target_os = "none")))]
#[path = "../../../tests/drivers/ax201.rs"]
mod quz_tests;
