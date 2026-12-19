// SPDX-License-Identifier: MIT
//! Native, standard-user launcher for the concurrent ALSA and WinMM probes.
#![no_std]
#![no_main]
use anyos_std::{audio, process};
anyos_std::entry!(main);

fn main() {
    let lxe = process::spawn("/System/bin/lxe", "lxe run --user /opt/tone mono");
    let wxe = process::spawn("/System/bin/wxe", "wxe run /System/bin/tone.exe");
    let mut ids = [0; 2];
    for _ in 0..100 {
        let mut streams = (0..audio::MIXER_SLOTS).filter_map(audio::mixer_stream);
        if let (Some((a, 100)), Some((b, 100))) = (streams.next(), streams.next()) {
            if streams.next().is_none() {
                ids = [a, b];
                break;
            }
        }
        process::sleep(10);
    }
    anyos_std::println!("mixer: simultaneous streams {} {}", ids[0], ids[1]);
    let linux = process::waitpid(lxe);
    let windows = process::waitpid(wxe);
    anyos_std::println!("mixer: exits {} {}", linux, windows);
    if ids[0] == ids[1] || linux != 0 || windows != 0 {
        process::exit(1);
    }
}
