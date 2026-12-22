//! Seed a complete demand-start service in the shared SCM view. This runs
//! offline during installation too. No PE is executed and existing service
//! configuration (including disabling it) belongs to the administrator.
use crate::rootfs::{ensure_dir, path_exists};
use alloc::format;
use alloc::vec::Vec;
use anyos_std::{fs, process};

fn string(kind: u32, text: &str) -> Vec<u8> {
    let mut record = kind.to_le_bytes().to_vec();
    for unit in text.encode_utf16().chain(core::iter::once(0)) {
        record.extend_from_slice(&unit.to_le_bytes());
    }
    record
}

fn number(value: u32) -> Vec<u8> {
    let mut record = 4u32.to_le_bytes().to_vec();
    record.extend_from_slice(&value.to_le_bytes());
    record
}

const PATH: &str = "Windows/WXERegistry/800000026/KSYSTEM/KCURRENTCONTROLSET/KSERVICES";

pub(crate) fn present(drive: &str) -> bool {
    path_exists(&format!("{drive}/{PATH}/KMSISERVER"))
}

/// True if the machine hive has a service that starts with the system.
/// services.exe reads the complete configuration. This only avoids a PE
/// launch during boot on systems without such a service.
pub(crate) fn automatic(drive: &str) -> bool {
    let root = format!("{drive}/{PATH}");
    fs::read_dir(&root).is_ok_and(|mut entries| {
        entries.any(|entry| {
            fs::read_to_vec(&format!("{root}/{}/VSTART", entry.name))
                .is_ok_and(|bytes| bytes == number(2))
        })
    })
}

pub(crate) fn seed(drive: &str) -> bool {
    // registry.c uses the HKLM 64-bit view and uppercase K/V components
    // for the service database, including requests from PE32.
    let mut dir = format!("{drive}");
    for part in PATH.split('/') {
        dir.push('/');
        dir.push_str(part);
        if !ensure_dir(&dir) {
            return false;
        }
    }
    let key = format!("{dir}/KMSISERVER");
    if path_exists(&key) {
        return true;
    }
    // A previous interrupted setup may have left an incomplete staging
    // directory. Never reuse its contents, even if a process ID repeats.
    let Some(stage) = (0..32)
        .map(|n| format!("{dir}/.msi-{}-{n}", process::getpid()))
        .find(|path| fs::mkdir(path) == 0)
    else {
        return false;
    };
    let values = [
        ("VIMAGEPATH", string(2, r"C:\Windows\System32\wxeinst.exe")),
        ("VDISPLAYNAME", string(1, "Windows Installer")),
        ("VOBJECTNAME", string(1, "LocalSystem")),
        ("VSTART", number(3)),
        ("VERRORCONTROL", number(1)),
        ("VTYPE", number(16)),
    ];
    let complete = values.iter().all(|(name, bytes)| {
        fs::write_bytes(&format!("{stage}/{name}"), bytes).is_ok()
    });
    if complete && !path_exists(&key) && fs::rename(&stage, &key) == 0 {
        return true;
    }
    for (name, _) in values {
        fs::unlink(&format!("{stage}/{name}"));
    }
    fs::unlink(&stage);
    path_exists(&key)
}
