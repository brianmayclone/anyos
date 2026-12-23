use crate::deb_tar::sanitize_tar_path;
use crate::vendor_archive::ar_entry;
use crate::config::LxeConfig;
use crate::model::PackageInfo;
use crate::rootfs::{
    copy_file, ensure_dir, ensure_dir_recursive, ensure_parent_dirs, file_size, is_elf_file,
    linux_path_in_rootfs, normalize_abs_path, path_exists, path_exists_no_follow, path_is_symlink,
    path_under_rootfs, print_path_probe, replace_with_temp_file, resolve_rootfs_symlink_path,
    symlink_points_to, write_bytes_atomic,
};
use crate::index::PackageLookup;
use alloc::string::String;
use alloc::vec::Vec;
use libzip::tar::TarReader;
use anyos_std::{
    crypto,
    fs::{self, Read, Write},
    process, sys,
};

const FS_TYPE_DIRECTORY: u32 = 1;
const DOWNLOAD_PROGRESS_STEP: u32 = 512 * 1024;
const FILE_SCAN_CHUNK: usize = 128 * 1024;

static mut DOWNLOAD_LAST_PRINT: u32 = 0;
static mut APT_INDEX_READY: bool = false;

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
    anyos_std::println!("[{}]\t{}", level, action);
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
    cached_index: bool,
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

