// SPDX-License-Identifier: MIT
//! Isolated guest with synthetic input only. Never log captured samples.
#![no_std]
#![no_main]
use anyos_std::{audio, ipc, println, process, Vec};
anyos_std::entry!(main);

fn burst(period: usize) {
    let pcm: Vec<i16> = (0..9600)
        .flat_map(|i| [if i % period < period / 2 { 6000 } else { -6000 }; 2])
        .collect();
    audio::play_pcm(&pcm).unwrap();
}

// Only the freshly spawned fixture can be targeted. Its stdout contains
// counters and a readiness marker, never captured PCM.
fn terminate_recorder(pending: bool) {
    let pipe = ipc::pipe_create(&anyos_std::format!("hda-{}", process::getpid()));
    assert!(pipe != 0 && pipe != u32::MAX);
    let command = if pending { "hdaprobe pending" } else { "hdaprobe hold" };
    let child = process::spawn_piped("/System/bin/hdaprobe", command, pipe);
    assert!(child != 0 && child != u32::MAX);
    let mut bytes = [0u8; 256];
    let mut used = 0;
    let start = anyos_std::sys::uptime_ms();
    loop {
        assert!(anyos_std::sys::uptime_ms().wrapping_sub(start) < 30000);
        let n = ipc::pipe_read(pipe, &mut bytes[used..]) as usize;
        assert!(n < bytes.len() - used);
        used += n;
        if bytes[..used].ends_with(b"HDA holding input\n") {
            break;
        }
        process::sleep(5);
    }
    assert_eq!(process::kill(child), 0);
    let code = process::waitpid(child);
    ipc::pipe_close(pipe);
    println!("HDA child {} status {} {}", child, code, core::str::from_utf8(&bytes[..used]).unwrap());
    assert_eq!(code, u32::MAX - 1);
}

fn main() {
    let mut buffer = [0; 4096];
    assert!(audio::audio_is_available());
    assert!(!audio::audio_is_playing());
    assert!(audio::read_capture(&mut buffer).is_none());
    let volume = audio::audio_get_volume();
    let mut args = [0; 128];
    let mode = process::args(&mut args);
    if matches!(mode, "terminate" | "cancel" | "replace") {
        terminate_recorder(mode == "cancel");
        assert!(audio::read_capture(&mut buffer).is_none());
        if mode == "cancel" {
            assert!(audio::request_capture());
            println!("HDA replacement request pending");
            expect_denial(&mut buffer);
        } else if mode == "replace" {
            assert!(audio::request_capture());
            assert_eq!(audio::read_capture(&mut buffer), Some(0));
            println!("HDA second request pending");
            capture(&mut buffer, Recording::Input);
        }
        assert!(audio::read_capture(&mut buffer).is_none());
        assert_eq!(audio::audio_get_volume(), volume);
        println!("PASS HDA child terminated");
        return;
    }
    if matches!(mode, "hold" | "pending") {
        assert!(audio::request_capture());
        if mode == "pending" {
            assert_eq!(audio::read_capture(&mut buffer), Some(0));
            println!("HDA child request pending");
        } else {
            capture(&mut buffer, Recording::Exit);
        }
        println!("HDA holding input");
        process::sleep(4000);
        process::exit(1);
    }
    if mode == "exit" {
        assert!(audio::request_capture());
        capture(&mut buffer, Recording::Exit);
        println!("HDA exiting without capture stop");
        process::exit(0);
    }
    let twice = matches!(mode, "retry" | "reopen" | "decline");
    if twice {
        assert!(audio::request_capture());
        if mode == "retry" {
            expect_denial(&mut buffer);
        } else {
            capture(&mut buffer, Recording::Input);
        }
        assert!(audio::read_capture(&mut buffer).is_none());
        assert!(!audio::audio_is_playing());
    }
    if twice || matches!(mode, "input" | "refuse") {
        assert!(audio::request_capture());
        if twice {
            assert_eq!(audio::read_capture(&mut buffer), Some(0));
            println!("HDA second request pending");
        }
        if matches!(mode, "refuse" | "decline") {
            expect_denial(&mut buffer);
        } else {
            capture(&mut buffer, Recording::Input);
        }
        assert!(audio::read_capture(&mut buffer).is_none());
        assert!(!audio::audio_is_playing());
        assert_eq!(audio::audio_get_volume(), volume);
        println!("PASS HDA {} only", mode);
        return;
    }
    if mode == "rapid" {
        let mut elapsed = [0; 3];
        for (i, period) in [96, 64, 48].into_iter().enumerate() {
            let start = anyos_std::sys::uptime_ms();
            burst(period);
            while audio::audio_is_playing() {
                assert!(anyos_std::sys::uptime_ms().wrapping_sub(start) < 5000);
                process::sleep(1);
            }
            elapsed[i] = anyos_std::sys::uptime_ms().wrapping_sub(start);
        }
        assert_eq!(audio::audio_get_volume(), volume);
        assert!(audio::read_capture(&mut buffer).is_none());
        println!("PASS HDA rapid reopen {} {} {} ms", elapsed[0], elapsed[1], elapsed[2]);
        return;
    }
    burst(96);
    process::sleep(800);
    assert!(!audio::audio_is_playing());
    assert!(audio::request_capture());
    let deny = mode == "deny";
    if deny {
        expect_denial(&mut buffer);
        burst(64);
        process::sleep(800);
    } else {
        capture(&mut buffer, Recording::Duplex);
    }
    assert!(audio::read_capture(&mut buffer).is_none());
    assert!(!audio::audio_is_playing());
    burst(48);
    process::sleep(800);
    assert!(!audio::audio_is_playing());
    assert_eq!(audio::audio_get_volume(), volume);
    println!(
        "PASS HDA idle {} reopen",
        if deny { "denied" } else { "duplex" }
    );
}

fn expect_denial(buffer: &mut [u8]) {
    let start = anyos_std::sys::uptime_ms();
    assert_eq!(audio::read_capture(buffer), Some(0));
    loop {
        let elapsed = anyos_std::sys::uptime_ms().wrapping_sub(start);
        assert!(elapsed < 10000);
        match audio::read_capture(buffer) {
            Some(0) => process::sleep(10),
            Some(_) => panic!("unexpected input"),
            None => {
                println!("HDA synthetic input closed after {} ms", elapsed);
                return;
            }
        }
    }
}

enum Recording {
    Input,
    Duplex,
    Exit,
}

fn capture(buffer: &mut [u8], mode: Recording) {
    let mut frames = 0;
    let mut edges = 0usize;
    let mut last = 0;
    let mut sent = false;
    for _ in 0..4000 {
        let n = audio::read_capture(buffer).unwrap();
        for frame in buffer[..n].chunks_exact(4) {
            let sample = i16::from_le_bytes([frame[0], frame[1]]);
            if last < 0 && sample >= 0 {
                edges += 1;
            }
            last = sample;
            frames += 1;
        }
        if matches!(mode, Recording::Duplex) && frames >= 12000 && !sent {
            burst(64);
            sent = true;
        }
        if frames >= 60000 {
            break;
        }
        process::sleep(5);
    }
    if !matches!(mode, Recording::Exit) {
        audio::stop_capture();
    }
    println!("HDA synthetic frames={} edges={}", frames, edges);
    assert!(frames >= 60000 && (edges * 48usize).abs_diff(frames) < frames / 50);
}
