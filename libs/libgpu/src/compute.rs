//! Resident, row-major matrix projections. Native operations and fragment
//! dispatch have distinct capability bits. Neither implies OpenCL support.
//! A device owns all of its uploaded matrices until drop.
extern crate alloc;
use alloc::vec::Vec;
use libsyscall::{Gemv, GPU_COMPUTE_FRAGMENT, GPU_COMPUTE_GEMV_F32, GPU_COMPUTE_GEMV_Q8_0};

mod fragment;

pub use libsyscall::{encode, encoder, gpu_compute_grid, grid, ComputeInfo, INFO_FIRMWARE_SCANOUT, INFO_PCI};

pub use libsyscall::{glass, gpu_compute_glass, GPU_COMPUTE_GLASS, INFO_VIRTUAL};

/// Element-wise integer dispatch is independent of resident matrix support.
pub fn grid_available() -> bool {
    libsyscall::gpu_compute_caps() & libsyscall::GPU_COMPUTE_GRID != 0
}

/// Active driver's device and dispatch limits. Legacy kernels return None.
pub fn device_info() -> Option<ComputeInfo> {
    libsyscall::gpu_compute_info()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Path {
    Native,
    Fragment,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum Format {
    F32 = GPU_COMPUTE_GEMV_F32,
    Q8_0 = GPU_COMPUTE_GEMV_Q8_0,
}

#[derive(Clone, Copy, Debug)]
pub struct Support {
    pub native_f32: bool,
    pub native_q8: bool,
    pub fragment: bool,
}

impl Support {
    pub fn query() -> Self {
        Self::from_caps(libsyscall::gpu_compute_caps())
    }

    fn from_caps(caps: u32) -> Self {
        Self {
            native_f32: caps & GPU_COMPUTE_GEMV_F32 != 0,
            native_q8: caps & GPU_COMPUTE_GEMV_Q8_0 != 0,
            fragment: caps & GPU_COMPUTE_FRAGMENT != 0,
        }
    }

    fn native(self, format: Format) -> bool {
        match format {
            Format::F32 => self.native_f32,
            Format::Q8_0 => self.native_q8,
        }
    }
}

struct Matrix {
    op: Format,
    cols: usize,
    rows: usize,
    storage: Storage,
}

enum Storage {
    Buffer(u32),
    Textures(Vec<(fragment::Textures, usize)>),
}

impl Drop for Storage {
    fn drop(&mut self) {
        if let Storage::Buffer(id) = self {
            libsyscall::gpu_3d_resource_destroy(*id);
        }
    }
}

/// A slot is local to the device which returned it.
#[derive(Clone, Copy)]
pub struct Slot(usize);

pub struct Device {
    caps: Support,
    matrices: Vec<Matrix>,
    fragment: Option<fragment::Context>,
}

/// At most eight vectors share a submission and the same weight texture.
pub const MAX_BATCH: usize = 8;

const MAX_UPLOAD: usize = libsyscall::MAX_COMPUTE_UPLOAD as usize;

impl Device {
    pub fn open() -> Option<Self> {
        let caps = Support::query();
        if !(caps.native_f32 || caps.native_q8 || caps.fragment) {
            return None;
        }
        Some(Self {
            caps,
            matrices: Vec::new(),
            fragment: None,
        })
    }

    pub fn path(&self, slot: Slot) -> Option<Path> {
        Some(match self.matrices.get(slot.0)?.storage {
            Storage::Buffer(_) => Path::Native,
            Storage::Textures(_) => Path::Fragment,
        })
    }

    /// The driver receives an immutable copy. Q8_0 inputs keep their original
    /// binary16 block scales and signed bytes on native devices.
    pub fn upload(&mut self, op: Format, cols: usize, rows: usize, weights: &[u8]) -> Option<Slot> {
        let job = Gemv::new(op as u32, 1, cols, rows)?;
        if weights.len() != job.weight_bytes {
            return None;
        }
        self.matrices.try_reserve(1).ok()?;
        let storage = if self.caps.native(op) {
            if weights.len() > MAX_UPLOAD {
                return None;
            }
            // PIPE_BUFFER, R8_UNORM, shader buffer. Width is in bytes.
            let size = weights.len() as u32;
            let id = libsyscall::gpu_3d_resource_create(
                libsyscall::WEIGHT_BUFFER_TARGET,
                libsyscall::WEIGHT_BUFFER_FORMAT,
                libsyscall::WEIGHT_BUFFER_BIND,
                size,
                1,
            );
            if id == 0 || id == u32::MAX {
                return None;
            }
            let storage = Storage::Buffer(id);
            if libsyscall::gpu_3d_surface_dma(id, weights, size, 1) != 0 {
                return None;
            }
            storage
        } else if self.caps.fragment {
            if self.fragment.is_none() {
                self.fragment = Some(fragment::Context::open()?);
            }
            // A vocabulary projection can be larger than any one DMA or
            // texture. Keep one logical slot and tile on row boundaries.
            let stride = weights.len() / rows;
            let tiles = fragment::tile_rows(cols, rows, MAX_UPLOAD / stride)?;
            let mut storage = Vec::new();
            storage.try_reserve_exact(tiles.len()).ok()?;
            let mut rest = weights;
            for n in tiles {
                let (slice, tail) = rest.split_at(n * stride);
                storage.push((self.fragment.as_mut()?.upload(op, cols, n, slice)?, n));
                rest = tail;
            }
            Storage::Textures(storage)
        } else {
            return None;
        };
        let slot = Slot(self.matrices.len());
        self.matrices.push(Matrix {
            op,
            cols,
            rows,
            storage,
        });
        Some(slot)
    }

    /// Compute independent products with the same weights. Inputs and
    /// outputs are token-major (one contiguous vector per token). On failure
    /// the caller must discard the entire output, as for a failed GEMV.
    pub fn gemv_batch(&mut self, slot: Slot, x: &[f32], dst: &mut [f32]) -> bool {
        let Some(matrix) = self.matrices.get(slot.0) else {
            return false;
        };
        let (cols, rows) = (matrix.cols, matrix.rows);
        let tokens = x.len() / cols;
        if !(1..=MAX_BATCH).contains(&tokens)
            || x.len() != cols * tokens
            || dst.len() != rows * tokens
        {
            return false;
        }
        // Short rows use one uniform vector. Multi-tile vocabulary
        // projections and native devices retain their scalar dispatch ABI.
        if tokens > 1 {
            if let Storage::Textures(tiles) = &matrix.storage {
                if let [(tile, _)] = tiles.as_slice() {
                    if tile.samples_input() {
                        return self
                            .fragment
                            .as_mut()
                            .is_some_and(|f| f.draw(tile, x, dst, tokens));
                    }
                }
            }
        }
        x.chunks_exact(cols)
            .zip(dst.chunks_exact_mut(rows))
            .all(|(input, out)| self.gemv(slot, input, out))
    }

    pub fn gemv(&mut self, slot: Slot, x: &[f32], dst: &mut [f32]) -> bool {
        let Some(matrix) = self.matrices.get(slot.0) else {
            return false;
        };
        if (x.len(), dst.len()) != (matrix.cols, matrix.rows) {
            return false;
        }
        match &matrix.storage {
            Storage::Buffer(id) => libsyscall::gpu_compute_gemv(matrix.op as u32, *id, x, dst) == 0,
            Storage::Textures(tiles) => {
                let Some(f) = self.fragment.as_mut() else {
                    return false;
                };
                let mut rest = dst;
                for (tile, rows) in tiles {
                    let (out, tail) = rest.split_at_mut(*rows);
                    if !f.draw(tile, x, out, 1) {
                        return false;
                    }
                    rest = tail;
                }
                rest.is_empty()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn graphics_does_not_imply_native_compute() {
        let caps = Support::from_caps(GPU_COMPUTE_FRAGMENT);
        assert!(caps.fragment && !caps.native_f32 && !caps.native_q8);
        let caps = Support::from_caps(GPU_COMPUTE_GEMV_Q8_0);
        assert!(!caps.fragment && !caps.native_f32 && caps.native_q8);
    }
}
