//! Sound between the machine and anyOS. One process runs one machine.
//!
//! A guest that records gets silence until the user has allowed it. anyOS asks
//! once: after a refusal the machine hears nothing until it is started again.
use core::sync::atomic::{AtomicU32, Ordering::*};

/// One frame is a word: left and right, 16 bits each, 48 kHz.
const FRAMES: usize = 1 << 13;
/// Sound kept back for a guest that is a little faster, and the most that may
/// wait before the oldest is left out. In frames, 20 and 100 ms.
const START: u32 = 960;
const LATEST: u32 = 4800;

/// Sound of the microphone. One thread puts it in, another one takes it out.
struct Ring {
    sound: [AtomicU32; FRAMES],
    put: AtomicU32,
    taken: AtomicU32,
    /// 1 while the guest hears it, 0 while it fills up.
    flows: AtomicU32,
}

impl Ring {
    const fn new() -> Self {
        Self {
            sound: [const { AtomicU32::new(0) }; FRAMES],
            put: AtomicU32::new(0),
            taken: AtomicU32::new(0),
            flows: AtomicU32::new(0),
        }
    }

    fn put(&self, sound: &[u8]) {
        let (mut put, taken) = (self.put.load(Relaxed), self.taken.load(Acquire));
        for frame in sound.chunks_exact(4) {
            if put.wrapping_sub(taken) as usize >= FRAMES {
                break;
            }
            self.sound[put as usize % FRAMES].store(u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]), Relaxed);
            put = put.wrapping_add(1);
        }
        self.put.store(put, Release);
    }

    /// Forget what is left of an earlier recording.
    fn clear(&self) {
        self.taken.store(self.put.load(Acquire), Release);
        self.flows.store(0, Relaxed);
    }

    /// Fills the packet, with silence where there is no sound.
    fn take(&self, packet: &mut [u8]) {
        packet.fill(0);
        let (put, mut taken) = (self.put.load(Acquire), self.taken.load(Relaxed));
        let mut waiting = put.wrapping_sub(taken);
        if waiting > LATEST {
            taken = put.wrapping_sub(START);
            waiting = START;
        }
        if self.flows.load(Relaxed) == 0 && waiting < START {
            return;
        }
        for frame in packet.chunks_exact_mut(4).take(waiting as usize) {
            frame.copy_from_slice(&self.sound[taken as usize % FRAMES].load(Relaxed).to_le_bytes());
            taken = taken.wrapping_add(1);
        }
        self.taken.store(taken, Release);
        self.flows.store(u32::from(waiting as usize >= packet.len() / 4), Relaxed);
    }
}

#[cfg(target_os = "linux")]
pub(super) use nothing::*;
#[cfg(not(target_os = "linux"))]
pub(super) use real::*;
#[cfg(not(target_os = "linux"))]
pub use real::set_volume;

/// The tests on Linux have no sound.
#[cfg(target_os = "linux")]
mod nothing {
    pub fn hear(packet: &mut [u8]) {
        packet.fill(0)
    }
}

#[cfg(not(target_os = "linux"))]
mod real {
    use super::*;
    use anyos_std::{audio, process, sys};
    use core::sync::atomic::AtomicBool;

    /// The guest may pause so long, and it is still the same recording.
    const PAUSE_MS: u32 = 1_000;
    /// Before asking again for a microphone that another program uses.
    const RETRY_MS: u32 = 5_000;
    const NONE: u32 = u32::MAX;

    static HEARD: Ring = Ring::new();
    /// Volume in the mixer of anyOS that is still to be set.
    static VOLUME: AtomicU32 = AtomicU32::new(NONE);
    static WANTED: AtomicBool = AtomicBool::new(false);
    /// When the guest last wanted sound.
    static ASKED: AtomicU32 = AtomicU32::new(0);
    static RUNS: AtomicBool = AtomicBool::new(false);
    static REFUSED: AtomicBool = AtomicBool::new(false);
    /// When there was no free microphone.
    static MISSED: AtomicU32 = AtomicU32::new(0);

