//! Copying, moving and removing for `cp`, `mv` and `rm`.
//!
//! No function replaces or deletes a file before what it is replaced by is
//! complete. Links are followed before anything is compared: one file can be
//! reached by several paths, and the kernel does not follow links for writing.

use crate::fs::PATH_MAX;
use crate::path::{absolute, basename, join, parent};
use crate::{format, fs, process, vec, String, Vec};

pub type Result = core::result::Result<(), String>;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    File,
    Folder,
    Link,
}

/// See `fs::lstat`.
type Stat = [u32; 7];
const DEVICE: u32 = 2;
/// The rights of a file for which nobody has set any
const ALL_RIGHTS: u32 = 0xFFF;
const ONLY_OWNER: u16 = 0xF00;

/// Links are not followed.
fn stat(path: &str) -> Option<Stat> {
    let mut stat = [0u32; 7];
    (fs::lstat(path, &mut stat) == 0).then_some(stat)
}

fn kind_of(stat: &Stat) -> Kind {
    if stat[2] & 1 != 0 {
        Kind::Link
    } else if stat[0] == 1 {
        Kind::Folder
    } else {
        Kind::File
    }
}

fn kind(path: &str) -> Option<Kind> {
    stat(path).as_ref().map(kind_of)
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
    let cwd = cwd.get(..len).and_then(|cwd| core::str::from_utf8(cwd).ok());
    let Some(cwd) = cwd.or(path.starts_with('/').then_some("/")) else {
        return Err(String::from("the current folder is not known"));
    };
    let path = absolute(path, cwd.trim_end_matches('\0'));
    if path.len() > PATH_MAX {
        return Err(format!("path is too long: '{}'", path));
    }
    Ok(path)
}

