//! Static PE32 DLLs beside the executable. Never search the caller's current
//! directory. The process runtime owns system imports, even on a name clash.
//! Only an explicit provider selection maps an application's own d3d9.dll.
//! The Visual C++ runtime is no part of Windows, so an installed one is used.
use super::*;

/// System directory of 32-bit programs.
pub(super) const SYSTEM: &str = "/System/var/wxe/drive_c/Windows/SysWOW64";

pub(super) struct Module {
    pub name: String,
    pub path: String,
    pub data: Vec<u8>,
    pub info: PeImageInfo,
    named: BTreeMap<String, u32>,
    ordinals: Vec<u32>,
    first: u32,
}

impl Module {
    pub fn resolve(&self, name: Option<&str>, ordinal: u32) -> Option<u32> {
        if let Some(name) = name {
            return self.named.get(name).copied();
        }
        let index = ordinal.checked_sub(self.first)? as usize;
        self.ordinals
            .get(index)
            .copied()
            .filter(|&address| address != 0)
    }

    fn index_exports(&mut self) -> Result<(), &'static str> {
        let data = &self.data;
        let info = &self.info;
        if info.export_rva == 0 && info.export_size == 0 {
            return Ok(());
        }
        let dir = offset(data, info, info.export_rva, 40)?;
        self.first = read_u32(data, dir + 16)?;
        let count = read_u32(data, dir + 20)? as usize;
        let names = read_u32(data, dir + 24)? as usize;
        if count > MAX_EXPORTS_PER_DLL || names > MAX_EXPORTS_PER_DLL {
            return Err(BAD);
        }
        let functions = offset(data, info, read_u32(data, dir + 28)?, 4 * count)?;
        let end = info.export_rva.checked_add(info.export_size).ok_or(BAD)?;
        for i in 0..count {
            let rva = read_u32(data, functions + 4 * i)?;
            // Holes and unsupported forwarders cannot be used as call targets.
            let address = if rva == 0 || (info.export_rva..end).contains(&rva) {
                0
            } else {
                if !tls::section_contains(data, info, rva, 1, 0) {
                    return Err(BAD);
                }
                (info.image_base + rva as u64) as u32
            };
            self.ordinals.push(address);
        }
        if names != 0 {
            let labels = offset(data, info, read_u32(data, dir + 32)?, 4 * names)?;
            let indices = offset(data, info, read_u32(data, dir + 36)?, 2 * names)?;
            // Many labels can share one long text. Bound what they take together.
            let mut room: usize = 8 << 20;
            for i in 0..names {
                let index = read_u16(data, indices + 2 * i)? as usize;
                let address = *self.ordinals.get(index).ok_or(BAD)?;
                if address != 0 {
                    let name = read_cstr_rva(data, info, read_u32(data, labels + 4 * i)?, MAX_SYMBOL_BYTES)?;
                    room = room.checked_sub(name.len()).ok_or(BAD)?;
                    self.named.insert(name, address);
                }
            }
        }
        Ok(())
    }
}

pub(super) fn dependencies(data: &[u8], info: &PeImageInfo, provider: bool) -> Result<Vec<String>, &'static str> {
    let mut names = Vec::new();
    if info.import_rva == 0 && info.import_size == 0 {
        return Ok(names);
    }
    let table = offset(data, info, info.import_rva, info.import_size as usize)?;
    for i in 0..(info.import_size as usize / 20).min(MAX_IMPORT_DESCRIPTORS) {
        let rva = read_u32(data, table + i * 20 + 12)?;
        if rva == 0 {
            return Ok(names);
        }
        let name = read_cstr_rva(data, info, rva, 256)?.to_ascii_lowercase();
        if (!system(&name) || installable(&name) || (provider && name == "d3d9.dll"))
            && !name.starts_with("api-ms-")
            && !name.starts_with("ext-ms-")
            && name.ends_with(".dll")
            && !name.contains([':', '/', '\\'])
            && name != "wxe32.dll"
        {
            names.push(name);
        }
    }
    Err(BAD)
}

