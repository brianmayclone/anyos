//! Copying, moving and removing for `cp`, `mv` and `rm`.
//!
//! No function replaces or deletes a file before what it is replaced by is
//! complete, except for the target of a copy itself.

use crate::path::{absolute, basename, join};
use crate::{format, fs, vec, String};

pub type Result = core::result::Result<(), String>;

/// The kernel cuts longer paths off, they would name something else.
const PATH_MAX: usize = 255;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    File,
    Folder,
    Link,
}

/// Links are not followed.
fn kind(path: &str) -> Option<Kind> {
    let mut stat = [0u32; 7];
    if fs::lstat(path, &mut stat) != 0 {
        None
    } else if stat[2] & 1 != 0 {
        Some(Kind::Link)
    } else if stat[0] == 1 {
        Some(Kind::Folder)
    } else {
        Some(Kind::File)
    }
}

pub fn is_folder(path: &str) -> bool {
    let mut stat = [0u32; 7];
    !path.is_empty() && fs::stat(path, &mut stat) == 0 && stat[0] == 1
}

fn full(path: &str) -> core::result::Result<String, String> {
    if path.is_empty() {
        return Err(String::from("empty file name"));
    }
    let mut cwd = [0u8; 512];
    let len = fs::getcwd(&mut cwd) as usize;
    let cwd = cwd.get(..len).and_then(|cwd| core::str::from_utf8(cwd).ok()).unwrap_or("/");
    let path = absolute(path, cwd.trim_end_matches('\0'));
    if path.len() > PATH_MAX {
        return Err(format!("path is too long: '{}'", path));
    }
    Ok(path)
}

/// Creates a folder. With `parents` also those around it, and a folder that
/// is already there is fine.
pub fn make_folder(path: &str, parents: bool) -> Result {
    let path = full(path)?;
    let create = |path: &str| fs::create_folder(path).map_err(|e| format!("cannot create folder '{}': {}", path, e));
    if !parents {
        return create(&path);
    }
    let ends = path.match_indices('/').map(|(end, _)| end).skip(1).chain([path.len()]);
    for part in ends.map(|end| &path[..end]) {
        // Another program can be faster.
        if !is_folder(part) {
            create(part).or_else(|error| if is_folder(part) { Ok(()) } else { Err(error) })?;
        }
    }
    Ok(())
}

/// Follows the links at the end of a path.
fn follow(path: &str) -> String {
    let mut path = String::from(path);
    for _ in 0..16 {
        let mut target = [0u8; 256];
        if kind(&path) != Some(Kind::Link) {
            break;
        }
        let len = fs::readlink(&path, &mut target) as usize;
        let Some(Ok(target)) = target.get(..len).map(core::str::from_utf8) else { break };
        path = absolute(target, crate::path::parent(&path));
    }
    path
}

/// Where `source` goes: into `target` if that is a folder.
fn destination(source: &str, target: &str) -> String {
    if is_folder(target) {
        join(target, basename(source))
    } else {
        String::from(target)
    }
}

