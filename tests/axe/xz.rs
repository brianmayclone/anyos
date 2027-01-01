//! Host regression for the Android unpacker. Requires xz in PATH.
//! rustc --edition 2021 -O --test tests/axe/xz.rs -o build/axe-xz && build/axe-xz
extern crate alloc;

#[path = "../../libs/libzip/src/crc32.rs"]
mod crc32;
#[allow(dead_code)]
#[path = "../../libs/libzip/src/xz.rs"]
mod xz;

use std::io::Write;
use std::process::{Command, Stdio};
use xz::{xz_decompress, XzStream};

const DICT: usize = 64 * 1024;

fn pack(plain: &[u8]) -> Vec<u8> {
    let mut child = Command::new("xz")
        .env_remove("XZ_DEFAULTS")
        .env_remove("XZ_OPT")
        .args(["-c", "-T1", "--check=crc32", "--lzma2=dict=64KiB"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("install xz to run this test");
    let mut input = child.stdin.take().unwrap();
    // Drain stdout while writing incompressible data to stdin.
    let output = std::thread::scope(|scope| {
        scope.spawn(move || input.write_all(plain).unwrap());
        child.wait_with_output().unwrap()
    });
    assert!(output.status.success());
    output.stdout
}

fn stream(data: &[u8]) -> Option<Vec<u8>> {
    let mut reader = XzStream::new(data, DICT)?;
    let mut out = Vec::new();
    for size in [1, 512, 273, DICT - 1, 1 << 20].into_iter().cycle() {
        let chunk = reader.take(size)?;
        assert!(chunk.len() <= size);
        if chunk.is_empty() {
            return Some(out);
        }
        out.extend_from_slice(chunk);
    }
    unreachable!()
}

fn round_trip(plain: &[u8]) {
    let data = pack(plain);
    assert!(
        xz_decompress(&data).as_deref() == Some(plain),
        "whole archive"
    );
    assert!(stream(&data).as_deref() == Some(plain), "stream");
}

#[test]
fn overlapping_matches() {
    round_trip(b"");
    for period in [1, 2, 3, 7, 16, 31, 255, 273] {
        let pattern: Vec<_> = (0..period).map(|i| i as u8).collect();
        round_trip(&pattern.repeat(8192 / period + 1));
    }
}

#[test]
fn random_then_long_matches_across_dictionary_eviction() {
    let mut state = 0x1248_acefu32;
    let mut random = vec![0; 3 * DICT + 37];
    for byte in &mut random {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        *byte = state as u8;
    }
    round_trip(&random);
    // Exceed both the 2 MiB LZMA2 chunk limit and the stream's 1 MiB slack.
    let mut plain = random.clone();
    plain.extend_from_slice(&random[2 * DICT + 38..].repeat(48));
    round_trip(&plain);
}

#[test]
fn rejects_truncation_and_damage_including_after_last_output() {
    let data = pack(&b"Android".repeat(4096));
    let reject = |bytes: &[u8]| {
        assert!(xz_decompress(bytes).is_none());
        assert!(stream(bytes).is_none());
    };
    reject(&data[..data.len() / 2]);
    reject(&data[..data.len() - 1]);
    let end = data.len() - 12;
    let backward = u32::from_le_bytes(data[end + 4..end + 8].try_into().unwrap());
    let index = end - 4 * (backward as usize + 1);
    // Change the stream header CRC, block CRC, index CRC and footer CRC separately.
    for offset in [8, index - 1, end - 1, end] {
        let mut bad = data.clone();
        bad[offset] ^= 1;
        reject(&bad);
    }
    let mut bad = data;
    let first_chunk = 12 + 4 * (bad[12] as usize + 1);
    bad[first_chunk] = 3; // Reserved LZMA2 control byte.
    reject(&bad);
}

/// Compare a full Android installation set with xz. Time only the in-memory
/// streaming decode so host disk speed and the reference tool are excluded.
#[test]
#[ignore = "set AXE_ARCHIVES to the directory containing android-*.tar.xz"]
fn android_parts() {
    let dir = std::env::var_os("AXE_ARCHIVES").unwrap();
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with("android-") && name.ends_with(".tar.xz")
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty());
    let mut elapsed = std::time::Duration::ZERO;
    let mut bytes = 0;
    for path in &paths {
        let reference = Command::new("xz")
            .env_remove("XZ_DEFAULTS")
            .env_remove("XZ_OPT")
            .args(["-dc", "--"])
            .arg(path)
            .output()
            .unwrap();
        assert!(reference.status.success(), "{path:?}");
        let packed = std::fs::read(path).unwrap();
        let mut plain = Vec::with_capacity(reference.stdout.len());
        let start = std::time::Instant::now();
        let mut reader = XzStream::new(&packed, 16 << 20).unwrap();
        loop {
            let chunk = reader.take(1 << 20).unwrap();
            if chunk.is_empty() {
                break;
            }
            plain.extend_from_slice(chunk);
        }
        elapsed += start.elapsed();
        assert!(plain == reference.stdout, "{path:?}");
        bytes += plain.len();
    }
    println!(
        "{} parts, {bytes} bytes, decode and copy {elapsed:?}",
        paths.len()
    );
}
