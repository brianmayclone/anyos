//! Debugging of Windows programs needs registers in the layout of ARM64.
//! Until then nobody can attach, and nothing is reported.

pub(super) const SERVICE: u32 = 0x0325;

pub(super) fn active() -> bool {
    false
}

/// Stops by a debugger, which SuspendThread does not count.
pub(super) fn holds(_pd: u64) -> u32 {
    0
}

pub(super) fn thread_started(_tid: u32, _teb: u64, _start: u64) {}
pub(super) fn library_loaded(_base: u64) {}
pub(super) fn library_unloaded(_base: u64) {}
pub(super) fn thread_ends(_code: u32) {}
pub(super) fn output(_text: u64, _units: usize, _wide: bool) {}
pub(super) fn process_ended(_pd: u64) {}
pub(super) fn owner_ended(_pd: u64) {}
pub(super) fn owns(_pd: u64) -> bool {
    false
}

pub(super) fn service(_op: u64, _first: u64, _second: u64, _third: u64) -> u64 {
    super::write_user_u32(super::last_error_address(), 50); // ERROR_NOT_SUPPORTED
    0
}
