//! GPU driver loader — dynamically loads a `.drv` shared library based on
//! the active GPU type reported by the kernel.
//!
//! At device initialization, queries the kernel for the GPU driver type name
//! (e.g. "svga3d", "virgl") and loads `/System/Drivers/gpu/{name}.drv` via `dll_load`.
//! All `drv_*` symbols are resolved via ELF hash lookup and stored as function pointers.
//!
//! This module embeds a minimal ELF dynamic linker (symbol resolution only)
//! to avoid depending on the `dynlink` crate which pulls in `anyos_std`.

#![no_std]

mod abi;
pub mod adapters;
pub use abi::*;
use core::mem::transmute_copy;

// ── Inline ELF64 structures ──────────────────────────────────────────────

#[repr(C)]
struct Elf64Ehdr {
    e_ident: [u8; 16],
    e_type: u16,
    _e_machine: u16,
    _e_version: u32,
    _e_entry: u64,
    e_phoff: u64,
    _e_shoff: u64,
    _e_flags: u32,
    _e_ehsize: u16,
    _e_phentsize: u16,
    e_phnum: u16,
    _e_shentsize: u16,
    _e_shnum: u16,
    _e_shstrndx: u16,
}

#[repr(C)]
struct Elf64Phdr {
    p_type: u32,
    _p_flags: u32,
    _p_offset: u64,
    p_vaddr: u64,
    _p_paddr: u64,
    _p_filesz: u64,
    _p_memsz: u64,
    _p_align: u64,
}

#[repr(C)]
struct Elf64Dyn {
    d_tag: i64,
    d_val: u64,
}

#[repr(C)]
struct Elf64Sym {
    st_name: u32,
    _st_info: u8,
    _st_other: u8,
    _st_shndx: u16,
    st_value: u64,
    _st_size: u64,
}

// ── Minimal dynamic linker ───────────────────────────────────────────────

/// Handle to a loaded shared library (ELF symbol lookup state).
#[derive(Clone, Copy)]
struct DlHandle {
    _base: u64,
    symtab: *const Elf64Sym,
    strtab: *const u8,
    buckets: *const u32,
    chains: *const u32,
    nbuckets: u32,
}

unsafe impl Send for DlHandle {}
unsafe impl Sync for DlHandle {}

/// Load a shared library by path using SYS_DLL_LOAD and parse its ELF tables.
fn dl_open(path: &str) -> Option<DlHandle> {
    let base = libsyscall::dll_load(path.as_bytes());
    if base == 0 {
        return None;
    }

    let ehdr = unsafe { &*(base as *const Elf64Ehdr) };

    // Validate ELF magic
    if ehdr.e_ident[0] != 0x7F
        || ehdr.e_ident[1] != b'E'
        || ehdr.e_ident[2] != b'L'
        || ehdr.e_ident[3] != b'F'
    {
        return None;
    }
    if ehdr.e_ident[4] != 2 {
        return None;
    } // ELF64
    if ehdr.e_type != 3 {
        return None;
    } // ET_DYN

    let phdr_base = (base + ehdr.e_phoff) as *const Elf64Phdr;
    let mut dynamic_va: u64 = 0;
    let mut link_base: u64 = u64::MAX;

    for i in 0..ehdr.e_phnum as usize {
        let ph = unsafe { &*phdr_base.add(i) };
        if ph.p_type == 1 && ph.p_vaddr < link_base {
            // PT_LOAD
            link_base = ph.p_vaddr;
        }
        if ph.p_type == 2 {
            // PT_DYNAMIC
            dynamic_va = ph.p_vaddr;
        }
    }
    if dynamic_va == 0 {
        return None;
    }

    let load_bias = if link_base != u64::MAX {
        base - link_base
    } else {
        0
    };
    dynamic_va += load_bias;

    let mut symtab_va: u64 = 0;
    let mut strtab_va: u64 = 0;
    let mut hash_va: u64 = 0;

    let dyn_ptr = dynamic_va as *const Elf64Dyn;
    for i in 0..128 {
        let d = unsafe { &*dyn_ptr.add(i) };
        match d.d_tag {
            6 => symtab_va = d.d_val, // DT_SYMTAB
            5 => strtab_va = d.d_val, // DT_STRTAB
            4 => hash_va = d.d_val,   // DT_HASH
            0 => break,               // DT_NULL
            _ => {}
        }
    }
    if symtab_va == 0 || strtab_va == 0 || hash_va == 0 {
        return None;
    }

    let hash_ptr = hash_va as *const u32;
    let nbuckets = unsafe { *hash_ptr };
    let buckets = unsafe { hash_ptr.add(2) };
    let chains = unsafe { buckets.add(nbuckets as usize) };

    Some(DlHandle {
        _base: base,
        symtab: symtab_va as *const Elf64Sym,
        strtab: strtab_va as *const u8,
        buckets,
        chains,
        nbuckets,
    })
}

