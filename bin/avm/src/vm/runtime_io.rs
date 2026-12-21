const PAGE_SIZE: usize = 0x1000;
const MIN_GUEST_MEMORY_MB: usize = 16;

pub(super) fn align_guest_memory_size(memory_mb: u32) -> usize {
    let requested = (memory_mb as usize).max(MIN_GUEST_MEMORY_MB) * 1024 * 1024;
    (requested + (PAGE_SIZE - 1)) & !(PAGE_SIZE - 1)
}
