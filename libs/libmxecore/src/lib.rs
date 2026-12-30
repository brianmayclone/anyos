//! Application bundles inside a disk image. Nothing here writes files: the
//! caller gets a checked list of what to create.
#![cfg_attr(not(feature = "host"), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod catalog;
pub mod documents;
pub mod icon;
pub mod language;
pub mod private;
pub mod shared;
pub mod signature;

use alloc::{collections::BTreeSet, format, string::String, vec::Vec};
use libdmg::plist::{self, Value};
use libdmg::{Error, Kind, Result, Volume};

/// Longest path that the anyOS file functions accept, `anyos_std::fs::PATH_MAX`.
const PATH: usize = 1023;
/// Length of `/Applications/.mxe-NUMBER-old/`, where a bundle is prepared.
const STAGE: usize = 34;
/// Length of `/Applications/NAME.app/` without the name.
const PLACE: usize = 19;

#[derive(Clone)]
pub struct App {
    /// Folder of the bundle in the image.
    pub node: usize,
    /// Folder name without `.app`.
    pub name: String,
    pub id: String,
    pub version: String,
    /// Program file, relative to the bundle.
    pub executable: String,
    pub intel: bool,
    pub arm: bool,
    pub size: u64,
    pub files: usize,
    /// Windows icon file with one picture.
    pub icon: Option<Vec<u8>>,
    /// The documents that it opens, see [`documents`].
    pub opens: String,
}

pub enum Entry {
    Folder(String),
    File(usize, String),
    /// Path and target. Links come last, so no file is written through one.
    Link(String, String),
}

/// Bundles at the top of the image. Links, usually to /Applications, are not.
pub fn apps(volume: &Volume) -> Vec<usize> {
    let nodes = &volume.nodes;
    nodes[0].children.iter().copied()
        .filter(|&n| nodes[n].kind == Kind::Folder && nodes[n].name.len() > 4 && nodes[n].name.ends_with(".app"))
        .collect()
}

/// Installer packages at the top of the image. Old ones are folders.
pub fn packages(volume: &Volume) -> Vec<usize> {
    let ends = |n: usize, end: &str| volume.nodes[n].name.to_ascii_lowercase().ends_with(end);
    volume.nodes[0].children.iter().copied().filter(|&n| ends(n, ".pkg") || ends(n, ".mpkg")).collect()
}

/// Bundles that a package installs, and how many files belong to none of them.
pub fn apps_in_package(volume: &Volume) -> (Vec<usize>, usize) {
    let (mut apps, mut others) = (Vec::new(), 0);
    let mut open = alloc::vec![(0, true)];
    while let Some((folder, top)) = open.pop() {
        for &n in &volume.nodes[folder].children {
            let node = &volume.nodes[n];
            // Helpers in the system folders are not for the user.
            let system = top && ["Library", "System", "usr", "private", "etc", "var", "bin", "sbin"].contains(&node.name.as_str());
            if node.kind != Kind::Folder {
                others += 1;
            } else if node.name.len() > 4 && node.name.ends_with(".app") {
                apps.push(n);
            } else if system {
                others += count(volume, n);
            } else {
                open.push((n, false));
            }
        }
    }
    (apps, others)
}

fn count(volume: &Volume, folder: usize) -> usize {
    let mut files = 0;
    let _ = walk(volume, folder, &mut |n, _| {
        files += (volume.nodes[n].kind != Kind::Folder) as usize;
        Ok(())
    });
    files
}

/// One line of text for names and `Info.conf`.
fn line(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().filter(|c| !c.is_control()).collect();
    while out.len() > limit {
        out.pop();
    }
    out.trim().into()
}

fn below(volume: &Volume, folder: usize, path: &str) -> Option<usize> {
    path.split('/').try_fold(folder, |at, part| volume.child(at, part))
}