/// Creates a folder. With `parents` also those around it, and a folder that
/// is already there is fine.
pub fn make_folder(path: &str, parents: bool) -> Result {
    let path = resolve(&full(path)?, parents, true)?;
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

/// Follows the links in the folders of a path, with `last` also one at its end.
/// For `writing` only links of this account and of root count. Otherwise a
/// user could lead a program of the system to one of its own files.
fn resolve(path: &str, last: bool, writing: bool) -> core::result::Result<String, String> {
    let mut path = String::from(path);
    for _ in 0..16 {
        let folders = path.match_indices('/').map(|(end, _)| end).skip(1);
        let link = folders
            .chain(last.then_some(path.len()))
            .find_map(|end| stat(&path[..end]).filter(|stat| kind_of(stat) == Kind::Link).map(|stat| (end, stat[3])));
        let Some((end, owner)) = link else {
            return if path.len() > PATH_MAX { Err(format!("path is too long: '{}'", path)) } else { Ok(path) };
        };
        let link = &path[..end];
        if writing && owner != 0 && owner != process::getuid() as u32 {
            return Err(format!("'{}' is a link of another user", link));
        }
        let mut target = [0u8; PATH_MAX + 1];
        let len = fs::readlink(link, &mut target) as usize;
        let Some(Ok(target)) = target.get(..len).map(core::str::from_utf8) else {
            return Err(format!("cannot read link '{}'", link));
        };
        path = absolute(&format!("{}{}", target, &path[end..]), parent(link));
    }
    Err(format!("too many links in '{}'", path))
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
    let from = resolve(&source, true, false)?;
    let to = resolve(&destination(&source, &resolve(&full(target)?, true, true)?), true, true)?;
    if within(&to, &from) && (to.len() == from.len() || is_folder(&from)) {
        return Err(format!("'{}' and '{}' are the same, or one is inside of the other", source, target));
    }
    copy_entry(&from, &to, folders, &mut Vec::new())
}

/// `copied` gets everything that was read, as it was before.
fn copy_entry(source: &str, target: &str, folders: bool, copied: &mut Vec<(String, Stat)>) -> Result {
    if source.len() > PATH_MAX || target.len() > PATH_MAX {
        return Err(format!("path is too long: '{}'", target));
    }
    let Some(before) = stat(source) else {
        return Err(format!("cannot open '{}'", source));
    };
    copied.push((String::from(source), before));
    match kind_of(&before) {
        Kind::File => copy_file(source, &before, &resolve(target, true, true)?),
        Kind::Link => {
            let mut link = [0u8; PATH_MAX + 1];
            let len = fs::readlink(source, &mut link) as usize;
            match link.get(..len).map(core::str::from_utf8) {
                Some(Ok(link)) if kind(target).is_none() && fs::symlink(link, target) == 0 => Ok(()),
                _ => Err(format!("cannot create link '{}'", target)),
            }
        }
        Kind::Folder if !folders => Err(format!("'{}' is a folder (use -r)", source)),
        Kind::Folder => {
            let target = resolve(target, true, true)?;
            if !is_folder(&target) && fs::mkdir(&target) != 0 {
                return Err(format!("cannot create '{}'", target));
            }
            let entries = fs::read_dir(source).map_err(|_| format!("cannot read '{}'", source))?;
            for entry in entries.filter(|entry| entry.name != "." && entry.name != "..") {
                copy_entry(&join(source, &entry.name), &join(&target, &entry.name), true, copied)?;
            }
            Ok(())
        }
    }
}

fn copy_file(source: &str, before: &Stat, target: &str) -> Result {
    let Some(old) = stat(target) else {
        write_file(source, target).inspect_err(|_| {
            fs::unlink(target);
        })?;
        // A script stays a program.
        if before[5] != ALL_RIGHTS {
            fs::chmod(target, before[5] as u16);
        }
        return Ok(());
    };
    if old[0] == DEVICE {
        return write_file(source, target);
    }
    // Who may not change the file must not replace it either.
    let output = fs::open(target, fs::O_WRITE);
    if output == u32::MAX {
        return Err(format!("cannot write '{}'", target));
    }
    fs::close(output);
    replace(target, &old, |part| write_file(source, part)).unwrap_or_else(|| overwrite(source, target))
}

/// Writes a file with `write`, which gets the path to write to. The old content
/// stays until the new one is complete, for example when the disk is full.
pub fn save<E>(path: &str, write: impl Fn(&str) -> core::result::Result<(), E>) -> core::result::Result<(), E> {
    match stat(path) {
        None => write(path).inspect_err(|_| {
            fs::unlink(path);
        }),
        Some(old) if old[0] == 0 && old[1] > 0 && kind_of(&old) == Kind::File => {
            let output = fs::open(path, fs::O_WRITE);
            fs::close(output);
            let done = if output == u32::MAX { None } else { replace(path, &old, &write) };
            done.unwrap_or_else(|| write(path))
        }
        Some(_) => write(path),
    }
}

/// Puts a new file in the place of `target`. `None` if that is not possible
/// here, then nothing has changed.
fn replace<E>(target: &str, old: &Stat, write: impl Fn(&str) -> core::result::Result<(), E>) -> Option<core::result::Result<(), E>> {
    let write = |part: &str| write(part).map_err(Some);
    match complete(target, old, write, |part| if fs::rename(part, target) == 0 { Ok(()) } else { Err(None) }) {
        Some(Ok(())) => Some(Ok(())),
        Some(Err(Some(error))) => Some(Err(error)),
        Some(Err(None)) | None => None,
    }
}

/// The same with another way to put the new file, whose path `put` gets, in
/// the place of `target`. Nobody else can read the new file before it is
/// complete, and it has the rights of the old one or does not take its place.
pub(crate) fn replace_by<E>(
    target: &str, write: impl Fn(&str) -> core::result::Result<(), E>, put: impl Fn(&str) -> core::result::Result<(), E>,
) -> Option<core::result::Result<(), E>> {
    let old = stat(target).filter(|old| kind_of(old) == Kind::File)?;
    let write = |part: &str| {
        if fs::chmod(part, ONLY_OWNER) == 0 { write(part).map_err(Some) } else { Err(None) }
    };
    let rights = |part: &str| stat(part).is_some_and(|new| new[3..6] == old[3..6]);
    let put = |part: &str| if rights(part) { put(part).map_err(Some) } else { Err(None) };
    match complete(target, &old, write, put)? {
        Err(None) => None,
        Err(Some(error)) => Some(Err(error)),
        Ok(()) => Some(Ok(())),
    }
}

/// `Err(None)` if `target` cannot be replaced like this.
fn complete<E>(
    target: &str, old: &Stat, write: impl Fn(&str) -> core::result::Result<(), Option<E>>,
    put: impl Fn(&str) -> core::result::Result<(), Option<E>>,
) -> Option<core::result::Result<(), Option<E>>> {
    let part = (0..100)
        .map(|n| join(parent(target), &format!(".copy-{}-{}", process::getpid(), n)))
        .find(|part| part.len() <= PATH_MAX && kind(part).is_none())
        .filter(|part| {
            let created = fs::open(part, fs::O_WRITE | fs::O_CREATE);
            fs::close(created);
            created != u32::MAX
        })?;
    let done = write(&part).and_then(|()| {
        if !same_owner(&part, old) {
            return Err(None);
        }
        fs::chmod(&part, old[5] as u16);
        put(&part)
    });
    if done.is_err() {
        fs::unlink(&part);
    }
    Some(done)
}

/// Gives a new file the owner of the one that it replaces.
fn same_owner(path: &str, old: &Stat) -> bool {
    stat(path).is_some_and(|new| new[3..5] == old[3..5] || fs::chown(path, old[3] as u16, old[4] as u16) == 0)
}

/// Writes into the file itself, where no other can take its place. Both can be
/// one file with two names, which opening it for writing would empty.
fn overwrite(source: &str, target: &str) -> Result {
    if same_content(source, target) {
        return Ok(());
    }
    write_file(source, target)
}

/// Reads until the buffer is full or the file ends.
fn read_block(file: u32, buf: &mut [u8]) -> Option<usize> {
    let mut len = 0;
    while len < buf.len() {
        // Errors are far larger than any block.
        match fs::read(file, &mut buf[len..]) as usize {
            0 => break,
            n if n > buf.len() - len => return None,
            n => len += n,
        }
    }
    Some(len)
}

fn same_content(a: &str, b: &str) -> bool {
    let files = [fs::open(a, 0), fs::open(b, 0)];
    let mut bufs = [vec![0u8; BLOCK], vec![0u8; BLOCK]];
    let [one, two] = &mut bufs;
    let same = !files.contains(&u32::MAX)
        && loop {
            match (read_block(files[0], one), read_block(files[1], two)) {
                (Some(n), Some(m)) if n == m && one[..n] == two[..n] => {
                    if n < BLOCK {
                        break true;
                    }
                }
                _ => break false,
            }
        };
    for file in files {
        fs::close(file);
    }
    same
}

/// Large blocks. A system call for every sector would dominate the copy.
const BLOCK: usize = 256 * 1024;

fn write_file(source: &str, target: &str) -> Result {
    let input = fs::open(source, 0);
    if input == u32::MAX {
        return Err(format!("cannot open '{}'", source));
    }
    let output = fs::open(target, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
    if output == u32::MAX {
        fs::close(input);
        return Err(format!("cannot create '{}'", target));
    }
    let mut buf = vec![0u8; BLOCK];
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
    let source = resolve(&full(source)?, false, true)?;
    let target = resolve(&full(target)?, false, true)?;
    // Only the case of the name may differ, "a" can become "A".
    let same_name = source.to_lowercase() == target.to_lowercase();
    let target = if same_name || !is_folder(&target) {
        target
    } else {
        destination(&source, &resolve(&target, true, true)?)
    };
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
    let mut copied = Vec::new();
    if let Err(error) = copy_entry(&source, &target, true, &mut copied) {
        if before.1.is_none() {
            fs::remove_tree(&target);
        }
        return Err(error);
    }
    // Only what was copied. Something new in a folder stays, and the folder.
    for (path, before) in copied.iter().rev() {
        let unchanged = kind_of(before) == Kind::Folder || stat(path).as_ref() == Some(before);
        if !unchanged {
            return Err(format!("copied, but '{}' has changed and stays", path));
        }
        if fs::unlink(path) != 0 {
            return Err(format!("copied, but cannot remove '{}'", path));
        }
    }
    Ok(())
}

/// Whether `path` is `/` or one of the folders right below it that belong to
/// the system. `rm -r $X/*` reaches them when the variable is empty.
pub fn is_system_folder(path: &str) -> bool {
    const FOLDERS: [&str; 7] = ["system", "applications", "libraries", "users", "volumes", "boot", "dev"];
    full(path).and_then(|path| resolve(&path, false, false)).is_ok_and(|path| path == "/" || FOLDERS.contains(&path[1..].to_lowercase().as_str()))
}

/// Removes a file or link, with `folders` also a folder and all in it.
pub fn remove(path: &str, folders: bool) -> Result {
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let path = full(path)?;
    if path == "/" || name == "." || name == ".." {
        return Err(format!("refusing to remove '{}'", path));
    }
    let path = resolve(&path, false, true)?;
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
