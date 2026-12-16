//! Dense GEMV on isolated TGSI graphics devices. Short rows fit a single
//! fragment with uniform activations. Longer rows use 32–512 column
//! partials in FP32 which the CPU combines after readback.
use super::{
    alloc::{string::String, vec::Vec},
    Format,
};
use crate::{
    resolve, Adapter, DrvAttrib, GpuDrv, UploadTensor, TENSOR_F32, TENSOR_F32X4, TENSOR_Q8X4,
    TGSI_PROJECTION,
};
use core::fmt::Write;

const GROUPS: [usize; 9] = [512, 448, 384, 256, 224, 128, 96, 64, 32];
// Bound unrolled TGSI code to one VirGL command, even for Q8_0.
const MAX_INLINE: usize = 512;
const VARIANTS: usize = GROUPS.len() + MAX_INLINE / 32;

fn group_size(index: usize) -> usize {
    if index < GROUPS.len() {
        GROUPS[index]
    } else {
        (index - GROUPS.len() + 1) * 32
    }
}

/// Fold long vocabulary projections across a texture row without padding.
/// The same grouping works for the one-scale-per-32-coefficients texture.
fn geometry(cols: usize, rows: usize) -> Option<(usize, usize)> {
    if cols == 0 || cols > 16384 || rows == 0 || rows > 262144 {
        return None;
    }
    let group = if cols <= MAX_INLINE && cols % 32 == 0 {
        GROUPS.len() + cols / 32 - 1
    } else {
        GROUPS.iter().position(|&n| cols % n == 0)?
    };
    let fold = rows.div_ceil(4096).next_power_of_two();
    (rows % fold == 0 && cols * fold <= 16384).then_some((group, fold))
}

/// Determine every tile before uploading. Complete rows only, each with
/// an exact fold and within the device's per-transfer byte limit.
pub(super) fn tile_rows(cols: usize, mut rows: usize, limit: usize) -> Option<Vec<usize>> {
    if limit == 0 || cols == 0 || cols > 16384 || cols % 32 != 0 || !(1..=262144).contains(&rows) {
        return None;
    }
    let mut result = Vec::new();
    while rows != 0 {
        let mut n = rows.min(limit);
        while geometry(cols, n).is_none() {
            let fold = n.div_ceil(4096).next_power_of_two();
            n = if cols * fold > 16384 {
                fold / 2 * 4096
            } else {
                n - n % fold
            };
        }
        result.try_reserve(1).ok()?;
        result.push(n);
        rows -= n;
    }
    Some(result)
}

const VS: &[u8] = b"VERT
DCL IN[0]
DCL OUT[0], POSITION
DCL OUT[1], GENERIC[0]
0: MOV OUT[0], IN[0]
1: MOV OUT[1], IN[0]
2: END
";

fn shader(q8: bool, index: usize) -> String {
    let group = group_size(index);
    let inline = index >= GROUPS.len();
    let mut s = String::from("FRAG\nDCL IN[0], GENERIC[0], PERSPECTIVE\nDCL OUT[0], COLOR\n");
    let count = if inline { 1 } else { 2 } + usize::from(q8);
    for i in 0..count {
        let _ = writeln!(s, "DCL SAMP[{i}]");
    }
    for i in 0..count {
        let _ = writeln!(s, "DCL SVIEW[{i}], 2D, FLOAT");
    }
    let last = if inline { group / 4 } else { 1 };
    let _ = writeln!(s, "DCL CONST[0..{last}]");
    s.push_str("DCL TEMP[0..6]\nIMM FLT32 { 0.0, 1.0, 255.0, -128.0 }\n");
    if !inline {
        s.push_str("IMM FLT32 { -0.5, 0.5, 0.0, 0.0 }\n");
    }
    // The negative viewport height maps NDC +1 to the first partial.
    // Reuse a single activation vector across all folded matrix rows.
    s.push_str("MAD TEMP[0], IN[0].yxxx, CONST[0].wxxx, CONST[0].yxxx\n");
    if !inline {
        // Each token spans a complete copy of the output strip. Wrap the
        // horizontal matrix coordinate once per token, but address the input
        // at its unwrapped vertical position (one nearest-sampled row/token).
        s.push_str("FRC TEMP[0].x, TEMP[0].xxxx\n");
        s.push_str("MUL TEMP[4].x, TEMP[0].xxxx, CONST[1].xxxx\nFRC TEMP[4].x, TEMP[4].xxxx\n");
        s.push_str("MAD TEMP[4].y, IN[0].yyyy, IMM[1].xxxx, IMM[1].yyyy\n");
    }
    s.push_str("MOV TEMP[1], IMM[0].xxxx\n");
    for block in 0..group / 32 {
        if q8 {
            let _ = writeln!(s, "TEX TEMP[5], TEMP[0], SAMP[{}], 2D", count - 1);
            s.push_str("MOV TEMP[6], IMM[0].xxxx\n");
        }
        for i in 0..8 {
            s.push_str("TEX TEMP[2], TEMP[0], SAMP[0], 2D\n");
            if inline {
                let _ = writeln!(s, "MOV TEMP[3], CONST[{}]", 1 + block * 8 + i);
            } else {
                s.push_str("TEX TEMP[3], TEMP[4], SAMP[1], 2D\n");
                s.push_str("ADD TEMP[4].x, TEMP[4].xxxx, CONST[1].yyyy\n");
            }
            if q8 {
                s.push_str(
                    "MAD TEMP[2], TEMP[2], IMM[0].zzzz, IMM[0].wwww\nROUND TEMP[2], TEMP[2]\n",
                );
                s.push_str("MAD TEMP[6], TEMP[2], TEMP[3], TEMP[6]\n");
            } else {
                s.push_str("MAD TEMP[1], TEMP[2], TEMP[3], TEMP[1]\n");
            }
            s.push_str("ADD TEMP[0].x, TEMP[0].xxxx, CONST[0].zzzz\n");
        }
        if q8 {
            s.push_str("MAD TEMP[1], TEMP[6], TEMP[5].xxxx, TEMP[1]\n");
        }
    }
    s.push_str("DP4 OUT[0], TEMP[1], IMM[0].yyyy\nEND\n");
    s
}

