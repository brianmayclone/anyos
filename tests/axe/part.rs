//! Run with rustc --edition 2021 --test tests/axe/part.rs.
use std::{println, vec::Vec};

#[path = "../../bin/axe/src/unpack/part.rs"]
mod part;

fn probe(reads: &[(bool, &[u8])], checks: &[bool], success: bool) {
    let mut reads = reads.iter();
    let mut checks = checks.iter();
    let result = part::verified(
        "fixture",
        3,
        [1; 32],
        |out, _| {
            let (complete, data) = reads.next().expect("extra read");
            out.extend_from_slice(data);
            *complete
        },
        |data| {
            assert_eq!(data.len(), 3);
            [u8::from(*checks.next().expect("extra calculation")); 32]
        },
    );
    assert_eq!(result.as_deref(), success.then_some(&b"abc"[..]));
    assert!(reads.next().is_none() && checks.next().is_none());
}

#[test]
fn normal_read() {
    probe(&[(true, b"abc")], &[true], true);
}

#[test]
fn bad_first_read() {
    for bad in [
        (false, &b""[..]),
        (false, b"abc"),
        (true, b"ab"),
        (true, b"abcd"),
    ] {
        probe(&[bad, (true, b"abc")], &[true], true);
        probe(&[bad, bad], &[], false);
    }
}

#[test]
fn only_fresh_bytes_can_recover() {
    probe(
        &[(true, b"xyz"), (true, b"abc")],
        &[false, false, true],
        true,
    );
    probe(&[(true, b"abc"), (true, b"ab")], &[false, true], false);
    probe(
        &[(true, &b"xyz"[..]); 2],
        &[false, false, false, true],
        false,
    );
}

#[test]
fn first_difference_includes_missing_tail() {
    assert_eq!(part::difference(b"abc", b"abc"), None);
    assert_eq!(part::difference(b"abc", b"axc"), Some(1));
    assert_eq!(part::difference(b"abc", b"ab"), Some(2));
    assert_eq!(part::difference(b"a", b"ab"), Some(1));
}

#[test]
fn rechecks_original_allocation_before_reopening() {
    use std::cell::Cell;
    let calls = Cell::new(0);
    let mut original = None;
    let result = part::verified(
        "fixture",
        3,
        [1; 32],
        |out, _| {
            assert!(matches!(calls.get(), 0 | 2));
            out.extend_from_slice(b"abc");
            true
        },
        |bytes| {
            let count = calls.get();
            calls.set(count + 1);
            match count {
                0 => original = Some(bytes.as_ptr()),
                1 => assert_eq!(original, Some(bytes.as_ptr())),
                2 => assert_ne!(original, Some(bytes.as_ptr())),
                _ => panic!("extra calculation"),
            }
            [u8::from(count > 0); 32]
        },
    );
    assert_eq!(calls.get(), 3);
    assert_eq!(result.unwrap(), b"abc");
}

#[test]
fn short_reads_and_eof() {
    use std::io::Read;
    for input in [&b"ab"[..], b"abc", b"abcdef"] {
        let mut file = input;
        let mut out = Vec::with_capacity(4);
        part::bounded(&mut out, 3, |buf| file.read(&mut buf[..1])).unwrap();
        assert_eq!(out, &input[..input.len().min(4)]);
        assert_eq!(file, &input[out.len()..]);
    }
}

#[test]
fn stops_at_the_extra_byte() {
    use std::io::Read;
    let length = 128 * 1024 + 7;
    let mut file = std::io::repeat(1).take(1 << 30);
    let mut out = Vec::with_capacity(length + 1);
    let mut sizes = Vec::new();
    part::bounded(&mut out, length, |buf| {
        sizes.push(buf.len());
        file.read(buf)
    })
    .unwrap();
    assert_eq!(sizes, [128 * 1024, 7, 1]);
    assert_eq!(out.len(), length + 1);
    assert_eq!(file.limit(), (1 << 30) - length as u64 - 1);
}

#[test]
fn error_on_eof_probe_keeps_the_offset() {
    let mut out = Vec::with_capacity(4);
    let result = part::bounded(&mut out, 3, |buf| {
        if buf.len() == 1 {
            return Err("failed");
        }
        buf.copy_from_slice(b"abc");
        Ok(3)
    });
    assert!(result.is_err());
    assert_eq!(out, b"abc");
}

#[test]
fn impossible_length_never_reads() {
    for size in [u64::MAX, isize::MAX as u64] {
        assert!(part::verified("fixture", size, [0; 32], |_, _| panic!(), |_| panic!()).is_none());
    }
}
