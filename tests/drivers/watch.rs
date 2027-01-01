//! When a silent network chip is started anew.
#[path = "../../drivers/network/watch.rs"]
mod watch;
use watch::{Sign::*, Watch};

/// Times of the starts, looking every 100 ms
fn starts(from: u32, until: u32, sign: impl Fn(u32) -> watch::Sign) -> Vec<u32> {
    let mut w = Watch::default();
    (0..until).step_by(100).filter(|t| w.look(sign(*t), from.wrapping_add(*t))).collect()
}

#[test]
fn a_chip_that_works_is_left_alone() {
    assert!(starts(0, 3_000_000, |_| Idle).is_empty());
    assert!(starts(0, 3_000_000, |t| Sending(t as usize / 4_900 % 128)).is_empty());
    // The link goes away in between.
    assert!(starts(0, 3_000_000, |t| if t % 4_000 == 0 { Idle } else { Sending(3) }).is_empty());
}

#[test]
fn a_stopped_chip_is_started_and_less_often_with_time() {
    for from in [0, u32::MAX - 7_000] {
        let all = starts(from, 1_300_000, |_| Off);
        assert_eq!(all[0], 5_000);
        let gaps: Vec<_> = all.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps[0] >= 10_000 && gaps.is_sorted(), "{gaps:?}");
        assert!(*gaps.last().unwrap() >= 320_000, "{gaps:?}");
    }
    assert_eq!(starts(0, 14_000, |_| Sending(7)), [5_000]);
    // Much later it counts as the first time again.
    let all = starts(0, 1_320_000, |t| if t < 20_000 || t > 1_300_000 { Off } else { Idle });
    assert_eq!(all.len(), 4, "{all:?}");
}
