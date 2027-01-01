//! Hands the sound of the game to the system, a little ahead of the time.

use alloc::vec;
use alloc::vec::Vec;

use anyos_std::audio;
use libanysky::sound::Sound;

/// Samples for each ear in a second.
const RATE: f32 = 48_000.0;

pub struct Speaker {
    there: bool,
    /// Finished, but not taken yet.
    rest: Vec<u8>,
    /// Seconds a picture takes, the longest of late.
    slow: f32,
}

impl Speaker {
    pub fn new() -> Speaker {
        Speaker { there: audio::audio_is_available(), rest: Vec::new(), slow: 0.05 }
    }

    pub fn feed(&mut self, sound: &mut Sound, dt: f32) {
        if !self.there || sound.silent() {
            return;
        }
        self.slow = (self.slow * 0.98).max(dt).clamp(0.02, 0.25);
        // Enough for two pictures, so that a slow one leaves no gap.
        let goal = (RATE * (0.03 + 2.0 * self.slow)) as usize;
        let ahead = audio::audio_pending_frames() as usize + self.rest.len() / 4;
        if ahead < goal {
            let mut part = vec![0i16; (goal - ahead) * 2];
            sound.fill(&mut part);
            self.rest.extend(part.iter().flat_map(|s| s.to_le_bytes()));
        }
        let taken = (audio::audio_write(&self.rest) as usize).min(self.rest.len());
        self.rest.drain(..taken);
        // Whoever takes nothing at all is gone.
        if self.rest.len() > RATE as usize * 4 {
            self.there = false;
        }
    }
}
