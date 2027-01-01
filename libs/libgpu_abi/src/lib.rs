//! Shared no_std compute ABI. No pointers or floating-point instructions
//! are needed to validate a request in the kernel.
#![no_std]
pub mod adapter;
pub mod grid;
pub mod glass;
/// 520(GLASS, header, scene, blurred_inout, pixel_count).
pub const GPU_COMPUTE_GLASS: u32 = 32;
pub mod video;
pub mod vulkan;
pub mod encode;
pub mod texture;
pub use texture::{SurfaceWrite, SYS_GPU_3D_SURFACE_WRITE};
pub const SYS_GPU_VIDEO: u32 = 522;
/// Operation 0 opens an isolated Venus context for the caller.
pub const SYS_GPU_VENUS: u32 = 523;
pub use grid::Grid;
/// 520(GRID, code_ptr, code_words, data_ptr, groups_x << 32 | buffer_bytes).
pub const GPU_COMPUTE_GRID: u32 = 16;
pub const SYS_GPU_COMPUTE: u32 = 520;
/// Extended VirGL allocations use nine u32 values in protocol order:
/// target, format, bind, width, height, depth, layers, mip level, samples.
pub const SYS_GPU_3D_RESOURCE_CREATE_EXT: u32 = 521;

/// Linear (uncompressed) formats used by the VirGL DMA transport.
/// A pipe buffer is byte-addressed even when it backs typed vertices.
pub fn virgl_texel_bytes(target: u32, format: u32) -> Option<u32> {
    if target == 0 { return Some(1); }
    // Subsampled video formats and the blocks of compressed ones are not here.
    match format {
        // The four channel sizes of a run come one after the other.
        24..=27 => Some((format - 23) * 8),
        28..=47 | 87..=90 | 193..=200 => {
            let first = if format < 48 { 28 } else if format < 91 { 87 } else { 193 };
            Some(((format - first) % 4 + 1) * 4)
        }
        48..=63 | 91..=94 | 185..=192 => {
            let first = if format < 64 { 48 } else if format < 95 { 91 } else { 185 };
            Some(((format - first) % 4 + 1) * 2)
        }
        64..=67 | 69..=72 | 74..=77 | 82..=85 | 177..=184 => {
            let first = match format { 64..=67 => 64, 69..=72 => 69, 74..=77 => 74, 82..=85 => 82, _ => 177 };
            Some((format - first) % 4 + 1)
        }
        9..=11 | 23 | 95 | 130 | 139 | 147 | 148 | 150 | 168 | 169 | 201..=203 | 205..=207 => Some(1),
        5..=7 | 12 | 13 | 16 | 96 | 120 | 122 | 133 | 135 | 141 | 142 | 149 | 151 | 152 | 154..=156
        | 158 | 170 | 171 | 204 | 208..=211 | 213..=215 | 242 | 247 | 248 | 254 | 259..=261 | 263
        | 264 => Some(2),
        97 => Some(3), // R8G8B8_SRGB
        // Unused X components still occupy storage on the wire.
        1..=4 | 8 | 17..=22 | 68 | 98..=104 | 119 | 121 | 123..=125 | 128 | 129 | 131 | 132 | 134
        | 136 | 137 | 140 | 153 | 157 | 159 | 160 | 162 | 172..=176 | 212 | 216..=219 | 221..=223
        | 225 | 229..=233 | 243..=245 | 249 | 250 | 253 | 262 | 265..=268 => Some(4),
        126 | 138 | 161 | 220 | 224 | 234..=238 | 246 | 251 | 252 => Some(8),
        239..=241 => Some(16),
        _ => None,
    }
}

/// Texels of a full-size image. Larger ones cost a multiple of its budget.
pub const FULL_TEXELS: u64 = 16777216;

