// SPDX-License-Identifier: MIT
//! Private data from the half of a driver in the program to its half in the
//! kernel. Only the driver knows what it means, so it is only for tests until
//! drivers were tried with it, see the feature display-escape-test.
use super::{Engine, Error, Function, Ground, Result, INVALID};
use alloc::vec::Vec;

/// `D3DDDI_ESCAPEFLAGS`: HardwareAccess excludes DeviceStatusQuery and
/// ChangeFrameLatency. The runtime answers those two itself.
const HARDWARE: u32 = 1;
const OF_RUNTIME: u32 = 2 | 4;

/// `DXGKARG_ESCAPE`
#[repr(C)]
struct Arguments {
    device: u64,
    flags: u32,
    private: u64,
    private_bytes: u32,
    context: u64,
    process: u64,
}
const _: () = assert!(size_of::<Arguments>() == 48);

impl<G: Ground> Engine<G> {
    /// `program`: none if it has no device yet. `device`: whether it names it.
    /// `data` is a copy, which the driver may change. Its size stays.
    ///
    /// All calls of a driver come from the control thread, one after the other,
    /// so none of them needs more for HardwareAccess. The card itself may work.
    pub fn escape(&mut self, program: Option<u32>, device: bool, context: Option<u32>, flags: u32, data: &mut [u8]) -> Result<()> {
        if self.off {
            return Err(Error::Off);
        }
        if flags & OF_RUNTIME != 0 || flags & !HARDWARE & !8 != 0 {
            return Err(INVALID);
        }
        let mut arguments = Arguments { device: 0, flags, private: 0, private_bytes: data.len() as u32, context: 0, process: 0 };
        if let Some(program) = program {
            let p = self.program(program)?;
            arguments.process = p.process;
            arguments.device = if device { p.device } else { 0 };
            if let Some(context) = context {
                arguments.context = p.contexts.get(&context).ok_or(INVALID)?.handle;
            }
        } else if device || context.is_some() {
            return Err(INVALID);
        }
        // Aligned for every structure that a driver may have in it
        let mut copy: Vec<u128> = alloc::vec![0; data.len().div_ceil(16)];
        // SAFETY: as many bytes as `data` has fit in there.
        let bytes = unsafe { core::slice::from_raw_parts_mut(copy.as_mut_ptr().cast::<u8>(), data.len()) };
        bytes.copy_from_slice(data);
        if !bytes.is_empty() {
            arguments.private = bytes.as_mut_ptr() as u64;
        }
        self.open_call(Function::Escape, self.adapter, &raw mut arguments as u64)?;
        data.copy_from_slice(bytes);
        Ok(())
    }
}
