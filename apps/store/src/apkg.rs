//! Package data layer — reads apkg index/installed JSON, provides version
//! comparison and CLI wrappers for install/remove/upgrade.

use alloc::vec::Vec;
use alloc::{format, string::String};
use anyos_std::fs;
use anyos_std::json::Value;

// ─── Paths (mirror bin/apkg/src/config.rs) ─────────────────────────

const INDEX_PATH: &str = "/System/etc/apkg/index.json";
const INSTALLED_PATH: &str = "/System/etc/apkg/installed.json";
const MIRRORS_PATH: &str = "/System/etc/apkg/mirrors.conf";
const CACHE_DIR: &str = "/System/etc/apkg/cache";

// ─── Data Structures ───────────────────────────────────────────────

/// A package from the repository index.
#[derive(Clone)]
pub struct PackageInfo {
    pub linux: Option<crate::catalog::Entry>,
    pub present: bool,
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
            linux: Some(app),
            present,
            bundle: None,
        }
    }
}

/// An installed package record.
#[derive(Clone)]
pub struct InstalledEntry {
    pub name: String,
    pub version: String,
    pub pkg_type: String,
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
    let content = match fs::read_to_string(INDEX_PATH) {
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
        let version: String = pkg["version"].as_str().unwrap_or("0.0.0").into();
        let description: String = pkg["description"].as_str().unwrap_or("").into();
        let category: String = pkg["category"].as_str().unwrap_or("misc").into();
        let pkg_type: String = pkg["type"].as_str().unwrap_or("bin").into();
        let size = pkg["size"].as_u64().unwrap_or(0);
        let size_installed = pkg["size_installed"].as_u64().unwrap_or(0);
        let depends = parse_string_array(&pkg["depends"]);
        let filename: String = pkg["filename"].as_str().unwrap_or("").into();

        out.push(PackageInfo {
            linux: None,
            present: false,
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
        let version: String = pkg_val["version"].as_str().unwrap_or("0.0.0").into();
        let pkg_type: String = pkg_val["type"].as_str().unwrap_or("bin").into();
        out.push(InstalledEntry {
            name: String::from(name),
            version,
            pkg_type,
        });
    }
    out
}

// ─── Status & Version Comparison ───────────────────────────────────

/// Determine installation status of a package.
pub fn get_status(pkg: &PackageInfo, installed: &[InstalledEntry]) -> PkgStatus {
    if pkg.linux.is_some() || pkg.bundle.is_some() && !installed.iter().any(|i| i.name == pkg.name)
    {
        return if pkg.present {
            PkgStatus::Installed
        } else {
            PkgStatus::Available
        };
    }
    match installed.iter().find(|i| i.name == pkg.name) {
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
    let mirrors = read_mirrors();
    if mirrors.is_empty() {
        return false;
    }

    let arch = "x86_64";
    for mirror in &mirrors {
        let base = mirror.trim_end_matches('/');
        let url = alloc::format!("{}/packages/{}/{}", base, arch, pkg.filename);
        if libhttp_client::download_progress(&url, &cache_path, callback, userdata) {
            return true;
        }
    }
    false
}

/// Read mirrors from mirrors.conf.
fn read_mirrors() -> Vec<String> {
    let mut mirrors = Vec::new();
    let content = match fs::read_to_string(MIRRORS_PATH) {
        Ok(s) => s,
        Err(_) => return mirrors,
    };
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        mirrors.push(String::from(line));
    }
    mirrors
}

// ─── Utilities ─────────────────────────────────────────────────────

/// Format a byte size for display (e.g. "1.2 MB", "340 KB").
pub fn format_size(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        let mb = bytes / 1_048_576;
        let frac = (bytes % 1_048_576) * 10 / 1_048_576;
        alloc::format!("{}.{} MB", mb, frac)
    } else if bytes >= 1024 {
        alloc::format!("{} KB", bytes / 1024)
    } else {
        alloc::format!("{} B", bytes)
    }
}

/// Simple ASCII case-insensitive substring search.
pub fn matches_search(text: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let query_lower = to_lower(query);
    let text_lower = to_lower(text);
    text_lower.contains(&*query_lower)
}

fn to_lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b >= b'A' && b <= b'Z' {
            out.push((b + 32) as char);
        } else {
            out.push(b as char);
        }
    }
    out
}

/// Resolve icon paths late. A user can move bundles into personal subfolders.
pub fn discover(
    entries: &mut Vec<PackageInfo>,
    bundles: &mut alloc::collections::BTreeMap<String, String>,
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
        let Some(stem) = file.name.strip_suffix(".app") else {
            if depth < 6 {
                discover(entries, bundles, &path, depth + 1);
            }
            continue;
        };
        let conf = format!("{path}/Info.conf");
        let mut st = [0; 7];
        if fs::lstat(&conf, &mut st) != 0 || st[0] != 0 || st[1] > 8192 || st[2] & 1 != 0 {
            continue;
        }
        let Ok(text) = fs::read_to_string(&conf) else {
            continue;
        };
        let prop = |prefix: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(prefix))
                .map(str::trim)
        };
        let name = prop("name=").filter(|s| !s.is_empty()).unwrap_or(stem);
        if let Some(id) = prop("lxe_desktop=").and_then(|s| s.strip_suffix(".desktop")) {
            bundles.insert(id.into(), path.clone());
            bundles.insert(name.into(), path.clone());
            if let Some(pkg) = entries.iter_mut().find(|e| {
                e.linux.as_ref().is_some_and(|app| {
                    app.id.eq_ignore_ascii_case(id)
                        || app.name.eq_ignore_ascii_case(name)
                        || matches!(
                            (app.id.as_str(), id),
                            ("google-chrome-stable", "google-chrome")
                                | ("libreoffice", "libreoffice-writer")
                                | ("mosaic", "anyos-mosaic")
                        )
                })
            }) {
                pkg.bundle = Some(path);
            }
            continue;
        }
        let version = prop("version=").unwrap_or("");
        if let Some(pkg) = entries
            .iter_mut()
            .find(|e| e.linux.is_none() && e.name.eq_ignore_ascii_case(name))
        {
            pkg.bundle = Some(path);
            pkg.present = true;
            continue;
        }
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
            version: version.into(),
            category: kind.into(),
            description: String::new(),
            pkg_type: "anyOS".into(),
            size: 0,
            size_installed: 0,
            depends: Vec::new(),
            filename: String::new(),
            linux: None,
            present: true,
            bundle: Some(path),
        });
    }
}
