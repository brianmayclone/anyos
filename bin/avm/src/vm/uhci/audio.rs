//! USB Audio Class 1: speakers and, if the machine has one, a microphone. One
//! full-speed frame carries 48 stereo S16_LE samples per channel in each
//! direction, already in the native format of anyOS.
use super::super::sound;
use alloc::{vec, vec::Vec};
const PACKET: usize = 48 * 4;
/// Sound kept ahead of the sound card, in packets of 1 ms, and the time over
/// which its lowest level is watched before the pace changes by one packet.
const AHEAD: core::ops::RangeInclusive<u32> = 40..=80;
const WATCH: u32 = 100;
const CONFIG: &[u8] = &[
    9, 2, 110, 0, 2, 1, 0, 0x80, 50,
    // AudioControl: input terminal 1 -> master mute/volume 3 -> speaker 2.
    9, 4, 0, 0, 0, 1, 1, 0, 0, 9, 0x24, 1, 0, 1, 40, 0, 1, 1,
    12, 0x24, 2, 1, 1, 1, 0, 2, 3, 0, 0, 0,
    10, 0x24, 6, 3, 1, 1, 3, 0, 0, 0,
    9, 0x24, 3, 2, 1, 3, 0, 3, 0, // AudioStreaming idle and active alternate settings.
    9, 4, 1, 0, 0, 1, 2, 0, 0, 9, 4, 1, 1, 1, 1, 2, 0, 0, 7, 0x24, 1, 1, 1, 1, 0, 11, 0x24, 2, 1,
    2, 2, 16, 1, 0x80, 0xbb, 0, // Adaptive isochronous OUT, fixed rate.
    9, 5, 1, 9, 192, 0, 1, 0, 0, 7, 0x25, 1, 0, 0, 0, 0,
];
/// The same with a microphone.
const CONFIG_MICROPHONE: &[u8] = &[
    9, 2, 184, 0, 3, 1, 0, 0x80, 50,
    9, 4, 0, 0, 0, 1, 1, 0, 0, 10, 0x24, 1, 0, 1, 62, 0, 2, 1, 2,
    12, 0x24, 2, 1, 1, 1, 0, 2, 3, 0, 0, 0,
    10, 0x24, 6, 3, 1, 1, 3, 0, 0, 0,
    9, 0x24, 3, 2, 1, 3, 0, 3, 0,
    // Microphone 4 -> output terminal 5.
    12, 0x24, 2, 4, 1, 2, 0, 2, 3, 0, 0, 0,
    9, 0x24, 3, 5, 1, 1, 0, 4, 0,
    9, 4, 1, 0, 0, 1, 2, 0, 0, 9, 4, 1, 1, 1, 1, 2, 0, 0, 7, 0x24, 1, 1, 1, 1, 0, 11, 0x24, 2, 1,
    2, 2, 16, 1, 0x80, 0xbb, 0,
    9, 5, 1, 9, 192, 0, 1, 0, 0, 7, 0x25, 1, 0, 0, 0, 0,
    9, 4, 2, 0, 0, 1, 2, 0, 0, 9, 4, 2, 1, 1, 1, 2, 0, 0, 7, 0x24, 1, 5, 1, 1, 0, 11, 0x24, 2, 1,
    2, 2, 16, 1, 0x80, 0xbb, 0, // Isochronous IN in step with the frames.
    9, 5, 0x82, 13, 192, 0, 1, 0, 0, 7, 0x25, 1, 0, 0, 0, 0,
];
/// Packets that a guest fetches before anyOS asks the user, and the pause that
/// ends this. Systems try out the microphone for a moment when they start.
const EARNEST: u32 = 300;
const SILENT_MS: u32 = 500;
/// Internal request: SET_INTERFACE of the microphone.
const SET_MICROPHONE: u8 = 0xf0;

