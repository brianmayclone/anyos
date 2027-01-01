//! One adapter with its chip and rings, and whether it is working. Without the
//! PCI bus and the kernel, so that tests reach what happens after a failure.
use super::{
    bus::{Bus, Result},
    chip::Chip,
    rings::Rings,
    watch::{Sign, Watch},
};
use alloc::vec::Vec;

pub struct Engine<B: Bus> {
    chip: Chip,
    pub regs: B,
    rings: Rings,
    pub mac: [u8; 6],
    /// Between a start that succeeded and the next stop. Nothing is sent or
    /// received otherwise, and there is no link.
    running: bool,
    watch: Watch,
}

impl<B: Bus> Engine<B> {
    pub fn new(chip: Chip, regs: B, rings: Rings) -> Self {
        Self { chip, regs, rings, mac: [0; 6], running: false, watch: Watch::default() }
    }
    /// The result is the version of the firmware. `memory` says whether the
    /// adapter may reach memory by itself. After a failure it is stopped.
    pub fn start(&mut self, memory: impl Fn(bool)) -> Result<u32> {
        self.running = false;
        self.rings.clear();
        memory(true);
        match self.chip.start(&mut self.regs, &self.rings.bases()) {
            Ok(started) => {
                self.mac = started.mac;
                self.rings.begin(&mut self.regs, started.rx, started.tx);
                self.running = true;
                Ok(started.firmware)
            }
            Err(why) => {
                self.stop(memory);
                Err(why)
            }
        }
    }
    /// The rings are ours alone afterwards.
    pub fn stop(&mut self, memory: impl Fn(bool)) {
        self.running = false;
        self.chip.stop(&mut self.regs);
        memory(false);
        self.regs.wait_us(1000);
    }
    pub fn transmit(&mut self, data: &[u8]) -> bool {
        self.running && self.rings.transmit(&mut self.regs, data)
    }
    pub fn poll(&mut self, out: &mut Vec<Vec<u8>>) {
        if self.running {
            self.rings.poll(&mut self.regs, out);
        }
    }
    /// Mbit/s
    pub fn link(&self) -> Option<u32> {
        if self.running { self.chip.link(&self.regs) } else { None }
    }
    /// True if the chip keeps a frame and has to be started anew.
    pub fn stuck(&mut self, now: u32) -> bool {
        let oldest = self.link().and_then(|_| self.rings.oldest(&self.regs));
        self.watch.look(oldest.map_or(Sign::Idle, Sign::Sending), now)
    }
}
