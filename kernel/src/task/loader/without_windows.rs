//! No cached Windows images until ARM64 can start a Windows process.
pub(crate) fn forget(_path: &str) {}
pub(crate) fn reclaim() -> bool {
    false
}
