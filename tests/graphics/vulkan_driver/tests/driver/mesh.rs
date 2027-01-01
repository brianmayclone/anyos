// SPDX-License-Identifier: MIT
use super::*;

/// A retained mesh skips the temporary vertex upload. The first draw must
/// therefore be able to set up its pipeline and uniforms on a fresh turn.
#[test]
fn retained_mesh_opens_the_first_shadow_pass() {
    let screen = Screen::new(32, 16);
    let plain = program(PLACE, COLOR);
    let show = program(PLACE, TEXTURE);
    let mut vertices = corners([-1.0, -1.0, 0.0, 1.0], -0.5);
    vertices.extend(corners([0.0, -1.0, 1.0, 1.0], 0.5));
    let bytes = std::mem::size_of_val(vertices.as_slice()) as u32;
    let mesh = drv_upload_vbo(vertices.as_ptr().cast(), bytes, 16);
    assert_ne!(mesh, 0);

    // Reuse the same mesh and map, selecting the other half on the next
    // turn. Both the new depth and the clear of the old half must arrive.
    for (first, left, right) in [(0, 64u32, 255u32), (6, 255, 191)] {
        assert_eq!(drv_shadow_begin(1024, 1024), 1);
        drv_use_program(plain);
        drv_set_depth_test(1, 1);
        uniform([1.0; 4]);
        drv_draw_vbo(TRIANGLES, first, 6, mesh, 16, attributes().as_ptr(), 1);
        drv_shadow_end();

        drv_use_program(show);
        drv_set_depth_test(0, 0);
        drv_shadow_bind(0);
        rectangle(ALL, 0.0);
        for (i, pixel) in screen.picture().into_iter().enumerate() {
            let expected = if i % 32 < 16 { left } else { right };
            let depth = pixel & 255;
            assert!(depth.abs_diff(expected) <= 1, "first={first} pixel={i} depth={depth}");
        }
    }
    drv_destroy_vbo(mesh);
}

#[test]
fn two_compressed_layers_on_a_fresh_turn() {
    let _screen = Screen::new(32, 16);
    let formats = drv_stored_formats_v1();
    for kind in [libsyscall::texture::BC7, libsyscall::texture::BC5] {
        assert_eq!(formats & kind, kind);
        let data = [0u8; 32];
        let texture = unsafe {
            drv_write_stored_v1(20, kind, &[4, 4, 2], 0, &[0, 0, 0, 4, 4, 2], data.as_ptr(), data.len() as u32)
        };
        assert_ne!(texture, 0);
        drv_release_texture(20);
    }
}
