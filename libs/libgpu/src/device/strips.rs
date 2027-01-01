// SPDX-License-Identifier: MIT
//! Textured 2D strips on the shared SPIR-V graphics interface. The device
//! owns the shaders, program and textures until its driver shuts down.

use crate::{DrvAttrib, GpuDrv, Strip, Update2d, Vertex, MODE_COPY, MODE_OVER};

const NEAREST: u32 = 0x2600;
const CLAMP_TO_EDGE: u32 = 0x812f;
const SRC_ALPHA: u32 = 0x302;
const ONE_MINUS_SRC_ALPHA: u32 = 0x303;
const TRIANGLE_STRIP: u32 = 5;

pub(super) struct Strips {
    pub(super) drv: GpuDrv,
    program: u32,
}

impl Strips {
    pub(super) fn new(drv: GpuDrv, vertex: &[u32], fragment: &[u32]) -> Option<Self> {
        let missing = if !drv.spirv {
            Some("SPIR-V")
        } else if drv.drv_bind_sampler_v2.is_none() {
            Some("drv_bind_sampler_v2")
        } else if drv.drv_set_blend_separate.is_none() {
            Some("drv_set_blend_separate")
        } else if drv.drv_replace_rect.is_none() {
            Some("drv_replace_rect")
        } else {
            None
        };
        if let Some(_name) = missing {
            #[cfg(not(test))]
            libsyscall::serial_println!("[libgpu] 2D strips missing {}", _name);
            return None;
        }
        let shader = |stage, words: &[u32]| {
            let bytes = u32::try_from(core::mem::size_of_val(words)).unwrap_or(0);
            let id = if bytes == 0 {
                0
            } else {
                (drv.drv_create_shader)(stage, 0, words.as_ptr().cast(), bytes)
            };
            if id == 0 {
                #[cfg(not(test))]
                libsyscall::serial_println!(
                    "[libgpu] 2D strip shader stage={} bytes={} failed",
                    stage,
                    bytes
                );
            }
            (id != 0).then_some(id)
        };
        let program = (drv.drv_link_program)(shader(0, vertex)?, shader(1, fragment)?, 0);
        if program == 0 {
            #[cfg(not(test))]
            libsyscall::serial_println!("[libgpu] 2D strip program link failed");
            return None;
        }
        Some(Self { drv, program })
    }

    pub(super) fn draw(
        &self,
        width: u32,
        height: u32,
        strips: &[Strip],
        vertices: &[Vertex],
    ) -> bool {
        let d = &self.drv;
        let (Some(bind), Some(blend)) = (d.drv_bind_sampler_v2, d.drv_set_blend_separate) else {
            return false;
        };
        if width == 0
            || height == 0
            || strips.is_empty()
            || strips.iter().any(|s| {
                !matches!(s.mode, MODE_COPY | MODE_OVER)
                    || s.texture == 0
                    || s.count < 3
                    || s.first
                        .checked_add(s.count)
                        .is_none_or(|end| end as usize > vertices.len())
            })
        {
            return false;
        }

        let attrs = [0, 1].map(|location| DrvAttrib {
            location,
            components: 2,
            attr_type: 0x1406, // FLOAT
            offset: location * 8,
            normalized: 0,
        });
        (d.drv_set_viewport)(0, 0, width, height);
        (d.drv_set_depth_test)(0, 0x0207);
        (d.drv_use_program)(self.program);
        // Same opaque desktop as VirGL when no bottom layer covers the region.
        let base = 30.0 / 255.0;
        (d.drv_clear)(0x4000, base, base, base, 1.0, 1.0);
        for s in strips {
            if bind(0, s.texture, NEAREST, NEAREST, CLAMP_TO_EDGE, CLAMP_TO_EDGE) == 0 {
                return false;
            }
            // Straight RGB uses source alpha, alpha itself uses ONE.
            blend(
                (s.mode == MODE_OVER) as u32,
                SRC_ALPHA,
                ONE_MINUS_SRC_ALPHA,
                1,
                ONE_MINUS_SRC_ALPHA,
            );
            // The driver copies exactly count vertices, starting at this pointer.
            let data = &vertices[s.first as usize..(s.first + s.count) as usize];
            (d.drv_draw_arrays)(
                TRIANGLE_STRIP,
                0,
                s.count,
                data.as_ptr().cast(),
                core::mem::size_of::<Vertex>() as u32,
                attrs.as_ptr(),
                attrs.len() as u32,
            );
        }
        // Device2d publishes only after a successful readback.
        true
    }
}

/// An upload with an existing key only looks up the texture. Replace the
/// entire level through its resource handle, just like a partial update.
pub(super) fn replace(
    update: Option<crate::UpdateRect2d>,
    handle: u32,
    pixels: &[u32],
    w: u32,
    h: u32,
) -> bool {
    let rect = Update2d {
        width: w,
        height: h,
        x: 0,
        y: 0,
        w,
        h,
    };
    handle != 0
        && rect.valid(pixels.len())
        && update.is_some_and(|update| {
            // SAFETY: valid checked the complete slice and the u32 texel count.
            unsafe { update(handle, pixels.as_ptr(), pixels.len() as u32, &rect) != 0 }
        })
}
