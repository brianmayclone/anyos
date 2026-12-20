//! rustc --edition 2021 --test tests/graphics/gpu_surface.rs -o build/gpu_surface
extern crate alloc;

#[path = "../../kernel/src/drivers/gpu/surface.rs"]
mod surface;

#[allow(dead_code)]
#[path = "../../libs/libgl/src/types.rs"]
mod types;

mod drv_loader {
    use std::sync::Mutex;
    pub static RELEASED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    pub struct Driver {
        pub drv_destroy_vbo: Option<fn(u32)>,
    }
    fn release(id: u32) {
        RELEASED.lock().unwrap().push(id);
    }
    pub fn drv() -> Option<Driver> {
        Some(Driver {
            drv_destroy_vbo: Some(release),
        })
    }
}

#[path = "../../libs/libgl/src/buffer.rs"]
mod buffer;

#[test]
fn transfer_fits_complete_rows() {
    for (w, h) in [(1, 1), (317, 457), (800, 600), (1280, 720), (4096, 2160)] {
        let n = (w * h * 4) as usize;
        assert_eq!(surface::color_bytes(w, h, n), Some(n));
        assert_eq!(surface::color_bytes(w, h, n - 1), None);
        for stage in [65536, 524288, 2097152] {
            let (pitch, rows) = surface::stripe_layout(w, h, n, stage).unwrap();
            let mut cursor = 0;
            for y in (0..h as usize).step_by(rows) {
                let bytes = (h as usize - y).min(rows) * pitch;
                assert_eq!(y * pitch, cursor);
                assert!(bytes <= stage);
                cursor += bytes;
            }
            assert_eq!(cursor, n);
        }
    }
    assert_eq!(
        surface::stripe_layout(800, 600, 1920000, 2097152),
        Some((3200, 600))
    );
}

#[test]
fn rejects_empty_or_oversized_transfers() {
    for (w, h) in [
        (0, 8),
        (8, 0),
        (u32::MAX, u32::MAX),
        (4096, 2161),
        (16385, 1),
    ] {
        assert!(surface::stripe_layout(w, h, usize::MAX, 65536).is_none());
    }
}

#[test]
fn releases_gpu_objects_on_valid_writes_and_destruction_once() {
    let mut store = buffer::BufferStore::new();
    let mut ids = [0; 2];
    store.generate(&mut ids, true).unwrap();
    let [a, b] = ids;
    store.allocate(a, 3, Some(&[1, 2, 3]), types::GL_STATIC_DRAW, None).unwrap();
    store.get_mut(a).unwrap().gpu_res_id = 13;
    assert!(store.buffer_sub_data(a, usize::MAX, &[7]).is_err());
    assert!(store.buffer_sub_data(a, 2, &[7, 8]).is_err());
    assert_eq!(store.get(a).unwrap().gpu_res_id, 13);
    assert!(store.buffer_sub_data(a, 1, &[5]).is_ok());
    assert_eq!(store.get(a).unwrap().data[..], [1, 5, 3]);
    assert_eq!(store.get(a).unwrap().gpu_res_id, 0);
    store.get_mut(a).unwrap().gpu_res_id = 14;
    store.allocate(a, 1, Some(&[1]), types::GL_STATIC_DRAW, None).unwrap();
    store.get_mut(a).unwrap().gpu_res_id = 15;
    store.get_mut(b).unwrap().gpu_res_id = 16;
    store.delete(2, &[a, a]);
    drop(store);
    extern "C" fn upload(_: *const u8, len: u32, stride: u32) -> u32 {
        len + stride
    }
    let mut store = buffer::BufferStore::new();
    store.generate(&mut ids[..1], true).unwrap();
    store.allocate(ids[0], 128, Some(&[0; 128]), types::GL_STATIC_DRAW, None).unwrap();
    let b = store.get_mut(ids[0]).unwrap();
    assert_eq!(b.resident(false, 32, upload), 160);
    assert_eq!(b.resident(false, 16, upload), 160);
    assert_eq!(b.resident(true, 2, upload), 130);
    drop(store);
    assert_eq!(
        *drv_loader::RELEASED.lock().unwrap(),
        [13, 14, 15, 16, 160, 130]
    );
}

