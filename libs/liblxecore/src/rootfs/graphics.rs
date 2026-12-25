//! Linux programs find the Vulkan library of anyOS without any setting.
//! See docs/lxe/vulkan.md.

use super::{copy_file, file_size, linux_path_in_rootfs, path_exists, read_text_file, write_bytes_atomic};
use anyos_std::fs;

/// Comes with anyOS if its build has the graphics service.
const SHIPPED: &str = "/System/share/lxe/vulkan/libvulkan_anyos.so";
const SHIPPED_ENTRY: &str = "/System/share/lxe/vulkan/anyos.x86_64.json";
/// Packages do not write below /usr/local, but the Vulkan loader reads there.
const LIBRARY: &str = "/usr/local/lib/anyos/libvulkan_anyos.so";
const ENTRY: &str = "/usr/local/share/vulkan/icd.d/anyos.x86_64.json";
/// Debian's driver for the processor. Its package brings all libraries that
/// ours needs, and it stays in place for the case that ours does not open.
const DEBIAN: &str = "/usr/lib/x86_64-linux-gnu/libvulkan_lvp.so";

/// Called at every program start, so it only reads while nothing changed.
pub(crate) fn refresh(rootfs: &str) {
    let entry = linux_path_in_rootfs(rootfs, ENTRY);
    let shipped = read_text_file(SHIPPED_ENTRY)
        .filter(|_| path_exists(SHIPPED) && path_exists(&linux_path_in_rootfs(rootfs, DEBIAN)));
    let Some(shipped) = shipped else {
        // The loader reports an entry whose library does not load.
        if path_exists(&entry) {
            let _ = fs::unlink(&entry);
        }
        return;
    };
    // The entry names the build of the library, and it is written last.
    let library = linux_path_in_rootfs(rootfs, LIBRARY);
    if file_size(&library) == file_size(SHIPPED) && read_text_file(&entry).as_deref() == Some(shipped.as_str()) {
        return;
    }
    if !copy_file(SHIPPED, &library) {
        return;
    }
    let _ = fs::chmod(&library, crate::posix::encode(0o755, false));
    if write_bytes_atomic(&entry, shipped.as_bytes()) {
        let _ = fs::chmod(&entry, crate::posix::encode(0o644, false));
    }
}
