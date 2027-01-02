use crate::deb_tar::sanitize_tar_path;
use crate::vendor_archive::ar_entry;
use crate::config::LxeConfig;
use crate::model::PackageInfo;
use crate::rootfs::{
    copy_file, ensure_dir, ensure_dir_recursive, ensure_own_dir, ensure_parent_dirs, file_size, is_elf_file,
    linux_path_in_rootfs, normalize_abs_path, path_exists, path_exists_no_follow, path_is_symlink,
    path_under_rootfs, print_path_probe, replace_with_temp_file, resolve_rootfs_symlink_path,
    symlink_points_to, write_bytes_atomic, write_bytes_derived,
};
use crate::index::PackageLookup;
use crate::apt_index;
use crate::staging::Staging;
use alloc::string::String;
use alloc::vec::Vec;
use libzip::tar::TarReader;
use anyos_std::{
    fs::{self, Read, Write},
    process, sys,
};

const FS_TYPE_DIRECTORY: u32 = 1;
const DOWNLOAD_PROGRESS_STEP: u32 = 512 * 1024;
const FILE_SCAN_CHUNK: usize = 128 * 1024;

static mut DOWNLOAD_LAST_PRINT: u32 = 0;

// The CLI can emit bounded, line-delimited phase counters for the Store.
// An unknown total means that the UI should show activity, not a percent.
pub(crate) static REPORT_PROGRESS: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

pub(crate) fn report_progress(phase: &str, done: usize, total: usize) {
    if REPORT_PROGRESS.load(core::sync::atomic::Ordering::Relaxed) {
        anyos_std::println!("LXE-PROGRESS {} {} {}", phase, done, total);
    }
}

fn extract_tar_entry_staged(reader: &TarReader, index: u32, dest: &str) -> bool {
    ensure_parent_dirs(dest);
    let Some(data) = reader.entry_data(index as usize) else { return false };
    let temp = alloc::format!("{}.lxe-tmp", dest);
    let _ = fs::unlink(&temp);

    // The enclosing lxed writer lease performs the rootfs sync; forcing a
    // flush for every payload file makes Debian bootstrap pathological.
    let written = fs::File::create(&temp).and_then(|mut output| {
        for chunk in data.chunks(1024 * 1024) {
            output.write_all(chunk)?;
        }
        Ok(())
    });
    if written.is_err() {
        let _ = fs::unlink(&temp);
        return false;
    }
    if file_size(&temp) as usize != data.len() {
        let _ = fs::unlink(&temp);
        return false;
    }
    replace_with_temp_file(&temp, dest)
}

struct PackageLink {
    index: u32,
    rel: String,
    dest: String,
    target: String,
    symlink: bool,
}

macro_rules! println {
    () => {
        anyos_std::println!()
    };
    ($($arg:tt)*) => {{
        log_bootstrap_line(&alloc::format!($($arg)*));
    }};
}

fn log_bootstrap_line(message: &str) {
    let action = strip_log_prefix(message);
    let level = classify_log_level(&action);
    if level == "OK" {
        anyos_std::println!("[OK]\t{}", action);
    } else {
        anyos_std::eprintln!("[{}]\t{}", level, action);
    }
}

fn strip_log_prefix(message: &str) -> String {
    if let Some(rest) = message.strip_prefix("lxe apt: ") {
        return alloc::format!("apt: {}", rest);
    }
    if let Some(rest) = message.strip_prefix("lxe pkg: ") {
        return alloc::format!("pkg: {}", rest);
    }
    if let Some(rest) = message.strip_prefix("lxe download: ") {
        return alloc::format!("download: {}", rest);
    }
    if let Some(rest) = message.strip_prefix("lxe: ") {
        return String::from(rest);
    }
    String::from(message)
}

fn classify_log_level(action: &str) -> &'static str {
    if contains_word(action, "panic") || contains_word(action, "corrupt") {
        return "FATAL";
    }
    if contains_word(action, "retrying")
        || contains_word(action, "falling back")
        || contains_word(action, "fallback")
        || contains_word(action, "refreshing")
        || contains_word(action, "already scheduled")
        || contains_word(action, "looks like HTML")
    {
        return "WARN";
    }
    if contains_word(action, "failed")
        || contains_word(action, "cannot")
        || contains_word(action, "missing")
        || contains_word(action, "mismatch")
        || contains_word(action, "unavailable")
        || contains_word(action, "invalid")
        || contains_word(action, "empty")
        || contains_word(action, "not found")
        || contains_word(action, "not satisfied")
        || contains_word(action, "absent")
        || contains_word(action, "did not create")
        || contains_word(action, "no dependency")
    {
        return "ERROR";
    }
    "OK"
}

fn contains_word(haystack: &str, needle: &str) -> bool {
    haystack.find(needle).is_some()
}

pub(crate) trait InstallProgressObserver {
    fn on_archives_cached(&mut self, done: usize, total: usize);
    fn on_install_progress(
        &mut self,
        overall_done: u32,
        overall_total: u32,
        overall_unit: &'static str,
        phase: &str,
        detail: &str,
        package_done: u32,
        package_total: u32,
        files_written: u32,
        download_done: u32,
        download_total: u32,
    );
}

pub(crate) struct InstallProgress<'a> {
    verbose: bool,
    overall_done: u32,
    overall_total: u32,
    pub(crate) cached_index: bool,
    pub(crate) space_error: Option<String>,
    overall_unit: &'static str,
    package_name: String,
    package_version: String,
    package_done: u32,
    package_total: u32,
    files_written: u32,
    observer: Option<&'a mut dyn InstallProgressObserver>,
}

impl<'a> InstallProgress<'a> {
    pub(crate) fn new(verbose: bool, overall_total: u32, overall_unit: &'static str) -> Self {
        Self {
            verbose,
            overall_done: 0,
            overall_total,
            cached_index: false,
            space_error: None,
            overall_unit,
            package_name: String::from("preparing"),
            package_version: String::new(),
            package_done: 0,
            package_total: 0,
            files_written: 0,
            observer: None,
        }
    }

    pub(crate) fn with_observer(
        verbose: bool,
        overall_total: u32,
        overall_unit: &'static str,
        observer: &'a mut dyn InstallProgressObserver,
    ) -> Self {
        let mut progress = Self::new(verbose, overall_total, overall_unit);
        progress.observer = Some(observer);
        progress
    }

    pub(crate) fn verbose(&self) -> bool {
        self.verbose
    }

    pub(crate) fn set_overall(&mut self, done: u32, total: u32) {
        // Progress is reported to the GUI observer only; the CLI output is kept
        // apt-style (no per-step "lxe: overall ..." spam).
        self.overall_done = done;
        self.overall_total = total;
        self.emit(0, 0);
    }

    pub(crate) fn phase(&mut self, name: &str, detail: &str) {
        // Internal phase tracking for the GUI observer; no CLI line (apt does
        // not print an "lxe: <phase>" line for every internal step).
        self.package_name.clear();
        self.package_name.push_str(name);
        self.package_version.clear();
        self.package_version.push_str(detail);
        self.package_done = 0;
        self.package_total = 0;
        self.files_written = 0;
        self.emit(0, 0);
    }

    fn package_start(&mut self, name: &str, version: &str, total: u32) {
        // CLI prints the apt-style "Unpacking ..." line from install_resolved_plan;
        // here we only track state for the GUI observer.
        self.package_name.clear();
        self.package_name.push_str(name);
        self.package_version.clear();
        self.package_version.push_str(version);
        self.package_done = 0;
        self.package_total = total;
        self.files_written = 0;
        self.emit(0, 0);
    }

    fn package_file(&mut self, done: u32, files_written: u32) {
        self.package_done = done;
        self.files_written = files_written;
        if self.verbose {
            println!(
                "lxe: package progress {}/{} entries, {} files",
                self.package_done, self.package_total, self.files_written
            );
        }
        self.emit(0, 0);
    }

    fn package_done(&mut self, files_written: u32) {
        self.package_done = self.package_total;
        self.files_written = files_written;
        self.emit(0, 0);
    }

    fn archives_cached(&mut self, done: usize, total: usize) {
        report_progress("fetch", done, total);
        if let Some(observer) = &mut self.observer {
            observer.on_archives_cached(done, total);
        }
    }

    pub(crate) fn download_progress(&mut self, received: u32, total: u32) {
        self.emit(received, total);
    }

    pub(crate) fn finish(&mut self) {}

    fn emit(&mut self, download_done: u32, download_total: u32) {
        if let Some(observer) = self.observer.as_deref_mut() {
            observer.on_install_progress(
                self.overall_done,
                self.overall_total,
                self.overall_unit,
                &self.package_name,
                &self.package_version,
                self.package_done,
                self.package_total,
                self.files_written,
                download_done,
                download_total,
            );
        }
    }
}

pub(crate) fn install_package(config: &LxeConfig, pkg: &str, rootfs: &str, progress: &mut InstallProgress) -> bool {
    resolve_install_plan(config, &[String::from(pkg)], rootfs, progress)
        .is_some_and(|plan| install_resolved_plan(config, &plan, rootfs, progress))
}

pub(crate) fn package_installed(config: &LxeConfig, pkg: &str, rootfs: &str) -> bool {
    is_installed(config, pkg, rootfs)
}

pub(crate) fn sync_dpkg_status(config: &LxeConfig, rootfs: &str) {
    let db_dir = installed_db_dir(config, rootfs);
    let Ok(entries) = fs::read_dir(&db_dir) else {
        return;
    };

    let status_path = linux_path_in_rootfs(rootfs, "/var/lib/dpkg/status");
    let existing = fs::read_to_vec(&status_path)
        .ok()
        .and_then(|data| core::str::from_utf8(&data).ok().map(String::from))
        .unwrap_or_else(String::new);
    let mut status = String::from(existing.trim_end());
    let mut changed = false;

    for entry in entries {
        if entry.name == "." || entry.name == ".." {
            continue;
        }
        let marker_path = alloc::format!("{}/{}", db_dir, entry.name);
        let Ok(data) = fs::read_to_vec(&marker_path) else {
            continue;
        };
        let Ok(text) = core::str::from_utf8(&data) else {
            continue;
        };
        let Some(package) = marker_field(text, "Package") else {
            continue;
        };
        if dpkg_status_contains_non_lxe_package(&status, package) {
            write_dpkg_info_list(rootfs, text);
            continue;
        }
        if let Some(record) = dpkg_status_record_from_marker(config, rootfs, text) {
            let next = replace_lxe_dpkg_status_record(&status, package, &record);
            if next != status {
                status = next;
                changed = true;
            }
            write_dpkg_info_list(rootfs, text);
        }
    }

    if changed {
        status.push('\n');
        ensure_parent_dirs(&status_path);
        let _ = write_bytes_atomic(&status_path, status.as_bytes());
    }
}

