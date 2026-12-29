//! The small Linux programs of anyOS inside the Linux environment: sound, the
//! symbols in the menu bar, the keyring. An update of anyOS leaves everything
//! below /System/var alone, so it brings them in a second place, and they are
//! taken from there.

use super::{copy_file, file_size, linux_path_in_rootfs, path_exists};
use alloc::vec;
use anyos_std::fs::{self, Read};

const SHIPPED: &str = "/System/share/lxe/helpers";

const FILES: [(&str, &str, u16); 12] = [
    ("lxe-user", "/usr/local/bin", 0o755),
    ("lxe-tray", "/usr/local/bin", 0o755),
    ("lxe-tray-session", "/usr/local/bin", 0o755),
    ("lxe-sound", "/usr/local/bin", 0o755),
    ("lxe-secrets", "/usr/local/bin", 0o755),
    ("lxe-grid", "/usr/local/bin", 0o755),
    ("xdg-open", "/usr/local/bin", 0o755),
    ("anyos-browser.desktop", "/usr/local/share/applications", 0o644),
    ("mimeapps.list", "/usr/local/share/applications", 0o644),
    ("org.freedesktop.secrets.service", "/usr/local/share/dbus-1/services", 0o644),
    ("libasound_module_pcm_anyos.so", "/usr/local/lib", 0o644),
    ("libnss_lxe.so.2", "/usr/lib/x86_64-linux-gnu", 0o644),
];

/// Called when lxed starts, before any Linux program does.
pub(crate) fn refresh(rootfs: &str) {
    for (name, folder, mode) in FILES {
        let shipped = alloc::format!("{}/{}", SHIPPED, name);
        // A build without the libraries of Linux has only some of them.
        if !path_exists(&shipped) {
            continue;
        }
        let path = linux_path_in_rootfs(rootfs, &alloc::format!("{}/{}", folder, name));
        if !same_content(&shipped, &path) {
            // The old file stays whole until the new one is complete, also
            // when the disk is full. Without it, the next start tries again.
            let new = alloc::format!("{}.anyos-new", path);
            let ready = copy_file(&shipped, &new)
                && fs::chmod(&new, crate::posix::encode(mode, false)) == 0
                && fs::rename(&new, &path) == 0;
            if !ready {
                let _ = fs::unlink(&new);
                anyos_std::println!("lxed: could not renew {}", path);
            }
        }
        // The installer copies files without the permission to execute them.
        let _ = fs::chmod(&path, crate::posix::encode(mode, false));
    }
}

fn same_content(one: &str, other: &str) -> bool {
    if file_size(one) != file_size(other) {
        return false;
    }
    let (Ok(mut one), Ok(mut other)) = (fs::File::open(one), fs::File::open(other)) else {
        return false;
    };
    let (mut a, mut b) = (vec![0u8; 32 * 1024], vec![0u8; 32 * 1024]);
    loop {
        match (one.read(&mut a), other.read(&mut b)) {
            (Ok(0), Ok(0)) => return true,
            (Ok(n), Ok(m)) if n == m && a[..n] == b[..n] => {}
            _ => return false,
        }
    }
}