/// Limit the total number of texels before the backend allocates storage.
pub fn valid_resource_shape(desc: &[u32; 9]) -> bool {
    let [target, _, _, w, h, depth, layers, last, samples] = *desc;
    if target == 0 {
        return (1..=33554432).contains(&w) && h == 1 && depth == 1 && layers == 1
            && last == 0 && samples == 0;
    }
    // Allow long, thin 2D textures and renderbuffers without increasing the
    // resident texel budget (including samples and array slices).
    let axis = if target == 3 { 2048 } else { 16384 };
    // Games keep one large atlas of up to 8192 x 8192 texels, or an array
    // with as many.
    let texels = if matches!(target, 2 | 7) && samples <= 1 { 4 * FULL_TEXELS } else { FULL_TEXELS };
    if !(1..=axis).contains(&w) || !(1..=axis).contains(&h)
        || !(1..=2048).contains(&depth) || !(1..=2048).contains(&layers)
        || last > w.max(h).max(depth).ilog2()
        || !matches!(samples, 0 | 1 | 2 | 4 | 8)
        || samples > 1 && (last != 0 || !matches!(target, 2 | 7))
        || (w as u64) * (h as u64) * (depth as u64) * (layers as u64) * (samples.max(1) as u64) > texels
    {
        return false;
    }
    match target {
        1 => depth == 1 && h == 1 && layers == 1,
        2 => depth == 1 && layers == 1,
        3 => layers == 1,
        4 => w == h && depth == 1 && layers == 6,
        5 => depth == 1 && layers == 1 && last == 0,
        6 => depth == 1 && h == 1,
        7 => depth == 1,
        8 => w == h && depth == 1 && layers % 6 == 0,
        _ => false,
    }
}

