//! vtest v0 display transfers through an isolated guest VirGL resource.
use alloc::vec::Vec;

fn words(out: &mut Vec<u8>, values: &[u32]) {
    out.extend(values.iter().flat_map(|v| v.to_le_bytes()));
}

pub fn check() {
    const PUT: u32 = 5;
    const GET: u32 = 4;
    const WAIT: u32 = 7;
    const ID: u32 = 1;
    const FENCE: [u32; 4] = [2, WAIT, ID, 1];
    let mut request = Vec::new();
    // CREATE_RENDERER
    words(&mut request, &[4, 8, 0x006c67]);
    // CREATE a 7 by 5 RGBA8 texture with sampler, render and display bindings.
    words(&mut request, &[10, 2, ID, 2, 67, 138, 7, 5, 1, 1, 0, 0]);
    let mut pixels: Vec<u8> = (0..140).collect();
    words(
        &mut request,
        &[11 + 35, PUT, ID, 0, 28, 0, 0, 0, 0, 7, 5, 1, 140],
    );
    request.extend_from_slice(&pixels);

    // CPU readback waits first. A display read instead queues the fence last.
    words(&mut request, &FENCE);
    words(
        &mut request,
        &[11, GET, ID, 0, 28, 0, 0, 0, 0, 7, 5, 1, 140],
    );
    let mut expected = Vec::new();
    words(&mut expected, &[1, WAIT, 0]);
    expected.extend_from_slice(&pixels);

    // Patch three pixels on two rows. The fourth word is padding, not a pixel.
    words(
        &mut request,
        &[11 + 8, PUT, ID, 0, 16, 0, 2, 1, 0, 3, 2, 1, 32],
    );
    for row in 0..2 {
        let start = (row + 1) * 28 + 8;
        let patch = &mut pixels[start..start + 12];
        for byte in patch.iter_mut() {
            *byte = !*byte;
        }
        request.extend_from_slice(patch);
        request.extend_from_slice(&[0xaa; 4]);
    }
    words(
        &mut request,
        &[11, GET, ID, 0, 32, 0, 0, 0, 0, 7, 5, 1, 160],
    );
    words(&mut request, &FENCE);
    words(&mut request, &[1, 3, ID]); // UNREF
    words(&mut expected, &[1, WAIT, 0]);
    for row in pixels.chunks_exact(28) {
        expected.extend_from_slice(row);
        expected.extend_from_slice(&[0; 4]);
    }
    let reply = super::transact(&request, false);
    assert_eq!(reply.len(), expected.len());
    for (i, (&actual, &want)) in reply.iter().zip(&expected).enumerate() {
        assert_eq!(actual, want, "reply byte {}", i);
    }
    anyos_std::println!(
        "VIRPIPE_PIXELS_PASS 7x5 patch=3x2 pitches=28/32 bytes={}",
        reply.len()
    );
}

// Reuse the display reply across a pitch change at the LXE test resolution.
// A short write can split a pixel, a row or the transition to the next row.
pub fn full_frame() {
    const WIDTH: u32 = 1366;
    const HEIGHT: u32 = 850;
    const ROW: u32 = WIDTH * 4;
    const PADDED: u32 = ROW.next_multiple_of(64);
    const SIZE: u32 = ROW * HEIGHT;
    let mut request = Vec::with_capacity(SIZE as usize + 256);
    words(&mut request, &[4, 8, 0x006c67]);
    words(
        &mut request,
        &[10, 2, 1, 2, 67, 138, WIDTH, HEIGHT, 1, 1, 0, 0],
    );
    words(
        &mut request,
        &[
            11 + SIZE / 4,
            5,
            1,
            0,
            ROW,
            0,
            0,
            0,
            0,
            WIDTH,
            HEIGHT,
            1,
            SIZE,
        ],
    );
    let start = request.len();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            request.extend_from_slice(&(0xff000000 | y << 12 | x).to_le_bytes());
        }
    }
    let pitches = [ROW, PADDED, ROW];
    for pitch in pitches {
        words(
            &mut request,
            &[
                11,
                4,
                1,
                0,
                pitch,
                0,
                0,
                0,
                0,
                WIDTH,
                HEIGHT,
                1,
                pitch * HEIGHT,
            ],
        );
        words(&mut request, &[2, 7, 1, 1]);
    }
    words(&mut request, &[1, 3, 1]);
    let reply = super::exchange_bytes(&request, false, &mut [0; 16384], 4093);
    let mut bytes = reply.as_slice();
    let image = &request[start..start + SIZE as usize];
    for pitch in pitches {
        assert_eq!(&bytes[..12], &[1, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0]);
        bytes = &bytes[12..];
        for (y, expected) in image.chunks_exact(ROW as usize).enumerate() {
            let (line, rest) = bytes.split_at(pitch as usize);
            let (pixels, padding) = line.split_at(expected.len());
            assert!(pixels == expected, "pixels pitch={} row={}", pitch, y);
            assert!(padding.iter().all(|&b| b == 0), "padding row={}", y);
            bytes = rest;
        }
    }
    assert!(bytes.is_empty());
    anyos_std::println!(
        "VIRPIPE_FRAME_PASS {}x{} pitches={}/{}/{} bytes={}",
        WIDTH,
        HEIGHT,
        ROW,
        PADDED,
        ROW,
        reply.len()
    );
}
