//! Optional 2D part of the driver ABI. One submission draws triangle strips
//! in painter's order. Coordinates are normalized device coordinates (Y up),
//! UV = (0,0) samples the top-left texel. Textures contain straight ARGB8888.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Strip {
    pub texture: u32,
    pub first: u32,
    pub count: u32,
    /// One of the MODE_* constants. Values 0/1 retain the original ABI.
    pub mode: u32,
}

pub const MODE_OVER: u32 = 0;
pub const MODE_COPY: u32 = 1;
/// Source-over with premultiplied texture colors.
pub const MODE_PREMULTIPLIED: u32 = 2;
/// Source-over with straight alpha. UV is the pixel offset from the center
/// and the texture is a one-row color ramp indexed by integer distance.
pub const MODE_RADIAL: u32 = 3;
/// Clamp-to-edge, bilinear filtering of premultiplied ARGB before source-over.
pub const MODE_FILTERED: u32 = 4;
/// Optional bit in the result of drv_enable_paints_2d (bit 0 = base paints).
pub const PAINT_FILTERED: u32 = 2;
pub const RAMP_SIZE: usize = 4096;

pub type Vertex = [f32; 4]; // x, y, u, v
pub type Draw2d = unsafe extern "C" fn(*const Strip, u32, *const Vertex, u32) -> u32;

/// Optional interfaces exported through drv_features_v1. A bit is only
/// actionable if the complete corresponding entry-point group resolves.
pub const SOURCE_OVER: u32 = 1 << 0;
pub const TGSI_GRAPHICS: u32 = 1 << 1;
/// Optional R32F fragment output and retained, typed sampler resources.
pub const TGSI_PROJECTION: u32 = 1 << 2;
/// Shaders as SPIR-V, with the interface of libgl's `backend_spirv`.
pub const SPIRV_GRAPHICS: u32 = 1 << 4;
pub const TENSOR_F32: u32 = 1;
pub const TENSOR_F32X4: u32 = 2;
pub const TENSOR_Q8X4: u32 = 3;
pub type UploadTensor = extern "C" fn(u32, *const u8, u32, u32, u32, u32) -> u32;

/// Replace a subrectangle of a retained ARGB texture. The source contains
/// the complete texture, indexed by width (no temporary packed copy).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Update2d {
    pub width: u32,
    pub height: u32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Update2d {
    pub fn valid(&self, len: usize) -> bool {
        self.width
            .checked_mul(self.height)
            .is_some_and(|n| n <= u32::MAX / 4 && n as usize == len)
            && self.w != 0
            && self.h != 0
            && self.w <= self.width
            && self.h <= self.height
            && self.x <= self.width - self.w
            && self.y <= self.height - self.h
    }
}

pub type UpdateRect2d = unsafe extern "C" fn(u32, *const u32, u32, *const Update2d) -> u32;

/// Optional driver cost hint: given texture width/height and dirty width/height,
/// return 1 to prefer a partial upload. It must not submit commands.
pub type PreferRect2d = extern "C" fn(u32, u32, u32, u32) -> u32;

/// Optional driver path sample on an isolated graphics context. The bit
/// describes a working shader path, never dedicated hardware traversal.
pub const SHADER_PATHS_V1: u32 = 1 << 3;
pub const PATH_OBJECTS: usize = 4;
/// Packed float4 uniforms, little endian. Camera XYZ and aspect, RGB sky,
/// two unit direction samples, then (center, radius²) and (RGB, material)
/// for each sphere. Negative radius² disables a slot. Material is -1 for
/// specular, 0 for diffuse and 1 for emission.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct PathUniforms {
    pub vectors: [[f32; 4]; 4 + 2 * PATH_OBJECTS],
}

/// Submit a full frame to the active target. Zero indicates success.
/// The final draw result is checked at the readback boundary.
pub type DrawPaths = unsafe extern "C" fn(*const PathUniforms) -> u32;
