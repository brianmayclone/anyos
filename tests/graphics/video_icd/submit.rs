// SPDX-License-Identifier: MIT
//! Feed the Rust buffers into the same Win64 transport used by voutput.exe.
//! The C side provides a synthetic context only, with no adapter or driver.
use crate::Result;
use core::marker::PhantomData;
use core::sync::atomic::{AtomicBool, Ordering};

static IN_USE: AtomicBool = AtomicBool::new(false);

#[repr(C)]
struct Payload<'a> {
    kind: u32,
    data: *const u8,
    size: u32,
    borrow: PhantomData<&'a [u8]>,
}

const _: () = assert!(core::mem::size_of::<Payload>() == 24);

unsafe extern "C" {
    fn anyos_dxva_submit_model(actual: *const Payload, expected: *const Payload, count: u32)
        -> i32;
}

fn buffers<const N: usize>(parts: [(u32, &[u8]); N]) -> Result<[Payload<'_>; N]> {
    if parts.iter().any(|(_, b)| b.is_empty() || b.len() > 65536) {
        return Err("DXVA fixture exceeds model buffer limits");
    }
    Ok(parts.map(|(kind, bytes)| Payload {
        kind,
        data: bytes.as_ptr(),
        size: bytes.len() as u32,
        borrow: PhantomData,
    }))
}

/// Each tuple contains the D3D11 buffer type, the parser output and the
/// independently packed reference. Only AVC requires the matrix here.
pub(super) fn check<const N: usize>(parts: [(u32, &[u8], &[u8]); N]) -> Result<()> {
    let actual = buffers(parts.map(|(kind, bytes, _)| (kind, bytes)))?;
    let expected = buffers(parts.map(|(kind, _, bytes)| (kind, bytes)))?;
    // The C model has one scratch buffer shared by all profiles.
    if IN_USE.swap(true, Ordering::Acquire) {
        return Err("DXVA model in use");
    }
    // SAFETY: Both arrays contain N Win64 Payload records. All slices remain
    // readable for the synchronous check. The model retains no pointers.
    let result = unsafe { anyos_dxva_submit_model(actual.as_ptr(), expected.as_ptr(), N as u32) };
    IN_USE.store(false, Ordering::Release);
    if result != 1 {
        return Err("DXVA submission or final buffer cleanup mismatch");
    }
    Ok(())
}
