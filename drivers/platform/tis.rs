// SPDX-License-Identifier: MIT
//! PC Client FIFO, locality zero only. No raw command interface.
use super::{Command, Error, ASK, REPLY};

const ACCESS: usize = 0;
const STS: usize = 0x18;
const FIFO: usize = 0x24;
const VALID: u8 = 0x80;
const ACTIVE: u8 = 0x20;
const READY: u8 = 0x40;
const GO: u8 = 0x20;
const AVAILABLE: u8 = 0x10;
const EXPECT: u8 = 8;

pub(super) trait Port {
    fn byte(&self, reg: usize) -> u8;
    fn put(&mut self, reg: usize, value: u8);
    fn word(&self, reg: usize) -> u32;
    fn expired(&self) -> bool;
}

// ACCESS is a byte register. A removed device can read back as all ones,
// which must never count as ownership or authorize a cleanup write.
fn owns(io: &impl Port) -> bool {
    io.byte(ACCESS) & (VALID | ACTIVE | 2) == VALID | ACTIVE
}

fn wait(io: &impl Port, reg: usize, mask: u8, value: u8, burst: bool) -> Result<(), Error> {
    for _ in 0..10_000_000 {
        let v = if reg == ACCESS {
            u32::from(io.byte(ACCESS))
        } else {
            if !owns(io) {
                return Err(Error::Busy);
            }
            io.word(reg)
        };
        if v == u32::MAX || io.expired() {
            break;
        }
        if v as u8 & mask == value && (!burst || v & 0xffff00 != 0) {
            return Ok(());
        }
        core::hint::spin_loop();
    }
    Err(Error::Timeout)
}

fn exchange(io: &mut impl Port, command: &Command) -> Result<(), Error> {
    if !owns(io) {
        return Err(Error::Busy);
    }
    io.put(STS, READY);
    wait(io, STS, READY, READY, false)?;
    for (i, b) in command.bytes.iter().enumerate() {
        wait(io, STS, 0, 0, true)?;
        io.put(FIFO, *b);
        wait(io, STS, VALID, VALID, false)?;
        if (io.byte(STS) & EXPECT != 0) != (i + 1 < command.bytes.len()) {
            return Err(Error::Response);
        }
    }
    if !owns(io) {
        return Err(Error::Busy);
    }
    io.put(STS, GO);
    let mut reply = [0; REPLY];
    for i in 0..command.reply {
        wait(io, STS, VALID | AVAILABLE, VALID | AVAILABLE, true)?;
        reply[i] = io.byte(FIFO);
        if i == 5 && reply[2..6] != (command.reply as u32).to_be_bytes() {
            return Err(Error::Response);
        }
    }
    wait(io, STS, VALID, VALID, false)?;
    if io.byte(STS) & AVAILABLE != 0 {
        return Err(Error::Response);
    }
    (command.check)(&reply)
}

