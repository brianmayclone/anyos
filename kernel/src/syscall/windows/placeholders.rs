//! Validate both in/out arguments before changing a placeholder. Restoring
//! a replacement may discard its data, so neither result may point into it.
use super::{STATUS_ACCESS_VIOLATION, STATUS_INVALID_PARAMETER};

pub(super) fn writable(base_ptr: u64, size_ptr: u64, base: u64, size: u64) -> bool {
    use crate::syscall::handlers::helpers::is_user_range_writable;
    let valid = |p: u64| {
        is_user_range_writable(p, 8)
            && (base == 0
                || p.saturating_add(8) <= base
                || (p >= base.saturating_add(size) && (size != 0 || !in_region(p, base))))
    };
    valid(base_ptr) && valid(size_ptr)
}

pub(super) fn arguments(
    base_ptr: u64,
    size_ptr: u64,
    base: u64,
    size: u64,
    replace: bool,
    narrow: bool,
) -> Result<(), u32> {
    if narrow || base & (if replace { 4095 } else { 65535 }) != 0 || size & 4095 != 0 {
        return Err(STATUS_INVALID_PARAMETER);
    }
    if !writable(base_ptr, size_ptr, base, size) {
        return Err(STATUS_ACCESS_VIOLATION);
    }
    Ok(())
}

fn in_region(p: u64, base: u64) -> bool {
    crate::task::scheduler::current_thread_page_directory()
        .and_then(|pd| crate::memory::vma::reservation::query(pd, p & !4095))
        .is_some_and(|region| region.0 == base)
}
