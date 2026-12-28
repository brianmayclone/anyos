//! Deletes the Linux environment. Android is unpacked in the same tree, but
//! belongs to the system and not to Linux, so it stays.
use alloc::{format, string::String, vec::Vec};
use anyos_std::fs;

/// The folder with Android and its neighbours like `axe.lock`, in `/opt`
pub fn android(name: &str) -> bool {
    let name = name.as_bytes();
    name.get(..3).is_some_and(|n| n.eq_ignore_ascii_case(b"axe")) && matches!(name.get(3), None | Some(b'.'))
}

/// What an account saved in its Android apps, in `/home`
fn android_home(name: &str) -> bool {
    name.strip_prefix("axe-").is_some_and(|uid| !uid.is_empty() && uid.bytes().all(|c| c.is_ascii_digit()))
}

fn folder(path: &str) -> bool {
    let mut st = [0; 7];
    fs::lstat(path, &mut st) == 0 && st[0] == 1 && st[2] & 1 == 0
}

fn names(path: &str) -> Vec<String> {
    fs::read_dir(path)
        .map(|list| list.map(|e| e.name).filter(|n| !matches!(n.as_str(), "." | "..")).collect())
        .unwrap_or_default()
}

/// Deletes what is in the folder except for Android. Goes on after a failure
/// and returns how many entries are left that should be gone.
pub(crate) fn empty(rootfs: &str) -> u32 {
    let mut left = 0;
    for name in names(rootfs) {
        let path = format!("{rootfs}/{name}");
        let keep: Option<fn(&str) -> bool> = match () {
            _ if name.eq_ignore_ascii_case("opt") => Some(android),
            _ if name.eq_ignore_ascii_case("home") => Some(android_home),
            _ => None,
        };
        if let Some(keep) = keep.filter(|_| folder(&path)) {
            let (kept, linux): (Vec<_>, Vec<_>) = names(&path).into_iter().partition(|n| keep(n));
            left += linux.iter().map(|n| remove(&format!("{path}/{n}"))).sum::<u32>();
            // The kernel lets only the system remove these folders themselves. Empty, they do no harm.
            if kept.is_empty() {
                fs::unlink(&path);
            }
            continue;
        }
        left += remove(&path);
    }
    left
}

/// Links are removed, not followed.
fn remove(path: &str) -> u32 {
    let inside = if folder(path) { names(path).iter().map(|n| remove(&format!("{path}/{n}"))).sum() } else { 0 };
    if inside > 0 {
        return inside;
    }
    u32::from(fs::unlink(path) != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_android_has_these_names() {
        for name in ["axe", "AXE", "axe.new", "axe.lock"] {
            assert!(android(name), "{name}");
        }
        for name in ["", "ax", "axel", "axe-tools", "google", "äxe"] {
            assert!(!android(name), "{name}");
        }
    }

    #[test]
    fn android_stays_and_links_are_not_followed() {
        let base = std::env::temp_dir().join(format!("lxe-deletion-{}", std::process::id()));
        let (root, outside) = (base.join("rootfs"), base.join("outside"));
        for dir in ["opt/axe/tree", "opt/axe.new", "opt/axel", "usr/bin", "home/a", "home/axe-1000/app"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        std::fs::create_dir_all(&outside).unwrap();
        for file in [outside.join("letter"), root.join("opt/axe/tree/file"), root.join("opt/axe.lock"), root.join("opt/axel/file")] {
            std::fs::write(file, "x").unwrap();
        }
        // More than one call of the kernel used to return
        for n in 0..300 {
            std::fs::write(root.join(format!("usr/bin/{n}-{}", "long".repeat(20))), "").unwrap();
        }
        std::os::unix::fs::symlink(&outside, root.join("home/a/Documents")).unwrap();

        assert_eq!(empty(root.to_str().unwrap()), 0);
        let list = |dir: &std::path::Path| {
            let mut all: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            all.sort();
            all
        };
        assert_eq!(list(&root), ["home", "opt"]);
        assert_eq!(list(&root.join("home")), ["axe-1000"]);
        assert_eq!(list(&root.join("opt")), ["axe", "axe.lock", "axe.new"]);
        assert_eq!(list(&root.join("opt/axe/tree")), ["file"]);
        assert_eq!(list(&outside), ["letter"]);

        std::fs::remove_dir_all(root.join("home/axe-1000")).unwrap();
        std::fs::remove_dir_all(root.join("opt/axe")).unwrap();
        std::fs::remove_dir_all(root.join("opt/axe.new")).unwrap();
        std::fs::remove_file(root.join("opt/axe.lock")).unwrap();
        assert_eq!(empty(root.to_str().unwrap()), 0);
        assert!(list(&root).is_empty());
        std::fs::remove_dir_all(base).unwrap();
    }
}