pub(super) fn identify(io: &mut impl Port) -> Result<(), Error> {
    run(io, &ASK)
}
pub(super) fn run(io: &mut impl Port, command: &Command) -> Result<(), Error> {
    // FIFO type or legacy TIS. Reject absent parts and a CRB-selected interface.
    let id = io.word(0xf00);
    let interface = io.word(0x30);
    if matches!(id as u16, 0 | 0xffff) || !matches!(interface & 15, 0 | 15) {
        return Err(Error::Interface);
    }
    let access = io.byte(ACCESS);
    if access & (VALID | 0x06) != VALID {
        return Err(Error::Busy);
    }
    let acquired = access & ACTIVE == 0;
    if acquired {
        io.put(ACCESS, 2);
        if let Err(e) = wait(io, ACCESS, VALID | ACTIVE | 2, VALID | ACTIVE, false) {
            // A grant can coincide with expiry of the deadline.
            if owns(io) {
                io.put(ACCESS, ACTIVE);
            }
            return Err(e);
        }
    }
    let status = io.byte(STS);
    let result = if status & (AVAILABLE | EXPECT) != 0 || (!acquired && status & READY == 0) {
        Err(Error::Busy)
    } else {
        let result = exchange(io, command);
        if owns(io) {
            io.put(STS, READY);
        }
        result
    };
    if acquired && owns(io) {
        io.put(ACCESS, ACTIVE);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::super::{QUERY, SAVE, SHUTDOWN};
    use super::*;
    struct Stalled {
        access: u8,
        status: u8,
        writes: Vec<(usize, u8)>,
    }
    impl Port for Stalled {
        fn byte(&self, reg: usize) -> u8 {
            match reg {
                ACCESS => self.access,
                STS => self.status,
                _ => panic!(),
            }
        }
        fn word(&self, reg: usize) -> u32 {
            match reg {
                0xf00 => 0x8086,
                0x30 => 0,
                STS => self.byte(reg) as u32,
                _ => panic!("unexpected register width"),
            }
        }
        fn put(&mut self, reg: usize, value: u8) {
            self.writes.push((reg, value));
            if reg == ACCESS && value == 2 {
                self.access |= ACTIVE;
            }
        }
        fn expired(&self) -> bool {
            self.writes.len() > 1
        }
    }
    #[test]
    fn establishment_bit_does_not_prevent_locality_and_timeout_releases_it() {
        let mut io = Stalled {
            access: VALID | 1,
            status: 0,
            writes: vec![],
        };
        assert_eq!(identify(&mut io), Err(Error::Timeout));
        assert_eq!(
            io.writes,
            [(ACCESS, 2), (STS, READY), (STS, READY), (ACCESS, ACTIVE)]
        );
    }
    #[test]
    fn leave_pending_response_alone() {
        let mut io = Stalled {
            access: VALID | ACTIVE,
            status: VALID | AVAILABLE,
            writes: vec![],
        };
        assert_eq!(identify(&mut io), Err(Error::Busy));
        assert!(io.writes.is_empty());
        io.status = VALID;
        assert_eq!(identify(&mut io), Err(Error::Busy));
        assert!(io.writes.is_empty());
    }

    struct Fifo {
        access: u8,
        status: core::cell::Cell<u8>,
        expected: &'static [u8],
        sent: Vec<u8>,
        read: core::cell::Cell<usize>,
        lose_after: usize,
        started: bool,
    }

    impl Port for Fifo {
        fn byte(&self, reg: usize) -> u8 {
            match reg {
                ACCESS => self.access,
                STS => self.status.get(),
                FIFO => {
                    let response: &[u8] = if self.expected == SHUTDOWN {
                        &[0x80, 1, 0, 0, 0, 10, 0, 0, 0, 0]
                    } else {
                        &[
                            0x80, 1, 0, 0, 0, 27, 0, 0, 0, 0, 1, 0, 0, 0, 6, 0, 0, 0, 1, 0, 0, 1,
                            0, b'2', b'.', b'0', 0,
                        ]
                    };
                    let i = self.read.get();
                    self.read.set(i + 1);
                    if i + 1 == response.len() {
                        self.status.set(VALID);
                    }
                    response[i]
                }
                _ => panic!(),
            }
        }
        fn word(&self, reg: usize) -> u32 {
            match reg {
                0xf00 => 0x8086,
                0x30 => 0,
                STS => u32::from(self.status.get()) | 1 << 8,
                _ => panic!("unexpected register width"),
            }
        }
        fn put(&mut self, reg: usize, value: u8) {
            assert_ne!(self.access, 255, "write after device disappeared");
            match (reg, value) {
                (ACCESS, 2) => self.access |= ACTIVE,
                (ACCESS, ACTIVE) => self.access &= !ACTIVE,
                (STS, READY) => self.status.set(VALID | READY),
                (STS, GO) => {
                    assert_eq!(self.sent, self.expected);
                    self.started = true;
                    self.status.set(VALID | AVAILABLE);
                }
                (FIFO, b) => {
                    self.sent.push(b);
                    self.status.set(if self.sent.len() < self.expected.len() {
                        VALID | EXPECT
                    } else {
                        VALID
                    });
                    if self.sent.len() == self.lose_after {
                        self.access = 255;
                    }
                }
                _ => panic!(),
            }
        }
        fn expired(&self) -> bool {
            false
        }
    }

    #[test]
    fn fifo_checks_access_before_every_transfer_and_cleanup() {
        for lose_after in [1, QUERY.len(), usize::MAX] {
            let mut io = Fifo {
                access: VALID,
                status: 0.into(),
                expected: &QUERY,
                sent: vec![],
                read: 0.into(),
                lose_after,
                started: false,
            };
            let result = identify(&mut io);
            if lose_after == usize::MAX {
                assert_eq!(result, Ok(()));
                assert!(io.started);
                assert_eq!(io.read.get(), REPLY);
                assert_eq!(io.access, VALID);
                assert_eq!(io.status.get(), VALID | READY);
            } else {
                assert_eq!(result, Err(Error::Busy));
                assert_eq!(io.sent.len(), lose_after);
                assert!(!io.started);
            }
        }
    }

    #[test]
    fn saves_its_state_before_a_sleep() {
        let mut io = Fifo {
            access: VALID,
            status: 0.into(),
            expected: &SHUTDOWN,
            sent: vec![],
            read: 0.into(),
            lose_after: usize::MAX,
            started: false,
        };
        assert_eq!(run(&mut io, &SAVE), Ok(()));
        assert_eq!(io.read.get(), 10);
        assert_eq!(io.access, VALID);
    }
}
