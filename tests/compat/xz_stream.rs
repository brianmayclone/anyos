// SPDX-License-Identifier: MIT
//! Host regression for LXE vendor archives. Requires the xz command.
//! rustc +stable --edition 2021 --test tests/compat/xz_stream.rs -o /tmp/xz-stream
extern crate alloc;
#[path = "../../libs/libzip/src/crc32.rs"]
pub mod crc32;
#[path = "../../libs/libzip/src/xz.rs"]
mod xz;

use std::io::Write;
use std::process::{Command, Stdio};
use xz::XzReader;

fn archive() -> (Vec<u8>, Vec<u8>) {
    let source = (0..4099).map(|i| (i * 17) as u8).collect::<Vec<_>>();
    let mut encoder = Command::new("xz")
        .args(["-c", "--threads=1", "--check=crc32", "--block-size=1024"])
        .env_remove("XZ_DEFAULTS")
        .env_remove("XZ_OPT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    encoder.stdin.take().unwrap().write_all(&source).unwrap();
    let result = encoder.wait_with_output().unwrap();
    assert!(result.status.success());
    assert!(xz::is_xz(&result.stdout));
    (source, result.stdout)
}

#[test]
fn reads_across_blocks_and_checks_eof() {
    let (source, compressed) = archive();
    let mut reader = XzReader::new(&compressed, 1024).unwrap();
    let mut output = vec![0; source.len()];
    for chunk in output.chunks_mut(513) {
        reader.read_exact(chunk).unwrap();
    }
    assert_eq!(output, source);
    assert_eq!(reader.take(1), Some(&[][..]));
    assert_eq!(reader.read_exact(&mut [0]), None);
}

#[test]
fn rejects_oversized_blocks_and_bad_index() {
    let (source, mut compressed) = archive();
    assert!(XzReader::new(&compressed, 1023).unwrap().take(1).is_none());
    // An index checksum error is detectable only after the payload.
    let last_index_byte = compressed.len() - 13;
    compressed[last_index_byte] ^= 1;
    let mut reader = XzReader::new(&compressed, 1024).unwrap();
    let mut output = vec![0; source.len()];
    reader.read_exact(&mut output).unwrap();
    assert_eq!(reader.take(1), None);
}