#[test]
fn readback_reuses_storage_only_within_the_same_owner() {
    let mut pool = surface::Readbacks::new();
    let data = vec![37; 800 * 600 * 4];
    let allocation = data.as_ptr();
    assert!(pool.put(1, data).is_none());
    assert!(pool.take(3).is_none());
    assert!(pool.put(2, vec![49; 16]).is_none());
    let saved = pool.take(1).unwrap();
    assert_eq!(saved.as_ptr(), allocation);
    assert_eq!(saved[0], 37);
    assert!(pool.take(1).is_none());
    assert!(pool.put(1, saved).is_none());
    assert_eq!(pool.put(3, vec![88]), Some(vec![49; 16]));
    assert_eq!(pool.put(3, vec![90]), Some(vec![88]));
    assert!(pool.take(2).is_none());
    assert_eq!(pool.take(3), Some(vec![90]));
    assert!(pool.take(3).is_none());
}

#[test]
fn oversized_readback_is_never_retained() {
    let mut pool = surface::Readbacks::new();
    assert!(pool.put(1, Vec::with_capacity(8 * 1024 * 1024 + 1)).is_some());
    assert!(pool.put(0, vec![1; 16]).is_some());
    assert!(pool.take(1).is_none());
    assert!(pool.take(0).is_none());
}

#[test]
fn float_textures_have_exact_byte_strides() {
    for texel in [4,8,12,16] {
        let n=512*127*texel;
        assert_eq!(surface::stripe_layout_for(512,127,texel,n,512*texel*4),Some((512*texel,4)));
        assert!(surface::stripe_layout_for(512,127,texel,n-1,512*texel*4).is_none());
        assert!(surface::stripe_layout_for(512,127,texel,n,512*texel-1).is_none());
    }
}

#[test]
fn persistent_writers_never_reuse_stale_gpu_storage() {
    use types::*;
    extern "C" fn upload(_: *const u8, _: u32, _: u32) -> u32 {
        panic!("live write mapping must use the transient path");
    }
    let mut store = buffer::BufferStore::new();
    let mut ids = [0];
    store.generate(&mut ids, true).unwrap();
    let id = ids[0];
    let write = GL_MAP_WRITE_BIT | GL_MAP_PERSISTENT_BIT;
    store.allocate(id, 32, None, GL_STATIC_DRAW, Some(write)).unwrap();
    let buf = store.get_mut(id).unwrap();
    assert_eq!(buf.map(0, 0, write), Err(GL_INVALID_OPERATION));
    assert_eq!(buf.map(usize::MAX, 1, write), Err(GL_INVALID_VALUE));
    assert_eq!(buf.map(0, 16, GL_MAP_READ_BIT), Err(GL_INVALID_OPERATION));
    assert_eq!(buf.map(0, 16, write | GL_MAP_COHERENT_BIT), Err(GL_INVALID_OPERATION));
    let p = buf.map(7, 25, write | GL_MAP_FLUSH_EXPLICIT_BIT).unwrap();
    assert_eq!((p as usize - 7) % 64, 0);
    assert_eq!(buf.resident(false, 4, upload), 0);
    assert_eq!(buf.map(0, 16, write), Err(GL_INVALID_OPERATION));
    assert!(buf.flush(24, 1).is_ok());
    assert_eq!(buf.flush(25, 1), Err(GL_INVALID_VALUE));
    assert!(!buf.busy());
}

#[test]
fn staging_fits_hd_and_preserves_fragmented_fallbacks() {
    let hd = 1920 * 1080 * 4;
    let large = surface::staging_candidates(1 << 18);
    let small = surface::staging_candidates((1 << 18) - 1);
    assert_eq!(small, &[512, 128, 16]);
    assert!(large.ends_with(small));
    assert_eq!(surface::stripe_layout(1920, 1080, hd, large[0] * 4096), Some((7680, 1080)));
    for pages in large {
        let (pitch, rows) = surface::stripe_layout(1920, 1080, hd, pages * 4096).unwrap();
        assert!(rows > 0 && pitch * rows <= pages * 4096);
    }
}
