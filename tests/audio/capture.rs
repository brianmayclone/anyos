// SPDX-License-Identifier: MIT
//! Guest probe for an isolated HDA or USB test VM with synthetic input only.
//! Count positive zero crossings. Never save or print sample contents.
#![no_std]
#![no_main]
use anyos_std::{audio, println, process};
anyos_std::entry!(main);

fn main() {
    let mut buf = [0u8; 4096];
    if audio::read_capture(&mut buf).is_some() || !audio::request_capture() {
        println!("MIC unexpected initial state or no input");
        return;
    }
    if audio::decide_capture(1, true)
        || audio::bind_capture_monitor(1)
        || audio::capture_requests().iter().any(Option::is_some)
    {
        println!("MIC unexpected broker privileges");
        audio::stop_capture();
        return;
    }
    println!("MIC pending, broker operations denied");
    let mut total = 0usize;
    let mut edges = 0usize;
    let mut last = 0i16;
    for _ in 0..4000 {
        let Some(n) = audio::read_capture(&mut buf) else {
            println!("MIC denied or stopped");
            break;
        };
        for frame in buf[..n].chunks_exact(4) {
            let s = i16::from_le_bytes([frame[0], frame[1]]);
            if last < 0 && s >= 0 {
                edges += 1;
            }
            last = s;
        }
        total += n;
        if total >= 1920000 {
            break;
        }
        process::sleep(10);
    }
    audio::stop_capture();
    println!(
        "MIC bytes={} rising={} after={:?}",
        total,
        edges,
        audio::read_capture(&mut buf)
    );
}
