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
