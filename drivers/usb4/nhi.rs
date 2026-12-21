// SPDX-License-Identifier: MIT
//! Polled USB4 NHI control transport for an exclusively owned ring pair.
//! A firmware connection manager must relinquish the NHI before attachment.
use super::{usb4_config::Control, usb4_dp::Error};
use core::{
    ptr,
    sync::atomic::{fence, Ordering},
};

const TX: usize = 0;
const RX: usize = 0x8000;
const TX_CTL: usize = 0x19800;
const RX_CTL: usize = 0x29800;
const ENABLE: u32 = 1 << 31;
const RAW: u32 = 1 << 30;
const COMPLETE: u32 = 2 << 20;
const POST: u32 = 4 << 20;
const COUNT: usize = 4;
const FRAME: usize = 256;
const RX_DESC: usize = COUNT * 16;
const DATA: usize = 256;

/// The caller serializes unplug and ring submission. Generation changes also
/// cover power transitions. These callbacks must not sleep under a spinlock.
pub trait Host {
    fn generation(&self) -> u64;
    fn millis(&self) -> u64;
    fn sleep_ms(&mut self);
    /// Retire the reservation and keep DMA pinned until the controller is idle.
    fn retire(&mut self);
}

pub struct Rings<'a, H: Host> {
    host: &'a mut H,
    bar: *mut u32,
    dma: *mut u8,
    generation: u64,
    index: usize,
    retired: bool,
}

impl<'a, H: Host> Rings<'a, H> {
    fn read(&self, reg: usize) -> u32 {
        unsafe { ptr::read_volatile(self.bar.add(reg / 4)) }
    }
    fn write(&self, reg: usize, value: u32) {
        unsafe { ptr::write_volatile(self.bar.add(reg / 4), value) }
    }
    fn word(&self, off: usize) -> *mut u32 {
        unsafe { self.dma.add(off).cast() }
    }
    fn put(&self, off: usize, v: u32) {
        unsafe { ptr::write_volatile(self.word(off), v) }
    }
    fn get(&self, off: usize) -> u32 {
        unsafe { ptr::read_volatile(self.word(off)) }
    }

    /// # Safety
    /// The caller owns an initialized USB4 NHI with interrupts masked on
    /// hop zero, BAR0 mapped UC through 0x39643, and one exclusive coherent
    /// 4 KiB page at device address iova. Keep both mappings alive until
    /// retirement AND DMA quiescence. Never pass an inherited firmware ring.
    pub unsafe fn attach(
        host: &'a mut H,
        bar: *mut u32,
        dma: *mut u8,
        iova: u64,
    ) -> Result<Self, Error> {
        if bar.is_null()
            || bar as usize & 3 != 0
            || dma.is_null()
            || dma as usize & 4095 != 0
            || iova == 0
            || iova & 4095 != 0
        {
            return Err(Error::Invalid);
        }
        let generation = host.generation();
        let r = Self {
            host,
            bar,
            dma,
            generation,
            index: 0,
            retired: true,
        };
        let caps = r.read(0x39640);
        if caps == u32::MAX || caps & 0x3ff == 0 {
            return Err(Error::Io);
        }
        for reg in [
            TX_CTL,
            RX_CTL,
            TX,
            TX + 4,
            TX + 8,
            TX + 12,
            RX,
            RX + 4,
            RX + 8,
            RX + 12,
        ] {
            if r.read(reg) != 0 {
                return Err(Error::Busy);
            }
        }
        if r.host.generation() != generation {
            return Err(Error::Changed);
        }
        let mut r = r;
        r.retired = false;
        for (reg, ctl, offset) in [(RX, RX_CTL, RX_DESC), (TX, TX_CTL, 0)] {
            let base = iova + offset as u64;
            for n in 0..COUNT {
                let buf = iova + (DATA + FRAME * (n + if reg == RX { COUNT } else { 0 })) as u64;
                let desc = offset + n * 16;
                r.put(desc, buf as u32);
                r.put(desc + 4, (buf >> 32) as u32);
                r.put(desc + 8, 0);
                r.put(desc + 12, 0);
            }
            fence(Ordering::Release);
            r.write(reg, base as u32);
            r.write(reg + 4, (base >> 32) as u32);
            r.write(
                reg + 12,
                COUNT as u32 | if reg == RX { (FRAME as u32) << 16 } else { 0 },
            );
            r.write(ctl + 4, 0);
            r.write(ctl, ENABLE | RAW);
            if r.read(ctl) & (ENABLE | RAW) != ENABLE | RAW {
                return Err(Error::Io);
            }
        }
        Ok(r)
    }

    fn send(
        &mut self,
        kind: u8,
        request: &[u8],
        reply: &mut [u8; 24],
    ) -> Result<(u8, usize), Error> {
        let i = self.index;
        let next = (i + 1) % COUNT;
        let tx = i * 16 + 8;
        let rx = RX_DESC + tx;
        let data = DATA + i * FRAME;
        unsafe { ptr::copy_nonoverlapping(request.as_ptr(), self.dma.add(data), request.len()) };
        self.put(rx, POST);
        self.put(tx, POST | u32::from(kind) * 0x11000 | request.len() as u32);
        fence(Ordering::Release);
        self.write(RX + 8, next as u32);
        if self.host.generation() != self.generation {
            return Err(Error::Changed);
        }
        self.write(TX + 8, (next as u32) << 16);
        let start = self.host.millis();
        for _ in 0..101 {
            if self.host.generation() != self.generation {
                return Err(Error::Changed);
            }
            let status = self.get(rx);
            if status & self.get(tx) & COMPLETE != 0 {
                fence(Ordering::Acquire);
                let len = (status & 4095) as usize;
                let eof = ((status >> 12) & 15) as u8;
                if eof == 5 {
                    return Err(Error::Changed);
                }
                if status & 0x5f0000 != 0 || eof != kind || len != 40 - request.len() {
                    return Err(Error::Verify);
                }
                unsafe {
                    ptr::copy_nonoverlapping(
                        self.dma.add(data + COUNT * FRAME),
                        reply.as_mut_ptr(),
                        len,
                    )
                };
                self.index = next;
                return Ok((eof, len));
            }
            if self.host.millis().wrapping_sub(start) >= 100 {
                break;
            }
            self.host.sleep_ms();
        }
        Err(Error::Io)
    }
}

impl<H: Host> Control for Rings<'_, H> {
    fn exchange(
        &mut self,
        g: u64,
        kind: u8,
        request: &[u8],
        reply: &mut [u8; 24],
    ) -> Result<(u8, usize), Error> {
        if self.retired {
            return Err(Error::Cleanup);
        }
        if !matches!((kind, request.len()), (1, 16) | (2, 24)) {
            return Err(Error::Invalid);
        }
        if g != self.generation || self.host.generation() != g {
            self.quarantine();
            return Err(Error::Changed);
        }
        let result = self.send(kind, request, reply);
        if result.is_err() {
            self.quarantine()
        }
        result
    }
    fn millis(&self) -> u64 {
        self.host.millis()
    }
    fn wait_one_ms(&mut self) {
        self.host.sleep_ms()
    }
    fn quarantine(&mut self) {
        if !self.retired {
            self.retired = true;
            self.host.retire();
        }
    }
}
impl<H: Host> Drop for Rings<'_, H> {
    fn drop(&mut self) {
        self.quarantine()
    }
}
