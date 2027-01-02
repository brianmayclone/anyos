//! Shared file transfer rules. Drops copy, explicit moves may remove the source.
use alloc::{format, string::String};
#[cfg(not(test))]
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[cfg(not(test))]
use anyos_std::fs::{self, Read, Write};

/// Set to end a transfer. What it has created is removed.
#[cfg(not(test))]
pub static STOP: AtomicBool = AtomicBool::new(false);
/// A copy is compared with its original before the original is removed.
#[cfg(not(test))]
pub static CHECKING: AtomicBool = AtomicBool::new(false);
/// All bytes copied so far
#[cfg(not(test))]
pub static BYTES: AtomicU64 = AtomicU64::new(0);

#[cfg(not(test))]
pub fn going_on() -> Option<()> {
    (!STOP.load(Ordering::Relaxed)).then_some(())
}

/// Network folders need one request for each block.
#[cfg(not(test))]
const BLOCK: usize = 256 * 1024;

fn valid_path(path: &str) -> bool {
    path.len() <= 255
        && !path.contains('\0')
        && path.starts_with('/')
        && path[1..].split('/').all(|c| !matches!(c, "" | "." | ".."))
}

pub fn in_directory(path: &str, dir: &str) -> bool {
    let dir = dir.trim_end_matches('/');
    path.rsplit_once('/')
        .is_some_and(|(p, _)| p.eq_ignore_ascii_case(dir))
}

/// anyOS does not start or work without these. They stay where they are, also
/// for an administrator.
pub fn protected(path: &str) -> bool {
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    let Some(top) = parts.next() else {
        return true;
    };
    let is = |names: &[&str]| names.iter().any(|name| name.eq_ignore_ascii_case(top));
    is(&["System", "boot", "dev"])
        || parts.next().is_none()
            && is(&["Applications", "Desktop", "Libraries", "Users", "Volumes", "media", "mnt", "swap", "tmp"])
}

/// An app for every account, or something in it. Only administrators change them.
pub fn for_all_users(path: &str) -> bool {
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    parts.next().is_some_and(|top| top.eq_ignore_ascii_case("Applications")) && parts.next().is_some()
}

/// A folder whose content every account gets. The disk does not tell upper from
/// lower case, so neither does this.
pub fn shared_folder(folder: &str) -> bool {
    let top = folder.split('/').find(|part| !part.is_empty()).unwrap_or("");
    ["Applications", "Library"].iter().any(|root| top.eq_ignore_ascii_case(root))
}

/// The kernel protects entries through /Library/KIND/MAKER. Within the
/// maker's folder the normal directory permissions decide instead.
pub fn needs_approval(folder: &str) -> bool {
    let mut parts = folder.split('/').filter(|s| !s.is_empty());
    let Some(top) = parts.next() else { return false };
    top.eq_ignore_ascii_case("Applications")
        || top.eq_ignore_ascii_case("Library") && parts.nth(1).is_none()
}

/// What to ask for before something new gets into a shared folder: the one
/// place it will have, or the whole folder for several or a very long name.
pub fn place_to_ask(folder: &str, only: Option<String>) -> String {
    only.filter(|path| path.len() < 128).unwrap_or_else(|| format!("{}/", folder.trim_end_matches('/')))
}

fn allowed(src: &str, dst: &str) -> bool {
    valid_path(src)
        && valid_path(dst)
        && !(dst
            .get(..src.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(src))
            && (src.len() == dst.len() || dst.as_bytes().get(src.len()) == Some(&b'/')))
}

fn candidate(dir: &str, name: &str, index: u32) -> String {
    let dir = dir.trim_end_matches('/');
    if index == 1 {
        return format!("{}/{}", dir, name);
    }
    let (stem, ext) = name
        .rfind('.')
        .filter(|&i| i > 0)
        .map(|pos| name.split_at(pos))
        .unwrap_or((name, ""));
    format!("{}/{} {}{}", dir, stem, index, ext)
}

#[cfg(not(test))]
pub fn available(dir: &str, name: &str) -> Option<String> {
    (1..=999)
        .map(|index| candidate(dir, name, index))
        .find(|path| valid_path(path) && fs::lstat(path, &mut [0; 7]) != 0)
}