/// A list can contain every bootstrap seed while missing a transitive
/// dependency, or refer to archives removed by a Debian point release.
/// Rebuild the whole plan once, before writing any package markers.
pub(crate) fn prepare_bootstrap_plan(
    config: &LxeConfig,
    rootfs: &str,
    progress: &mut InstallProgress,
) -> Option<Vec<PackageInfo>> {
    // A staged or previously completed base needs no APT index. Apply
    // the same per-package checks as the resolver before skipping the fetch.
    if !config.bootstrap_seed.is_empty()
        && config.bootstrap_seed.iter().all(|pkg| is_installed(config, pkg, rootfs))
    {
        return Some(Vec::new());
    }
    let mut refreshed = false;
    loop {
        let plan = resolve_install_plan(config, &config.bootstrap_seed, rootfs, progress);
        if let Some(packages) = plan.as_ref() {
            if !packages.is_empty() {
                println!("lxe apt: fetching {} bootstrap archives", packages.len());
            }
            let archives = archive_plan(config, packages.iter(), progress);
            if !archives.check_space(config, rootfs, progress) {
                return None;
            }
            if prefetch_install_plan(config, &archives.missing, progress) {
                return plan;
            }
        }
        if progress.space_error.is_some() {
            return None;
        }
        if refreshed || !progress.cached_index {
            return plan; // The installer can still download archives serially.
        }
        refreshed = true;
        println!("lxe apt: refreshing index after incomplete bootstrap plan or download");
        if apt_index::fetch(config, progress).is_none() {
            if progress.space_error.is_some() {
                return None;
            }
            return plan;
        }
    }
}

pub(crate) fn resolve_install_plan(
    config: &LxeConfig,
    packages: &[String],
    rootfs: &str,
    progress: &mut InstallProgress,
) -> Option<Vec<PackageInfo>> {
    report_progress("resolve", 0, 0);
    progress.phase("apt resolve", "building dependency plan");
    let index = apt_index::load_or_fetch(config, progress)?;
    resolve_from_index(config, &index, packages, rootfs, progress)
}

/// Reads the present index only. "apt plan" and "apt install" share this, so
/// they name the same packages.
pub(crate) fn resolve_from_index(
    config: &LxeConfig,
    index: &[u8],
    packages: &[String],
    rootfs: &str,
    progress: &mut InstallProgress,
) -> Option<Vec<PackageInfo>> {
    progress.phase("apt", "Reading package lists");
    let lookup = PackageLookup::new(&config.apt_arch, index);
    println!("Reading package lists... Done");
    let mut plan = Vec::new();
    let mut pending = Vec::new();
    for pkg in packages {
        if !resolve_package_plan_inner(
            config,
            &lookup,
            pkg,
            rootfs,
            0,
            &mut pending,
            &mut plan,
            progress,
        ) {
            return None;
        }
    }
    // This does not count as asked for, see removal.rs.
    let support = crate::removal::support(|name| {
        plan_contains(&plan, name) || is_installed(config, name, rootfs)
    });
    for pkg in support {
        if !resolve_package_plan_inner(
            config,
            &lookup,
            pkg,
            rootfs,
            0,
            &mut pending,
            &mut plan,
            progress,
        ) {
            return None;
        }
    }
    println!("Building dependency tree... Done");
    println!("Reading state information... Done");
    Some(plan)
}

pub(crate) fn prefetch_install_plan(
    config: &LxeConfig,
    missing: &[PackageInfo],
    progress: &mut InstallProgress,
) -> bool {
    if missing.is_empty() {
        progress.phase("apt fetch", "0 B of archives needed");
        return true;
    }

    progress.archives_cached(0, missing.len());
    let needed = total_package_size(missing);
    progress.phase(
        "apt fetch",
        &alloc::format!("{} of archives needed", format_bytes(needed)),
    );

    if !path_exists(&config.wget) || config.download_jobs <= 1 || missing.len() == 1 {
        progress.phase(
            "apt fetch",
            &alloc::format!("serial cache fill for {} packages", missing.len()),
        );
        for (index, info) in missing.iter().enumerate() {
            let dest = package_deb_path(config, info);
            let url = alloc::format!("{}/{}", config.apt_base, info.filename);
            if download_verified_package(config, info, &url, &dest, progress).is_none() {
                return false;
            }
            progress.archives_cached(index + 1, missing.len());
        }
        return true;
    }

    prefetch_packages_with_wget(config, missing, progress)
}

pub(crate) fn install_resolved_plan(
    config: &LxeConfig,
    plan: &[PackageInfo],
    rootfs: &str,
    progress: &mut InstallProgress,
) -> bool {
    for (index, info) in plan.iter().enumerate() {
        progress.set_overall(index as u32, plan.len() as u32);
        report_progress("unpack", index, plan.len());
        if is_installed(config, &info.package, rootfs) {
            continue;
        }

        let deb_path = package_deb_path(config, info);
        let data = if path_exists_no_follow(&deb_path) {
            progress.phase("deb cache", &info.package);
            read_verified(info, &deb_path)
        } else {
            None
        };
        let Some(data) = data.or_else(|| {
            let url = alloc::format!("{}/{}", config.apt_base, info.filename);
            ensure_own_dir(config, &config.cache);
            download_verified_package(config, info, &url, &deb_path, progress)
        }) else {
            return false;
        };

        println!(
            "Selecting previously unselected package {}.",
            info.package
        );
        println!(
            "Preparing to unpack .../{} ...",
            deb_basename(&info.filename)
        );
        println!("Unpacking {} ({}) ...", info.package, info.version);
        progress.phase("apt unpack", &info.package);
        if !install_deb(config, data, &deb_path, rootfs, Some(info), progress) {
            return false;
        }
        println!("Setting up {} ({}) ...", info.package, info.version);
    }
    report_progress("finish", 0, 0);
    true
}

fn resolve_package_plan_inner(
    config: &LxeConfig,
    lookup: &PackageLookup,
    pkg: &str,
    rootfs: &str,
    depth: u8,
    pending: &mut Vec<String>,
    plan: &mut Vec<PackageInfo>,
    progress: &mut InstallProgress,
) -> bool {
    if depth > 32 {
        progress.finish();
        println!("lxe apt: dependency recursion too deep at '{}'", pkg);
        return false;
    }
    if is_installed(config, pkg, rootfs) || plan_contains(plan, pkg) {
        return true;
    }

    progress.phase("apt lookup", pkg);
    let wanted = preferred_package(pkg).unwrap_or(pkg);
    let Some(info) = lookup.find(wanted).and_then(|para| package_info_from_para_any(config, para)) else {
        progress.finish();
        println!("lxe apt: package '{}' not found", pkg);
        return false;
    };
    if is_installed(config, &info.package, rootfs) || plan_contains(plan, &info.package) {
        return true;
    }
    if dependency_pending(pkg, pending) || dependency_pending(&info.package, pending) {
        if progress.verbose() {
            println!(
                "lxe apt: dependency '{}' is already scheduled; continuing",
                pkg
            );
        }
        return true;
    }

    pending.push(info.package.clone());
    progress.phase("apt depends", &info.package);
    for dep_group in parse_depends(&info.pre_depends) {
        if !resolve_dependency_group(
            config,
            lookup,
            &dep_group,
            rootfs,
            depth + 1,
            pending,
            plan,
            progress,
        ) {
            progress.finish();
            if progress.space_error.is_some() {
                pending.pop();
                return false;
            }
            println!("lxe apt: dependency for '{}' not satisfied", info.package);
            pending.pop();
            return false;
        }
    }
    for dep_group in parse_depends(&info.depends) {
        if !resolve_dependency_group(
            config,
            lookup,
            &dep_group,
            rootfs,
            depth + 1,
            pending,
            plan,
            progress,
        ) {
            progress.finish();
            if progress.space_error.is_some() {
                pending.pop();
                return false;
            }
            println!("lxe apt: dependency for '{}' not satisfied", info.package);
            pending.pop();
            return false;
        }
    }
    pending.pop();

    if !plan_contains(plan, &info.package) {
        plan.push(info);
    }
    true
}

fn resolve_dependency_group(
    config: &LxeConfig,
    lookup: &PackageLookup,
    alternatives: &[String],
    rootfs: &str,
    depth: u8,
    pending: &mut Vec<String>,
    plan: &mut Vec<PackageInfo>,
    progress: &mut InstallProgress,
) -> bool {
    // Keep an existing alternative. For example, installing Writer after
    // the graphical core must not pull in the conflicting core-nogui.
    if alternatives.len() > 1
        && alternatives.iter().any(|name| {
            let pkg = preferred_package(name).unwrap_or(name);
            plan_contains(plan, pkg)
                || dependency_pending(pkg, pending)
                || is_installed(config, pkg, rootfs)
        })
    {
        return true;
    }
    for dep in alternatives {
        if resolve_package_plan_inner(config, lookup, dep, rootfs, depth, pending, plan, progress) {
            return true;
        }
    }
    if !alternatives.is_empty() {
        progress.finish();
        println!(
            "lxe apt: no dependency alternative worked: {}",
            alternatives[0]
        );
    }
    alternatives.is_empty()
}

fn plan_contains(plan: &[PackageInfo], pkg: &str) -> bool {
    plan.iter().any(|info| info.package == pkg)
}

#[derive(Default)]
pub(crate) struct ArchivePlan {
    pub missing: Vec<PackageInfo>,
    pub download: crate::model::Estimate,
    pub cached: crate::model::Estimate,
    pub installed: crate::model::Estimate,
}

fn mount_list() -> Option<String> {
    let mut list = alloc::vec![0; 16384];
    let count = fs::list_mounts(&mut list) as usize;
    if count > list.len() {
        return None;
    }
    list.truncate(count);
    String::from_utf8(list).ok()
}

