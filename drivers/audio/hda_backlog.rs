// SPDX-License-Identifier: MIT
//! Input stream zero, 48 kHz stereo with four bytes per frame.
pub(crate) const RING: usize = 65536;
pub(crate) const PAGE: usize = 4096;

pub(crate) struct Cursor {
    tail: usize,
    previous: usize,
    last: u32,
}

impl Cursor {
    pub(crate) fn new(now: u32) -> Self {
        Self {
            tail: 0,
            previous: 0,
            last: now,
        }
    }

    /// The caller validates and normalizes the aligned DMA position.
    pub(crate) fn read(&mut self, head: usize, now: u32, limit: usize) -> (usize, usize) {
        // Keep the old backlog separate until after the safety check.
        // Extra complete laps between observations are invisible to LPIB.
        let pending = (self.previous + RING - self.tail) % RING;
        let advance = (head + RING - self.previous) % RING;
        self.previous = head;
        let available = pending + advance;
        if now.wrapping_sub(self.last) > 300 || available > RING - PAGE {
            self.tail = head;
            self.last = now;
            return (head, 0);
        }
        let offset = self.tail;
        let count = available.min(limit).min(RING - offset) & !3;
        if count != 0 {
            self.tail = (offset + count) % RING;
            self.last = now;
        }
        (offset, count)
    }

    #[cfg(test)]
    pub(crate) fn tail(&self) -> usize {
        self.tail
    }
}