#[cfg(not(test))]
pub fn move_to(src: &str, dir: &str) -> bool {
    if in_directory(src, dir) || !valid_path(src) || protected(src) {
        return false;
    }
    let Some(dst) = available(dir, src.rsplit('/').next().unwrap_or("")) else {
        return false;
    };
    if !allowed(src, &dst) {
        return false;
    }
    let Some(rename) = crate::volumes::with_mounts(|mounts| can_rename(src, &dst, mounts)) else {
        return false;
    };
    if rename {
        return fs::rename(src, &dst) == 0;
    }
    move_across(src, &dst).is_some()
}

fn can_rename(src: &str, dst: &str, mounts: &str) -> Option<bool> {
    let cross = crosses_mount(src, dst, mounts)?;
    // A rename preserves ownership and open writers. Even a source in
    // /Library can belong to a user, so only the destination decides.
    let (parent, _) = dst.rsplit_once('/')?;
    Some(!cross && !needs_approval(parent))
}

// Never move a mount point or a tree which contains another filesystem.
fn crosses_mount(src: &str, dst: &str, mounts: &str) -> Option<bool> {
    let mut roots = ["/"; 2];
    for line in mounts.lines() {
        let path = line.split_once('\t')?.0;
        if path == "/" {
            continue;
        }
        if !valid_path(path) || !allowed(src, path) {
            return None;
        }
        for (i, file) in [src, dst].iter().enumerate() {
            if path.len() > roots[i].len() && !allowed(path, file) {
                roots[i] = path;
            }
        }
    }
    Some(roots[0] != roots[1])
}

#[cfg(not(test))]
fn move_across(src: &str, dst: &str) -> Option<()> {
    // Keep an exact manifest. A new child must never be picked up by a
    // recursive delete after the copy, even if a directory changes.
    let created = copy_tree(src, dst)?;
    fs::sync();
    CHECKING.store(true, Ordering::Relaxed);
    let same = compare(src, dst, &created);
    CHECKING.store(false, Ordering::Relaxed);
    let Some(originals) = same else {
        undo(&created);
        return None;
    };
    for (input, before, output, after) in originals.iter().rev() {
        let mut current = [0; 7];
        let mut stored = [0; 7];
        if fs::lstat(input, &mut current) != 0
            || fs::lstat(output, &mut stored) != 0
            || stored != *after
            || current[0] != before[0]
            || current[2] & 1 != 0
            || (current[0] == 0 && current != *before)
            || fs::unlink(input) != 0
        {
            return None;
        }
    }
    Some(())
}

/// An original and its copy, with their state when they were the same
#[cfg(not(test))]
type Pair<'a> = (String, [u32; 7], &'a String, [u32; 7]);

#[cfg(not(test))]
fn compare<'a>(src: &str, dst: &str, created: &'a [String]) -> Option<alloc::vec::Vec<Pair<'a>>> {
    let mut originals = alloc::vec::Vec::new();
    let mut a = alloc::vec![0u8; BLOCK];
    let mut b = alloc::vec![0u8; BLOCK];
    for output in created {
        let input = format!("{}{}", src, output.strip_prefix(dst)?);
        let mut before = [0; 7];
        let mut after = [0; 7];
        if fs::lstat(&input, &mut before) != 0
            || fs::lstat(output, &mut after) != 0
            || (before[2] | after[2]) & 1 != 0
            || before[0] != after[0]
        {
            return None;
        }
        if before[0] == 0 {
            let mut original = fs::File::open(&input).ok()?;
            let mut saved = fs::File::open(output).ok()?;
            let mut bytes = 0u64;
            loop {
                let n = original.read(&mut a).ok()?;
                going_on()?;
                if saved.read(&mut b).ok()? != n || a[..n] != b[..n] {
                    return None;
                }
                if n == 0 {
                    break;
                }
                bytes += n as u64;
            }
            if bytes != fs::full_size(&input, before[1]) {
                return None;
            }
        }
        originals.push((input, before, output, after));
    }
    Some(originals)
}

#[cfg(not(test))]
pub fn copy_to(src: &str, dir: &str) -> Option<String> {
    let dst = available(dir, src.rsplit('/').next()?)?;
    copy(src, &dst).then_some(dst)
}

#[cfg(not(test))]
pub fn copy(src: &str, dst: &str) -> bool {
    copy_tree(src, dst).is_some()
}

