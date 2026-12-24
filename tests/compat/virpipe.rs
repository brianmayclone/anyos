// SPDX-License-Identifier: MIT
//! Host-only vtest stream framing and per-launch VirGL resource relocation.
extern crate alloc;
type Result<T> = core::result::Result<T, &'static str>;
#[path = "../../libs/libvirpipe/src/wire.rs"]
mod wire;
use wire::*;

fn bytes(data: &[u32]) -> Vec<u8> {
    data.iter().flat_map(|w| w.to_le_bytes()).collect()
}

#[test]
fn display_download_waits_for_fence_and_preserves_partial_writes() {
    let mut reply = DisplayReply::default();
    assert!(!reply.waiting() && reply.remaining().is_empty());
    reply.prepare(6, true).copy_from_slice(b"pixels");
    assert!(reply.waiting() && reply.remaining().is_empty());
    reply.release();
    assert_eq!(reply.remaining(), b"pixels");
    reply.advance(2);
    assert_eq!(reply.remaining(), b"xels");
    reply.advance(4);
    assert!(reply.remaining().is_empty());
    // A non-display wait must not resend a previous frame.
    reply.release();
    assert!(reply.remaining().is_empty());
    let cropped = reply.prepare(5, false);
    cropped[..3].copy_from_slice(b"RGB");
    reply.release();
    assert_eq!(reply.remaining(), b"RGB\0\0");
}