impl InstallProgress<'_> {
    fn insufficient_space(&mut self, mount: &str, path: &str, needed: usize) -> bool {
        if self.space_error.is_some() {
            return true;
        }
        let Some(stats) = fs::statfs(mount) else { return false };
        if needed as u64 <= stats.free_bytes {
            return false;
        }
        let reason = alloc::format!(
            "Not enough disk space on {}. Need at least {}, {} free. Target: {}",
            mount, format_bytes(needed), format_bytes(stats.free_bytes as usize), path
        );
        self.finish();
        // Bypass the keyword classifier so the Store gets one ERROR prefix.
        anyos_std::eprintln!("[ERROR]\tlxe apt: {}", reason);
        self.space_error = Some(reason);
        true
    }

    // Only probe after I/O errors, before removing partial files frees space.
    pub(crate) fn write_blocked(&mut self, path: &str, remaining: usize) -> bool {
        if self.space_error.is_some() {
            return true;
        }
        let Some(list) = mount_list() else { return false };
        let Some(mount) = crate::model::mount_for(&list, path) else { return false };
        self.insufficient_space(mount, path, remaining.max(1))
    }
}

impl ArchivePlan {
    pub fn check_space(&self, config: &LxeConfig, rootfs: &str, progress: &mut InstallProgress) -> bool {
        let list = mount_list();
        let Some(mounts) = list.as_deref() else { return true };
        let cache = crate::model::mount_for(mounts, &config.cache);
        let root = crate::model::mount_for(mounts, rootfs);
        let download = self.download.known;
        let install = self.installed.known;
        let requirements = if cache == root {
            [(root, install.saturating_add(download)), (None, 0)]
        } else {
            [(root, install), (cache, download)]
        };
        for (mount, needed) in requirements {
            let Some(path) = mount else { continue };
            if progress.insufficient_space(path, path, needed) {
                return false;
            }
        }
        true
    }
}

/// Read-only until the user confirms. The same list drives prefetch.
pub(crate) fn archive_plan<'a>(
    config: &LxeConfig,
    plan: impl ExactSizeIterator<Item = &'a PackageInfo>,
    progress: &mut InstallProgress,
) -> ArchivePlan {
    let count = plan.len();
    progress.phase("apt cache", &alloc::format!("checking {} package archives", count));
    let mut result = ArchivePlan::default();
    let mut last_status_ms = sys::uptime_ms();
    for (i, info) in plan.enumerate() {
        let now = sys::uptime_ms();
        if now.wrapping_sub(last_status_ms) >= 1500 {
            println!("lxe apt: Checking package cache... {}/{}", i + 1, count);
            last_status_ms = now;
        }
        result.installed.add(info.installed_bytes);
        let path = package_deb_path(config, info);
        let size = (info.size != 0).then_some(info.size);
        if cached_package_quick_ok(info, &path) {
            result.cached.add(size);
        } else {
            result.download.add(size);
            result.missing.push(info.clone());
        }
    }
    println!("lxe apt: Checking package cache... Done ({} cached, {} to download)",
        count - result.missing.len(), result.missing.len());
    result
}

fn cached_package_quick_ok(info: &PackageInfo, path: &str) -> bool {
    let actual_size = file_size(path) as usize;
    if actual_size == 0 {
        return false;
    }
    if info.size > 0 && actual_size != info.size {
        return false;
    }
    let prefix = read_prefix(path);
    prefix.starts_with(b"!<arch>\n")
}

fn total_package_size(packages: &[PackageInfo]) -> usize {
    packages
        .iter()
        .fold(0usize, |total, info| total.saturating_add(info.size))
}

pub(crate) fn format_bytes(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        let mib10 = (bytes as u128 * 10) / (1024 * 1024);
        return alloc::format!("{}.{} MiB", mib10 / 10, mib10 % 10);
    }
    if bytes >= 1024 {
        let kib10 = (bytes as u128 * 10) / 1024;
        return alloc::format!("{}.{} KiB", kib10 / 10, kib10 % 10);
    }
    alloc::format!("{} B", bytes)
}

struct PrefetchJob {
    slot: usize,
    info: PackageInfo,
    url: String,
    dest: String,
    temp: String,
    tid: u32,
    attempt: u8,
    started_ms: u32,
}

fn prefetch_packages_with_wget(
    config: &LxeConfig,
    packages: &[PackageInfo],
    progress: &mut InstallProgress,
) -> bool {
    ensure_own_dir(config, &config.cache);
    let Some(staging) = Staging::new(config) else {
        println!("lxe apt: cannot create a folder for downloads");
        return false;
    };
    let max_jobs = {
        let configured = config.download_jobs as usize;
        if configured == 0 {
            1
        } else if configured > 8 {
            8
        } else {
            configured
        }
    };
    progress.phase(
        "apt fetch",
        &alloc::format!(
            "{} packages with up to {} parallel downloads",
            packages.len(),
            max_jobs
        ),
    );

    let mut active: Vec<PrefetchJob> = Vec::new();
    let mut next = 0usize;
    let mut done = 0usize;
    let mut failed = false;
    let mut fetched_bytes = 0usize;
    let total_bytes = total_package_size(packages);
    let mut last_status_ms = sys::uptime_ms();

    while done < packages.len() {
        while !failed && active.len() < max_jobs && next < packages.len() {
            let info = packages[next].clone();
            next += 1;
            if let Some(job) = start_prefetch_job(config, &staging, info, next, 1) {
                active.push(job);
            } else {
                failed = true;
            }
        }

        if active.is_empty() {
            break;
        }

        let mut i = 0usize;
        while i < active.len() {
            let status = process::try_waitpid(active[i].tid);
            if status == process::STILL_RUNNING {
                i += 1;
                continue;
            }

            let mut job = active.remove(i);
            if finish_prefetch_job(&job, status) {
                fetched_bytes = fetched_bytes.saturating_add(job.info.size);
                done += 1;
                progress.archives_cached(done, packages.len());
                progress.phase(
                    "apt fetch",
                    &alloc::format!(
                        "{}/{} cached, {} / {}",
                        done,
                        packages.len(),
                        format_bytes(fetched_bytes),
                        format_bytes(total_bytes)
                    ),
                );
                continue;
            }

            let remaining = job.info.size.saturating_sub(file_size(&job.temp) as usize);
            let blocked = progress.write_blocked(&job.temp, remaining);
            let _ = fs::unlink(&job.temp);
            if blocked {
                failed = true;
                continue;
            }
            if job.attempt < config.download_attempts {
                job.attempt += 1;
                if let Some(retry) = start_prefetch_job(config, &staging, job.info, job.slot, job.attempt) {
                    active.push(retry);
                } else {
                    failed = true;
                }
            } else {
                anyos_std::eprintln!(
                    "[ERROR]\tapt: parallel download failed for {} after {} attempts",
                    job.info.package, config.download_attempts
                );
                failed = true;
            }
        }

        // Let already running workers finish their writes before closing
        // the transaction. Terminating a worker during VFS I/O can strand
        // its lock and hang waitpid on another worker.
        let now = sys::uptime_ms();
        if now.wrapping_sub(last_status_ms) >= 2000 {
            println!(
                "lxe apt: Fetching archives... {}/{} complete, {} active",
                done,
                packages.len(),
                active.len()
            );
            print_active_prefetch_jobs(&active);
            last_status_ms = now;
        }
        process::sleep(20);
    }

    !failed && done == packages.len()
}

fn print_active_prefetch_jobs(active: &[PrefetchJob]) {
    let mut printed = 0usize;
    for job in active {
        if printed >= 4 {
            break;
        }
        println!("Get: {} {}", job.info.package, job.info.version);
        printed += 1;
    }
}

fn log_package_attempt(info: &PackageInfo, attempt: u8, total: u8) {
    anyos_std::println!(
        "[OK]\tapt: Get: {} {} [{}] (attempt {}/{})",
        info.package, info.version, format_bytes(info.size), attempt, total
    );
}

fn start_prefetch_job(config: &LxeConfig, staging: &Staging, info: PackageInfo, slot: usize, attempt: u8) -> Option<PrefetchJob> {
    let dest = package_deb_path(config, &info);
    // Keep the staging path independent of the Debian filename. The
    // native argv slot is only 255 bytes including wget's complete URL.
    let temp = staging.file(slot);
    let url = alloc::format!("{}/{}", config.apt_base, info.filename);
    let _ = fs::unlink(&temp);
    log_package_attempt(&info, attempt, config.download_attempts);
    let args = alloc::format!("wget -q -O {} {}", temp, url);
    if args.len() > 255 {
        anyos_std::eprintln!("[ERROR]\tapt: wget command exceeds 255 bytes for {}", info.package);
        return None;
    }
    let tid = process::spawn(&config.wget, &args);
    if tid == u32::MAX {
        anyos_std::eprintln!("[ERROR]\tapt: failed to start wget for {}", info.package);
        let _ = fs::unlink(&temp);
        return None;
    }
    Some(PrefetchJob {
        slot,
        info,
        url,
        dest,
        temp,
        tid,
        attempt,
        started_ms: sys::uptime_ms(),
    })
}

fn finish_prefetch_job(job: &PrefetchJob, status: u32) -> bool {
    if status == u32::MAX {
        println!("lxe apt: wait failed for {}", job.info.package);
        return false;
    }
    if status != 0 {
        anyos_std::eprintln!(
            "[ERROR]\tapt: wget exited with status {} for {}",
            status, job.info.package
        );
        return false;
    }
    if file_size(&job.temp) == 0 {
        anyos_std::eprintln!("[ERROR]\tapt: empty download for {}", job.info.package);
        return false;
    }
    // Only checked bytes get into the cache, and only this process writes there.
    let Some(data) = read_verified(&job.info, &job.temp) else { return false };
    // Native paths end at 255 bytes, so do not append to the long name.
    let folder = job.dest.rsplit_once('/').map_or("", |p| p.0);
    let part = alloc::format!("{folder}/.part-{}", job.slot);
    let _ = fs::unlink(&part);
    if fs::write_bytes(&part, &data).is_err() || !replace_with_temp_file(&part, &job.dest) {
        let _ = fs::unlink(&part);
        anyos_std::eprintln!("[ERROR]\tapt: cannot move downloaded package into cache: {}", job.dest);
        return false;
    }
    let _ = fs::unlink(&job.temp);
    let ms = sys::uptime_ms().wrapping_sub(job.started_ms);
    anyos_std::println!(
        "[OK]\tapt: cached {} ({} bytes in {} ms) from {}",
        job.info.package,
        file_size(&job.dest),
        ms,
        job.url
    );
    true
}

