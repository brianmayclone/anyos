use alloc::string::String;

#[derive(Clone)]
pub struct PackageInfo {
    pub package: String,
    pub version: String,
    pub filename: String,
    pub size: usize,
    pub installed_bytes: Option<usize>,
    pub md5: String,
    pub depends: String,
    pub pre_depends: String,
}

pub struct ElfDiag {
    pub i386: bool,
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

/// Only refuse distinct regular files when the target volume folds their
/// names. Keep the original archive index so each path is stored just once.
pub(crate) fn case_conflict(
    mounts: &str,
    root: &str,
    entries: u32,
    regular_path: impl Fn(u32) -> Option<String>,
) -> Option<(String, String)> {
    let mut names = alloc::collections::BTreeMap::new();
    for index in 0..entries {
        let Some(name) = regular_path(index) else { continue };
        let Some(first) = names.insert(name.to_ascii_lowercase(), index) else { continue };
        let Some(previous) = regular_path(first) else { continue };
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
            return Some((previous, name));
        }
    }
    None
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
    fn collisions_follow_the_target_mount() {
        let mounts = "/\texfat\t0\n/root/usr\tcorefs\t1\n/root/usr/lib\tfat16\t2\n";
        let check = |root, files: &[&str]| {
            case_conflict(mounts, root, files.len() as u32, |i| Some(files[i as usize].into()))
        };
        let files = ["Xpaint.h", "other", "xpaint.h"];
        assert_eq!(check("/root", &files), Some(("Xpaint.h".into(), "xpaint.h".into())));
        assert!(check("/root/usr", &files).is_none());
        assert!(check("/root", &["usr/lib/a", "usr/lib/A"]).is_some());
        assert!(check("/root", &["file", "file", "dir/File"]).is_none());
        assert!(check("/root", &["USR/lib/a", "usr/lib/A"]).is_none());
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
