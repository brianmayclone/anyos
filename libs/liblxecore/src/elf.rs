use crate::config::LxeConfig;
use crate::model::ElfDiag;
use crate::rootfs::{
    linux_path_in_rootfs, path_exists, path_exists_no_follow, print_path_probe,
    resolve_rootfs_symlink_path, rootfs_for_path,
};
use alloc::string::String;
use anyos_std::fs;

pub(crate) mod header;
use header::*;

pub(crate) fn diagnose_linux_binary(config: &LxeConfig, label: &str, path: &str) {
    let read_path =
        resolve_rootfs_symlink_path(&config.rootfs, path).unwrap_or_else(|| String::from(path));
    let file = match fs::File::open(&read_path) {
        Ok(file) => file,
        Err(_) => {
            anyos_std::eprintln!("[ERROR]\t{}: cannot read '{}'", label, path);
            return;
        }
    };
    let Some(info) = inspect_elf(&file) else {
        anyos_std::eprintln!(
            "[ERROR]\t{}: '{}' is not a supported little-endian x86 ELF binary",
            label, path
        );
        return;
    };
    if info.entry == 0 {
        anyos_std::eprintln!(
            "[WARN]\t{}: ELF entry point is 0; loader may reject this binary",
            label
        );
    }
    if let Some(interp) = info.interp_path {
        let rootfs = rootfs_for_path(config, path);
        let resolved = linux_path_in_rootfs(&rootfs, &interp);
        let final_path =
            resolve_rootfs_symlink_path(&rootfs, &resolved).unwrap_or_else(|| resolved.clone());
        if !(path_exists_no_follow(&resolved) || path_exists(&final_path)) {
            anyos_std::eprintln!("[ERROR]\t{}: missing PT_INTERP {}", label, interp);
            anyos_std::eprintln!("[ERROR]\t{}: expected interpreter at {}", label, resolved);
            print_path_probe(label, &resolved);
            print_path_probe(
                label,
                &linux_path_in_rootfs(
                    &rootfs,
                    if info.i386 {
                        "/lib/i386-linux-gnu/ld-linux.so.2"
                    } else {
                        "/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2"
                    },
                ),
            );
        }
    }
}

/// Whether the file names its interpreter in the first line.
pub(crate) fn is_script(path: &str, rootfs: &str) -> bool {
    let path = resolve_rootfs_symlink_path(rootfs, path).unwrap_or_else(|| String::from(path));
    let mut start = [0u8; 2];
    fs::File::open(&path).is_ok_and(|file| read_at(&file, 0, &mut start).is_some()) && &start == b"#!"
}

// Diagnostic reads should not duplicate the loader's file-sized I/O or
// allocation. Use one open handle, including for non-adjacent PT_INTERP.
fn read_at(file: &fs::File, offset: u64, mut out: &mut [u8]) -> Option<()> {
    if fs::lseek64(file.fd(), offset.try_into().ok()?, 0)? != offset {
        return None;
    }
    while !out.is_empty() {
        let n = fs::read(file.fd(), out) as usize;
        if n == 0 || n > out.len() {
            return None;
        }
        out = &mut out[n..];
    }
    Some(())
}

fn inspect_elf(file: &fs::File) -> Option<ElfDiag> {
    let mut header = [0u8; 64];
    let len = (file.metadata().ok()?[1] as usize).min(header.len());
    let data = &mut header[..len];
    read_at(file, 0, data)?;
    let Layout { i386, phoff, phentsize, table_len } = layout(data)?;
    let mut table = alloc::vec![0; table_len];
    read_at(file, phoff, &mut table)?;
    let mut interp_path = None;
    for ph in table.chunks_exact(phentsize) {
        if read_u32(ph, ELF64_PH_TYPE)? != PT_INTERP {
            continue;
        }
        let offset = width(i386, ph, if i386 { 4 } else { ELF64_PH_OFFSET })?;
        let size = width(i386, ph, if i386 { 16 } else { ELF64_PH_FILESZ })?;
        if size == 0 || size > 512 {
            continue;
        }
        let mut path = [0; 512];
        let raw = &mut path[..size as usize];
        if read_at(file, offset, raw).is_none() {
            continue;
        }
        let nul = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
        if let Ok(path) = core::str::from_utf8(&raw[..nul]) {
            if !path.is_empty() {
                interp_path = Some(String::from(path));
            }
        }
    }

    Some(ElfDiag {
        i386,
        entry: width(i386, data, ELF64_E_ENTRY)?,
        is_dyn: read_u16(data, ELF64_E_TYPE)? == ET_DYN,
        interp_path,
    })
}
