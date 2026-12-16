// SPDX-License-Identifier: MIT
//! Host-only vtest stream framing and per-launch VirGL resource relocation.
extern crate alloc;
type Result<T> = core::result::Result<T, &'static str>;
#[path = "../../bin/lxegui/src/virpipe/wire.rs"]
mod wire;
use wire::*;

fn bytes(data: &[u32]) -> Vec<u8> {
    data.iter().flat_map(|w| w.to_le_bytes()).collect()
}

#[test]
fn partial_name_and_coalesced_requests() {
    let mut name = bytes(&[5, INIT]);
    name.extend_from_slice(b"test\0");
    for i in 0..name.len() {
        assert_eq!(frame(&name[..i]), Ok(None));
    }
    name.extend_from_slice(&bytes(&[2, WAIT, 0, 0]));
    assert_eq!(frame(&name), Ok(Some((INIT, 13))));
    assert_eq!(frame(&name[13..]), Ok(Some((WAIT, 16))));
}

#[test]
fn upload_payload_ends_at_last_byte_without_rounding() {
    let mut b = bytes(&[12, PUT, 11, 0, 0, 0, 0, 0, 0, 3, 1, 1, 3]);
    b.extend_from_slice(&[1, 2, 3]);
    for i in 0..b.len() {
        assert_eq!(frame(&b[..i]), Ok(None));
    }
    b.extend_from_slice(&bytes(&[1, UNREF, 11]));
    assert_eq!(frame(&b), Ok(Some((PUT, 55))));
    assert_eq!(frame(&b[55..]), Ok(Some((UNREF, 12))));
    b[0] = 11;
    assert!(frame(&b).is_err());
}

#[test]
fn invalid_sizes_and_unsupported_commands_rejected_before_body_allocation() {
    for h in [
        [u32::MAX, SUBMIT],
        [65, INIT],
        [1, GET],
        [0, CREATE],
        [1, 11],
        [0, 0],
    ] {
        assert!(frame(&bytes(&h)).is_err());
    }
    let huge = bytes(&[u32::MAX, PUT, 1, 0, 0, 0, 0, 0, 0, 1, 1, 1, u32::MAX]);
    assert!(frame(&huge).is_err());
}

#[test]
fn remap_only_resource_fields_in_complete_packets() {
    let mut batch = [
        5 << 16 | 8 << 8 | 1,
        1,
        1,
        1,
        0,
        0, // surface object 1, texture 1
        6 << 16 | 6,
        8,
        1,
        1,
        8,
        0,
        2, // two vertex buffers
        3 << 16 | 11,
        0,
        2,
        0, // unbound index buffer
        1 << 16 | 8 << 8 | 3,
        1, // destroy surface object
    ];
    relocate(&mut batch, |id| Some(id + 100)).unwrap();
    assert_eq!(&batch[1..6], &[1, 101, 1, 0, 0]);
    assert_eq!(&batch[7..13], &[8, 1, 101, 8, 0, 102]);
    assert_eq!(batch[14], 0);
    assert_eq!(batch[18], 1);
}

#[test]
fn missing_and_truncated_handles_are_rejected() {
    for mut packet in [
        vec![5 << 16 | 6, 1, 2],
        vec![1 << 16 | 6, 1],
        vec![1 << 16 | 8 << 8 | 1, 42],
        vec![3 << 16 | 6, 0, 0, 12],
        vec![0xffff],
        vec![2 << 16 | 27, 0, 0],
    ] {
        assert!(relocate(&mut packet, |_| None).is_err());
    }
}

#[test]
fn validate_each_mip_level_and_array_slice_independently() {
    let shape = [512, 16, 8];
    assert!(transfer_fits(shape, 9, false, 6, [0, 0, 7], [8, 1, 1]));
    assert!(!transfer_fits(shape, 9, true, 6, [0, 0, 7], [8, 1, 1]));
    assert!(!transfer_fits(shape, 9, false, 6, [0, 0, 0], [9, 1, 1]));
    assert!(!transfer_fits(shape, 3, false, 4, [0, 0, 0], [1, 1, 1]));
    assert!(!transfer_fits(
        shape,
        9,
        false,
        u32::MAX,
        [0, 0, 0],
        [1, 1, 1]
    ));
    assert!(!transfer_fits(
        shape,
        9,
        false,
        0,
        [u32::MAX, 0, 0],
        [1, 1, 1]
    ));
    assert!(!transfer_fits(shape, 9, false, 0, [0, 0, 0], [1, 0, 1]));
}

#[test]
fn inline_upload_preserves_mip_slice_offsets_and_ignores_row_padding() {
    for (w, h, texel) in [(7u32, 3u32, 3u32), (17001, 4, 4), (256, 150, 2)] {
        let pitch = w * texel + 9;
        let src: Vec<_> = (0..h * pitch).map(|p| (p % 251) as u8).collect();
        let mut received = vec![0; (w * h * texel) as usize];
        let mut total = 0;
        upload_region(42, 3, [11, 23, 4], [w, h], pitch, texel, &src, |cmd| {
            assert_eq!(&cmd[1..4], &[42, 3, 0]);
            assert_eq!((cmd[0] >> 16) as usize + 1, cmd.len());
            assert_eq!(cmd[8], 4);
            assert_eq!(cmd[11], 1);
            let (x, y) = (cmd[6] - 11, cmd[7] - 23);
            let stride = cmd[9] * texel;
            assert_eq!(cmd[4], stride);
            assert_eq!(cmd[5], cmd[10] * stride);
            assert!(cmd[5] <= 48 * 1024);
            let data = bytes(&cmd[12..]);
            assert!(data[cmd[5] as usize..].iter().all(|&b| b == 0));
            for row in 0..cmd[10] {
                let from = (row * stride) as usize;
                let dst = (((row + y) * w + x) * texel) as usize;
                received[dst..dst + stride as usize]
                    .copy_from_slice(&data[from..from + stride as usize]);
            }
            total += cmd[5];
            true
        })
        .unwrap();
        assert_eq!(total, w * h * texel);
        for (row, line) in received.chunks_exact((w * texel) as usize).enumerate() {
            let pos = row * pitch as usize;
            assert_eq!(line, &src[pos..pos + line.len()]);
        }
    }
}

#[test]
fn inline_upload_checks_sizes_and_propagates_submission_errors() {
    for (w, h, pitch, texel) in [
        (0, 1, 4, 4),
        (1, 1, 4, 0),
        (2, 1, 4, 4),
        (1, 2, 4, 4),
        (u32::MAX, 1, 4, 4),
    ] {
        assert!(upload_region(2, 0, [0; 3], [w, h], pitch, texel, &[0; 4], |_| panic!()).is_err());
    }
    assert!(upload_region(2, 0, [0; 3], [1, 1], 4, 4, &[0; 4], |_| false).is_err());
}
