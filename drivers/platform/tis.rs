// SPDX-License-Identifier: MIT
//! PC Client FIFO, locality zero only. No raw command interface.
use super::{check_reply, Error, QUERY, REPLY};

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

fn wait(io: &impl Port, reg: usize, mask: u8, value: u8, burst: bool) -> Result<(), Error> {
    for _ in 0..10_000_000 {
        let v = io.word(reg);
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

fn exchange(io: &mut impl Port) -> Result<(), Error> {
    io.put(STS, READY);
    wait(io, STS, READY, READY, false)?;
    for (i, b) in QUERY.iter().enumerate() {
        wait(io, STS, 0, 0, true)?;
        io.put(FIFO, *b);
        wait(io, STS, VALID, VALID, false)?;
        if (io.byte(STS) & EXPECT != 0) != (i + 1 < QUERY.len()) {
            return Err(Error::Response);
        }
    }
    io.put(STS, GO);
    let mut reply = [0; REPLY];
    for i in 0..REPLY {
        wait(io, STS, VALID | AVAILABLE, VALID | AVAILABLE, true)?;
        reply[i] = io.byte(FIFO);
        if i == 5 && reply[2..6] != (REPLY as u32).to_be_bytes() {
            return Err(Error::Response);
        }
    }
    wait(io, STS, VALID, VALID, false)?;
    if io.byte(STS) & AVAILABLE != 0 {
        return Err(Error::Response);
    }
    check_reply(&reply)
}

pub(super) fn identify(io: &mut impl Port) -> Result<(), Error> {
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
            if io.byte(ACCESS) & (VALID | ACTIVE | 2) == VALID | ACTIVE {
                io.put(ACCESS, ACTIVE);
            }
            return Err(e);
        }
    }
    let status = io.byte(STS);
    let result = if status & (AVAILABLE | EXPECT) != 0 || (!acquired && status & READY == 0) {
        Err(Error::Busy)
    } else {
        let result = exchange(io);
        if io.byte(ACCESS) & (ACTIVE | VALID) == ACTIVE | VALID {
            io.put(STS, READY);
        }
        result
    };
    if acquired && io.byte(ACCESS) & (ACTIVE | VALID) == ACTIVE | VALID {
        io.put(ACCESS, ACTIVE);
    }
    result
}

#[cfg(test)]
mod tests {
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
                _ => self.byte(reg) as u32,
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
}
