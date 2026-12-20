//! Run only on a private overlay prepared by unpack_latency.py.
#![no_std]
#![no_main]
use alloc::format;
use anyos_std::{fs, println, process, sys::uptime_ms, Vec};

anyos_std::entry!(main);

fn probe() -> u32 {
    let mut buf = [0; 4096];
    let start = uptime_ms();
    let fd = fs::open("/System/bin/ls", 0);
    assert_ne!(fd, u32::MAX);
    assert_eq!(fs::read(fd, &mut buf), 4096);
    fs::close(fd);
    uptime_ms().wrapping_sub(start)
}

fn report(phase: &str, samples: &mut [u32], elapsed: u32) {
    assert!(!samples.is_empty());
    samples.sort_unstable();
    println!(
        "UNPACK {} ms={} reads={} p95_ms={} max_ms={}",
        phase,
        elapsed,
        samples.len(),
        samples[(samples.len() * 95 - 1) / 100],
        samples[samples.len() - 1]
    );
}

fn main() {
    let mut args = [0; 128];
    if process::args(&mut args) == "verify" {
        for i in 0..256 {
            let bytes = checked_file(i);
            let copy = fs::read_to_vec(&format!("/copy521/f{}", i)).unwrap();
            assert_eq!(bytes, copy);
        }
        println!("COLD_VERIFY_OK");
        return;
    }
    // Only on this private overlay. Use the original bytes even if a kernel
    // regression were to allow the raw write to the mounted system disk.
    let mut devices = [0; 64 * 64];
    let n = anyos_std::sys::disk_list(&mut devices) as usize;
    assert!((1..=64).contains(&n));
    let disk = devices
        .chunks_exact(64)
        .take(n)
        .find(|d| d[1] == 0 && d[2] == 0xff)
        .unwrap()[0] as u32;
    let mut sector = [0; 512];
    assert_eq!(anyos_std::sys::disk_read(disk, 0, 1, &mut sector), 1);
    assert_eq!(anyos_std::sys::disk_write(disk, 0, 1, &sector), u32::MAX);
    println!("UNPACK mounted raw write rejected");
    assert_eq!(fs::chdir("/"), 0);
    let mut samples = Vec::new();
    let start = uptime_ms();
    for _ in 0..100 {
        samples.push(probe());
        process::sleep(5);
    }
    report("idle", &mut samples, uptime_ms().wrapping_sub(start));
    samples.clear();
    let start = uptime_ms();
    let tid = process::spawn("/System/bin/tar", "tar -x -f /load.tar");
    assert_ne!(tid, u32::MAX);
    loop {
        match process::try_waitpid(tid) {
            process::STILL_RUNNING => {
                samples.push(probe());
                process::sleep(5);
            }
            status => {
                assert_eq!(status, 0);
                break;
            }
        }
    }
    let elapsed = uptime_ms().wrapping_sub(start);
    report("extract", &mut samples, elapsed);
    fs::sync();
    println!(
        "UNPACK sync_ms={}",
        uptime_ms().wrapping_sub(start).wrapping_sub(elapsed)
    );
    assert_eq!(fs::mkdir("/copy521"), 0);
    let start = uptime_ms();
    for i in 0..256 {
        let bytes = checked_file(i);
        fs::write_bytes(&format!("/copy521/f{}", i), &bytes).unwrap();
    }
    fs::sync();
    println!("UNPACK copy_ms={}", uptime_ms().wrapping_sub(start));
    println!("UNPACK_OK");
}

fn checked_file(i: usize) -> Vec<u8> {
    let bytes = fs::read_to_vec(&format!("/unpack521/f{}", i)).unwrap();
    assert_eq!(bytes.len(), 262144);
    assert!(bytes.iter().all(|&b| b == i as u8));
    bytes
}