#[cfg(not(test))]
fn copy_tree(src: &str, dst: &str) -> Option<alloc::vec::Vec<String>> {
    if !allowed(src, dst) {
        return None;
    }
    let mut created = alloc::vec::Vec::new();
    let mut buf = alloc::vec![0u8; BLOCK];
    // A source tree can cross mount points. Resolve each regular file
    // against one snapshot of the mounts for this transfer.
    let ok = crate::volumes::with_mounts(|mounts| {
        copy_entry(src, dst, 0, &mut buf, &mut created, mounts)
    }).is_some();
    if !ok {
        undo(&created);
    }
    ok.then_some(created)
}

/// Only undo entries created by this operation, never recursively remove an
/// existing destination or a concurrently added file.
#[cfg(not(test))]
fn undo(created: &[String]) {
    for path in created.iter().rev() {
        fs::unlink(path);
    }
}

#[cfg(not(test))]
fn copy_entry(
    src: &str,
    dst: &str,
    depth: usize,
    buf: &mut [u8],
    created: &mut alloc::vec::Vec<String>,
    mounts: &str,
) -> Option<()> {
    let mut stat = [0; 7];
    if depth >= 48
        || !valid_path(src)
        || !valid_path(dst)
        || fs::lstat(src, &mut stat) != 0
        || stat[2] & 1 != 0
        || fs::lstat(dst, &mut [0; 7]) == 0
    {
        return None;
    }
    match stat[0] {
        1 => {
            let children = fs::read_dir(src).ok()?;
            if fs::mkdir(dst) != 0 {
                return None;
            }
            created.push(String::from(dst));
            for item in children {
                if item.name == "." || item.name == ".." {
                    continue;
                }
                if item.is_symlink || item.name.contains('/') {
                    return None;
                }
                copy_entry(
                    &format!("{}/{}", src, item.name),
                    &format!("{}/{}", dst, item.name),
                    depth + 1,
                    buf,
                    created,
                    mounts,
                )?;
            }
        }
        0 => {
            let mut input = fs::File::open(src).ok()?;
            let mut output = fs::File::create(dst).ok()?;
            created.push(String::from(dst));
            // Restrict the new file before writing any data. Its owner and group
            // are assigned by the destination. Other volumes manage their own modes.
            if crate::volumes::native_copy(mounts, src, dst)? {
                let mut new = [0; 7];
                if fs::lstat(dst, &mut new) != 0 || new[0] != 0 || new[2] & 1 != 0 {
                    return None;
                }
                let mode = copy_mode(stat[5] as u16, new[5] as u16);
                if mode != new[5] as u16 && fs::chmod(dst, mode) != 0 {
                    return None;
                }
            }
            let mut size = 0u64;
            loop {
                let n = input.read(buf).ok()?;
                if n == 0 {
                    break;
                }
                output.write_all(&buf[..n]).ok()?;
                size += n as u64;
                BYTES.fetch_add(n as u64, Ordering::Relaxed);
                going_on()?;
            }
            output.finish().ok()?;
            if size != fs::full_size(src, stat[1]) {
                return None;
            }
        }
        _ => return None,
    }
    Some(())
}

