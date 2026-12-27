// SPDX-License-Identifier: MIT
//! Offline upgrade of an installed anyOS volume. No partition edits, format,
//! account creation, shell hooks, or fallback to the fresh-install script.
extern crate alloc;
use crate::target::{DiskEntry, Installed};
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::fs::{self, File, Read};
use libtls::crypto::sha256::Sha256;

#[path = "../../../bin/sysupdate/src/journal.rs"]
mod journal;
#[path = "../../../bin/sysupdate/src/manifest.rs"]
mod manifest;
#[path = "../../../bin/sysupdate/src/replacement.rs"]
mod replacement;
use journal::Place;
use replacement::{announce, matches, parents, prepare, publish, stat, Change};
type Result<T> = core::result::Result<T, &'static str>;

const ROOT: &str = "/mnt/target";
const ESP: &str = "/mnt/updateesp";
const LOCK: &str = "/mnt/target/System/.sysupdate";
const PLACE: Place = Place { root: ROOT, boot: ESP };
const BOOT: &str = "/System/Boot/bootx64.efi";
const EFI_TARGET: &str = "/mnt/updateesp/EFI/BOOT/BOOTX64.EFI";
const KERNEL_TARGET: &str = "/mnt/updateesp/System/kernel.bin";
const PLAN: &str = "/install/update.manifest";
const CHANGED: &str = "The existing installation has changed. Upgrade stopped.";
const RELEASE: &str = "The update manifest is incomplete or does not match this installer.";

fn mount(id: u8, path: &str) -> Result<()> {
    if fs::mount(path, &format!("{}", id), 0) == 0 {
        Ok(())
    } else {
        Err("Cannot mount the selected anyOS volume.")
    }
}

fn with_volume<T>(id: u8, path: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
    mount(id, path)?;
    let result = f();
    if fs::umount(path) != 0 {
        return Err("Could not unmount the destination.");
    }
    result
}

/// Require independent filesystem, system binary, and account markers.
/// Older media did not publish /System/version. Do not invent a version.
fn identify(esp: Option<u8>, table: u32) -> Result<Installed> {
    let mut hash = Sha256::new();
    for dir in [
        "/System",
        "/Users",
        "/Applications",
        "/Libraries",
        "/System/etc",
        "/System/bin",
    ] {
        if !stat(&format!("{ROOT}{dir}"))?.is_some_and(|s| s[0] == 1) {
            return Err(CHANGED);
        }
    }
    for path in [
        "/System/init",
        "/System/login",
        "/System/krnl64",
        "/System/bin/confd",
        "/System/compositor/compositor",
        "/Libraries/libanyui.so",
    ] {
        if esp.is_some() && path == manifest::KERNEL {
            continue;
        }
        let full = format!("{ROOT}{path}");
        parents(&full, false, ROOT.len())?;
        let meta = stat(&full)?
            .filter(|s| s[0] == 0 && s[1] >= 512)
            .ok_or(CHANGED)?;
        hash.update(&meta[1].to_le_bytes());
        let mut f = File::open(&full).map_err(|_| CHANGED)?;
        let mut head = [0; 512];
        if f.read(&mut head).ok() != Some(512) {
            return Err(CHANGED);
        }
        hash.update(&head);
    }
    let marker = "/mnt/target/System/version";
    let version = if let Some(meta) = stat(marker)? {
        if meta[0] != 0 || !(1..=64).contains(&meta[1]) {
            return Err(CHANGED);
        }
        let s = fs::read_to_string(marker).map_err(|_| CHANGED)?;
        manifest::version(s.trim()).map_err(|_| CHANGED)?;
        Some(String::from(s.trim()))
    } else {
        None
    };
    Ok(Installed {
        esp,
        table,
        identity: hash.finalize(),
        version,
    })
}

