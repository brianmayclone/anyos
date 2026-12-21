//! Static Win64 imports from unsigned, application-private Win32 assemblies.
//! No probing of arbitrary subdirectories, shared assemblies or search paths.
use super::*;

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

fn embedded<'a>(data: &'a [u8], info: &PeImageInfo) -> Option<&'a str> {
    let (rva, size) = info.resources;
    if rva == 0 || size == 0 {
        return None;
    }
    let start = rva_to_file_offset(data, info, rva, size as usize)?;
    let dir = data.get(start..start + size as usize)?;
    let ty = child(dir, 0, Some(24), true)?;
    let app = child(dir, ty, Some(1), true)?;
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
use manifest::parse;

pub(super) fn imports(dir: &str, data: &[u8], info: &PeImageInfo) -> Vec<(String, String)> {
    let mut files = Vec::new();
    if dir.is_empty() {
        return files;
    }
    let Some(deps) = embedded(data, info).and_then(|s| parse(s, None)) else {
        return files;
    };
    for (name, version) in deps {
        let path = alloc::format!("{dir}/{name}/{name}.manifest");
        let Some(buf) = image::manifest(&path, LIMIT) else {
            continue;
        };
        let Some(entries) = core::str::from_utf8(&buf)
            .ok()
            .and_then(|xml| parse(xml, Some((name, version))))
        else {
            continue;
        };
        for (dll, _) in entries {
            if files.len() == 256 {
                return files;
            }
            files.push((
                dll.to_ascii_lowercase(),
                alloc::format!("{dir}/{name}/{dll}"),
            ));
        }
    }
    files
}