fn download_verified_package(
    config: &LxeConfig,
    info: &PackageInfo,
    url: &str,
    dest: &str,
    progress: &mut InstallProgress,
) -> Option<Vec<u8>> {
    let temp = alloc::format!("{}/.part-{}-serial", config.cache, process::getpid());
    for attempt in 1..=config.download_attempts {
        let _ = fs::unlink(&temp);
        progress.phase(
            "apt fetch",
            &alloc::format!(
                "{} {} attempt {}/{}",
                info.package,
                info.version,
                attempt,
                config.download_attempts
            ),
        );
        if progress.verbose() {
            log_package_attempt(info, attempt, config.download_attempts);
        }
        progress.finish();
        if !download_url(config, url, &temp, progress) {
            let _ = fs::unlink(&temp);
            if progress.space_error.is_some() {
                return None;
            }
            progress.finish();
            println!("lxe apt: download failed: {}", url);
            return None;
        }
        progress.phase("deb verify", &info.package);
        if let Some(data) = read_verified(info, &temp) {
            if replace_with_temp_file(&temp, dest) {
                return Some(data);
            }
            let _ = fs::unlink(&temp);
            println!("lxe apt: cannot publish archive {}", dest);
            progress.write_blocked(dest, 1);
            return None;
        }
        let _ = fs::unlink(&temp);
        if attempt < config.download_attempts {
            progress.finish();
            anyos_std::eprintln!(
                "[WARN]\tapt: package verification failed for {}; retrying download",
                info.package
            );
        }
    }
    progress.finish();
    anyos_std::eprintln!(
        "[ERROR]\tapt: package verification failed for {} after {} attempts",
        info.package, config.download_attempts
    );
    None
}

fn dependency_pending(pkg: &str, pending: &[String]) -> bool {
    pending.iter().any(|p| p == pkg)
}

fn package_info_from_para_any(config: &LxeConfig, para: &[u8]) -> Option<PackageInfo> {
    let package = field_value(para, b"Package")?;
    let arch = field_value(para, b"Architecture").unwrap_or_default();
    if arch != config.apt_arch && arch != "all" {
        return None;
    }
    Some(PackageInfo {
        package,
        architecture: arch,
        version: field_value(para, b"Version").unwrap_or_else(|| String::from("unknown")),
        filename: field_value(para, b"Filename")?,
        installed_bytes: field_value(para, b"Installed-Size")
            .as_deref().and_then(crate::model::installed_bytes),
        size: field_value(para, b"Size")
            .and_then(|s| parse_decimal(&s))
            .unwrap_or(0),
        sha256: field_value(para, b"SHA256").unwrap_or_default(),
        depends: field_value(para, b"Depends").unwrap_or_default(),
        pre_depends: field_value(para, b"Pre-Depends").unwrap_or_default(),
    })
}

fn preferred_package(wanted: &str) -> Option<&'static str> {
    match wanted {
        "awk" => Some("mawk"),
        _ => None,
    }
}

pub(crate) fn field_value(para: &[u8], key: &[u8]) -> Option<String> {
    let mut line_start = 0usize;
    let mut collecting = false;
    let mut out = String::new();
    while line_start < para.len() {
        let mut line_end = line_start;
        while line_end < para.len() && para[line_end] != b'\n' {
            line_end += 1;
        }
        let mut line = &para[line_start..line_end];
        if line.last() == Some(&b'\r') {
            line = &line[..line.len() - 1];
        }
        if line.len() > key.len() + 2
            && &line[..key.len()] == key
            && line[key.len()] == b':'
            && line[key.len() + 1] == b' '
        {
            out.clear();
            push_utf8_trimmed(&mut out, &line[key.len() + 2..]);
            collecting = true;
        } else if collecting && (line.first() == Some(&b' ') || line.first() == Some(&b'\t')) {
            if !out.is_empty() {
                out.push(' ');
            }
            push_utf8_trimmed(&mut out, line);
        } else if collecting {
            break;
        }
        line_start = line_end.saturating_add(1);
    }
    if collecting {
        Some(out)
    } else {
        None
    }
}

fn push_utf8_trimmed(out: &mut String, bytes: &[u8]) {
    if let Ok(s) = core::str::from_utf8(bytes) {
        out.push_str(s.trim());
    }
}

pub(crate) fn parse_depends(raw: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let mut group = Vec::new();
        for alt in part.split('|') {
            let Some(name) = dependency_name(alt.trim()) else {
                continue;
            };
            if !group.iter().any(|p| p == &name) {
                group.push(name);
            }
        }
        if !group.is_empty() {
            out.push(group);
        }
    }
    out
}

fn dependency_name(raw: &str) -> Option<String> {
    let mut name = raw.split_ascii_whitespace().next().unwrap_or("").trim();
    if let Some(pos) = name.find(':') {
        name = &name[..pos];
    }
    if name.is_empty() {
        None
    } else {
        Some(String::from(name))
    }
}

// read_to_end grows its destination to probe for EOF. With multi-GB
// packages this can double capacity even when the file size was known.
/// The whole file, unless it is larger than `limit`.
pub(crate) fn read_file(path: &str, limit: usize) -> Option<Vec<u8>> {
    let mut input = fs::File::open(path).ok()?;
    let size = input.metadata().ok()?[1] as usize;
    if size > limit {
        return None;
    }
    let mut data = Vec::new();
    data.try_reserve_exact(size).ok()?;
    data.resize(size, 0);
    for chunk in data.chunks_mut(FILE_SCAN_CHUNK) {
        let mut rest = chunk;
        while !rest.is_empty() {
            let n = input.read(rest).ok()?;
            if n == 0 {
                return None;
            }
            rest = &mut rest[n..];
        }
    }
    (input.read(&mut [0]).ok()? == 0).then_some(data)
}

/// The bytes of a package if they are those that the signed list names.
fn read_verified(info: &PackageInfo, path: &str) -> Option<Vec<u8>> {
    let data = read_file(path, info.size);
    let good = data.filter(|data| data.len() == info.size && crate::apt_release::matches(data, &info.sha256));
    if good.is_none() {
        anyos_std::eprintln!("[ERROR]\tapt: size or SHA-256 digest of {} is wrong: {}", info.package, path);
    }
    good
}

// Large data-only packages can exceed the addressable size of the
// in-memory tar reader. Stage regular files one XZ block at a time and
// publish only after validating the complete stream and its index.
fn extract_data_package(
    data: &[u8],
    rootfs: &str,
    progress: &mut InstallProgress,
) -> Option<(u32, String)> {
    struct Pending(String);
    impl Drop for Pending {
        fn drop(&mut self) {
            let _ = fs::unlink(&self.0);
        }
    }
    let mut staged = Vec::new();
    let mut links = Vec::new();
    let mut files = 0;
    crate::vendor_archive::visit_data(data, false, |rel, file, input| {
        let directory = file.typeflag == b'5';
        let link = file.typeflag == b'2';
        let path = alloc::format!("{rootfs}/{rel}");
        // The temporary suffix belongs to the staging area. Never allow
        // another entry in the same archive to claim a staging path.
        if path.len() > 245
            || file.size > u32::MAX as u64
            || staged.len() + links.len() >= 65536
            || rel
                .split('/')
                .any(|part| part.to_ascii_lowercase().ends_with(".lxe-tmp"))
        {
            return None;
        }
        let mut parent = String::from(rootfs);
        for part in rel.split('/') {
            parent.push('/');
            parent.push_str(part);
            if path_is_symlink(&parent) && !(link && parent == path) {
                return None;
            }
            if (directory || parent != path)
                && !path_exists_no_follow(&parent)
                && fs::mkdir(&parent) != 0
            {
                return None;
            }
        }
        if link {
            // Created last, so that no entry can be written through one.
            if file.link_name.is_empty() {
                return None;
            }
            links.push((path, file.link_name.clone()));
            files += 1;
            return Some(());
        }
        let pending = if directory {
            None
        } else {
            let name = alloc::format!("{path}.lxe-tmp");
            if path_exists_no_follow(&name) || path_is_symlink(&name) {
                return None;
            }
            let mut output = fs::File::create(&name).ok()?;
            let temp = Pending(name);
            let mut remaining = file.size as usize;
            while remaining != 0 {
                let bytes = input.take(remaining.min(FILE_SCAN_CHUNK))?;
                if bytes.is_empty() {
                    return None;
                }
                output.write_all(bytes).ok()?;
                remaining -= bytes.len();
            }
            drop(output);
            if file_size(&temp.0) != file.size as u32 {
                return None;
            }
            files += 1;
            Some(temp)
        };
        let mode = crate::posix::encode(file.mode as u16, directory);
        staged.push((path, pending, mode, file.uid as u16, file.gid as u16, file.mtime));
        Some(())
    })?;
    if files == 0 {
        return None;
    }
    let mut manifest = String::new();
    let entries = staged.len() as u32;
    progress.package_total = entries + links.len() as u32;
    let mut written = 0;
    for (i, (path, pending, mode, uid, gid, mtime)) in staged.into_iter().enumerate() {
        let file = pending.is_some();
        if let Some(temp) = pending {
            if !replace_with_temp_file(&temp.0, &path) {
                return None;
            }
            append_manifest_path(&mut manifest, &path[rootfs.len() + 1..]);
            written += 1;
        }
        let _ = fs::chmod(&path, mode);
        if uid != 0 || gid != 0 {
            let _ = fs::chown(&path, uid, gid);
        }
        if file {
            restore_time(&path, mtime);
        }
        progress.package_file(i as u32 + 1, written);
    }
    for (i, (path, target)) in links.into_iter().enumerate() {
        if !symlink_points_to(&path, &target) {
            let _ = fs::unlink(&path);
            if fs::symlink(&target, &path) != 0 {
                return None;
            }
        }
        append_manifest_path(&mut manifest, &path[rootfs.len() + 1..]);
        written += 1;
        progress.package_file(entries + i as u32 + 1, written);
    }
    Some((files, manifest))
}

