//! Installation worker thread: executes steps from install.ini script.

use anyos_std::format;
use anyos_std::{fs, process, sys, String};
use core::sync::atomic::Ordering;
use libanyui_client as ui;
use libinstall::{self, ApplyStats, PreflightCheck};

use crate::helpers::{devices, fix_case};
use crate::script::{self, StepAction};
use crate::state::*;

mod runtimes;

struct CopyStats {
    files: u32,
    dirs: u32,
    errors: u32,
    bytes: u64,
}

impl CopyStats {
    const fn new() -> Self {
        Self {
            files: 0,
            dirs: 0,
            errors: 0,
            bytes: 0,
        }
    }

    fn add(&mut self, other: Self) {
        self.files += other.files;
        self.dirs += other.dirs;
        self.errors += other.errors;
        self.bytes += other.bytes;
    }
}

// ── Log + progress helpers (worker thread → UI via marshal) ────────────────

// Current step label for log prefix (set before each step)
static mut STEP_PREFIX: [u8; 64] = [0u8; 64];
static mut STEP_PREFIX_LEN: usize = 0;

fn set_step_prefix(label: &str) {
    let len = label.len().min(63);
    unsafe {
        STEP_PREFIX[..len].copy_from_slice(&label.as_bytes()[..len]);
        STEP_PREFIX_LEN = len;
    }
}

fn step_prefix() -> &'static str {
    unsafe { core::str::from_utf8(&STEP_PREFIX[..STEP_PREFIX_LEN]).unwrap_or("") }
}

/// Append a line to the install log (written to file + shared buffer for UI).
/// Lines within a step are automatically prefixed with the step label.
fn log(line: &str) {
    let prefixed = format!("[{}] {}", step_prefix(), line);
    append_log(&prefixed);
    append_log_file(&prefixed);
}

fn log_raw(line: &str) {
    append_log(line);
    append_log_file(line);
    anyos_std::println!("installer: {}", line);
}

fn set_phase(text: &str) {
    unsafe {
        ui::marshal_set_text(PHASE_LABEL_ID, anyos_std::i18n::t(text));
    }
}

fn set_progress(pct: u32) {
    WORKER_PROGRESS.store(pct, Ordering::Release);
}

fn fail(msg: &str) {
    log_raw(&format!("FATAL: {}", msg));
    set_phase(msg);
    let mounted = TARGET_MOUNTED.load(Ordering::Acquire);
    close_log_file();
    if mounted {
        fs::sync();
        fs::umount("/mnt/target");
    }
    WORKER_ACTIVE.store(false, Ordering::Release);
    WORKER_ERROR.store(true, Ordering::Release);
    WORKER_DONE.store(true, Ordering::Release);
}

// Install log file handle (opened after mount, closed at finish)
static mut LOG_FD: u32 = u32::MAX;

fn open_log_file() {
    let fd = fs::open(
        "/mnt/target/install.log",
        fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC,
    );
    unsafe {
        LOG_FD = fd;
    }
}

fn append_log_file(line: &str) {
    let fd = unsafe { LOG_FD };
    if fd != u32::MAX {
        let mut buf = [0u8; 520];
        let len = line.len().min(512);
        buf[..len].copy_from_slice(&line.as_bytes()[..len]);
        buf[len] = b'\n';
        fs::write(fd, &buf[..len + 1]);
    }
}

fn close_log_file() {
    let fd = unsafe { LOG_FD };
    if fd != u32::MAX {
        let _ = fs::fsync(fd as i32);
        fs::close(fd);
        unsafe {
            LOG_FD = u32::MAX;
        }
    }
}

// ── Main worker entry point ────────────────────────────────────────────────

