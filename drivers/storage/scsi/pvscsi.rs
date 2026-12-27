// SPDX-License-Identifier: MIT
//! VMware Paravirtual SCSI. One command at a time in rings of one page each.

use super::{status, wait_for, Adapter, Answer, Command, Direction, Dma, MS, SENSE, TIMEOUT, TRANSFER};
use crate::drivers::pci::PciDevice;
use crate::memory::{address::PhysAddr, virtual_mem};
use core::sync::atomic::{fence, Ordering};

const COMMAND: usize = 0x0;
const COMMAND_DATA: usize = 0x4;
const COMMAND_STATUS: usize = 0x8;
const INTERRUPT_MASK: usize = 0x2010;
const KICK_OTHER: usize = 0x3014;
const KICK_TRANSFER: usize = 0x4018;
const REGISTER_PAGES: usize = 8;

const RESET: u32 = 1;
const SETUP_RINGS: u32 = 3;

// Pages of `rings`
const STATE: usize = 0;
const REQUESTS: usize = 0x1000;
const COMPLETIONS: usize = 0x2000;
const SENSE_AT: usize = 0x3000;
// Fields of the state page
const REQUEST_PRODUCER: usize = 0;
const COMPLETION_PRODUCER: usize = 12;
const COMPLETION_CONSUMER: usize = 16;
const REQUEST: usize = 128;
const COMPLETION: usize = 32;

pub(super) struct Pvscsi {
    registers: u64,
    rings: Dma,
    buffer: Dma,
    number: u64,
}

impl Pvscsi {
    pub(super) fn new(pci: &PciDevice) -> Option<Self> {
        let index = pci.bars.iter().position(|bar| *bar != 0 && bar & 1 == 0)?;
        let low = pci.bars[index];
        let high = if low & 6 == 4 { *pci.bars.get(index + 1)? } else { 0 };
        let base = u64::from(high) << 32 | u64::from(low & !15);
        let mut adapter = Self {
            registers: virtual_mem::map_mmio(PhysAddr::new(base), REGISTER_PAGES)?.as_u64(),
            rings: Dma::new(4 * 4096)?,
            buffer: Dma::new(TRANSFER)?,
            number: 0,
        };
        adapter.reset().then_some(adapter)
    }

    fn get(&self, register: usize) -> u32 {
        unsafe { ((self.registers + register as u64) as *const u32).read_volatile() }
    }
    fn set(&self, register: usize, value: u32) {
        unsafe { ((self.registers + register as u64) as *mut u32).write_volatile(value) }
    }

    fn completed(&self, number: u64) -> Option<Answer> {
        let next: u32 = self.rings.read(STATE + COMPLETION_CONSUMER);
        if self.rings.read::<u32>(STATE + COMPLETION_PRODUCER) == next {
            return None;
        }
        fence(Ordering::Acquire);
        let entry: [u8; COMPLETION] =
            self.rings.bytes(COMPLETIONS + next as usize % (4096 / COMPLETION) * COMPLETION);
        fence(Ordering::Release);
        self.rings.write(STATE + COMPLETION_CONSUMER, next.wrapping_add(1));
        if u64::from_le_bytes(entry[..8].try_into().unwrap()) != number {
            return None;
        }
        let host = u16::from_le_bytes([entry[20], entry[21]]);
        Some(match host {
            // Fine, linked commands, less data than room
            0 | 0x0a | 0x0b | 0x0c => status(entry[22], &self.rings.bytes::<SENSE>(SENSE_AT)),
            0x11 => Answer::Absent,
            0x2d => Answer::Busy,
            _ => Answer::Failed,
        })
    }
}

impl Adapter for Pvscsi {
    fn targets(&self) -> u8 {
        16
    }
    fn buffer(&self) -> &Dma {
        &self.buffer
    }

    fn run(&mut self, command: &Command) -> Answer {
        self.number += 1;
        let (flags, kick) = match command.direction {
            Direction::None => (1u32 << 2, KICK_OTHER),
            Direction::In => (1 << 3, KICK_TRANSFER),
            Direction::Out => (1 << 4, KICK_TRANSFER),
        };
        let mut request = [0u8; REQUEST];
        request[..8].copy_from_slice(&self.number.to_le_bytes());
        request[8..16].copy_from_slice(&self.buffer.at(0).to_le_bytes());
        request[16..24].copy_from_slice(&u64::from(command.len).to_le_bytes());
        request[24..32].copy_from_slice(&self.rings.at(SENSE_AT).to_le_bytes());
        request[32..36].copy_from_slice(&(SENSE as u32).to_le_bytes());
        request[36..40].copy_from_slice(&flags.to_le_bytes());
        request[40..56].copy_from_slice(&command.cdb);
        request[56] = command.cdb_len;
        request[65] = 0x20; // simple queue tag
        request[67] = command.target;
        self.rings.write(SENSE_AT, [0u8; SENSE]);
        let next: u32 = self.rings.read(STATE + REQUEST_PRODUCER);
        self.rings.write(REQUESTS + next as usize % (4096 / REQUEST) * REQUEST, request);
        fence(Ordering::SeqCst);
        self.rings.write(STATE + REQUEST_PRODUCER, next.wrapping_add(1));
        fence(Ordering::SeqCst);
        self.set(kick, 0);
        wait_for(TIMEOUT, || self.completed(self.number)).unwrap_or(Answer::Failed)
    }

    fn reset(&mut self) -> bool {
        self.set(COMMAND, RESET);
        // The adapter ends all commands before it answers this.
        let _ = self.get(COMMAND_STATUS);
        self.set(INTERRUPT_MASK, 0);
        let _: Option<()> = wait_for(MS, || None);
        self.rings.write(0, [0u8; 4096]);
        self.set(COMMAND, SETUP_RINGS);
        // Pages of both rings, then the addresses of the state page and up to
        // 32 pages for each ring
        let page = |offset| self.rings.at(offset) >> 12;
        self.set(COMMAND_DATA, 1);
        self.set(COMMAND_DATA, 1);
        for index in 0..65 {
            let number = match index {
                0 => page(STATE),
                1 => page(REQUESTS),
                33 => page(COMPLETIONS),
                _ => 0,
            };
            self.set(COMMAND_DATA, number as u32);
            self.set(COMMAND_DATA, (number >> 32) as u32);
        }
        self.get(COMMAND_STATUS) != u32::MAX && self.get(COMMAND_STATUS) != u32::MAX - 1
    }
}
