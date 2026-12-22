// SPDX-License-Identifier: MIT
//! Run via rustc --edition 2021 --test tests/drivers/platform.rs.
use super::*;
use core::cell::Cell;

struct Fake {
    regs: [u32; 32],
    writes: Vec<(usize, u32)>,
    issued: bool,
    last: Vec<u8>,
    stall: Option<usize>,
    ticks: Cell<u64>,
}

impl Fake {
    fn new() -> Self {
        let mut regs = [0; 32];
        regs[INTERFACE / 4] = 0x25811;
        regs[LOCALITY / 4] = 0x80;
        for reg in [COMMAND, RESPONSE] {
            regs[reg / 4] = 3968;
            regs[reg / 4 + 1] = 0xfed4_0080;
        }
        Self {
            regs,
            writes: vec![],
            issued: false,
            last: vec![],
            stall: None,
            ticks: Cell::new(0),
        }
    }
}

impl Registers for Fake {
    fn read(&self, reg: usize) -> u32 {
        self.regs[reg / 4]
    }
    fn write(&mut self, reg: usize, value: u32) {
        self.writes.push((reg, value));
        if self.stall == Some(reg) {
            self.regs[reg / 4] = value;
            return;
        }
        match (reg, value) {
            (ACCESS, 1) => {
                self.regs[0] = 0x82;
                self.regs[GRANT / 4] = 1;
            }
            (ACCESS, 2) => self.regs[0] = 0x80,
            (REQUEST, 1 | 2) => (),
            (START, 1) => assert!(self.issued),
            _ => panic!("unexpected MMIO write"),
        }
    }
    fn send(&mut self, bytes: &[u8]) {
        assert!(!self.issued);
        self.last = bytes.to_vec();
        if bytes == SHUTDOWN {
            self.issued = true;
            return;
        }
        assert_eq!(bytes, QUERY);
        assert_eq!(
            QUERY,
            [128, 1, 0, 0, 0, 22, 0, 0, 1, 122, 0, 0, 0, 6, 0, 0, 1, 0, 0, 0, 0, 1]
        );
        self.issued = true;
    }
    fn response(&self) -> [u8; REPLY] {
        if self.last == SHUTDOWN {
            let mut reply = [0xff; REPLY];
            reply[..10].copy_from_slice(&[128, 1, 0, 0, 0, 10, 0, 0, 0, 0]);
            return reply;
        }
        [
            128, 1, 0, 0, 0, 27, 0, 0, 0, 0, 1, 0, 0, 0, 6, 0, 0, 0, 1, 0, 0, 1, 0, b'2', b'.',
            b'0', 0,
        ]
    }
    fn ticks(&self) -> u64 {
        self.ticks.set(self.ticks.get() + 1);
        self.ticks.get()
    }
    fn timeout_ticks(&self) -> u64 {
        4
    }
}

#[test]
fn one_read_only_query_and_locality_handoff() {
    let mut io = Fake::new();
    assert_eq!(identify(&mut io), Ok(()));
    assert_eq!(
        io.writes,
        [
            (ACCESS, 1),
            (REQUEST, 1),
            (START, 1),
            (REQUEST, 2),
            (ACCESS, 2)
        ]
    );
    let mut io = Fake::new();
    io.regs[0] = 0x82;
    io.regs[GRANT / 4] = 1;
    assert_eq!(identify(&mut io), Ok(()));
    assert_eq!(io.writes, [(REQUEST, 1), (START, 1), (REQUEST, 2)]);
}

#[test]
fn unsupported_busy_and_invalid_buffers_receive_no_writes() {
    for (reg, value) in [
        (INTERFACE, 0),
        (INTERFACE, 0x11),
        (INTERFACE, u32::MAX),
        (LOCALITY, 0x86),
        (LOCALITY, 0x82),
        (START, 1),
        (REQUEST, 1),
        (COMMAND, 21),
        (RESPONSE, 26),
        (COMMAND, 3969),
        (RESPONSE, u32::MAX),
        (COMMAND + 4, 0xfed40040),
        (RESPONSE + 4, 0),
        (COMMAND + 8, 1),
        (RESPONSE + 8, 1),
    ] {
        let mut io = Fake::new();
        io.regs[reg / 4] = value;
        assert!(identify(&mut io).is_err());
        assert!(!io.issued && io.writes.is_empty());
    }
}

#[test]
fn stalled_registers_fail_closed() {
    for reg in [ACCESS, REQUEST, START] {
        let mut io = Fake::new();
        io.stall = Some(reg);
        assert_eq!(identify(&mut io), Err(Error::Timeout));
        assert_eq!(io.issued, reg == START);
        assert!(io.ticks.get() < 10);
    }
}

#[test]
fn malformed_reply_is_never_accepted() {
    for index in 0..REPLY {
        let mut reply = Fake::new().response();
        reply[index] ^= 0x80;
        assert_eq!(check_reply(&reply), Err(Error::Response));
    }
}

#[test]
fn saves_its_state_before_a_sleep() {
    let mut io = Fake::new();
    assert_eq!(run(&mut io, &SAVE), Ok(()));
    assert_eq!(io.last, [128, 1, 0, 0, 0, 12, 0, 0, 1, 0x45, 0, 1]);
    assert_eq!(io.regs[LOCALITY / 4], 0x80);
    let mut refused = Fake::new().response();
    refused[..10].copy_from_slice(&[128, 1, 0, 0, 0, 10, 0, 0, 1, 1]);
    assert_eq!(check_shutdown(&refused), Err(Error::Response));
}
