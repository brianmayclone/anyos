// SPDX-License-Identifier: MIT
//! Guest probe for an isolated VM kernel built with --cfg anyos_test_uvc.
//! Checks every byte in the test pattern without outputting frame contents.
#![no_std]
#![no_main]
use anyos_std::{audio, camera, println, process};
anyos_std::entry!(main);

fn main() {
    if camera::mode().is_ok() || camera::request().is_err() {
        println!("CAM unavailable or unexpected initial state");
        return;
    }
    let mut audio_buf = [0; 16];
    if audio::read_capture(&mut audio_buf).is_some()
        || audio::decide_capture(1, true)
        || audio::camera_indicator_visible(1)
        || audio::capture_requests().iter().any(Option::is_some)
        || camera::request().is_ok()
    {
        println!("CAM invalid privilege");
        camera::stop();
        return;
    }
    audio::stop_capture();
    println!("CAM pending; broker and audio calls blocked");
    let mut buf = [0; 1024];
    let mut frames = 0usize;
    let mut mode = None;
    for _ in 0..4000 {
        if mode.is_none() {
            match camera::mode() {
                Ok(Some(m))
                    if m.width == 32
                        && m.height == 16
                        && m.frame_capacity == 1024
                        && m.format == camera::Format::Yuy2 =>
                {
                    if camera::read(&m, &mut buf[..1023]) != Err(camera::Error::BufferTooSmall) {
                        println!("CAM invalid size check");
                        break;
                    }
                    mode = Some(m);
                }
                Ok(None) => {
                    process::sleep(10);
                    continue;
                }
                Err(_) => break,
                _ => {
                    println!("CAM invalid mode");
                    break;
                }
            }
        }
        let m = mode.as_ref().unwrap();
        match camera::read(m, &mut buf) {
            Ok(Some(frame)) => {
                if frame.len() != 1024
                    || !frame
                        .chunks_exact(2)
                        .enumerate()
                        .all(|(i, p)| p[0] == (i / 32 * 12 + frames % 2) as u8 && p[1] == 128)
                {
                    println!("CAM invalid frame");
                    break;
                }
                frames += 1;
                if frames == 1 {
                    println!("CAM verified 32x16 YUY2");
                }
                if frames >= 250 {
                    break;
                }
            }
            Ok(None) => {}
            Err(_) => break,
        }
        process::sleep(10);
    }
    camera::stop();
    println!("CAM verified={} closed={}", frames, camera::mode().is_err());
}
