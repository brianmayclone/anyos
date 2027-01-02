//! Package data layer — reads apkg index/installed JSON, provides version
//! comparison and CLI wrappers for install/remove/upgrade.

use alloc::vec::Vec;
use alloc::{format, string::String};
use anyos_std::fs;
use anyos_std::json::Value;

// ─── Paths (mirror bin/apkg/src/config.rs) ─────────────────────────

const INSTALLED_PATH: &str = "/System/etc/apkg/installed.json";
const CACHE_DIR: &str = "/System/etc/apkg/cache";

// ─── Data Structures ───────────────────────────────────────────────

/// A package from the repository index.
#[derive(Clone)]
pub struct PackageInfo {
    pub android: Option<crate::android::Android>,
    pub linux: Option<crate::catalog::Entry>,
    pub mac: Option<crate::mac::Mac>,
    /// A WXE shortcut or a Windows catalog product.
    pub windows: Option<crate::catalog::WindowsSource>,
    pub product: Option<alloc::boxed::Box<libmsstore::Product>>,
    pub present: bool,
    /// Linux only: the store knows another version than the installed one.
    pub outdated: bool,
    pub bundle: Option<String>,
    pub name: String,
    pub version: String,
    pub description: String,
    pub category: String,
    pub pkg_type: String,
    pub size: u64,
    pub size_installed: u64,
    pub depends: Vec<String>,
    pub filename: String,
}

impl PackageInfo {
    pub fn linux(app: crate::catalog::Entry, present: bool) -> Self {
        Self {
            name: app.name.clone(),
            version: String::from("LXE"),
            description: anyos_std::i18n::t(&app.description).into(),
            category: app.category.clone(),
            pkg_type: String::from("LXE"),
            size: 0,
            size_installed: 0,
            depends: Vec::new(),
            filename: String::new(),
            android: None,
            linux: Some(app),
            mac: None,
            windows: None,
            product: None,
            present,
            outdated: false,
            bundle: None,
        }
    }
}

impl PackageInfo {
    /// The name people see. Programs of anyOS have one in each language.
    pub fn title(&self) -> &str {
        if self.name == "surf" {
            "Surf"
        } else if self.linux.is_none() && self.android.is_none() && self.mac.is_none() && self.windows.is_none() && self.bundle.is_some() {
            anyos_std::i18n::t(&self.name)
        } else {
            &self.name
        }
    }

    /// Order in lists, letters with marks beside their plain ones.
    pub fn sort_key(&self) -> String {
        self.title()
            .chars()
            .flat_map(char::to_lowercase)
            .map(|c| match c {
                'à' | 'á' | 'â' | 'ä' => 'a',
                'è' | 'é' | 'ê' | 'ë' => 'e',
                'ì' | 'í' | 'î' | 'ï' => 'i',
                'ò' | 'ó' | 'ô' | 'ö' => 'o',
                'ù' | 'ú' | 'û' | 'ü' => 'u',
                c => c,
            })
            .collect()
    }
}

pub use crate::native::InstalledEntry;

impl PackageInfo {
    pub fn managed<'a>(&self, installed: &'a [InstalledEntry]) -> Option<&'a InstalledEntry> {
        if self.linux.is_some() || self.windows.is_some() || self.mac.is_some() || self.android.is_some() {
            return None;
        }
        let name = match &self.bundle {
            Some(path) => crate::native::owner(installed, path)?,
            None => &self.name,
        };
        installed.iter().find(|row| row.name == name && row.name == self.name)
    }
}

/// Installation status of a package.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PkgStatus {
    /// Not installed — action: "Get".
    Available,
    /// Installed and up-to-date — action: "Installed".
    Installed,
    /// Installed but a newer version exists — action: "Update".
    Updatable,
}

// ─── Index Loading ─────────────────────────────────────────────────

