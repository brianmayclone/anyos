//! Prepare a user destination outside the queue lock. The available byte
//! count can change while a file-backed page is brought into memory.
use crate::syscall::handlers::helpers::{copy_to_user_bytes, is_user_range_writable};

pub(super) struct Output {
    address: u64,
    ready: usize,
    requested: usize,
}

impl Output {
    /// Each attempt must recheck the endpoint and queue, and leave the
    /// queue unchanged if copy() fails. No guard survives the callback.
    pub(super) fn run<T>(address: u64, mut attempt: impl FnMut(&mut Self) -> Result<T, u32>) -> Result<T, u32> {
        let mut output = Self { address, ready: 0, requested: 0 };
        loop {
            let result = attempt(&mut output);
            if output.requested <= output.ready {
                return result;
            }
            if !is_user_range_writable(address, output.requested as u64) {
                return Err(998);
            }
            output.ready = output.requested;
        }
    }

    pub(super) fn copy(&mut self, data: &[u8], limit: usize) -> Result<(), u32> {
        if data.len() > limit {
            return Err(998);
        }
        if data.len() > self.ready {
            self.requested = data.len();
            return Err(998);
        }
        // Recheck the mapping in case a sibling unmapped or protected it.
        if !data.is_empty() && !copy_to_user_bytes(self.address, data, limit) {
            return Err(998);
        }
        Ok(())
    }
}