pub const GPU_COMPUTE_QUERY: u32 = 0;
pub const GPU_COMPUTE_GEMV_F32: u32 = 1;
pub const GPU_COMPUTE_GEMV_Q8_0: u32 = 2;
/// Offload via driver-specific fragment programs in an isolated context.
/// Does not imply native compute shaders, FP32 renderability or a physical GPU.
pub const GPU_COMPUTE_FRAGMENT: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gemv {
    pub op: u32,
    pub weights: u32,
    pub cols: usize,
    pub rows: usize,
    pub weight_bytes: usize,
}
impl Gemv {
    /// Matrix is contiguous row-major. Q8_0 has one LE f16 scale per 32 i8s.
    /// Both vector buffers have IEEE-754 binary32 elements.
    pub fn new(op: u32, weights: u32, cols: usize, rows: usize) -> Option<Self> {
        if weights == 0
            || weights == u32::MAX
            || !(1..=131072).contains(&cols)
            || !(1..=262144).contains(&rows)
        {
            return None;
        }
        let stride = match op {
            GPU_COMPUTE_GEMV_F32 => cols * 4,
            GPU_COMPUTE_GEMV_Q8_0 if cols % 32 == 0 => cols / 32 * 34,
            _ => return None,
        };
        let weight_bytes = rows.checked_mul(stride)?;
        if weight_bytes > u32::MAX as usize {
            return None;
        }
        Some(Self {
            op,
            weights,
            cols,
            rows,
            weight_bytes,
        })
    }
    pub fn shape(&self) -> u64 {
        (self.rows as u64) << 32 | self.cols as u64
    }
    pub fn from_shape(op: u32, weights: u32, shape: u64) -> Option<Self> {
        Self::new(op, weights, shape as u32 as usize, (shape >> 32) as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choices_for_programs() {
        extern crate std;
        use std::vec::Vec;
        use adapter::{choices, kind, Kind, PERFORMANCE, SAVING};
        let text = "1 /Applications/Surf.app\n2 /Users/a b/Game.app\n3 /y\n1 z\nzz /w\n\n";
        let all: Vec<_> = choices(text).collect();
        assert_eq!(all, [(SAVING, "/Applications/Surf.app"), (PERFORMANCE, "/Users/a b/Game.app")]);
        assert!(kind(0x10, 0x8086, 0x9b41) < kind(0x100, 0x10de, 0x1f95));
        assert_eq!(kind(0x6500, 0x1002, 0x150e), Kind::Integrated);
    }
    #[test]
    fn texture_shapes() {
        assert!(valid_resource_shape(&[0, 64, 16, 524288, 1, 1, 1, 0, 0]));
        assert!(valid_resource_shape(&[2, 1, 138, 1004, 649, 1, 1, 0, 0]));
        assert!(valid_resource_shape(&[4, 1, 8, 128, 128, 1, 6, 7, 0]));
        assert!(valid_resource_shape(&[7, 67, 8, 32, 32, 1, 20, 0, 4]));
        assert!(valid_resource_shape(&[2, 67, 10, 8192, 8192, 1, 1, 0, 0]));
        assert!(!valid_resource_shape(&[2, 67, 10, 16384, 8192, 1, 1, 0, 0]));
        assert!(!valid_resource_shape(&[2, 67, 10, 8192, 8192, 1, 1, 0, 4]));
        assert!(valid_resource_shape(&[7, 67, 10, 8192, 8192, 1, 1, 0, 0]));
        assert!(valid_resource_shape(&[7, 67, 10, 512, 512, 1, 256, 9, 0]));
        assert!(!valid_resource_shape(&[7, 67, 10, 512, 512, 1, 257, 9, 0]));
        assert!(!valid_resource_shape(&[7, 67, 10, 8192, 8192, 1, 1, 0, 4]));
        assert!(!valid_resource_shape(&[2, 1, 138, 0, 649, 1, 1, 0, 0]));
        assert!(!valid_resource_shape(&[7, 1, 8, 4096, 4096, 1, 256, 0, 8]));
        assert!(!valid_resource_shape(&[4, 1, 8, 128, 128, 1, 6, 8, 0]));
        assert!(!valid_resource_shape(&[2, 67, 8, 32, 32, 1, 1, 1, 4]));
        assert!(valid_resource_shape(&[2, 1, 8, 16384, 1024, 1, 1, 14, 0]));
        assert!(valid_resource_shape(&[2, 1, 8, 1, 16384, 1, 1, 0, 0]));
        assert!(!valid_resource_shape(&[2, 1, 8, 16384, 4097, 1, 1, 0, 0]));
        assert!(!valid_resource_shape(&[2, 1, 8, 16385, 1, 1, 1, 0, 0]));
        assert!(valid_resource_shape(&[3, 1, 8, 1, 1, 2048, 1, 11, 0]));
        assert!(valid_resource_shape(&[7, 1, 8, 1, 1, 1, 2048, 0, 0]));
        assert!(!valid_resource_shape(&[7, 1, 8, 1, 1, 1, 2049, 0, 0]));
        assert!(!valid_resource_shape(&[3, 1, 8, 1, 1, 2049, 1, 0, 0]));
        assert!(!valid_resource_shape(&[u32::MAX; 9]));
    }

    #[test]
    fn transfer_sizes() {
        assert_eq!(virgl_texel_bytes(0, 64), Some(1));
        for (format, bytes) in [(64, 1), (65, 2), (67, 4), (94, 8), (31, 16)] {
            assert_eq!(virgl_texel_bytes(2, format), Some(bytes));
        }
        // Z32_UNORM, Z32_FLOAT, Z24_S8/S8_Z24 and Z24X8/X8Z24.
        for format in 17..=22 {
            assert_eq!(virgl_texel_bytes(2, format), Some(4));
            assert_eq!(virgl_texel_bytes(0, format), Some(1));
        }
        assert_eq!(virgl_texel_bytes(2, u32::MAX), None);
        // R10G10B10A2, Z16, L16, S8, R32G32_SNORM, R16G16B16A16_USCALED,
        // B5G5R5X1, Z32F_S8X24, B10G10R10A2, R16A16 and R32G32B32X32_FLOAT.
        for (format, bytes) in [(8, 4), (16, 2), (13, 2), (23, 1), (41, 8), (55, 8), (122, 2),
            (126, 8), (131, 4), (243, 4), (239, 16), (188, 8), (200, 16), (184, 4)] {
            assert_eq!(virgl_texel_bytes(2, format), Some(bytes), "{format}");
        }
        for block in [105, 116, 255, 269] {
            assert_eq!(virgl_texel_bytes(2, block), None);
        }
    }

    #[test]
    fn rgbx_texture_upload_keeps_padding() {
        assert_eq!(virgl_texel_bytes(2, 97), Some(3));
        for format in [124, 125] {
            assert_eq!(virgl_texel_bytes(2, format).map(|b| b * 1024 * 512), Some(2097152));
            assert_eq!(virgl_texel_bytes(0, format), Some(1));
        }
        for format in 229..=233 {
            assert_eq!(virgl_texel_bytes(2, format).map(|b| b * 8 * 8), Some(256));
            assert_eq!(virgl_texel_bytes(0, format), Some(1));
        }
        // The adjacent packed two-pixel format has a different layout.
        assert_eq!(virgl_texel_bytes(2, 228), None);
    }

    #[test]
    fn geometry() {
        for (op, bytes) in [(GPU_COMPUTE_GEMV_F32, 3072), (GPU_COMPUTE_GEMV_Q8_0, 816)] {
            let op = Gemv::new(op, 3, 256, 3).unwrap();
            assert_eq!(op.weight_bytes, bytes);
            assert_eq!(Gemv::from_shape(op.op, op.weights, op.shape()), Some(op));
        }
        for args in [
            (0, 1, 1, 1),
            (3, 1, 32, 1),
            (1, 0, 1, 1),
            (2, 1, 31, 1),
            (2, 1, 0, 5),
            (1, 1, 131072, 262144),
        ] {
            assert!(Gemv::new(args.0, args.1, args.2, args.3).is_none());
        }
    }
}

/// 520(INFO, destination, capacity, version, 0). This operation is not a
/// capability bit. Old kernels reject it and can still answer QUERY.
pub const GPU_COMPUTE_INFO: u32 = 8;
pub const COMPUTE_INFO_VERSION: u32 = 1;
pub const COMPUTE_INFO_SIZE: usize = 32;
pub const INFO_PCI: u32 = 1;
pub const INFO_FIRMWARE_SCANOUT: u32 = 2;
/// The driver controls a virtual device. Its PCI identity belongs to
/// the virtual adapter, independently of any host-side renderer.
pub const INFO_VIRTUAL: u32 = 4;
pub const NATIVE_OPS: u32 = GPU_COMPUTE_GEMV_F32 | GPU_COMPUTE_GEMV_Q8_0 | GPU_COMPUTE_GRID;
pub const MAX_COMPUTE_UPLOAD: u32 = 4096 * 2160 * 4;
pub const WEIGHT_BUFFER_TARGET: u32 = 0;
pub const WEIGHT_BUFFER_FORMAT: u32 = 64;
pub const WEIGHT_BUFFER_BIND: u32 = 1 << 14;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ComputeInfo {
    pub caps: u32,
    pub flags: u32,
    /// PCI vendor (low half) and device (high half), valid with INFO_PCI.
    pub pci_id: u32,
    /// Bus, slot, function and revision in ascending byte order.
    pub location: u32,
    pub max_upload_bytes: u32,
    /// Per-address-space native resident buffer budget, zero if unspecified.
    pub process_budget_bytes: u32,
}

impl ComputeInfo {
    pub fn encode(self) -> [u8; COMPUTE_INFO_SIZE] {
        let mut bytes = [0u8; COMPUTE_INFO_SIZE];
        let words = [
            COMPUTE_INFO_VERSION,
            COMPUTE_INFO_SIZE as u32,
            self.caps,
            self.flags,
            self.pci_id,
            self.location,
            self.max_upload_bytes,
            self.process_budget_bytes,
        ];
        for (dst, word) in bytes.chunks_exact_mut(4).zip(words) {
            dst.copy_from_slice(&word.to_le_bytes());
        }
        bytes
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != COMPUTE_INFO_SIZE {
            return None;
        }
        let mut words = [0; 8];
        for (word, src) in words.iter_mut().zip(bytes.chunks_exact(4)) {
            *word = u32::from_le_bytes(src.try_into().ok()?);
        }
        let [version, size, caps, flags, pci_id, location, max_upload_bytes, process_budget_bytes] =
            words;
        if version != COMPUTE_INFO_VERSION || size as usize != COMPUTE_INFO_SIZE {
            return None;
        }
        Some(Self {
            caps,
            flags,
            pci_id,
            location,
            max_upload_bytes,
            process_budget_bytes,
        })
    }
}
