// SPDX-License-Identifier: MIT
//! A model of an SMBus host controller with one device behind it.
//! rustc --edition 2021 --test tests/drivers/smbus.rs
#[path = "../../kernel/src/drivers/smbus_host.rs"]
mod smbus_host;
use smbus_host::{Host, Io};
use std::collections::HashMap;

const DEVICE: u8 = 0x2c;

struct Model {
    intel: bool,
    registers: [u8; 16],
    status: u8,
    buffer: [u8; 32],
    at: usize,
    blocks: HashMap<u8, Vec<u8>>,
    bytes: HashMap<u8, [u8; 2]>,
    /// Looks at the status until a transfer is over
    slow: u32,
    left: u32,
    running: bool,
    outcome: u8,
    patience: u32,
    killed: bool,
    claimed: bool,
    has_buffer: bool,
    foreign: u32,
    /// Looks at the status until firmware gives up its claim
    held: u32,
    length: Option<u8>,
    quick: usize,
}
impl Model {
    fn new(intel: bool) -> Self {
        Self {
            intel, registers: [0; 16], status: 0, buffer: [0xee; 32], at: 0, blocks: HashMap::new(), bytes: HashMap::new(),
            slow: 5, left: 0, running: false, outcome: 0, patience: 1000, killed: false, claimed: false,
            has_buffer: true, foreign: 0, held: 0, length: None, quick: 0,
        }
    }
    fn host(&mut self) -> Host<'_, Self> {
        let intel = self.intel;
        Host { io: self, intel }
    }
    /// How it must be between two transfers
    fn calm(&mut self) {
        assert!(!self.running && !self.claimed, "released");
        assert_eq!(self.status, 0, "no old status");
        assert_eq!(self.registers[13], 0, "firmware finds no buffer and no checksum");
    }
    fn start(&mut self, control: u8) {
        assert!(!self.running && self.status == 0, "old status before a start");
        (self.running, self.left) = (true, self.slow);
        let (address, read) = (self.registers[4] >> 1, self.registers[4] & 1 != 0);
        let command = self.registers[3];
        self.outcome = 2;
        if address != DEVICE {
            self.outcome = 4;
            return;
        }
        match (control >> 2 & 7, read) {
            (0, false) => self.quick += 1,
            (2, true) => self.registers[5] = self.bytes[&command][0],
            (2, false) => drop(self.bytes.insert(command, [self.registers[5], 0])),
            (3, true) => self.registers[5..7].copy_from_slice(&self.bytes[&command]),
            (5, _) => {
                assert!(!self.intel || self.registers[13] & 3 == 2, "byte after byte is not supported here");
                if read {
                    let block = self.blocks[&command].clone();
                    self.buffer[..block.len()].copy_from_slice(&block);
                    self.registers[5] = self.length.unwrap_or(block.len() as u8);
                    // Where the index is left by the transfer is not defined.
                    self.at = 7;
                } else {
                    let n = usize::from(self.registers[5]);
                    self.blocks.insert(command, self.buffer[..n].to_vec());
                }
            }
            other => panic!("kind {other:?}"),
        }
    }
}
impl Io for Model {
    fn read(&mut self, register: u16) -> u8 {
        match register {
            0 => {
                // Only the reading that claims it finds the bit clear.
                let claimed = if self.claimed { 0x40 } else { 0 };
                self.claimed = true;
                if self.held > 0 {
                    self.held -= 1;
                    self.claimed = self.held > 0;
                }
                if self.foreign > 0 {
                    self.foreign -= 1;
                    return 1 | claimed;
                }
                if self.running {
                    self.left = self.left.saturating_sub(1);
                    if self.left > 0 {
                        // An early flag does not count while it is busy.
                        return 1 | claimed | self.outcome & 2;
                    }
                    self.running = false;
                    self.status |= self.outcome;
                }
                self.status | claimed
            }
            2 => {
                self.at = 0;
                0
            }
            7 => {
                self.at += 1;
                self.buffer[self.at - 1]
            }
            13 => {
                assert!(self.intel, "AMD has no such register");
                self.registers[13]
            }
            _ => self.registers[usize::from(register)],
        }
    }
    fn write(&mut self, register: u16, value: u8) {
        assert!(self.foreign == 0 || (register, value) == (0, 0x40), "a transfer of somebody else");
        assert!(self.claimed, "after the release");
        assert!(self.held == 0 || self.patience <= 500, "firmware has the controller");
        match register {
            0 => {
                assert_eq!(value & 0x20, 0, "an alert belongs to somebody else");
                self.status &= !value;
                self.claimed &= value & 0x40 == 0;
            }
            2 if value & 2 != 0 => {
                assert_eq!(value & 0x40, 0);
                self.killed = true;
                (self.running, self.status) = (false, 0x10);
            }
            2 if value & 0x40 != 0 => self.start(value),
            2 => {}
            7 => {
                self.buffer[self.at] = value;
                self.at += 1;
            }
            13 => {
                assert!(self.intel, "AMD has no such register");
                self.registers[13] = if self.has_buffer { value } else { value & !2 };
            }
            _ => self.registers[usize::from(register)] = value,
        }
    }
    fn wait(&mut self) -> bool {
        self.patience -= 1;
        self.patience != 0
    }
    fn wait_for_claim(&mut self) -> bool {
        self.patience > 500 && self.wait()
    }
}

