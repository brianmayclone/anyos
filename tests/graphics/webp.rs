//! Host differential test. Link with the system libwebp encoder and decoder.
//! See tests/graphics/README.md. No network or image fixtures are required.
extern crate alloc;
#[allow(dead_code)]
#[path = "../../libs/libimage/src/types.rs"]
mod types;
#[path = "../../libs/libimage/src/webp.rs"]
mod webp;

extern "C" {
    fn WebPEncodeRGBA(
        src: *const u8,
        width: i32,
        height: i32,
        stride: i32,
        quality: f32,
        out: *mut *mut u8,
    ) -> usize;
    fn WebPEncodeLosslessRGBA(
        src: *const u8,
        width: i32,
        height: i32,
        stride: i32,
        out: *mut *mut u8,
    ) -> usize;
    fn WebPDecodeBGRA(src: *const u8, size: usize, w: *mut i32, h: *mut i32) -> *mut u8;
    fn WebPFree(ptr: *mut u8);
}

fn fixture(w: i32, h: i32, alpha: bool, lossless: bool) -> Vec<u8> {
    let mut rgba = Vec::new();
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&[
                (x * 13 + y) as u8,
                (x + y * 7) as u8,
                (x * y) as u8,
                if alpha { (x * 7 + y * 3) as u8 } else { 255 },
            ]);
        }
    }
    unsafe {
        let mut ptr = core::ptr::null_mut();
        let len = if lossless {
            WebPEncodeLosslessRGBA(rgba.as_ptr(), w, h, w * 4, &mut ptr)
        } else {
            WebPEncodeRGBA(rgba.as_ptr(), w, h, w * 4, 82.0, &mut ptr)
        };
        assert!(len > 0 && !ptr.is_null());
        let bytes = core::slice::from_raw_parts(ptr, len).to_vec();
        WebPFree(ptr);
        bytes
    }
}

fn compare(w: i32, h: i32, alpha: bool, lossless: bool) {
    let bytes = fixture(w, h, alpha, lossless);
    if let Some(dir) = std::env::var_os("ANYOS_WEBP_FIXTURES") {
        let name = format!("{w}x{h}-{alpha}-{lossless}.webp");
        std::fs::write(std::path::PathBuf::from(dir).join(name), &bytes).unwrap();
    }
    let meta = webp::probe(&bytes).unwrap();
    assert_eq!((meta.width, meta.height), (w as u32, h as u32));
    let mut pixels = vec![0; (w * h) as usize];
    let rc = webp::decode(&bytes, &mut pixels, &mut []);
    assert_eq!(rc, 0, "decode {w}x{h} alpha={alpha} lossless={lossless}");
    let reference = unsafe {
        let (mut width, mut height) = (0, 0);
        let ptr = WebPDecodeBGRA(bytes.as_ptr(), bytes.len(), &mut width, &mut height);
        assert!(!ptr.is_null());
        assert_eq!((width, height), (w, h));
        let result = core::slice::from_raw_parts(ptr, pixels.len() * 4).to_vec();
        WebPFree(ptr);
        result
    };
    let mut max_err = 0;
    for (index, (&pixel, ref_pixel)) in pixels.iter().zip(reference.chunks_exact(4)).enumerate() {
        let channels = pixel.to_le_bytes();
        assert_eq!(channels[3], ref_pixel[3], "alpha {w}x{h} pixel {index}");
        for c in 0..3 {
            max_err = max_err.max(channels[c].abs_diff(ref_pixel[c]));
        }
    }
    eprintln!("{w}x{h} alpha={alpha} lossless={lossless} max_channel_error={max_err}");
    assert!(max_err <= if lossless { 0 } else { 2 });
}

#[test]
fn lossy() {
    for size in [(1, 1), (3, 2), (16, 16), (73, 49), (326, 177), (1024, 601)] {
        compare(size.0, size.1, false, false);
    }
}

#[test]
fn lossless() {
    compare(73, 49, true, true);
}

#[test]
fn extended_alpha() {
    for size in [(2, 1), (15, 19), (76, 60), (327, 177)] {
        compare(size.0, size.1, true, false);
    }
}

#[test]
fn rejects_partial_frame_and_mismatched_canvas() {
    let mut bytes = fixture(73, 49, true, false);
    let mut pixels = vec![0; 73 * 49];
    assert_eq!(
        webp::decode(&bytes, &mut pixels[..72], &mut []),
        types::ERR_BUFFER_TOO_SMALL
    );
    for end in 0..bytes.len() {
        assert_ne!(webp::decode(&bytes[..end], &mut pixels, &mut []), 0);
    }
    assert_eq!(&bytes[12..16], b"VP8X");
    bytes[24] -= 1;
    assert_ne!(webp::decode(&bytes, &mut pixels, &mut []), 0);
}
