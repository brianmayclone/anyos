// SPDX-License-Identifier: MIT
//! Xe-LPD (ADL-P/RPL-P) Type-C AUX engine. Consume only an unambiguous,
//! already active SST route. Never switch muxes, clocks or power ownership.
use super::displayport::{Aux, Error};

const HPD: u32 = 0x44470;
const HPD_PENDING: u32 = 0x44478;
const AUX_POWER: u32 = 0x45444;
const PIPE_A: u32 = 0x60400;
const BUFFER_A: u32 = 0x64000;
const BUSY: u32 = 1 << 31;
const DONE: u32 = 1 << 30;
const TIMEOUT: u32 = 1 << 28;
const RX_ERROR: u32 = 1 << 25;
const CLEAR: u32 = DONE | TIMEOUT | RX_ERROR;

pub trait Registers {
    fn read(&self, reg: u32) -> u32;
    fn write(&mut self, reg: u32, value: u32);
    fn micros(&self) -> u64;
}

pub fn supported(id: u16) -> bool {
    matches!(id, 0x4626 | 0x4628 | 0x462a | 0x46a0..=0x46a3 | 0x46a6 | 0x46a8 |
        0x46aa | 0x46b0..=0x46b3 | 0x46c0..=0x46c3 | 0xa720 | 0xa7a0 | 0xa7a8 | 0xa7aa | 0xa7ab)
}

pub struct Channel<R> {
    regs: R,
    pipe: u32,
    route: u32,
    buffer: u32,
    hpd_mask: u32,
    live: u32,
    power: u32,
    tunneled: bool,
}

impl<R: Registers> Channel<R> {
    pub fn active(regs: R) -> Option<Self> {
        let mut active = None;
        for pipe in (0..4).map(|p| PIPE_A + p * 0x1000) {
            let route = regs.read(pipe);
            if route & (1 << 31) != 0 && active.replace((pipe, route)).is_some() {
                return None;
            }
        }
        let (pipe, route) = active?;
        // PORT_A is encoded as 1, TC1..4 as 4..7. Reject MST and HDMI.
        let port = (route >> 27) & 15;
        if !(4..=7).contains(&port) || route >> 24 & 7 != 2 {
            return None;
        }
        let tc = port - 4;
        let hpd_mask = 0x10001 << tc;
        let live = regs.read(HPD) & hpd_mask;
        if live.count_ones() != 1 {
            return None;
        }
        let tunneled = live & (1 << tc) != 0;
        let power = 1 << (2 * (tc + if tunneled { 9 } else { 3 }));
        let buffer = BUFFER_A + (port - 1) * 0x100;
        let ch = Self {
            regs,
            pipe,
            route,
            buffer,
            hpd_mask,
            live,
            power,
            tunneled,
        };
        ch.check().ok()?;
        let ctrl = ch.regs.read(buffer + 16);
        if ctrl & BUSY != 0 {
            return None;
        }
        Some(ch)
    }

    pub fn path(&self) -> (u32, bool) {
        ((self.buffer - BUFFER_A) / 0x100 - 2, self.tunneled)
    }

    fn check(&self) -> Result<(), Error> {
        let live = self.regs.read(HPD) & self.hpd_mask;
        if live == 0 {
            return Err(Error::Disconnected);
        }
        if live != self.live
            || self.regs.read(HPD_PENDING) & self.hpd_mask != 0
            || self.regs.read(self.pipe) != self.route
        {
            return Err(Error::Changed);
        }
        let power = self.regs.read(AUX_POWER);
        if power == u32::MAX || power & self.power == 0 {
            return Err(Error::Disconnected);
        }
        let buf = self.regs.read(self.buffer);
        if buf & (1 << 31 | 1 << 7) != 1 << 31 {
            return Err(Error::Disconnected);
        }
        Ok(())
    }

    fn exchange(&mut self, request: u8, addr: u32, bytes: &mut [u8]) -> Result<usize, Error> {
        // This transport only accepts the monitor discovery operations.
        let n = bytes.len();
        if n > 16
            || !matches!(
                (request, addr, n),
                (9, 0..=0xfffff, 1..=16) | (4, 0x50, 1) | (5, 0x50, 1..=16) | (1, 0x50, 0)
            )
        {
            return Err(Error::Invalid);
        }
        let write = request == 4;
        let mut tx = [0u8; 20];
        tx[..4].copy_from_slice(&[
            (request << 4) | (addr >> 16) as u8,
            (addr >> 8) as u8,
            addr as u8,
            n.saturating_sub(1) as u8,
        ]);
        let len = if write {
            tx[4] = bytes[0];
            5
        } else if n == 0 {
            3
        } else {
            4
        };
        let ctl = self.buffer + 16;
        self.check()?;
        if self.regs.read(ctl) & BUSY != 0 {
            return Err(Error::Timeout);
        }
        for (i, word) in tx.chunks_exact(4).take((len + 3) / 4).enumerate() {
            self.regs.write(
                ctl + 4 + i as u32 * 4,
                u32::from_be_bytes(word.try_into().unwrap()),
            );
        }
        self.check()?;
        let cmd = BUSY
            | CLEAR
            | (3 << 26)
            | ((len as u32) << 20)
            | (u32::from(self.tunneled) << 11)
            | (17 << 5)
            | 31;
        self.regs.write(ctl, cmd);
        let start = self.regs.micros();
        let mut status = BUSY;
        // Bound both wall time and iterations in case the early clock stops.
        for _ in 0..100_000 {
            status = self.regs.read(ctl);
            if status & BUSY == 0 {
                break;
            }
            if self.regs.micros().wrapping_sub(start) >= 6000 {
                break;
            }
            core::hint::spin_loop();
        }
        if status & BUSY != 0 {
            return Err(Error::Timeout);
        }
        self.check()?;
        self.regs.write(ctl, status & CLEAR);
        if status & TIMEOUT != 0 {
            return Err(Error::Timeout);
        }
        if status & (RX_ERROR | DONE) != DONE {
            return Err(Error::Invalid);
        }
        let count = ((status >> 20) & 31) as usize;
        if !(1..=17).contains(&count) {
            return Err(Error::Short);
        }
        let mut rx = [0; 20];
        for (i, word) in rx.chunks_exact_mut(4).take(count.div_ceil(4)).enumerate() {
            word.copy_from_slice(&self.regs.read(ctl + 4 + i as u32 * 4).to_be_bytes());
        }
        self.check()?;
        match rx[0] >> 4 {
            0 => (),
            2 | 8 => return Err(Error::Defer),
            1 | 4 => return Err(Error::Nack),
            _ => return Err(Error::Invalid),
        }
        if write {
            return match count {
                1 => Ok(n),
                2 if rx[1] <= 1 => Ok(rx[1] as usize),
                _ => Err(Error::Short),
            };
        }
        if count != n + 1 {
            return Err(Error::Short);
        }
        bytes.copy_from_slice(&rx[1..count]);
        Ok(n)
    }
}

impl<R: Registers> Aux for Channel<R> {
    fn transfer(&mut self, request: u8, address: u32, payload: &mut [u8]) -> Result<usize, Error> {
        self.exchange(request, address, payload)
    }
    fn generation(&self) -> Result<u64, Error> {
        self.check()?;
        Ok((u64::from(self.route) << 32) | u64::from(self.live))
    }
    fn delay_us(&mut self, us: u32) {
        let start = self.regs.micros();
        for _ in 0..100_000 {
            if self.regs.micros().wrapping_sub(start) >= u64::from(us) {
                break;
            }
            core::hint::spin_loop();
        }
    }
}