/// Load available packages from the cached repository index.
pub fn load_index() -> Vec<PackageInfo> {
    let content = match libinstall::repository::read() {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let val = match Value::parse(&content) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let packages_arr = match val["packages"].as_array() {
        Some(a) => a,
        None => return Vec::new(),
    };

    let mut out = Vec::with_capacity(packages_arr.len());
    for pkg in packages_arr {
        let name: String = pkg["name"].as_str().unwrap_or("").into();
        if name.is_empty() {
            continue;
        }
        // The name of the download stays in the folder for downloads.
        if pkg["filename"].as_str().is_some_and(|f| f.contains(['/', '\\'])) {
            continue;
        }
        let version = crate::native::version(pkg["version"].as_str());
        let description: String = pkg["description"].as_str().unwrap_or("").into();
        let category: String = pkg["category"].as_str().unwrap_or("misc").into();
        let pkg_type: String = pkg["type"].as_str().unwrap_or("bin").into();
        let size = pkg["size"].as_u64().unwrap_or(0);
        let size_installed = pkg["size_installed"].as_u64().unwrap_or(0);
        let depends = parse_string_array(&pkg["depends"]);
        let filename: String = pkg["filename"].as_str().unwrap_or("").into();

        out.push(PackageInfo {
            android: None,
            linux: None,
            mac: None,
            windows: None,
            product: None,
            present: false,
            outdated: false,
            bundle: None,
            name,
            version,
            description,
            category,
            pkg_type,
            size,
            size_installed,
            depends,
            filename,
        });
    }
    out
}

/// Load installed packages from the database.
pub fn load_installed() -> Vec<InstalledEntry> {
    let content = match fs::read_to_string(INSTALLED_PATH) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let val = match Value::parse(&content) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let pkgs_obj = match val["packages"].as_object() {
        Some(o) => o,
        None => return Vec::new(),
    };

    let mut out = Vec::new();
    for (name, pkg_val) in pkgs_obj.iter() {
        let version = crate::native::version(pkg_val["version"].as_str());
        let bundles = parse_string_array(&pkg_val["files"]).iter().filter_map(|file| {
            let path = file.strip_suffix("/Info.conf")?.trim_start_matches('/');
            (path.starts_with("Applications/") && path.ends_with(".app")).then(|| format!("/{path}"))
        }).collect();
        out.push(InstalledEntry {
            name: String::from(name),
            version,
            bundles,
        });
    }
    out
}

// ─── Status & Version Comparison ───────────────────────────────────

/// Determine installation status of a package.
pub fn get_status(pkg: &PackageInfo, installed: &[InstalledEntry]) -> PkgStatus {
    if pkg.windows.is_some() || pkg.android.is_some() || pkg.linux.is_some() || pkg.mac.is_some() || pkg.bundle.is_some() && pkg.managed(installed).is_none()
    {
        return if pkg.present && (pkg.outdated || pkg.android.as_ref().is_some_and(|app| app.update)) {
            PkgStatus::Updatable
        } else if pkg.present {
            PkgStatus::Installed
        } else {
            PkgStatus::Available
        };
    }
    match pkg.managed(installed) {
        None => PkgStatus::Available,
        Some(inst) => {
            if version_less_than(&inst.version, &pkg.version) {
                PkgStatus::Updatable
            } else {
                PkgStatus::Installed
            }
        }
    }
}

/// Simple semantic version comparison: returns true if `a < b`.
fn version_less_than(a: &str, b: &str) -> bool {
    let pa = parse_version(a);
    let pb = parse_version(b);
    pa < pb
}

/// Parse "MAJOR.MINOR.PATCH" into a tuple for comparison.
fn parse_version(s: &str) -> (u32, u32, u32) {
    let mut parts = s.split('.');
    let major = parts.next().and_then(parse_u32).unwrap_or(0);
    let minor = parts.next().and_then(parse_u32).unwrap_or(0);
    let patch = parts.next().and_then(parse_u32).unwrap_or(0);
    (major, minor, patch)
}

fn parse_u32(s: &str) -> Option<u32> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut n: u32 = 0;
    for &b in s.as_bytes() {
        if !b.is_ascii_digit() {
            return None;
        }
        n = n.checked_mul(10)?.checked_add((b - b'0') as u32)?;
    }
    Some(n)
}

