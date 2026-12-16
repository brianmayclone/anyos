//! Shared no_std compute ABI. No pointers or floating-point instructions
//! are needed to validate a request in the kernel.
#![no_std]
pub const SYS_GPU_COMPUTE: u32 = 520;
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
pub const NATIVE_OPS: u32 = GPU_COMPUTE_GEMV_F32 | GPU_COMPUTE_GEMV_Q8_0;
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
