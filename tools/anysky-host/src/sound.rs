//! Sound on Linux: the samples go to `aplay`, so nothing has to be linked.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::time::Instant;

use libanysky::sound::Sound;

pub struct Speaker {
    to: Option<SyncSender<Vec<u8>>>,
    begin: Instant,
    /// Samples for each ear sent so far.
    sent: u64,
}

/// Seconds that are finished before they are heard.
const AHEAD: f64 = 0.09;

impl Speaker {
    pub fn new() -> Speaker {
        let child = Command::new("aplay").args(["-q", "-t", "raw", "-f", "S16_LE", "-r", "48000", "-c", "2", "-B", "80000", "-"]).stdin(Stdio::piped()).stderr(Stdio::null()).spawn();
        let to = child.ok().and_then(|mut c| {
            let mut pipe = c.stdin.take()?;
            let (to, from) = sync_channel::<Vec<u8>>(16);
            std::thread::spawn(move || {
                while from.recv().is_ok_and(|d| pipe.write_all(&d).is_ok()) {}
                drop(pipe);
                let _ = c.wait();
            });
            Some(to)
        });
        if to.is_none() {
            eprintln!("aplay is missing, the game is silent");
        }
        Speaker { to, begin: Instant::now(), sent: 0 }
    }

    pub fn feed(&mut self, sound: &mut Sound) {
        let Some(to) = &self.to else { return };
        let goal = ((self.begin.elapsed().as_secs_f64() + AHEAD) * 48_000.0) as u64;
        // What nobody heard in a long pause is not made up for.
        let part = (goal.saturating_sub(self.sent)).min(24_000);
        self.sent = goal.max(self.sent);
        let mut samples = vec![0i16; part as usize * 2];
        sound.fill(&mut samples);
        // A full queue loses a piece rather than stopping the picture.
        let _ = to.try_send(samples.iter().flat_map(|s| s.to_le_bytes()).collect());
    }
}

pub fn wav(samples: &[i16]) -> Vec<u8> {
    let long = samples.len() as u32 * 2;
    let mut d = b"RIFF".to_vec();
    d.extend((36 + long).to_le_bytes());
    d.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    d.extend(48_000u32.to_le_bytes());
    d.extend(192_000u32.to_le_bytes());
    d.extend(b"\x04\0\x10\0data");
    d.extend(long.to_le_bytes());
    d.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    d
}

/// How loud it is, as a whole and at most.
pub fn about(samples: &[i16]) -> String {
    let mean = (samples.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / samples.len().max(1) as f64).sqrt();
    let most = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    format!("mean {mean:.0}, most {most} of 32767")
}
