// SPDX-License-Identifier: MIT
//! Input stream zero uses its own BDL and tag 2. Playback keeps tag 1.
//! Only the session broker may start this stream.
use super::*;

const SD: u32 = 0x80;
const PAGES: usize = 16;
const BYTES: usize = PAGES * BUF_SIZE;

pub(super) struct InputDma {
    base: PhysAddr,
    tail: usize,
    last: u32,
}

impl InputDma {
    pub(super) fn allocate() -> Option<Self> {
        // One BDL page followed by a contiguous 341 ms ring. Never shared
        // with user memory. Kept for the controller lifetime, like output.
        let base = physical::alloc_contiguous(PAGES + 1)?;
        let dma = Self {
            base,
            tail: 0,
            last: 0,
        };
        let bdl = phys_to_virt_or_identity(base) as *mut BdlEntry;
        for i in 0..PAGES {
            let addr = base.as_u64() + ((i + 1) * BUF_SIZE) as u64;
            unsafe {
                bdl.add(i).write(BdlEntry {
                    addr_low: addr as u32,
                    addr_high: (addr >> 32) as u32,
                    length: BUF_SIZE as u32,
                    ioc: 0,
                });
            }
        }
        Some(dma)
    }
    fn buffer(&self) -> *mut u8 {
        unsafe { phys_to_virt_or_identity(self.base).add(BUF_SIZE) }
    }
}

pub(crate) fn available() -> bool {
    HDA.lock().as_ref().is_some_and(|s| s.capture.is_some())
}

fn control(mmio: u64, value: u32) -> bool {
    unsafe {
        mmio_write8(mmio, SD + SD_CTL, value as u8);
        for _ in 0..10000 {
            if mmio_read8(mmio, SD + SD_CTL) & 3 == value as u8 {
                return true;
            }
            core::hint::spin_loop();
        }
    }
    false
}

fn stop_locked(s: &mut HdaState, amp: InputAmp) {
    control(s.mmio, 0);
    codec_command(s, amp.adc, VERB_SET_STREAM);
    codec_command(s, amp.pin, VERB_SET_PIN_WIDGET);
    if let Some(dma) = &s.capture {
        unsafe {
            core::ptr::write_bytes(dma.buffer(), 0, BYTES);
        }
    }
}

pub(crate) fn stop() {
    let mut guard = HDA.lock();
    if let Some(s) = guard.as_mut() {
        if let Some(amp) = s.input {
            stop_locked(s, amp);
        }
    }
}

pub(crate) fn start(now: u32) -> Option<()> {
    let mut guard = HDA.lock();
    let s = guard.as_mut()?;
    let amp = s.input?;
    let mmio = s.mmio;
    let dma = s.capture.as_mut()?;
    if !control(mmio, 0) || !control(mmio, SD_CTL_SRST) || !control(mmio, 0) {
        return None;
    }
    dma.tail = 0;
    dma.last = now;
    unsafe {
        core::ptr::write_bytes(dma.buffer(), 0, BYTES);
        mmio_write8(mmio, SD + SD_STS, 0x1c);
        mmio_write16(mmio, SD + SD_FMT, FMT_48KHZ_16BIT_STEREO);
        mmio_write32(mmio, SD + SD_CBL, BYTES as u32);
        mmio_write16(mmio, SD + SD_LVI, (PAGES - 1) as u16);
        mmio_write32(mmio, SD + SD_BDLPL, dma.base.as_u64() as u32);
        mmio_write32(mmio, SD + SD_BDLPU, (dma.base.as_u64() >> 32) as u32);
        mmio_write8(mmio, SD + SD_CTL + 2, 2 << 4);
    }
    if codec_command(s, amp.adc, VERB_SET_POWER).is_none()
        || codec_command(s, amp.pin, VERB_SET_PIN_WIDGET | 0x20).is_none()
        || codec_command(s, amp.adc, VERB_SET_FORMAT | FMT_48KHZ_16BIT_STEREO as u32).is_none()
        || codec_command(s, amp.adc, VERB_SET_STREAM | 0x20).is_none()
        || !control(mmio, SD_CTL_RUN)
    {
        stop_locked(s, amp);
        return None;
    }
    Some(())
}

/// Consume completed samples only. On overrun drop the stale backlog
/// instead of replaying data from an earlier turn of the ring.
pub(crate) fn read(out: &mut [u8], now: u32) -> Option<usize> {
    let mut guard = HDA.lock();
    let s = guard.as_mut()?;
    let dma = s.capture.as_mut()?;
    let head = unsafe { mmio_read32(s.mmio, SD + SD_LPIB) } as usize & !3;
    if head > BYTES || unsafe { mmio_read8(s.mmio, SD + SD_STS) } & 0x18 != 0 {
        return None;
    }
    let head = head % BYTES;
    let elapsed = now.wrapping_sub(dma.last);
    let mut available = (head + BYTES - dma.tail) % BYTES;
    // Keep at least one full DMA page between the copy and the writer.
    if elapsed > 300 || available > BYTES - BUF_SIZE {
        dma.tail = head;
        dma.last = now;
        return Some(0);
    }
    available = available.min(out.len()).min(BYTES - dma.tail) & !3;
    if available > 0 {
        core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
        unsafe {
            core::ptr::copy_nonoverlapping(dma.buffer().add(dma.tail), out.as_mut_ptr(), available);
        }
        dma.tail = (dma.tail + available) % BYTES;
        dma.last = now;
    }
    Some(available)
}
