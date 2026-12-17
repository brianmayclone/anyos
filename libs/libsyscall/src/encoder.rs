//! Native hardware session, owned by a single address space.
use crate::{encode::*, syscall5, video::VERSION, SYS_GPU_VIDEO};

/// Present only after an explicit boot-time RAM test.
pub fn stage_report() -> Option<[u32; 2]> {
    let mut bytes = [0u8; STAGE_BYTES];
    let len = syscall5(
        SYS_GPU_VIDEO,
        QUERY as u64,
        STAGE_REPORT as u64,
        bytes.as_mut_ptr() as u64,
        STAGE_BYTES as u64,
        VERSION as u64,
    );
    if len != STAGE_BYTES as u64 {
        return None;
    }
    Some([
        u32::from_le_bytes(bytes[..4].try_into().ok()?),
        u32::from_le_bytes(bytes[4..].try_into().ok()?),
    ])
}

pub fn adapter(index: u32) -> Option<Info> {
    let mut bytes = [0u8; INFO_BYTES];
    let status = syscall5(
        SYS_GPU_VIDEO,
        QUERY as u64,
        index as u64,
        bytes.as_mut_ptr() as u64,
        INFO_BYTES as u64,
        VERSION as u64,
    );
    if status != INFO_BYTES as u64 {
        return None;
    }
    Info::from_bytes(&bytes)
}

pub fn adapters() -> impl Iterator<Item = Info> {
    (0..MAX_ADAPTERS).map_while(adapter)
}

pub struct Stream {
    handle: u32,
    shape: Shape,
}

impl Stream {
    pub fn open(width: u32, height: u32) -> Option<Self> {
        let shape = Shape::new(width, height)?;
        for info in adapters().filter(|info| info.caps.supports(width, height)) {
            let id = syscall5(
                SYS_GPU_VIDEO,
                OPEN as u64,
                info.location as u64,
                width as u64,
                height as u64,
                VERSION as u64,
            );
            if id > 0 && id < u32::MAX as u64 {
                return Some(Self {
                    handle: id as u32,
                    shape,
                });
            }
        }
        None
    }

    /// Encode one packed frame and borrow the initialized packet.
    pub fn encode<'a>(
        &mut self,
        frame: &[u32],
        force_key: bool,
        out: &'a mut [u8],
    ) -> Option<&'a [u8]> {
        let n = unsafe { self.encode_raw(frame, force_key, out.as_mut_ptr(), out.len()) }?;
        out.get(..n)
    }

    /// The kernel fills only the reported prefix of a possibly uninitialized output buffer.
    /// # Safety
    /// The output pointer is writable for capacity bytes and does not overlap input.
    pub unsafe fn encode_raw(
        &mut self,
        frame: &[u32],
        force_key: bool,
        out: *mut u8,
        capacity: usize,
    ) -> Option<usize> {
        if frame.len() != self.shape.pixels() || capacity < self.shape.max_packet() {
            return None;
        }
        let len = syscall5(
            SYS_GPU_VIDEO,
            SUBMIT as u64,
            self.handle as u64,
            frame.as_ptr() as u64,
            out as u64,
            ((self.shape.max_packet() as u64) << 32) | force_key as u64,
        );
        (len != 0 && len <= self.shape.max_packet() as u64).then_some(len as usize)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        syscall5(SYS_GPU_VIDEO, CLOSE as u64, self.handle as u64, 0, 0, 0);
    }
}
