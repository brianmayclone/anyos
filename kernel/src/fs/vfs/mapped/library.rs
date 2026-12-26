//! Windows libraries whose large sections are read on first access. A library
//! has been moved to its address in memory, so what is read later must come from
//! the same file. Before somebody overwrites it, the rest is loaded.
use super::*;
use crate::memory::virtual_mem::file_cow;

/// Entries that are libraries. Without any, opening a file asks for nothing.
pub(super) static COUNT: AtomicUsize = AtomicUsize::new(0);

pub(super) const FIRST: u32 = 0x2f0b_4c47;

pub(super) fn tag(first: u32, path: &str) -> u32 {
    path.bytes().fold(first, |hash, b| (hash ^ b.to_ascii_lowercase() as u32).wrapping_mul(0x0100_0193))
}

/// The entry for a library, for as long as somebody has it mapped. None if it
/// has to be loaded at once, see `of`, or if the file is not the same any more.
pub(crate) fn library(slot: FileDescriptor, size: u64, layout: Layout) -> Option<Arc<MappedFile>> {
    arranged(slot, Some(layout)).filter(|file| file.size == size && !file.outdated.load(Ordering::Acquire))
}

/// Somebody opens this file to write, or cuts it off. Programs that run with
/// it keep the content they have started with.
pub(in crate::fs::vfs) fn finish(path: &str) {
    if COUNT.load(Ordering::Acquire) == 0 {
        return;
    }
    let tag = tag(FIRST, path);
    let used: Vec<_> = FILES.lock().iter()
        .filter(|file| file.tag == tag && file.is_library() && Arc::strong_count(file) > 1)
        .cloned().collect();
    for file in used {
        // From now on nobody gives pages up to save memory.
        file.whole.store(true, Ordering::Release);
        if !file.outdated.load(Ordering::Acquire) && !file_cow::keep_all(&file) {
            file.whole.store(false, Ordering::Release);
            crate::serial_println!("[memory] {} is overwritten while in use and not loaded", path);
        }
    }
}
