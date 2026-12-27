use alloc::string::String;

#[derive(Clone)]
pub struct PackageInfo {
    pub package: String,
    pub version: String,
    pub filename: String,
    pub size: usize,
    pub installed_bytes: Option<usize>,
    /// In hexadecimal, empty if the source of the package names none.
    pub sha256: String,
    pub depends: String,
    pub pre_depends: String,
}

pub struct ElfDiag {
    pub i386: bool,
    #[cfg(target_arch = "aarch64")]
    pub aarch64: bool,
    pub entry: u64,
    pub is_dyn: bool,
    pub interp_path: Option<String>,
}

/// Debian Size is a byte count. Installed-Size is a KiB estimate.
pub(crate) fn installed_bytes(value: &str) -> Option<usize> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse::<usize>().ok()?.checked_mul(1024)
}

#[derive(Default)]
pub(crate) struct Estimate {
    pub known: usize,
    pub incomplete: bool,
}

impl Estimate {
    pub fn add(&mut self, size: Option<usize>) {
        match size {
            None => self.incomplete = true,
            Some(n) => match self.known.checked_add(n) {
                Some(sum) => self.known = sum,
                None => {
                    self.known = usize::MAX;
                    self.incomplete = true;
                }
            },
        }
    }
}

pub(crate) fn mount_for<'a>(list: &'a str, path: &str) -> Option<&'a str> {
    list.lines()
        .filter_map(|line| line.split_once('\t').map(|(mount, _)| mount))
        .filter(|m| {
            !m.is_empty()
                && path
                    .strip_prefix(m)
                    .is_some_and(|tail| *m == "/" || tail.is_empty() || tail.starts_with('/'))
        })
        .max_by_key(|m| m.len())
}

/// The files and directories to store under a different name, because the
/// target volume folds their names into the one of another entry of the same
/// directory in the package. Which one keeps its name does not depend on the
/// order of the archive.
pub(crate) fn case_variants(
    mounts: &str,
    root: &str,
    entries: u32,
    path: impl Fn(u32) -> Option<String>,
) -> alloc::collections::BTreeSet<u32> {
    let key = |name: &str| {
        let (dir, last) = name.rsplit_once('/').unwrap_or(("", name));
        alloc::format!("{dir}/{}", last.to_ascii_lowercase())
    };
    let mut keepers = alloc::collections::BTreeMap::new();
    let mut variants = alloc::collections::BTreeSet::new();
    for index in 0..entries {
        let Some(name) = path(index) else { continue };
        let Some(first) = keepers.insert(key(&name), index) else { continue };
        let Some(previous) = path(first) else { continue };
        if name == previous {
            continue;
        }
        let Some(mount) = mount_for(mounts, &alloc::format!("{root}/{name}")) else { continue };
        if mount_for(mounts, &alloc::format!("{root}/{previous}")) == Some(mount)
            && mounts.lines().any(|line| {
                let mut fields = line.split('\t');
                fields.next() == Some(mount) && matches!(fields.next(), Some("exfat" | "fat16"))
            })
        {
            if previous < name {
                keepers.insert(key(&name), first);
                variants.insert(index);
            } else {
                variants.insert(first);
            }
        }
    }
    variants
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installed_estimates_preserve_unknowns_and_detect_overflows() {
        assert_eq!(installed_bytes("0"), Some(0));
        assert_eq!(installed_bytes("128"), Some(131072));
        for value in ["", "-1", "+1", "3.5", "22 KiB", "18446744073709551616"] {
            assert_eq!(installed_bytes(value), None);
        }
        assert_eq!(installed_bytes(&usize::MAX.to_string()), None);
        let mut total = Estimate::default();
        total.add(None);
        total.add(Some(4096));
        assert!(total.incomplete);
        assert_eq!(total.known, 4096);
        let mut huge = Estimate::default();
        huge.add(Some(usize::MAX));
        huge.add(Some(1));
        assert!(huge.incomplete);
        assert_eq!(huge.known, usize::MAX);
    }
    #[test]
    fn variants_follow_the_target_mount() {
        let mounts = "/\texfat\t0\n/root/usr\tntfs\t1\n/root/usr/lib\tfat16\t2\n";
        let check = |root, files: &[&str]| {
            case_variants(mounts, root, files.len() as u32, |i| Some(files[i as usize].into()))
                .into_iter().collect::<alloc::vec::Vec<_>>()
        };
        let files = ["Xpaint.h", "other", "xpaint.h"];
        assert_eq!(check("/root", &files), [2]);
        assert_eq!(check("/root", &["xpaint.h", "other", "Xpaint.h"]), [0]);
        assert_eq!(check("/root", &["ab", "AB", "Ab"]), [0, 2]);
        assert!(check("/root/usr", &files).is_empty());
        assert_eq!(check("/root", &["usr/lib/a", "usr/lib/A"]), [0]);
        assert!(check("/root", &["file", "file", "dir/File"]).is_empty());
        assert!(check("/root", &["USR/lib/a", "usr/lib/A"]).is_empty());
        // Of two directories one gets another name, and what is in them does
        // not collide any more.
        assert_eq!(check("/root", &["perl/Sys", "perl/Sys/a", "perl/sys", "perl/sys/A"]), [2]);
    }
    #[test]
    fn cache_and_rootfs_use_their_own_mounts() {
        let mounts = "/\texfat\t0\n/mnt/cache\texfat\t2\n/mnt\texfat\t1\n";
        assert_eq!(mount_for(mounts, "/System/var/lxe"), Some("/"));
        assert_eq!(mount_for(mounts, "/mnt/cache/archive"), Some("/mnt/cache"));
        assert_eq!(mount_for(mounts, "/mnt/cache2"), Some("/mnt"));
        assert_eq!(mount_for("", "/"), None);
    }
}
