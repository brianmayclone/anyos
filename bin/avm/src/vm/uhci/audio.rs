//! USB Audio Class 1, output only. One full-speed frame carries 48 stereo
//! S16_LE samples per channel, already in the native anyOS mixer format.
use alloc::{vec, vec::Vec};
const PACKET: usize = 48 * 4;
const CONFIG: &[u8] = &[
    9, 2, 100, 0, 2, 1, 0, 0x80, 50,
    // AudioControl, USB streaming input terminal and speaker output.
    9, 4, 0, 0, 0, 1, 1, 0, 0, 9, 0x24, 1, 0, 1, 30, 0, 1, 1, 12, 0x24, 2, 1, 1, 1, 0, 2, 3, 0, 0,
    0, 9, 0x24, 3, 2, 1, 3, 0, 1, 0, // AudioStreaming idle and active alternate settings.
    9, 4, 1, 0, 0, 1, 2, 0, 0, 9, 4, 1, 1, 1, 1, 2, 0, 0, 7, 0x24, 1, 1, 1, 1, 0, 11, 0x24, 2, 1,
    2, 2, 16, 1, 0x80, 0xbb, 0, // Adaptive isochronous OUT, fixed rate.
    9, 5, 1, 9, 192, 0, 1, 0, 0, 7, 0x25, 1, 0, 0, 0, 0,
];
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Speaker {
    pub addr: u8,
    configured: bool,
    active: bool,
    pending: Option<(u8, u8)>,
    reply: Vec<u8>,
    pcm: Vec<u8>,
    playing: bool,
    idle: u32,
}
impl Speaker {
    fn setup(&mut self, b: &[u8]) -> Option<()> {
        if b.len() != 8 {
            return None;
        }
        self.pending = None;
        let v = u16::from_le_bytes([b[2], b[3]]);
        let index = u16::from_le_bytes([b[4], b[5]]);
        let n = u16::from_le_bytes([b[6], b[7]]) as usize;
        self.reply = match (b[0], b[1], v, index) {
            (0x80, 6, 0x100, 0) => vec![
                18, 1, 0x10, 1, 0, 0, 0, 64, 255, 254, 4, 0, 0, 1, 0, 1, 0, 1,
            ],
            (0x80, 6, 0x200, 0) => CONFIG.to_vec(),
            (0x80, 6, 0x300, _) => vec![4, 3, 9, 4],
            (0x80, 6, 0x301, _) => {
                let name = b"AVM Speakers";
                let mut out = vec![(name.len() * 2 + 2) as u8, 3];
                for &c in name {
                    out.extend_from_slice(&[c, 0]);
                }
                out
            }
            (0x80..=0x82, 0, 0, _) => vec![0, 0],
            (0x80, 8, 0, 0) => vec![self.configured as u8],
            (0x81, 10, 0, 0..=1) => vec![(self.active && index == 1) as u8],
            (0, 5, 0..=127, 0) | (0, 9, 0..=1, 0) if n == 0 => {
                self.pending = Some((b[1], b[2]));
                vec![]
            }
            (1, 11, 0..=1, 1) if self.configured && n == 0 => {
                self.pending = Some((11, b[2]));
                vec![]
            }
            (1, 11, 0, 0) | (2, 1, 0, 1) if n == 0 => vec![],
            _ => return None,
        };
        self.reply.truncate(n);
        Some(())
    }
    pub fn transact(&mut self, pid: u8, ep: u8, buf: &mut [u8]) -> Result<usize, bool> {
        match (pid, ep) {
            (0x2d, 0) => {
                self.setup(buf).ok_or(true)?;
                Ok(8)
            }
            (0xe1, 0) if buf.is_empty() => Ok(0),
            (0x69, 0) => {
                match self.pending.take() {
                    Some((5, v)) => self.addr = v,
                    Some((9, v)) => {
                        self.configured = v == 1;
                        self.active = false;
                        self.playing = false;
                        self.pcm.clear()
                    }
                    Some((11, v)) => {
                        self.active = v == 1;
                        if !self.active {
                            self.idle = 12
                        }
                    }
                    _ => {}
                }
                let n = buf.len().min(self.reply.len());
                buf[..n].copy_from_slice(&self.reply[..n]);
                self.reply.drain(..n);
                Ok(n)
            }
            (0xe1, 1) if self.active && buf.len() <= PACKET && buf.len() % 4 == 0 => {
                // Isochronous packets cannot retry. Bound latency during host
                // underruns and device removal, preserving frame boundaries.
                if self.pcm.len() + buf.len() > PACKET * 96 {
                    self.pcm.drain(..PACKET);
                }
                self.pcm.extend_from_slice(buf);
                self.idle = 0;
                Ok(buf.len())
            }
            _ => Err(true),
        }
    }
    pub fn flush(&mut self, elapsed: u32, write: impl FnOnce(&[u8]) -> usize) {
        // Prime the mixer before starting a new stream. The vCPU may be
        // descheduled between USB frames. Drain short effects on idle or
        // when the guest selects alternate setting zero.
        let drain = self.idle >= 12;
        self.idle = self.idle.saturating_add(elapsed);
        if drain {
            self.playing = false
        }
        if self.pcm.is_empty() {
            return;
        }
        let min = if self.playing { 4 } else { 64 };
        if !drain && self.pcm.len() < min * PACKET {
            return;
        }
        let n = write(&self.pcm);
        if n > 0 && n <= self.pcm.len() && n % 4 == 0 {
            self.pcm.drain(..n);
            self.playing = !drain;
        }
    }
}
#[cfg(test)]
#[path = "../../../../../drivers/usb/audio/format.rs"]
mod driver;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_driver_sees_only_fixed_stereo_playback() {
        assert_eq!(CONFIG.len(), CONFIG[2] as usize);
        let mode = driver::select(CONFIG, false).unwrap();
        assert_eq!(
            (
                mode.interface,
                mode.alternate,
                mode.endpoint,
                mode.max_packet
            ),
            (1, 1, 1, 192)
        );
        assert!(!mode.set_rate && mode.clock.is_none());
    }
    #[test]
    fn short_sounds_flush_after_idle() {
        let mut dev = Speaker {
            active: true,
            ..Speaker::default()
        };
        dev.transact(0xe1, 1, &mut [42; 192]).unwrap();
        dev.flush(12, |_| panic!("premature start"));
        dev.flush(1, |buf| {
            assert_eq!(buf, &[42; 192]);
            buf.len()
        });
        assert!(dev.pcm.is_empty());
    }
    #[test]
    fn isochronous_stream_starts_on_set_interface_and_bounds_stalls() {
        let mut dev = Speaker::default();
        assert_eq!(dev.transact(0xe1, 1, &mut [0; 192]), Err(true));
        for req in [[0, 9, 1, 0, 0, 0, 0, 0], [1, 11, 1, 0, 1, 0, 0, 0]] {
            dev.transact(0x2d, 0, &mut req.clone()).unwrap();
            dev.transact(0x69, 0, &mut []).unwrap();
        }
        for i in 0..104 {
            assert_eq!(dev.transact(0xe1, 1, &mut [i; 192]), Ok(192));
        }
        assert_eq!(dev.pcm.len(), 96 * 192);
        dev.flush(1, |b| {
            assert_eq!(&b[..192], &[8; 192]);
            96
        });
        assert_eq!(dev.pcm.len(), 96 * 192 - 96);
        assert_eq!(dev.transact(0xe1, 1, &mut [1; 193]), Err(true));
        dev.transact(0x2d, 0, &mut [1, 11, 0, 0, 1, 0, 0, 0])
            .unwrap();
        dev.transact(0x69, 0, &mut []).unwrap();
        dev.flush(1, |buf| buf.len());
        assert!(dev.pcm.is_empty() && !dev.active)
    }
}
