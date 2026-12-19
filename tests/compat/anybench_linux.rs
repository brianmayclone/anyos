//! Compile once for both Linux and LXE:
//! rustc --edition 2021 -O -C target-feature=+crt-static anybench_linux.rs -o anycompare
extern crate alloc;
extern crate self as anyos_std;

use std::io::{Read, Seek};
use std::time::Instant;

pub mod sys {
    use std::{sync::OnceLock, time::Instant};

    pub fn uptime_ms() -> u32 {
        static START: OnceLock<Instant> = OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_millis() as u32
    }
}

const CPU_TEST_MS: u32 = 1500;
#[path = "../../apps/anybench/src/workloads/image_filter.rs"]
mod image_filter;
#[path = "../../apps/anybench/src/workloads/matrix_multiply.rs"]
mod matrix_multiply;
#[path = "../../apps/anybench/src/workloads/memory_copy.rs"]
mod memory_copy;
#[path = "../../apps/anybench/src/workloads/prime_sieve.rs"]
mod prime_sieve;
#[path = "../../apps/anybench/src/workloads/sort.rs"]
mod sort;
#[path = "../../apps/anybench/src/workloads/text_compression.rs"]
mod text_compression;

fn repeat(mut work: impl FnMut()) -> u64 {
    let start = sys::uptime_ms();
    let mut count = 0;
    while sys::uptime_ms().wrapping_sub(start) < CPU_TEST_MS {
        for _ in 0..32 {
            work();
            count += 1;
        }
    }
    count
}

fn main() -> std::io::Result<()> {
    let path = format!("/tmp/anybench-read-{}", std::process::id());
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)?;
    std::io::Write::write_all(&mut file, &[0x5a; 4096])?;
    file.sync_all()?;
    let mut data = [0; 4096];
    let report = |key: &str, work: &mut dyn FnMut() -> u64| {
        let start = Instant::now();
        let count = work();
        let us = start.elapsed().as_micros();
        println!("ANYCOMPARE {key} {count} {us}");
    };
    for _ in 0..3 {
        report("sieve", &mut prime_sieve::bench_prime_sieve);
        report("sort", &mut sort::bench_sort);
        report("matrix", &mut matrix_multiply::bench_matrix_multiply);
        report("image", &mut image_filter::bench_image_filter);
        report("compress", &mut text_compression::bench_text_compression);
        report("copy", &mut memory_copy::bench_memory_copy);
        report("metadata", &mut || {
            repeat(|| assert_eq!(std::fs::metadata(&path).unwrap().len(), 4096))
        });
        report("read", &mut || {
            repeat(|| {
                file.rewind().unwrap();
                file.read_exact(&mut data).unwrap();
                assert_eq!(data[4095], 0x5a);
            })
        });
    }
    drop(file);
    std::fs::remove_file(path)?;
    println!("ANYCOMPARE DONE");
    Ok(())
}