pub fn install_worker() {
    INSTALL_START_MS.store(sys::uptime_ms(), Ordering::Relaxed);

    let Some(reviewed) = (unsafe { REVIEWED_TARGET.as_ref() }) else {
        fail("No destination was confirmed.");
        return;
    };
    if !crate::helpers::detect_disks().contains(reviewed) {
        fail("The destination changed. No files were written.");
        return;
    }
    let dev_id = reviewed.device_id as u32;
    let mode = reviewed.partition_index.is_some() as u32;
    let operation = reviewed.upgrade_candidate as u32;
    let disk_id = reviewed.disk_id;
    let total_sectors = reviewed.size_sectors;

    log_raw(&format!(
        "Target: dev={} disk={} sectors={} mode={} operation={}",
        dev_id, disk_id, total_sectors, mode, operation
    ));

    if operation == 1 {
        if let Err(msg) = run_upgrade(dev_id) {
            fail(&msg);
            return;
        }
        set_progress(100);
        set_phase("Upgrade complete!");
        WORKER_DONE.store(true, Ordering::Release);
        WORKER_ACTIVE.store(false, Ordering::Release);
        return;
    }

    // Load install script
    if !installed_files_exist("")
        || !present("/System/sbin/mkfs.exfat")
        || (SYSTEM_FS.load(Ordering::Acquire) == SYSTEM_FS_COREFS
            && !present("/System/sbin/mkfs.corefs"))
    {
        fail("The installation disc is incomplete. No files were written.");
        return;
    }
    let steps = script::load_steps();
    let total_steps = steps.len() as u32;
    log_raw(&format!("Install script: {} steps", total_steps));

    for (i, step) in steps.iter().enumerate() {
        let pct = ((i as u32) * 100) / total_steps;
        set_progress(pct);
        set_phase(&step.label);
        set_step_prefix(&step.label);
        log_raw(&format!(
            "--- [{}/{}] {} ---",
            i + 1,
            total_steps,
            step.label
        ));

        match &step.action {
            StepAction::Bootloader => {
                if reviewed.efi.is_some() {
                    continue;
                }
                if mode == 1 {
                    log("  Skipped (partition install)");
                    continue;
                }
                let bl_dev = dev_id;
                if reviewed.reset.is_some() {
                    // Invalidate the previous backup GPT before writing stage 2
                    // over the primary GPT. Only a confirmed whole disk gets here.
                    let zeros = [0u8; 33 * 512];
                    if sys::disk_write(bl_dev, total_sectors - 33, 33, &zeros) != 33 {
                        fail("Could not clear the previous backup partition table.");
                        return;
                    }
                }
                if !install_bootloader(bl_dev) {
                    fail("Could not install the bootloader.");
                    return;
                }
                log("  Bootloader written to MBR");
            }
            StepAction::Partition => {
                if let Some(dest) = reviewed.efi {
                    if let Err(e) = install_efi(reviewed, dest) {
                        fail(e);
                        return;
                    }
                    log("  Created private EFI and system partitions");
                    continue;
                }
                if mode == 1 {
                    log("  Skipped (partition install)");
                    continue;
                }
                let bl_dev = dev_id;
                let want_corefs = SYSTEM_FS.load(Ordering::Acquire) == SYSTEM_FS_COREFS;
                if want_corefs {
                    let corefs_mib = SYSTEM_FS_COREFS_SIZE_MIB.load(Ordering::Acquire);
                    match create_partition_dual(bl_dev, total_sectors, corefs_mib) {
                        Ok((exfat_sectors, corefs_start, corefs_sectors)) => {
                            log(&format!(
                                "  Partition table: exFAT start={} size={}, CoreFS start={} size={}",
                                PARTITION_START, exfat_sectors, corefs_start, corefs_sectors
                            ));
                        }
                        Err(e) => {
                            fail(&format!("Dual partition creation failed: {}", e));
                            return;
                        }
                    }
                } else {
                    if !create_partition(bl_dev, total_sectors) {
                        fail("Could not create the partition table.");
                        return;
                    }
                    log("  Partition table created (exFAT only)");
                }
            }
            StepAction::Format => {
                let part_id = match format_target(reviewed) {
                    Ok(id) => id,
                    Err(message) => {
                        fail(message);
                        return;
                    }
                };
                if !mount_target(part_id) {
                    fail("Could not mount the destination.");
                    return;
                }
                log(&format!("  Mounted /mnt/target (dev={})", part_id));

                // Open log file on the target partition
                open_log_file();
                log_raw("--- anyOS Installation Log ---");
            }
            StepAction::Password => {
                let pw = read_root_password();
                log("  Starting password configuration");
                if !pw.is_empty() {
                    let result = anyos_std::users::chpasswd("root", "", pw);
                    if result != 0 {
                        fail("Could not configure the administrator account.");
                        return;
                    } else {
                        log("  Root password set");
                    }
                    anyos_std::process::sleep(200);
                } else {
                    log("  Skipped (no password set)");
                }
            }
            StepAction::Users => {
                let dirs = [
                    "/mnt/target/Users",
                    "/mnt/target/Users/Shared",
                    "/mnt/target/Users/Shared/www",
                    "/mnt/target/Users/settings",
                ];
                for dir in dirs {
                    let rc = fs::mkdir(dir);
                    if rc == 0 {
                        log(&format!("  Created {}", dir));
                    } else {
                        log(&format!("  {}", dir));
                    }
                }
            }
            StepAction::Extract { source, target } => {
                log(&format!("  Preparing target {}", target));
                fs::mkdir(target);
                let archive = if libzip_client::init() {
                    libzip_client::TarReader::open(source)
                } else {
                    None
                };
                if let Some(reader) = archive {
                    let count = reader.entry_count();
                    for j in 0..count {
                        let name = reader.entry_name(j);
                        let path = format!("{}/{}", target, name);
                        if reader.entry_is_dir(j) {
                            fs::mkdir(&path);
                        } else if !reader.extract_to_file(j, &path) {
                            fail("A file could not be extracted.");
                            return;
                        }
                    }
                    log(&format!("  Extracted {} entries", count));
                } else {
                    let src = source.replace("/install/", "/").replace(".tar.gz", "");
                    if !copy_tree(&src, target) {
                        return;
                    }
                }
            }
            StepAction::Copy { source, target } => {
                if !copy_tree(source, target) {
                    return;
                }
            }
            StepAction::BootCfg => {
                let cfg = concat!(
                    "# anyOS Boot Configuration\n",
                    "timeout=5\n",
                    "default=0\n",
                    "\n",
                    "[anyOS]\n",
                    "kernel=0\n",
                    "description=anyOS with default settings\n",
                    "\n",
                    "[anyOS (Verbose)]\n",
                    "kernel=0\n",
                    "params=verbose\n",
                    "description=anyOS with verbose kernel logging\n",
                    "\n",
                    "[anyOS (Textmode)]\n",
                    "kernel=0\n",
                    "params=nogui\n",
                    "description=anyOS without compositor (text console login)\n",
                    "\n",
                    "[anyOS (Custom)]\n",
                    "kernel=0\n",
                    "params=custom\n",
                    "description=anyOS with custom boot parameters\n",
                );
                if fs::write_bytes("/mnt/target/boot/boot.cfg", cfg.as_bytes()).is_err() {
                    fail("Could not save boot settings.");
                    return;
                }
                log("  boot.cfg written");
            }
            StepAction::Finish => {
                set_phase("Preparing applications");
                if let Err(message) = runtimes::prepare(pct) {
                    fail(message);
                    return;
                }
                if !installed_files_exist("/mnt/target") {
                    fail("Missing system files. Check the installation log.");
                    return;
                }
                let lang = LANG_CODES[LANGUAGE.load(Ordering::Acquire) as usize];
                let layout = format!("{}", anyos_std::kbd::get_layout());
                if fs::write_bytes("/mnt/target/System/settings/language.conf", lang.as_bytes())
                    .is_err()
                    || fs::write_bytes(
                        "/mnt/target/System/settings/keyboard.conf",
                        layout.as_bytes(),
                    )
                    .is_err()
                {
                    fail("Cannot save language and keyboard settings.");
                    return;
                }
                if DIRECTORY_SETUP.load(Ordering::Acquire)
                    && fs::write_bytes("/mnt/target/System/users/directory-setup", b"v1").is_err()
                {
                    log("Open Settings > Profile after installation to add a directory account.");
                }
                let elapsed =
                    sys::uptime_ms().wrapping_sub(INSTALL_START_MS.load(Ordering::Relaxed));
                let secs = elapsed / 1000;
                log("Unmounting target filesystem");
                close_log_file();
                fs::sync();
                if fs::umount("/mnt/target") != 0 {
                    fail("Could not unmount the destination.");
                    return;
                }
                log_raw(&format!(
                    "=== Installation complete ({}:{:02}) ===",
                    secs / 60,
                    secs % 60
                ));
            }
        }
    }

    set_progress(100);
    set_phase("Installation complete!");
    WORKER_DONE.store(true, Ordering::Release);
    WORKER_ACTIVE.store(false, Ordering::Release);
}

