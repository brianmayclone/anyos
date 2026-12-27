// SPDX-License-Identifier: MIT
//! Disks behind SCSI host adapters, as virtual machines offer them.
//!
//! This module speaks SCSI and keeps the list of disks. Each adapter only
//! carries single commands to a target and brings the answer back:
//!
//! * `mpt`: LSI Logic parallel and SAS (VirtualBox, VMware, QEMU)
//! * `virtio`: VirtIO SCSI (VirtualBox, QEMU, Proxmox)
//! * `pvscsi`: VMware Paravirtual (VMware, QEMU)
//!
//! Only LUN 0 of a target and sectors of 512 bytes are supported.

mod mpt;
mod pvscsi;
mod virtio;

use super::{ahci, blockdev};
use crate::drivers::hal::Driver;
use crate::drivers::pci::{pci_config_read32, pci_config_write32, PciDevice};
use crate::memory::{physical, physmap};
use crate::sync::{mutex::Mutex, spinlock::Spinlock};
use crate::task::scheduler;
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

/// Largest transfer of one command.
const TRANSFER: usize = 256 * 1024;
const SENSE: usize = 96;
const MS: u64 = 10_000;
/// A disk may take this long to answer, as with the other drivers.
const TIMEOUT: u64 = 30_000 * MS;
/// Most answers come sooner. Giving up the processor would take longer.
const SPIN: u64 = 50 * MS / 1000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Direction {
    None,
    /// From the disk into memory
    In,
    Out,
}