// Keep the source's POSIX marker and execute bits on ordinary files.
// Never grant access to classes excluded by the destination folder.
fn copy_mode(source: u16, created: u16) -> u16 {
    let mut mode = source & (0xf000 | created);
    for class in 0..3 {
        if created & (0xf << (4 * class)) == 0 {
            mode &= !(1 << (12 + class));
        }
    }
    // A stored zero means unrestricted access on exFAT. Encode POSIX 000.
    if mode == 0 { 0x8000 } else { mode }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regular_file_modes() {
        for mode in [0xf11, 0xf00, 0xfff, 0xf311, 0x8300, 0xc300, 0x8000] {
            assert_eq!(copy_mode(mode, 0xfff), mode);
        }
        assert_eq!(copy_mode(0xfff, 0xf11), 0xf11);
        assert_eq!(copy_mode(0xf311, 0xf00), 0xc300);
        assert_eq!(copy_mode(0x011, 0xf00), 0x8000);
    }
    #[test]
    fn no_recursive_drop_or_path_truncation() {
        assert!(!allowed("/Users/Ann", "/users/ann/Desktop/Ann"));
        assert!(!allowed("/Desktop", "/Desktop"));
        // Copying from the system is fine, only moving is not.
        assert!(allowed("/System/fonts/a.ttf", "/Desktop/a.ttf"));
        assert!(!allowed("/Users/../Ann", "/Desktop/Ann"));
        assert!(!allowed("/", "/Desktop/Volume"));
        assert!(!allowed("/doc", &format!("/Desktop/{}", "a".repeat(248))));
        assert!(allowed("/Users/Ann", "/Users/Anna/Desktop/Ann"));
    }
    #[test]
    fn folders_of_the_system_stay() {
        for path in ["/", "/System", "/system/", "/System/bin/sh", "/users", "//Applications", "/swap"] {
            assert!(protected(path), "{path}");
        }
        for path in ["/Users/Ann", "/Applications/Game.app", "/Systems", "/Desktop/System", "/tmp/a"] {
            assert!(!protected(path), "{path}");
        }
    }
    #[test]
    fn folders_for_all_users_in_any_spelling() {
        for path in ["/Applications", "/applications", "/APPLICATIONS/", "//Library", "/library/Fonts"] {
            assert!(shared_folder(path), "{path}");
        }
        for path in ["/", "", "/Applications2", "/Libraries", "/Users/ann/Applications", "/Users/ann/Library"] {
            assert!(!shared_folder(path), "{path}");
        }
    }
    #[test]
    fn approval_depends_on_the_entry_being_created() {
        for parent in ["/Applications", "/Applications/Games/Foo", "/Library", "/library/Fonts/"] {
            assert!(needs_approval(parent), "{parent}");
        }
        for parent in ["/Library/Fonts/Maker", "/LIBRARY/Fonts/Maker/Subfolder"] {
            assert!(shared_folder(parent));
            assert!(!needs_approval(parent), "{parent}");
        }
        assert!(!needs_approval("/Users/Shared"));
    }
    #[test]
    fn question_names_one_place_or_the_folder() {
        let one = String::from("/Applications/Paint.app");
        assert_eq!(place_to_ask("/Applications", Some(one.clone())), one);
        assert_eq!(place_to_ask("/Applications/", None), "/Applications/");
        assert_eq!(place_to_ask("/Library/Fonts", Some("x".repeat(128))), "/Library/Fonts/");
    }
    #[test]
    fn moves_requiring_approval_create_a_fresh_copy() {
        let mounts = "/\texfat\t1\n/Volumes/disk1\texfat\t3\n";
        let src = "/Library/Fonts/Maker/Example";
        for dst in ["/Applications/Example", "/applications/Tools/Example", "/Library/Fonts/Example"] {
            assert_eq!(can_rename(src, dst, mounts), Some(false), "{dst}");
        }
        assert_eq!(can_rename("/Users/Ann/Example", "/Applications/Example", mounts), Some(false));
        assert_eq!(can_rename(src, "/Library/Fonts/Other/Example", mounts), Some(true));
        assert_eq!(can_rename(src, "/Users/Ann/Example", mounts), Some(true));
        assert_eq!(can_rename(src, "/Volumes/disk1/Example", mounts), Some(false));
        assert_eq!(can_rename("/Volumes", "/Applications/Volumes", mounts), None);
    }
    #[test]
    fn mount_boundaries() {
        let mounts = "/\texfat\t1\n/Volumes/disk1\texfat\t3\n";
        assert_eq!(crosses_mount("/a", "/Volumes/disk1/a", mounts), Some(true));
        assert_eq!(
            crosses_mount("/Volumes/disk1/a", "/Volumes/disk1/b", mounts),
            Some(false)
        );
        assert_eq!(crosses_mount("/Volumes/disk10", "/a", mounts), Some(false));
        assert_eq!(crosses_mount("/Volumes", "/a", mounts), None);
        assert_eq!(crosses_mount("/Volumes/disk1", "/a", mounts), None);
    }
    #[test]
    fn duplicate_names_keep_extension() {
        assert_eq!(candidate("/", "søndag.txt", 2), "/søndag 2.txt");
        assert_eq!(candidate("/Desktop", ".profile", 2), "/Desktop/.profile 2");
        assert!(in_directory("/desktop/notes", "/Desktop"));
        assert!(!in_directory("/Desktop/Folder/notes", "/Desktop"));
    }
}
