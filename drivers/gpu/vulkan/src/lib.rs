// SPDX-License-Identifier: MIT
//! A graphics driver of libgl that draws through Vulkan. It has the functions
//! of every driver, see libs/libgpu, and takes shaders as SPIR-V. Below it is
//! whatever draws for Vulkan: a graphics card or the processor.
//!
//! libgl calls it from one thread. The first error ends the use of the device;
//! libgl notices when it wants the picture and draws by itself from then on.
#![no_std]

extern crate alloc;

mod device;
mod draw;
mod frame;
mod images;
mod memory;
mod passes;
mod regions;
pub mod place;

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;
use ash::vk;
use core::slice;
use core::sync::atomic::{AtomicBool, Ordering};
use device::{Card, Result};
use libgpu::{DrvAttrib, Update2d};

libheap::dll_allocator!(libsyscall::sbrk, libsyscall::mmap, libsyscall::munmap);

const FAILED: u32 = u32::MAX;

pub struct Gl {
    card: Card,
    mesh_memory: memory::Pool,
    image_memory: memory::Pool,
    sets: frame::Sets,
    turns: Vec<frame::Turn>,
    turn: usize,
    /// Counts turns. Things note the last one that used them.
    serial: u64,
    recording: bool,
    bound: draw::Bound,

    images: Vec<Option<images::Image>>,
    regions: Vec<regions::Region>,
    names: BTreeMap<u32, usize>,
    serials: u32,
    samplers: Vec<([u32; 4], vk::Sampler)>,
    slots: [Option<(usize, u32)>; frame::SLOTS],
    texture_sets: BTreeMap<[(u32, u32); frame::SLOTS], (vk::DescriptorPool, vk::DescriptorSet)>,

    size: (u32, u32),
    main: (usize, usize),
    shadow: Option<usize>,
    in_shadow: bool,
    target: passes::Target,
    inside: bool,
    clear: (Option<[f32; 4]>, Option<f32>),
    passes: Vec<(passes::PassKey, vk::RenderPass)>,
    frames: Vec<((u32, u32), vk::Framebuffer)>,

    shaders: Vec<Option<draw::Shader>>,
    /// Vertex and fragment shader. The first entry stands for none.
    programs: Vec<(u32, u32)>,
    program: u32,
    layouts: Vec<draw::Layout>,
    pipelines: BTreeMap<draw::PipelineKey, vk::Pipeline>,
    pipeline_layout: vk::PipelineLayout,
    pipeline_cache: vk::PipelineCache,
    modes: draw::Modes,
    viewport: [i32; 4],
    uniforms: Vec<f32>,
    uniforms_changed: bool,
    meshes: Vec<Option<draw::Mesh>>,
    free_meshes: Vec<u32>,
    failed: bool,
}

static mut STATE: Option<Gl> = None;

/// The driver while it works.
fn gl() -> Option<&'static mut Gl> {
    // SAFETY: libgl uses its driver from one thread.
    unsafe { (*&raw mut STATE).as_mut().filter(|s| !s.failed) }
}