fn run_upgrade(dev_id: u32) -> Result<(), String> {
    set_step_prefix("Upgrade");
    log_raw("--- [upgrade] Preparing target ---");

    if !mount_target(dev_id) {
        return Err(String::from("Could not mount the destination."));
    }
    log(&format!("  Mounted /mnt/target (dev={})", dev_id));
    open_log_file();
    log_raw("--- anyOS Upgrade Log ---");

    let existing = libinstall::detect_existing_installation("/mnt/target")
        .ok_or_else(|| String::from("No existing anyOS installation found on target"))?;
    log(&format!("  Existing anyOS version: {}", existing.version));
    if existing.has_users {
        log("  Preserving /Users data");
    }

    let list = libinstall::load_upgrade_list("/install/upgrade.json")
        .unwrap_or_else(libinstall::default_upgrade_list);
    log(&format!(
        "  UpgradeList: {} -> {} ({} operations)",
        list.from_version,
        list.to_version,
        list.operations.len()
    ));

    set_phase("Running safety checks");
    set_progress(15);
    let preflight = libinstall::preflight_upgrade("/mnt/target", &list);
    if let Some(free) = preflight.available_bytes {
        log(&format!(
            "  Preflight: need about {} bytes, free {} bytes",
            preflight.estimated_required_bytes, free
        ));
    } else {
        log(&format!(
            "  Preflight: need about {} bytes, free space unknown",
            preflight.estimated_required_bytes
        ));
    }
    for issue in &preflight.issues {
        let level = match issue.level {
            PreflightCheck::Info => "info",
            PreflightCheck::Warning => "warning",
            PreflightCheck::Error => "error",
        };
        log(&format!("  Preflight {}: {}", level, issue.message));
    }
    if !preflight.ok {
        return Err(String::from("Upgrade aborted by preflight checks"));
    }

    set_phase("Applying upgrade plan");
    set_progress(35);
    let stats = libinstall::apply_upgrade_list("/mnt/target", &list)
        .map_err(|e| format!("Upgrade failed: {}", e))?;
    log_upgrade_stats(stats);

    log("Unmounting target filesystem");
    close_log_file();
    fs::sync();
    if fs::umount("/mnt/target") != 0 {
        return Err(String::from("Could not unmount the destination."));
    }
    Ok(())
}