fn parse_string_array(val: &Value) -> Vec<String> {
    match val.as_array() {
        Some(arr) => arr
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect(),
        None => Vec::new(),
    }
}

// ─── CLI Wrappers ──────────────────────────────────────────────────

/// Install a package via the apkg CLI. Returns the exit code.
pub fn install_package(name: &str) -> u32 {
    run_apkg(&alloc::format!("install {} -y", name))
}

/// Remove a package via the apkg CLI. Returns the exit code.
pub fn remove_package(name: &str) -> u32 {
    run_apkg(&alloc::format!("remove {} -y", name))
}

/// Upgrade a package via the apkg CLI. Returns the exit code.
pub fn upgrade_package(name: &str) -> u32 {
    run_apkg(&alloc::format!("upgrade {} -y", name))
}

/// Spawn apkg with the given arguments, wait for completion, return exit code.
fn run_apkg(args: &str) -> u32 {
    let command = alloc::format!("apkg {args}");
    if command.len() > 255 {
        return 1;
    }
    let pid = anyos_std::process::spawn("/System/bin/apkg", &command);
    if pid == u32::MAX {
        return 1;
    }
    anyos_std::process::waitpid(pid)
}

// ─── Download with Progress ────────────────────────────────────────

/// Download a package to apkg's cache directory with progress reporting.
/// The `callback` is called with `(received, total, userdata)` per chunk.
/// Returns true if the file was downloaded (or already cached).
pub fn download_package(
    pkg: &PackageInfo,
    callback: libhttp_client::ProgressCallback,
    userdata: u64,
) -> bool {
    if pkg.filename.is_empty() {
        return false;
    }

    let cache_path = alloc::format!("{}/{}", CACHE_DIR, pkg.filename);

    // Skip if already cached
    let mut stat_buf = [0u32; 7];
    if fs::stat(&cache_path, &mut stat_buf) == 0 {
        return true;
    }

    // Ensure cache directory exists
    fs::mkdir(CACHE_DIR);

    // Read mirrors
    let Ok(mirrors) = libinstall::mirrors::sources() else { return false };

    let arch = libinstall::repository::ARCH;
    for mirror in &mirrors {
        let base = mirror.trim_end_matches('/');
        let url = alloc::format!("{}/packages/{}/{}", base, arch, pkg.filename);
        if libhttp_client::download_progress(&url, &cache_path, callback, userdata) {
            return true;
        }
    }
    false
}

// ─── Utilities ─────────────────────────────────────────────────────

/// Format a byte size for display (e.g. "1.2 MB", "340 KB").
pub fn format_size(bytes: u64) -> String {
    anyos_std::i18n::size(bytes)
}

fn bundle_info(path: &str) -> Option<String> {
    let conf = format!("{path}/Info.conf");
    let mut st = [0; 7];
    if fs::lstat(&conf, &mut st) != 0 || st[0] != 0 || st[1] > 8192 || st[2] & 1 != 0 {
        return None;
    }
    fs::read_to_string(&conf).ok()
}

fn bundle_name<'a>(info: &'a str, path: &'a str) -> &'a str {
    info.lines()
        .find_map(|line| line.strip_prefix("name="))
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| {
            let leaf = path.rsplit('/').next().unwrap_or(path);
            leaf.strip_suffix(".app").unwrap_or(leaf)
        })
}

fn shortcut(info: &str) -> Option<(&str, &str)> {
    let field = |key| info.lines().find_map(|line| line.strip_prefix(key)).map(str::trim);
    Some((field("id=")?, field("wxe_link=")?))
}

pub enum ShortcutChange {
    Unchanged,
    Version,
    Reload,
}