impl Gl {
    fn open(width: u32, height: u32) -> Result<Self> {
        let card = Card::open(ONLY_CARD.load(Ordering::Relaxed))?;
        let sets = frame::Sets::new(&card)?;
        let layouts = [sets.uniform_layout, sets.texture_layout];
        let (pipeline_layout, pipeline_cache) = unsafe {
            (card.device.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&layouts), None)?,
                card.device.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None)?)
        };
        let turns = (0..frame::TURNS).map(|_| frame::Turn::new(&card)).collect::<Result<Vec<_>>>()?;
        let mut gl = Self {
            card, sets, turns, pipeline_layout, pipeline_cache,
            mesh_memory: Default::default(), image_memory: Default::default(), turn: 0, serial: 1, recording: false, bound: Default::default(),
            images: vec![], regions: vec![], names: BTreeMap::new(), serials: 0, samplers: vec![], slots: [None; frame::SLOTS], texture_sets: BTreeMap::new(),
            size: (0, 0), main: (0, 0), shadow: None, in_shadow: false, target: (None, None), inside: false, clear: (None, None),
            passes: vec![], frames: vec![], shaders: vec![], programs: vec![(0, 0)], program: 0, layouts: vec![], pipelines: BTreeMap::new(),
            modes: Default::default(), viewport: [0, 0, width as i32, height as i32],
            uniforms: vec![0.0; 4], uniforms_changed: true, meshes: vec![], free_meshes: vec![], failed: false,
        };
        gl.resize(width, height)?;
        Ok(gl)
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        if (width, height) == self.size {
            return Ok(());
        }
        self.new_target(width, height, false)
    }

    fn new_target(&mut self, width: u32, height: u32, cache: bool) -> Result<()> {
        #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
        { self.turns[0].readbacks.targets += 1; }
        let shape = |format| images::Shape { format, size: (width, height), levels: 1, layers: 0, target: true };
        let color = self.create(0, &shape(images::PICTURE))?;
        let depth = match self.create(0, &shape(images::DEPTH)) {
            Ok(depth) => depth,
            Err(why) => {
                self.release(color);
                return Err(why);
            }
        };
        let old = (self.size != (0, 0)).then_some(self.main);
        self.aim((Some(color), Some(depth)))?;
        self.main = (color, depth);
        self.size = (width, height);
        if let Some((color, depth)) = old {
            if cache {
                self.keep_region((color, depth));
                return Ok(());
            }
            self.release(color);
            self.release(depth);
        }
        Ok(())
    }

    fn close(mut self) {
        // Even after an error the device has to let go of everything.
        unsafe { let _ = self.card.device.device_wait_idle(); }
        self.target = (None, None);
        self.destroy_images();
        self.empty_all();
        // SAFETY: the device is idle and nothing uses these any more.
        unsafe {
            let d = &self.card.device;
            for pipeline in self.pipelines.values() {
                d.destroy_pipeline(*pipeline, None);
            }
            for shader in self.shaders.iter().flatten() {
                shader.destroy(d);
            }
            for (_, pass) in &self.passes {
                d.destroy_render_pass(*pass, None);
            }
            d.destroy_pipeline_cache(self.pipeline_cache, None);
            d.destroy_pipeline_layout(self.pipeline_layout, None);
        }
        for turn in &mut self.turns {
            turn.destroy(&self.card);
        }
        self.sets.destroy(&self.card);
        self.mesh_memory.destroy(&self.card);
        self.image_memory.destroy(&self.card);
        self.card.close();
    }

    /// Note an error that the caller cannot repair.
    fn check<T>(&mut self, what: &str, result: Result<T>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(why) => {
                libsyscall::serial_println!("[vulkan] {} failed: {}", what, why.as_raw());
                self.failed = true;
                None
            }
        }
    }
}

