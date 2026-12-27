// SPDX-License-Identifier: MIT
//! LSI Logic Fusion-MPT, first generation: 53C1030 and SAS1064/1068/1078.
//!
//! One request frame is in use at a time. The adapter answers success with
//! the number of the request, and everything else with a reply frame.

use super::{sense, wait_for, Adapter, Answer, Command, Direction, Dma, MS, SENSE, TIMEOUT, TRANSFER};
use crate::arch::x86::port::{inl, outl};
use crate::drivers::pci::PciDevice;

const DOORBELL: u16 = 0x00;
const WRITE_SEQUENCE: u16 = 0x04;
const DIAGNOSTIC: u16 = 0x08;
const INTERRUPT_STATUS: u16 = 0x30;
const INTERRUPT_MASK: u16 = 0x34;
const REQUESTS: u16 = 0x40;
const REPLIES: u16 = 0x44;

const STATE: u32 = 0xf000_0000;
const READY: u32 = 0x1000_0000;
const OPERATIONAL: u32 = 0x2000_0000;
const DOORBELL_USED: u32 = 0x0800_0000;
/// The adapter has written to the doorbell.
const DOORBELL_INTERRUPT: u32 = 1;
/// The adapter has not yet read the doorbell.
const DOORBELL_BUSY: u32 = 0x8000_0000;
const NO_REPLY: u32 = u32::MAX;

const REPLY_FRAMES: usize = 8;
const REPLY_FRAME: usize = 128;
const REPLY_AT: usize = 0x400;
const SENSE_AT: usize = 0x200;

pub(super) struct Mpt {
    io: u16,
    /// Request at 0, sense data and reply frames behind it
    frames: Dma,
    buffer: Dma,
    context: u32,
    sas: bool,
}

/// What a reply frame says about a SCSI command
fn read_reply(frame: &[u8; 32], data: &[u8]) -> Answer {
    let (scsi, state) = (frame[12], frame[13]);
    match u16::from_le_bytes([frame[14], frame[15]]) & 0x7fff {
        0x42 | 0x43 => Answer::Absent,
        // Fine, recovered, less data than room
        0 | 0x40 | 0x45 if state & 0x0c == 0 => match super::status(scsi, data) {
            // The sense data is only there if this bit is set.
            Answer::Check(..) if state & 1 == 0 => Answer::Failed,
            answer => answer,
        },
        _ => Answer::Failed,
    }
}

impl Mpt {
    pub(super) fn new(pci: &PciDevice) -> Option<Self> {
        let bar = pci.bars[0];
        if bar & 1 == 0 || bar & 0xfffc == 0 {
            return None;
        }
        let mut mpt = Self {
            io: (bar & 0xfffc) as u16,
            frames: Dma::new(4096)?,
            buffer: Dma::new(TRANSFER)?,
            context: 0,
            sas: pci.device_id != 0x0030,
        };
        mpt.start().then_some(mpt)
    }

    fn get(&self, register: u16) -> u32 {
        unsafe { inl(self.io + register) }
    }
    fn set(&self, register: u16, value: u32) {
        unsafe { outl(self.io + register, value) }
    }
    fn state(&self, state: u32, limit: u64) -> bool {
        wait_for(limit, || (self.get(DOORBELL) & STATE == state).then_some(())).is_some()
    }

    fn start(&mut self) -> bool {
        self.set(INTERRUPT_MASK, 9);
        self.set(INTERRUPT_STATUS, 0);
        // The firmware of the computer has used the adapter before.
        if self.get(DOORBELL) & STATE != READY {
            self.set(DOORBELL, 0x40 << 24);
        }
        if !self.state(READY, 1000 * MS) && !self.hard_reset() {
            return false;
        }
        self.set(INTERRUPT_STATUS, 0);
        // Written by the driver of a host, 16 targets on one bus, frame size
        let init = [0x0200_0002, 0x0001_1000, 0, REPLY_FRAME as u32, 0, 0];
        if !self.handshake(&init, 5000 * MS) || !self.state(OPERATIONAL, 5000 * MS) {
            return false;
        }
        for i in 0..REPLY_FRAMES {
            self.set(REPLIES, self.frames.at(REPLY_AT + i * REPLY_FRAME) as u32);
        }
        // SAS adapters only look for their disks now.
        !self.sas || self.handshake(&[0x0600_0000, 0, 0], TIMEOUT)
    }

    fn hard_reset(&self) -> bool {
        for key in [0xff, 0x4, 0xb, 0x2, 0x7, 0xd] {
            self.set(WRITE_SEQUENCE, key);
        }
        self.set(DIAGNOSTIC, self.get(DIAGNOSTIC) | 4);
        let _: Option<()> = wait_for(50 * MS, || None);
        let ready = self.state(READY, 20_000 * MS);
        self.set(WRITE_SEQUENCE, 0xff);
        self.set(INTERRUPT_MASK, 9);
        ready
    }

    fn written(&self, limit: u64) -> bool {
        wait_for(limit, || (self.get(INTERRUPT_STATUS) & DOORBELL_INTERRUPT != 0).then_some(())).is_some()
    }
    fn taken(&self) -> bool {
        wait_for(5000 * MS, || (self.get(INTERRUPT_STATUS) & DOORBELL_BUSY == 0).then_some(())).is_some()
    }