fn log_upgrade_stats(stats: ApplyStats) {
    log(&format!(
        "  Upgrade applied: {} files copied, {} configs merged, {} preserved, {} dirs, {} errors",
        stats.files_copied,
        stats.configs_merged,
        stats.files_preserved,
        stats.dirs_created,
        stats.errors
    ));
}

// ── Disk helpers ───────────────────────────────────────────────────────────

fn present(path: &str) -> bool {
    let ok = fs::stat(path, &mut [0u32; 7]) == 0;
    if !ok {
        log_raw(&format!("Required file unavailable: {}", path));
    }
    ok
}

fn installed_files_exist(prefix: &str) -> bool {
    [
        "/System/krnl64",
        "/System/bin/amid",
        "/System/bin/confd",
        "/System/compositor/compositor",
        "/System/login",
        "/Libraries/libanyui.so",
    ]
    .iter()
    .all(|rel| present(&format!("{}{}", prefix, rel)))
}

static TARGET_MOUNTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
fn mount_target(id: u32) -> bool {
    let mounted = fs::mount("/mnt/target", &format!("{}", id), FS_TYPE_EXFAT) == 0;
    TARGET_MOUNTED.store(mounted, Ordering::Release);
    mounted
}

// Resolve new partitions by geometry, never just by enumeration order.
// Both formatters are shared with Disk Utility and check their disk writes.
fn install_efi(
    d: &crate::target::DiskEntry,
    dest: libvolume::table::installer::Destination,
) -> libvolume::Result<()> {
    let mut raw = crate::helpers::raw(d)?;
    let esp = fs::read_to_vec("/esp.img").map_err(|_| "Cannot load the EFI boot volume.")?;
    let mut ids = [[0u8; 16]; 3];
    for id in &mut ids {
        if sys::random(id) != 16 {
            return Err("Cannot generate partition identifiers.");
        }
        id[7] = (id[7] & 15) | 0x40;
        id[8] = (id[8] & 63) | 128;
    }
    libvolume::table::installer::prepare_install(&raw, dest, esp, ids)?.apply(&mut raw)
}