/// `path` only names the package. What was checked is `data`.
pub(crate) fn install_deb(
    config: &LxeConfig,
    data: Vec<u8>,
    path: &str,
    rootfs: &str,
    info: Option<&PackageInfo>,
    progress: &mut InstallProgress,
) -> bool {
    if !libzip_client::init() {
        progress.finish();
        println!("lxe pkg: libzip unavailable");
        return false;
    }
    if data.len() > 512 * 1024 * 1024 && ar_entry(&data, "data.tar.xz").is_some() {
        let name = info.map_or_else(|| deb_basename(path), |i| i.package.as_str());
        progress.package_start(name, info.map_or("", |i| &i.version), 0);
        let Some((files, manifest)) = extract_data_package(&data, rootfs, progress) else {
            progress.finish();
            println!("lxe pkg: failed to stream large data package '{}'", path);
            return false;
        };
        configure(&data, rootfs);
        return finish_package(config, rootfs, info, progress, files, &manifest);
    }
    let Some(reader) = data_tar_reader(&data, path, rootfs.len()) else {
        progress.finish();
        println!("lxe pkg: cannot open package data archive: {}", path);
        return false;
    };
    if reader.entries.is_empty() {
        progress.finish();
        println!("lxe pkg: staged data archive has no entries: {}", path);
        return false;
    }
    let package_name = info
        .map(|i| i.package.as_str())
        .unwrap_or(deb_basename(path));
    // Links and the files of other packages are handled separately below,
    // including Debian's common case-only symlink aliases.
    let variants = mount_list().map(|mounts| {
        crate::model::case_variants(&mounts, rootfs, reader.entry_count() as u32, |i| {
            let entry = &reader.entries[i as usize];
            if !entry.is_dir && !matches!(entry.typeflag, 0 | b'0' | b'5' | b'7') {
                return None;
            }
            sanitize_tar_path(&entry.name)
        })
    }).unwrap_or_default();
    let mut names = crate::case_names::CaseNames::load(rootfs);
    let on_disk = |rel: &str| path_exists_no_follow(&alloc::format!("{rootfs}/{rel}"));
    let folder_names = |folder: &str| -> Vec<String> {
        fs::read_dir(&alloc::format!("{rootfs}/{folder}"))
            .map(|entries| entries.map(|entry| entry.name).collect())
            .unwrap_or_default()
    };
    let mut occupied = crate::case_names::Occupied::default();
    let package_version = info.map(|i| i.version.as_str()).unwrap_or("");
    progress.package_start(package_name, package_version, reader.entry_count() as u32);

    let mut files = 0u32;
    let mut complete = true;
    let mut manifest = String::new();
    let mut links = Vec::new();
    for (index, entry) in reader.entries.iter().enumerate() {
        let i = index as u32;
        let Some(rel) = sanitize_tar_path(&entry.name) else {
            continue;
        };
        let typeflag = entry.typeflag;
        let directory = entry.is_dir || typeflag == b'5';
        let link = matches!(typeflag, b'1' | b'2');
        let mut stored = names.place(&rel, variants.contains(&i), on_disk);
        if !directory && !link && on_disk(&stored) && occupied.other(&stored, folder_names).is_some() {
            stored = names.place(&rel, true, on_disk);
        }
        if !names.save(rootfs) {
            progress.finish();
            println!("lxe pkg: cannot record the name of {}", rel);
            return false;
        }
        if !directory && !link {
            occupied.add(&stored);
        }
        let dest = alloc::format!("{}/{}", rootfs, stored);
        if directory {
            ensure_dir_recursive(&dest);
            apply_tar_metadata(&reader, i, &dest);
            progress.package_file(i + 1, files);
        } else if typeflag == b'2' {
            links.push(PackageLink {
                index: i,
                rel,
                dest,
                target: entry.link_name.clone(),
                symlink: true,
            });
            progress.package_file(i + 1, files);
        } else if typeflag == b'1' {
            links.push(PackageLink {
                index: i,
                rel,
                dest,
                target: entry.link_name.clone(),
                symlink: false,
            });
            progress.package_file(i + 1, files);
        } else {
            ensure_parent_dirs(&dest);
            if progress.verbose() {
                println!("lxe pkg: extracting {}", rel);
            }
            if extract_tar_entry_staged(&reader, i, &dest) {
                apply_tar_metadata(&reader, i, &dest);
                files += 1;
                append_manifest_path(&mut manifest, &rel);
                progress.package_file(i + 1, files);
            } else {
                progress.finish();
                if progress.write_blocked(&dest, entry.size as usize) {
                    return false;
                }
                println!("lxe pkg: failed to extract {}", rel);
                complete = false;
            }
        }
    }
    for link in &mut links {
        // All files are in place now. A link must not replace one with the
        // same name in other letters, as HEAD of libwww-perl did with head.
        let stored = names.place(&link.rel, false, on_disk);
        let other = match on_disk(&stored) {
            true => occupied.other(&stored, folder_names),
            false => None,
        };
        // A link to exactly this file is only its second name.
        if other.is_some_and(|name| !link.symlink || link.target != name) {
            let stored = names.place(&link.rel, true, on_disk);
            if !names.save(rootfs) {
                progress.finish();
                println!("lxe pkg: cannot record the name of {}", link.rel);
                return false;
            }
            link.dest = alloc::format!("{rootfs}/{stored}");
            occupied.add(&stored);
        } else if other.is_none() {
            occupied.add(&stored);
        }
        if install_package_link(rootfs, &reader, link, progress.verbose()) {
            files += 1;
            append_manifest_path(&mut manifest, &link.rel);
            progress.package_file(reader.entry_count() as u32, files);
        } else if link.symlink {
            progress.finish();
            println!(
                "lxe pkg: failed to create symlink {} -> {}",
                link.rel, link.target
            );
            complete = false;
        } else {
            progress.finish();
            println!(
                "lxe pkg: failed to materialize hardlink {} -> {}",
                link.rel, link.target
            );
            complete = false;
        }
    }
    if files == 0 {
        progress.finish();
        println!("lxe pkg: extracted no files from '{}'", path);
        return false;
    }
    if !complete {
        progress.finish();
        println!("lxe pkg: package '{}' extracted incompletely", path);
        return false;
    }

    configure(&data, rootfs);
    finish_package(config, rootfs, info, progress, files, &manifest)
}

/// A file that describes a package, such as `control`.
fn control_file(deb: &[u8], name: &str) -> Option<Vec<u8>> {
    let tar = ar_entry(deb, "control.tar.xz").and_then(libzip_client::unxz)
        .or_else(|| ar_entry(deb, "control.tar.gz").map(|data| data.to_vec()))?;
    let control = crate::deb_tar::parse(tar, 0)?;
    let index = control.entries.iter().position(|e| e.name.trim_start_matches("./") == name)?;
    control.entry_data(index).map(<[u8]>::to_vec)
}

/// What a package file says about itself. Its file name says nothing.
pub(crate) fn file_info(config: &LxeConfig, deb: &[u8], path: &str) -> Result<PackageInfo, &'static str> {
    if !libzip_client::init() {
        return Err("libzip unavailable");
    }
    let control = control_file(deb, "control").ok_or("this is not a Debian package, or it is damaged")?;
    let field = |key: &[u8]| field_value(&control, key).unwrap_or_default();
    let (package, version, arch) = (field(b"Package"), field(b"Version"), field(b"Architecture"));
    // The name becomes the name of a file.
    let name = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.');
    if package.len() < 2 || package.len() > 128 || !package.bytes().all(name) || !package.as_bytes()[0].is_ascii_alphanumeric()
        || version.is_empty() || version.contains(|c: char| c.is_whitespace() || c.is_control() || c == '/')
    {
        return Err("the package has no valid name or version");
    }
    if arch != config.apt_arch && arch != "all" {
        return Err("the package is for another kind of processor");
    }
    Ok(PackageInfo {
        package,
        architecture: arch,
        version,
        filename: String::from(path),
        size: deb.len(),
        installed_bytes: crate::model::installed_bytes(&field(b"Installed-Size")),
        sha256: String::new(),
        depends: field(b"Depends"),
        pre_depends: field(b"Pre-Depends"),
    })
}

/// The packages that `info`, a package from a file, needs and that are missing.
/// The list of packages is only fetched if there are any.
pub(crate) fn resolve_file_plan(
    config: &LxeConfig,
    info: &PackageInfo,
    rootfs: &str,
    progress: &mut InstallProgress,
) -> Option<Vec<PackageInfo>> {
    let mut groups = parse_depends(&info.pre_depends);
    groups.extend(parse_depends(&info.depends));
    groups.retain(|group| !group.iter().any(|name| is_installed(config, preferred_package(name).unwrap_or(name), rootfs)));
    let mut plan = Vec::new();
    if groups.is_empty() {
        return Some(plan);
    }
    let index = apt_index::load_or_fetch(config, progress)?;
    let lookup = PackageLookup::new(&config.apt_arch, &index);
    let mut pending = alloc::vec![info.package.clone()];
    for group in &groups {
        if !resolve_dependency_group(config, &lookup, group, rootfs, 0, &mut pending, &mut plan, progress) {
            return None;
        }
    }
    let support = crate::removal::support(|name| {
        name == info.package || plan_contains(&plan, name) || is_installed(config, name, rootfs)
    });
    for name in support {
        if !resolve_package_plan_inner(config, &lookup, name, rootfs, 0, &mut pending, &mut plan, progress) {
            return None;
        }
    }
    Some(plan)
}

/// What LXE takes from the postinst of a package, which it does not run.
fn configure(deb: &[u8], rootfs: &str) {
    let script = control_file(deb, "postinst");
    if let Some(script) = script.as_deref().and_then(|data| core::str::from_utf8(data).ok()) {
        crate::system_users::configure(rootfs, script);
        crate::alternatives::configure(rootfs, script);
    }
}

fn finish_package(
    config: &LxeConfig,
    rootfs: &str,
    info: Option<&PackageInfo>,
    progress: &mut InstallProgress,
    files: u32,
    manifest: &str,
) -> bool {
    if let Some(info) = info {
        if !validate_installed_package(rootfs, info) {
            progress.finish();
            return false;
        }
        if info.package == "ca-certificates"
            && !crate::rootfs::certificates::bootstrap(rootfs, manifest)
        {
            progress.finish();
            println!("lxe apt: could not generate Debian CA bundle");
            return false;
        }
        if info.package == "podman" {
            crate::rootfs::containers::defaults(rootfs);
        }
        if !mark_installed(config, info, rootfs, files, manifest) {
            progress.finish();
            println!("lxe apt: failed to record the installation of {}", info.package);
            return false;
        }
        progress.package_done(files);
        if progress.verbose() {
            println!(
                "lxe apt: installed {} {} ({} files)",
                info.package, info.version, files
            );
        }
    } else {
        progress.package_done(files);
        println!("lxe pkg: extracted {} files", files);
    }
    true
}

fn apply_tar_metadata(reader: &TarReader, index: u32, path: &str) {
    let entry = &reader.entries[index as usize];
    let mode = entry.mode as u16;
    if mode != 0 {
        let directory = entry.is_dir || entry.typeflag == b'5';
        let _ = fs::chmod(path, crate::posix::encode(mode, directory));
    }
    let uid = entry.uid as u16;
    let gid = entry.gid as u16;
    if uid != 0 || gid != 0 {
        let _ = fs::chown(path, uid, gid);
    }
    if !entry.is_dir && entry.typeflag != b'5' {
        restore_time(path, entry.mtime);
    }
}

