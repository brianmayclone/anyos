//! Native guest probe for both vtest capability replies, without a Mesa client.
#![no_std]
#![no_main]
mod virpipe_pixels;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use libvirpipe::{Session, Stream};
anyos_std::entry!(main);

// Fragment headers and payloads. Buffer support is simulated for negotiation only.
struct Pipe<'a> {
    buffers: bool,
    write_limit: usize,
    input: Cell<&'a [u8]>,
    output: &'a RefCell<Vec<u8>>,
}

impl Stream for Pipe<'_> {
    fn supports_buffers(&self) -> bool {
        self.buffers
    }

    fn read(&self, out: &mut [u8]) -> i32 {
        let input = self.input.get();
        let n = input.len().min(out.len());
        out[..n].copy_from_slice(&input[..n]);
        self.input.set(&input[n..]);
        n as i32
    }

    fn write(&self, data: &[u8]) -> i32 {
        let n = data.len().min(self.write_limit);
        self.output.borrow_mut().extend_from_slice(&data[..n]);
        n as i32
    }
}

fn transact(request: &[u8], buffers: bool) -> Vec<u8> {
    exchange_bytes(request, buffers, &mut [0; 3], 13)
}

fn exchange_bytes(
    request: &[u8],
    buffers: bool,
    scratch: &mut [u8],
    write_limit: usize,
) -> Vec<u8> {
    let output = RefCell::new(Vec::new());
    let mut session = Session::new(Pipe {
        buffers,
        write_limit,
        input: Cell::new(request),
        output: &output,
    })
    .expect("isolated VirGL session");
    let mut polls = 0;
    while session.poll(scratch).expect("vtest exchange") {
        polls += 1;
        assert!(polls < 64);
    }
    drop(session);
    output.into_inner()
}

fn main() {
    let v1 = libsyscall::gpu_3d_virgl_caps().expect("legacy VirGL caps");
    let mut v2 = [0; 512];
    let n = libsyscall::gpu_3d_virgl_caps2(&mut v2);
    assert!((99..=512).contains(&n) && v2[0] == 2);
    for buffers in [false, true] {
        exchange(&v1, &v2[..n], buffers);
    }
    virpipe_pixels::check();
    virpipe_pixels::full_frame();
    anyos_std::println!(
        "VIRPIPE_CAPS_PASS raw={} sent={} legacy=77 glsl={} flags={:x}",
        n,
        n.min(344),
        v2[66],
        v2[98]
    );
}

fn exchange(v1: &[u32; 77], v2: &[u32], buffers: bool) {
    // First request both capsets without a version exchange. Then offer v2,
    // downgrade to v1 and renegotiate v2, all on the same connection.
    let mut request = Vec::new();
    for word in [4u32, 8, 0x006c67, 0, 9, 0, 1] {
        request.extend_from_slice(&word.to_le_bytes());
    }
    const OFFERS: [u32; 3] = [2, 1, 2];
    for version in OFFERS {
        for word in [1, 11, version, 0, 9, 0, 1] {
            request.extend_from_slice(&word.to_le_bytes());
        }
    }
    let bytes = transact(&request, buffers);
    let size = 2 + v2.len().min(344) + 2 + v1.len();
    assert_eq!(bytes.len(), (size + OFFERS.len() * (3 + size)) * 4);
    let words: Vec<_> = bytes
        .chunks_exact(4)
        .map(|w| u32::from_le_bytes(w.try_into().unwrap()))
        .collect();
    check_caps(&words[..size], v1, v2, false);
    for (offer, reply) in OFFERS.into_iter().zip(words[size..].chunks_exact(3 + size)) {
        let shared = buffers && offer == 2;
        assert_eq!(&reply[..3], &[1, 11, if shared { 2 } else { 0 }]);
        check_caps(&reply[3..], v1, v2, shared);
        anyos_std::println!(
            "VIRPIPE buffers={} offer={} version={} flags={:x}",
            buffers,
            offer,
            reply[2],
            reply[3 + 2 + 98]
        );
    }
}

fn check_caps(words: &[u32], v1: &[u32; 77], v2: &[u32], shared: bool) {
    let count = v2.len().min(344);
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
            // Storage requires both transport negotiation and a capable renderer.
            98 => {
                let allowed = shared && v2.get(139).is_some_and(|&level| level >= 4);
                let storage = if allowed { 0 } else { 1 << 31 };
                raw & !((1 << 14) | (1 << 17) | (1 << 26) | storage)
            }
            121 | 123 => raw.min(16384),
            172 => raw & 0x30615,
            189 => raw & 0x00ff_ffff,
            214..=342 => 0,
            _ => raw,
        };
        assert_eq!(extended[i], expected, "capset 2 word {}", i);
    }
}