fn format_target(d: &crate::target::DiskEntry) -> Result<u32, &'static str> {
    let dual = d.supports_corefs() && SYSTEM_FS.load(Ordering::Acquire) == SYSTEM_FS_COREFS;
    let (id, extra) = if d.partition_index.is_some() {
        (d.device_id, None)
    } else {
        fs::sync();
        if sys::partition_rescan(d.disk_id as u32) == u32::MAX {
            return Err("Could not read the new partition table.");
        }
        let parts = devices();
        if let Some(dest) = d.efi {
            let esp = libvolume::table::installer::ESP_SECTORS;
            let part = parts
                .iter()
                .find(|p| {
                    p.disk_id == d.disk_id
                        && p.partition_index.is_some()
                        && p.start_lba == dest.start + esp
                        && p.size_sectors == dest.sectors - esp
                })
                .ok_or("Could not verify the new GPT system partition.")?;
            (part.device_id, None)
        } else {
            let find = |idx, start, size| {
                parts
                    .iter()
                    .find(|p| {
                        p.disk_id == d.disk_id
                            && p.partition_index == Some(idx)
                            && p.start_lba == start
                            && p.size_sectors == size
                    })
                    .map(|p| p.device_id)
            };
            let tail = if dual {
                corefs_mib_to_sectors(SYSTEM_FS_COREFS_SIZE_MIB.load(Ordering::Acquire)) as u64
            } else {
                0
            };
            let start = PARTITION_START as u64;
            let id = find(0, start, d.size_sectors - start - tail)
                .ok_or("Could not verify the new system partition.")?;
            let extra = if dual {
                Some(
                    find(1, d.size_sectors - tail, tail)
                        .ok_or("Could not verify the CoreFS partition.")?,
                )
            } else {
                None
            };
            (id, extra)
        }
    };
    let run = |path: &str, id: u8, label: &str| {
        let tid = process::spawn(path, &format!("{} --device {} --label {}", path, id, label));
        tid != u32::MAX && process::waitpid(tid) == 0
    };
    if !run("/System/sbin/mkfs.exfat", id, "anyOS") {
        return Err("Could not format the system partition.");
    }
    if let Some(extra) = extra {
        if !run("/System/sbin/mkfs.corefs", extra, "system") {
            return Err("Could not format the CoreFS partition.");
        }
    }
    fs::sync();
    Ok(id as u32)
}

fn install_bootloader(dev_id: u32) -> bool {
    let Ok(stage1) = fs::read_to_vec("/boot/stage1.bin") else {
        return false;
    };
    let Ok(mut stage2) = fs::read_to_vec("/boot/stage2.bin") else {
        return false;
    };
    if stage1.len() != 512 || stage2.is_empty() || stage2.len() > 63 * 512 {
        return false;
    }
    let mut mbr = [0; 512];
    if sys::disk_read(dev_id, 0, 1, &mut mbr) != 1 {
        return false;
    }
    mbr[..440].copy_from_slice(&stage1[..440]);
    mbr[510..].copy_from_slice(&[0x55, 0xaa]);
    let sectors = stage2.len().div_ceil(512) as u32;
    stage2.resize(sectors as usize * 512, 0);
    sys::disk_write(dev_id, 1, sectors, &stage2) == sectors
        && sys::disk_write(dev_id, 0, 1, &mbr) == 1
}

