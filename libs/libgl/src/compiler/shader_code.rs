// SPDX-License-Identifier: MIT
//! Private pages for one linked shader. The emitter's Vec may share heap
//! pages with other data or live in a non-executable anonymous mapping.

use super::JitFn;
use crate::syscall;

pub struct JitCode {
    base: u64,
    len: u32,
}

impl JitCode {
    pub(super) fn publish(bytes: &[u8]) -> Option<Self> {
        let len = u32::try_from(bytes.len()).ok()?;
        if len == 0 {
            return None;
        }
        // Both mapping calls round the same byte count up to whole pages.
        let base = syscall::mmap(len);
        if base == 0 || base == u64::MAX || base == u32::MAX as u64 {
            return None;
        }
        let code = Self { base, len };
        // SAFETY: this new writable mapping covers the complete shader,
        // including its constant pool. It is disjoint from the emitter.
        unsafe {
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), base as *mut u8, bytes.len());
        }
        // Publish only after the mapping is read-only and executable.
        // On refusal Drop releases it and the caller keeps the interpreter.
        syscall::protect_code(base, len).then_some(code)
    }

    /// The program owns the entry until all queued draws have finished.
    #[inline]
    pub fn as_fn(&self) -> JitFn {
        // SAFETY: only the JIT emitter publishes code, using the JitFn ABI.
        unsafe { core::mem::transmute(self.base as *const u8) }
    }

    pub fn code_len(&self) -> usize {
        self.len as usize
    }
}

impl Drop for JitCode {
    fn drop(&mut self) {
        syscall::munmap(self.base, self.len);
    }
}
