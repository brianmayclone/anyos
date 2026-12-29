//! Speech and music share the same 48 kHz stereo decoder and small read-ahead.
use alloc::{sync::Arc, vec::Vec};
use libvideo::AudioDecoder;

pub struct Recording {
    decoder: AudioDecoder,
    repeat: Option<Arc<Vec<u8>>>,
    pcm: Vec<i16>,
}

impl Recording {
    pub fn new(file: Vec<u8>, repeat: bool) -> Option<Self> {
        let data = Arc::new(file);
        let repeat = repeat.then(|| data.clone());
        let decoder = AudioDecoder::from_bytes(data)?;
        Some(Self {
            decoder,
            repeat,
            pcm: alloc::vec![0; 8192],
        })
    }

    /// Keep a second plus a safety margin ahead. Reopen a looping recording at most
    /// once per tick, so an empty or damaged file cannot stall the game.
    pub fn fill(&mut self, waiting: usize, mut add: impl FnMut(&[i16])) -> bool {
        let mut left = waiting;
        let mut restarted = false;
        while left < 60_000 {
            match self.decoder.next_pcm(&mut self.pcm) {
                Ok(Some((n, _))) if n > 0 => {
                    add(&self.pcm[..2 * n]);
                    left += n;
                }
                Ok(None) if !restarted => {
                    let Some(decoder) = self
                        .repeat
                        .as_ref()
                        .and_then(|d| AudioDecoder::from_bytes(d.clone()))
                    else {
                        return false;
                    };
                    self.decoder = decoder;
                    restarted = true;
                }
                _ => return false,
            }
        }
        true
    }
}