// ── Partition table ────────────────────────────────────────────────────────

fn create_partition(dev_id: u32, total_sectors: u64) -> bool {
    let part_size = total_sectors - PARTITION_START as u64;
    let mut mbr = [0u8; 512];
    if sys::disk_read(dev_id, 0, 1, &mut mbr) != 1 {
        return false;
    }
    mbr[510] = 0x55;
    mbr[511] = 0xAA;
    let off = 446;
    mbr[off] = 0x80;
    mbr[off + 1] = 0xFE;
    mbr[off + 2] = 0xFF;
    mbr[off + 3] = 0xFF;
    mbr[off + 4] = 0x07;
    mbr[off + 5] = 0xFE;
    mbr[off + 6] = 0xFF;
    mbr[off + 7] = 0xFF;
    mbr[off + 8..off + 12].copy_from_slice(&(PARTITION_START).to_le_bytes());
    mbr[off + 12..off + 16].copy_from_slice(&(part_size as u32).to_le_bytes());
    for i in 1..4 {
        let o = 446 + i * 16;
        for b in &mut mbr[o..o + 16] {
            *b = 0;
        }
    }
    sys::disk_write(dev_id, 0, 1, &mbr) == 1
}

/// Convert `mib` MiB → 512-byte sectors.  Overflow-safe for sane
/// installer inputs (max 4 GiB, ~8 million sectors, fits in u32).
fn corefs_mib_to_sectors(mib: u32) -> u32 {
    mib.saturating_mul(1024 * 1024 / SECTOR_SIZE)
}

/// Write a dual-partition MBR — slot 0 = exFAT boot, slot 1 = CoreFS
/// system — on a freshly-selected whole-disk device.
///
/// Returns `(exfat_sectors, corefs_start_lba, corefs_sectors)` for
/// downstream logging.  Reserves at least 16 MiB for the boot exFAT
/// to avoid shrinking it into uselessness.
fn create_partition_dual(
    dev_id: u32,
    total_sectors: u64,
    corefs_size_mib: u32,
) -> Result<(u32, u32, u32), &'static str> {
    let corefs_sectors = corefs_mib_to_sectors(corefs_size_mib);
    if corefs_sectors == 0 {
        return Err("CoreFS partition size must be > 0 MiB");
    }
    let available = total_sectors
        .checked_sub(PARTITION_START as u64)
        .ok_or("disk smaller than PARTITION_START")?;
    if (corefs_sectors as u64) >= available {
        return Err("CoreFS partition exceeds available disk space");
    }
    const MIN_EXFAT_SECTORS: u64 = 32 * 1024; // 16 MiB
    let exfat_sectors_u64 = available - corefs_sectors as u64;
    if exfat_sectors_u64 < MIN_EXFAT_SECTORS {
        return Err("CoreFS size too large — boot exFAT would be < 16 MiB");
    }
    let exfat_sectors = exfat_sectors_u64 as u32;
    let corefs_start = PARTITION_START + exfat_sectors;

    let mut mbr = [0u8; 512];
    if sys::disk_read(dev_id, 0, 1, &mut mbr) != 1 {
        return Err("Could not read the partition table.");
    }
    mbr[510] = 0x55;
    mbr[511] = 0xAA;

    // Slot 0 — boot exFAT (bootable).
    let off = 446;
    mbr[off] = 0x80;
    mbr[off + 1] = 0xFE;
    mbr[off + 2] = 0xFF;
    mbr[off + 3] = 0xFF;
    mbr[off + 4] = FS_TYPE_EXFAT as u8;
    mbr[off + 5] = 0xFE;
    mbr[off + 6] = 0xFF;
    mbr[off + 7] = 0xFF;
    mbr[off + 8..off + 12].copy_from_slice(&PARTITION_START.to_le_bytes());
    mbr[off + 12..off + 16].copy_from_slice(&exfat_sectors.to_le_bytes());

    // Slot 1 — CoreFS system (non-bootable, type 0xCF).
    let off1 = 446 + 16;
    mbr[off1] = 0x00;
    mbr[off1 + 1] = 0xFE;
    mbr[off1 + 2] = 0xFF;
    mbr[off1 + 3] = 0xFF;
    mbr[off1 + 4] = FS_TYPE_COREFS as u8;
    mbr[off1 + 5] = 0xFE;
    mbr[off1 + 6] = 0xFF;
    mbr[off1 + 7] = 0xFF;
    mbr[off1 + 8..off1 + 12].copy_from_slice(&corefs_start.to_le_bytes());
    mbr[off1 + 12..off1 + 16].copy_from_slice(&corefs_sectors.to_le_bytes());

    // Slots 2 + 3 — unused.
    for i in 2..4 {
        let o = 446 + i * 16;
        for b in &mut mbr[o..o + 16] {
            *b = 0;
        }
    }

    if sys::disk_write(dev_id, 0, 1, &mbr) != 1 {
        return Err("Could not write the partition table.");
    }
    Ok((exfat_sectors, corefs_start, corefs_sectors))
}

