//! Package components used by the main program. Keep them inside its private
//! staging tree so update and removal cannot affect another application's copy.
use super::below;
use alloc::{collections::BTreeSet, format, string::String, vec};
use libdmg::{Error, Kind, Result, Volume};
use libmacho::{DylibKind, Image, Slice};

pub const ROOT: &str = "/Library/Frameworks/";
pub const DEST: &str = "Contents/Frameworks";
const MISSING: Error = Error::Unsupported("the package is missing a required framework or version");

/// Keep the version path intact. Never look up a component on the host.
pub fn parts(path: &str) -> Result<(&str, &str)> {
    let (name, rest) = path.strip_prefix(ROOT).and_then(|s| s.split_once('/')).ok_or(MISSING)?;
    if !name.strip_suffix(".framework").is_some_and(|s| !s.is_empty())
        || rest.split('/').any(|p| matches!(p, "" | "." | "..")) {
        return Err(Error::Damaged("framework path"));
    }
    Ok((name, rest))
}

pub fn require(volume: &Volume, path: &str, roots: &mut BTreeSet<usize>) -> Result<usize> {
    let (name, rest) = parts(path)?;
    let root = below(volume, 0, &format!("Library/Frameworks/{name}"))
        .filter(|&i| volume.nodes[i].kind == Kind::Folder).ok_or(MISSING)?;
    let file = resolve(volume, root, rest)?;
    roots.insert(root);
    Ok(file)
}

/// Resolve aliases such as Versions/Current using only this framework's
/// package entries. Never follow a link on the installing system.
fn resolve(volume: &Volume, root: usize, rest: &str) -> Result<usize> {
    let mut at = root;
    let mut todo: alloc::vec::Vec<_> = rest.split('/').rev().map(String::from).collect();
    let mut remaining = 32;
    while let Some(part) = todo.pop() {
        if volume.nodes[at].kind != Kind::Folder {
            return Err(MISSING);
        }
        match part.as_str() {
            "" | "." => continue,
            ".." if at == root => return Err(Error::Damaged("link outside framework")),
            ".." => at = volume.nodes[at].parent,
            name => {
                let child = volume.child(at, name).ok_or(MISSING)?;
                if volume.nodes[child].kind != Kind::Link {
                    at = child;
                    continue;
                }
                if remaining == 0 {
                    return Err(Error::Damaged("too many framework links"));
                }
                remaining -= 1;
                let data = volume.content(child, 1024)?;
                let target = core::str::from_utf8(&data).map_err(|_| Error::Damaged("link"))?;
                let target = if target.starts_with('/') {
                    let (name, rest) = parts(target)?;
                    if volume.nodes[root].name != name {
                        return Err(Error::Damaged("link outside framework"));
                    }
                    at = root;
                    rest
                } else {
                    target
                };
                todo.extend(target.split('/').rev().map(String::from));
            }
        }
    }
    (volume.nodes[at].kind == Kind::File).then_some(at).ok_or(MISSING)
}

/// Read just the load commands, even for applications hundreds of MB in size.
pub fn dependencies(volume: &Volume, file: usize, slices: &[Slice], roots: &mut BTreeSet<usize>) -> Result<()> {
    for slice in slices {
        if !matches!(slice.cpu, libmacho::CPU_ARM64 | libmacho::CPU_X86_64) {
            continue;
        }
        let bad = Error::Damaged("Mach-O load commands");
        if slice.size < 32 {
            return Err(bad);
        }
        let mut size = [0; 4];
        volume.read(file, slice.offset + 20, &mut size)?;
        let len = 32 + u32::from_le_bytes(size) as u64;
        if len > slice.size || len > 16 << 20 {
            return Err(bad);
        }
        let mut data = vec![0; len as usize];
        volume.read(file, slice.offset, &mut data)?;
        for lib in Image::dependencies(&data).map_err(|_| bad)? {
            if lib.kind != DylibKind::Weak && lib.path.starts_with(ROOT) {
                require(volume, lib.path, roots)?;
            }
        }
    }
    Ok(())
}

/// Convert absolute links within the selected components to relative links.
/// A relative link from a framework must stay in that framework.
pub fn link(volume: &Volume, roots: &BTreeSet<usize>, path: &str, target: String) -> Result<String> {
    if !target.starts_with(ROOT) {
        return Ok(target);
    }
    let (name, rest) = parts(&target)?;
    if !roots.iter().any(|&i| volume.nodes[i].name == name) {
        return Err(Error::Unsupported("a link to a framework outside the application"));
    }
    let dest = format!("{DEST}/{name}/{rest}");
    let common = path.split('/').zip(dest.split('/')).take_while(|(a, b)| a == b).count()
        .min(path.matches('/').count());
    let up = "../".repeat(path.matches('/').count() - common);
    let tail = dest.split('/').skip(common).collect::<alloc::vec::Vec<_>>().join("/");
    Ok(format!("{up}{tail}"))
}