/// Files keep the time from their package. Guile, for one, compiles its whole
/// library again if a source looks newer than the compiled file next to it.
fn restore_time(path: &str, mtime: u64) {
    if let Ok(seconds @ 1..) = u32::try_from(mtime) {
        let _ = fs::set_modified(path, seconds);
    }
}

// Debian ships aliases such as pam.7.gz -> PAM.7.gz. On a case-folding
// volume both names already address the same file. Removing the destination
// would delete the payload and replace it with a symlink to itself.
fn folded_alias_exists(dest: &str, target: &str) -> bool {
    let Some((parent, name)) = dest.rsplit_once('/') else { return false };
    if name == target || !name.eq_ignore_ascii_case(target) || !path_exists_no_follow(dest) {
        return false;
    }
    let Ok(entries) = fs::read_dir(parent) else { return false };
    let mut found = false;
    for entry in entries {
        if entry.name == name {
            return false;
        }
        if entry.name == target && entry.is_file() && !entry.is_symlink {
            found = true;
        }
    }
    found
}

fn install_package_link(
    rootfs: &str,
    reader: &TarReader,
    link: &PackageLink,
    verbose: bool,
) -> bool {
    if link.target.is_empty() {
        return false;
    }
    ensure_parent_dirs(&link.dest);
    if link.symlink {
        if symlink_points_to(&link.dest, &link.target) || folded_alias_exists(&link.dest, &link.target) {
            return true;
        }
        if verbose {
            println!("lxe pkg: linking {} -> {}", link.rel, link.target);
        }
        let _ = fs::unlink(&link.dest);
        if fs::symlink(&link.target, &link.dest) == 0 {
            if symlink_points_to(&link.dest, &link.target) {
                return true;
            }
            println!(
                "lxe pkg: symlink verification failed {} -> {}",
                link.rel, link.target
            );
            let _ = fs::unlink(&link.dest);
        }
        return false;
    } else {
        if verbose {
            println!("lxe pkg: hardlink {} -> {}", link.rel, link.target);
        }
    }
    if materialize_hardlink_target(rootfs, reader, &link.dest, &link.target) {
        apply_tar_metadata(reader, link.index, &link.dest);
        return true;
    }
    false
}

fn materialize_hardlink_target(
    rootfs: &str,
    reader: &TarReader,
    dest: &str,
    target: &str,
) -> bool {
    let Some(mut src) = resolve_package_link_target(rootfs, dest, target, false) else {
        return false;
    };
    if let Some(rel) = src.strip_prefix(rootfs).map(|rel| rel.trim_start_matches('/')) {
        let rel = crate::case_names::CaseNames::load(rootfs).place(rel, false, |rel| {
            path_exists_no_follow(&alloc::format!("{rootfs}/{rel}"))
        });
        src = alloc::format!("{rootfs}/{rel}");
    }
    if !path_under_rootfs(rootfs, &src) {
        return false;
    }
    let mut stat_buf = [0u32; 7];
    if fs::stat(&src, &mut stat_buf) != 0 {
        return materialize_hardlink_from_archive(rootfs, reader, dest, target, 0);
    }
    let _ = fs::unlink(dest);
    if stat_buf[0] == FS_TYPE_DIRECTORY {
        ensure_dir_recursive(dest);
        true
    } else {
        copy_file(&src, dest)
    }
}

fn materialize_hardlink_from_archive(
    rootfs: &str,
    reader: &TarReader,
    dest: &str,
    target: &str,
    depth: u8,
) -> bool {
    if depth > 8 || !path_under_rootfs(rootfs, dest) {
        return false;
    }
    let Some(index) = find_tar_entry(reader, target) else {
        return false;
    };
    let entry = &reader.entries[index as usize];
    let typeflag = entry.typeflag;
    let name = &entry.name;
    let Some(rel) = sanitize_tar_path(name) else {
        return false;
    };
    if entry.is_dir || typeflag == b'5' {
        let _ = fs::unlink(dest);
        ensure_dir_recursive(dest);
        return true;
    }
    if typeflag == b'1' {
        let next = entry.link_name.clone();
        return materialize_hardlink_from_archive(rootfs, reader, dest, &next, depth + 1);
    }
    if typeflag == b'2' {
        let link_target = entry.link_name.clone();
        let _ = fs::unlink(dest);
        return fs::symlink(&link_target, dest) == 0 && symlink_points_to(dest, &link_target);
    }

    ensure_parent_dirs(dest);
    if extract_tar_entry_staged(reader, index, dest) {
        apply_tar_metadata(reader, index, dest);
        return true;
    }
    println!(
        "lxe pkg: failed to extract hardlink target {} for {}",
        rel, target
    );
    false
}

fn find_tar_entry(reader: &TarReader, wanted: &str) -> Option<u32> {
    let clean_wanted = sanitize_tar_path(wanted)?;
    reader.entries.iter()
        .position(|entry| sanitize_tar_path(&entry.name).as_deref() == Some(clean_wanted.as_str()))
        .map(|index| index as u32)
}

fn validate_installed_package(rootfs: &str, info: &PackageInfo) -> bool {
    match info.package.as_str() {
        "coreutils" => validate_coreutils_runtime(rootfs),
        "debian-archive-keyring" => validate_debian_archive_keyring_runtime(rootfs),
        "libc6" => validate_libc6_runtime(rootfs),
        "libpam0g" => validate_libpam_runtime(rootfs),
        _ => true,
    }
}

fn validate_coreutils_runtime(rootfs: &str) -> bool {
    let tee_ok = validate_runtime_elf(rootfs, "/usr/bin/tee", "coreutils tee");
    let ls_ok = validate_runtime_elf(rootfs, "/bin/ls", "coreutils ls");
    let cat_ok = validate_runtime_elf(rootfs, "/bin/cat", "coreutils cat");
    // Older versions replaced this file with the link HEAD of libwww-perl.
    let head = crate::case_names::CaseNames::load(rootfs)
        .place("usr/bin/head", false, |rel| path_exists_no_follow(&alloc::format!("{rootfs}/{rel}")));
    let head_ok = validate_runtime_elf(rootfs, &alloc::format!("/{head}"), "coreutils head");
    tee_ok && ls_ok && cat_ok && head_ok
}

fn validate_libc6_runtime(rootfs: &str) -> bool {
    ensure_runtime_alias(
        rootfs,
        "/lib64/ld-linux-x86-64.so.2",
        "/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2",
        "dynamic loader",
    );

    let loader_ok = validate_runtime_elf(rootfs, "/lib64/ld-linux-x86-64.so.2", "dynamic loader");
    let loader_alias_ok = validate_runtime_elf(
        rootfs,
        "/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2",
        "dynamic loader alias",
    );
    let libc_ok = validate_runtime_elf(rootfs, "/lib/x86_64-linux-gnu/libc.so.6", "libc");
    loader_ok && loader_alias_ok && libc_ok
}

fn validate_libpam_runtime(rootfs: &str) -> bool {
    let pam_ok = validate_runtime_elf(rootfs, "/lib/x86_64-linux-gnu/libpam.so.0", "libpam");
    let misc_ok = validate_runtime_elf(
        rootfs,
        "/lib/x86_64-linux-gnu/libpam_misc.so.0",
        "libpam_misc",
    );
    let pamc_ok = validate_runtime_elf(rootfs, "/lib/x86_64-linux-gnu/libpamc.so.0", "libpamc");
    pam_ok && misc_ok && pamc_ok
}

fn validate_debian_archive_keyring_runtime(rootfs: &str) -> bool {
    let required = [
        "/usr/share/keyrings/debian-archive-keyring.gpg",
        "/usr/share/keyrings/debian-archive-bookworm-automatic.gpg",
        "/usr/share/keyrings/debian-archive-bookworm-security-automatic.gpg",
        "/usr/share/keyrings/debian-archive-bookworm-stable.gpg",
        "/etc/apt/trusted.gpg.d/debian-archive-bookworm-automatic.asc",
        "/etc/apt/trusted.gpg.d/debian-archive-bookworm-security-automatic.asc",
        "/etc/apt/trusted.gpg.d/debian-archive-bookworm-stable.asc",
    ];
    let mut ok = true;
    for linux_path in required {
        let path = linux_path_in_rootfs(rootfs, linux_path);
        if !validate_keyring_payload(&path) {
            println!(
                "lxe pkg: debian archive keyring check failed: {} size={}",
                path,
                file_size(&path)
            );
            print_path_probe("lxe pkg", &path);
            ok = false;
        }
    }
    ok
}

fn validate_keyring_payload(path: &str) -> bool {
    let Ok(data) = fs::read_to_vec(path) else {
        return false;
    };
    if data.is_empty() {
        return false;
    }
    if path.ends_with(".asc") {
        return core::str::from_utf8(&data)
            .map(|text| text.contains("BEGIN PGP PUBLIC KEY BLOCK"))
            .unwrap_or(false);
    }
    if path.ends_with(".gpg") {
        return data.len() >= 64 && data.iter().any(|&byte| byte != 0);
    }
    false
}

fn ensure_runtime_alias(rootfs: &str, dest_linux: &str, target: &str, label: &str) -> bool {
    let dest = linux_path_in_rootfs(rootfs, dest_linux);
    let src = resolve_package_link_target(rootfs, &dest, target, true)
        .unwrap_or_else(|| linux_path_in_rootfs(rootfs, target));
    if !is_elf_file(&src) {
        println!(
            "lxe pkg: cannot repair {} {}; source {} is not an ELF",
            label, dest, src
        );
        return false;
    }

    if symlink_points_to(&dest, target) && rootfs_resolved_is_elf(rootfs, &dest) {
        return true;
    }
    if path_exists_no_follow(&dest) && !path_is_symlink(&dest) && is_elf_file(&dest) {
        let dest_size = file_size(&dest);
        let src_size = file_size(&src);
        if dest_size != 0 && dest_size == src_size {
            return true;
        }
        println!(
            "lxe pkg: replacing stale {} {} (size {}, expected {})",
            label, dest, dest_size, src_size
        );
    } else if path_exists_no_follow(&dest) && path_is_symlink(&dest) {
        println!("lxe pkg: replacing stale {} symlink {}", label, dest);
    } else if path_exists_no_follow(&dest) {
        println!("lxe pkg: replacing stale {} {}", label, dest);
    }

    ensure_parent_dirs(&dest);
    let _ = fs::unlink(&dest);
    if fs::symlink(target, &dest) == 0 && rootfs_resolved_is_elf(rootfs, &dest) {
        println!("lxe pkg: restored {} {} -> {}", label, dest, target);
        return true;
    }

    println!(
        "lxe pkg: failed to restore {} {} -> {}",
        label, dest, target
    );
    false
}