    /// Send a message through the doorbell, word by word, and check whether
    /// its answer reports success.
    fn handshake(&self, message: &[u32], limit: u64) -> bool {
        if self.get(DOORBELL) & DOORBELL_USED != 0 {
            return false;
        }
        self.set(INTERRUPT_STATUS, 0);
        self.set(DOORBELL, 0x42 << 24 | (message.len() as u32) << 16);
        if !self.written(5000 * MS) {
            return false;
        }
        self.set(INTERRUPT_STATUS, 0);
        if !self.taken() {
            return false;
        }
        for &word in message {
            self.set(DOORBELL, word);
            if !self.taken() {
                return false;
            }
        }
        // The second word names the length of the answer in double words.
        let (mut words, mut outcome) = (2, u16::MAX);
        let mut at = 0;
        while at < words {
            if !self.written(limit) {
                return false;
            }
            let word = self.get(DOORBELL) as u16;
            self.set(INTERRUPT_STATUS, 0);
            match at {
                1 => words = usize::from(word & 0xff).max(1) * 2,
                7 => outcome = word & 0x7fff,
                _ => {}
            }
            at += 1;
        }
        let ended = self.written(5000 * MS);
        self.set(INTERRUPT_STATUS, 0);
        ended && outcome == 0
    }

    /// The answer to the request with this number. Late ones are dropped.
    fn reply(&self, context: u32) -> Option<Answer> {
        let reply = self.get(REPLIES);
        if reply == NO_REPLY {
            return None;
        }
        if reply & 0x8000_0000 == 0 {
            return (reply == context).then_some(Answer::Good);
        }
        let address = u64::from(reply << 1);
        let at = address.wrapping_sub(self.frames.at(REPLY_AT)) as usize;
        if at >= REPLY_FRAMES * REPLY_FRAME || at % REPLY_FRAME != 0 {
            return Some(Answer::Failed);
        }
        let frame: [u8; 32] = self.frames.bytes(REPLY_AT + at);
        let data: [u8; SENSE] = self.frames.bytes(SENSE_AT);
        self.set(REPLIES, address as u32);
        // Function 0 is the SCSI command. The adapter also reports events.
        let number = u32::from_le_bytes([frame[8], frame[9], frame[10], frame[11]]);
        (frame[3] == 0 && number == context).then(|| read_reply(&frame, &data))
    }
}

impl Adapter for Mpt {
    fn targets(&self) -> u8 {
        16
    }
    fn buffer(&self) -> &Dma {
        &self.buffer
    }

    fn run(&mut self, command: &Command) -> Answer {
        self.context = (self.context + 1) & 0x00ff_ffff;
        let (control, flags) = match command.direction {
            Direction::None => (0, 0xd1),
            Direction::In => (0x0200_0000, 0xd1),
            Direction::Out => (0x0100_0000, 0xd5),
        };
        let mut request = [0u32; 14];
        request[0] = command.target.into();
        request[1] = u32::from(command.cdb_len) | (SENSE as u32) << 8;
        request[2] = self.context;
        request[5] = control;
        for (word, bytes) in request[6..10].iter_mut().zip(command.cdb.chunks_exact(4)) {
            *word = u32::from_le_bytes(bytes.try_into().unwrap());
        }
        request[10] = command.len;
        request[11] = self.frames.at(SENSE_AT) as u32;
        // One piece of memory, the last one
        request[12] = flags << 24 | command.len;
        request[13] = self.buffer.at(0) as u32;
        self.frames.write(SENSE_AT, [0u8; SENSE]);
        self.frames.write(0, request);
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        self.set(REQUESTS, self.frames.at(0) as u32);
        wait_for(TIMEOUT, || self.reply(self.context)).unwrap_or(Answer::Failed)
    }

    fn reset(&mut self) -> bool {
        self.set(DOORBELL, 0x40 << 24);
        self.start()
    }
}

#[cfg(feature = "kunit")]
pub(super) fn test_replies() -> Result<(), &'static str> {
    let mut data = [0u8; SENSE];
    (data[0], data[2], data[12]) = (0x70, 6, 0x29);
    let frame = |scsi: u8, state: u8, ioc: u16| {
        let mut frame = [0u8; 32];
        (frame[12], frame[13]) = (scsi, state);
        frame[14..16].copy_from_slice(&ioc.to_le_bytes());
        read_reply(&frame, &data)
    };
    let expected = [
        (frame(0, 0, 0x43), Answer::Absent),
        (frame(0, 0, 0x8043), Answer::Absent),
        (frame(0, 0, 0x45), Answer::Good),
        (frame(2, 1, 0), Answer::Check(6, 0x29)),
        (frame(2, 0, 0), Answer::Failed),
        (frame(0, 4, 0), Answer::Failed),
        (frame(0, 0, 0x4b), Answer::Failed),
        (frame(8, 0, 0), Answer::Busy),
    ];
    expected.iter().all(|(is, wanted)| is == wanted).then_some(()).ok_or("replies of the LSI adapter")?;
    let _ = sense(&data);
    Ok(())
}
