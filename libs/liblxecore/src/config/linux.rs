//! Debian paths follow the configured guest, including an existing amd64 root on ARM.
#[cfg(target_arch = "aarch64")]
pub(super) const DEFAULT_APT_ARCH: &str = "arm64";
#[cfg(not(target_arch = "aarch64"))]
pub(super) const DEFAULT_APT_ARCH: &str = "amd64";

pub(crate) struct LinuxPaths {
    pub lib: &'static str,
    pub usr_lib: &'static str,
    pub nss: &'static str,
    pub interp_dir: &'static str,
    pub interp: &'static str,
    pub loader: &'static str,
    pub loader_name: &'static str,
    pub libc: &'static str,
    pub pam: &'static str,
    pub pam_misc: &'static str,
    pub pamc: &'static str,
}

macro_rules! layout {
    ($triplet:literal, $interp:literal, $name:literal) => {
        LinuxPaths {
            lib: concat!("/lib/", $triplet),
            usr_lib: concat!("/usr/lib/", $triplet),
            nss: concat!("/usr/lib/", $triplet, "/libnss_lxe.so.2"),
            interp_dir: $interp,
            interp: concat!($interp, "/", $name),
            loader: concat!("/lib/", $triplet, "/", $name),
            loader_name: $name,
            libc: concat!("/lib/", $triplet, "/libc.so.6"),
            pam: concat!("/lib/", $triplet, "/libpam.so.0"),
            pam_misc: concat!("/lib/", $triplet, "/libpam_misc.so.0"),
            pamc: concat!("/lib/", $triplet, "/libpamc.so.0"),
        }
    };
}

const AMD64: LinuxPaths = layout!("x86_64-linux-gnu", "/lib64", "ld-linux-x86-64.so.2");
#[cfg(target_arch = "aarch64")]
const ARM64: LinuxPaths = layout!("aarch64-linux-gnu", "/lib", "ld-linux-aarch64.so.1");

pub(crate) fn paths(_arch: &str) -> &'static LinuxPaths {
    #[cfg(target_arch = "aarch64")]
    if _arch == "arm64" {
        return &ARM64;
    }
    &AMD64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_amd64() {
        let p = paths("amd64");
        assert_eq!(p.interp_dir, "/lib64");
        assert_eq!(p.interp, "/lib64/ld-linux-x86-64.so.2");
        assert_eq!(p.loader, "/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2");
        assert_eq!(p.usr_lib, "/usr/lib/x86_64-linux-gnu");
    }

    #[cfg(target_arch = "aarch64")]
    #[test]
    fn arm64_default() {
        assert_eq!(DEFAULT_APT_ARCH, "arm64");
        let p = paths(DEFAULT_APT_ARCH);
        assert_eq!(p.interp_dir, "/lib");
        assert_eq!(p.interp, "/lib/ld-linux-aarch64.so.1");
        assert_eq!(p.loader, "/lib/aarch64-linux-gnu/ld-linux-aarch64.so.1");
        assert_eq!(p.libc, "/lib/aarch64-linux-gnu/libc.so.6");
        assert_eq!(p.pam, "/lib/aarch64-linux-gnu/libpam.so.0");
        assert_eq!(p.nss, "/usr/lib/aarch64-linux-gnu/libnss_lxe.so.2");
    }
}
