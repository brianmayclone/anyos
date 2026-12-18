//! Fast, read-only checks for the manager. A fresh image already contains
//! usr/local/bin/lxe-user, which alone is not a Linux installation.
use anyos_std::{format, fs};
use liblxecore::{config::LxeConfig, readiness};

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Installation {
    Empty,
    Partial,
    Ready,
}

pub fn inspect() -> Installation {
    let cfg = LxeConfig::load();
    if readiness::shell_availability(&cfg).is_ready() {
        return Installation::Ready;
    }
    for path in [
        "etc/debian_version",
        "usr/bin/apt",
        "usr/bin/dash",
        "bin/dash",
        "var/lib/dpkg/status",
    ] {
        // lxed creates an empty dpkg status file before the first installation.
        let mut st = [0; 7];
        if fs::stat(&format!("{}/{}", cfg.rootfs, path), &mut st) == 0 && st[1] > 0 {
            return Installation::Partial;
        }
    }
    Installation::Empty
}
