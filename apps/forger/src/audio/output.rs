//! Only mixing and the short device queue run on the audio producer.
//! Reading recordings and decoding packets stay on the game thread.
use alloc::vec::Vec;
use anyos_std::audio;
use libsynth::Mixer;

#[cfg(all(feature = "native", not(target_family = "wasm")))]
pub(super) type Output = audio::Playback<Mixer>;
#[cfg(not(all(feature = "native", not(target_family = "wasm"))))]
pub(super) type Output = core::cell::RefCell<Mixer>;

#[cfg(all(feature = "native", not(target_family = "wasm")))]
pub(super) fn open(now: u32) -> Output {
    let mut ready = Vec::new();
    Output::new(Mixer::new(now), move |m, ahead| pump(m, &mut ready, ahead))
}

#[cfg(not(all(feature = "native", not(target_family = "wasm"))))]
pub(super) fn open(now: u32) -> Output {
    Output::new(Mixer::new(now))
}

pub(super) fn pump(mixer: &mut Mixer, ready: &mut Vec<i16>, ahead: usize) {
    if !mixer.silent() {
        let queued = ready.len() / 2 + audio::audio_pending_frames() as usize;
        let frames = ahead.saturating_sub(queued);
        if frames >= 256 {
            let start = ready.len();
            ready.resize(start + frames * 2, 0);
            mixer.render(&mut ready[start..]);
        }
    }
    if !ready.is_empty() {
        // Samples are little endian in memory already.
        let bytes = unsafe { core::slice::from_raw_parts(ready.as_ptr().cast::<u8>(), ready.len() * 2) };
        let taken = audio::audio_write(bytes) as usize;
        ready.drain(..(taken / 4 * 2).min(ready.len()));
    }
}
