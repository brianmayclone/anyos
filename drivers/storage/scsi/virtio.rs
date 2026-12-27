// SPDX-License-Identifier: MIT
//! VirtIO SCSI host. One request queue, one command at a time.

use super::{status, wait_for, Adapter, Answer, Command, Direction, Dma, SENSE, TIMEOUT, TRANSFER};
use crate::drivers::pci::PciDevice;
use crate::drivers::virtio::{self, virtqueue::VirtQueue, VirtioDevice};

const VERSION_1: u64 = 1 << 32;
/// Queues for task control and events come first.
const REQUESTS: u16 = 2;
const REQUEST: u32 = 51;
const RESPONSE_AT: usize = 0x100;
const RESPONSE: usize = 12 + SENSE;

pub(super) struct VirtioScsi {
    device: VirtioDevice,
    queues: [VirtQueue; 3],
    frames: Dma,
    buffer: Dma,
    number: u64,
    targets: u8,
}
// The queues point into memory of their own that never moves.
unsafe impl Send for VirtioScsi {}

impl VirtioScsi {
    pub(super) fn new(pci: &PciDevice) -> Option<Self> {
        let caps = virtio::find_capabilities(pci)?;
        if caps.device_len < 36 {
            return None;
        }
        let device = VirtioDevice::new(pci, &caps);
        super::enable(pci);
        device.init_device(VERSION_1).ok()?;
        let queues = [device.setup_queue(0)?, device.setup_queue(1)?, device.setup_queue(REQUESTS)?];
        // The sizes of sense data and commands are the defaults after a reset.
        let last = virtio::mmio_read16(device.device_cfg + 30);
        device.set_driver_ok();
        Some(Self {
            device,
            queues,
            frames: Dma::new(4096)?,
            buffer: Dma::new(TRANSFER)?,
            number: 0,
            targets: last.min(31) as u8 + 1,
        })
    }
}

impl Adapter for VirtioScsi {
    fn targets(&self) -> u8 {
        self.targets
    }
    fn buffer(&self) -> &Dma {
        &self.buffer
    }

    fn run(&mut self, command: &Command) -> Answer {
        self.number += 1;
        let mut request = [0u8; REQUEST as usize];
        request[..4].copy_from_slice(&[1, command.target, 0x40, 0]);
        request[8..16].copy_from_slice(&self.number.to_le_bytes());
        request[19..35].copy_from_slice(&command.cdb);
        self.frames.write(0, request);
        self.frames.write(RESPONSE_AT, [0xffu8; RESPONSE]);
        let head = (self.frames.at(0), REQUEST);
        let answer = (self.frames.at(RESPONSE_AT), RESPONSE as u32);
        let data = (self.buffer.at(0), command.len);
        let queue = &mut self.queues[REQUESTS as usize];
        let sent = match command.direction {
            Direction::None => queue.push(&[head], &[answer]),
            Direction::In => queue.push(&[head], &[answer, data]),
            Direction::Out => queue.push(&[head, data], &[answer]),
        };
        if sent.is_none() {
            return Answer::Failed;
        }
        self.device.notify_queue(REQUESTS);
        if wait_for(TIMEOUT, || queue.poll_used()).is_none() {
            return Answer::Failed;
        }
        let response: [u8; RESPONSE] = self.frames.bytes(RESPONSE_AT);
        match response[11] {
            0 => status(response[10], &response[12..]),
            3 => Answer::Absent,
            5 => Answer::Busy,
            _ => Answer::Failed,
        }
    }

    fn reset(&mut self) -> bool {
        self.device.write_device_status(0);
        if wait_for(TIMEOUT, || (self.device.read_device_status() == 0).then_some(())).is_none()
            || self.device.init_device(VERSION_1).is_err()
        {
            return false;
        }
        for (i, queue) in self.queues.iter_mut().enumerate() {
            self.device.restart_queue(i as u16, queue);
        }
        self.device.set_driver_ok();
        true
    }
}
