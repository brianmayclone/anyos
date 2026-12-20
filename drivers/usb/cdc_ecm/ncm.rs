// SPDX-License-Identifier: MIT
//! CDC NCM 1.0 mode, NTB16 without CRC. Use one DMA page in each direction.
//! The NCM payload alignment applies *after* the Ethernet header.
//! See https://www.usb.org/sites/default/files/NCM11.pdf sections 3 and 6.
const PAGE: usize = 4096;
const MAX_FRAME: usize = 1514;
const MAX_FRAMES: usize = 32;
const MAX_TABLES: usize = 8;

fn word(data: &[u8], offset: usize) -> usize {
    u16::from_le_bytes([data[offset], data[offset + 1]]) as usize
}

fn write(data: &mut [u8], offset: usize, n: usize) {
    data[offset..offset + 2].copy_from_slice(&(n as u16).to_le_bytes());
}

#[derive(Clone, Copy)]
struct Alignment {
    divisor: usize,
    remainder: usize,
    table: usize,
}

impl Alignment {
    fn parse(data: &[u8]) -> Option<Self> {
        let divisor = word(data, 0);
        let remainder = word(data, 2);
        let table = word(data, 4);
        if !divisor.is_power_of_two()
            || divisor > PAGE
            || remainder >= divisor
            || table < 4
            || !table.is_power_of_two()
            || table > PAGE
        {
            return None;
        }
        Some(Self {
            divisor,
            remainder,
            table,
        })
    }
}

pub(super) struct Transport {
    pub(super) input: usize,
    output: usize,
    rx: Alignment,
    tx: Alignment,
    sequence: u16,
    pub(super) formats: u8,
}

impl Transport {
    pub(super) fn parameters(data: &[u8]) -> Option<Self> {
        if data.len() != 28 || word(data, 0) != 28 || data[2] & 1 == 0 {
            return None;
        }
        let size = |offset: usize| {
            let n = u32::from_le_bytes(data[offset..offset + 4].try_into().ok()?) as usize;
            (n >= 2048).then_some(n.min(PAGE))
        };
        let this = Self {
            input: size(4)?,
            output: size(16)?,
            rx: Alignment::parse(&data[8..])?,
            tx: Alignment::parse(&data[20..])?,
            sequence: 0,
            formats: data[2],
        };
        if this.frame_offset() + MAX_FRAME > this.output || this.rx.table + 16 > this.input {
            return None;
        }
        Some(this)
    }

    fn frame_offset(&self) -> usize {
        let after = 12usize.next_multiple_of(self.tx.table) + 16;
        after
            + (self.tx.remainder + self.tx.divisor - (after + 14) % self.tx.divisor)
                % self.tx.divisor
    }

    /// One frame per outgoing transfer. Pad a full final packet to avoid
    /// relying on a separate zero-length transaction below the NTB limit.
    pub(super) fn encode(&mut self, frame: &[u8], mps: usize, out: &mut [u8]) -> Option<usize> {
        if !(14..=MAX_FRAME).contains(&frame.len()) || mps == 0 {
            return None;
        }
        let table = 12usize.next_multiple_of(self.tx.table);
        let start = self.frame_offset();
        let end = start + frame.len();
        let len = end + usize::from(end % mps == 0 && end < self.output);
        if len > self.output {
            return None;
        }
        let buf = out.get_mut(..len)?;
        buf.fill(0);
        buf[..4].copy_from_slice(b"NCMH");
        write(buf, 4, 12);
        write(buf, 6, self.sequence as usize);
        self.sequence = self.sequence.wrapping_add(1);
        write(buf, 8, len);
        write(buf, 10, table);
        buf[table..table + 4].copy_from_slice(b"NCM0");
        write(buf, table + 4, 16);
        write(buf, table + 8, start);
        write(buf, table + 10, frame.len());
        buf[start..end].copy_from_slice(frame);
        Some(len)
    }

    /// Validate the whole chain before emitting anything. A table cannot
    /// alias a frame, another table or itself, even via a later NDP.
    pub(super) fn decode(&self, buf: &[u8], mut emit: impl FnMut(&[u8])) -> Option<usize> {
        if buf.len() < 12
            || buf.len() > self.input
            || &buf[..4] != b"NCMH"
            || word(buf, 4) != 12
            || word(buf, 8) != buf.len()
        {
            return None;
        }
        let mut regions = [(0usize, 0usize, false); MAX_FRAMES + MAX_TABLES];
        let (mut frames, mut tables) = (0, 0);
        let mut table = word(buf, 10);
        let mut reserve = |i: usize, start: usize, len: usize, frame: bool| {
            let end = start + len;
            if start < 12
                || end > buf.len()
                || regions[..i].iter().any(|&(a, b, _)| a < end && start < b)
            {
                return None;
            }
            regions[i] = (start, end, frame);
            Some(())
        };
        while table != 0 {
            if tables == MAX_TABLES
                || table % self.rx.table != 0
                || table + 8 > buf.len()
                || &buf[table..table + 4] != b"NCM0"
            {
                return None;
            }
            let n = word(buf, table + 4);
            if n < 16 || n % 4 != 0 {
                return None;
            }
            reserve(tables + frames, table, n, false)?;
            tables += 1;
            let entries = &buf[table + 8..table + n];
            if entries[entries.len() - 4..] != [0; 4] {
                return None;
            }
            for entry in entries[..entries.len() - 4].chunks_exact(4) {
                let start = word(entry, 0);
                let len = word(entry, 2);
                if frames == MAX_FRAMES
                    || !(14..=MAX_FRAME).contains(&len)
                    || (start + 14) % self.rx.divisor != self.rx.remainder
                {
                    return None;
                }
                reserve(tables + frames, start, len, true)?;
                frames += 1;
            }
            table = word(buf, table + 6);
        }
        if frames == 0 {
            return None;
        }
        for &(start, end, frame) in &regions[..tables + frames] {
            if frame {
                emit(&buf[start..end]);
            }
        }
        Some(frames)
    }
}
