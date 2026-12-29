//! Native guest probe for both vtest capability replies, without a Mesa client.
#![no_std]
#![no_main]
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use libvirpipe::{Session, Stream};
anyos_std::entry!(main);

// Feed CREATE_RENDERER, GET_CAPS2 and GET_CAPS across header boundaries.
// No shared buffers are negotiated on this stream.
struct Pipe<'a> {
    input: Cell<&'a [u8]>,
    output: &'a RefCell<Vec<u8>>,
}

impl Stream for Pipe<'_> {
    fn read(&self, out: &mut [u8]) -> i32 {
        let input = self.input.get();
        let n = input.len().min(out.len());
        out[..n].copy_from_slice(&input[..n]);
        self.input.set(&input[n..]);
        n as i32
    }

    fn write(&self, data: &[u8]) -> i32 {
        let n = data.len().min(13);
        self.output.borrow_mut().extend_from_slice(&data[..n]);
        n as i32
    }
}

fn main() {
    let v1 = libsyscall::gpu_3d_virgl_caps().expect("legacy VirGL caps");
    let mut v2 = [0; 512];
    let n = libsyscall::gpu_3d_virgl_caps2(&mut v2);
    assert!((99..=512).contains(&n) && v2[0] == 2);
    let request: Vec<_> = [4u32, 8, 0x006c67, 0, 9, 0, 1]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let output = RefCell::new(Vec::new());
    let mut session = Session::new(Pipe {
        input: Cell::new(&request),
        output: &output,
    })
    .expect("isolated VirGL session");
    let mut polls = 0;
    while session.poll(&mut [0; 3]).expect("capability exchange") {
        polls += 1;
        assert!(polls < 16);
    }
    drop(session);
    let bytes = output.into_inner();
    let count = n.min(344);
    assert_eq!(bytes.len(), (2 + count + 2 + 77) * 4);
    let words: Vec<_> = bytes
        .chunks_exact(4)
        .map(|w| u32::from_le_bytes(w.try_into().unwrap()))
        .collect();
    assert_eq!(&words[..2], &[(count * 4 + 1) as u32, 2]);
    let (extended, legacy) = words[2..].split_at(count);
    assert_eq!(&legacy[..2], &[309, 1]);
    for (i, &raw) in v1.iter().enumerate() {
        let limit = match i {
            67 => 2048,
            71 => 8,
            _ => u32::MAX,
        };
        assert_eq!(legacy[i + 2], raw.min(limit));
    }
    // Check each forwarded word, including the limits and the trailing
    // uniform block size after the unsupported video codec table.
    for (i, &raw) in v2[..count].iter().enumerate() {
        let expected = match i {
            67 | 122 => raw.min(2048),
            71 => raw.min(8),
            // No host logging, encoded transfers or shared storage.
            98 => raw & !((1 << 14) | (1 << 17) | (1 << 26) | (1 << 31)),
            121 | 123 => raw.min(16384),
            172 => raw & 0x30615,
            189 => raw & 0x00ff_ffff,
            214..=342 => 0,
            _ => raw,
        };
        assert_eq!(extended[i], expected, "capset 2 word {}", i);
    }
    anyos_std::println!(
        "VIRPIPE_CAPS_PASS raw={} sent={} legacy=77 glsl={} flags={:x}/{:x} polls={}",
        n,
        count,
        extended[66],
        v2[98],
        extended[98],
        polls
    );
}
