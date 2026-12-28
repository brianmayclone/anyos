//! This processor runs programs for x64 itself.

#[derive(Default)]
pub(in crate::syscall::windows) struct Host;

impl Host {
    pub(in crate::syscall::windows) fn program(&self, _: u64) -> Option<(u64, u64)> {
        None
    }

    pub(in crate::syscall::windows) fn stack(&self, _: u64) -> Option<(u64, u64)> {
        None
    }

    #[inline(always)]
    pub(in crate::syscall::windows) fn code(&self, _: u64) -> bool {
        false
    }
}
