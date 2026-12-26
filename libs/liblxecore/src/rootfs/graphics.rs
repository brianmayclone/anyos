//! Linux programs find the Vulkan library of anyOS without any setting.
//! See docs/lxe/vulkan.md.

use super::{copy_file, file_size, linux_path_in_rootfs, path_exists, read_text_file, write_bytes_atomic};
use anyos_std::fs;

/// The library for one kind of program. Each comes and goes on its own.
struct Library {
    /// Comes with anyOS if its build has the graphics service.
    shipped: &'static str,
    shipped_entry: &'static str,
    /// Packages do not write below /usr/local, but the Vulkan loader reads there.
    library: &'static str,
    entry: &'static str,
    /// Debian's driver for the processor. Its package brings all libraries that
    /// ours needs, and it stays in place for the case that ours does not open.
    debian: &'static str,
}

const LIBRARIES: [Library; 2] = [
    Library {
        shipped: "/System/share/lxe/vulkan/libvulkan_anyos.so",
        shipped_entry: "/System/share/lxe/vulkan/anyos.x86_64.json",
        library: "/usr/local/lib/anyos/libvulkan_anyos.so",
        entry: "/usr/local/share/vulkan/icd.d/anyos.x86_64.json",
        debian: "/usr/lib/x86_64-linux-gnu/libvulkan_lvp.so",
    },
    Library {
        shipped: "/System/share/lxe/vulkan/i386/libvulkan_anyos.so",
        shipped_entry: "/System/share/lxe/vulkan/i386/anyos.i686.json",
        library: "/usr/local/lib/anyos/i386/libvulkan_anyos.so",
        entry: "/usr/local/share/vulkan/icd.d/anyos.i686.json",
        debian: "/usr/lib/i386-linux-gnu/libvulkan_lvp.so",
    },
];

/// Called at every program start, so it only reads while nothing changed.
pub(crate) fn refresh(rootfs: &str) {
    for library in &LIBRARIES {
        library.refresh(rootfs);
    }
}

impl Library {
    fn refresh(&self, rootfs: &str) {
        let entry = linux_path_in_rootfs(rootfs, self.entry);
        // Most systems have no packages of 32 bits, so ask for those first.
        let wanted = path_exists(&linux_path_in_rootfs(rootfs, self.debian)) && path_exists(self.shipped);
        let Some(shipped) = wanted.then(|| read_text_file(self.shipped_entry)).flatten() else {
            // The loader reports an entry whose library does not load.
            if path_exists(&entry) {
                let _ = fs::unlink(&entry);
            }
            return;
        };
        // The entry names the build of the library, and it is written last.
        let library = linux_path_in_rootfs(rootfs, self.library);
        if file_size(&library) == file_size(self.shipped) && read_text_file(&entry).as_deref() == Some(shipped.as_str()) {
            return;
        }
        if !copy_file(self.shipped, &library) {
            return;
        }
        let _ = fs::chmod(&library, crate::posix::encode(0o755, false));
        if write_bytes_atomic(&entry, shipped.as_bytes()) {
            let _ = fs::chmod(&entry, crate::posix::encode(0o644, false));
        }
    }
}