/// Look up a symbol by name using ELF hash table.
fn dl_sym(handle: &DlHandle, name: &str) -> Option<*const ()> {
    let h = elf_hash(name.as_bytes());
    let bucket_idx = h % handle.nbuckets;
    let mut idx = unsafe { *handle.buckets.add(bucket_idx as usize) };

    while idx != 0 {
        let sym = unsafe { &*handle.symtab.add(idx as usize) };
        if sym.st_value != 0 {
            if unsafe { cstr_eq(handle.strtab.add(sym.st_name as usize), name.as_bytes()) } {
                return Some(sym.st_value as *const ());
            }
        }
        idx = unsafe { *handle.chains.add(idx as usize) };
    }
    None
}

fn elf_hash(name: &[u8]) -> u32 {
    let mut h: u32 = 0;
    for &b in name {
        h = (h << 4).wrapping_add(b as u32);
        let g = h & 0xF000_0000;
        if g != 0 {
            h ^= g >> 24;
        }
        h &= !g;
    }
    h
}

unsafe fn cstr_eq(cstr: *const u8, name: &[u8]) -> bool {
    for (i, &b) in name.iter().enumerate() {
        if unsafe { *cstr.add(i) } != b {
            return false;
        }
    }
    unsafe { *cstr.add(name.len()) == 0 }
}

/// A library that stays loaded until the process ends, for drivers, which do
/// without `anyos_std`.
pub struct Library(DlHandle);

impl Library {
    pub fn open(path: &str) -> Option<Self> {
        dl_open(path).map(Self)
    }

    /// # Safety
    /// `T` is the pointer type of the function with this name.
    pub unsafe fn symbol<T>(&self, name: &str) -> Option<T> {
        unsafe { resolve(&self.0, name) }
    }
}

// ── GPU driver interface ─────────────────────────────────────────────────

/// Vertex attribute descriptor passed to drv_draw_arrays / drv_draw_elements.
#[repr(C)]
pub struct DrvAttrib {
    pub location: u32,
    pub components: u32,
    pub attr_type: u32,
    pub offset: u32,
    pub normalized: u32,
}

/// Resolved function pointers from a loaded `.drv` shared library.
pub struct GpuDrv {
    _handle: DlHandle,
    /// `drv_create_shader` takes SPIR-V instead of TGSI.
    pub spirv: bool,

    // Lifecycle
    pub drv_init: extern "C" fn(u32, u32) -> u32,
    pub drv_deinit: extern "C" fn(),

    // Resources
    pub drv_create_surface: extern "C" fn(u32, u32, u32, u32) -> u32,
    pub drv_destroy_surface: extern "C" fn(u32),
    pub drv_surface_upload: extern "C" fn(u32, *const u8, u32, u32, u32) -> u32,
    pub drv_surface_download: extern "C" fn(u32, *mut u8, u32, u32, u32) -> u32,

    // Shaders
    pub drv_create_shader: extern "C" fn(u32, u32, *const u8, u32) -> u32,
    pub drv_destroy_shader: extern "C" fn(u32),
    pub drv_link_program: extern "C" fn(u32, u32, u32) -> u32,
    pub drv_use_program: extern "C" fn(u32),

    // State
    pub drv_set_viewport: extern "C" fn(u32, u32, u32, u32),
    pub drv_set_blend: extern "C" fn(u32, u32, u32),
    /// Enabled and four GLES blend factors for separate RGB/alpha blending.
    pub drv_set_blend_separate: Option<extern "C" fn(u32, u32, u32, u32, u32)>,
    /// Which faces to leave out, GL_FRONT, GL_BACK, both or 0 for none, and
    /// the direction of a front face. Drivers without it draw all of them.
    pub drv_set_cull_v1: Option<extern "C" fn(u32, u32)>,
    pub drv_set_depth_test: extern "C" fn(u32, u32),
    pub drv_clear: extern "C" fn(u32, f32, f32, f32, f32, f32),