#[test]
fn blocking_fence_before_readback_only_applies_once_to_the_same_resource() {
    let mut reply = DisplayReply::default();
    reply.request(WAIT, &[1, 1]);
    reply.request(GET, &[1]);
    reply.prepare(3, true).copy_from_slice(b"RGB");
    assert_eq!(reply.remaining(), b"RGB");
    reply.advance(3);
    for cmd in [None, Some([1, 0]), Some([2, 1])] {
        if let Some(wait) = cmd {
            reply.request(WAIT, &wait);
        }
        reply.request(GET, &[1]);
        reply.prepare(3, true);
        assert!(reply.waiting());
        reply.request(WAIT, &[1, 1]);
        reply.release();
        reply.advance(3);
    }
    reply.request(WAIT, &[1, 1]);
    reply.request(PUT, &[1]);
    reply.request(GET, &[1]);
    reply.prepare(3, true);
    assert!(reply.waiting());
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
        [2, 11],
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
    relocate(&mut batch, LEGACY_WORDS, |id| Some(id + 100)).unwrap();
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
        assert!(relocate(&mut packet, LEGACY_WORDS, |_| None).is_err());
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
        InlineUpload::new(12288 + 12).upload_blocks(42, 3, [11, 23, 4], [w, h], pitch, texel, 1, &src, |cmd| {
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
        assert!(InlineUpload::new(12288 + 12).upload_blocks(2, 0, [0; 3], [w, h], pitch, texel, 1, &[0; 4], |_| panic!()).is_err());
    }
    assert!(InlineUpload::new(12288 + 12).upload_blocks(2, 0, [0; 3], [1, 1], 4, 4, 1, &[0; 4], |_| false).is_err());
}

#[test]
fn simultaneous_streams_get_distinct_scoped_gl_contexts() {
    let (mut a, mut b) = (Default::default(), Default::default());
    let mut first = [65565, 1, 65564, 1, 65538, 7];
    let mut second = first;
    scope_contexts(&mut first, 1, &mut a).unwrap();
    scope_contexts(&mut second, 2, &mut b).unwrap();
    assert_ne!(first[1], second[1]);
    assert_eq!(first[3], first[1]);
    assert_eq!(second[3], second[1]);
    assert_eq!(first[5], 7);
    assert!(scope_contexts(&mut [65564, first[1]], 2, &mut b).is_err());
    scope_contexts(&mut [65566, 1], 1, &mut a).unwrap();
    assert!(scope_contexts(&mut [65564, 1], 1, &mut a).is_err());
    scope_contexts(&mut [65564, 1], 2, &mut b).unwrap();
}

#[test]
fn invalid_vtest_context_batches_leave_the_live_set_intact() {
    let mut ids = Default::default();
    for mut malformed in [
        vec![65565],
        vec![65565, 0],
        vec![65565, 1 << 24],
        vec![65565, 1, 65565, 1],
        vec![65565, 1, 65564, 2],
        vec![65565, 1, 65538, 3],
        vec![65565, 1, 65564, 1, 65566, 1, 65538, 3],
    ] {
        assert!(scope_contexts(&mut malformed, 1, &mut ids).is_err());
        assert!(ids.is_empty());
    }
    for i in 1..=64 {
        scope_contexts(&mut [65565, i], 1, &mut ids).unwrap();
    }
    assert!(scope_contexts(&mut [65565, 65], 1, &mut ids).is_err());
    assert_eq!(ids.len(), 64);
}

#[test]
fn legacy_reply_only_for_missing_or_invalid_capset2() {
    for mut words in [vec![], vec![2; 98], vec![1; 344], vec![2; 513]] {
        let reply = Caps::new([3000; 77], &mut words);
        assert!(reply.extended.is_empty());
        assert_eq!(reply.legacy[67], 2048);
        assert_eq!(reply.legacy[71], 8);
    }
    let request = bytes(&[0, 9, 0, 1]);
    assert_eq!(frame(&request), Ok(Some((9, 8))));
    assert_eq!(frame(&request[8..]), Ok(Some((1, 8))));
}

#[test]
fn capset2_clamps_transport_limits_without_upgrading_features() {
    let mut words = [u32::MAX; 352];
    words[0] = 2;
    words[66] = 410;
    words[71] = 4;
    words[98] = (1 << 14) | (1 << 17) | (1 << 26) | (1 << 31) | (1 << 7);
    words[122] = 64;
    let caps = Caps::new([0; 77], &mut words);
    let mut reply = Vec::new();
    caps.reply(&mut reply, false);
    assert_eq!(reply.len(), 8 + 1376);
    assert_eq!(&reply[..8], &bytes(&[1377, 2]));
    let data: Vec<_> = reply[8..].chunks_exact(4).map(word).collect();
    assert_eq!(data[66], 410);
    assert_eq!(data[67], 2048);
    assert_eq!(data[71], 4);
    assert_eq!(data[98], 1 << 7);
    assert_eq!(&data[121..124], &[16384, 64, 16384]);
    assert_eq!(data[172] & (2 | 8 | 128 | 256), 0);
    assert_eq!(data[214], 0);
    assert_eq!(data[343], u32::MAX);
}

#[test]
fn capset2_resource_handles_are_local_to_each_stream() {
    for (op, count, ids) in [
        (34, 8, &[5, 8][..]),
        (35, 12, &[7, 12]),
        (37, 8, &[7]),
        (40, 7, &[4, 7]),
        (42, 6, &[2]),
        (47, 12, &[1]),
    ] {
        let mut packet = vec![3; count + 1];
        packet[0] = (count as u32) << 16 | op;
        let mut foreign = packet.clone();
        assert!(relocate(&mut foreign, LEGACY_WORDS, |_| None).is_err());
        relocate(&mut packet, LEGACY_WORDS, |id| Some(id + 10)).unwrap();
        for (i, &v) in packet.iter().enumerate().skip(1) {
            assert_eq!(v, if ids.contains(&i) { 13 } else { 3 });
        }
        packet[0] -= 1 << 16;
        packet.pop();
        assert!(relocate(&mut packet, LEGACY_WORDS, Some).is_err());
    }
}

#[test]
fn shared_transfer_framing_has_no_inline_payload() {
    let packet = bytes(&[11, PUT2, 1, 0, 0, 0, 0, 3, 1, 1, 3, 8, 2, WAIT, 1, 1]);
    for n in 0..48 {
        assert_eq!(frame(&packet[..n]), Ok(None));
    }
    assert_eq!(frame(&packet), Ok(Some((PUT2, 48))));
    assert_eq!(frame(&packet[48..]), Ok(Some((WAIT, 16))));
    let mut bad = packet.clone();
    bad[0] = 12;
    assert!(frame(&bad).is_err());
    for (op, n) in [(VERSION, 1), (CREATE2, 11), (GET2, 10), (CREATE_BLOB, 6)] {
        let mut v = vec![n, op];
        v.resize(2 + n as usize, 0);
        assert_eq!(frame(&bytes(&v)), Ok(Some((op, v.len() * 4))));
    }
}

#[test]
fn shared_storage_only_negotiated_with_both_sides() {
    for version in [3, 4] {
        for storage in [0, 1 << 31] {
            for shared in [false, true] {
                let mut words = [0; 344];
                words[0] = 2;
                words[98] = storage;
                words[139] = version;
                let caps = Caps::new([0; 77], &mut words);
                let mut data = vec![99];
                caps.reply(&mut data, shared);
                assert_eq!(
                    word(&data[9 + 98 * 4..]),
                    if shared && version == 4 { storage } else { 0 }
                );
            }
        }
    }
}

#[test]
fn blob_is_one_scoped_linear_allocation() {
    let words = [11 << 16 | 48, 0, 49, 16, 4096, 1, 1, 1, 0, 0, 6, 8];
    let blob = Blob::parse(&words).unwrap();
    assert!(blob.matches(&[2, 1, 4096, 0, 8, 0]));
    for i in 0..6 {
        let mut desc = [2, 1, 4096, 0, 8, 0];
        desc[i] += 1;
        assert!(!blob.matches(&desc));
    }
    for (i, bad) in [
        (0, 48),
        (1, 2),
        (4, 0),
        (4, 1),
        (4, u32::MAX),
        (6, 2),
        (10, 4),
        (11, 0),
    ] {
        let mut packet = words;
        packet[i] = bad;
        assert!(Blob::parse(&packet).is_err());
    }
    assert!(relocate(&mut words.clone(), LEGACY_WORDS, Some).is_err());
}

#[test]
fn large_submit_uses_whole_packets_and_preserves_order() {
    // Fill the first DMA buffer to within one word, then send another
    // two-word SELECT_SUB_CTX. Splitting at a fixed offset would tear it.
    let mut batch = vec![1 << 16 | 29, 1, 1 << 16 | 28, 1];
    batch.resize(16375, 0);
    batch.extend_from_slice(&[1 << 16 | 28, 1]);
    batch.resize(65562, 0);
    let mut stream = bytes(&[batch.len() as u32, SUBMIT]);
    stream.extend(bytes(&batch));
    assert_eq!(frame(&stream[..stream.len() - 1]), Ok(None));
    assert_eq!(frame(&stream), Ok(Some((SUBMIT, stream.len()))));
    assert!(frame(&bytes(&[131073, SUBMIT])).is_err());
    relocate(&mut batch, LEGACY_WORDS, Some).unwrap();
    scope_contexts(&mut batch, 3, &mut Default::default()).unwrap();
    let mut sizes = Vec::new();
    let mut result = Vec::new();
    submit_batch(&batch, LEGACY_WORDS, |words| {
        sizes.push(words.len());
        result.extend_from_slice(words);
        true
    })
    .unwrap();
    assert_eq!(sizes, [16375, 16376, 16376, 16376, 59]);
    assert_eq!(result, batch);
    let mut calls = 0;
    assert!(submit_batch(&batch, LEGACY_WORDS, |_| {
        calls += 1;
        calls != 2
    })
    .is_err());
    assert_eq!(calls, 2);
}

#[test]
fn impossible_packet_after_full_chunk_never_reaches_gpu() {
    let mut batch = vec![0; 16384];
    batch.push(1 << 16);
    assert!(submit_batch(&batch, LEGACY_WORDS, |_| panic!()).is_err());
    batch[16384] = 16376 << 16;
    batch.resize(32761, 0);
    assert_eq!(
        relocate(&mut batch, LEGACY_WORDS, Some),
        Err("oversized VirGL packet")
    );
    assert!(submit_batch(&batch, LEGACY_WORDS, |_| panic!()).is_err());
}

#[test]
fn large_create_object_packet_needs_the_negotiated_dma_payload() {
    assert_eq!(submit_limit(0), 16_376);
    assert_eq!(submit_limit(u32::MAX), 65_536);
    assert_eq!(submit_limit(16_376), 16_376);
    let mut batch = vec![1 << 16 | 29, 1, 1 << 16 | 28, 1];
    batch.resize(13811, 0);
    batch.push(19620 << 16 | 4 << 8 | 1);
    batch.resize(34680, 0);
    assert!(relocate(&mut batch.clone(), submit_limit(0), Some).is_err());
    let limit = submit_limit(65536);
    relocate(&mut batch, limit, Some).unwrap();
    scope_contexts(&mut batch, 1, &mut Default::default()).unwrap();
    let mut calls = 0;
    submit_batch(&batch, limit, |stream| {
        calls += 1;
        assert_eq!(stream, &batch);
        true
    })
    .unwrap();
    assert_eq!(calls, 1);
    let mut sizes = Vec::new();
    submit_batch(&batch, submit_limit(19621), |chunk| {
        sizes.push(chunk.len());
        true
    })
    .unwrap();
    assert_eq!(sizes, [13811, 19621, 1248]);
}

#[test]
fn shared_rectangle_bounded_by_last_texel_not_trailing_padding() {
    // Right half of a 16x2 RGBA texture. The mapping ends at the last pixel.
    assert_eq!(shared_rows(128, 32, 128, 8, 2, 4), Some((64, 32, 96)));
    assert_eq!(shared_rows(128, 0, 128, 16, 2, 4), Some((64, 64, 128)));
    assert_eq!(shared_rows(128, 33, 128, 8, 2, 4), None);
    assert_eq!(shared_rows(128, u32::MAX, 128, 8, 2, 4), None);
    assert_eq!(shared_rows(128, 0, 128, u32::MAX, 2, 4), None);
    assert_eq!(shared_rows(128, 0, 128, 17, 2, 4), None);
    assert_eq!(shared_rows(128, 0, 128, 8, 0, 4), None);
    assert_eq!(shared_rows(128, 0, 128, 8, 3, 4), None);
}

#[test]
fn shared_display_reads_use_the_packed_mapping_stride() {
    let size = display_read_size(1345, 4, [0, 0], 760, 0, 4134400).unwrap();
    assert_eq!(size, 4088800);
    assert_eq!(
        shared_rows(size, 0, size, 1345, 760, 4),
        Some((5380, 5380, size))
    );
    // A sub-box touching the bottom right corner still uses the full pitch.
    let offset = 758 * 5380 + 1300 * 4;
    let cropped = display_read_size(1345, 4, [1300, 758], 2, offset, 10880).unwrap();
    assert_eq!(
        shared_rows(size, offset, cropped, 45, 2, 4),
        Some((5380, 180, 5560))
    );
    assert_eq!(shared_rows(size - 1, offset, cropped, 45, 2, 4), None);
    assert_eq!(display_read_size(1345, 4, [0, 0], 760, 1, 4134400), None);
    assert_eq!(display_read_size(1345, 4, [0, 0], 760, 0, 4134401), None);
    assert_eq!(display_read_size(u32::MAX, 4, [0, 0], 760, 0, 0), None);
}

#[test]
fn bc_upload_keeps_pixel_boxes_and_block_row_pitch() {
    assert_eq!(bc_bytes(0, 105), None);
    assert_eq!(bc_bytes(2, 104), None);
    assert_eq!(bc_bytes(0, 255), None);
    assert_eq!(bc_bytes(2, 254), None);
    assert_eq!(bc_bytes(2, 259), None);
    for (format, w, h, block_bytes) in [
        (105, 2048u32, 1024u32, 8),
        (108, 16383, 9, 16),
        (109, 2, 1, 8),
        (115, 1, 1, 16),
        (255, 1024, 1024, 16),
        (256, 7, 5, 16),
        (257, 2, 1, 16),
        (258, 1, 1, 16),
    ] {
        assert_eq!(bc_bytes(2, format), Some(block_bytes));
        let stride = w.div_ceil(4) * block_bytes;
        let size = stride * h.div_ceil(4);
        let src: Vec<_> = (0..size).map(|p| (p % 251) as u8).collect();
        let mut got = vec![0; src.len()];
        let mut total = 0;
        InlineUpload::new(12288 + 12).upload_blocks(23, 1, [4, 8, 0], [w, h], stride, block_bytes, 4, &src, |cmd| {
            assert_eq!(cmd[6] % 4, 0);
            assert_eq!(cmd[7] % 4, 0);
            assert!(cmd[6] + cmd[9] <= w + 4 && cmd[7] + cmd[10] <= h + 8);
            assert_eq!(cmd[4], cmd[9].div_ceil(4) * block_bytes);
            assert_eq!(cmd[5], cmd[4] * cmd[10].div_ceil(4));
            assert!(cmd[5] <= 48 * 1024);
            for (row, line) in bytes(&cmd[12..]).chunks_exact(cmd[4] as usize).enumerate() {
                let pos = (((cmd[7] - 8) / 4 + row as u32) * stride
                    + (cmd[6] - 4) / 4 * block_bytes) as usize;
                got[pos..pos + line.len()].copy_from_slice(line);
            }
            total += cmd[5];
            true
        }).unwrap();
        assert_eq!(total, size);
        assert_eq!(src, got);
    }
    assert!(InlineUpload::new(12288 + 12).upload_blocks(1, 0, [1, 0, 0], [4, 4], 8, 8, 4, &[0; 8], |_| panic!()).is_err());
    assert!(InlineUpload::new(12288 + 12).upload_blocks(1, 0, [0; 3], [4, 4], 8, 8, 4, &[0; 7], |_| panic!()).is_err());
}

#[test]
fn inline_upload_obeys_device_limit_and_clears_reused_tail() {
    let n = (65_536 - 12) * 4;
    let src = vec![0xabu8; n];
    for (limit, expected) in [(65_536, 1), (usize::MAX, 1), (LEGACY_WORDS, 5)] {
        let mut upload = InlineUpload::new(limit);
        let mut packets = 0;
        let mut offset = 0;
        upload.upload_blocks(7, 0, [0; 3], [n as u32, 1], n as u32, 1, 1, &src, |cmd| {
            assert!(cmd.len() <= limit);
            assert_eq!(cmd.len(), (cmd[0] >> 16) as usize + 1);
            assert_eq!(cmd[6], offset);
            offset += cmd[9];
            packets += 1;
            true
        }).unwrap();
        assert_eq!(offset, n as u32);
        assert_eq!(packets, expected);
        upload.upload_blocks(8, 0, [0; 3], [1, 1], 1, 1, 1, &[5], |cmd| {
            assert_eq!(cmd[12], 5);
            true
        }).unwrap();
    }
    assert!(InlineUpload::new(12)
        .upload_blocks(1, 0, [0; 3], [1, 1], 1, 1, 1, &[0], |_| panic!()).is_err());
}

#[test]
fn shared_volume_separates_row_and_layer_strides() {
    let size = 32 * 32 * 32 * 4;
    assert_eq!(shared_volume(size, 0, size, [32; 3], [32; 2], 4), Some((128, 4096, size)));
    let crop = |offset, bytes| shared_volume(128, offset, bytes, [2, 2, 2], [4, 4], 4);
    assert_eq!(crop(40, 128), Some((16, 64, 88)));
    assert_eq!(crop(41, 128), None);
    assert_eq!(crop(96, 32), Some((8, 16, 32)));
    assert_eq!(crop(0, 64), None);
    assert_eq!(crop(0, 31), None);
    assert_eq!(crop(u32::MAX, 32), None);
    assert_eq!(shared_volume(128, 0, 128, [1, 1, 0], [1; 2], 4), None);
}

#[test]
fn volume_put_preserves_depth_and_skips_layer_padding() {
    let mut upload = InlineUpload::new(12288 + 12);
    for layer in [4096, 4128] {
        let mut data = vec![0xfe; 32 * layer];
        for (z, slice) in data.chunks_exact_mut(layer).enumerate() {
            slice[..4096].fill(z as u8);
        }
        let mut count = 0;
        upload.upload_volume(17, 0, [0, 0, 3], [32; 3], 128, layer as u32, 4, &data, |cmd| {
            assert_eq!(&cmd[1..12], &[17, 0, 0, 128, 4096, 0, 0, count + 3, 32, 32, 1]);
            assert_eq!(cmd.len(), 12 + 1024);
            assert!(cmd[12..].iter().all(|v| *v == count * 0x01010101));
            count += 1;
            true
        }).unwrap();
        assert_eq!(count, 32);
    }
}

#[test]
fn volume_put_validates_all_layers_before_submission() {
    let mut upload = InlineUpload::new(4096);
    for (depth, pitch, layer, len) in [(0, 4, 8, 0), (2, 4, 7, 14), (2, 4, 8, 15),
        (2, u32::MAX, 0, 1), (2, 4, u32::MAX, 16), (u32::MAX, 4, 8, 16)] {
        assert!(upload.upload_volume(1, 0, [0, 0, 1], [1, 2, depth], pitch, layer, 4,
            &vec![0; len], |_| panic!()).is_err());
    }
}

#[test]
fn small_texture_budget_preserves_large_allocation_limit() {
    let image = [2, 108, 8, 64, 64, 1, 1, 6, 0];
    assert_eq!(RESOURCE_BUDGET / resource_charge(false, &image), 65536);
    let full = [2, 108, 8, 1024, 1024, 1, 1, 10, 0];
    assert_eq!(RESOURCE_BUDGET / resource_charge(false, &full), 4096);
    assert_eq!(RESOURCE_BUDGET / resource_charge(true, &image), 682);
    let mut buffer = [0, 64, 32, 1_048_576, 1, 1, 1, 0, 0];
    assert_eq!(resource_charge(false, &buffer), FULL_CHARGE / 8);
    assert_eq!(resource_charge(true, &buffer), FULL_CHARGE);
    buffer[3] = 131_072;
    assert_eq!(resource_charge(false, &buffer), 2);
    buffer[3] = 1_048_577;
    assert_eq!(resource_charge(false, &buffer), FULL_CHARGE);
    for (field, value) in [(0, 3), (3, 1025), (4, 1025), (5, 2), (6, 6), (8, 4)] {
        let mut other = image;
        other[field] = value;
        assert_eq!(RESOURCE_BUDGET / resource_charge(false, &other), 512);
    }
    assert_eq!(500 * FULL_CHARGE + 96 * resource_charge(false, &full), RESOURCE_BUDGET);
    // A large atlas costs as much as the full-size images it replaces.
    for shared in [false, true] {
        assert_eq!(resource_charge(shared, &[2, 67, 10, 4096, 4096, 1, 1, 0, 0]), FULL_CHARGE);
        assert_eq!(resource_charge(shared, &[2, 67, 10, 8192, 8192, 1, 1, 0, 0]), 4 * FULL_CHARGE);
    }
}

#[test]
fn shared_scene_keeps_space_for_small_selection_textures() {
    // Acropolis Bay had 512 mapped resources at the first selection, including
    // 60 small buffers. Even charging all other objects at full price, the
    // next 32 KiB texture and several more should still fit.
    let texture = [2, 105, 8, 256, 256, 1, 1, 0, 0];
    let fence = [0, 64, 131072, 8, 1, 1, 1, 0, 0];
    let used = 452 * FULL_CHARGE + 60 * resource_charge(true, &fence);
    assert!(used + 20 * resource_charge(true, &texture) <= RESOURCE_BUDGET);
    assert!(used + 21 * resource_charge(true, &texture) > RESOURCE_BUDGET);
    for (field, value) in [(0, 3), (3, 513), (4, 513), (5, 2), (6, 6), (8, 4)] {
        let mut other = texture;
        other[field] = value;
        assert_eq!(resource_charge(true, &other), FULL_CHARGE);
    }
    let mut buffer = fence;
    buffer[3] = 262_145;
    assert_eq!(resource_charge(true, &buffer), FULL_CHARGE);
}

#[test]
fn shared_unref_refunds_exactly_one_small_allocation() {
    let charge = resource_charge(true, &[2, 105, 8, 256, 256, 1, 1, 0, 0]);
    let mut budget = ResourceBudget::default();
    for _ in 0..509 {
        budget.record(FULL_CHARGE);
    }
    for _ in 0..4 {
        assert!(budget.fits(charge));
        budget.record(charge);
    }
    assert_eq!(budget.used(), RESOURCE_BUDGET);
    for _ in 0..128 {
        assert!(!budget.fits(charge));
        budget.release(charge);
        assert!(budget.fits(charge));
        assert!(!budget.fits(FULL_CHARGE));
        budget.record(charge);
    }
    budget.release(FULL_CHARGE);
    assert!(budget.fits(FULL_CHARGE));
    assert_eq!(budget.used(), RESOURCE_BUDGET - FULL_CHARGE);
}

#[test]
fn shared_render_target_can_exceed_a_single_transfer() {
    const RGBA4K: u32 = 4096 * 4096 * 4;
    assert!(shared_size_fits(2, RGBA4K));
    assert!(!shared_size_fits(2, RGBA4K + 1));
    assert!(!shared_size_fits(0, RGBA4K));
    assert!(!shared_size_fits(2, u32::MAX));
    let half = RGBA4K / 2;
    assert!(shared_rows(RGBA4K, 0, RGBA4K, 4096, 4096, 4).is_none());
    assert!(shared_rows(RGBA4K, half, half, 4096, 2048, 4).is_some());
    assert!(shared_rows(RGBA4K, half + 1, half, 4096, 2048, 4).is_none());
}

#[test]
fn tiny_shared_icons_leave_descriptor_headroom() {
    let mut icon = [2, 104, 10, 16, 16, 1, 1, 0, 0];
    let cost = resource_charge(true, &icon);
    assert_eq!(cost, FULL_CHARGE / 8 * 5);
    assert!(RESOURCE_BUDGET / cost < 1024 - 200);
    icon[3] = 65;
    assert_eq!(resource_charge(true, &icon), FULL_CHARGE / 8 * 6);
    icon[3] = 16;
    icon[7] = 1;
    assert_eq!(resource_charge(true, &icon), FULL_CHARGE / 8 * 6);
}

#[test]
fn mapped_small_resources_do_not_exhaust_the_descriptor_budget() {
    let icon = [2, 104, 10, 16, 16, 1, 1, 0, 0];
    let geometry = [0, 64, 32, 4608, 1, 1, 1, 0, 0];
    assert!(small_mapping(&icon, 1024));
    assert!(small_mapping(&geometry, 4608));
    assert!(small_mapping(&[2, 105, 8, 256, 256, 1, 1, 8, 0], 43704));
    let mut budget = ResourceBudget::default();
    for _ in 0..850 {
        for _ in [&icon, &geometry] {
            let charge = mapped_charge();
            assert!(budget.fits(charge));
            budget.record(charge);
        }
    }
    assert_eq!(budget.used(), 1700 * mapped_charge());
    for bytes in [0, 1_048_577, u32::MAX] {
        assert!(!small_mapping(&icon, bytes));
    }
    for (field, value) in [(0, 3), (3, 1025), (4, 1025), (5, 2), (6, 2), (8, 4)] {
        let mut other = icon;
        other[field] = value;
        assert!(!small_mapping(&other, 1024));
    }
}

#[test]
fn clear_surface_uses_the_context_local_surface_handle() {
    // Ten words: buffers, surface object, four colours, rectangle. The
    // surface is an object of this context, so nothing is relocated.
    let packet = [10 << 16 | 62, 1, 7, 0, 0, 0, 0, 0, 0, 64, 64];
    let mut sent = packet;
    relocate(&mut sent, LEGACY_WORDS, |_| None).unwrap();
    assert_eq!(sent, packet);
    let mut short = [9 << 16 | 62, 1, 7, 0, 0, 0, 0, 0, 0, 64];
    assert!(relocate(&mut short, LEGACY_WORDS, Some).is_err());
}

#[test]
fn query_results_are_requested_from_their_own_subcontext() {
    let mut live = Queries::new();
    let create = |handle, resource| [4 << 16 | 0x901, handle, 2, 0, resource];
    let mut batch = vec![1 << 16 | 28, 0x100_0001];
    batch.extend(create(19, 141));
    batch.extend([1 << 16 | 20, 19]);
    batch.extend(create(20, 142));
    batch.extend([1 << 16 | 28, 0x100_0002]);
    batch.extend(create(19, 143));
    track_queries(&batch, &mut live);
    assert_eq!(live[&141], (0x100_0001, 19));
    assert_eq!(live[&143], (0x100_0002, 19));
    assert_eq!(query_result(0x100_0001, 19), [1 << 16 | 28, 0x100_0001, 2 << 16 | 21, 19, 0]);
    // Deleting a query leaves the one of the same number elsewhere alone.
    track_queries(&[1 << 16 | 28, 0x100_0001, 1 << 16 | 0x903, 19], &mut live);
    assert!(!live.contains_key(&141) && live.contains_key(&143));
    track_queries(&[1 << 16 | 30, 0x100_0001], &mut live);
    assert_eq!(live.keys().copied().collect::<Vec<_>>(), [143]);
}

#[test]
fn large_image_put_arrives_in_bands() {
    let put = |w: [u32; 11]| {
        let mut b = bytes(&[11 + w[10].div_ceil(4), PUT]);
        b.extend(bytes(&w));
        b
    };
    // RGBA8 atlases, and a padded one with an odd number of rows.
    for (pitch, height) in [(16384, 4096), (32768, 8192), (16640, 3001)] {
        let head = put([9, 0, pitch, 0, 0, 0, 0, 4096, height, 1, pitch * height]);
        assert!(Bands::begin(&head[..Bands::HEADER - 1]).unwrap().is_none());
        let mut bands = Bands::begin(&head).unwrap().unwrap();
        assert!(bands.next(pitch as usize).is_none());
        let (mut y, mut total) = (0, 0);
        while !bands.done() {
            let (w, size) = bands.next(usize::MAX).unwrap();
            assert_eq!((w[0], w[2], w[5], w[7], w[9]), (9, pitch, y, 4096, 1));
            assert_eq!((w[10] as usize, w[8] * pitch), (size, w[10]));
            assert!(w[8] > 1 && size <= 2 << 20);
            y += w[8];
            total += size;
        }
        assert_eq!((y, total), (height, (pitch * height) as usize));
        assert!(bands.next(usize::MAX).is_none());
    }
    // Smaller requests keep the usual path.
    assert!(Bands::begin(&put([9, 0, 16384, 0, 0, 0, 0, 4096, 2048, 1, 32 << 20])).unwrap().is_none());
    let mut other = put([9, 0, 16384, 0, 0, 0, 0, 4096, 4096, 1, 64 << 20]);
    other[4] = GET as u8;
    assert!(Bands::begin(&other).unwrap().is_none());
    // Beyond the largest image, volumes, wrong strides, single rows, short counts.
    for w in [
        [9, 0, 16384, 0, 0, 0, 0, 4096, 16385, 1, 16384 * 16385],
        [9, 0, 16385, 0, 0, 0, 0, 16385, 4097, 1, 16385 * 4097],
        [9, 0, 16384, 0, 0, 0, 0, 4096, 2048, 2, 64 << 20],
        [9, 0, 8192, 0, 0, 0, 0, 4096, 4096, 1, 64 << 20],
        [9, 0, 0, 0, 0, 0, 0, 64 << 20, 1, 1, 64 << 20],
    ] {
        assert!(Bands::begin(&put(w)).is_err());
    }
    let mut short = put([9, 0, 16384, 0, 0, 0, 0, 4096, 4096, 1, 64 << 20]);
    short[0] ^= 1;
    assert!(Bands::begin(&short).is_err());
}
