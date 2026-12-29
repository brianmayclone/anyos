// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! play — audio file player for anyOS.
//!
//! Usage: play FILE
//!
//! WAV needs no codec. Other formats use the modules in /Libraries/Codecs.

#![no_std]
#![no_main]

use anyos_std::{audio, fs, println, process, sys, vec, Vec};

anyos_std::entry!(main);

/// Read an uncompressed WAV file. `None` for other formats.
fn wave(file: &fs::File) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = fs::read(file.fd(), &mut buf);
        if n == u32::MAX {
            return None;
        }
        if n == 0 {
            return Some(data);
        }
        data.extend_from_slice(&buf[..n as usize]);
        if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"WAVE" {
            return None;
        }
    }
}

fn decode(file: fs::File) -> Result<(), &'static str> {
    let mut decoder =
        libvideo::AudioDecoder::open(file).ok_or("format not supported by the installed codecs")?;
    let mut pcm = vec![0i16; 2 * 4096];
    while let Some((frames, _)) = decoder.next_pcm(&mut pcm).map_err(|_| "decoding failed")? {
        audio::play_pcm(&pcm[..frames * 2])?;
    }
    Ok(())
}

fn play(path: &str) -> Result<(), &'static str> {
    if !audio::audio_is_available() {
        return Err("no audio device available");
    }
    let file = fs::File::open(path).map_err(|_| "cannot open the file")?;
    println!("Playing {}...", path);
    // An output error may follow partial playback. Only retry other formats.
    let played = match wave(&file) {
        Some(data) => audio::try_play_wav(&data)?,
        None => false,
    };
    if !played {
        decode(file)?;
    }
    // Both native DMA rings hold less than 700 ms of PCM.
    let start = sys::uptime_ms();
    while audio::audio_pending_frames() != 0 {
        if sys::uptime_ms().wrapping_sub(start) >= 2000 {
            return Err("audio output did not drain");
        }
        process::sleep(10);
    }
    Ok(())
}

fn main() {
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    let path = process::args(&mut args).trim();
    if path.is_empty() || path == "--help" {
        println!("play - Play audio files\n\nUsage: play FILE\n\nFormats: WAV, MP3, FLAC, Ogg Vorbis, Opus, AAC");
        return;
    }
    match play(path) {
        Ok(()) => println!("Done."),
        Err(e) => {
            println!("play: {}", e);
            process::exit(1);
        }
    }
}