pub(super) struct Textures {
    group: usize,
    fold: usize,
    matrix: u32,
    scale: Option<u32>,
}

impl Textures {
    pub(super) fn samples_input(&self) -> bool {
        self.group < GROUPS.len()
    }
}

pub(super) struct Context {
    drv: GpuDrv,
    upload: UploadTensor,
    next: u32,
    programs: [[u32; 2]; VARIANTS],
    inputs: Vec<(usize, usize, u32)>,
    partials: Vec<f32>,
}

impl Context {
    pub(super) fn open() -> Option<Self> {
        let adapter = Adapter::detect();
        if !adapter.isolated || adapter.features & TGSI_PROJECTION == 0 {
            return None;
        }
        let drv = adapter.graphics()?;
        drv.drv_bind_sampler_filtered?;
        let init: extern "C" fn(u32, u32) -> u32 =
            unsafe { resolve(adapter.driver.as_ref()?, "drv_init_compute")? };
        let upload = unsafe { resolve(adapter.driver.as_ref()?, "drv_upload_tensor")? };
        if init(1, 1) == 0 {
            return None;
        }
        Some(Self {
            drv,
            upload,
            next: 1,
            programs: [[0; 2]; VARIANTS],
            inputs: Vec::new(),
            partials: Vec::new(),
        })
    }

    fn program(&mut self, group: usize, q8: bool) -> Option<u32> {
        let slot = &mut self.programs[group][q8 as usize];
        if *slot == 0 {
            let code = shader(q8, group);
            let create = self.drv.drv_create_shader;
            let vs = create(0, 0, VS.as_ptr(), VS.len() as u32);
            let fs = create(1, 0, code.as_ptr(), code.len() as u32);
            if vs == 0 || fs == 0 {
                return None;
            }
            *slot = (self.drv.drv_link_program)(vs, fs, 0);
        }
        (*slot != 0).then_some(*slot)
    }

    fn texture(&mut self, bytes: &[u8], w: usize, h: usize, ty: u32) -> Option<u32> {
        let id = self.next;
        self.next = id.checked_add(1)?;
        let res = (self.upload)(
            id,
            bytes.as_ptr(),
            bytes.len() as u32,
            w as u32,
            h as u32,
            ty,
        );
        (res != 0 && res != u32::MAX).then_some(res)
    }

    pub(super) fn upload(
        &mut self,
        op: Format,
        cols: usize,
        rows: usize,
        weights: &[u8],
    ) -> Option<Textures> {
        let (group, fold) = geometry(cols, rows)?;
        let (cols, rows) = (cols * fold, rows / fold);
        let (matrix, scale) = match op {
            Format::F32 => (self.texture(weights, cols / 4, rows, TENSOR_F32X4)?, None),
            Format::Q8_0 => {
                let (packed, factors) = pack_q8(weights)?;
                let matrix = self.texture(&packed, cols / 4, rows, TENSOR_Q8X4)?;
                let scale = self.texture(&factors, cols / 32, rows, TENSOR_F32)?;
                (matrix, Some(scale))
            }
        };
        Some(Textures {
            matrix,
            scale,
            group,
            fold,
        })
    }