// UAC1 master controls. Volume ranges from -60 to 0 dB in 1 dB steps.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Feature {
    MuteData,
    VolumeData,
    Mute(bool),
    Volume(i16),
}
const MIN_VOLUME: i16 = -60 * 256;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Speaker {
    pub addr: u8,
    configured: bool,
    active: bool,
    pending: Option<(u8, u8)>,
    feature: Option<Feature>,
    mute: bool,
    volume: i16,
    mixed: Vec<u8>,
    reply: Vec<u8>,
    pcm: Vec<u8>,
    playing: bool,
    idle: u32,
    watched: u32,
    asked: u32,
    lowest: u32,
    microphone: bool,
    recording: bool,
    /// Packets fetched from the microphone, and the time since the last one.
    fetched: u32,
    unheard: u32,
}
impl Speaker {
    pub fn new(microphone: bool) -> Self {
        Self { microphone, ..Self::default() }
    }

    /// Whether the guest records in earnest.
    pub fn listens(&self) -> bool {
        self.recording && self.fetched >= EARNEST && self.unheard < SILENT_MS
    }

    fn setup(&mut self, b: &[u8]) -> Option<()> {
        self.pending = None;
        self.feature = None;
        self.reply.clear();
        if b.len() != 8 {
            return None;
        }
        let v = u16::from_le_bytes([b[2], b[3]]);
        let index = u16::from_le_bytes([b[4], b[5]]);
        let n = u16::from_le_bytes([b[6], b[7]]) as usize;
        self.reply = match (b[0], b[1], v, index) {
            (0xa1, 0x81, 0x100, 0x300) if self.configured && n == 1 => vec![self.mute as u8],
            (0xa1, req @ 0x81..=0x84, 0x200, 0x300) if self.configured && n == 2 => {
                match req {
                    0x81 => self.volume,
                    0x82 => MIN_VOLUME,
                    0x83 => 0,
                    _ => 256,
                }.to_le_bytes().to_vec()
            }
            (0x21, 1, selector, 0x300) if self.configured => {
                self.feature = Some(match (selector, n) {
                    (0x100, 1) => Feature::MuteData,
                    (0x200, 2) => Feature::VolumeData,
                    _ => return None,
                });
                vec![]
            }
            (0x80, 6, 0x100, 0) => vec![
                // Systems remember what a product consists of.
                18, 1, 0x10, 1, 0, 0, 0, 64, 255, 254, 4 + self.microphone as u8, 0, 0, 1, 0, 1, 0, 1,
            ],
            (0x80, 6, 0x200, 0) => if self.microphone { CONFIG_MICROPHONE } else { CONFIG }.to_vec(),
            (0x80, 6, 0x300, _) => vec![4, 3, 9, 4],
            (0x80, 6, 0x301, _) => {
                let name: &[u8] = if self.microphone { b"AVM Sound" } else { b"AVM Speakers" };
                let mut out = vec![(name.len() * 2 + 2) as u8, 3];
                for &c in name {
                    out.extend_from_slice(&[c, 0]);
                }
                out
            }
            (0x80..=0x82, 0, 0, _) => vec![0, 0],
            (0x80, 8, 0, 0) => vec![self.configured as u8],
            (0x81, 10, 0, 0..=1) => vec![(self.active && index == 1) as u8],
            (0x81, 10, 0, 2) if self.microphone => vec![self.recording as u8],
            (0, 5, 0..=127, 0) | (0, 9, 0..=1, 0) if n == 0 => {
                self.pending = Some((b[1], b[2]));
                vec![]
            }
            (1, 11, 0..=1, 1) if self.configured && n == 0 => {
                self.pending = Some((11, b[2]));
                vec![]
            }
            (1, 11, 0..=1, 2) if self.configured && self.microphone && n == 0 => {
                self.pending = Some((SET_MICROPHONE, b[2]));
                vec![]
            }
            (1, 11, 0, 0) | (2, 1, 0, 1) if n == 0 => vec![],
            (2, 1, 0, 0x82) if self.microphone && n == 0 => vec![],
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
            (0xe1, 0) if self.feature.is_some() => {
                self.feature = Some(match (self.feature.take(), &*buf) {
                    (Some(Feature::MuteData), [m]) if *m <= 1 => Feature::Mute(*m == 1),
                    (Some(Feature::VolumeData), [lo, hi]) => {
                        let db = i16::from_le_bytes([*lo, *hi]).clamp(MIN_VOLUME, 0);
                        Feature::Volume(((db - 128) / 256) * 256)
                    }
                    _ => return Err(true),
                });
                Ok(buf.len())
            }
            (0xe1, 0) if buf.is_empty() => Ok(0),
            (0x69, 0) => {
                // Commit SET_CUR only on the zero-length status packet.
                match self.feature.take() {
                    Some(Feature::Mute(value)) if buf.is_empty() => self.mute = value,
                    Some(Feature::Volume(db)) if buf.is_empty() => self.volume = db,
                    Some(_) => return Err(true),
                    None => {}
                }
                match self.pending.take() {
                    Some((5, v)) => self.addr = v,
                    Some((9, v)) => {
                        self.configured = v == 1;
                        self.active = false;
                        self.playing = false;
                        self.recording = false;
                        self.pcm.clear()
                    }
                    Some((11, v)) => {
                        self.active = v == 1;
                        if !self.active {
                            self.idle = 12
                        }
                    }
                    Some((SET_MICROPHONE, v)) => (self.recording, self.fetched) = (v == 1, 0),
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
            (0x69, 2) if self.recording => {
                let n = buf.len().min(PACKET);
                sound::hear(&mut buf[..n]);
                self.fetched = if self.unheard < SILENT_MS { self.fetched.saturating_add(1) } else { 1 };
                self.unheard = 0;
                Ok(n)
            }
            _ => Err(true),
        }
    }
    /// Whether the guest is in the middle of playing something.
    pub fn streams(&self) -> bool {
        self.active && self.playing && self.idle < 12
    }
    #[cfg(test)]
    pub fn play_for_test(&mut self) {
        (self.configured, self.active, self.playing) = (true, true, true);
    }
    #[cfg(test)]
    pub fn frames_for_test(&self) -> usize {
        self.pcm.len() / PACKET
    }
    pub fn flush(&mut self, elapsed: u32, write: impl FnOnce(&[u8]) -> usize) {
        // Prime the mixer before starting a new stream. The vCPU may be
        // descheduled between USB frames. Drain short effects on idle or
        // when the guest selects alternate setting zero.
        self.unheard = self.unheard.saturating_add(elapsed);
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
        // Keep queued guest PCM unchanged across partial mixer writes.
        // Muting consumes frames normally, so unmuting never replays them.
        let n = if !self.mute && self.volume == 0 {
            write(&self.pcm)
        } else {
            self.mixed.resize(self.pcm.len(), 0);
            if self.mute {
                self.mixed.fill(0);
            } else {
                // -1 dB amplitude ratio 10^(-1/20), Q16 for no_std.
                let mut gain = 65536i64;
                for _ in 0..(-self.volume / 256) {
                    gain = (gain * 58409 + 32768) >> 16;
                }
                for (src, dst) in self.pcm.chunks_exact(2).zip(self.mixed.chunks_exact_mut(2)) {
                    let sample = i16::from_le_bytes([src[0], src[1]]) as i64;
                    dst.copy_from_slice(&((sample * gain / 65536) as i16).to_le_bytes());
                }
            }
            write(&self.mixed)
        };
        if n > 0 && n <= self.pcm.len() && n % 4 == 0 {
            self.pcm.drain(..n);
            self.playing = !drain;
        }
    }

    /// The clock of the guest and the one of the sound card never run at
    /// exactly the same speed. Returns 1 to let the guest send one packet
    /// early, -1 for one late, so that the card neither runs dry nor lags.
    pub fn pace(&mut self, now: u32, pending: impl FnOnce() -> u32) -> i32 {
        if !self.playing || self.idle >= 12 {
            self.watched = now;
            self.lowest = u32::MAX;
            return 0;
        }
        // The mixer moves on every 5 ms, asking more often tells nothing new.
        if now.wrapping_sub(self.asked) >= 10 {
            self.asked = now;
            self.lowest = self.lowest.min(pending().saturating_add(self.pcm.len() as u32 / 4));
        }
        if now.wrapping_sub(self.watched) < WATCH || self.lowest == u32::MAX {
            return 0;
        }
        let ahead = self.lowest / 48;
        self.watched = now;
        self.lowest = u32::MAX;
        i32::from(ahead < *AHEAD.start()) - i32::from(ahead > *AHEAD.end())
    }
}
#[cfg(test)]
#[path = "../../../../../drivers/usb/audio/format.rs"]
mod driver;
#[cfg(test)]
#[path = "../../../../../drivers/usb/audio/input.rs"]
mod input;
#[cfg(test)]
mod tests {
    use super::*;

    fn set(dev: &mut Speaker, control: u8, data: &mut [u8]) {
        dev.transact(0x2d, 0, &mut [0x21, 1, 0, control, 0, 3, data.len() as u8, 0]).unwrap();
        dev.transact(0xe1, 0, data).unwrap();
        dev.transact(0x69, 0, &mut []).unwrap();
    }

    #[test]
    fn volume_and_mute_are_private_even_across_partial_writes() {
        let mut dev = Speaker { configured: true, active: true, ..Speaker::default() };
        let mut other = dev.clone();
        set(&mut dev, 2, &mut (-6i16 * 256).to_le_bytes());
        let frame = [0xff, 0x7f, 0, 0x80];
        for speaker in [&mut dev, &mut other] {
            speaker.transact(0xe1, 1, &mut frame.repeat(3)).unwrap();
            speaker.idle = 12;
        }
        let mut sample = vec![];
        dev.flush(1, |buf| {
            sample.extend_from_slice(&buf[..4]);
            assert!((16420..=16425).contains(&i16::from_le_bytes([buf[0], buf[1]])));
            assert!((-16426..=-16420).contains(&i16::from_le_bytes([buf[2], buf[3]])));
            4
        });
        dev.flush(1, |buf| { assert_eq!(buf, sample.repeat(2)); 4 });
        set(&mut dev, 1, &mut [1]);
        dev.flush(1, |buf| { assert_eq!(buf, &[0; 4]); 4 });
        assert!(dev.pcm.is_empty());
        other.flush(1, |buf| { assert_eq!(buf, frame.repeat(3)); buf.len() });
        set(&mut dev, 1, &mut [0]);
        assert!(!dev.mute && dev.pcm.is_empty());
    }

    #[test]
    fn the_pace_follows_the_sound_card() {
        let mut dev = Speaker { playing: true, ..Speaker::default() };
        let run = |dev: &mut Speaker, from: u32, level: u32| {
            (dev.watched, dev.lowest) = (from, u32::MAX);
            (from..from + 10 * WATCH).map(|now| dev.pace(now, || level * 48)).sum::<i32>()
        };
        assert!((9..=10).contains(&run(&mut dev, 1000, 10)));
        assert_eq!(run(&mut dev, 2000, 60), 0);
        assert!((-10..=-9).contains(&run(&mut dev, 3000, 150)));
        dev.playing = false;
        assert_eq!(run(&mut dev, 4000, 0), 0);
        // The clock may wrap around.
        dev.playing = true;
        dev.watched = u32::MAX - 10;
        dev.lowest = 0;
        assert_eq!(dev.pace(WATCH, || 0), 1);
    }

    #[test]
    fn feature_ranges_and_interrupted_control_writes() {
        let mut dev = Speaker { configured: true, ..Speaker::default() };
        for (request, value) in [(0x81, 0), (0x82, MIN_VOLUME), (0x83, 0), (0x84, 256)] {
            dev.transact(0x2d, 0, &mut [0xa1, request, 0, 2, 0, 3, 2, 0]).unwrap();
            let mut reply = [0; 2];
            assert_eq!(dev.transact(0x69, 0, &mut reply), Ok(2));
            assert_eq!(i16::from_le_bytes(reply), value);
        }
        dev.transact(0x2d, 0, &mut [0x21, 1, 0, 1, 0, 3, 1, 0]).unwrap();
        dev.transact(0xe1, 0, &mut [1]).unwrap();
        dev.transact(0x2d, 0, &mut [0xa1, 0x81, 0, 1, 0, 3, 1, 0]).unwrap();
        let mut reply = [42];
        dev.transact(0x69, 0, &mut reply).unwrap();
        assert_eq!(reply, [0]);
        assert_eq!(dev.transact(0x2d, 0, &mut [0x21, 1, 1, 1, 0, 3, 1, 0]), Err(true));
        set(&mut dev, 2, &mut i16::MIN.to_le_bytes());
        assert_eq!(dev.volume, MIN_VOLUME);
        set(&mut dev, 2, &mut i16::MAX.to_le_bytes());
        assert_eq!(dev.volume, 0);
    }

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

    #[test]
    fn a_microphone_is_there_only_on_request() {
        let ask = |dev: &mut Speaker, setup: [u8; 8]| {
            dev.transact(0x2d, 0, &mut setup.clone())?;
            dev.transact(0x69, 0, &mut [])
        };
        assert_eq!(CONFIG_MICROPHONE.len(), CONFIG_MICROPHONE[2] as usize);
        // Every descriptor ends where the next one starts.
        let mut at = 0;
        while at < CONFIG_MICROPHONE.len() {
            at += CONFIG_MICROPHONE[at] as usize;
        }
        assert_eq!(at, CONFIG_MICROPHONE.len());
        assert_eq!(driver::select(CONFIG_MICROPHONE, false).unwrap().endpoint, 1);

        let mode = input::select(CONFIG_MICROPHONE, false).unwrap();
        assert_eq!((mode.interface, mode.alternate, mode.endpoint, mode.channels), (2, 1, 0x82, 2));
        assert!(input::select(CONFIG, false).is_none());

        let (configure, record) = ([0, 9, 1, 0, 0, 0, 0, 0], [1, 11, 1, 0, 2, 0, 0, 0]);
        let mut dev = Speaker::new(false);
        ask(&mut dev, configure).unwrap();
        assert_eq!(ask(&mut dev, record), Err(true));
        assert_eq!(dev.transact(0x69, 2, &mut [0; 192]), Err(true));

        let mut dev = Speaker::new(true);
        assert_eq!(ask(&mut dev, record), Err(true));
        ask(&mut dev, configure).unwrap();
        assert_eq!(dev.transact(0x69, 2, &mut [0; 192]), Err(true));
        ask(&mut dev, record).unwrap();
        // More than a packet does not fit into a frame.
        assert_eq!(dev.transact(0x69, 2, &mut [7; 1023]), Ok(192));
        for _ in 0..EARNEST - 2 {
            dev.transact(0x69, 2, &mut [0; 192]).unwrap();
            dev.flush(1, |b| b.len());
        }
        assert!(!dev.listens());
        dev.transact(0x69, 2, &mut [0; 192]).unwrap();
        assert!(dev.listens());
        dev.flush(SILENT_MS, |b| b.len());
        assert!(!dev.listens());
        dev.transact(0x69, 2, &mut [0; 192]).unwrap();
        assert!(!dev.listens());
        ask(&mut dev, [1, 11, 0, 0, 2, 0, 0, 0]).unwrap();
        assert_eq!(dev.transact(0x69, 2, &mut [0; 192]), Err(true));
    }
}
