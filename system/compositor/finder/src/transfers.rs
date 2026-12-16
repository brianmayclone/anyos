//! Shared file-drop rules. The source stays in place, including on failure.
use alloc::{format, string::String};
#[cfg(not(test))]
use anyos_std::fs::{self, Read, Write};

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
pub fn copy_to(src: &str, dir: &str) -> Option<String> {
    let dst = available(dir, src.rsplit('/').next()?)?;
    copy(src, &dst).then_some(dst)
}

#[cfg(not(test))]
pub fn copy(src: &str, dst: &str) -> bool {
    if !allowed(src, dst) {
        return false;
    }
    let mut created = alloc::vec::Vec::new();
    let mut buf = alloc::vec![0u8;32*1024];
    let ok = copy_entry(src, dst, 0, &mut buf, &mut created).is_some();
    if !ok {
        // Only undo entries created by this operation, never recursively
        // remove an existing destination or a concurrently added file.
        for path in created.iter().rev() {
            fs::unlink(path);
        }
    }
    ok
}

#[cfg(not(test))]
fn copy_entry(
    src: &str,
    dst: &str,
    depth: usize,
    buf: &mut [u8],
    created: &mut alloc::vec::Vec<String>,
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
                )?;
            }
        }
        0 => {
            let mut input = fs::File::open(src).ok()?;
            let mut output = fs::File::create(dst).ok()?;
            created.push(String::from(dst));
            let mut size = 0u64;
            loop {
                let n = input.read(buf).ok()?;
                if n == 0 {
                    break;
                }
                output.write_all(&buf[..n]).ok()?;
                size += n as u64;
            }
            if size != stat[1] as u64 {
                return None;
            }
        }
        _ => return None,
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_recursive_drop_or_path_truncation() {
        assert!(!allowed("/Users/Ann", "/users/ann/Desktop/Ann"));
        assert!(!allowed("/Desktop", "/Desktop"));
        assert!(!allowed("/Users/../Ann", "/Desktop/Ann"));
        assert!(!allowed("/", "/Desktop/Volume"));
        assert!(!allowed("/doc", &format!("/Desktop/{}", "a".repeat(248))));
        assert!(allowed("/Users/Ann", "/Users/Anna/Desktop/Ann"));
    }
    #[test]
    fn duplicate_names_keep_extension() {
        assert_eq!(candidate("/", "søndag.txt", 2), "/søndag 2.txt");
        assert_eq!(candidate("/Desktop", ".profile", 2), "/Desktop/.profile 2");
        assert!(in_directory("/desktop/notes", "/Desktop"));
        assert!(!in_directory("/Desktop/Folder/notes", "/Desktop"));
    }
}