    // Uniforms
    pub drv_set_uniform_f32: extern "C" fn(i32, u32, *const f32),
    pub drv_set_uniform_mat4: extern "C" fn(i32, *const f32),

    // Draw
    pub drv_draw_arrays: extern "C" fn(u32, u32, u32, *const u8, u32, *const DrvAttrib, u32),
    pub drv_draw_elements:
        extern "C" fn(u32, u32, u32, *const u8, *const u8, u32, *const DrvAttrib, u32),

    // Sync & Present
    pub drv_flush: extern "C" fn(),
    pub drv_finish: extern "C" fn(),
    pub drv_present: extern "C" fn(u32),

    // Readback (optional — NULL if not supported)
    pub drv_readback: Option<extern "C" fn(*mut u8, u32) -> u32>,

    /// The finished, opaque picture of so many bytes without a copy, valid
    /// until the next one is done. Null if it failed.
    pub drv_picture_v1: Option<extern "C" fn(u32) -> *const u8>,

    // Resize render target (optional — NULL if not supported)
    pub drv_resize: Option<extern "C" fn(u32, u32) -> u32>,

    // Texture upload: (gl_tex_id, data_ptr, byte_len, width, height) -> virgl_res_id
    // Returns 0 on failure. Caches by gl_tex_id (subsequent calls return cached id).
    pub drv_upload_texture: Option<extern "C" fn(u32, *const u8, u32, u32, u32) -> u32>,

    // Sampler view bind: (slot, virgl_res_id) — binds texture resource to FS SAMP[slot]
    pub drv_bind_sampler_view: Option<extern "C" fn(u32, u32)>,
    pub drv_bind_sampler_filtered: Option<extern "C" fn(u32, u32, u32, u32)>,
    pub drv_release_texture: Option<extern "C" fn(u32)>,

    // Persistent VBO: upload once, draw many times
    // drv_upload_vbo(data_ptr, data_len, stride) → gpu_res_id (0 on failure)
    pub drv_upload_vbo: Option<extern "C" fn(*const u8, u32, u32) -> u32>,
    // drv_draw_vbo(mode, first, count, gpu_res_id, stride, attribs, num_attribs)
    pub drv_draw_vbo: Option<extern "C" fn(u32, u32, u32, u32, u32, *const DrvAttrib, u32)>,
    // Optional resident index stream for drivers supporting indexed draws.
    pub drv_upload_ibo: Option<extern "C" fn(*const u8, u32, u32) -> u32>,
    pub drv_draw_indexed_vbo:
        Option<extern "C" fn(u32, u32, u32, u32, u32, u32, u32, u32, *const DrvAttrib, u32)>,
    // drv_destroy_vbo(gpu_res_id)
    pub drv_destroy_vbo: Option<extern "C" fn(u32)>,

    // Shadow mapping (GL_OES_depth_texture / ES 2.0 FBO)
    pub drv_shadow_begin: Option<extern "C" fn(u32, u32) -> u32>,
    pub drv_shadow_end: Option<extern "C" fn()>,
    pub drv_shadow_bind: Option<extern "C" fn(u32)>,

    // Textures as render targets (optional). Kinds: 0 RGBA8, 1 RGBA16F,
    // 2 depth. create(texture, width, height, kind, first pixels or null)
    // -> resource
    pub drv_target_create: Option<extern "C" fn(u32, u32, u32, u32, *const u32) -> u32>,
    /// Replace a rectangle of a texture and keep the pixels around it.
    pub drv_replace_rect: Option<abi::UpdateRect2d>,
    /// bind(color texture, depth texture) -> 1. Zeros select the main target.
    pub drv_target_bind: Option<extern "C" fn(u32, u32) -> u32>,
    /// upload(texture, level pointers, levels, width, height) -> resource
    pub drv_upload_mips: Option<extern "C" fn(u32, *const *const u32, u32, u32, u32) -> u32>,
    /// write(texture, level, whole level, texels, rectangle) -> 1, 0 if the
    /// texture has to be uploaded again
    pub drv_write_level: Option<unsafe extern "C" fn(u32, u32, *const u32, u32, *const Update2d) -> u32>,
    /// The set of formats for `drv_write_stored`, see `libsyscall::texture`
    pub drv_stored_formats: Option<extern "C" fn() -> u32>,
    /// write(texture, format, size, level, area, data, bytes) -> resource
    pub drv_write_stored: Option<unsafe extern "C" fn(
        u32, u32, *const [u32; 3], u32, *const [u32; 6], *const u8, u32) -> u32>,
    /// bind(slot, resource, min, mag, wrap s, wrap t) -> 1, with GL enums
    pub drv_bind_sampler_v2: Option<extern "C" fn(u32, u32, u32, u32, u32, u32) -> u32>,
}