    /// Volume of the machine in percent, for its first sound. Later the user
    /// can change it in the mixer of anyOS.
    pub fn set_volume(percent: u8) {
        VOLUME.store(if percent < 100 { percent.into() } else { NONE }, Release);
    }

    pub fn play(sound: &[u8]) -> usize {
        let written = audio::audio_write(sound) as usize;
        // The mixer knows this process only after its first sound.
        if written != 0 && VOLUME.load(Relaxed) != NONE {
            let percent = VOLUME.swap(NONE, AcqRel);
            if percent != NONE {
                audio::mixer_set_gain(process::getpid(), percent as u8);
            }
        }
        written
    }

    pub fn hear(packet: &mut [u8]) {
        if !RUNS.load(Acquire) {
            HEARD.clear();
        }
        HEARD.take(packet)
    }

    /// The guest records.
    pub fn listen(now: u32) {
        ASKED.store(now, Release);
        WANTED.store(true, Release);
    }

    fn wanted() -> bool {
        WANTED.load(Acquire) && (sys::uptime_ms().wrapping_sub(ASKED.load(Acquire)) as i32) < PAUSE_MS as i32
    }

    /// Starts the thread that records. Only for the first thread of the
    /// machine: a thread ends together with the one that started it.
    pub fn tend(now: u32) {
        if !WANTED.load(Acquire) || RUNS.load(Acquire) || REFUSED.load(Acquire) {
            return;
        }
        let missed = MISSED.load(Acquire);
        if missed != 0 && now.wrapping_sub(missed) < RETRY_MS {
            return;
        }
        if !wanted() {
            WANTED.store(false, Release);
            return;
        }
        RUNS.store(true, Release);
        // The desktop shows this name when it asks the user.
        match process::Thread::spawn(record, "AVM") {
            // It says by itself when it is over.
            Ok(thread) => core::mem::forget(thread),
            Err(_) => {
                MISSED.store(now.max(1), Release);
                RUNS.store(false, Release);
            }
        }
    }

    fn record() {
        match audio::record(wanted, |sound| HEARD.put(sound)) {
            audio::Recorded::Done => MISSED.store(0, Release),
            audio::Recorded::Refused => REFUSED.store(true, Release),
            audio::Recorded::Unavailable => MISSED.store(sys::uptime_ms().max(1), Release),
        }
        RUNS.store(false, Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(from: u32, count: u32) -> alloc::vec::Vec<u8> {
        (from..from + count).flat_map(u32::to_le_bytes).collect()
    }

    #[test]
    fn sound_of_the_microphone_arrives_without_holes() {
        let ring = Ring::new();
        // The counters may wrap around.
        ring.put.store(u32::MAX - 500, Relaxed);
        ring.taken.store(u32::MAX - 500, Relaxed);
        let mut packet = [1; 192];
        ring.put(&frames(1, START - 1));
        ring.take(&mut packet);
        assert_eq!(packet, [0; 192]);
        ring.put(&frames(START, 1));
        for part in 0..START / 48 {
            ring.take(&mut packet);
            assert_eq!(packet[..], frames(1 + part * 48, 48));
        }
        // Once it ran dry it fills up first.
        ring.take(&mut packet);
        assert_eq!(packet, [0; 192]);
        ring.put(&frames(7, 48));
        ring.take(&mut packet);
        assert_eq!(packet, [0; 192]);
        // Nothing of one recording gets into the next one.
        ring.put(&frames(7, START));
        ring.take(&mut packet);
        assert_eq!(packet[..], frames(7, 48));
        ring.clear();
        ring.take(&mut packet);
        assert_eq!(packet, [0; 192]);
        ring.put(&frames(9, START));
        ring.take(&mut packet);
        assert_eq!(packet[..], frames(9, 48));
    }

    #[test]
    fn a_slow_guest_hears_the_present() {
        let ring = Ring::new();
        ring.put(&frames(0, FRAMES as u32 + 9));
        let mut packet = [0; 192];
        ring.take(&mut packet);
        assert_eq!(packet[..], frames(FRAMES as u32 - START, 48));
    }
}