#[test]
fn blocks_go_both_ways() {
    for intel in [true, false] {
        let mut m = Model::new(intel);
        for n in [1usize, 2, 31, 32] {
            let sent: Vec<u8> = (0..n as u8).map(|i| i * 7 + 1).collect();
            m.at = 9;
            m.host().write_block(DEVICE, 0x80, &sent).unwrap();
            m.calm();
            assert_eq!(m.blocks[&0x80], sent);
            m.buffer = [0xee; 32];
            let mut got = [0; 32];
            assert_eq!(m.host().read_block(DEVICE, 0x80, &mut got), Some(n));
            assert_eq!(got[..n], sent);
            assert!(got[n..].iter().all(|b| *b == 0));
            m.calm();
        }
        // One after the other, and what does not fit is dropped.
        let mut short = [0; 3];
        assert_eq!(m.host().read_block(DEVICE, 0x80, &mut short), Some(3));
        assert_eq!(short, [1, 8, 15]);
        m.calm();
    }
}

#[test]
fn bytes_words_and_presence() {
    for intel in [true, false] {
        let mut m = Model::new(intel);
        m.host().write_byte(DEVICE, 5, 0x5a).unwrap();
        m.calm();
        assert_eq!(m.host().read_byte(DEVICE, 5), Some(0x5a));
        m.calm();
        m.bytes.insert(6, [0x34, 0x12]);
        assert_eq!(m.host().read_word(DEVICE, 6), Some(0x1234));
        m.calm();
        assert!(m.host().quick_write(DEVICE).is_some());
        assert_eq!(m.quick, 1);
        assert!(m.host().quick_write(0x48).is_none());
        m.calm();
        // An error leaves nothing behind.
        assert_eq!(m.host().read_byte(DEVICE, 5), Some(0x5a));
    }
}

#[test]
fn impossible_lengths_are_refused() {
    let mut m = Model::new(true);
    assert!(m.host().write_block(DEVICE, 1, &[]).is_none());
    assert!(m.host().write_block(DEVICE, 1, &[0; 33]).is_none());
    assert!(m.blocks.is_empty());
    m.blocks.insert(1, vec![1; 32]);
    for length in [0, 33, 255] {
        m.length = Some(length);
        assert_eq!(m.host().read_block(DEVICE, 1, &mut [0; 64]), None);
        m.calm();
    }
}

#[test]
fn a_transfer_that_hangs_is_stopped() {
    let mut m = Model::new(true);
    m.blocks.insert(1, vec![3; 4]);
    m.slow = u32::MAX;
    assert_eq!(m.host().read_block(DEVICE, 1, &mut [0; 4]), None);
    assert!(m.killed);
    m.calm();
    (m.slow, m.patience) = (5, 1000);
    assert_eq!(m.host().read_block(DEVICE, 1, &mut [0; 4]), Some(4));
}

#[test]
fn somebody_else_is_waited_for_and_left_alone() {
    let mut m = Model::new(true);
    m.bytes.insert(5, [9, 0]);
    m.foreign = 50;
    assert_eq!(m.host().read_byte(DEVICE, 5), Some(9));
    (m.foreign, m.patience) = (u32::MAX, 100);
    assert_eq!(m.host().read_byte(DEVICE, 5), None);
    m.patience = 100;
    assert_eq!(m.host().read_block(DEVICE, 5, &mut [0; 4]), None);
    m.patience = 100;
    assert!(m.host().write_block(DEVICE, 5, &[1]).is_none());
    assert!(!m.killed);
    assert!(!m.claimed, "our claim ends when we give up");
    // Firmware had claimed the controller before.
    (m.claimed, m.patience) = (true, 100);
    assert_eq!(m.host().read_byte(DEVICE, 5), None);
    assert!(m.claimed, "the claim of somebody else stays");
}

#[test]
fn a_claim_of_firmware_is_waited_for() {
    let mut m = Model::new(true);
    m.bytes.insert(5, [9, 0]);
    (m.claimed, m.held) = (true, 50);
    assert_eq!(m.host().read_byte(DEVICE, 5), Some(9));
    assert_eq!(m.held, 0);
    m.calm();
}

#[test]
fn a_claim_left_behind_costs_time_only_once() {
    let mut m = Model::new(true);
    m.bytes.insert(5, [9, 0]);
    m.claimed = true;
    assert_eq!(m.host().read_byte(DEVICE, 5), Some(9));
    m.calm();
    assert!(m.patience > 400, "time is left for the transfer");
    m.patience = 1000;
    assert_eq!(m.host().read_byte(DEVICE, 5), Some(9));
    assert!(m.patience > 900, "no second wait");
}

#[test]
fn a_claim_that_falls_to_us_while_busy_is_given_back() {
    let mut m = Model::new(true);
    (m.claimed, m.held, m.foreign, m.patience) = (true, 20, u32::MAX, 100);
    assert_eq!(m.host().read_byte(DEVICE, 5), None);
    assert!(!m.claimed);
}

#[test]
fn old_controllers_without_a_buffer_refuse_blocks() {
    let mut m = Model::new(true);
    m.has_buffer = false;
    m.blocks.insert(1, vec![3; 4]);
    assert_eq!(m.host().read_block(DEVICE, 1, &mut [0; 4]), None);
    assert!(m.host().write_block(DEVICE, 1, &[1]).is_none());
    assert_eq!(m.blocks[&1], [3; 4]);
    m.calm();
}

#[test]
fn a_checksum_left_by_firmware_is_switched_off() {
    let mut m = Model::new(true);
    m.blocks.insert(1, vec![3; 4]);
    m.registers[13] = 1;
    assert_eq!(m.host().read_block(DEVICE, 1, &mut [0; 4]), Some(4));
    m.calm();
}