/// Resolve a single symbol from a DlHandle, returning None on failure.
unsafe fn resolve<T>(handle: &DlHandle, name: &str) -> Option<T> {
    let ptr = dl_sym(handle, name)?;
    Some(transmute_copy::<*const (), T>(&ptr))
}

/// Do not start a system compositor on a shared application context.
pub fn isolated_contexts() -> bool {
    libsyscall::gpu_3d_isolated()
}

/// Capabilities describe existing callable interfaces, not the PCI device's
/// marketing features. Initialization and readback can still fail at runtime.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Capabilities {
    pub composition: bool,
    pub graphics: bool,
    pub matmul_f32: bool,
    pub triangle_query: bool,
    pub compute_shaders: bool,
    pub opencl: bool,
    pub hardware_ray_tracing: bool,
    pub shader_path_tracing: bool,
}

impl Capabilities {
    pub fn software() -> Self {
        // Match libgl's actual software rasterizer requirements.
        #[cfg(target_arch = "x86_64")]
        let graphics = {
            const MASK: u32 = 1 | (1 << 9) | (1 << 19) | (1 << 20);
            // SAFETY: x86-64 guarantees CPUID and basic feature leaf 1.
            // Older Rust toolchains declare this intrinsic unsafe.
            #[allow(unused_unsafe)]
            let flags = unsafe { core::arch::x86_64::__cpuid(1) }.ecx;
            flags & MASK == MASK
        };
        #[cfg(not(target_arch = "x86_64"))]
        let graphics = cfg!(target_arch = "aarch64");
        Self {
            composition: true,
            graphics,
            matmul_f32: true,
            triangle_query: true,
            ..Self::default()
        }
    }
}

/// A probe is side-effect free with respect to the device context. Keep the
/// kernel-reported name even for framebuffer-only adapters with no .drv.
pub struct Adapter {
    name: [u8; 32],
    driver: Option<DlHandle>,
    features: u32,
    pub isolated: bool,
}

impl Adapter {
    pub fn detect() -> Self {
        let mut name = [0; 32];
        let len = libsyscall::gpu_query_type(&mut name) as usize;
        let isolated = isolated_contexts();
        if len == 0
            || len >= name.len()
            || !name[..len]
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || matches!(*c, b'_' | b'-'))
        {
            name = [0; 32];
        }
        let mut adapter = Self {
            name,
            driver: None,
            features: 0,
            isolated,
        };
        let kind = adapter.name();
        // An unaccelerated firmware framebuffer exposes neither isolated
        // composition nor a shader transport. Avoid probing a nonexistent
        // .drv from every process just because a PCI backend has a name.
        if kind != "none" && (isolated || libsyscall::gpu_3d_has_hw()) {
            if let Some(handle) = open_plugin(kind) {
                let features =
                    unsafe { resolve::<extern "C" fn() -> u32>(&handle, "drv_features_v1") };
                adapter.features = features.map_or(0, |f| f());
                adapter.driver = Some(handle);
            }
        }
        adapter
    }

    pub fn name(&self) -> &str {
        let end = self
            .name
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.name.len());
        if end == 0 {
            return "none";
        }
        core::str::from_utf8(&self.name[..end]).unwrap_or("none")
    }

    /// The kernel identifier also names firmware-only devices. A loaded
    /// plugin must still pass the independent feature and output checks.
    pub fn plugin_loaded(&self) -> bool {
        self.driver.is_some()
    }

    pub fn capabilities(&self) -> Capabilities {
        // Do not infer compute, OpenCL or RT support from a 3D context.
        // compute::Support queries operation-specific kernel capabilities.
        Capabilities {
            composition: self.composition().is_some(),
            graphics: self.graphics().is_some(),
            shader_path_tracing: self.path_shader().is_some() && self.graphics().is_some(),
            ..Capabilities::default()
        }
    }

    fn path_shader(&self) -> Option<DrawPaths> {
        if !self.isolated || self.features & SHADER_PATHS_V1 == 0 {
            return None;
        }
        unsafe { resolve(self.driver.as_ref()?, "drv_trace_paths_v1") }
    }

    pub fn graphics(&self) -> Option<GpuDrv> {
        if self.features & TGSI_GRAPHICS == 0 || !libsyscall::gpu_3d_has_hw() {
            return None;
        }
        let driver = resolve_graphics(self.driver?)?;
        driver.drv_readback?;
        driver.drv_resize?;
        driver.drv_upload_texture?;
        driver.drv_release_texture?;
        driver.drv_bind_sampler_view?;
        Some(driver)
    }
}