fn rootfs_resolved_is_elf(rootfs: &str, path: &str) -> bool {
    if is_elf_file(path) {
        return true;
    }
    resolve_rootfs_symlink_path(rootfs, path)
        .map(|resolved| is_elf_file(&resolved))
        .unwrap_or(false)
}

fn validate_runtime_elf(rootfs: &str, linux_path: &str, label: &str) -> bool {
    let path = linux_path_in_rootfs(rootfs, linux_path);
    let resolved = resolve_rootfs_symlink_path(rootfs, &path).unwrap_or_else(|| path.clone());
    if is_elf_file(&path) || is_elf_file(&resolved) {
        return true;
    }
    println!(
        "lxe pkg: {} runtime check failed: {} -> {} is not an ELF",
        label, path, resolved
    );
    print_path_probe("lxe pkg", &path);
    if resolved != path {
        print_path_probe("lxe pkg", &resolved);
    }
    false
}

fn resolve_package_link_target(
    rootfs: &str,
    dest: &str,
    target: &str,
    symlink: bool,
) -> Option<String> {
    if target.starts_with('/') {
        return Some(normalize_abs_path(&alloc::format!("{}{}", rootfs, target)));
    }
    if symlink {
        let parent = dest.rfind('/').map(|pos| &dest[..pos]).unwrap_or(rootfs);
        return Some(normalize_abs_path(&alloc::format!("{}/{}", parent, target)));
    }
    let clean = sanitize_tar_path(target)?;
    Some(normalize_abs_path(&alloc::format!("{}/{}", rootfs, clean)))
}

fn data_tar_reader(data: &[u8], path: &str, root_len: usize) -> Option<TarReader> {
    if let Some(tar_data) = ar_entry(data, "data.tar.gz") {
        return crate::deb_tar::parse(tar_data.to_vec(), root_len);
    }
    if let Some(xz_data) = ar_entry(data, "data.tar.xz") {
        let Some(tar_data) = libzip_client::unxz(xz_data) else {
            println!("lxe pkg: cannot decompress data.tar.xz from '{}'", path);
            return None;
        };
        return crate::deb_tar::parse(tar_data, root_len);
    }
    println!("lxe pkg: '{}' has no supported data.tar.* member", path);
    None
}

fn parse_decimal(s: &str) -> Option<usize> {
    let mut out = 0usize;
    for b in s.bytes() {
        if !b.is_ascii_digit() {
            return None;
        }
        out = out.checked_mul(10)?.checked_add((b - b'0') as usize)?;
    }
    Some(out)
}

fn append_manifest_path(manifest: &mut String, rel: &str) {
    manifest.push_str("Path: ");
    manifest.push_str(rel);
    manifest.push('\n');
}

/// False if the record is not on the disk. Then nothing else names the package.
pub(crate) fn mark_installed(
    config: &LxeConfig,
    info: &PackageInfo,
    rootfs: &str,
    files: u32,
    manifest: &str,
) -> bool {
    let db_dir = installed_db_dir(config, rootfs);
    ensure_dir(&db_dir);
    let path = installed_package_path(config, &info.package, rootfs);
    let body = alloc::format!(
        "Package: {}\nVersion: {}\nArchitecture: {}\nRootFS: {}\nFilename: {}\nDepends: {}\nPre-Depends: {}\nFiles: {}\n{}",
        info.package,
        info.version,
        info.architecture,
        rootfs,
        info.filename,
        info.depends,
        info.pre_depends,
        files,
        manifest
    );
    // The others are made from this one again if they get lost.
    if !write_bytes_atomic(&path, body.as_bytes()) {
        return false;
    }
    update_dpkg_status_from_marker(config, rootfs, &body);
    write_dpkg_info_list(rootfs, &body);
    true
}

/// Forgets a package whose files are deleted.
pub(crate) fn mark_removed(config: &LxeConfig, package: &str, rootfs: &str) -> bool {
    let status_path = linux_path_in_rootfs(rootfs, "/var/lib/dpkg/status");
    let Ok(status) = fs::read_to_string(&status_path) else {
        return false;
    };
    let mut next = String::new();
    for paragraph in status.split("\n\n") {
        if !paragraph.trim().is_empty() && marker_field(paragraph, "Package") != Some(package) {
            next.push_str(paragraph.trim_end());
            next.push_str("\n\n");
        }
    }
    if !write_bytes_atomic(&status_path, next.as_bytes()) {
        return false;
    }
    let _ = fs::unlink(&installed_package_path(config, package, rootfs));
    let _ = fs::unlink(&linux_path_in_rootfs(
        rootfs,
        &alloc::format!("/var/lib/dpkg/info/{package}.list"),
    ));
    true
}

fn update_dpkg_status_from_marker(config: &LxeConfig, rootfs: &str, marker: &str) {
    let Some(package) = marker_field(marker, "Package") else {
        return;
    };
    let Some(record) = dpkg_status_record_from_marker(config, rootfs, marker) else {
        return;
    };
    let status_path = linux_path_in_rootfs(rootfs, "/var/lib/dpkg/status");
    let existing = fs::read_to_vec(&status_path)
        .ok()
        .and_then(|data| core::str::from_utf8(&data).ok().map(String::from))
        .unwrap_or_else(String::new);
    let mut next = String::new();
    let mut foreign = false;
    for paragraph in existing.split("\n\n") {
        if paragraph.trim().is_empty() {
            continue;
        }
        if marker_field(paragraph, "Package") == Some(package) {
            continue;
        }
        foreign |= !dpkg_status_record_is_lxe(paragraph);
        next.push_str(paragraph.trim_end());
        next.push_str("\n\n");
    }
    next.push_str(&record);
    next.push('\n');
    // What dpkg itself installed is known from this file only.
    let write = if foreign { write_bytes_atomic } else { write_bytes_derived };
    let _ = write(&status_path, next.as_bytes());
}

fn dpkg_status_record_from_marker(
    config: &LxeConfig,
    rootfs: &str,
    marker: &str,
) -> Option<String> {
    let package = marker_field(marker, "Package")?;
    let version = marker_field(marker, "Version")?;
    let filename = marker_field(marker, "Filename").unwrap_or("");
    // Older markers only recorded the archive filename.
    let arch = marker_field(marker, "Architecture")
        .filter(|&value| value == "all" || value == config.apt_arch)
        .unwrap_or_else(|| package_arch_from_filename(filename, &config.apt_arch));
    let installed_size = installed_size_from_marker(rootfs, marker);
    let mut record = String::new();
    record.push_str("Package: ");
    record.push_str(package);
    record.push('\n');
    record.push_str("Status: install ok installed\n");
    record.push_str("Priority: optional\n");
    record.push_str("Section: unknown\n");
    record.push_str("Installed-Size: ");
    push_decimal(&mut record, installed_size);
    record.push('\n');
    record.push_str("Maintainer: LXE Bootstrap <root@anyos>\n");
    record.push_str("Architecture: ");
    record.push_str(arch);
    record.push('\n');
    record.push_str("Version: ");
    record.push_str(version);
    record.push('\n');
    record.push_str("Description: LXE bootstrapped Debian package ");
    record.push_str(package);
    record.push('\n');
    Some(record)
}

fn write_dpkg_info_list(rootfs: &str, marker: &str) {
    let Some(package) = marker_field(marker, "Package") else {
        return;
    };
    let info_dir = linux_path_in_rootfs(rootfs, "/var/lib/dpkg/info");
    ensure_dir_recursive(&info_dir);
    let list_path = alloc::format!("{}/{}.list", info_dir, package);
    let mut list = String::new();
    for line in marker.lines() {
        let Some(rel) = line.strip_prefix("Path: ") else {
            continue;
        };
        if !valid_manifest_relative_path(rel) {
            continue;
        }
        list.push('/');
        list.push_str(rel);
        list.push('\n');
    }
    // Every shell and installation comes here for all packages.
    if fs::read_to_vec(&list_path).is_ok_and(|old| old == list.as_bytes()) {
        return;
    }
    let _ = write_bytes_derived(&list_path, list.as_bytes());
}

pub(crate) fn marker_field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut prefix = String::new();
    prefix.push_str(name);
    prefix.push_str(": ");
    for line in text.lines() {
        if let Some(value) = line.strip_prefix(&prefix) {
            return Some(value.trim());
        }
    }
    None
}

fn dpkg_status_contains_non_lxe_package(status: &str, package: &str) -> bool {
    for paragraph in status.split("\n\n") {
        if marker_field(paragraph, "Package") == Some(package) && !dpkg_status_record_is_lxe(paragraph)
        {
            return true;
        }
    }
    false
}

fn replace_lxe_dpkg_status_record(status: &str, package: &str, record: &str) -> String {
    let mut next = String::new();
    let mut saw_lxe = false;
    for paragraph in status.split("\n\n") {
        let paragraph = paragraph.trim_end();
        if paragraph.is_empty() {
            continue;
        }
        if marker_field(paragraph, "Package") == Some(package) {
            if !dpkg_status_record_is_lxe(paragraph) {
                if !next.is_empty() {
                    next.push_str("\n\n");
                }
                next.push_str(paragraph);
            } else {
                saw_lxe = true;
            }
            continue;
        }
        if !next.is_empty() {
            next.push_str("\n\n");
        }
        next.push_str(paragraph);
    }
    if !saw_lxe || !record.is_empty() {
        if !next.is_empty() {
            next.push_str("\n\n");
        }
        next.push_str(record.trim_end());
    }
    next
}

pub(crate) fn dpkg_status_record_is_lxe(paragraph: &str) -> bool {
    paragraph.contains("Maintainer: LXE Bootstrap")
        || paragraph.contains("Description: LXE bootstrapped Debian package")
}

fn package_arch_from_filename<'a>(filename: &str, default_arch: &'a str) -> &'a str {
    // LXE only installs packages for the configured architecture or for all.
    // A renamed archive may end in an arbitrary suffix such as "_copy".
    let basename = filename.rsplit('/').next().unwrap_or(filename);
    let stem = crate::local_file::strip_deb_suffix(basename).unwrap_or(basename);
    if stem.ends_with("_all") { "all" } else { default_arch }
}

fn installed_size_from_marker(rootfs: &str, marker: &str) -> usize {
    let mut total = 0usize;
    for line in marker.lines() {
        let Some(rel) = line.strip_prefix("Path: ") else {
            continue;
        };
        if !valid_manifest_relative_path(rel) {
            continue;
        }
        total = total.saturating_add(file_size(&alloc::format!("{}/{}", rootfs, rel)) as usize);
    }
    (total.saturating_add(1023)) / 1024
}

