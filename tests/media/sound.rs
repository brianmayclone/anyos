// SPDX-License-Identifier: MIT
//! Picture and sound of a video together, without a decoder or a device.
//! rustc --edition 2021 --test tests/media/sound.rs -o build/media-sound
extern crate alloc;
#[allow(dead_code)]
#[path = "../../apps/videoplayer/src/clock.rs"]
mod clock;
#[path = "../../libs/libvideo/src/sound.rs"]
mod sound;
use clock::Playback;
use sound::{PcmSource, SoundTrack};

/// Every frame carries its own number, in packets of 1024 frames.
struct Tape {
    at: usize,
    end: usize,
}
impl PcmSource for Tape {
    fn next_pcm(&mut self, pcm: &mut [i16]) -> Result<Option<(usize, u64)>, ()> {
        if self.at >= self.end {
            return Ok(None);
        }
        let n = 1024.min(self.end - self.at);
        for i in 0..n {
            pcm[2 * i] = ((self.at + i) % 30000) as i16;
        }
        let start = self.at as u64 / 48;
        self.at += n;
        Ok(Some((n, start)))
    }
    fn seek_ms(&mut self, time: u64) -> bool {
        self.at = (time as usize * 48).saturating_sub(5000) / 1024 * 1024;
        true
    }
}

/// Ten minutes with a device whose clock is off by `rate`. Returns the largest
/// distance between picture and sound after the first second.
fn ten_minutes(rate: f64, stalls: bool) -> u64 {
    let mut picture = Playback::new(25_000, 600_000);
    let mut sound = SoundTrack::new(Tape { at: 0, end: 48 * 600_000 });
    let (mut frame, mut queued, mut worst, mut now) = (0u64, 0f64, 0, 0u32);
    let mut heard: Vec<i16> = Vec::new();
    while !picture.ended {
        // Now and then a picture takes long, or the computer is busy.
        let step = if stalls && now / 4 % 5000 == 4999 { 300 } else { 4 };
        now += step;
        queued = (queued - step as f64 * 48. * rate).max(0.);
        picture
            .tick(now, |_| {
                frame += 1;
                Ok((frame <= 15_000).then(|| (frame - 1) * 40))
            })
            .unwrap();
        let at = picture.position;
        sound
            .pump(at, at + 120, |pcm| {
                let n = (pcm.len() / 2).min(7000 - queued as usize);
                heard.extend(pcm[..n * 2].iter().step_by(2));
                queued += n as f64;
                n
            })
            .unwrap();
        if let Some(ms) = sound.heard(queued as usize) {
            if now > 1000 && step == 4 {
                worst = worst.max(picture.position.abs_diff(ms));
            }
            picture.follow(ms);
        }
    }
    if !stalls {
        assert!(heard.windows(2).all(|w| w[1] == (w[0] + 1) % 30000), "nothing left out or repeated");
    }
    assert!((590_000..620_000).contains(&now), "{now}");
    worst
}

#[test]
fn picture_follows_the_sound_device() {
    for rate in [1., 0.999, 1.001, 0.99, 1.01] {
        let worst = ten_minutes(rate, false);
        assert!(worst < 50, "{rate}: {worst} ms");
    }
    let worst = ten_minutes(1.001, true);
    assert!(worst < 350, "after pauses: {worst} ms");
}

#[test]
fn seek_starts_at_the_wanted_frame() {
    let mut sound = SoundTrack::new(Tape { at: 0, end: 48 * 10_000 });
    let mut first = None;
    let mut write = |pcm: &[i16]| {
        first.get_or_insert(pcm[0]);
        pcm.len() / 2
    };
    sound.pump(0, 100, &mut write).unwrap();
    assert!(sound.heard(480).is_some() && sound.heard(0).is_none());
    assert!(sound.seek(3000));
    assert!(sound.heard(480).is_none(), "nothing written since");
    first = None;
    let mut write = |pcm: &[i16]| {
        first.get_or_insert(pcm[0]);
        pcm.len() / 2
    };
    sound.pump(3000, 3100, &mut write).unwrap();
    // Packet times are whole milliseconds.
    assert!((24000..24048).contains(&first.unwrap()), "{first:?}");
    // The end stays the end, also without room in the device.
    sound.seek(9990);
    for _ in 0..5 {
        sound.pump(9990, 10_110, |_| 0).unwrap();
        assert!(sound.heard(480).is_none());
    }
    sound.gain = 0.;
    sound.seek(5000);
    sound.pump(5000, 5100, |pcm| { assert!(pcm.iter().all(|s| *s == 0)); pcm.len() / 2 }).unwrap();
}

#[test]
fn a_growing_file_goes_on_after_its_former_end() {
    use std::{cell::Cell, rc::Rc};
    struct Growing(Tape, Rc<Cell<usize>>);
    impl PcmSource for Growing {
        fn next_pcm(&mut self, pcm: &mut [i16]) -> Result<Option<(usize, u64)>, ()> {
            self.0.end = self.1.get();
            self.0.next_pcm(pcm)
        }
        fn seek_ms(&mut self, time: u64) -> bool {
            self.0.seek_ms(time)
        }
    }
    let end = Rc::new(Cell::new(1024));
    let mut sound = SoundTrack::new(Growing(Tape { at: 0, end: 0 }, end.clone()));
    let mut all: Vec<i16> = Vec::new();
    let mut pump = |sound: &mut SoundTrack<Growing>| {
        sound.pump(0, 100, |pcm| { all.extend(pcm.iter().step_by(2)); pcm.len() / 2 }).unwrap();
        all.len()
    };
    assert_eq!(sound.ready(), Ok(true));
    assert_eq!(pump(&mut sound), 1024, "ready has not lost or written anything");
    end.set(3072);
    assert_eq!(pump(&mut sound), 1024, "the end holds until the caller resumes");
    sound.resume();
    assert_eq!(pump(&mut sound), 3072);
    assert!(all.iter().enumerate().all(|(i, s)| *s == i as i16), "no gap and no repeat");
    // A seek lands some packets earlier, their sound is skipped.
    end.set(48 * 10_000);
    sound.seek(5000);
    let calls = (1..10).find(|_| sound.ready().unwrap());
    assert_eq!(calls, Some(1));
    assert!(sound.heard(480).is_none());
}