/// Resolve the application 3D interface. A 2D-only plugin need not provide
/// any shader symbols and can still be selected by Device2d.
pub fn load() -> Option<GpuDrv> {
    Adapter::detect().graphics()
}

/// The driver that draws through Vulkan, on a graphics card unless the user
/// wants something else, see docs/graphics-api.md. It may still find no
/// device when it starts.
pub fn load_vulkan() -> Option<GpuDrv> {
    match chosen().trim_ascii() {
        b"vulkan" => open_vulkan(false),
        b"card" | b"" if card_with_vulkan() => open_vulkan(true),
        _ => None,
    }
}

/// Starts the graphics service only if it finds a card.
pub fn card_with_vulkan() -> bool {
    use libsyscall::vulkan::{CAPS, ONLY_A_CARD};
    let mut caps = [0u8; 256];
    libsyscall::gpu_vulkan(CAPS, 0, caps.as_mut_ptr() as u64, caps.len() as u64, ONLY_A_CARD) != 0
}

/// Changes on every registration. Zero on older kernels and virtual cards.
pub fn card_generation() -> u64 {
    use libsyscall::vulkan::{CAPS, CARD_GENERATION};
    libsyscall::gpu_vulkan(CAPS, 0, 0, 0, CARD_GENERATION)
}

/// The way that the user wants. Apps do not get the environment of a
/// terminal, so a file can say it for all programs.
fn chosen() -> [u8; 16] {
    let mut choice = [b' '; 16];
    let length = libsyscall::getenv(b"ANYOS_GL", &mut choice);
    if length == u32::MAX {
        choice = [b' '; 16];
        let file = libsyscall::open("/System/etc/gl.conf", 0);
        if file != u32::MAX {
            libsyscall::read(file, &mut choice);
            libsyscall::close(file);
        }
    } else if let Some(rest) = choice.get_mut(length as usize..) {
        rest.fill(b' ');
    }
    choice
}

/// `card`: only if a graphics card does the work, not the processor.
fn open_vulkan(card: bool) -> Option<GpuDrv> {
    let handle = open_plugin("vulkan")?;
    let features = unsafe { resolve::<extern "C" fn() -> u32>(&handle, "drv_features_v1") }?();
    if features & SPIRV_GRAPHICS == 0 {
        return None;
    }
    unsafe { resolve::<extern "C" fn(u32)>(&handle, "drv_only_card_v1") }?(card as u32);
    let mut driver = resolve_graphics(handle)?;
    driver.spirv = true;
    Some(driver)
}

fn open_plugin(type_name: &str) -> Option<DlHandle> {
    // Build driver path: "/System/Drivers/gpu/{type_name}.drv"
    let mut path_buf = [0u8; 80];
    let prefix = b"/System/Drivers/gpu/";
    let suffix = b".drv";
    let total_len = prefix.len() + type_name.len() + suffix.len();
    if total_len >= path_buf.len() {
        return None;
    }
    path_buf[..prefix.len()].copy_from_slice(prefix);
    path_buf[prefix.len()..prefix.len() + type_name.len()].copy_from_slice(type_name.as_bytes());
    path_buf[prefix.len() + type_name.len()..total_len].copy_from_slice(suffix);
    let path = core::str::from_utf8(&path_buf[..total_len]).unwrap_or("");

    dl_open(path)
}