pub(crate) struct Command {
    target: u8,
    cdb: [u8; 16],
    cdb_len: u8,
    direction: Direction,
    /// Bytes in the buffer of the adapter
    len: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Answer {
    Good,
    /// The disk refused: sense key and additional code
    Check(u8, u8),
    /// No disk has this number
    Absent,
    /// Busy or reserved. The same command may work later.
    Busy,
    /// No usable answer from the adapter
    Failed,
}

trait Adapter: Send {
    /// How many targets there may be
    fn targets(&self) -> u8;
    fn buffer(&self) -> &Dma;
    /// Run one command to its end.
    fn run(&mut self, command: &Command) -> Answer;
    /// Forget everything under way. After `false` the adapter may still use
    /// the memory, and nothing may be sent to it any more.
    fn reset(&mut self) -> bool;
}

/// Memory that the adapter reads and writes, below 4 GiB
pub(super) struct Dma {
    phys: u64,
    len: usize,
}
impl Dma {
    fn new(len: usize) -> Option<Self> {
        let pages = len.div_ceil(4096);
        let phys = physical::alloc_contiguous(pages)?.as_u64();
        if phys + (pages * 4096) as u64 > 1 << 32 {
            for i in 0..pages {
                physical::free_frame(crate::memory::address::PhysAddr::new(phys + i as u64 * 4096));
            }
            return None;
        }
        let dma = Self { phys, len: pages * 4096 };
        unsafe { core::ptr::write_bytes(dma.ptr::<u8>(0), 0, dma.len) };
        Some(dma)
    }
    fn at(&self, offset: usize) -> u64 {
        debug_assert!(offset < self.len);
        self.phys + offset as u64
    }
    fn ptr<T>(&self, offset: usize) -> *mut T {
        assert!(offset + core::mem::size_of::<T>() <= self.len);
        physmap::ptr::<T>(self.phys + offset as u64)
    }
    fn write<T>(&self, offset: usize, value: T) {
        unsafe { self.ptr::<T>(offset).write_volatile(value) }
    }
    fn read<T: Copy>(&self, offset: usize) -> T {
        unsafe { self.ptr::<T>(offset).read_volatile() }
    }
    fn bytes<const N: usize>(&self, offset: usize) -> [u8; N] {
        self.read(offset)
    }
    fn copy_in(&self, from: &[u8]) {
        assert!(from.len() <= self.len);
        unsafe { core::ptr::copy_nonoverlapping(from.as_ptr(), self.ptr::<u8>(0), from.len()) }
    }
    fn copy_out(&self, to: &mut [u8]) {
        assert!(to.len() <= self.len);
        unsafe { core::ptr::copy_nonoverlapping(self.ptr::<u8>(0), to.as_mut_ptr(), to.len()) }
    }
}

fn now() -> u64 {
    crate::arch::x86::pit::elapsed_100ns()
}

/// Wait for something that the adapter does.
fn wait_for<T>(limit: u64, mut ready: impl FnMut() -> Option<T>) -> Option<T> {
    let start = now();
    let may_yield = scheduler::current_tid() > 0 && crate::arch::hal::interrupts_enabled();
    loop {
        // Look at the clock first: another thread may have run for long.
        let waited = now().wrapping_sub(start);
        if let Some(done) = ready() {
            return Some(done);
        }
        if waited >= limit {
            return None;
        }
        if waited > SPIN && may_yield {
            scheduler::schedule();
        } else {
            if !crate::arch::hal::interrupts_enabled() {
                crate::arch::x86::smp::poll_tlb_shootdown();
            }
            core::hint::spin_loop();
        }
    }
}

/// Let the adapter use memory. Its interrupt line stays quiet, because all
/// answers are polled and nobody would acknowledge it.
fn enable(pci: &PciDevice) {
    let command = pci_config_read32(pci.bus, pci.device, pci.function, 0x04) & 0xffff;
    pci_config_write32(pci.bus, pci.device, pci.function, 0x04, command | 0x407);
}

/// What the sense data of a refused command says. Both formats exist.
pub(crate) fn sense(data: &[u8]) -> Answer {
    match data.first().map(|b| b & 0x7f) {
        Some(0x70 | 0x71) if data.len() > 12 => Answer::Check(data[2] & 15, data[12]),
        Some(0x72 | 0x73) if data.len() > 2 => Answer::Check(data[1] & 15, data[2]),
        _ => Answer::Failed,
    }
}

/// Meaning of a SCSI status byte with its sense data
fn status(status: u8, data: &[u8]) -> Answer {
    match status {
        0 => Answer::Good,
        2 => sense(data),
        8 | 0x18 | 0x28 => Answer::Busy,
        _ => Answer::Failed,
    }
}

/// Number of sectors and their size from READ CAPACITY(10) or (16)
pub(crate) fn capacity(data: &[u8], long: bool) -> Option<(u64, u32)> {
    let word = |i: usize| Some(u32::from_be_bytes(data.get(i..i + 4)?.try_into().ok()?));
    let (last, size) = if long {
        (u64::from(word(0)?) << 32 | u64::from(word(4)?), word(8)?)
    } else {
        (u64::from(word(0)?), word(4)?)
    };
    Some((last.checked_add(1)?, size))
}

fn cdb(bytes: &[u8]) -> ([u8; 16], u8) {
    let mut cdb = [0; 16];
    cdb[..bytes.len()].copy_from_slice(bytes);
    (cdb, bytes.len() as u8)
}

/// READ(10), WRITE(10) and their relatives
pub(crate) fn transfer_cdb(operation: u8, lba: u32, count: u16) -> [u8; 10] {
    let (l, c) = (lba.to_be_bytes(), count.to_be_bytes());
    [operation, 0, l[0], l[1], l[2], l[3], 0, c[0], c[1], 0]
}

struct Host {
    adapter: Box<dyn Adapter>,
    /// It did not come back after a reset.
    dead: bool,
}

impl Host {
    fn once(&mut self, target: u8, command: &[u8], direction: Direction, len: usize) -> Answer {
        if self.dead {
            return Answer::Failed;
        }
        let (cdb, cdb_len) = cdb(command);
        let answer = self.adapter.run(&Command { target, cdb, cdb_len, direction, len: len as u32 });
        if answer == Answer::Failed {
            crate::serial_println!("[scsi] target {} did not carry out command {:#04x}, resetting", target, command[0]);
            self.dead = !self.adapter.reset();
            if self.dead {
                crate::serial_println!("[scsi] the adapter does not answer any more");
            }
        }
        answer
    }

    /// Run a command and repeat it where that can help.
    fn run(&mut self, target: u8, command: &[u8], direction: Direction, len: usize) -> Answer {
        let start = now();
        let (mut resets, mut again) = (0, 0);
        loop {
            let answer = self.once(target, command, direction, len);
            match answer {
                // After a reset or a change every disk reports that once.
                Answer::Check(6, _) | Answer::Check(0xb, _) if again < 8 => again += 1,
                Answer::Check(2, 4) | Answer::Busy if now().wrapping_sub(start) < TIMEOUT => {
                    let _: Option<()> = wait_for(20 * MS, || None);
                }
                Answer::Failed if resets < 2 && !self.dead => resets += 1,
                _ => return answer,
            }
        }
    }