#[cfg(target_os = "none")]
pub fn detect(d: &DiskEntry, all: &[DiskEntry]) -> Option<Installed> {
    use libvolume::{
        table::{
            installer::{reset_fingerprint, ESP_SECTORS},
            Table,
        },
        Disk,
    };
    let parent = all.iter().find(|p| {
        p.disk_id == d.disk_id
            && p.partition_index.is_none()
            && p.setup_target
            && !p.installer_media
    })?;
    let raw = crate::helpers::raw(parent).ok()?;
    let mut b = [0; 512];
    raw.read(d.start_lba, &mut b).ok()?;
    if &b[3..11] != b"EXFAT   "
        || b[100..104] != 0x414E594Fu32.to_le_bytes()
        || b[108] != 9
        || b[510..] != [0x55, 0xaa]
        || b[72..80] != d.size_sectors.to_le_bytes()
    {
        return None;
    }
    let table = Table::load(&raw).ok()?;
    let data = table
        .parts
        .iter()
        .find(|p| p.start == d.start_lba && p.sectors == d.size_sectors && !p.protected)?;
    let esp = if table.is_gpt() {
        if data.kind != 0xbd {
            return None;
        }
        let paired = table.parts.iter().find(|p| {
            p.end() == data.start && (p.sectors == ESP_SECTORS || p.sectors == 65536) && p.protected
        })?;
        let part = all.iter().find(|p| {
            p.disk_id == d.disk_id
                && p.start_lba == paired.start
                && p.size_sectors == paired.sectors
                && p.partition_index.is_some()
                && p.setup_target
                && !p.installer_media
        })?;
        raw.read(paired.start, &mut b).ok()?;
        if &b[3..11] != b"ANYOS   "
            || &b[54..62] != b"FAT16   "
            || b[28..32] != (paired.start as u32).to_le_bytes()
            || b[32..36] != (paired.sectors as u32).to_le_bytes()
            || b[510..] != [0x55, 0xaa]
        {
            return None;
        }
        // Table::load has already verified both GPT copies and their CRCs.
        // Require an ESP GUID, not merely an adjacent protected partition.
        raw.read(1, &mut b).ok()?;
        let entries = u64::from_le_bytes(b[72..80].try_into().ok()?);
        raw.read(entries.checked_add(u64::from(paired.index / 4))?, &mut b)
            .ok()?;
        let o = usize::from(paired.index % 4) * 128;
        if b[o..o + 16]
            != [
                0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0, 0xa0, 0xc9, 0x3e,
                0xc9, 0x3b,
            ]
            || b[o + 48..o + 56] != [0; 8]
        {
            return None;
        }
        Some(part.device_id)
    } else {
        if data.kind != 7
            || !data.active
            || data.index != 0
            || data.start != crate::state::PARTITION_START as u64
            || d.disk_id != 0
            || table
                .parts
                .iter()
                .any(|p| p.index != 0 && (p.active || p.kind != 0xcf))
        {
            return None;
        }
        None
    };
    let fingerprint = reset_fingerprint(&raw).ok()?;
    with_volume(d.device_id, ROOT, || identify(esp, fingerprint)).ok()
}

#[cfg(not(target_os = "none"))]
pub fn detect(_: &DiskEntry, _: &[DiskEntry]) -> Option<Installed> {
    None
}

/// Size and paths of the release on this medium.
pub fn payload() -> Option<(u64, Vec<String>)> {
    let bytes = release().ok()?;
    let plan = manifest::parse(&bytes).ok()?;
    let size = plan.files.iter().map(|f| u64::from(f.size)).sum();
    Some((size, plan.files.iter().map(|f| String::from(f.path)).collect()))
}

/// The disc's file system does not keep the case of names, the release does.
/// Finds the last component of `path` as it was published.
pub fn published_name<'a>(release: &'a [String], path: &str) -> Option<&'a str> {
    release.iter().find_map(|file| {
        let head = file.get(..path.len())?;
        let whole = matches!(file.as_bytes().get(path.len()), None | Some(b'/'));
        (whole && head.eq_ignore_ascii_case(path)).then(|| head.rsplit('/').next())?
    })
}

