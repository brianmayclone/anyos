// SPDX-License-Identifier: MIT
//! Fixed-rate stereo playback queues. The sink owns the master gain.
//! All counters are frames, except for slices and the external write ABI.
use alloc::vec;
use alloc::vec::Vec;

const CHANNELS: usize = 16;
const FRAME: usize = 4;
const CAPACITY: usize = 4096;
const PERIOD: usize = 1024;
const TARGET: usize = PERIOD * 3;
/// 128 ms. The device never holds more, however late the worker is.
const DEEPEST: usize = PERIOD * 6;

struct Stream {
    pid: u32,
    uid: u16,
    gain: u8,
    pcm: Vec<u8>,
    head: usize,
    len: usize,
    // Remaining device frames before this stream's last sample leaves DMA.
    dma_end: usize,
}

impl Stream {
    const fn new() -> Self {
        Self {
            pid: 0,
            uid: 0,
            gain: 100,
            pcm: Vec::new(),
            head: 0,
            len: 0,
            dma_end: 0,
        }
    }

    fn queued(&self) -> usize {
        self.len + self.dma_end
    }

    fn push(&mut self, data: &[u8]) -> usize {
        let n = (data.len() / FRAME).min(CAPACITY - self.len);
        if self.pcm.is_empty() {
            self.pcm = vec![0; CAPACITY * FRAME];
        }
        let offset = (self.head + self.len) % CAPACITY * FRAME;
        let first = (n * FRAME).min(self.pcm.len() - offset);
        self.pcm[offset..offset + first].copy_from_slice(&data[..first]);
        self.pcm[..n * FRAME - first].copy_from_slice(&data[first..n * FRAME]);
        self.len += n;
        n * FRAME
    }
}

/// What the device has played, for a recording that the user has allowed.
/// The newest sound replaces the oldest when nobody reads.
struct Tap {
    // Empty while nobody records.
    pcm: Vec<u8>,
    head: usize,
    len: usize,
}

impl Tap {
    const FRAMES: usize = 16384; // 341 ms

    fn push(&mut self, data: &[u8]) {
        for frame in data.chunks_exact(FRAME) {
            let at = (self.head + self.len) % Self::FRAMES * FRAME;
            self.pcm[at..at + FRAME].copy_from_slice(frame);
            if self.len == Self::FRAMES {
                self.head = (self.head + 1) % Self::FRAMES;
            } else {
                self.len += 1;
            }
        }
    }
}

pub(super) struct Streams {
    slots: [Stream; CHANNELS],
    queued: usize,
    // Frames to keep in the device. Grows when it ran dry with data waiting.
    target: usize,
    // Keep scratch space out of the kernel stack and never allocate in the pump.
    samples: [i32; PERIOD * 2],
    output: [u8; PERIOD * FRAME],
    pub(super) sleeping: u32,
    tap: Tap,
}

impl Streams {
    pub(super) const fn new() -> Self {
        Self {
            slots: [const { Stream::new() }; CHANNELS],
            queued: 0,
            target: TARGET,
            samples: [0; PERIOD * 2],
            output: [0; PERIOD * FRAME],
            sleeping: 0,
            tap: Tap { pcm: Vec::new(), head: 0, len: 0 },
        }
    }

    pub(super) fn write(&mut self, pid: u32, uid: u16, data: &[u8]) -> usize {
        if pid == 0 || data.len() < FRAME {
            return 0;
        }
        let i = self
            .slots
            .iter()
            .position(|s| s.pid == pid && s.uid == uid)
            .or_else(|| {
                self.slots
                    .iter()
                    .position(|s| s.pid == 0 && s.queued() == 0)
            })
            .or_else(|| self.slots.iter().position(|s| s.queued() == 0));
        let Some(i) = i else { return 0 };
        let s = &mut self.slots[i];
        if s.pid != pid || s.uid != uid {
            s.pid = pid;
            s.uid = uid;
            s.gain = 100;
            s.head = 0;
        }
        s.push(data)
    }

    // Ordinary exit drains accepted samples. The slot is no longer visible
    // and cannot be inherited by a new process or reused until it drains.
    pub(super) fn close(&mut self, pid: u32) {
        for s in &mut self.slots {
            if s.pid == pid {
                s.pid = 0;
            }
        }
    }

    pub(super) fn slot_pid(&self, slot: u32, uid: u16) -> Option<u32> {
        self.slots
            .get(slot as usize)
            .filter(|s| s.uid == uid && s.pid != 0)
            .map(|s| s.pid)
    }

    pub(super) fn gain(&mut self, pid: u32, uid: u16, set: Option<u32>) -> Option<u32> {
        let s = self
            .slots
            .iter_mut()
            .find(|s| pid != 0 && s.pid == pid && s.uid == uid)?;
        if let Some(value) = set {
            if value > 100 {
                return None;
            }
            s.gain = value as u8;
        }
        Some(s.gain as u32)
    }