/// A texture that could not be made is no reason to give up.
fn number(result: Result<u32>) -> u32 {
    result.unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_features_v1() -> u32 {
    libgpu::SPIRV_GRAPHICS
}

static ONLY_CARD: AtomicBool = AtomicBool::new(false);

/// Whether the next start fails if the processor would do the work. Programs
/// take the driver for a card and turn on effects that only a card can draw.
#[unsafe(no_mangle)]
pub extern "C" fn drv_only_card_v1(yes: u32) {
    ONLY_CARD.store(yes != 0, Ordering::Relaxed);
}

/// The card that the open device really belongs to: 1, and its place as in
/// `AdapterInfo::bdf` at `bdf`. 0 if there is no device, if the processor draws or if
/// nobody knows, and then nothing is written. Place 0 is a valid one.
///
/// # Safety
/// `bdf` is zero or can be written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn drv_card_v1(bdf: *mut u16) -> u32 {
    let Some(place) = gl().and_then(|gl| gl.card.place) else { return 0 };
    if bdf.is_null() {
        return 0;
    }
    bdf.write(place);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_init(width: u32, height: u32) -> u32 {
    // SAFETY: as for `gl`.
    let state = unsafe { &mut *&raw mut STATE };
    if state.is_some() || width == 0 || height == 0 {
        return 0;
    }
    match Gl::open(width, height) {
        Ok(gl) => {
            *state = Some(gl);
            1
        }
        Err(why) => {
            libsyscall::serial_println!("[vulkan] no device: {}", why.as_raw());
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_deinit() {
    // SAFETY: as for `gl`.
    if let Some(gl) = unsafe { (*&raw mut STATE).take() } {
        gl.close();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_resize(width: u32, height: u32) -> u32 {
    let Some(gl) = gl().filter(|gl| width != 0 && height != 0 && !gl.in_shadow) else { return 0 };
    let done = gl.resize(width, height);
    gl.check("resize", done).is_some() as u32
}

/// Only the compositor alternates frequently between regions of different sizes.
#[unsafe(no_mangle)]
pub extern "C" fn drv_resize_2d_v1(width: u32, height: u32) -> u32 {
    let Some(gl) = gl().filter(|gl| width != 0 && height != 0 && !gl.in_shadow) else { return 0 };
    let done = gl.resize_region((width, height));
    gl.check("resize region", done).is_some() as u32
}

// Surfaces belong to the 2D part of other drivers.
#[unsafe(no_mangle)]
pub extern "C" fn drv_create_surface(_format: u32, _flags: u32, _width: u32, _height: u32) -> u32 { 0 }
#[unsafe(no_mangle)]
pub extern "C" fn drv_destroy_surface(_surface: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn drv_surface_upload(_surface: u32, _data: *const u8, _len: u32, _width: u32, _height: u32) -> u32 { FAILED }
#[unsafe(no_mangle)]
pub extern "C" fn drv_surface_download(_surface: u32, _data: *mut u8, _len: u32, _width: u32, _height: u32) -> u32 { FAILED }

#[unsafe(no_mangle)]
pub extern "C" fn drv_create_shader(_kind: u32, _version: u32, code: *const u8, len: u32) -> u32 {
    let Some(gl) = gl().filter(|_| !code.is_null() && code.cast::<u32>().is_aligned() && len % 4 == 0) else { return 0 };
    // SAFETY: libgl passes this many bytes.
    let words = unsafe { slice::from_raw_parts(code.cast::<u32>(), len as usize / 4) };
    number(gl.shader(words))
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_destroy_shader(shader: u32) {
    if let Some(gl) = gl() {
        gl.drop_shader(shader);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_link_program(vertex: u32, fragment: u32, _flags: u32) -> u32 {
    let Some(gl) = gl() else { return 0 };
    gl.programs.push((vertex, fragment));
    gl.programs.len() as u32 - 1
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_use_program(program: u32) {
    if let Some(gl) = gl() {
        gl.program = program;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_set_viewport(x: u32, y: u32, width: u32, height: u32) {
    if let Some(gl) = gl() {
        gl.viewport = [x, y, width, height].map(|v| v as i32);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_set_blend(enable: u32, from: u32, to: u32) {
    drv_set_blend_separate(enable, from, to, from, to);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_set_blend_separate(enable: u32, from: u32, to: u32, from_alpha: u32, to_alpha: u32) {
    if let Some(gl) = gl() {
        gl.modes.blend = (enable != 0).then_some([from, to, from_alpha, to_alpha]);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_set_cull_v1(faces: u32, front: u32) {
    if let Some(gl) = gl() {
        // One pipeline is enough for all that leave nothing out.
        gl.modes.cull = if faces == 0 { (0, 0) } else { (faces, front) };
    }
}

/// 0 for no test, 1 for a test that writes, 2 for one that does not.
#[unsafe(no_mangle)]
pub extern "C" fn drv_set_depth_test(enable: u32, compare: u32) {
    if let Some(gl) = gl() {
        gl.modes.depth = (enable != 0).then_some((compare & 7, enable != 2));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_clear(what: u32, r: f32, g: f32, b: f32, a: f32, depth: f32) {
    let Some(gl) = gl() else { return };
    let done = gl.clear_target((what & 0x4000 != 0).then_some([r, g, b, a]), (what & 0x100 != 0).then_some(depth));
    gl.check("clear", done);
}

/// libgl brings the uniforms of a program from slot zero on.
#[unsafe(no_mangle)]
pub extern "C" fn drv_set_uniform_f32(slot: i32, count: u32, values: *const f32) {
    let Some(gl) = gl().filter(|_| slot >= 0 && !values.is_null()) else { return };
    let first = slot as usize * 4;
    let end = first + count as usize * 4;
    if end as u64 * 4 > frame::UNIFORM_BYTES {
        return;
    }
    // SAFETY: libgl passes four numbers for each slot.
    let values = unsafe { slice::from_raw_parts(values, end - first) };
    if gl.uniforms.len() < end {
        gl.uniforms.resize(end, 0.0);
    } else if gl.uniforms[first..end].iter().zip(values).all(|(a, b)| a.to_bits() == b.to_bits()) {
        return;
    }
    gl.uniforms[first..end].copy_from_slice(values);
    gl.uniforms_changed = true;
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_set_uniform_mat4(slot: i32, values: *const f32) {
    drv_set_uniform_f32(slot, 4, values);
}

/// # Safety
/// As for `slice::from_raw_parts`, but null gives nothing.
unsafe fn given<'a, T>(data: *const T, count: usize) -> Option<&'a [T]> {
    (!data.is_null() && count != 0).then(|| unsafe { slice::from_raw_parts(data, count) })
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_draw_arrays(
    mode: u32, first: u32, count: u32, vertices: *const u8, stride: u32, attribs: *const DrvAttrib, parts: u32,
) {
    let Some(gl) = gl() else { return };
    // SAFETY: libgl passes `count` corners and `parts` attributes.
    let (data, attribs) = unsafe { (given(vertices, count as usize * stride as usize), given(attribs, parts as usize)) };
    let (Some(data), Some(attribs)) = (data, attribs) else { return };
    let done = gl.send(data, 16).and_then(|piece| gl.draw(mode, first, count, stride, attribs, (piece.buffer, piece.at)));
    gl.check("draw", done);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_draw_elements(
    mode: u32, count: u32, index_type: u32, indices: *const u8, vertices: *const u8, stride: u32, attribs: *const DrvAttrib, parts: u32,
) {
    let Some(gl) = gl() else { return };
    let size = match index_type {
        0x1401 => 1,
        0x1405 => 4,
        _ => 2usize,
    };
    // SAFETY: libgl passes `count` indices and all corners up to the largest.
    unsafe {
        let (Some(indices), Some(attribs)) = (given(indices, count as usize * size), given(attribs, parts as usize)) else { return };
        let most = indices.chunks_exact(size).map(|i| i.iter().rev().fold(0, |all, b| all << 8 | *b as usize)).max().unwrap_or(0);
        let Some(data) = given(vertices, (most + 1) * stride as usize) else { return };
        let done = gl.send(data, 16).and_then(|piece| {
            let place = (piece.buffer, piece.at);
            if mode == 2 {
                let around = gl.close_loop(indices, size as u32, count)?;
                return gl.draw_indexed(3, count + 1, stride, attribs, place, around);
            }
            let indices = gl.send_indices(indices, size as u32)?;
            gl.draw_indexed(mode, count, stride, attribs, place, indices)
        });
        gl.check("indexed draw", done);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_upload_vbo(data: *const u8, len: u32, _stride: u32) -> u32 {
    let Some(gl) = gl() else { return 0 };
    // SAFETY: libgl passes this many bytes.
    unsafe { given(data, len as usize) }.map_or(0, |data| number(gl.mesh(data, false)))
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_upload_ibo(data: *const u8, len: u32, size: u32) -> u32 {
    let Some(gl) = gl() else { return 0 };
    // SAFETY: as above.
    unsafe { given(data, len as usize) }.map_or(0, |data| number(gl.mesh(data, size == 1)))
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_destroy_vbo(mesh: u32) {
    if let Some(gl) = gl() {
        gl.drop_mesh(mesh);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_draw_vbo(mode: u32, first: u32, count: u32, mesh: u32, stride: u32, attribs: *const DrvAttrib, parts: u32) {
    let Some(gl) = gl().filter(|_| count != 0) else { return };
    // SAFETY: libgl passes this many attributes.
    let Some(attribs) = (unsafe { given(attribs, parts as usize) }) else { return };
    let Some((mesh, buffer, _)) = gl.mesh_at(mesh) else { return };
    let place = (buffer, mesh.span.at);
    let done = gl.draw(mode, first, count, stride, attribs, place);
    if done.is_err() {
        libsyscall::serial_println!("[vulkan] mesh mode={} first={} count={} stride={} program={}", mode, first, count, stride, gl.program);
    }
    gl.check("mesh", done);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_draw_indexed_vbo(
    mode: u32, count: u32, _most: u32, mesh: u32, stride: u32, indices: u32, size: u32, offset: u32, attribs: *const DrvAttrib, parts: u32,
) {
    let Some(gl) = gl().filter(|_| count != 0) else { return };
    // SAFETY: as above.
    let Some(attribs) = (unsafe { given(attribs, parts as usize) }) else { return };
    let (Some((mesh, buffer, _)), Some((order, order_buffer, map))) = (gl.mesh_at(mesh), gl.mesh_at(indices)) else { return };
    let place = (buffer, mesh.span.at);
    let (size, offset) = if order.widened { (2, offset * 2) } else { (size, offset) };
    if offset as u64 + count as u64 * size as u64 > order.span.size {
        return;
    }
    let found = draw::Indices { buffer: order_buffer, at: order.span.at + offset as u64, size };
    let done = if mode == 2 {
        // SAFETY: checked above, and the mesh is mapped.
        let data = unsafe { slice::from_raw_parts(map.add(offset as usize), count as usize * size as usize) };
        gl.close_loop(data, size, count).and_then(|around| gl.draw_indexed(3, count + 1, stride, attribs, place, around))
    } else {
        gl.draw_indexed(mode, count, stride, attribs, place, found)
    };
    gl.check("indexed mesh", done);
}

/// The picture is wanted next, which sends the commands along.
#[unsafe(no_mangle)]
pub extern "C" fn drv_flush() {}
#[unsafe(no_mangle)]
pub extern "C" fn drv_present(_surface: u32) {}

#[unsafe(no_mangle)]
pub extern "C" fn drv_finish() {
    let Some(gl) = gl() else { return };
    let done = gl.finish();
    gl.check("finish", done);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_readback(out: *mut u8, len: u32) -> u32 {
    let Some(gl) = gl().filter(|_| !out.is_null()) else { return FAILED };
    // SAFETY: libgl passes room for this many bytes.
    let done = gl.read_back(unsafe { slice::from_raw_parts_mut(out, len as usize) });
    if gl.check("picture", done).is_some() { 0 } else { FAILED }
}

/// Like `drv_readback`, but the picture stays where the device put it. It has
/// `len` bytes, all opaque, and is valid until the picture after the next one
/// or the end of the driver. Null if it failed.
#[unsafe(no_mangle)]
pub extern "C" fn drv_picture_v1(len: u32) -> *const u8 {
    let Some(gl) = gl().filter(|gl| gl.size.0 as u64 * gl.size.1 as u64 * 4 == len as u64) else { return core::ptr::null() };
    let done = gl.fetch();
    gl.check("picture", done).unwrap_or(core::ptr::null())
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_upload_texture(name: u32, data: *const u8, len: u32, width: u32, height: u32) -> u32 {
    let fits = name != 0 && len != 0 && len % 4 == 0 && u64::from(len / 4) == u64::from(width) * u64::from(height);
    let Some(gl) = gl().filter(|_| fits && !data.is_null()) else {
        libsyscall::serial_println!("[vulkan] upload rejected name={} size={}x{} bytes={} valid={} data={}",
            name, width, height, len, fits, !data.is_null());
        return 0;
    };
    // SAFETY: whole texels of libgl, which are aligned.
    let texels = unsafe { slice::from_raw_parts(data.cast::<u32>(), len as usize / 4) };
    number(gl.upload(name, (width, height), &[texels]).inspect_err(|why|
        libsyscall::serial_println!("[vulkan] upload name={} size={}x{} bytes={} result={}",
            name, width, height, len, why.as_raw())))
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_upload_mips_v1(name: u32, levels: *const *const u32, count: u32, width: u32, height: u32) -> u32 {
    if name == 0 || width == 0 || height == 0 || count == 0 || count > width.max(height).ilog2() + 1 {
        return 0;
    }
    let Some(gl) = gl() else { return 0 };
    // SAFETY: libgl passes this many levels, each half the size of the one before.
    let levels: Option<Vec<&[u32]>> = unsafe {
        given(levels, count as usize).and_then(|levels| levels.iter().enumerate()
            .map(|(i, data)| given(*data, (width >> i).max(1) as usize * (height >> i).max(1) as usize)).collect())
    };
    levels.map_or(0, |levels| number(gl.upload(name, (width, height), &levels)))
}

/// # Safety
/// `pixels` holds `len` texels and `rect` is null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn drv_write_level_v1(name: u32, level: u32, pixels: *const u32, len: u32, rect: *const Update2d) -> u32 {
    let (Some(gl), Some(pixels), Some(rect)) = (gl(), unsafe { given(pixels, len as usize) }, unsafe { rect.as_ref() }) else { return 0 };
    let done = gl.write_level(name, level, pixels, rect);
    gl.check("level", done).unwrap_or(false) as u32
}

/// # Safety
/// As above.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn drv_replace_rect_2d(resource: u32, pixels: *const u32, len: u32, rect: *const Update2d) -> u32 {
    let (Some(gl), Some(pixels), Some(rect)) = (gl(), unsafe { given(pixels, len as usize) }, unsafe { rect.as_ref() }) else { return 0 };
    let done = gl.replace(Gl::resource(resource), 0, pixels, rect);
    gl.check("part", done).unwrap_or(false) as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_stored_formats_v1() -> u32 {
    gl().map_or(0, |gl| gl.stored_formats())
}

/// # Safety
/// `size` holds three and `area` six values. `data` is null or holds `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn drv_write_stored_v1(
    name: u32, kind: u32, size: *const [u32; 3], level: u32, area: *const [u32; 6], data: *const u8, len: u32,
) -> u32 {
    let (Some(gl), Some(size), Some(area)) = (gl(), unsafe { size.as_ref() }, unsafe { area.as_ref() }) else { return 0 };
    number(gl.write_stored(name, kind, *size, level, *area, unsafe { given(data, len as usize) })
        .inspect_err(|why| libsyscall::serial_println!(
            "[vulkan] stored kind={:#x} size={}x{}x{} level={} bytes={} result={}",
            kind, size[0], size[1], size[2], level, len, why.as_raw())))
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_release_texture(name: u32) {
    let Some(gl) = gl().filter(|_| name != 0) else { return };
    let done = gl.release_name(name);
    gl.check("release", done);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_bind_sampler_view(slot: u32, resource: u32) {
    drv_bind_sampler_filtered(slot, resource, 0x2601, 0x2601);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_bind_sampler_filtered(slot: u32, resource: u32, min: u32, mag: u32) {
    drv_bind_sampler_v2(slot, resource, min, mag, 0x2901, 0x2901);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_bind_sampler_v2(slot: u32, resource: u32, min: u32, mag: u32, wrap_s: u32, wrap_t: u32) -> u32 {
    let Some(gl) = gl().filter(|_| (slot as usize) < frame::SLOTS) else { return 0 };
    let index = Gl::resource(resource);
    let Some((depth, levels)) = gl.image(index).map(|i| (i.depth(), i.levels())) else { return 0 };
    // Sampling what is being drawn has no defined result.
    if gl.target.0 == Some(index) || gl.target.1 == Some(index) {
        return 0;
    }
    let blend = !depth || gl.card.smooth_depth;
    let (min, mag) = if !blend { (0x2600, 0x2600) } else if levels > 1 { (min, mag) } else { (0x2600 | min & 1, mag) };
    let sampler = gl.sampler(min, mag, [wrap_s, wrap_t]);
    let Some(sampler) = gl.check("sampler", sampler) else { return 0 };
    gl.slots[slot as usize] = Some((index, sampler));
    1
}

/// Draw the depth seen from the light. The content of the map starts over.
#[unsafe(no_mangle)]
pub extern "C" fn drv_shadow_begin(width: u32, height: u32) -> u32 {
    let Some(gl) = gl().filter(|gl| width != 0 && height != 0 && !gl.in_shadow) else { return 0 };
    // Large maps take a processor too long, libgl then asks for a plain one.
    if gl.card.processor && width.max(height) > 1024 {
        return 0;
    }
    let done = (|| {
        let same = gl.shadow.filter(|i| gl.image(*i).is_some_and(|i| i.size == (width, height)));
        let map = match same {
            Some(map) => map,
            None => {
                let map = gl.create(0, &images::Shape { format: images::DEPTH, size: (width, height), levels: 1, layers: 0, target: true })?;
                if let Some(old) = gl.shadow.replace(map) {
                    gl.release(old);
                }
                map
            }
        };
        gl.aim((None, Some(map)))?;
        gl.clear_target(None, Some(1.0))
    })();
    if gl.check("shadow", done).is_none() {
        return 0;
    }
    gl.viewport = [0, 0, width as i32, height as i32];
    gl.in_shadow = true;
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_shadow_end() {
    let Some(gl) = gl().filter(|gl| gl.in_shadow) else { return };
    gl.in_shadow = false;
    gl.viewport = [0, 0, gl.size.0 as i32, gl.size.1 as i32];
    let done = gl.aim(gl.main());
    gl.check("shadow", done);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_shadow_bind(slot: u32) {
    let Some(map) = gl().filter(|gl| !gl.in_shadow).and_then(|gl| gl.shadow) else { return };
    drv_bind_sampler_v2(slot, map as u32 + 1, 0x2600, 0x2600, 0x812f, 0x812f);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_target_create_v1(name: u32, width: u32, height: u32, kind: u32, pixels: *const u32) -> u32 {
    let Some(gl) = gl().filter(|_| name != 0 && width != 0 && height != 0) else { return 0 };
    // SAFETY: null or the first picture of the texture.
    let pixels = unsafe { given(pixels, width as usize * height as usize) };
    number(gl.target_texture(name, (width, height), kind, pixels))
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_target_bind_v1(color: u32, depth: u32) -> u32 {
    let Some(gl) = gl().filter(|gl| !gl.in_shadow) else { return 0 };
    let find = |name: u32, wanted: bool| {
        let index = gl.names.get(&name).copied()?;
        gl.image(index).filter(|i| i.target && i.depth() == wanted).map(|_| index)
    };
    let target = if (color, depth) == (0, 0) { gl.main() } else { (find(color, false), find(depth, true)) };
    if (color != 0 && target.0.is_none()) || (depth != 0 && target.1.is_none()) {
        return 0;
    }
    let done = gl.aim(target);
    gl.check("target", done).is_some() as u32
}

#[cfg(not(feature = "host"))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