    fn input(&mut self, x: &[f32], tokens: usize) -> Option<u32> {
        let len = core::mem::size_of_val(x);
        let width = x.len() / tokens / 4;
        if let Some(&(_, _, id)) = self
            .inputs
            .iter()
            .find(|&&(w, h, _)| w == width && h == tokens)
        {
            let status = (self.drv.drv_surface_upload)(
                id,
                x.as_ptr().cast(),
                len as u32,
                width as u32,
                tokens as u32,
            );
            return (status == 0).then_some(id);
        }
        let bytes = unsafe { core::slice::from_raw_parts(x.as_ptr().cast::<u8>(), len) };
        let id = self.texture(bytes, width, tokens, TENSOR_F32X4)?;
        self.inputs.push((width, tokens, id));
        Some(id)
    }

    pub(super) fn draw(&mut self, t: &Textures, x: &[f32], dst: &mut [f32], tokens: usize) -> bool {
        let cols = x.len() / tokens;
        let rows = dst.len() / tokens;
        let Some(program) = self.program(t.group, t.scale.is_some()) else {
            return false;
        };
        let group = group_size(t.group);
        let groups = cols / group;
        let width = rows / t.fold;
        let n = groups * dst.len();
        if self.partials.len() < n && self.partials.try_reserve(n - self.partials.len()).is_err() {
            return false;
        }
        self.partials.resize(n, 0.);
        if self.drv.drv_resize.unwrap()(width as u32, (groups * t.fold * tokens) as u32) == 0 {
            return false;
        }
        let input = if t.group >= GROUPS.len() {
            None
        } else {
            let Some(id) = self.input(x, tokens) else {
                return false;
            };
            Some(id)
        };
        let g = &self.drv;
        (g.drv_use_program)(program);
        let bind = g.drv_bind_sampler_filtered.unwrap();
        bind(0, t.matrix, 0x2600, 0x2600);
        if let Some(input) = input {
            bind(1, input, 0x2600, 0x2600);
        }
        if let Some(scale) = t.scale {
            bind(if input.is_some() { 2 } else { 1 }, scale, 0x2600, 0x2600);
        }
        let input_step = 4. / cols as f32;
        let step = input_step / t.fold as f32;
        let constants = [
            0.5,
            0.5 * tokens as f32 - (group / 8) as f32 * step + step * 0.5,
            step,
            -0.5 * tokens as f32,
            t.fold as f32,
            input_step,
            0.,
            0.,
        ];
        if input.is_some() {
            (g.drv_set_uniform_f32)(0, 2, constants.as_ptr());
        } else {
            (g.drv_set_uniform_f32)(0, 1, constants.as_ptr());
            (g.drv_set_uniform_f32)(1, (x.len() / 4) as u32, x.as_ptr());
        }
        let positions = [-1f32, 1., 1., 1., -1., -1., 1., -1.];
        let attr = DrvAttrib {
            location: 0,
            components: 2,
            attr_type: 0x1406,
            offset: 0,
            normalized: 0,
        };
        (g.drv_draw_arrays)(5, 0, 4, positions.as_ptr().cast(), 8, &attr, 1);
        if g.drv_readback.unwrap()(self.partials.as_mut_ptr().cast(), (n * 4) as u32) != 0 {
            return false;
        }
        reduce(&self.partials, groups, t.fold, width, dst)
    }
}

/// Readback order is token, folded row, column group, pixel. Sum each
/// token independently. The common single-fold path has contiguous lanes.
fn reduce(partials: &[f32], groups: usize, fold: usize, width: usize, dst: &mut [f32]) -> bool {
    debug_assert_eq!(partials.len(), groups * dst.len());
    if groups == 1 && fold == 1 {
        dst.copy_from_slice(partials);
    } else {
        dst.fill(0.);
        for (i, slice) in partials.chunks_exact(width).enumerate() {
            let stripe = i / groups;
            if fold == 1 {
                let start = stripe * width;
                for (sum, p) in dst[start..start + width].iter_mut().zip(slice) {
                    *sum += *p;
                }
            } else {
                let start = stripe / fold * width * fold + stripe % fold;
                for (sum, p) in dst[start..].iter_mut().step_by(fold).zip(slice) {
                    *sum += *p;
                }
            }
        }
    }
    dst.iter().all(|v| v.is_finite())
}

impl Drop for Context {
    fn drop(&mut self) {
        (self.drv.drv_deinit)();
    }
}

