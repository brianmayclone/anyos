// SPDX-License-Identifier: MIT
//! UVC VideoStreaming controls and one frame assembler per input stream.
//! Transport supplies complete payload transfers, never raw USB fragments.
//! No endpoint is opened here.

extern crate alloc;
use self::alloc::vec::Vec;

#[derive(Clone, Copy)]
pub struct Probe {
    format: u8,
    index: u8,
    frame: u8,
    interval: u32,
    raw_bytes: usize,
}

impl Probe {
    /// Select the advertised default frame from a discovery record.
    pub fn from_record(r: &[u8]) -> Option<Self> {
        if r.len() != super::RECORD
            || r[0] != super::CAMERA
            || r[3] & 128 == 0
            || !matches!(r[5], 1 | 2)
            || r[6] == 0
            || r[7] == 0
        {
            return None;
        }
        let width = super::word(r, 8) as usize;
        let height = super::word(r, 10) as usize;
        let interval = u32::from_le_bytes(r[12..16].try_into().ok()?);
        if !(1..=8192).contains(&width)
            || !(1..=8192).contains(&height)
            || (r[5] == 2 && width % 2 != 0)
            || interval == 0
        {
            return None;
        }
        Some(Self {
            format: r[5],
            index: r[6],
            frame: r[7],
            interval,
            raw_bytes: width * height * 2,
        })
    }

    /// Build a SET_CUR(VS_PROBE_CONTROL) with fixed frame interval.
    /// The caller obtains the control length through GET_LEN.
    pub fn encode(self, buf: &mut [u8]) -> bool {
        if !matches!(buf.len(), 26 | 34 | 48) {
            return false;
        }
        buf.fill(0);
        buf[..4].copy_from_slice(&[1, 0, self.index, self.frame]);
        buf[4..8].copy_from_slice(&self.interval.to_le_bytes());
        true
    }

    /// Validate GET_CUR before committing that exact reply. Refuse mode
    /// changes and sizes beyond the transport and frame size limits.
    pub fn accept(self, reply: &[u8], max_transfer: usize, limit: usize) -> Option<Frames> {
        if !matches!(reply.len(), 26 | 34 | 48)
            || reply[2] != self.index
            || reply[3] != self.frame
            || reply[4..8] != self.interval.to_le_bytes()
        {
            return None;
        }
        let size = u32::from_le_bytes(reply[18..22].try_into().ok()?) as usize;
        let payload = u32::from_le_bytes(reply[22..26].try_into().ok()?) as usize;
        if size < 4
            || size > limit
            || !(3..=max_transfer).contains(&payload)
            || (self.format == 2 && size != self.raw_bytes)
        {
            return None;
        }
        let mut buf = Vec::new();
        buf.try_reserve_exact(size).ok()?;
        buf.resize(size, 0);
        Some(Frames {
            buf,
            jpeg: self.format == 1,
            payload,
            used: 0,
            done: 0,
            fid: None,
            skip: false,
        })
    }
}

pub struct Frames {
    buf: Vec<u8>,
    jpeg: bool,
    payload: usize,
    used: usize,
    done: usize,
    fid: Option<u8>,
    skip: bool,
}

impl Frames {
    /// Exchange the frame that push() just returned for another buffer of the
    /// same size, so that it can be read while the next one is assembled.
    pub fn take(&mut self, other: &mut Vec<u8>) -> usize {
        if other.len() != self.buf.len() {
            return 0;
        }
        core::mem::swap(&mut self.buf, other);
        core::mem::take(&mut self.done)
    }

    /// Call on transfer loss. Resume only on a fresh frame ID.
    pub fn discard(&mut self) {
        self.used = 0;
        self.skip = true;
    }

    /// Return one complete frame at EOF, borrowed until the next transfer.
    pub fn push(&mut self, data: &[u8]) -> Option<&[u8]> {
        if data.len() < 2 {
            self.discard();
            return None;
        }
        let header = data[0] as usize;
        let flags = data[1];
        let id = flags & 1;
        if self.fid != Some(id) {
            self.skip = self.skip && self.fid.is_none();
            self.fid = Some(id);
            self.used = 0;
        }
        let min_header = 2 + 4 * usize::from(flags & 4 != 0) + 6 * usize::from(flags & 8 != 0);
        if self.skip
            || flags & 0x40 != 0
            || data.len() > self.payload
            || !(min_header..=data.len()).contains(&header)
            || data.len() - header > self.buf.len() - self.used
        {
            self.discard();
            return None;
        }
        let end = self.used + data.len() - header;
        self.buf[self.used..end].copy_from_slice(&data[header..]);
        self.used = end;
        if flags & 2 == 0 {
            return None;
        }
        self.discard();
        // Some cameras fill the last packet of a JPEG image with zeros.
        let end = if self.jpeg {
            self.buf[..end].iter().rposition(|&b| b != 0).map_or(0, |i| i + 1)
        } else {
            end
        };
        let frame = &self.buf[..end];
        let whole = if self.jpeg {
            frame.starts_with(&[0xff, 0xd8]) && frame.ends_with(&[0xff, 0xd9])
        } else {
            end == self.buf.len()
        };
        self.done = if whole { end } else { 0 };
        whole.then_some(frame)
    }
}

impl Frames {
    pub fn frame_size(&self) -> usize {
        self.buf.len()
    }

    pub fn transfer_size(&self) -> usize {
        self.payload
    }
}

/// Agree on a mode while the default alternate is selected: bulk streams stay
/// there, isochronous ones switch to an alternate that carries the payload.
/// The whole accepted reply goes to COMMIT, including trailing fields.
pub fn negotiate(
    mode: &[u8],
    max_transfer: usize,
    limit: usize,
    mut control: impl FnMut(u8, u16, &mut [u8]) -> Option<usize>,
) -> Option<Frames> {
    let probe = Probe::from_record(mode)?;
    if !matches!((mode[4], mode[2]), (2, 0) | (1, 1..)) {
        return None;
    }
    const PROBE: u16 = 0x0100;
    const COMMIT: u16 = 0x0200;
    let mut length = [0; 2];
    if control(0x85, PROBE, &mut length)? != 2 {
        return None;
    }
    let n = u16::from_le_bytes(length) as usize;
    let mut storage = [0; 48];
    let reply = storage.get_mut(..n)?;
    if !probe.encode(reply) || control(1, PROBE, reply)? != n || control(0x81, PROBE, reply)? != n {
        return None;
    }
    let frames = probe.accept(reply, max_transfer, limit)?;
    if control(1, COMMIT, reply)? != n {
        return None;
    }
    Some(frames)
}
