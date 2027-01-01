//! rustc --edition 2021 --test tests/graphics/gpu_subimages.rs -o build/gpu_subimages
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libgl/src/simd.rs"]
mod simd;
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
    // The smaller level keeps its content until the program replaces it.
    assert_eq!((tex.mip_count, tex.level(1).unwrap().0), (2, &[0][..]));
}

/// The averages the first version computed, for every shape of a level.
#[test]
fn smaller_levels_are_averages() {
    for (w, h) in [(1u32, 1u32), (2, 1), (1, 5), (7, 3), (16, 16), (300, 17)] {
        let mut store = texture::TextureStore::new();
        let mut id = [0];
        store.gen(1, &mut id);
        let src: Vec<u8> = (0..w * h * 4).map(|i| (i * 37 % 251) as u8).collect();
        store.tex_image_2d(id[0], w, h, GL_RGBA, Some(&src));
        store.generate_mipmaps(id[0]);
        let tex = store.get(id[0]).unwrap();
        assert_eq!(tex.mip_count as u32, w.max(h).ilog2() + 1);
        assert!(tex.depth.is_empty());
        for level in 1..tex.mip_count {
            let (big, bw, bh) = tex.level(level - 1).unwrap();
            let (small, sw, sh) = tex.level(level).unwrap();
            assert_eq!((sw, sh), ((w >> level).max(1), (h >> level).max(1)));
            for y in 0..sh {
                for x in 0..sw {
                    let at = |x: u32, y: u32| big[(y.min(bh - 1) * bw + x.min(bw - 1)) as usize].to_be_bytes();
                    let four = [at(2 * x, 2 * y), at(2 * x + 1, 2 * y), at(2 * x, 2 * y + 1), at(2 * x + 1, 2 * y + 1)];
                    let mean: [u8; 4] = core::array::from_fn(|c| (four.iter().map(|p| p[c] as u32).sum::<u32>() / 4) as u8);
                    assert_eq!(small[(y * sw + x) as usize].to_be_bytes(), mean, "{w}x{h} {level} {x},{y}");
                }
            }
        }
    }
}

#[test]
fn own_levels_count_once_they_are_complete() {
    let mut store = texture::TextureStore::new();
    let mut id = [0];
    store.gen(1, &mut id);
    store.tex_image_2d(id[0], 8, 4, GL_RGBA, None);
    let tex = store.get_mut(id[0]).unwrap();
    tex.define_level(2, 2, 1, GL_RGBA, Some(&[9; 8]));
    assert_eq!(tex.mip_count, 1);
    tex.define_level(1, 4, 2, GL_RGB, Some(&[7; 24]));
    assert_eq!(tex.mip_count, 3);
    tex.define_level(3, 1, 1, GL_RGBA, None);
    assert_eq!(tex.mip_count, 4);
    assert_eq!(tex.level(2).unwrap().0, [0x09090909; 2]);
    let src = [1u8, 2, 3, 4];
    unsafe {
        assert_eq!(tex.update_bytes(1, 3, 1, 1, 1, GL_RGBA, 4, src.as_ptr().cast()), Ok(true));
        assert_eq!(tex.update_bytes(1, 4, 1, 1, 1, GL_RGBA, 4, src.as_ptr().cast()), Err(GL_INVALID_VALUE));
        assert_eq!(tex.update_bytes(4, 0, 0, 1, 1, GL_RGBA, 4, src.as_ptr().cast()), Err(GL_INVALID_OPERATION));
        assert_eq!(tex.update_bytes(-1, 0, 0, 1, 1, GL_RGBA, 4, src.as_ptr().cast()), Err(GL_INVALID_VALUE));
    }
    assert_eq!(tex.level(1).unwrap().0[7], 0x04010203);
    // A new base texture starts without levels.
    store.tex_image_2d(id[0], 8, 4, GL_RGBA, None);
    assert_eq!(store.get(id[0]).unwrap().mip_count, 1);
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
