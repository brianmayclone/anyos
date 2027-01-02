//! Private overlay only. Both workloads exercise eligible files under /Users.
#![no_std]
#![no_main]

use alloc::{format, vec};
use anyos_std::fs::{self, versions, File, Write};
use anyos_std::{println, process, sys::uptime_ms};

anyos_std::entry!(main);

const ROOT: &str = "/Users/root/VersionSpeed3203";
const BLOCK: usize = 256 * 1024;
const SMALL: usize = 1024;

#[derive(Clone, Copy, PartialEq)]
enum Operation {
    Write,
    Read,
    History,
}

fn workload(small: bool, generation: u8, op: Operation) {
    let verify = op != Operation::Write;
    let count = if small { SMALL } else { 1 };
    let blocks = if small { 1 } else { 256 };
    let mut data = vec![generation; if small { 4096 } else { BLOCK }];
    let mut read = vec![0; data.len()];
    let kind = if small { "small" } else { "large" };
    fs::sync();
    let start = uptime_ms();
    for i in 0..count {
        let path = format!("{}/{}{}.txt", ROOT, kind, i);
        let mut file = if op == Operation::History {
            let history = versions::list(&path).unwrap();
            assert_eq!(history.len(), 1, "cold history for {}", path);
            assert_eq!(history[0].size, (blocks * data.len()) as u64);
            versions::open(&path, history[0].id).unwrap()
        } else if verify {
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
                assert!(
                    read == data,
                    "wrong generation {} in {} block {}",
                    generation,
                    path,
                    block
                );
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
    let mode = process::args(&mut buf);
    let enabled = matches!(mode, "enabled" | "history");
    if enabled {
        versions::configure(&versions::Settings {
            enabled: true,
            merge_seconds: 60,
            largest_file: 1 << 30,
        })
        .unwrap();
    }
    if matches!(mode, "verify" | "history") {
        for small in [false, true] {
            workload(small, 2, Operation::Read);
        }
        if enabled {
            for small in [false, true] {
                workload(small, 1, Operation::History);
            }
            println!("VS3203 HISTORY_OK files={}", SMALL + 1);
        }
        println!("VS3203 COLD_OK");
        return;
    }
    assert!(matches!(mode, "" | "enabled"));
    assert_eq!(fs::mkdir(ROOT), 0);
    for generation in 1..=2 {
        for small in [false, true] {
            workload(small, generation, Operation::Write);
            workload(small, generation, Operation::Read);
        }
    }
    if enabled {
        // Diagnose missing versions independently of the subsequent remount.
        // Leave the actual open and byte verification to the second boot.
        let mut present = 0;
        for i in 0..=SMALL {
            let path = if i == SMALL {
                format!("{}/large0.txt", ROOT)
            } else {
                format!("{}/small{}.txt", ROOT, i)
            };
            let count = versions::list(&path).unwrap().len();
            if count == 1 {
                present += 1;
            } else if i == present || i == SMALL {
                println!("VS3203 unexpected count={} path={}", count, path);
            }
        }
        println!("VS3203 WARM files={}", present);
    }
    println!("VS3203 WRITE_OK");
}
