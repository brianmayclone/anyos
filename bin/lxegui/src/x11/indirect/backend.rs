// SPDX-License-Identifier: MIT
//! The GLX decoder owns all geometry. Backends receive bounded, typed
//! slices and only the validated state needed for the fixed-function path.
use super::GL_TRIANGLES;
use alloc::{boxed::Box, string::String};
use libgpu::{Adapter, DrvAttrib, GpuDrv};

pub(crate) trait Device {
    fn resize(&self, width: u32, height: u32) -> bool;
    fn viewport(&self, x: u32, top: u32, w: u32, h: u32);
    fn depth(&self, enabled: bool);
    fn clear(&self, mask: u32, rgba: [f32; 4]);
    fn draw(
        &self,
        mode: u32,
        matrix: Option<[f32; 16]>,
        vertices: &[[f32; 8]],
        indices: Option<&[u16]>,
    ) -> Result<(), u32>;
    fn sync(&self, finish: bool);
    fn readback(&self, pixels: &mut [u32]) -> bool;
}

pub(crate) type Driver = (Box<dyn Device>, String);

pub(super) fn probe((device, _): &Driver) -> bool {
    device.clear(0x4000, [1., 0., 0., 1.]);
    let mut pixels = [0; 16];
    device.readback(&mut pixels) && pixels == [0xffff0000; 16]
}

const VS: &[u8] = b"VERT
DCL IN[0..1]
DCL OUT[0], POSITION
DCL OUT[1], GENERIC[0]
DCL CONST[0][0..3]
DCL TEMP[0]
MUL TEMP[0], CONST[0][0], IN[0].xxxx
MAD TEMP[0], CONST[0][1], IN[0].yyyy, TEMP[0]
MAD TEMP[0], CONST[0][2], IN[0].zzzz, TEMP[0]
MAD OUT[0], CONST[0][3], IN[0].wwww, TEMP[0]
MOV OUT[1], IN[1]
END
";
const FS: &[u8] = b"FRAG
DCL IN[0], GENERIC[0], PERSPECTIVE
DCL OUT[0], COLOR
MOV OUT[0], IN[0]
END
";

struct Hardware(GpuDrv);

impl Drop for Hardware {
    fn drop(&mut self) {
        (self.0.drv_deinit)();
    }
}

pub(super) fn hardware() -> Option<Driver> {
    let adapter = Adapter::detect();
    if !adapter.isolated {
        return None;
    }
    let g = adapter.graphics()?;
    if (g.drv_init)(4, 4) == 0 {
        return None;
    }
    let device = Hardware(g);
    let g = &device.0;
    let vs = (g.drv_create_shader)(0, 0, VS.as_ptr(), VS.len() as u32);
    let fs = (g.drv_create_shader)(1, 0, FS.as_ptr(), FS.len() as u32);
    if vs == 0 || fs == 0 {
        return None;
    }
    let program = (g.drv_link_program)(vs, fs, 0);
    if program == 0 {
        return None;
    }
    (g.drv_use_program)(program);
    (g.drv_set_depth_test)(0, 0x201);
    (g.drv_set_blend)(0, 1, 0);
    Some((
        Box::new(device),
        alloc::format!("anyOS {} indirect GLX", adapter.name()),
    ))
}

impl Device for Hardware {
    fn resize(&self, width: u32, height: u32) -> bool {
        self.0.drv_resize.is_some_and(|f| f(width, height) != 0)
    }
    fn viewport(&self, x: u32, top: u32, w: u32, h: u32) {
        (self.0.drv_set_viewport)(x, top, w, h);
    }
    fn depth(&self, enabled: bool) {
        (self.0.drv_set_depth_test)(u32::from(enabled), 0x201);
    }
    fn clear(&self, mask: u32, [r, g, b, a]: [f32; 4]) {
        (self.0.drv_clear)(mask, r, g, b, a, 1.);
    }
    fn sync(&self, finish: bool) {
        if finish {
            (self.0.drv_finish)()
        } else {
            (self.0.drv_flush)()
        }
    }
    fn readback(&self, pixels: &mut [u32]) -> bool {
        self.0
            .drv_readback
            .is_some_and(|f| f(pixels.as_mut_ptr().cast(), (pixels.len() * 4) as u32) == 0)
    }
    fn draw(
        &self,
        mode: u32,
        matrix: Option<[f32; 16]>,
        vertices: &[[f32; 8]],
        indices: Option<&[u16]>,
    ) -> Result<(), u32> {
        if let Some(matrix) = matrix {
            (self.0.drv_set_uniform_mat4)(0, matrix.as_ptr());
        }
        let attrs = [0, 1].map(|i| DrvAttrib {
            location: i,
            components: 4,
            attr_type: 0x1406,
            offset: i * 16,
            normalized: 0,
        });
        if let Some(indices) = indices {
            (self.0.drv_draw_elements)(
                GL_TRIANGLES,
                indices.len() as u32,
                0x1403,
                indices.as_ptr().cast(),
                vertices.as_ptr().cast(),
                32,
                attrs.as_ptr(),
                2,
            );
        } else {
            (self.0.drv_draw_arrays)(
                mode,
                0,
                vertices.len() as u32,
                vertices.as_ptr().cast(),
                32,
                attrs.as_ptr(),
                2,
            );
        }
        Ok(())
    }
}