/// Whether `path` is `folder` or lies in it. Most volumes do not tell upper
/// and lower case apart, so neither does this.
fn within(path: &str, folder: &str) -> bool {
    let (path, folder) = (path.to_lowercase(), folder.to_lowercase());
    path.strip_prefix(folder.trim_end_matches('/')).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Copies a file, or with `folders` also a folder, to `target` or into it.
pub fn copy(source: &str, target: &str, folders: bool) -> Result {
    let source = full(source)?;
    let target = destination(&source, &full(target)?);
    let (from, to) = (follow(&source), follow(&target));
    if within(&to, &from) && (to.len() == from.len() || is_folder(&from)) {
        return Err(format!("'{}' and '{}' are the same, or one is inside of the other", source, target));
    }
    copy_entry(&from, &target, folders)
}

fn copy_entry(source: &str, target: &str, folders: bool) -> Result {
    if source.len() > PATH_MAX || target.len() > PATH_MAX {
        return Err(format!("path is too long: '{}'", target));
    }
    match kind(source) {
        None => Err(format!("cannot open '{}'", source)),
        Some(Kind::File) => copy_file(source, target),
        Some(Kind::Link) => {
            let mut link = [0u8; 256];
            let len = fs::readlink(source, &mut link) as usize;
            match link.get(..len).map(core::str::from_utf8) {
                Some(Ok(link)) if kind(target).is_none() && fs::symlink(link, target) == 0 => Ok(()),
                _ => Err(format!("cannot create link '{}'", target)),
            }
        }
        Some(Kind::Folder) if !folders => Err(format!("'{}' is a folder (use -r)", source)),
        Some(Kind::Folder) => {
            if !is_folder(target) && fs::mkdir(target) != 0 {
                return Err(format!("cannot create '{}'", target));
            }
            let entries = fs::read_dir(source).map_err(|_| format!("cannot read '{}'", source))?;
            for entry in entries.filter(|entry| entry.name != "." && entry.name != "..") {
                copy_entry(&join(source, &entry.name), &join(target, &entry.name), true)?;
            }
            Ok(())
        }
    }
}

fn copy_file(source: &str, target: &str) -> Result {
    let input = fs::open(source, 0);
    if input == u32::MAX {
        return Err(format!("cannot open '{}'", source));
    }
    let output = fs::open(target, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
    if output == u32::MAX {
        fs::close(input);
        return Err(format!("cannot create '{}'", target));
    }
    // Large blocks. A system call for every sector would dominate the copy.
    let mut buf = vec![0u8; 256 * 1024];
    let copied = loop {
        let len = fs::read(input, &mut buf) as usize;
        // Errors are far larger than any block.
        let Some(mut data) = buf.get(..len) else {
            break Err(format!("cannot read '{}'", source));
        };
        if data.is_empty() {
            break Ok(());
        }
        while !data.is_empty() {
            match fs::write(output, data) as usize {
                n if n == 0 || n > data.len() => break,
                n => data = &data[n..],
            }
        }
        if !data.is_empty() {
            break Err(format!("cannot write '{}'", target));
        }
    };
    fs::close(input);
    let closed = fs::close(output) == 0;
    copied.and(if closed { Ok(()) } else { Err(format!("cannot write '{}'", target)) })
}

/// Moves a file or folder to `target` or into it. The source is only removed
/// when all of it has arrived.
pub fn rename(source: &str, target: &str) -> Result {
    let source = full(source)?;
    let target = full(target)?;
    // Only the case of the name may differ, "a" can become "A".
    let same_name = source.to_lowercase() == target.to_lowercase();
    let target = if same_name { target } else { destination(&source, &target) };
    let before = (kind(&source), kind(&target));
    if before.0.is_none() {
        return Err(format!("cannot open '{}'", source));
    }
    if source == target || (within(&target, &source) && !same_name) {
        return Err(format!("'{}' and '{}' are the same, or one is inside of the other", source, target));
    }
    if before.1.is_some() && (before.0 == Some(Kind::Folder) || before.1 == Some(Kind::Folder)) && !same_name {
        return Err(format!("'{}' already exists", target));
    }
    if fs::rename(&source, &target) == 0 {
        return Ok(());
    }
    if same_name {
        return Err(format!("cannot rename '{}'", source));
    }
    // Another volume.
    if let Err(error) = copy_entry(&source, &target, true) {
        if before.1.is_none() {
            fs::remove_tree(&target);
        }
        return Err(error);
    }
    if !fs::remove_tree(&source) {
        return Err(format!("copied, but cannot remove '{}'", source));
    }
    Ok(())
}

/// Whether `path` is `/` or one of the folders right below it that belong to
/// the system. `rm -r $X/*` reaches them when the variable is empty.
pub fn is_system_folder(path: &str) -> bool {
    const FOLDERS: [&str; 7] = ["system", "applications", "libraries", "users", "volumes", "boot", "dev"];
    full(path).is_ok_and(|path| path == "/" || FOLDERS.contains(&path[1..].to_lowercase().as_str()))
}

/// Removes a file or link, with `folders` also a folder and all in it.
pub fn remove(path: &str, folders: bool) -> Result {
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let path = full(path)?;
    if path == "/" || name == "." || name == ".." {
        return Err(format!("refusing to remove '{}'", path));
    }
    match kind(&path) {
        None => Err(format!("cannot remove '{}': No such file or directory", path)),
        Some(Kind::Folder) if !folders => Err(format!("'{}' is a folder (use -r)", path)),
        Some(_) if fs::remove_tree(&path) => Ok(()),
        Some(_) => Err(format!("cannot remove '{}'", path)),
    }
}

/// Whether there is something at `path`, also a link to nowhere.
pub fn exists(path: &str) -> bool {
    full(path).is_ok_and(|path| kind(&path).is_some())
}
