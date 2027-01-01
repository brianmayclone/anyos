//! The small Linux programs of anyOS inside the Linux environment: sound, the
//! symbols in the menu bar, the keyring, and its fonts. An update of anyOS leaves everything
//! below /System/var alone, so it brings them in a second place, and they are
//! taken from there.

use super::{copy_file, ensure_rootfs_file, file_size, linux_path_in_rootfs, path_exists};
use alloc::vec;
use anyos_std::fs::{self, Read};

const SHIPPED: &str = "/System/share/lxe/helpers";

const FILES: [(&str, &str, u16); 15] = [
    ("lxe-user", "/usr/local/bin", 0o755),
    ("aos", "/usr/local/bin", 0o755),
    ("lxe-tray", "/usr/local/bin", 0o755),
    ("lxe-tray-session", "/usr/local/bin", 0o755),
    ("lxe-sound", "/usr/local/bin", 0o755),
    ("lxe-secrets", "/usr/local/bin", 0o755),
    ("lxe-grid", "/usr/local/bin", 0o755),
    ("xdg-open", "/usr/local/bin", 0o755),
    ("anyos-browser.desktop", "/usr/local/share/applications", 0o644),
    ("anyos-installer.desktop", "/usr/local/share/applications", 0o644),
    ("mimeapps.list", "/usr/local/share/applications", 0o644),
    ("org.freedesktop.secrets.service", "/usr/local/share/dbus-1/services", 0o644),
    ("libasound_module_pcm_anyos.so", "/usr/local/lib", 0o644),
    ("libnss_lxe.so.2", "/usr/lib/x86_64-linux-gnu", 0o644),
    ("52-anyos-fonts.conf", "/etc/fonts/conf.d", 0o644),
];

/// Linux programs do not see the folder with the fonts of anyOS. The rule in
/// 52-anyos-fonts.conf names these families and this place.
const FONTS: [&str; 5] =
    ["inter-regular.ttf", "inter-bold.ttf", "inter-italic.ttf", "inter-light.ttf", "jetbrains-mono.ttf"];
const FONTS_LINUX: &str = "/usr/local/share/anyos-fonts";

/// Called when lxed starts, before any Linux program does.
pub(crate) fn refresh(rootfs: &str) {
    for name in FONTS {
        bring(rootfs, "/System/fonts", name, FONTS_LINUX, 0o644);
    }
    for (name, folder, mode) in FILES {
        bring(rootfs, SHIPPED, name, folder, mode);
    }
    link_which(rootfs);
    list_shells(rootfs);
}

/// The `xdg-open` of Debian finds programs with `which`. Debian makes this link
/// in a setup script of debianutils that the image has never run.
fn link_which(rootfs: &str) {
    const LINKS: [(&str, &str); 2] =
        [("/etc/alternatives/which", "/usr/bin/which.debianutils"), ("/usr/bin/which", "/etc/alternatives/which")];
    if !path_exists(&linux_path_in_rootfs(rootfs, LINKS[0].1)) {
        return;
    }
    for (link, target) in LINKS {
        // Fails if there is one, which stays as it is.
        let _ = fs::symlink(target, &linux_path_in_rootfs(rootfs, link));
    }
}

/// Packages such as tmux and zsh add themselves to this list, and `apt-get`
/// fails without it. The same setup script would create it, with these lines.
/// Also called after an installation: debianutils comes with the first one,
/// long after lxed has started.
pub(super) fn list_shells(rootfs: &str) {
    const SHELLS: &[u8] = b"# /etc/shells: valid login shells\n/bin/sh\n/usr/bin/sh\n/bin/bash\n/usr/bin/bash\n/bin/rbash\n/usr/bin/rbash\n/bin/dash\n/usr/bin/dash\n";
    if path_exists(&linux_path_in_rootfs(rootfs, "/usr/share/debianutils/shells")) {
        ensure_rootfs_file(rootfs, "/etc/shells", SHELLS, 0o644);
    }
}

fn bring(rootfs: &str, from: &str, name: &str, folder: &str, mode: u16) {
    let shipped = alloc::format!("{}/{}", from, name);
    // A build without the libraries of Linux has only some of them.
    if !path_exists(&shipped) {
        return;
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
