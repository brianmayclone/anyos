// SPDX-License-Identifier: MIT
//! Host dependencies for the NT registry query table reader.
pub mod memory {
    pub fn allocate(bytes: usize) -> *mut u8 {
        vec![0u8; bytes].leak().as_mut_ptr()
    }
}
pub mod trace {
    pub fn on() -> bool { false }
}

macro_rules! call {
    ($f:expr, $name:expr, $kind:expr, $data:expr, $bytes:expr, $context:expr, $target:expr) => {{
        let run: unsafe extern "win64" fn(u64, u32, u64, u32, u64, u64) -> u32 =
            core::mem::transmute($f);
        run($name, $kind, $data, $bytes, $context, $target)
    }};
}
pub(crate) use call;