fn pack_q8(weights: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let blocks = weights.len() / 34;
    let mut packed = Vec::new();
    let mut factors = Vec::new();
    packed.try_reserve_exact(blocks * 32).ok()?;
    factors.try_reserve_exact(blocks * 4).ok()?;
    for block in weights.chunks_exact(34) {
        let bits = u16::from_le_bytes([block[0], block[1]]) as u32;
        let magnitude = bits & 0x7fff;
        let value = match magnitude {
            0..=1023 => (magnitude as f32 / 16_777_216.).to_bits(),
            0x7c00.. => return None,
            _ => (magnitude << 13) + 0x3800_0000,
        };
        factors.extend_from_slice(&(value | ((bits & 0x8000) << 16)).to_le_bytes());
        for v in block[2..].chunks_exact(4) {
            // R, G, B, A -> B, G, R, A bytes. Bias signed inputs into UNORM.
            packed.extend([v[2] ^ 128, v[1] ^ 128, v[0] ^ 128, v[3] ^ 128]);
        }
    }
    Some((packed, factors))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readback_preserves_token_and_fold_order() {
        for (width, fold, groups) in [(7, 1, 1), (3, 2, 1), (5, 1, 4), (9, 4, 5), (11, 8, 6)] {
            for tokens in 1..=8 {
                let mut partials = Vec::new();
                for token in 0..tokens {
                    for j in 0..fold {
                        for g in 0..groups {
                            for i in 0..width {
                                partials
                                    .push(((token * width * fold + i * fold + j) * 10 + g) as f32);
                            }
                        }
                    }
                }
                let mut out = super::super::alloc::vec![f32::NAN; tokens*width*fold];
                assert!(reduce(&partials, groups, fold, width, &mut out));
                for (i, &v) in out.iter().enumerate() {
                    assert_eq!(v, (i * 10 * groups + groups * (groups - 1) / 2) as f32);
                }
                partials[0] = f32::INFINITY;
                assert!(!reduce(&partials, groups, fold, width, &mut out));
            }
        }
    }

    #[test]
    fn large_vocabulary_is_split_into_exact_dma_ranges() {
        for (cols, rows) in [(896, 151936), (896, 151935), (4096, 65536), (512, 1)] {
            let limit = super::super::MAX_UPLOAD / (cols / 32 * 34);
            let tiles = tile_rows(cols, rows, limit).unwrap();
            assert_eq!(tiles.iter().sum::<usize>(), rows);
            assert!(tiles
                .iter()
                .all(|&n| n <= limit && geometry(cols, n).is_some()));
        }
        assert!(tile_rows(0, 10, 100).is_none());
        assert!(tile_rows(33, 10, 100).is_none());
        assert!(tile_rows(896, 10, 0).is_none());
    }
    #[test]
    fn folded_vocabulary_dimensions_and_rejections() {
        for (cols, rows, group, fold) in [
            (384, 37, 384, 1),
            (288, 4104, 288, 2),
            (288, 32000, 288, 8),
            (768, 32000, 384, 8),
            (32, 64, 32, 1),
        ] {
            let (index, actual) = geometry(cols, rows).unwrap();
            assert_eq!((group_size(index), actual), (group, fold));
            assert_eq!(
                shader(true, index).matches("SAMP[0], 2D").count(),
                group / 4
            );
        }
        for (cols, rows) in [
            (0, 1),
            (384, 0),
            (31, 2),
            (4096, 4097),
            (4096, 65536),
            (usize::MAX, 9),
        ] {
            assert_eq!(geometry(cols, rows), None);
        }
    }

    #[test]
    fn uniform_and_sampled_variants() {
        for index in 0..VARIANTS {
            for q8 in [true, false] {
                let code = shader(q8, index);
                assert!(code.len() + 64 < 65536);
                assert_eq!(code.contains("TEX TEMP[3]"), index < GROUPS.len());
                if index >= GROUPS.len() {
                    assert_eq!(
                        code.matches("MOV TEMP[3], CONST[").count(),
                        group_size(index) / 4
                    );
                }
            }
        }
    }

    #[test]
    fn q8_bias_swizzle_and_binary16() {
        let mut w = [0u8; 68];
        w[..6].copy_from_slice(&[0, 0xbc, 128, 255, 0, 127]);
        w[34] = 1;
        let (packed, scales) = pack_q8(&w).unwrap();
        assert_eq!(&packed[..4], &[128, 127, 0, 255]);
        assert_eq!(&scales[..4], &(-1f32).to_le_bytes());
        assert_eq!(&scales[4..], &(1f32 / 16_777_216.).to_le_bytes());
        w[35] = 0x7c;
        assert!(pack_q8(&w).is_none());
    }
}