/// Only an application entry point may be a script. Do not search PATH,
/// follow links in the image or run installer scripts.
fn interpreter<'a>(head: &'a [u8], bundle: &str) -> Result<Option<(&'a str, Option<&'a str>)>> {
    let Some(rest) = head.strip_prefix(b"#!") else { return Ok(None) };
    let end = rest.iter().position(|&b| b == b'\n').ok_or(Error::Damaged("script first line"))?;
    let line = core::str::from_utf8(rest[..end].trim_ascii()).map_err(|_| Error::Damaged("script first line"))?;
    let rest = line.strip_prefix(bundle)
        .ok_or(Error::Unsupported("the startup script needs an interpreter outside the app bundle"))?;
    let (path, arg) = line.split_at(bundle.len() + rest.find(|c: char| c.is_ascii_whitespace()).unwrap_or(rest.len()));
    let relative = path[bundle.len()..].strip_prefix("/Contents/")
        .ok_or(Error::Unsupported("the startup script needs an interpreter outside the app bundle"))?;
    if line.contains('\0') || relative.split('/').any(|p| matches!(p, "" | "." | "..")) {
        return Err(Error::Damaged("script interpreter path"));
    }
    let arg = arg.trim_ascii();
    Ok(Some((path, (!arg.is_empty()).then_some(arg))))
}

/// Pass each document as one argument even when its name contains spaces.
pub fn arguments<'a>(head: &'a [u8], program: &'a str, files: &[&'a str]) -> Result<Vec<&'a str>> {
    let bundle = program.split_once("/Contents/").ok_or(Error::Damaged("missing bundle contents"))?.0;
    let mut args = Vec::new();
    if let Some((path, arg)) = interpreter(head, bundle)? {
        args.push(path);
        args.extend(arg);
    }
    args.push(program);
    args.extend_from_slice(files);
    Ok(args)
}

fn header(volume: &Volume, node: usize, path: &str) -> Result<(Vec<u8>, u64)> {
    let file = below(volume, node, path).filter(|&n| volume.nodes[n].kind == Kind::File)
        .ok_or(Error::Damaged("the program of the bundle is missing"))?;
    let size = volume.nodes[file].size;
    let mut head = alloc::vec![0; size.min(4096) as usize];
    volume.read(file, 0, &mut head)?;
    Ok((head, size))
}

pub fn inspect(volume: &Volume, node: usize) -> Result<App> {
    let info = below(volume, node, "Contents/Info.plist").ok_or(Error::Unsupported("bundle without Info.plist"))?;
    let info = plist::parse(&volume.content(info, 4 << 20)?)?;
    let text = |key: &str| info.get(key).and_then(Value::text);
    // Without an entry the program has the name of the bundle.
    let bundle = volume.nodes[node].name.trim_end_matches(".app");
    let program = text("CFBundleExecutable").filter(|name| !name.is_empty()).unwrap_or(bundle);
    if program.contains(['/', '\n', '\r']) || matches!(program, "" | "." | "..") {
        return Err(Error::Damaged("program name"));
    }
    let executable = format!("Contents/MacOS/{program}");
    let name = line(bundle, 80);
    let (mut head, mut size) = header(volume, node, &executable)?;
    let installed = format!("/Applications/{name}.app");
    if let Some((path, _)) = interpreter(&head, &installed)? {
        (head, size) = header(volume, node, &path[installed.len() + 1..])?;
    }
    let slices = libmacho::slices_in(&head, size).map_err(|_| Error::Unsupported("the program is not a Mach-O file"))?;
    let has = |cpu| slices.iter().any(|s| s.cpu == cpu);

    let id: String = text("CFBundleIdentifier").unwrap_or("").chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')).take(100).collect();
    let version = text("CFBundleShortVersionString").or_else(|| text("CFBundleVersion")).unwrap_or("");
    let icon = text("CFBundleIconFile").filter(|n| !n.is_empty()).and_then(|name| {
        let exact = format!("Contents/Resources/{name}");
        let file = below(volume, node, &exact).or_else(|| below(volume, node, &format!("{exact}.icns")))?;
        icon::from_icns(&volume.content(file, 8 << 20).ok()?)
    });
    let (mut size, mut files) = (0u64, 0);
    walk(volume, node, &mut |n, _| {
        size = size.saturating_add(volume.nodes[n].size);
        files += 1;
        Ok(())
    })?;
    Ok(App {
        node,
        name,
        id,
        version: line(version, 40),
        executable,
        intel: has(libmacho::CPU_X86_64),
        arm: has(libmacho::CPU_ARM64),
        size,
        files,
        icon,
        opens: documents::opens(&info),
    })
}