fn resolve_graphics(handle: DlHandle) -> Option<GpuDrv> {
    // Resolve all drv_* symbols
    unsafe {
        let drv = GpuDrv {
            drv_init: resolve(&handle, "drv_init")?,
            drv_deinit: resolve(&handle, "drv_deinit")?,
            drv_create_surface: resolve(&handle, "drv_create_surface")?,
            drv_destroy_surface: resolve(&handle, "drv_destroy_surface")?,
            drv_surface_upload: resolve(&handle, "drv_surface_upload")?,
            drv_surface_download: resolve(&handle, "drv_surface_download")?,
            drv_create_shader: resolve(&handle, "drv_create_shader")?,
            drv_destroy_shader: resolve(&handle, "drv_destroy_shader")?,
            drv_link_program: resolve(&handle, "drv_link_program")?,
            drv_use_program: resolve(&handle, "drv_use_program")?,
            drv_set_viewport: resolve(&handle, "drv_set_viewport")?,
            drv_set_blend: resolve(&handle, "drv_set_blend")?,
            drv_set_blend_separate: resolve(&handle, "drv_set_blend_separate"),
            drv_set_cull_v1: resolve(&handle, "drv_set_cull_v1"),
            drv_set_depth_test: resolve(&handle, "drv_set_depth_test")?,
            drv_clear: resolve(&handle, "drv_clear")?,
            drv_set_uniform_f32: resolve(&handle, "drv_set_uniform_f32")?,
            drv_set_uniform_mat4: resolve(&handle, "drv_set_uniform_mat4")?,
            drv_draw_arrays: resolve(&handle, "drv_draw_arrays")?,
            drv_draw_elements: resolve(&handle, "drv_draw_elements")?,
            drv_flush: resolve(&handle, "drv_flush")?,
            drv_finish: resolve(&handle, "drv_finish")?,
            drv_present: resolve(&handle, "drv_present")?,
            drv_readback: resolve(&handle, "drv_readback"),
            drv_picture_v1: resolve(&handle, "drv_picture_v1"),
            drv_resize: resolve(&handle, "drv_resize"),
            drv_upload_texture: resolve(&handle, "drv_upload_texture"),
            drv_bind_sampler_view: resolve(&handle, "drv_bind_sampler_view"),
            drv_bind_sampler_filtered: resolve(&handle, "drv_bind_sampler_filtered"),
            drv_release_texture: resolve(&handle, "drv_release_texture"),
            drv_upload_vbo: resolve(&handle, "drv_upload_vbo"),
            drv_draw_vbo: resolve(&handle, "drv_draw_vbo"),
            drv_destroy_vbo: resolve(&handle, "drv_destroy_vbo"),
            drv_upload_ibo: resolve(&handle, "drv_upload_ibo"),
            drv_draw_indexed_vbo: resolve(&handle, "drv_draw_indexed_vbo"),
            drv_shadow_begin: resolve(&handle, "drv_shadow_begin"),
            drv_shadow_end: resolve(&handle, "drv_shadow_end"),
            drv_shadow_bind: resolve(&handle, "drv_shadow_bind"),
            drv_target_create: resolve(&handle, "drv_target_create_v1"),
            drv_replace_rect: resolve(&handle, "drv_replace_rect_2d"),
            drv_target_bind: resolve(&handle, "drv_target_bind_v1"),
            drv_upload_mips: resolve(&handle, "drv_upload_mips_v1"),
            drv_write_level: resolve(&handle, "drv_write_level_v1"),
            drv_stored_formats: resolve(&handle, "drv_stored_formats_v1"),
            drv_write_stored: resolve(&handle, "drv_write_stored_v1"),
            drv_bind_sampler_v2: resolve(&handle, "drv_bind_sampler_v2"),
            _handle: handle,
            spirv: false,
        };

        Some(drv)
    }
}

mod device;
pub use device::{CompositionTarget, Device2d};
pub mod compute;
pub mod cpu;
pub mod rays;

/// Native Venus diagnostics. The process has no access to the renderer
/// aperture, host handles or command packets.
pub mod venus {
    pub use libsyscall::{
        gpu_venus_devices as devices, gpu_venus_instance_version as instance_version,
        gpu_venus_test_queue as test_queue,
    };
}

#[cfg(test)]
mod tests;