pub(crate) fn install_package(
    config: &LxeConfig,
    pkg: &str,
    rootfs: &str,
    depth: u8,
    progress: &mut InstallProgress,
) -> bool {
    let mut pending = Vec::new();
    install_package_inner(config, pkg, rootfs, depth, &mut pending, progress)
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
        if !refresh_apt_index(config, progress) {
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
    if !ensure_apt_index(config, progress) {
        return None;
    }
    resolve_from_index(config, packages, rootfs, progress)
}

/// Whether plans can be made without the network and without writing.
pub(crate) fn has_package_index(config: &LxeConfig) -> bool {
    let path = config.package_index_txt();
    file_size(&path) > 0
        && looks_like_plain_packages_index(&path)
        && plain_package_index_has_required_entries(config)
}

/// Reads the present index only. "apt plan" and "apt install" share this, so
/// they name the same packages.
pub(crate) fn resolve_from_index(
    config: &LxeConfig,
    packages: &[String],
    rootfs: &str,
    progress: &mut InstallProgress,
) -> Option<Vec<PackageInfo>> {
    progress.phase("apt", "Reading package lists");
    let index = fs::read_to_vec(&config.package_index_txt()).ok()
        .or_else(|| read_compressed_package_index(config))?;
    let lookup = PackageLookup::new(&config.apt_arch, &index);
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
    // Minimal roots lack Debian's Essential packages and the recommended
    // helper packages that supply GTK loaders and the Mesa GLX vendor.
    let uses = |name| plan_contains(&plan, name) || is_installed(config, name, rootfs);
    let mut support = Vec::new();
    if uses("libx11-6") {
        support.extend([
            "base-files",
            "libc-bin",
            "coreutils",
            "sed",
            "dash",
            "bash",
            "fontconfig",
            "fonts-dejavu-core",
        ]);
    }
    let gtk2 = uses("libgtk2.0-0");
    let gtk = gtk2 || uses("libgtk-3-0") || uses("libgtk-4-1");
    let qt = uses("libqt5gui5") || uses("libqt6gui6");
    if gtk || qt {
        support.push("adwaita-icon-theme");
    }
    // A session bus is needed for Qt applications that register their
    // main instance before showing a window. The user launcher already
    // starts one per display when the daemon is present.
    if qt && (uses("libqt5dbus5") || uses("libqt6dbus6")) {
        support.push("dbus-daemon");
    }
    if gtk {
        support.extend([
            "libgdk-pixbuf2.0-bin",
            "shared-mime-info",
            "librsvg2-common",
            "libglib2.0-bin",
            // Settings of the desktop that programs read without naming
            // this package, for example GNOME Text Editor.
            "gsettings-desktop-schemas",
        ]);
    }
    if gtk2 {
        support.push("gtk2-engines-pixbuf");
    }
    if uses("libgl1") || uses("libglx0") {
        support.extend(["libgl1-mesa-dri", "libglx-mesa0"]);
    }
    // Kdenlive reports these at every start if they are missing.
    if uses("kdenlive") {
        support.extend(["mediainfo", "frei0r-plugins"]);
    }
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
            if !download_verified_package(config, info, &url, &dest, progress) {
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
        if fs::stat(&deb_path, &mut [0u32; 7]) != 0 || !verify_package_file(info, &deb_path) {
            let url = alloc::format!("{}/{}", config.apt_base, info.filename);
            ensure_dir_recursive(&config.cache);
            if !download_verified_package(config, info, &url, &deb_path, progress) {
                return false;
            }
        } else {
            progress.phase("deb cache", &info.package);
        }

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
        if !install_deb(config, &deb_path, rootfs, Some(info), progress) {
            return false;
        }
        println!("Setting up {} ({}) ...", info.package, info.version);
    }
    report_progress("finish", 0, 0);
    true
}

fn install_package_inner(
    config: &LxeConfig,
    pkg: &str,
    rootfs: &str,
    depth: u8,
    pending: &mut Vec<String>,
    progress: &mut InstallProgress,
) -> bool {
    if depth > 32 {
        progress.finish();
        println!("lxe apt: dependency recursion too deep at '{}'", pkg);
        return false;
    }
    if is_installed(config, pkg, rootfs) {
        return true;
    }
    progress.phase("apt resolve", pkg);
    if !ensure_apt_index(config, progress) {
        return false;
    }

    let package_index_txt = config.package_index_txt();
    progress.phase("apt parse", pkg);
    let Some(info) = find_package_in_index(config, pkg) else {
        progress.finish();
        println!("lxe apt: package '{}' not found", pkg);
        if package_name_present(&package_index_txt, pkg) {
            println!(
                "lxe apt: package '{}' exists in raw index but could not be parsed",
                pkg
            );
        } else {
            println!(
                "lxe apt: package '{}' is absent from cached index ({} bytes)",
                pkg,
                file_size(&package_index_txt)
            );
        }
        return false;
    };
    if is_installed(config, &info.package, rootfs) {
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
        if !install_dependency_group(config, &dep_group, rootfs, depth + 1, pending, progress) {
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
        if !install_dependency_group(config, &dep_group, rootfs, depth + 1, pending, progress) {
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

    let deb_path = package_deb_path(config, &info);
    if fs::stat(&deb_path, &mut [0u32; 7]) != 0 || !verify_package_file(&info, &deb_path) {
        let url = alloc::format!("{}/{}", config.apt_base, info.filename);
        ensure_dir_recursive(&config.cache);
        if !download_verified_package(config, &info, &url, &deb_path, progress) {
            pending.pop();
            return false;
        }
    } else {
        progress.phase("deb cache", &info.package);
    }

    progress.phase("deb extract", &info.package);
    let ok = install_deb(config, &deb_path, rootfs, Some(&info), progress);
    pending.pop();
    ok
}

fn install_dependency_group(
    config: &LxeConfig,
    alternatives: &[String],
    rootfs: &str,
    depth: u8,
    pending: &mut Vec<String>,
    progress: &mut InstallProgress,
) -> bool {
    for dep in alternatives {
        if install_package_inner(config, dep, rootfs, depth, pending, progress) {
            return true;
        }
        if progress.space_error.is_some() {
            return false;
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
    let package_index_txt = config.package_index_txt();
    let wanted = preferred_package(pkg).unwrap_or(pkg);
    let Some(info) = lookup.find(wanted).and_then(|para| package_info_from_para_any(config, para)) else {
        progress.finish();
        println!("lxe apt: package '{}' not found", pkg);
        if package_name_present(&package_index_txt, pkg) {
            println!(
                "lxe apt: package '{}' exists in raw index but could not be parsed",
                pkg
            );
        } else {
            println!(
                "lxe apt: package '{}' is absent from cached index ({} bytes)",
                pkg,
                file_size(&package_index_txt)
            );
        }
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
        anyos_std::println!("[ERROR]\tlxe apt: {}", reason);
        self.space_error = Some(reason);
        true
    }

    // Only probe after I/O errors, before removing partial files frees space.
    fn write_blocked(&mut self, path: &str, remaining: usize) -> bool {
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
    ensure_dir_recursive(&config.cache);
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
            if let Some(job) = start_prefetch_job(config, info, next, 1) {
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
                if let Some(retry) = start_prefetch_job(config, job.info, job.slot, job.attempt) {
                    active.push(retry);
                } else {
                    failed = true;
                }
            } else {
                println!(
                    "lxe apt: parallel download failed for {} after {} attempts",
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

fn start_prefetch_job(config: &LxeConfig, info: PackageInfo, slot: usize, attempt: u8) -> Option<PrefetchJob> {
    let dest = package_deb_path(config, &info);
    // Keep the staging path independent of the Debian filename. The
    // native argv slot is only 255 bytes including wget's complete URL.
    let temp = alloc::format!("{}/.part-{}-{}", config.cache, process::getpid(), slot);
    let url = alloc::format!("{}/{}", config.apt_base, info.filename);
    let _ = fs::unlink(&temp);
    println!(
        "lxe apt: Get: {} {} [{}] (attempt {}/{})",
        info.package,
        info.version,
        format_bytes(info.size),
        attempt,
        config.download_attempts
    );
    let args = alloc::format!("wget -q -O {} {}", temp, url);
    if args.len() > 255 {
        println!("lxe apt: wget command exceeds 255 bytes for {}", info.package);
        return None;
    }
    let tid = process::spawn(&config.wget, &args);
    if tid == u32::MAX {
        println!("lxe apt: failed to start wget for {}", info.package);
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
        println!(
            "lxe apt: wget exited with status {} for {}",
            status, job.info.package
        );
        return false;
    }
    if file_size(&job.temp) == 0 {
        println!("lxe apt: empty download for {}", job.info.package);
        return false;
    }
    if !verify_package_file(&job.info, &job.temp) {
        return false;
    }
    if fs::rename(&job.temp, &job.dest) != 0 {
        println!(
            "lxe apt: cannot move downloaded package into cache: {}",
            job.dest
        );
        return false;
    }
    let ms = sys::uptime_ms().wrapping_sub(job.started_ms);
    println!(
        "lxe apt: cached {} ({} bytes in {} ms) from {}",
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
) -> bool {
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
            println!(
                "lxe apt: Get: {} {} [{}] (attempt {}/{})",
                info.package,
                info.version,
                format_bytes(info.size),
                attempt,
                config.download_attempts
            );
        }
        progress.finish();
        if !download_url(config, url, &temp, progress) {
            let _ = fs::unlink(&temp);
            if progress.space_error.is_some() {
                return false;
            }
            progress.finish();
            println!("lxe apt: download failed: {}", url);
            return false;
        }
        progress.phase("deb verify", &info.package);
        if verify_package_file(info, &temp) {
            if fs::rename(&temp, dest) == 0 {
                return true;
            }
            let _ = fs::unlink(&temp);
            println!("lxe apt: cannot publish archive {}", dest);
            progress.write_blocked(dest, 1);
            return false;
        }
        let _ = fs::unlink(&temp);
        if attempt < config.download_attempts {
            progress.finish();
            println!(
                "lxe apt: package verification failed for {}; retrying download",
                info.package
            );
        }
    }
    progress.finish();
    println!(
        "lxe apt: package verification failed for {} after {} attempts",
        info.package, config.download_attempts
    );
    false
}

fn dependency_pending(pkg: &str, pending: &[String]) -> bool {
    pending.iter().any(|p| p == pkg)
}

fn apt_index_ready() -> bool {
    unsafe { APT_INDEX_READY }
}

fn set_apt_index_ready() {
    unsafe {
        APT_INDEX_READY = true;
    }
}

fn clear_apt_index_ready() {
    unsafe {
        APT_INDEX_READY = false;
    }
}

fn ensure_apt_index(config: &LxeConfig, progress: &mut InstallProgress) -> bool {
    progress.cached_index = false;
    if apt_index_ready() {
        progress.phase("apt index", "using verified cache");
        if ensure_plain_package_index(config, progress, "ready cache") {
            progress.cached_index = true;
            return true;
        }
        clear_apt_index_ready();
        println!("lxe apt: cached package index is not materialized; refreshing");
    }

    progress.phase("apt index", "initializing libzip");
    if !libzip_client::init() {
        progress.finish();
        println!("lxe apt: libzip unavailable");
        return false;
    }
    ensure_dir_recursive(&config.cache);
    let packages_txt = config.package_index_txt();
    progress.phase("apt index", "checking cache");
    if file_size(&packages_txt) > 0 {
        println!(
            "lxe apt: cached package index: {} ({} bytes)",
            packages_txt,
            file_size(&packages_txt)
        );
        println!("lxe apt: cached package index: checking header");
        if looks_like_plain_packages_index(&packages_txt) {
            println!(
                "lxe apt: cached package index: checking {} required packages",
                config.index_required_packages.len()
            );
        }
        if looks_like_plain_packages_index(&packages_txt)
            && plain_package_index_has_required_entries(config)
        {
            set_apt_index_ready();
            progress.cached_index = true;
            println!("lxe apt: cached package index: ok");
            return true;
        }
        println!("lxe apt: cached package index is invalid; refreshing");
        let _ = fs::unlink(&packages_txt);
    }
    refresh_apt_index(config, progress)
}

fn refresh_apt_index(config: &LxeConfig, progress: &mut InstallProgress) -> bool {
    let packages_gz = config.package_index_gz();
    let dest = config.package_index_txt();
    // A failed refresh must not destroy an offline installation's list.
    let packages_txt = alloc::format!("{dest}.incoming");
    let url = config.package_index_url();

    for attempt in 1..=config.download_attempts {
        let _ = fs::unlink(&packages_gz);
        let _ = fs::unlink(&packages_txt);
        progress.phase(
            "apt index download",
            &alloc::format!("attempt {}/{}", attempt, config.download_attempts),
        );
        if progress.verbose() {
            println!(
                "lxe apt: fetching package index (attempt {}/{})",
                attempt, config.download_attempts
            );
        }
        progress.finish();
        if !download_url(config, &url, &packages_gz, progress) {
            if progress.space_error.is_some() {
                let _ = fs::unlink(&packages_txt);
                return false;
            }
            progress.finish();
            println!("lxe apt: failed to download {}", url);
            continue;
        }
        let downloaded = file_size(&packages_gz);
        progress.phase(
            "apt index validate",
            &alloc::format!("{} bytes downloaded", downloaded),
        );
        if downloaded == 0 {
            progress.finish();
            println!("lxe apt: downloaded package index is empty");
            continue;
        }
        if looks_like_plain_packages_index(&packages_gz) {
            progress.finish();
            println!(
                "lxe apt: package index arrived uncompressed ({} bytes)",
                downloaded
            );
            if !copy_file(&packages_gz, &packages_txt) {
                if progress.write_blocked(&packages_txt, downloaded as usize) {
                    let _ = fs::unlink(&packages_txt);
                    return false;
                }
                progress.finish();
                println!("lxe apt: cannot store uncompressed package index");
                continue;
            }
        } else {
            if !looks_like_gzip(&packages_gz) {
                progress.finish();
                print_index_download_diagnostic(&packages_gz, downloaded);
                continue;
            }
            progress.phase(
                "apt index decompress",
                &alloc::format!("{} bytes gzip", downloaded),
            );
            let Some(decompressed) = read_compressed_package_index(config) else {
                progress.finish();
                println!(
                    "lxe apt: failed to decompress package index (downloaded {} bytes)",
                    downloaded
                );
                print_gzip_diagnostic(&packages_gz, downloaded);
                continue;
            };
            if !write_bytes_atomic(&packages_txt, &decompressed) {
                if progress.write_blocked(&packages_txt, decompressed.len()) {
                    let _ = fs::unlink(&packages_txt);
                    return false;
                }
                progress.finish();
                println!("lxe apt: cannot store decompressed package index");
                continue;
            }
        }

        let unpacked = file_size(&packages_txt);
        progress.phase(
            "apt index verify",
            &alloc::format!("{} bytes unpacked", unpacked),
        );
        if unpacked == 0 {
            progress.finish();
            println!("lxe apt: decompressed package index is empty");
            continue;
        }
        if !looks_like_plain_packages_index(&packages_txt) {
            progress.finish();
            println!("lxe apt: decompressed package index is not a Packages file");
            continue;
        }
        if !missing_required_package_names(&packages_txt, &config.index_required_packages).is_empty() {
            progress.finish();
            println!("lxe apt: decompressed package index is missing bootstrap entries");
            continue;
        }
        if !replace_with_temp_file(&packages_txt, &dest) {
            println!("lxe apt: failed to publish verified package index");
            continue;
        }
        set_apt_index_ready();
        println!("lxe apt: package index ready ({} bytes)", unpacked);
        return true;
    }

    let _ = fs::unlink(&packages_txt);
    false
}

fn ensure_plain_package_index(
    config: &LxeConfig,
    progress: &mut InstallProgress,
    reason: &str,
) -> bool {
    let packages_txt = config.package_index_txt();
    if file_size(&packages_txt) > 0
        && looks_like_plain_packages_index(&packages_txt)
        && plain_package_index_has_required_entries(config)
    {
        return true;
    }

    progress.phase("apt index", "materializing Packages cache");
    let Some(index) = read_compressed_package_index(config) else {
        println!(
            "lxe apt: cannot materialize package index for {}; compressed cache missing",
            reason
        );
        return false;
    };
    if index.is_empty() || !looks_like_plain_packages_bytes(&index) {
        println!(
            "lxe apt: cannot materialize package index for {}; compressed cache is invalid",
            reason
        );
        return false;
    }
    if !package_index_bytes_has_required_entries(config, &index) {
        println!(
            "lxe apt: cannot materialize package index for {}; compressed cache lacks bootstrap entries",
            reason
        );
        return false;
    }
    if !write_bytes_atomic(&packages_txt, &index) {
        println!(
            "lxe apt: cannot materialize package index '{}'",
            packages_txt
        );
        return false;
    }
    if file_size(&packages_txt) != index.len().min(u32::MAX as usize) as u32 {
        println!(
            "lxe apt: materialized package index size mismatch: got {}, expected {}",
            file_size(&packages_txt),
            index.len()
        );
        return false;
    }
    println!(
        "lxe apt: materialized package index: {} ({} bytes)",
        packages_txt,
        index.len()
    );
    true
}

fn find_package_in_index(config: &LxeConfig, wanted: &str) -> Option<PackageInfo> {
    let wanted = preferred_package(wanted).unwrap_or(wanted);
    let packages_txt = config.package_index_txt();
    let mut file = match fs::File::open(&packages_txt) {
        Ok(file) => file,
        Err(_) => {
            println!("lxe apt: cannot open package index '{}'", packages_txt);
            return find_package_in_compressed_index(config, wanted);
        }
    };
    let mut chunk = [0u8; FILE_SCAN_CHUNK];
    let mut para = Vec::with_capacity(1024);
    let mut newline_run = 0usize;

    loop {
        let n = match file.read(&mut chunk) {
            Ok(n) => n,
            Err(_) => {
                println!("lxe apt: cannot read package index '{}'", packages_txt);
                return find_package_in_compressed_index(config, wanted);
            }
        };
        if n == 0 {
            break;
        }
        for &b in &chunk[..n] {
            para.push(b);
            if b == b'\n' {
                newline_run += 1;
                if newline_run >= 2 {
                    if let Some(info) = package_info_from_para(config, &para, wanted) {
                        return Some(info);
                    }
                    para.clear();
                    newline_run = 0;
                }
            } else if b != b'\r' {
                newline_run = 0;
            }
        }
    }

    let found = if !para.is_empty() {
        package_info_from_para(config, &para, wanted)
    } else {
        None
    };
    if found.is_some() {
        found
    } else {
        find_package_in_compressed_index(config, wanted)
    }
}

fn find_package_in_compressed_index(config: &LxeConfig, wanted: &str) -> Option<PackageInfo> {
    let Some(index) = read_compressed_package_index(config) else {
        return None;
    };
    let found = find_package_in_bytes(config, &index, wanted);
    if found.is_some() {
        println!(
            "lxe apt: resolved '{}' from compressed package index",
            wanted
        );
    }
    found
}

fn find_package_in_bytes(config: &LxeConfig, index: &[u8], wanted: &str) -> Option<PackageInfo> {
    let mut start = 0usize;
    let mut pos = 0usize;
    let mut newline_run = 0usize;

    while pos < index.len() {
        let b = index[pos];
        if b == b'\n' {
            newline_run += 1;
            if newline_run >= 2 {
                if let Some(info) = package_info_from_para(config, &index[start..=pos], wanted) {
                    return Some(info);
                }
                start = pos + 1;
                newline_run = 0;
            }
        } else if b != b'\r' {
            newline_run = 0;
        }
        pos += 1;
    }

    if start < index.len() {
        package_info_from_para(config, &index[start..], wanted)
    } else {
        None
    }
}

fn package_info_from_para(config: &LxeConfig, para: &[u8], wanted: &str) -> Option<PackageInfo> {
    let package = field_value(para, b"Package")?;
    let exact = package == wanted;
    if !exact && !provides_package_bytes(para, wanted) {
        return None;
    }
    let arch = field_value(para, b"Architecture").unwrap_or_default();
    if arch != config.apt_arch && arch != "all" {
        return None;
    }
    Some(PackageInfo {
        package,
        version: field_value(para, b"Version").unwrap_or_else(|| String::from("unknown")),
        filename: field_value(para, b"Filename")?,
        installed_bytes: field_value(para, b"Installed-Size")
            .as_deref().and_then(crate::model::installed_bytes),
        size: field_value(para, b"Size")
            .and_then(|s| parse_decimal(&s))
            .unwrap_or(0),
        md5: field_value(para, b"MD5sum").unwrap_or_default(),
        depends: field_value(para, b"Depends").unwrap_or_default(),
        pre_depends: field_value(para, b"Pre-Depends").unwrap_or_default(),
    })
}

fn package_info_from_para_any(config: &LxeConfig, para: &[u8]) -> Option<PackageInfo> {
    let package = field_value(para, b"Package")?;
    let arch = field_value(para, b"Architecture").unwrap_or_default();
    if arch != config.apt_arch && arch != "all" {
        return None;
    }
    Some(PackageInfo {
        package,
        version: field_value(para, b"Version").unwrap_or_else(|| String::from("unknown")),
        filename: field_value(para, b"Filename")?,
        installed_bytes: field_value(para, b"Installed-Size")
            .as_deref().and_then(crate::model::installed_bytes),
        size: field_value(para, b"Size")
            .and_then(|s| parse_decimal(&s))
            .unwrap_or(0),
        md5: field_value(para, b"MD5sum").unwrap_or_default(),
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

fn provides_package_bytes(para: &[u8], wanted: &str) -> bool {
    let provides = field_value(para, b"Provides").unwrap_or_default();
    for provided in parse_depends(&provides) {
        if provided.iter().any(|name| name == wanted) {
            return true;
        }
    }
    false
}

fn field_value(para: &[u8], key: &[u8]) -> Option<String> {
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

fn parse_depends(raw: &str) -> Vec<Vec<String>> {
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
fn read_package(path: &str) -> Option<Vec<u8>> {
    let mut input = fs::File::open(path).ok()?;
    let size = input.metadata().ok()?[1] as usize;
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
        staged.push((path, pending, mode, file.uid as u16, file.gid as u16));
        Some(())
    })?;
    if files == 0 {
        return None;
    }
    let mut manifest = String::new();
    let entries = staged.len() as u32;
    progress.package_total = entries + links.len() as u32;
    let mut written = 0;
    for (i, (path, pending, mode, uid, gid)) in staged.into_iter().enumerate() {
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

pub(crate) fn install_deb(
    config: &LxeConfig,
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
    let data = match read_package(path) {
        Some(d) => d,
        None => {
            progress.finish();
            println!("lxe pkg: cannot read '{}'", path);
            return false;
        }
    };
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
    // Links are handled separately below, including Debian's common
    // case-only symlink aliases.
    let variants = mount_list().map(|mounts| {
        crate::model::case_variants(&mounts, rootfs, reader.entry_count() as u32, |i| {
            let entry = &reader.entries[i as usize];
            if entry.is_dir || !matches!(entry.typeflag, 0 | b'0' | b'7') {
                return None;
            }
            sanitize_tar_path(&entry.name)
        })
    }).unwrap_or_default();
    let mut names = crate::case_names::CaseNames::load(rootfs);
    let on_disk = |rel: &str| path_exists_no_follow(&alloc::format!("{rootfs}/{rel}"));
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
        let stored = names.place(&rel, variants.contains(&i), on_disk);
        if !names.save(rootfs) {
            progress.finish();
            println!("lxe pkg: cannot record the name of {}", rel);
            return false;
        }
        let dest = alloc::format!("{}/{}", rootfs, stored);
        let typeflag = entry.typeflag;
        if entry.is_dir || typeflag == b'5' {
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
    for link in &links {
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

/// What LXE takes from the postinst of a package, which it does not run.
fn configure(deb: &[u8], rootfs: &str) {
    let tar = ar_entry(deb, "control.tar.xz").and_then(libzip_client::unxz)
        .or_else(|| ar_entry(deb, "control.tar.gz").map(|data| data.to_vec()));
    let Some(control) = tar.and_then(|tar| crate::deb_tar::parse(tar, 0)) else { return };
    let script = control.entries.iter().position(|e| e.name.trim_start_matches("./") == "postinst")
        .and_then(|i| control.entry_data(i));
    if let Some(script) = script.and_then(|data| core::str::from_utf8(data).ok()) {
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
        mark_installed(config, info, rootfs, files, manifest);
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
    tee_ok && ls_ok && cat_ok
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

pub(crate) fn mark_installed(
    config: &LxeConfig,
    info: &PackageInfo,
    rootfs: &str,
    files: u32,
    manifest: &str,
) {
    let db_dir = installed_db_dir(config, rootfs);
    ensure_dir(&db_dir);
    let path = installed_package_path(config, &info.package, rootfs);
    let body = alloc::format!(
        "Package: {}\nVersion: {}\nRootFS: {}\nFilename: {}\nDepends: {}\nPre-Depends: {}\nFiles: {}\n{}",
        info.package,
        info.version,
        rootfs,
        info.filename,
        info.depends,
        info.pre_depends,
        files,
        manifest
    );
    let _ = write_bytes_atomic(&path, body.as_bytes());
    update_dpkg_status_from_marker(config, rootfs, &body);
    write_dpkg_info_list(rootfs, &body);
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
    for paragraph in existing.split("\n\n") {
        if paragraph.trim().is_empty() {
            continue;
        }
        if marker_field(paragraph, "Package") == Some(package) {
            continue;
        }
        next.push_str(paragraph.trim_end());
        next.push_str("\n\n");
    }
    next.push_str(&record);
    next.push('\n');
    let _ = write_bytes_atomic(&status_path, next.as_bytes());
}

fn dpkg_status_record_from_marker(
    config: &LxeConfig,
    rootfs: &str,
    marker: &str,
) -> Option<String> {
    let package = marker_field(marker, "Package")?;
    let version = marker_field(marker, "Version")?;
    let filename = marker_field(marker, "Filename").unwrap_or("");
    let arch = package_arch_from_filename(filename, &config.apt_arch);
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
    record.push_str(&arch);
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
    let _ = write_bytes_atomic(&list_path, list.as_bytes());
}

fn marker_field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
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

fn dpkg_status_record_is_lxe(paragraph: &str) -> bool {
    paragraph.contains("Maintainer: LXE Bootstrap")
        || paragraph.contains("Description: LXE bootstrapped Debian package")
}

fn package_arch_from_filename(filename: &str, default_arch: &str) -> String {
    let basename = filename.rsplit('/').next().unwrap_or(filename);
    let stem = basename.strip_suffix(".deb").unwrap_or(basename);
    if let Some((_, arch)) = stem.rsplit_once('_') {
        if !arch.is_empty() {
            return String::from(arch);
        }
    }
    String::from(default_arch)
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

fn installed_payload_path_exists(rootfs: &str, rel: &str) -> bool {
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

fn installed_db_dir(config: &LxeConfig, rootfs: &str) -> String {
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

fn verify_package_file(info: &PackageInfo, path: &str) -> bool {
    let actual_size = file_size(path) as usize;
    if info.size > 0 && actual_size != info.size {
        println!(
            "lxe apt: invalid package size for {}: got {}, expected {}",
            info.package, actual_size, info.size
        );
        return false;
    }

    let data = match read_package(path) {
        Some(data) => data,
        None => {
            println!("lxe apt: cannot read downloaded package '{}'", path);
            return false;
        }
    };
    if !looks_like_deb_bytes(&data) {
        println!("lxe apt: downloaded file is not a Debian archive: {}", path);
        return false;
    }

    if !info.md5.is_empty() {
        let actual = crypto::md5_hex(&data);
        let actual = core::str::from_utf8(&actual).unwrap_or("");
        if actual != info.md5 {
            println!(
                "lxe apt: checksum mismatch for {}: got {}, expected {}",
                info.package, actual, info.md5
            );
            return false;
        }
    }
    true
}

fn looks_like_gzip(path: &str) -> bool {
    let prefix = read_prefix(path);
    prefix[0] == 0x1f && prefix[1] == 0x8b && prefix[2] == 0x08
}

fn looks_like_plain_packages_index(path: &str) -> bool {
    let prefix = read_prefix(path);
    looks_like_plain_packages_bytes(&prefix)
}

fn looks_like_plain_packages_bytes(data: &[u8]) -> bool {
    data.starts_with(b"Package:")
}

fn looks_like_deb_bytes(data: &[u8]) -> bool {
    data.starts_with(b"!<arch>\n")
}

fn read_prefix(path: &str) -> [u8; 16] {
    let mut prefix = [0u8; 16];
    if let Ok(mut file) = fs::File::open(path) {
        let _ = file.read(&mut prefix);
    }
    prefix
}

fn print_index_download_diagnostic(path: &str, size: u32) {
    let prefix = read_prefix(path);
    println!(
        "lxe apt: downloaded package index is not gzip ({} bytes, first bytes {:02x} {:02x} {:02x} {:02x})",
        size, prefix[0], prefix[1], prefix[2], prefix[3]
    );
    if prefix[0] == b'<' {
        println!("lxe apt: response looks like HTML; archive server returned an error page");
    }
}

fn print_gzip_diagnostic(path: &str, size: u32) {
    let prefix = read_prefix(path);
    println!(
        "lxe apt: gzip header: {:02x} {:02x} method={:02x} flags={:02x}",
        prefix[0], prefix[1], prefix[2], prefix[3]
    );
    match compressed_file_crc32(path) {
        Some(crc) => println!("lxe apt: gzip file crc32=0x{:08x}", crc),
        None => println!("lxe apt: cannot compute gzip file crc32"),
    }
    match read_gzip_trailer(path, size) {
        Some((crc, isize)) => println!(
            "lxe apt: gzip trailer: crc32=0x{:08x} isize={} bytes",
            crc, isize
        ),
        None => println!("lxe apt: cannot read gzip trailer"),
    }
}

fn read_gzip_trailer(path: &str, size: u32) -> Option<(u32, u32)> {
    if size < 8 || size > i32::MAX as u32 {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    if fs::lseek(file.fd(), (size - 8) as i32, fs::SEEK_SET) == u32::MAX {
        return None;
    }
    let mut trailer = [0u8; 8];
    if file.read(&mut trailer).ok()? != trailer.len() {
        return None;
    }
    let crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
    let isize = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
    Some((crc, isize))
}

fn compressed_file_crc32(path: &str) -> Option<u32> {
    let mut file = fs::File::open(path).ok()?;
    let mut crc = 0xffff_ffffu32;
    let mut buf = [0u8; FILE_SCAN_CHUNK];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        for &byte in &buf[..n] {
            crc ^= byte as u32;
            for _ in 0..8 {
                let mask = 0u32.wrapping_sub(crc & 1);
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
    }
    Some(!crc)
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
    for attempt in 1..=config.download_attempts {
        let _ = fs::unlink(dest);
        reset_download_progress();
        let started = sys::uptime_ms();
        println!(
            "lxe download: libhttp GET attempt {}/{} -> {}",
            attempt, config.download_attempts, dest
        );
        println!("lxe download: url {}", url);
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
    println!(
        "lxe download: failed after {} attempts: {}",
        config.download_attempts, last_error
    );
    false
}

fn download_url_with_wget(
    config: &LxeConfig,
    url: &str,
    dest: &str,
    progress: &mut InstallProgress,
) -> bool {
    let mut last_error = String::new();
    let mut permanent_http_error = false;
    for attempt in 1..=config.download_attempts {
        let _ = fs::unlink(dest);
        let args = alloc::format!("wget -q -O {} {}", dest, url);
        if args.len() > 255 {
            println!("lxe download: wget command exceeds 255 bytes");
            return false;
        }
        let started = sys::uptime_ms();
        println!(
            "lxe download: wget attempt {}/{} -> {}",
            attempt, config.download_attempts, dest
        );
        println!("lxe download: url {}", url);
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
    println!(
        "lxe download: failed after {} attempts: {}",
        config.download_attempts, last_error
    );
    if permanent_http_error {
        return false;
    }
    println!("lxe download: falling back to libhttp");
    download_url_with_libhttp(config, url, dest, progress)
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

fn plain_package_index_has_required_entries(config: &LxeConfig) -> bool {
    missing_required_package_names(&config.package_index_txt(), &config.index_required_packages)
        .is_empty()
}

fn package_index_bytes_has_required_entries(config: &LxeConfig, index: &[u8]) -> bool {
    for pkg in &config.index_required_packages {
        if find_package_in_bytes(config, index, pkg)
            .map(|info| info.package == *pkg)
            .unwrap_or(false)
        {
            continue;
        }
        println!("lxe apt: package index missing '{}'", pkg);
        return false;
    }
    true
}

fn missing_required_package_names(path: &str, required: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for _ in required {
        found.push(false);
    }

    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return clone_package_names(required),
    };
    let mut chunk = [0u8; FILE_SCAN_CHUNK];
    let mut para = Vec::with_capacity(1024);
    let mut newline_run = 0usize;

    loop {
        let n = match file.read(&mut chunk) {
            Ok(n) => n,
            Err(_) => return clone_package_names(required),
        };
        if n == 0 {
            break;
        }
        for &b in &chunk[..n] {
            para.push(b);
            if b == b'\n' {
                newline_run += 1;
                if newline_run >= 2 {
                    mark_required_package(&para, required, &mut found);
                    para.clear();
                    newline_run = 0;
                }
            } else if b != b'\r' {
                newline_run = 0;
            }
        }
    }
    if !para.is_empty() {
        mark_required_package(&para, required, &mut found);
    }

    let mut missing = Vec::new();
    for (idx, pkg) in required.iter().enumerate() {
        if !found.get(idx).copied().unwrap_or(false) {
            missing.push(pkg.clone());
        }
    }
    missing
}

fn clone_package_names(packages: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for pkg in packages {
        out.push(pkg.clone());
    }
    out
}

fn mark_required_package(para: &[u8], required: &[String], found: &mut [bool]) {
    let Some(package) = field_value(para, b"Package") else {
        return;
    };
    for (idx, wanted) in required.iter().enumerate() {
        if !found.get(idx).copied().unwrap_or(false) && &package == wanted {
            if let Some(slot) = found.get_mut(idx) {
                *slot = true;
            }
            return;
        }
    }
}

fn read_compressed_package_index(config: &LxeConfig) -> Option<Vec<u8>> {
    let packages_gz = config.package_index_gz();
    let gz = match fs::read_to_vec(&packages_gz) {
        Ok(data) => data,
        Err(_) => return None,
    };
    libzip_client::gunzip(&gz)
}

fn package_name_present(path: &str, package: &str) -> bool {
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    let mut pattern = Vec::new();
    pattern.extend_from_slice(b"\nPackage: ");
    pattern.extend_from_slice(package.as_bytes());
    pattern.push(b'\n');
    let mut at_start = Vec::new();
    at_start.extend_from_slice(b"Package: ");
    at_start.extend_from_slice(package.as_bytes());
    at_start.push(b'\n');

    let mut buf = [0u8; FILE_SCAN_CHUNK];
    let mut window = Vec::new();
    let keep = pattern.len().max(at_start.len()).saturating_sub(1);
    let mut first = true;
    loop {
        let n = match file.read(&mut buf) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if n == 0 {
            return false;
        }
        window.extend_from_slice(&buf[..n]);
        if first && window.starts_with(&at_start) {
            return true;
        }
        first = false;
        if contains_bytes(&window, &pattern) {
            return true;
        }
        if window.len() > keep {
            let drop = window.len() - keep;
            let mut next = Vec::with_capacity(keep);
            next.extend_from_slice(&window[drop..]);
            window = next;
        }
    }
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.len() < needle.len() {
        return false;
    }
    let end = haystack.len() - needle.len();
    for idx in 0..=end {
        if &haystack[idx..idx + needle.len()] == needle {
            return true;
        }
    }
    false
}
