//! Fixed native Glassy shader contract. Both BGRA8 planes have width * height
//! pixels. The blurred plane is replaced by the completed image on success.
//! Constants use GLSL vec4 layout. Kernel validation uses integer operations.
pub const MAX_PIXELS: usize = 1_200_000;
pub const MAX_DIM: u32 = 8192;
pub const VERSION: u32 = 1;
pub const WORDS: usize = 16;

#[derive(Clone, Copy)]
pub struct Job {
    pub width: u32,
    pub height: u32,
    pub pci_id: u32,
    pub location: u32,
    pub params: [u32; 12],
}

// Exact integer encoded as binary32. Reject fractional extents before the
// driver can derive an allocation or dispatch count from the constants.
fn dimension(bits: u32) -> Option<u32> {
    let exponent = (bits >> 23).checked_sub(127)?;
    if exponent > 13 {
        return None;
    }
    let sig = (bits & 0x7f_ffff) | 0x80_0000;
    let n = sig >> (23 - exponent);
    (n <= MAX_DIM && n << (23 - exponent) == sig).then_some(n)
}

impl Job {
    pub fn parse(words: &[u32; WORDS], pixels: usize) -> Option<Self> {
        if words[0] != VERSION || words[1] == 0 || words[3] != 0 {
            return None;
        }
        let params: [u32; 12] = words[4..].try_into().ok()?;
        let width = dimension(params[0])?;
        let height = dimension(params[1])?;
        let radius = dimension(params[2])?;
        if width < 4
            || height < 4
            || radius > width.min(height) / 2
            || pixels > MAX_PIXELS
            || pixels != (width * height) as usize
            || !matches!(params[3], 0 | 0x3f800000)
            || params[4..6].iter().any(|v| v & 0x7fff_ffff > 0x4780_0000)
            || params[6..8].iter().any(|v| *v > 0x3f80_0000)
            || !(0x3dcc_cccc..=0x3f19_999a).contains(&params[8])
            || params[9..] != [0; 3]
        {
            return None;
        }
        Some(Self {
            width,
            height,
            pci_id: words[1],
            location: words[2],
            params,
        })
    }
}