    pub(super) fn pending(&self, pid: u32, uid: u16) -> usize {
        self.slots
            .iter()
            .find(|s| pid != 0 && s.pid == pid && s.uid == uid)
            .map_or(0, Stream::queued)
    }

    pub(super) fn recording_buffer() -> Vec<u8> {
        vec![0; Tap::FRAMES * FRAME]
    }

    /// Start the recording of the mix with a `recording_buffer`, or end it
    /// with an empty one. Sound from before is not in it. The caller frees the
    /// old buffer, after its locks.
    #[must_use]
    pub(super) fn listen(&mut self, buffer: Vec<u8>) -> Vec<u8> {
        debug_assert!(buffer.is_empty() || buffer.len() == Tap::FRAMES * FRAME);
        core::mem::replace(&mut self.tap, Tap { pcm: buffer, head: 0, len: 0 }).pcm
    }

    /// Whole frames that have left the device since the last call. What the
    /// device still holds comes later, so the sound fits the picture.
    pub(super) fn heard(&mut self, out: &mut [u8]) -> usize {
        let tap = &mut self.tap;
        let n = (out.len() / FRAME).min(tap.len.saturating_sub(self.queued));
        for frame in out[..n * FRAME].chunks_exact_mut(FRAME) {
            let at = tap.head * FRAME;
            frame.copy_from_slice(&tap.pcm[at..at + FRAME]);
            tap.head = (tap.head + 1) % Tap::FRAMES;
        }
        tap.len -= n;
        n * FRAME
    }

    /// The device has dropped what it held, so nobody has heard it.
    fn dropped(&mut self) {
        self.tap.len = self.tap.len.saturating_sub(self.queued);
        self.queued = 0;
    }

    pub(super) fn discard(&mut self) {
        self.dropped();
        for s in &mut self.slots {
            s.head = 0;
            s.len = 0;
            s.dma_end = 0;
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.slots.iter().any(|s| s.queued() != 0)
    }

    /// Discard this caller's queue. DMA may only be stopped when no other
    /// application's audio would be lost.
    pub(super) fn stop(&mut self, pid: u32, uid: u16) -> bool {
        let Some(s) = self
            .slots
            .iter_mut()
            .find(|s| pid != 0 && s.pid == pid && s.uid == uid)
        else {
            return false;
        };
        let had_data = s.queued() != 0;
        s.len = 0;
        s.dma_end = 0;
        if had_data && !self.busy() {
            self.dropped();
            true
        } else {
            false
        }
    }

    /// Render at most one period. Peek first, then commit exactly the prefix
    /// accepted by the driver. A full or draining DMA ring loses no samples.
    pub(super) fn pump(&mut self, queued: usize, submit: impl FnOnce(&[u8]) -> usize) {
        if queued == 0 && self.queued != 0 && self.slots.iter().any(|s| s.len != 0) {
            self.target = (self.target + PERIOD).min(DEEPEST);
        }
        let advanced = self.queued.saturating_sub(queued);
        self.queued = queued;
        let limit = PERIOD.min(self.target.saturating_sub(queued));
        let mut frames = 0;
        self.samples[..limit * 2].fill(0);
        for s in &mut self.slots {
            s.dma_end = s.dma_end.saturating_sub(advanced).min(queued);
            let n = limit.min(s.len);
            frames = frames.max(n);
            for (i, pair) in self.samples[..n * 2].chunks_exact_mut(2).enumerate() {
                let idx = (s.head + i) % CAPACITY * FRAME;
                for (lane, sample) in pair.iter_mut().enumerate() {
                    let p = idx + lane * 2;
                    let raw = i16::from_le_bytes([s.pcm[p], s.pcm[p + 1]]);
                    *sample += raw as i32 * s.gain as i32 / 100;
                }
            }
        }
        if frames == 0 {
            return;
        }
        let pcm = &mut self.output[..frames * FRAME];
        for (pair, &sample) in pcm.chunks_exact_mut(2).zip(&self.samples) {
            pair.copy_from_slice(&(sample.clamp(-32768, 32767) as i16).to_le_bytes());
        }
        let accepted = submit(pcm).min(pcm.len()) / FRAME;
        if !self.tap.pcm.is_empty() {
            self.tap.push(&pcm[..accepted * FRAME]);
        }
        for s in &mut self.slots {
            let n = accepted.min(s.len);
            if n > 0 {
                s.head = (s.head + n) % CAPACITY;
                s.len -= n;
                s.dma_end = queued + n;
            }
        }
        self.queued += accepted;
    }
}
