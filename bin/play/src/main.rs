// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! play — WAV audio file player for anyOS.
//!
//! Usage: play <file.wav>

#![no_std]
#![no_main]

use anyos_std::Vec;

anyos_std::entry!(main);

fn main() {
    let mut _help_buf = [0u8; 256];
    let _help_raw = anyos_std::process::args(&mut _help_buf);
    if _help_raw.contains("--help") {
        anyos_std::println!("play - Play WAV audio files\n\nUsage: play FILE.wav");
        return;
    }

    let mut args_buf = [0u8; 256];
    let path = anyos_std::process::args(&mut args_buf).trim();

    if path.is_empty() {
        anyos_std::println!("Usage: play <file.wav>");
        return;
    }

    if !anyos_std::audio::audio_is_available() {
        anyos_std::println!("play: no audio device available");
        return;
    }

    // Read file
    let fd = anyos_std::fs::open(path, 0);
    if fd == u32::MAX {
        anyos_std::println!("play: cannot open '{}'", path);
        return;
    }

    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = anyos_std::fs::read(fd, &mut buf);
        if n == u32::MAX {
            anyos_std::fs::close(fd);
            anyos_std::println!("play: read failed");
            return;
        }
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n as usize]);
    }
    anyos_std::fs::close(fd);

    if data.is_empty() {
        anyos_std::println!("play: empty file");
        return;
    }

    anyos_std::println!("Playing {}...", path);

    match anyos_std::audio::play_wav(&data) {
        Ok(()) => {
            // Both native DMA rings hold less than 700 ms of PCM.
            let start = anyos_std::sys::uptime_ms();
            while anyos_std::audio::audio_pending_frames() != 0 {
                if anyos_std::sys::uptime_ms().wrapping_sub(start) >= 2000 {
                    anyos_std::println!("play: audio output did not drain");
                    return;
                }
                anyos_std::process::sleep(10);
            }
            anyos_std::println!("Done.");
        }
        Err(e) => {
            anyos_std::println!("play: {}", e);
        }
    }
}