fn push_decimal(out: &mut String, mut value: usize) {
    if value == 0 {
        out.push('0');
        return;
    }
    let mut digits = [0u8; 20];
    let mut len = 0usize;
    while value != 0 && len < digits.len() {
        digits[len] = b'0' + (value % 10) as u8;
        value /= 10;
        len += 1;
    }
    while len != 0 {
        len -= 1;
        out.push(digits[len] as char);
    }
}

fn is_installed(config: &LxeConfig, pkg: &str, rootfs: &str) -> bool {
    let path = installed_package_path(config, pkg, rootfs);
    let Ok(data) = fs::read_to_vec(&path) else {
        return false;
    };
    if installed_manifest_valid(rootfs, pkg, &data) && installed_payload_sane(rootfs, pkg) {
        return true;
    }
    println!(
        "lxe apt: installed marker for '{}' failed validation; reinstalling",
        pkg
    );
    let _ = fs::unlink(&path);
    false
}

fn installed_payload_sane(rootfs: &str, pkg: &str) -> bool {
    match pkg {
        "coreutils" => validate_coreutils_runtime(rootfs),
        "debian-archive-keyring" => validate_debian_archive_keyring_runtime(rootfs),
        _ => true,
    }
}

fn installed_manifest_valid(rootfs: &str, pkg: &str, data: &[u8]) -> bool {
    let Ok(text) = core::str::from_utf8(data) else {
        println!("lxe apt: installed marker for '{}' is not valid UTF-8", pkg);
        return false;
    };
    let mut names = crate::case_names::CaseNames::load(rootfs);
    let mut paths = 0u32;
    for line in text.lines() {
        let Some(rel) = line.strip_prefix("Path: ") else {
            continue;
        };
        if !valid_manifest_relative_path(rel) {
            println!(
                "lxe apt: installed marker for '{}' has invalid payload path '{}'",
                pkg, rel
            );
            return false;
        }
        paths += 1;
        let stored = names.place(rel, false, |rel| installed_payload_path_exists(rootfs, rel));
        if !installed_payload_path_exists(rootfs, &stored) {
            println!(
                "lxe apt: installed marker for '{}' references missing payload '{}'",
                pkg, rel
            );
            return false;
        }
    }
    if paths == 0 {
        println!(
            "lxe apt: installed marker for '{}' has no payload paths",
            pkg
        );
        return false;
    }
    true
}

pub(crate) fn installed_payload_path_exists(rootfs: &str, rel: &str) -> bool {
    let path = normalize_abs_path(&alloc::format!("{}/{}", rootfs, rel));
    path_under_rootfs(rootfs, &path) && path_exists_no_follow(&path)
}

fn valid_manifest_relative_path(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && rel
            .split('/')
            .all(|component| !component.is_empty() && component != "." && component != "..")
}

pub(crate) fn installed_package_path(config: &LxeConfig, pkg: &str, rootfs: &str) -> String {
    let mut package_key = String::new();
    push_cache_safe(&mut package_key, pkg);
    alloc::format!("{}/{}", installed_db_dir(config, rootfs), package_key)
}

pub(crate) fn installed_db_dir(config: &LxeConfig, rootfs: &str) -> String {
    let mut key = String::new();
    push_cache_safe(&mut key, rootfs);
    alloc::format!("{}/{}", config.installed_db, key)
}

fn deb_basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn package_deb_path(config: &LxeConfig, info: &PackageInfo) -> String {
    alloc::format!(
        "{}/{}",
        config.cache,
        cache_deb_name(&info.package, &info.version, &info.filename)
    )
}

fn cache_deb_name(package: &str, version: &str, filename: &str) -> String {
    let mut out = String::new();
    push_cache_safe(&mut out, package);
    out.push('_');
    push_cache_safe(&mut out, version);
    out.push('_');
    push_cache_safe(&mut out, deb_basename(filename));
    out
}

fn push_cache_safe(out: &mut String, raw: &str) {
    for b in raw.bytes() {
        let safe = b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_';
        out.push(if safe { b as char } else { '_' });
    }
}

fn read_prefix(path: &str) -> [u8; 16] {
    let mut prefix = [0u8; 16];
    if let Ok(mut file) = fs::File::open(path) {
        let _ = file.read(&mut prefix);
    }
    prefix
}

pub(crate) fn download_url(config: &LxeConfig, url: &str, dest: &str, progress: &mut InstallProgress) -> bool {
    if download_url_with_libhttp(config, url, dest, progress) {
        return true;
    }

    if progress.space_error.is_some() {
        return false;
    }
    if !path_exists(&config.wget) {
        println!(
            "lxe download: wget not found at {}; no fallback available",
            config.wget
        );
        return false;
    }

    println!("lxe download: falling back to wget");
    download_url_with_wget(config, url, dest, progress)
}

// Addresses and local paths can contain diagnostic keywords. These two
// lines describe an attempt, so the log level is independent of their text.
fn log_download_attempt(tool: &str, attempt: u8, total: u8, dest: &str, url: &str) {
    anyos_std::println!("[OK]\tdownload: {} attempt {}/{} -> {}", tool, attempt, total, dest);
    anyos_std::println!("[OK]\tdownload: url {}", url);
}

fn log_download_failure(attempts: u8, error: &str) {
    let unit = if attempts == 1 { "attempt" } else { "attempts" };
    anyos_std::eprintln!("[ERROR]\tdownload: failed after {} {}: {}", attempts, unit, error);
}

fn download_url_with_libhttp(
    config: &LxeConfig,
    url: &str,
    dest: &str,
    progress: &mut InstallProgress,
) -> bool {
    if !libhttp_client::init() {
        println!("lxe download: libhttp unavailable");
        return false;
    }

    let mut last_error = String::new();
    let mut attempt = 0;
    while attempt < config.download_attempts {
        attempt += 1;
        let _ = fs::unlink(dest);
        reset_download_progress();
        let started = sys::uptime_ms();
        log_download_attempt("libhttp GET", attempt, config.download_attempts, dest, url);
        let progress_ptr = progress as *mut InstallProgress as u64;
        if !libhttp_client::download_progress(url, dest, download_progress, progress_ptr) {
            let status = libhttp_client::last_status();
            last_error = alloc::format!(
                "libhttp failed with status {} error {}",
                status,
                libhttp_client::last_error()
            );
            if progress.write_blocked(dest, 1) {
                return false;
            }
            if is_permanent_http_status(status) {
                break;
            }
            continue;
        }
        if file_size(dest) == 0 {
            last_error = alloc::format!("libhttp produced an empty file: {}", dest);
            continue;
        }
        let ms = sys::uptime_ms().wrapping_sub(started);
        println!(
            "lxe download: received {} bytes in {} ms",
            file_size(dest),
            ms
        );
        return true;
    }
    if last_error.is_empty() {
        last_error.push_str("libhttp download failed");
    }
    log_download_failure(attempt, &last_error);
    false
}

fn download_url_with_wget(
    config: &LxeConfig,
    url: &str,
    dest: &str,
    progress: &mut InstallProgress,
) -> bool {
    // wget is a program of its own and has no permission to write to the cache.
    let Some(staging) = Staging::new(config) else {
        println!("lxe download: cannot create a folder for downloads");
        return false;
    };
    let (target, dest) = (dest, &staging.file(0));
    let mut last_error = String::new();
    let mut permanent_http_error = false;
    let mut attempt = 0;
    while attempt < config.download_attempts {
        attempt += 1;
        let _ = fs::unlink(dest);
        let args = alloc::format!("wget -q -O {} {}", dest, url);
        if args.len() > 255 {
            anyos_std::eprintln!("[ERROR]\tdownload: wget command exceeds 255 bytes");
            return false;
        }
        let started = sys::uptime_ms();
        log_download_attempt("wget", attempt, config.download_attempts, dest, url);
        let tid = process::spawn(&config.wget, &args);
        if tid == u32::MAX {
            last_error = String::from("failed to start wget");
            break;
        }

        let code = process::waitpid(tid);
        if code == process::STILL_RUNNING {
            last_error = String::from("wget is still running");
            continue;
        }
        if code == u32::MAX {
            last_error = String::from("wait failed for wget");
            continue;
        }
        if code != 0 {
            if progress.write_blocked(dest, 1) {
                return false;
            }
            last_error = alloc::format!("wget exited with status {}", code);
            if code == 8 {
                permanent_http_error = true;
                break;
            }
            continue;
        }
        if !path_exists(dest) {
            last_error = alloc::format!("wget did not create file: {}", dest);
            continue;
        }
        if file_size(dest) == 0 {
            last_error = alloc::format!("wget produced an empty file: {}", dest);
            continue;
        }
        progress.download_progress(file_size(dest), file_size(dest));
        if !copy_file(dest, target) {
            progress.write_blocked(target, file_size(dest) as usize);
            return false;
        }
        let ms = sys::uptime_ms().wrapping_sub(started);
        println!(
            "lxe download: received {} bytes in {} ms",
            file_size(dest),
            ms
        );
        return true;
    }
    if last_error.is_empty() {
        last_error.push_str("wget download failed");
    }
    log_download_failure(attempt, &last_error);
    if permanent_http_error {
        return false;
    }
    println!("lxe download: falling back to libhttp");
    download_url_with_libhttp(config, url, target, progress)
}

fn is_permanent_http_status(status: u32) -> bool {
    (400..500).contains(&status) && status != 408 && status != 429
}

extern "C" fn download_progress(received: u32, total: u32, userdata: u64) {
    if userdata != 0 {
        unsafe {
            let progress = &mut *(userdata as *mut InstallProgress);
            progress.download_progress(received, total);
        }
    }
    let should_print = unsafe {
        if received == total && total > 0 {
            DOWNLOAD_LAST_PRINT = received;
            true
        } else if received.saturating_sub(DOWNLOAD_LAST_PRINT) >= DOWNLOAD_PROGRESS_STEP {
            DOWNLOAD_LAST_PRINT = received;
            true
        } else {
            false
        }
    };
    if should_print {
        report_progress("download", received as usize, total as usize);
        if total > 0 {
            println!("lxe download: {} / {} bytes", received, total);
        } else {
            println!("lxe download: {} bytes", received);
        }
    }
}

fn reset_download_progress() {
    unsafe {
        DOWNLOAD_LAST_PRINT = 0;
    }
}

