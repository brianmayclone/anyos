// SPDX-License-Identifier: MIT
//! rustc --test --edition 2021 tests/audio/mixer.rs
extern crate alloc;
#[allow(dead_code)]
#[path = "../../kernel/src/drivers/audio/mixer/streams.rs"]
mod streams;
use streams::Streams;

fn sample(l: i16, r: i16) -> [u8; 4] {
    let [a, b] = l.to_le_bytes();
    let [c, d] = r.to_le_bytes();
    [a, b, c, d]
}

#[test]
fn clipping_gain_and_channel_order() {
    let mut m = Streams::new();
    m.write(10, 2, &sample(30000, -30000));
    m.write(11, 2, &sample(26000, -28000));
    m.gain(11, 2, Some(50));
    m.pump(0, |pcm| {
        assert_eq!(pcm, sample(32767, -32768));
        pcm.len()
    });
    m.write(10, 2, &sample(100, 200));
    m.write(11, 2, &sample(-400, 600));
    m.pump(0, |pcm| {
        assert_eq!(pcm, sample(-100, 500));
        pcm.len()
    });
    m.gain(10, 2, Some(0));
    m.write(10, 2, &sample(123, 456));
    m.pump(0, |pcm| {
        assert_eq!(pcm, [0; 4]);
        pcm.len()
    });
}

#[test]
fn backpressure_wrap_and_unaligned_tails() {
    let mut m = Streams::new();
    let data: Vec<_> = (0..18000).flat_map(|i| sample(i, -i)).collect();
    let mut actual = vec![];
    assert_eq!(m.write(3, 3, &[1; 3]), 0);
    let mut pos = m.write(3, 3, &data);
    assert_eq!(pos, 4096 * 4);
    assert_eq!(m.write(3, 3, &data[pos..]), 0);
    m.pump(0, |_| 0);
    assert_eq!(m.pending(3, 3), 4096);
    for _ in 0..400 {
        m.pump(0, |pcm| {
            let n = pcm.len().min(97 * 4);
            actual.extend_from_slice(&pcm[..n]);
            n
        });
        pos += m.write(3, 3, &data[pos..]);
        if !m.busy() {
            break;
        }
    }
    assert_eq!(actual, data);
    assert!(!m.busy());
}

#[test]
fn private_controls_and_no_cross_user_reuse() {
    let mut m = Streams::new();
    m.write(15, 1000, &sample(5, 6));
    assert_eq!(m.slot_pid(0, 1000), Some(15));
    assert_eq!(m.slot_pid(0, 1001), None);
    assert_eq!(m.gain(15, 1001, Some(5)), None);
    assert_eq!(m.gain(15, 1000, Some(110)), None);
    assert_eq!(m.gain(15, 1000, None), Some(100));
    assert!(!m.stop(15, 1001));
    assert_eq!(m.pending(15, 1000), 1);
    assert!(m.stop(15, 1000));
    assert!(!m.busy());
}

#[test]
fn unequal_streams_drain_independently() {
    let mut m = Streams::new();
    m.write(42, 1, &sample(2, 3).repeat(100));
    m.write(43, 1, &sample(5, 4).repeat(400));
    m.pump(0, |pcm| {
        assert_eq!(&pcm[..400], sample(7, 7).repeat(100));
        assert_eq!(&pcm[400..], sample(5, 4).repeat(300));
        pcm.len()
    });
    m.write(43, 1, &sample(5, 4).repeat(400));
    m.pump(300, |pcm| pcm.len());
    assert_eq!(m.pending(42, 1), 0);
    assert_eq!(m.pending(43, 1), 700);
    m.write(42, 1, &sample(8, 9));
    assert!(!m.stop(42, 1));
    assert_eq!(m.pending(43, 1), 700);
    m.pump(0, |_| panic!());
    assert!(!m.busy());
}

#[test]
fn exit_drains_and_releases_slots() {
    let mut m = Streams::new();
    for pid in 1..=16 {
        assert_eq!(m.write(pid, 1, &sample(1, -1)), 4);
    }
    m.close(12);
    assert_eq!(m.gain(12, 1, None), None);
    assert_eq!(m.write(17, 1, &sample(0, 0)), 0);
    m.pump(0, |pcm| {
        assert_eq!(pcm, sample(16, -16));
        pcm.len()
    });
    m.pump(0, |_| panic!());
    assert_eq!(m.write(17, 1, &sample(0, 0)), 4);
    assert_eq!(m.slot_pid(11, 1), Some(17));
}

#[test]
fn unplug_discards_queued_and_inflight_samples() {
    let mut m = Streams::new();
    m.write(10, 2, &sample(100, 300).repeat(100));
    m.pump(0, |_| 4);
    assert_eq!(m.pending(10, 2), 100);
    m.discard();
    assert_eq!(m.pending(10, 2), 0);
    assert!(!m.busy());
    m.write(11, 2, &sample(700, 900));
    m.pump(0, |data| {
        assert_eq!(data, &sample(700, 900));
        data.len()
    });
}

#[test]
fn late_worker_deepens_the_device_queue() {
    let mut m = Streams::new();
    let fill = |m: &mut Streams, mut queued: usize| {
        loop {
            m.write(7, 1, &sample(1, 1).repeat(4096));
            let mut taken = 0;
            m.pump(queued, |pcm| { taken = pcm.len() / 4; pcm.len() });
            if taken == 0 { return queued; }
            queued += taken;
        }
    };
    assert_eq!(fill(&mut m, 0), 3072);
    // Played on in time: no reason for more delay.
    assert_eq!(fill(&mut m, 1000), 3072);
    assert_eq!(fill(&mut m, 0), 4096);
    for _ in 0..9 { fill(&mut m, 0); }
    assert_eq!(fill(&mut m, 0), 6144);
}

#[test]
fn a_recording_hears_what_was_played() {
    let mut m = Streams::new();
    let mut out = [0; 4096 * 4];
    m.write(3, 3, &sample(1, 1));
    m.pump(0, |pcm| pcm.len());
    assert_eq!(m.heard(&mut out), 0, "nobody records yet");
    m.pump(0, |_| 0);
    assert!(m.listen(Streams::recording_buffer()).is_empty());
    let data: Vec<_> = (0..2000).flat_map(|i| sample(i, -i)).collect();
    m.write(3, 3, &data);
    m.write(4, 3, &sample(5, 5));
    m.pump(0, |pcm| pcm.len());
    assert_eq!(m.heard(&mut out), 0, "all of it is still in the device");
    m.pump(300, |_| 0);
    assert_eq!(m.heard(&mut out), 724 * 4);
    assert_eq!(out[..8], [sample(5, 5), sample(1, -1)].concat());
    // A device that ends early has not played the rest.
    m.discard();
    assert_eq!(m.heard(&mut out), 0);
    // Without a reader, the newest sound stays.
    for block in 0..40 {
        m.write(3, 3, &sample(block, 0).repeat(1000));
        m.pump(0, |pcm| pcm.len());
    }
    m.pump(0, |_| 0);
    let (mut total, mut last) = (0, 0);
    loop {
        match m.heard(&mut out) {
            0 => break,
            n => (total, last) = (total + n / 4, out[n - 4]),
        }
    }
    assert_eq!((total, last), (16384, 39));
    assert_eq!(m.listen(Vec::new()).len(), Streams::recording_buffer().len(), "the buffer goes back");
    m.write(3, 3, &data);
    m.pump(0, |pcm| pcm.len());
    m.pump(0, |_| 0);
    assert_eq!(m.heard(&mut out), 0, "no longer allowed");
}
