//! Process-local driver ABI for synchronous, low-delay H.264 encode.
//! Pointers are valid during a call only. This table never crosses into
//! ring 0. A native provider must use its own validated device handles.
use core::ffi::c_void;

pub const VERSION: u32 = 1;
pub const AVC420_ANNEX_B: u32 = 1;
pub const XRGB8888: u32 = 2;
pub const HARDWARE: u32 = 4;
pub const REQUIRED: u32 = AVC420_ANNEX_B | XRGB8888 | HARDWARE;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub struct Caps {
    /// Bits set only after querying the current adapter and encoder.
    pub flags: u32,
    pub max_width: u32,
    pub max_height: u32,
}

impl Caps {
    pub fn supports(self, width: u32, height: u32) -> bool {
        (self.flags & REQUIRED) == REQUIRED
            && width != 0
            && height != 0
            && width % 16 == 0
            && height % 16 == 0
            && width <= self.max_width
            && height <= self.max_height
    }
}

/// On success, query/encode return 0 and open returns an owned context.
/// Other results denote unsupported hardware, setup failure or a lost
/// device, respectively. All work must complete before encode returns.
#[repr(C)]
pub struct Provider {
    pub version: u32,
    pub size: u32,
    pub query: unsafe extern "C" fn(caps: *mut Caps) -> i32,
    /// Dimensions include right and bottom padding. No B-frames or reordering.
    pub open: unsafe extern "C" fn(width: u32, height: u32, qp: u32) -> *mut c_void,
    /// Input dimensions are visible pixels. The provider extends the last
    /// valid row/column for padding. Stride is measured in pixels. Output
    /// is exactly one Annex B access unit. Key frames include SPS and PPS.
    pub encode: unsafe extern "C" fn(
        context: *mut c_void,
        xrgb: *const u32,
        width: u32,
        height: u32,
        stride: usize,
        force_idr: u32,
        dst: *mut u8,
        capacity: usize,
        written: *mut usize,
    ) -> i32,
    pub close: unsafe extern "C" fn(context: *mut c_void),
}
