//! rustc --edition 2021 --test tests/graphics/gpu_subimages.rs -o build/gpu_subimages
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libgl/src/texture.rs"]
mod texture;
#[path = "../../libs/libgl/src/types.rs"]
mod types;
use types::*;

#[test]
fn padded_rows_and_untouched_neighbors() {
    let mut store = texture::TextureStore::new();
    let mut id = [0];
    store.gen(1, &mut id);
    store.tex_image_2d(id[0], 3, 3, GL_RGB, None);
    store.generate_mipmaps(id[0]);
    let tex = store.get_mut(id[0]).unwrap();
    let src = [1u8, 2, 3, 99, 4, 5, 6];
    unsafe {
        assert_eq!(
            tex.update_bytes(0, 1, 1, 1, 2, GL_RGB, 4, src.as_ptr().cast()),
            Ok(true)
        );
    }
    assert_eq!(tex.data, [0, 0, 0, 0, 0xff010203, 0, 0, 0xff040506, 0]);
    assert_eq!(tex.mip_count, 1);
}

#[test]
fn glyph_regions_and_rejected_updates() {
    let mut store = texture::TextureStore::new();
    let mut id = [0];
    store.gen(1, &mut id);
    store.tex_image_2d(id[0], 2, 2, GL_RGBA, None);
    let tex = store.get_mut(id[0]).unwrap();
    let src = [10u8, 20, 30, 40];
    unsafe {
        assert_eq!(
            tex.update_bytes(0, 1, 1, 1, 1, GL_RGBA, 1, src.as_ptr().cast()),
            Ok(true)
        );
        for (x, y, w, h) in [
            (-1, 1, 1, 1),
            (0, 0, -1, 1),
            (2, 1, 1, 1),
            (0, i32::MAX, 1, 1),
        ] {
            assert_eq!(
                tex.update_bytes(0, x, y, w, h, GL_RGBA, 4, core::ptr::null()),
                Err(GL_INVALID_VALUE)
            );
        }
        assert_eq!(
            tex.update_bytes(0, 0, 0, 1, 1, GL_RGBA, 4, core::ptr::null()),
            Err(GL_INVALID_VALUE)
        );
        assert_eq!(
            tex.update_bytes(0, 0, 0, 1, 1, GL_RGB, 4, core::ptr::null()),
            Err(GL_INVALID_OPERATION)
        );
        assert_eq!(
            tex.update_bytes(0, 2, 2, 0, 0, GL_RGBA, 4, core::ptr::null()),
            Ok(false)
        );
    }
    assert_eq!(tex.data, [0, 0, 0, 0x280a141e]);
}