fn copy_tree(source: &str, target: &str) -> bool {
    fs::mkdir(target);
    let stats = copy_recursive(source, target, 0);
    log_raw(&format!(
        "{}: {} files, {} directories, {} bytes, {} errors",
        source, stats.files, stats.dirs, stats.bytes, stats.errors
    ));
    if stats.errors > 0 {
        fail("Some files could not be copied.");
        return false;
    }
    true
}

fn copy_recursive(src: &str, dst: &str, depth: u32) -> CopyStats {
    let mut stats = CopyStats::new();
    if depth > 32 {
        log(&format!(
            "  Warning: max recursion depth reached at {}",
            src
        ));
        stats.errors += 1;
        return stats;
    }
    let Ok(entries) = fs::read_dir(src) else {
        log(&format!("  Could not read directory {}", src));
        stats.errors += 1;
        return stats;
    };
    for entry in entries {
        let name = entry.name.as_str();
        let entry_type = entry.file_type;
        if name == "." || name == ".." {
            continue;
        }
        if depth == 0 && (name == "src" || name == "apps" || name == "install") {
            continue;
        }
        let fixed = fix_case(name);
        let child_src = format!("{}/{}", src, name);
        let child_dst = format!("{}/{}", dst, fixed);
        if entry_type == 1 {
            fs::mkdir(&child_dst);
            stats.dirs += 1;
            stats.add(copy_recursive(&child_src, &child_dst, depth + 1));
        } else if entry_type == 2 {
            log(&format!("  Skipping symlink {}", child_src));
        } else {
            match copy_file(&child_src, &child_dst) {
                Ok(bytes) => {
                    stats.files += 1;
                    stats.bytes += bytes;
                    COPIED_FILES.fetch_add(1, Ordering::Relaxed);
                }
                Err(()) => {
                    stats.errors += 1;
                    log(&format!("  Warning: failed to copy {}", child_src));
                }
            }
        }
    }
    stats
}

fn copy_file(src: &str, dst: &str) -> Result<u64, ()> {
    let src_fd = fs::open(src, 0);
    if src_fd == u32::MAX {
        return Err(());
    }
    let dst_fd = fs::open(dst, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
    if dst_fd == u32::MAX {
        fs::close(src_fd);
        return Err(());
    }

    let mut total = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = fs::read(src_fd, &mut buf);
        if n == 0 {
            break;
        }
        if n == u32::MAX {
            fs::close(src_fd);
            fs::close(dst_fd);
            return Err(());
        }
        let chunk = &buf[..n as usize];
        let wrote = fs::write(dst_fd, chunk);
        if wrote == u32::MAX || wrote as usize != chunk.len() {
            fs::close(src_fd);
            fs::close(dst_fd);
            return Err(());
        }
        total += n as u64;
    }

    let synced = fs::fsync(dst_fd as i32);
    fs::close(src_fd);
    fs::close(dst_fd);
    if synced {
        Ok(total)
    } else {
        Err(())
    }
}