impl PackageInfo {
    /// Menu sync may update the same launcher or reuse its bundle for a
    /// different app. Catalog products use their installation receipts.
    pub fn refresh_shortcut(&mut self) -> ShortcutChange {
        use ShortcutChange::*;
        if self.product.is_some() || !self.present {
            return Unchanged;
        }
        let (Some(source), Some(path)) = (&self.windows, &self.bundle) else { return Unchanged };
        let Some(link) = source.link.as_deref() else { return Unchanged };
        // Discovery skips unreadable metadata. Do not retain actions from
        // a previous launcher when its identity can no longer be checked.
        let Some(info) = bundle_info(path) else { return Reload };
        if shortcut(&info) != Some((source.id.as_str(), link))
            || bundle_name(&info, path) != self.name
        {
            return Reload;
        }
        let Some(version) = libopen::launcher::refreshed_version(&source.id, &info) else { return Unchanged };
        if version == self.version {
            return Unchanged;
        }
        self.version = version;
        Version
    }
}

/// Resolve icon paths late. A user can move bundles into personal subfolders.
pub fn discover(
    entries: &mut Vec<PackageInfo>,
    bundles: &mut alloc::collections::BTreeMap<String, String>,
    installed: &[InstalledEntry],
    root: &str,
    depth: usize,
) {
    let Ok(files) = fs::read_dir(root) else {
        return;
    };
    for file in files {
        if !file.is_dir()
            || file.is_symlink
            || file.name.starts_with('.')
            || file.name.contains('/')
        {
            continue;
        }
        let path = format!("{root}/{}", file.name);
        if path.len() > 230 {
            continue;
        }
        if !file.name.ends_with(".app") {
            if depth < 6 {
                discover(entries, bundles, installed, &path, depth + 1);
            }
            continue;
        }
        let Some(text) = bundle_info(&path) else { continue };
        let prop = |prefix: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(prefix))
                .map(str::trim)
        };
        let name = bundle_name(&text, &file.name);
        if let Some(id) = prop("lxe_desktop=").and_then(|s| s.strip_suffix(".desktop")) {
            let mut st = [0; 7];
            // Match on the published desktop ID. Display names can collide
            // across packages, languages and native applications.
            if prop("exec=") == Some("Launch")
                && !id.is_empty()
                && fs::lstat(&format!("{path}/Launch"), &mut st) == 0
                && st[0] == 0
                && st[1] > 0
                && st[2] & 1 == 0
            {
                bundles.insert(id.into(), path);
            }
            continue;
        }
        if let Some(id) = prop("mxe_id=") {
            crate::mac::installed(entries, id, name, prop("version=").unwrap_or(""), path);
            continue;
        }
        let windows = shortcut(&text).map(|(id, link)| crate::catalog::WindowsSource {
            id: id.into(),
            link: Some(link.into()),
        });
        let description = anyos_std::i18n::t(prop("description=").unwrap_or(""));
        let package = crate::native::owner(installed, &path).or_else(|| {
            crate::native::shipped(prop("id="), &path).filter(|id| !installed.iter().any(|p| p.name == *id))
        });
        if let Some(pkg) = entries
            .iter_mut()
            .find(|e| windows.is_none() && e.windows.is_none() && e.bundle.is_none() && e.linux.is_none() && e.mac.is_none() && Some(e.name.as_str()) == package)
        {
            if !description.is_empty() { pkg.description = description.into(); }
            pkg.bundle = Some(path);
            pkg.present = true;
            continue;
        }
        let launcher = windows
            .as_ref()
            .is_some_and(|source| libopen::launcher::windows_launcher(&source.id, &text));
        let version = libopen::launcher::launcher_version(
            launcher,
            &text,
            prop("version=").unwrap_or("").into(),
        );
        let category = prop("category=")
            .unwrap_or("Utilities")
            .to_ascii_lowercase();
        let kind = match category.as_str() {
            "utilities" | "utility" => "utils",
            "productivity" => "office",
            "development" => "dev",
            "entertainment" => "media",
            other => other,
        };
        entries.push(PackageInfo {
            name: name.into(),
            version,
            category: kind.into(),
            description: description.into(),
            pkg_type: "anyOS".into(),
            size: 0,
            size_installed: 0,
            depends: Vec::new(),
            filename: String::new(),
            android: None,
            linux: None,
            mac: None,
            windows,
            product: None,
            present: true,
            outdated: false,
            bundle: Some(path),
        });
    }
}