fn release() -> Result<Vec<u8>> {
    let len = stat(PLAN)?
        .filter(|s| s[0] == 0 && (1..=3 * 1024 * 1024).contains(&s[1]))
        .ok_or(RELEASE)?[1];
    let bytes = fs::read_to_vec(PLAN).map_err(|_| RELEASE)?;
    if bytes.len() != len as usize {
        return Err(RELEASE);
    }
    Ok(bytes)
}

fn update(installed: &Installed, progress: fn(u32), phase: fn(&str), log: fn(&str)) -> Result<()> {
    // The flat anyOS executable format does not identify a CPU. The system
    // UI shared object is an ELF library and is mandatory on older builds too.
    let mut header = [0; 20];
    let mut lib = File::open("/mnt/target/Libraries/libanyui.so").map_err(|_| CHANGED)?;
    if lib.read(&mut header).ok() != Some(header.len())
        || &header[..7] != b"\x7fELF\x02\x01\x01"
        || header[18..20] != 62u16.to_le_bytes()
    {
        return Err("The existing system is not a supported x86-64 installation.");
    }
    drop(lib);
    let bytes = release()?;
    let plan = manifest::parse(&bytes).map_err(|_| RELEASE)?;
    if option_env!("ANYOS_VERSION") != Some(plan.tag)
        || ![
            "/System/init",
            "/System/login",
            "/System/version",
            BOOT,
            "/System/bin/confd",
            "/System/compositor/compositor",
            "/Libraries/libanyui.so",
        ]
        .iter()
        .all(|p| plan.files.iter().any(|f| f.path == *p && f.size != 0))
    {
        return Err(RELEASE);
    }
    if let Some(old) = installed.version.as_deref() {
        if manifest::version(old)? > manifest::version(plan.tag)? {
            return Err("Cannot downgrade this installation.");
        }
    }
    // Do not mix the legacy tree-copy journal with the release updater.
    // init could otherwise roll back this upgrade on the next boot.
    if stat("/mnt/target/.anyos-upgrade")?.is_some()
        && stat("/mnt/target/.anyos-upgrade/pending")?.is_some()
    {
        return Err("Finish the previous upgrade before starting another.");
    }
    let version = plan
        .files
        .iter()
        .find(|f| f.path == "/System/version")
        .ok_or(RELEASE)?;
    if version.size > 64
        || !matches(version.path, version, &mut [0; 64])?
        || fs::read_to_string(version.path)
            .map_err(|_| RELEASE)?
            .trim()
            != plan.tag
    {
        return Err(RELEASE);
    }
    let mut targets: Vec<_> = plan
        .files
        .iter()
        .map(|f| (f, format!("{ROOT}{}", f.path), false))
        .collect();
    if installed.esp.is_some() {
        for (src, dst) in [(BOOT, EFI_TARGET), (manifest::KERNEL, KERNEL_TARGET)] {
            let item = plan.files.iter().find(|f| f.path == src).ok_or(RELEASE)?;
            targets.push((item, String::from(dst), true));
        }
    }
    const UNFINISHED: &str = "An unfinished update was found.";
    if journal::pending(PLACE) {
        log("Finishing an update that was interrupted");
        journal::recover(PLACE).map_err(|_| UNFINISHED)?;
    }
    let mut buf = vec![0; 64 * 1024];
    let mut changes = Vec::new();
    let mut needed = [8 * 1024 * 1024u64, 0];
    phase("Checking system files");
    log(&format!(
        "Checking {} files for anyOS {}",
        targets.len(),
        plan.tag
    ));
    // Give each metadata lookup a small cost, even for empty files.
    let weight = |size: u32| u64::from(size) + 8192;
    let check_total: u64 = targets.iter().map(|(f, _, _)| weight(f.size)).sum();
    let mut checked = 0u64;
    for (file, target, boot) in &targets {
        progress(5 + (checked * 32 / check_total) as u32);
        checked += weight(file.size);
        if !boot {
            parents(target, false, ROOT.len())?
        }
        // A previous swap can leave the new target in place alongside its backup.
        let (temp, backup) = match target.as_str() {
            KERNEL_TARGET => (
                format!("{ESP}/System/kernel.new"),
                format!("{ESP}/System/kernel.bak"),
            ),
            EFI_TARGET => (
                format!("{ESP}/EFI/BOOT/bootx64.new"),
                format!("{ESP}/EFI/BOOT/bootx64.bak"),
            ),
            _ => (format!("{target}.au-new"), format!("{target}.au-old")),
        };
        journal::settle(target, &temp, &backup, *boot).map_err(|_| UNFINISHED)?;
        let info = stat(target)?;
        if *boot && !info.is_some_and(|s| s[0] == 0 && s[1] != 0) {
            return Err("The anyOS boot volume is incomplete.");
        }
        if matches(target, file, &mut buf)? {
            continue;
        }
        needed[*boot as usize] += file.size as u64 + 8192;
        changes.push(Change {
            file,
            target,
            temp,
            backup,
            existed: info.is_some(),
            mode: info.map_or(0, |s| s[5]),
            boot: *boot,
            atomic_swap: *boot,
        });
    }
    log(&format!(
        "{} files to replace, {} MiB staging",
        changes.len(),
        needed[0] >> 20
    ));
    if stat(LOCK)?.is_some() || fs::mkdir(LOCK) != 0 {
        return Err("The update directory is busy.");
    }
    let result = (|| {
        if fs::statfs(ROOT)
            .ok_or("Cannot check free space.")?
            .free_bytes
            < needed[0]
        {
            return Err("Not enough free space for this update.");
        }
        announce(PLACE, &changes)?;
        phase("Staging and verifying the update");
        let stage_total: u64 = changes.iter().map(|c| weight(c.file.size)).sum();
        let mut staged = 0u64;
        for c in &changes {
            progress(38 + (staged * 52 / stage_total) as u32);
            staged += weight(c.file.size);
            if c.boot {
                // Both active files stay in place until the atomic rename.
                // Keep the old backup when there is room to stage a third
                // copy and rotate it only once all staging has succeeded.
                let free = fs::statfs(ESP).ok_or("Cannot check EFI space.")?.free_bytes;
                let need = u64::from(c.file.size) + 8192;
                if free < need {
                    let old = stat(&c.backup)?.ok_or("Not enough room on the EFI boot volume.")?;
                    if old[0] != 0 || free + u64::from(old[1]) < need || fs::unlink(&c.backup) != 0
                    {
                        return Err("Not enough room on the EFI boot volume.");
                    }
                }
            }
            let input = File::open(c.file.path).map_err(|_| RELEASE)?;
            if let Err(why) = prepare(
                c,
                &input,
                &mut buf,
                0,
                if c.boot { c.target.len() } else { ROOT.len() },
            ) {
                log(&format!("Cannot stage {} ({})", c.file.path, why));
                return Err("Could not verify an update file. See the log.");
            }
        }
        fs::sync();
        for change in changes.iter().filter(|c| c.boot) {
            if stat(&change.backup)?.is_some() && fs::unlink(&change.backup) != 0 {
                return Err("Cannot rotate the EFI backup.");
            }
        }
        phase("Activating verified files");
        progress(92);
        publish(PLACE, &changes)
    })();
    if result != Err("recovery") {
        for change in &changes {
            fs::unlink(&change.temp);
        }
        journal::finish(PLACE)?;
    }
    match result {
        Err("recovery") => Err("Rollback incomplete. Keep the backup files."),
        Err("install") => Err("Update cancelled. Previous files restored."),
        other => other,
    }
}

pub fn apply(d: &DiskEntry, progress: fn(u32), phase: fn(&str), log: fn(&str)) -> Result<()> {
    let existing = d.existing.as_ref().ok_or(CHANGED)?;
    if !crate::helpers::detect_upgrades().contains(d) {
        return Err(CHANGED);
    }
    with_volume(d.device_id, ROOT, || {
        if &identify(existing.esp, existing.table)? != existing {
            return Err(CHANGED);
        }
        let action = || update(existing, progress, phase, log);
        if let Some(id) = existing.esp {
            with_volume(id, ESP, action)
        } else {
            action()
        }
    })
}
