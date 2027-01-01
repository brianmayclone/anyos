//! Private overlay only. Both workloads exercise eligible files under /Users.
#![no_std]
#![no_main]

use alloc::{format, vec};
use anyos_std::fs::{self, File, Write};
use anyos_std::{println, process, sys::uptime_ms};

anyos_std::entry!(main);

const ROOT: &str = "/Users/root/VersionSpeed3203";
const BLOCK: usize = 256 * 1024;
const SMALL: usize = 1024;

fn workload(small: bool, generation: u8, verify: bool) {
    let count = if small { SMALL } else { 1 };
    let blocks = if small { 1 } else { 256 };
    let mut data = vec![generation; if small { 4096 } else { BLOCK }];
    let mut read = vec![0; data.len()];
    let kind = if small { "small" } else { "large" };
    fs::sync();
    let start = uptime_ms();
    for i in 0..count {
        let path = format!("{}/{}{}.txt", ROOT, kind, i);
        let mut file = if verify {
            File::open(&path).unwrap()
        } else {
            File::create(&path).unwrap()
        };
        for block in 0..blocks {
            data[..4].copy_from_slice(&(i as u32).to_le_bytes());
            data[4..8].copy_from_slice(&(block as u32).to_le_bytes());
            if verify {
                let mut pos = 0;
                while pos < read.len() {
                    let n = fs::read(file.fd(), &mut read[pos..]) as usize;
                    assert!(n > 0 && n <= read.len() - pos);
                    pos += n;
                }
                assert!(read == data);
            } else {
                file.write_all(&data).unwrap();
            }
        }
        if verify {
            assert_eq!(fs::read(file.fd(), &mut read[..1]), 0);
        }
        file.finish().unwrap();
    }
    fs::sync();
    if !verify {
        println!(
            "VS3203 {} {} ms={}",
            kind,
            generation,
            uptime_ms().wrapping_sub(start)
        );
    }
}

fn main() {
    let mut buf = [0; 64];
    if process::args(&mut buf) == "verify" {
        for small in [false, true] {
            workload(small, 2, true);
        }
        println!("VS3203 COLD_OK");
        return;
    }
    assert_eq!(fs::mkdir(ROOT), 0);
    for generation in 1..=2 {
        for small in [false, true] {
            workload(small, generation, false);
            workload(small, generation, true);
        }
    }
    println!("VS3203 WRITE_OK");
}