    fn data<const N: usize>(&mut self, target: u8, command: &[u8]) -> Option<[u8; N]> {
        // A short answer must not show data of an earlier command.
        self.adapter.buffer().copy_in(&[0; N]);
        (self.run(target, command, Direction::In, N) == Answer::Good)
            .then(|| self.adapter.buffer().bytes(0))
    }

    fn find(&mut self, target: u8) -> Option<Disk> {
        // An empty place answers once. Trying again would only cost time.
        self.adapter.buffer().copy_in(&[0; 36]);
        match self.once(target, &[0x12, 0, 0, 0, 36, 0], Direction::In, 36) {
            Answer::Good => {}
            Answer::Absent | Answer::Failed => return None,
            _ => {}
        }
        let inquiry = self.data::<36>(target, &[0x12, 0, 0, 0, 36, 0])?;
        if inquiry[0] != 0 {
            return None; // not a disk, or nothing behind this number
        }
        if self.run(target, &[0; 6], Direction::None, 0) != Answer::Good {
            crate::serial_println!("[scsi] the disk at target {} is not ready", target);
            return None;
        }
        let short = self.data::<8>(target, &[0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0])?;
        let mut size = capacity(&short, false)?;
        if size.0 > u64::from(u32::MAX) {
            let mut long = [0u8; 16];
            (long[0], long[1], long[13]) = (0x9e, 0x10, 32);
            size = capacity(&self.data::<32>(target, &long)?, true)?;
        }
        if size.1 != 512 || size.0 < 2 {
            crate::serial_println!("[scsi] target {} has sectors of {} bytes, not supported", target, size.1);
            return None;
        }
        let mut label = [0u8; 40];
        let name = core::str::from_utf8(&inquiry[8..32]).unwrap_or("SCSI disk");
        let mut at = 0;
        for word in name.split_ascii_whitespace() {
            at += (at > 0) as usize;
            label[at..at + word.len()].copy_from_slice(word.as_bytes());
            at += word.len();
        }
        for byte in label[..at].iter_mut().filter(|b| **b == 0) {
            *byte = b' ';
        }
        Some(Disk { host: 0, target, id: UNKNOWN, sectors: size.0, label })
    }
}

const UNKNOWN: u8 = u8::MAX;

#[derive(Clone, Copy)]
struct Disk {
    host: usize,
    target: u8,
    /// Number in the system, once there is one
    id: u8,
    sectors: u64,
    label: [u8; 40],
}

static HOSTS: Spinlock<Vec<&'static Mutex<Host>>> = Spinlock::new(Vec::new());
static DISKS: Spinlock<Vec<Disk>> = Spinlock::new(Vec::new());
/// Bit per disk number, for the questions that every request asks
static IDS: AtomicU32 = AtomicU32::new(0);

pub(crate) fn owns(disk: u8) -> bool {
    disk < 32 && IDS.load(Ordering::Acquire) & 1 << disk != 0
}

fn attach(name: &'static str, adapter: Option<Box<dyn Adapter>>) -> Option<Box<dyn Driver>> {
    let Some(adapter) = adapter else {
        crate::serial_println!("[scsi] {} could not be started", name);
        return None;
    };
    let mut host = Host { adapter, dead: false };
    let number = HOSTS.lock().len();
    let mut found = 0;
    for target in 0..host.adapter.targets() {
        if let Some(disk) = host.find(target) {
            crate::serial_println!("[scsi] {}: disk with {} MiB at target {}", name, disk.sectors / 2048, target);
            DISKS.lock().push(Disk { host: number, ..disk });
            found += 1;
        }
        if host.dead {
            break;
        }
    }
    if found == 0 {
        crate::serial_println!("[scsi] {}: no disk", name);
    }
    HOSTS.lock().push(Box::leak(Box::new(Mutex::new(host))));
    super::create_hal_driver(name)
}

fn number(index: usize, id: u8) -> Disk {
    let disk = {
        let mut disks = DISKS.lock();
        disks[index].id = id;
        disks[index]
    };
    super::set_disk_sector_count(id, disk.sectors);
    IDS.fetch_or(1 << id, Ordering::Release);
    disk
}

/// The first SCSI disk becomes the first disk of a computer without another.
pub(super) fn claim_first() -> Option<(u64, [u8; 40])> {
    if DISKS.lock().is_empty() {
        return None;
    }
    let disk = number(0, 0);
    Some((disk.sectors, disk.label))
}

/// Give the remaining disks their numbers. Runs once, after the first disk.
pub(super) fn add_remaining() {
    let count = DISKS.lock().len();
    for index in 0..count {
        if DISKS.lock()[index].id != UNKNOWN {
            continue;
        }
        let Some(id) = ahci::hotplug::next_disk_id() else { return };
        let disk = number(index, id);
        super::add_disk(id, disk.sectors, disk.label, blockdev::Transport::Scsi, true, read_sectors, write_sectors);
    }
}

fn with(id: u8, work: impl FnOnce(&mut Host, u8) -> bool) -> bool {
    let Some(disk) = DISKS.lock().iter().find(|d| d.id == id).copied() else { return false };
    let host = HOSTS.lock()[disk.host];
    let mut host = host.lock();
    work(&mut host, disk.target)
}

pub(super) fn read_sectors(id: u8, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    let Some(buf) = buf.get_mut(..count as usize * 512) else { return false };
    let mut lba = lba;
    buf.chunks_mut(TRANSFER).all(|part| {
        let sectors = part.len() / 512;
        let command = transfer_cdb(0x28, lba, sectors as u16);
        lba = lba.wrapping_add(sectors as u32);
        with(id, |host, target| {
            if host.run(target, &command, Direction::In, part.len()) != Answer::Good {
                return false;
            }
            host.adapter.buffer().copy_out(part);
            true
        })
    })
}

pub(super) fn write_sectors(id: u8, lba: u32, count: u32, buf: &[u8]) -> bool {
    let Some(buf) = buf.get(..count as usize * 512) else { return false };
    let mut lba = lba;
    buf.chunks(TRANSFER).all(|part| {
        let sectors = part.len() / 512;
        let command = transfer_cdb(0x2a, lba, sectors as u16);
        lba = lba.wrapping_add(sectors as u32);
        with(id, |host, target| {
            host.adapter.buffer().copy_in(part);
            host.run(target, &command, Direction::Out, part.len()) == Answer::Good
        })
    })
}

/// Have the disk write its cache down.
pub(super) fn flush(id: u8) -> bool {
    with(id, |host, target| {
        // A disk that does not know the command has no such cache.
        matches!(host.run(target, &transfer_cdb(0x35, 0, 0), Direction::None, 0), Answer::Good | Answer::Check(5, 0x20))
    })
}

pub(crate) fn probe_mpt(pci: &PciDevice) -> Option<Box<dyn Driver>> {
    enable(pci);
    attach("LSI Logic SCSI", mpt::Mpt::new(pci).map(|a| Box::new(a) as _))
}
pub(crate) fn probe_virtio(pci: &PciDevice) -> Option<Box<dyn Driver>> {
    enable(pci);
    attach("VirtIO SCSI", virtio::VirtioScsi::new(pci).map(|a| Box::new(a) as _))
}
pub(crate) fn probe_pvscsi(pci: &PciDevice) -> Option<Box<dyn Driver>> {
    enable(pci);
    attach("VMware Paravirtual SCSI", pvscsi::Pvscsi::new(pci).map(|a| Box::new(a) as _))
}

#[cfg(feature = "kunit")]
pub(crate) fn test_formats() -> Result<(), &'static str> {
    let check = |ok: bool, what| if ok { Ok(()) } else { Err(what) };
    let mut fixed = [0u8; 18];
    (fixed[0], fixed[2], fixed[12]) = (0xf0, 0x26, 0x29);
    check(sense(&fixed) == Answer::Check(6, 0x29), "fixed sense data")?;
    check(sense(&[0x72, 5, 0x20, 0]) == Answer::Check(5, 0x20), "descriptor sense data")?;
    check(sense(&[0; 18]) == Answer::Failed && sense(&[]) == Answer::Failed, "missing sense data")?;
    check(status(2, &fixed) == Answer::Check(6, 0x29) && status(8, &[]) == Answer::Busy, "status")?;
    check(capacity(&[0, 0, 7, 0xff, 0, 0, 2, 0], false) == Some((2048, 512)), "capacity")?;
    check(capacity(&[0xff, 0xff, 0xff, 0xff, 0, 0, 2, 0], false) == Some((1 << 32, 512)), "capacity of large disks")?;
    check(capacity(&[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 16, 0], true) == Some(((1 << 32) + 1, 4096)), "long capacity")?;
    check(capacity(&[0xff; 12], true).is_none() && capacity(&[0; 7], false).is_none(), "impossible capacity")?;
    check(transfer_cdb(0x2a, 0x0102_0304, 0x0506) == [0x2a, 0, 1, 2, 3, 4, 0, 5, 6, 0], "command")?;
    mpt::test_replies()
}
