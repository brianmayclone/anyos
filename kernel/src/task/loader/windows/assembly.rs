//! DLL redirection for the side-by-side assemblies an image's manifest names:
//! shared ones in C:\Windows\WinSxS, with publisher policy, and private ones
//! beside the executable. DLLs a program's manifest names itself come from
//! the program's folder, whatever the search flags say. Nothing else is probed.
use super::*;
use crate::fs::file::FileType;

const LIMIT: usize = 64 * 1024;

fn child(dir: &[u8], at: usize, id: Option<u32>, branch: bool) -> Option<usize> {
    let count = read_u16(dir, at + 12).ok()? as usize + read_u16(dir, at + 14).ok()? as usize;
    if count > 4096 {
        return None;
    }
    for i in 0..count {
        let entry = at + 16 + 8 * i;
        let key = read_u32(dir, entry).ok()?;
        if id.map_or(key > 65535, |v| v != key) {
            continue;
        }
        let value = read_u32(dir, entry + 4).ok()?;
        if (value >> 31 != 0) != branch {
            return None;
        }
        return Some((value & 0x7fff_ffff) as usize);
    }
    None
}

pub(super) fn embedded<'a>(data: &'a [u8], info: &PeImageInfo) -> Option<&'a str> {
    let (rva, size) = info.resources;
    if rva == 0 || size == 0 {
        return None;
    }
    let start = rva_to_file_offset(data, info, rva, size as usize)?;
    let dir = data.get(start..start + size as usize)?;
    let ty = child(dir, 0, Some(24), true)?;
    // Resource 1 describes a process, 2 an isolation-aware DLL.
    let app = child(dir, ty, Some(1 + info.is_dll as u32), true)?;
    let leaf = child(dir, app, None, false)?;
    let bytes = read_u32(dir, leaf + 4).ok()? as usize;
    if bytes == 0 || bytes > LIMIT {
        return None;
    }
    let off = read_u32(dir, leaf).ok()?.checked_sub(rva)? as usize;
    core::str::from_utf8(dir.get(off..off + bytes)?).ok()
}

#[path = "manifest.rs"]
mod manifest;
use manifest::Identity;

const STORE: &str = "/System/var/wxe/drive_c/Windows/WinSxS";

fn text(path: &str) -> Option<String> {
    String::from_utf8(image::manifest(path, LIMIT)?).ok()
}

fn names(path: &str, kind: FileType) -> Vec<String> {
    let entries = crate::fs::vfs::read_dir(path).unwrap_or_default();
    entries.into_iter().filter(|e| e.file_type == kind && !e.is_symlink).map(|e| e.name).collect()
}

fn starts(name: &str, prefix: &str) -> bool {
    name.get(..prefix.len()).is_some_and(|s| s.eq_ignore_ascii_case(prefix))
}

/// The version a policy assembly in the store selects, or the wanted one.
fn redirect(id: &Identity, wanted: [u16; 4], arch: &str, dirs: &[String]) -> [u16; 4] {
    let prefix = alloc::format!("{arch}_policy.{}.{}.{}_{}_", wanted[0], wanted[1], id.name, id.token);
    let mut chosen = wanted;
    let policies = alloc::format!("{STORE}/Policies");
    let old = names(&policies, FileType::Directory);
    let all = dirs.iter().map(|d| (STORE, d)).chain(old.iter().map(|d| (policies.as_str(), d)));
    for (root, dir) in all.filter(|(_, d)| starts(d, &prefix)) {
        let dir = alloc::format!("{root}/{dir}");
        for file in names(&dir, FileType::Regular) {
            let lower = file.to_ascii_lowercase();
            if !lower.ends_with(".policy") && !lower.ends_with(".manifest") {
                continue;
            }
            let ranges = text(&alloc::format!("{dir}/{file}"))
                .and_then(|xml| manifest::redirects(&xml, id, arch))
                .unwrap_or_default();
            for (low, high, new) in ranges {
                if (low..=high).contains(&wanted) && new > chosen {
                    chosen = new;
                }
            }
        }
    }
    chosen
}

/// Directory and DLL names of a strongly named assembly in the store.
fn shared(id: &Identity, arch: &str, dirs: &[String]) -> Option<(String, Vec<String>)> {
    let version = redirect(id, id.version?, arch, dirs);
    let [a, b, c, d] = version;
    let prefix = alloc::format!("{arch}_{}_{}_{a}.{b}.{c}.{d}_", id.name, id.token);
    let id = Identity { version: Some(version), ..*id };
    for dir in dirs.iter().filter(|d| starts(d, &prefix)) {
        let path = alloc::format!("{STORE}/{dir}");
        // Windows keeps manifests in one directory, packages that carry
        // them as a payload file install them beside the DLLs.
        let beside = names(&path, FileType::Regular).into_iter()
            .filter(|f| f.to_ascii_lowercase().ends_with(".manifest"))
            .map(|f| alloc::format!("{path}/{f}"));
        for file in core::iter::once(alloc::format!("{STORE}/Manifests/{dir}.manifest")).chain(beside) {
            let Some(xml) = text(&file) else { continue };
            if let Some(files) = manifest::files(&xml, &id, arch) {
                return Some((path, files.into_iter().map(String::from).collect()));
            }
        }
    }
    None
}

fn private(id: &Identity, arch: &str, app: &str) -> Option<(String, Vec<String>)> {
    let name = id.name;
    for dir in [String::from(app), alloc::format!("{app}/{name}")] {
        let Some(xml) = text(&alloc::format!("{dir}/{name}.manifest")) else { continue };
        if let Some(files) = manifest::files(&xml, id, arch) {
            return Some((dir, files.into_iter().map(String::from).collect()));
        }
    }
    None
}

/// DLL name (lower case) and native path of every file the image's own
/// manifest binds to an assembly or to the program's folder.
pub(crate) fn imports(app: &str, data: &[u8], info: &PeImageInfo) -> Vec<(String, String)> {
    let mut result: Vec<(String, String)> = Vec::new();
    let arch = if info.i386 { "x86" } else { "amd64" };
    let Some(xml) = embedded(data, info) else { return result };
    if !info.is_dll && !app.is_empty() {
        for file in manifest::own_files(xml).unwrap_or_default() {
            let path = alloc::format!("{app}/{file}");
            if crate::fs::vfs::stat(&path).is_ok() {
                result.push((file.to_ascii_lowercase(), path));
            }
        }
    }
    let Some(deps) = manifest::dependencies(xml, arch) else { return result };
    let mut dirs = None;
    for id in deps {
        let mut found = None;
        if !id.token.is_empty() {
            let dirs = dirs.get_or_insert_with(|| names(STORE, FileType::Directory));
            found = shared(&id, arch, dirs);
        }
        if found.is_none() && !app.is_empty() {
            found = private(&id, arch, app);
        }
        let Some((dir, files)) = found else { continue };
        for file in files {
            if result.len() >= 512 {
                return result;
            }
            result.push((file.to_ascii_lowercase(), alloc::format!("{dir}/{file}")));
        }
    }
    result
}