fn walk(volume: &Volume, top: usize, f: &mut dyn FnMut(usize, &str) -> Result<()>) -> Result<()> {
    // The volume bounds its depth, so the list of open folders stays small.
    let mut open = alloc::vec![(top, String::new())];
    while let Some((folder, path)) = open.pop() {
        for &n in &volume.nodes[folder].children {
            let name = &volume.nodes[n].name;
            let path = if path.is_empty() { name.clone() } else { format!("{path}/{name}") };
            f(n, &path)?;
            if volume.nodes[n].kind == Kind::Folder {
                open.push((n, path));
            }
        }
    }
    Ok(())
}

/// A link may only name something inside the bundle.
fn inside(path: &str, target: &str) -> bool {
    let mut depth = path.matches('/').count();
    !target.is_empty() && !target.starts_with('/') && target.split('/').all(|part| match part {
        "" | "." => true,
        ".." => depth.checked_sub(1).map(|d| depth = d).is_some(),
        _ => {
            depth += 1;
            true
        }
    })
}

/// Whether anyOS can store a file under this path, `before` bytes into a longer one.
fn allowed_name(path: &str, before: usize) -> Result<()> {
    if path.len() + before > PATH {
        return Err(Error::Unsupported("a path that is too long"));
    }
    if path.bytes().any(|b| b < 32 || b"\\:*?\"<>|".contains(&b)) {
        return Err(Error::Unsupported("a file name with characters that anyOS does not allow"));
    }
    Ok(())
}

/// Everything to create, folders before their contents.
pub fn plan(volume: &Volume, app: &App) -> Result<Vec<Entry>> {
    let (mut list, mut links) = (Vec::new(), Vec::new());
    let mut seen = BTreeSet::new();
    walk(volume, app.node, &mut |n, path| {
        allowed_name(path, STAGE.max(PLACE + app.name.len()))?;
        // The native file system does not distinguish case.
        if !seen.insert(path.to_lowercase()) {
            return Err(Error::Unsupported("file names that differ only in case"));
        }
        // These names belong to anyOS.
        if ["info.conf", "launch", "icon.ico"].contains(&path.to_lowercase().as_str()) {
            return Err(Error::Unsupported("a file name that anyOS uses itself"));
        }
        match volume.nodes[n].kind {
            Kind::Folder => list.push(Entry::Folder(path.into())),
            Kind::File => list.push(Entry::File(n, path.into())),
            Kind::Link => {
                let target = String::from_utf8(volume.content(n, 1024)?).map_err(|_| Error::Damaged("link"))?;
                if target.contains('\0') || !inside(path, &target) {
                    return Err(Error::Unsupported("a link that leaves the bundle"));
                }
                links.push(Entry::Link(path.into(), target));
            }
        }
        Ok(())
    })?;
    list.append(&mut links);
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links_stay_inside() {
        for (path, target, ok) in [
            ("Contents/a", "b", true), ("Contents/a", "../x", true), ("Contents/a", "../../x", false),
            ("a", "..", false), ("a", "/etc", false), ("a", "", false), ("a", "b/../../c", false),
            ("Contents/Frameworks/A.framework/A", "Versions/Current/A", true),
        ] {
            assert_eq!(inside(path, target), ok, "{path} -> {target}");
        }
    }
}
