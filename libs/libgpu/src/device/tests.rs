//! Exercise the compositor's pixel gate without a driver or display.
extern crate std;

use super::{Device2d, Functions, Strip, Vertex};
use core::cell::RefCell;

// Opaque background and eight source-over samples of the 4x2 probe, rounded
// to the nearest byte. The scaled picture must repeat each sample twice per axis.
const PICTURE: [u32; 8] = [
    0xffff0000, 0xff20b040, 0xff406080, 0xff0000ff, 0xff304860, 0xffd0d8e0, 0xffcc8030, 0xff234567,
];

#[derive(Default)]
struct Driver {
    size: (u32, u32),
    reads: u32,
    fail_read: u32,
    corrupt_read: u32,
    released: std::vec::Vec<u32>,
    stops: u32,
}

// The ABI has no context argument. Keep parallel tests independent.
std::thread_local!(static DRIVER: RefCell<Driver> = RefCell::new(Driver::default()));

extern "C" fn resize(w: u32, h: u32) -> u32 {
    DRIVER.with(|d| d.borrow_mut().size = (w, h));
    1
}

extern "C" fn upload(key: u32, _: *const u8, len: u32, w: u32, h: u32) -> u32 {
    if (len, w, h) == (32, 4, 2) && matches!(key, 1 | 2) {
        key + 100 // A resource handle is distinct from its release key.
    } else {
        0
    }
}

unsafe extern "C" fn update(
    handle: u32,
    _: *const u32,
    len: u32,
    _: *const crate::Update2d,
) -> u32 {
    u32::from(handle == 101 && len == 8)
}

unsafe extern "C" fn draw(strips: *const Strip, n: u32, _: *const Vertex, vertices: u32) -> u32 {
    if n == 1 && vertices == 4 {
        return 1;
    }
    if n != 2 || vertices != 10 {
        return 0;
    }
    // SAFETY: Device2d::render passes the strip slice and its length.
    let [bottom, top] = unsafe { *strips.cast::<[Strip; 2]>() };
    u32::from(
        (bottom.texture, bottom.first, bottom.count, bottom.mode)
            == (101, 0, 4, super::super::MODE_COPY)
            && (top.texture, top.first, top.count, top.mode)
                == (102, 4, 6, super::super::MODE_OVER),
    )
}

extern "C" fn readback(dst: *mut u8, bytes: u32) -> u32 {
    DRIVER.with(|d| {
        let mut d = d.borrow_mut();
        d.reads += 1;
        let scale = match (d.size, bytes) {
            ((4, 2), 32) => 1,
            ((8, 4), 128) => 2,
            _ => return 1,
        };
        if d.fail_read == d.reads {
            return 1;
        }
        // SAFETY: Device2d::render supplies an aligned u32 buffer of this length.
        let out = unsafe { core::slice::from_raw_parts_mut(dst.cast::<u32>(), bytes as usize / 4) };
        for (y, row) in out.chunks_exact_mut(4 * scale).enumerate() {
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = PICTURE[(y / scale) * 4 + x / scale];
            }
        }
        if d.reads == 3 {
            out.fill(0xff406080);
            out[5..7].copy_from_slice(&[0xff112233, 0xff0a57b2]);
        }
        if d.reads == d.corrupt_read {
            // Damage only the last replica, leaving all top-left samples valid.
            *out.last_mut().unwrap() ^= 0x40;
        }
        0
    })
}

extern "C" fn release(key: u32) {
    DRIVER.with(|d| d.borrow_mut().released.push(key));
}

extern "C" fn stop() {
    DRIVER.with(|d| d.borrow_mut().stops += 1);
}

fn check_probe(fail_read: u32, corrupt_read: u32, independent: bool, expected: bool) {
    DRIVER.with(|d| {
        *d.borrow_mut() = Driver {
            size: (4, 2),
            fail_read,
            corrupt_read,
            ..Driver::default()
        };
    });
    let mut device = Device2d {
        api: Functions {
            stop,
            paints: None,
            draw: super::Draw::Native(draw),
            replace: if independent { Some(upload) } else { None },
            update: Some(update),
            prefer_rect: None,
            upload,
            release,
            resize,
            readback,
        },
        width: 4,
        height: 2,
        paints: 0,
    };
    assert_eq!(device.probe(), expected);
    if expected {
        assert_eq!((device.width, device.height), (4, 2));
    }
    if fail_read == 3 || corrupt_read == 3 {
        assert!(!device.supports_updates());
        if !independent {
            assert!(!device.replace(101, &PICTURE, 4, 2));
        }
    }
    drop(device);
    DRIVER.with(|d| {
        let mut d = d.borrow_mut();
        assert_eq!(d.reads, if fail_read == 0 { 3 } else { fail_read });
        d.released.sort_unstable();
        assert_eq!(d.released, [1, 2]);
        assert_eq!(d.stops, 1);
    });
}

#[test]
fn accepts_source_over_and_nearest_scaling() {
    check_probe(0, 0, false, true);
}

#[test]
fn rejects_one_wrong_source_over_pixel() {
    check_probe(0, 1, false, false);
}

#[test]
fn rejects_one_wrong_replica_after_correct_source_over() {
    check_probe(0, 2, false, false);
}

#[test]
fn failed_readback_releases_both_textures() {
    check_probe(1, 0, false, false);
    check_probe(2, 0, false, false);
    check_probe(3, 0, false, false);
}

#[test]
fn broken_rect_cannot_be_used_for_full_replacement() {
    check_probe(0, 3, false, false);
}

#[test]
fn independent_full_upload_survives_broken_rect() {
    check_probe(0, 3, true, true);
    check_probe(3, 0, true, true);
}
