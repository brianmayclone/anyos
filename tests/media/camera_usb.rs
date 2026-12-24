// SPDX-License-Identifier: MIT
//! Guest probe for tests/drivers/usb_camera.py: checks every byte of its
//! images, counts them, and is busy for a while after each, as a program is
//! that converts or decodes them. Argument: milliseconds of that work.
#![no_std]
#![no_main]
use anyos_std::{camera, println, process, sys, vec};
anyos_std::entry!(main);

const WIDTH: usize = 320;
const HEIGHT: usize = 240;

/// Number of the image modulo 256, None if a byte is wrong
fn number(image: &[u8]) -> Option<u8> {
    let n = *image.get(1)?;
    let whole = image.len() == WIDTH * HEIGHT * 2
        && image.chunks_exact(WIDTH * 2).enumerate().all(|(y, row)| {
            row[0] == y as u8
                && row[1] == n
                && row[2..]
                    .chunks_exact(2)
                    .enumerate()
                    .all(|(x, p)| p[0] == (x + 1 + n as usize) as u8 && p[1] == 128)
        });
    whole.then_some(n)
}

fn main() {
    let mut args = [0u8; 32];
    let work = process::args(&mut args).trim().parse().unwrap_or(10);
    match camera::available() {
        Some(m) => println!("CAMUSB offers {}x{} {:?}", m.width, m.height, m.format),
        None => println!("CAMUSB offers nothing"),
    }
    if camera::request().is_err() {
        println!("CAMUSB no camera");
        return;
    }
    println!("CAMUSB waiting for permission");
    let mode = loop {
        match camera::mode() {
            Ok(Some(mode)) => break mode,
            Ok(None) => process::sleep(20),
            Err(_) => {
                println!("CAMUSB refused or failed");
                return;
            }
        }
    };
    println!("CAMUSB {}x{} {:?}, {} bytes", mode.width, mode.height, mode.format, mode.frame_capacity);
    let mut buffer = vec![0; mode.frame_capacity];
    let (mut good, mut bad, mut skipped, mut last) = (0u32, 0u32, 0u32, None);
    let start = sys::uptime_ms();
    while sys::uptime_ms().wrapping_sub(start) < 10_000 {
        match camera::read(&mode, &mut buffer) {
            Ok(Some(image)) => {
                match number(image) {
                    Some(n) => {
                        good += 1;
                        if let Some(l) = last {
                            skipped += n.wrapping_sub(l).wrapping_sub(1) as u32;
                        }
                        last = Some(n);
                    }
                    None => bad += 1,
                }
                process::sleep(work);
            }
            Ok(None) => process::sleep(2),
            Err(_) => {
                println!("CAMUSB stream ended");
                break;
            }
        }
    }
    camera::stop();
    println!(
        "CAMUSB good={} bad={} skipped={} closed={}",
        good, bad, skipped, camera::mode().is_err()
    );
}
