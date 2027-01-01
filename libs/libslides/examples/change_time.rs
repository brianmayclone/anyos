// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! How long one picture of a transition takes on this computer.
//! cargo run --release -p libslides --example change_time
use libslides::change::mix;
use libslides::{Effect, Way};
use std::time::Instant;

fn main() {
    for (w, h) in [(1920usize, 1080usize), (3840, 2160)] {
        let old: Vec<u32> = (0..w * h).map(|n| n as u32 * 77).collect();
        let new: Vec<u32> = (0..w * h).map(|n| n as u32 * 191).collect();
        let mut out = vec![0; w * h];
        let mut copy = vec![0; w * h];
        for (name, effect) in [
            ("fade", Effect::Fade { black: false }),
            ("through black", Effect::Fade { black: true }),
            ("push", Effect::Push(Way::Left)),
            ("wipe", Effect::Wipe(Way::Down)),
            ("zoom", Effect::Zoom),
        ] {
            let mut times: Vec<f64> = (1..60u32)
                .map(|n| {
                    let start = Instant::now();
                    mix(effect, n * 17, &old, &new, &mut out, w);
                    std::hint::black_box(&out);
                    start.elapsed().as_secs_f64() * 1000.
                })
                .collect();
            times.sort_by(f64::total_cmp);
            println!("{w}x{h} {name}: median {:.1} ms, slowest {:.1} ms", times[29], times[58]);
        }
        let start = Instant::now();
        for _ in 0..20 {
            copy.copy_from_slice(&out);
            std::hint::black_box(&copy);
        }
        println!("{w}x{h} one copy: {:.1} ms", start.elapsed().as_secs_f64() * 50.);
    }
}