pub(super) fn assembly_path(assemblies: &[(String, String)], name: &str) -> Option<String> {
    assemblies.iter().find(|(dll, _)| dll == name).map(|(_, path)| path.clone())
}

/// Add the assemblies of an image's own manifest. One process keeps one
/// version of a DLL, the first image that names it decides.
pub(super) fn bind(
    assemblies: &mut Vec<(String, String)>,
    dir: &str,
    data: &[u8],
    info: &PeImageInfo,
) {
    for (dll, path) in assembly::imports(dir, data, info) {
        if assemblies.len() < 512 && assembly_path(assemblies, &dll).is_none() {
            assemblies.push((dll, path));
        }
    }
}

// Use an explicit DFS stack so import chains cannot consume the kernel stack.
// Register before visiting dependencies (cycles), initialize in postorder.
pub(super) fn load(
    pd: PhysAddr,
    path: &str,
    data: &[u8],
    info: &PeImageInfo,
    provider: bool,
    assemblies: &mut Vec<(String, String)>,
    pages: &mut u32,
    missing: &mut Option<String>,
) -> Result<Vec<Module>, &'static str> {
    use crate::fs::{permissions, vfs};
    let mut result = Vec::new();
    let Some((dir, _)) = path.rsplit_once('/') else {
        return Ok(result);
    };
    bind(assemblies, dir, data, info);
    let mut pending = alloc::vec![(dependencies(data, info, provider)?, None)];
    let mut seen = alloc::collections::BTreeSet::new();
    let mut base = align_up(
        (info.image_base + info.size_of_image as u64).max(0x3000_0000),
        65536,
    );
    let mut budget = 128u64 << 20;
    while let Some((deps, _)) = pending.last_mut() {
        let Some(name) = deps.pop() else {
            if let Some((_, Some(module))) = pending.pop() {
                result.push(module);
            }
            continue;
        };
        if !seen.insert(name.clone()) {
            continue;
        }
        // Beside the program first, then installed system libraries.
        let local = assembly_path(assemblies, &name).unwrap_or_else(|| {
            let beside = alloc::format!("{}/{}", dir, name);
            if vfs::lstat(&beside).is_ok() { beside } else { alloc::format!("{SYSTEM}/{name}") }
        });
        let file = match super::image::Library32::open(&local) {
            Ok(Some(file)) => file,
            Ok(None) => {
                if !system(&name) && !super::startup::system(&name) {
                    missing.get_or_insert(name);
                }
                continue;
            }
            Err(()) => return Err("wxe: application DLL permission denied"),
        };
        if file.size > budget || result.len() + pending.len() > MAX_WXE_DLLS {
            return Err("wxe: PE32 DLL limit exceeded");
        }
        let mut data = file.read().map_err(|_| BAD)?;
        let mut info = inspect_pe(&data, true)?;
        if !info.i386 || !info.is_dll {
            // Report the import, not the directory of the installation.
            crate::serial_verbose_println!(
                "wxe pe32: rejected import {:?}: {} {}",
                name,
                if info.i386 { "PE32" } else { "PE32+" },
                if info.is_dll { "DLL" } else { "EXE" }
            );
            return Err("wxe: expected PE32 DLL");
        }
        budget = budget
            .checked_sub((data.len() as u64).max(info.size_of_image as u64))
            .ok_or(BAD)?;
        rebase_at(&mut data, &mut info, base)?;
        base = base.max(align_up(info.image_base + info.size_of_image as u64, 65536));
        if base > RUNTIME
            || (info.entry_rva != 0
                && !tls::section_contains(&data, &info, info.entry_rva, 1, IMAGE_SCN_MEM_EXECUTE))
        {
            return Err(INVALID_ENTRY);
        }
        *pages += map_pe_module_into_pd(&mut data, pd, &mut info)?;
        let deps = dependencies(&data, &info, provider)?;
        bind(assemblies, dir, &data, &info);
        let mut module = Module {
            name,
            path: local,
            data,
            info,
            named: BTreeMap::new(),
            ordinals: Vec::new(),
            first: 0,
        };
        module.index_exports()?;
        pending.push((deps, Some(module)));
    }
    Ok(result)
}
