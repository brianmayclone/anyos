// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
#![no_std]
#![no_main]

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use anyos_std::json::Value;
use anyos_std::{crypto, fs, process};
use libinstall;

use libanyui_client as ui;
use ui::{ColumnDef, ALIGN_RIGHT, DOCK_BOTTOM, DOCK_FILL, DOCK_TOP};

anyos_std::entry!(main);

// ── Paths ────────────────────────────────────────────────────────────────────

const APKG_DIR: &str = "/System/etc/apkg";
const MIRRORS_PATH: &str = "/System/etc/apkg/mirrors.conf";
const INDEX_PATH: &str = "/System/etc/apkg/index.json";
const INSTALLED_PATH: &str = "/System/etc/apkg/installed.json";
const CACHE_DIR: &str = "/System/etc/apkg/cache";
const BACKUP_DIR: &str = "/System/etc/apkg/backup";

// ── Worker thread communication ──────────────────────────────────────────────

static WORKER_ACTIVE: AtomicBool = AtomicBool::new(false);
static WORKER_DONE: AtomicBool = AtomicBool::new(false);
static WORKER_ERROR: AtomicBool = AtomicBool::new(false);
static WORKER_PROGRESS: AtomicU32 = AtomicU32::new(0);
static WORKER_PKG_IDX: AtomicU32 = AtomicU32::new(0);
static WORKER_PKG_TOTAL: AtomicU32 = AtomicU32::new(0);
static WORKER_NEEDS_REBOOT: AtomicBool = AtomicBool::new(false);

static WORKER_NAME_LEN: AtomicU32 = AtomicU32::new(0);
static mut WORKER_NAME_BUF: [u8; 128] = [0u8; 128];

// Phase: 0=idle, 1=unused, 2=downloading index, 3=upgrading packages, 5=done
static WORKER_PHASE: AtomicU32 = AtomicU32::new(0);

// ── Version parsing ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
struct Version {
    major: u32,
    minor: u32,
    patch: u32,
}

impl Version {
    fn parse(s: &str) -> Option<Version> {
        let mut parts = s.split('.');
        let major = parse_u32(parts.next()?)?;
        let minor = parts.next().map(parse_u32).unwrap_or(Some(0))?;
        let patch = parts.next().map(parse_u32).unwrap_or(Some(0))?;
        if parts.next().is_some() {
            return None;
        }
        Some(Version {
            major,
            minor,
            patch,
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(
            self.major
                .cmp(&other.major)
                .then(self.minor.cmp(&other.minor))
                .then(self.patch.cmp(&other.patch)),
        )
    }
}

fn parse_u32(s: &str) -> Option<u32> {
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

// ── Update entry ─────────────────────────────────────────────────────────────
// The system itself is updated in Settings, where a signature is checked.

struct AvailUpdate {
    name: String,
    old_ver: String,
    new_ver: String,
    pkg_type: String, // "bin", "system"
    description: String,
    size: u64,
    md5: String,
    filename: String, // archive filename
    selected: bool,
}

// ── App state ────────────────────────────────────────────────────────────────

const WIN_W: u32 = 740;
const WIN_H: u32 = 540;

struct UpdaterApp {
    win: ui::Window,
    header_label: ui::Label,
    sub_label: ui::Label,
    grid: ui::DataGrid,
    btn_check: ui::Button,
    btn_update: ui::Button,
    btn_select_all: ui::Button,
    btn_reboot: ui::Button,
    progress_view: ui::View,
    progress_bar: ui::ProgressBar,
    progress_label: ui::Label,
    status_label: ui::Label,
    updates: Vec<AvailUpdate>,
    timer_id: u32,
}

static mut APP: Option<UpdaterApp> = None;
fn app() -> &'static mut UpdaterApp {
    unsafe { APP.as_mut().unwrap() }
}

// ── Helpers ──────────────────────────────────────────────────────────────────

fn file_exists(path: &str) -> bool {
    let mut stat_buf = [0u32; 7];
    fs::stat(path, &mut stat_buf) == 0
}

fn ensure_dirs() {
    fs::mkdir(APKG_DIR);
    fs::mkdir(CACHE_DIR);
    fs::mkdir(BACKUP_DIR);
}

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

fn index_url(mirror: &str) -> String {
    let base = mirror.trim_end_matches('/');
    format!("{}/index.json", base)
}

fn package_url(mirror: &str, arch_str: &str, filename: &str) -> String {
    let base = mirror.trim_end_matches('/');
    format!("{}/packages/{}/{}", base, arch_str, filename)
}

fn arch() -> &'static str {
    #[cfg(target_arch = "x86_64")]
    {
        "x86_64"
    }
    #[cfg(target_arch = "aarch64")]
    {
        "aarch64"
    }
}

fn format_size(bytes: u64) -> String {
    anyos_std::i18n::size(bytes)
}

fn set_worker_name(name: &str) {
    let bytes = name.as_bytes();
    let len = bytes.len().min(127);
    unsafe {
        WORKER_NAME_BUF[..len].copy_from_slice(&bytes[..len]);
    }
    WORKER_NAME_LEN.store(len as u32, Ordering::SeqCst);
}

fn get_worker_name() -> String {
    let len = WORKER_NAME_LEN.load(Ordering::SeqCst) as usize;
    if len == 0 {
        return String::new();
    }
    let bytes = unsafe { &WORKER_NAME_BUF[..len] };
    String::from(core::str::from_utf8(bytes).unwrap_or(""))
}

// ── apkg: installed database ─────────────────────────────────────────────────

struct InstalledPkg {
    name: String,
    version: String,
    files: Vec<String>,
    pkg_type: String,
    auto_dep: bool,
}

fn load_installed() -> Vec<InstalledPkg> {
    let content = match fs::read_to_string(INSTALLED_PATH) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let val = match Value::parse(&content) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let mut pkgs = Vec::new();
    if let Some(obj) = val["packages"].as_object() {
        for (name, pv) in obj.iter() {
            pkgs.push(InstalledPkg {
                name: String::from(name),
                version: String::from(pv["version"].as_str().unwrap_or("0.0.0")),
                files: match pv["files"].as_array() {
                    Some(arr) => arr
                        .iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect(),
                    None => Vec::new(),
                },
                pkg_type: String::from(pv["type"].as_str().unwrap_or("bin")),
                auto_dep: pv["auto"].as_bool().unwrap_or(false),
            });
        }
    }
    pkgs
}

fn save_installed(pkgs: &[InstalledPkg]) {
    let mut root = Value::new_object();
    let mut packages = Value::new_object();
    for pkg in pkgs {
        let mut obj = Value::new_object();
        obj.set("version", Value::from(pkg.version.as_str()));
        obj.set("type", Value::from(pkg.pkg_type.as_str()));
        obj.set("auto", Value::Bool(pkg.auto_dep));
        let files: Vec<Value> = pkg.files.iter().map(|f| Value::from(f.as_str())).collect();
        obj.set("files", Value::Array(files));
        packages.set(&pkg.name, obj);
    }
    root.set("packages", packages);
    let content = root.to_json_string_pretty();
    if let Ok(mut f) = fs::File::create(INSTALLED_PATH) {
        use anyos_std::fs::Write;
        let _ = f.write_all(content.as_bytes());
    }
}

// ── apkg: remote index ───────────────────────────────────────────────────────

struct RemotePkg {
    name: String,
    version_str: String,
    version: Version,
    description: String,
    pkg_type: String,
    size: u64,
    md5: String,
    filename: String,
}

fn parse_index() -> Option<Vec<RemotePkg>> {
    let content = fs::read_to_string(INDEX_PATH).ok()?;
    let val = Value::parse(&content).ok()?;
    let arr = val["packages"].as_array()?;
    let mut pkgs = Vec::new();
    for p in arr {
        // Both name files on this computer.
        if ![&p["name"], &p["filename"]].into_iter().all(|v| v.as_str().is_some_and(libinstall::plain_name)) {
            continue;
        }
        let ver_str = p["version"].as_str().unwrap_or("0.0.0");
        pkgs.push(RemotePkg {
            name: String::from(p["name"].as_str().unwrap_or("")),
            version_str: String::from(ver_str),
            version: Version::parse(ver_str).unwrap_or(Version {
                major: 0,
                minor: 0,
                patch: 0,
            }),
            description: String::from(p["description"].as_str().unwrap_or("")),
            pkg_type: String::from(p["type"].as_str().unwrap_or("bin")),
            size: p["size"].as_u64().unwrap_or(0),
            md5: String::from(p["md5"].as_str().unwrap_or("")),
            filename: String::from(p["filename"].as_str().unwrap_or("")),
        });
    }
    Some(pkgs)
}

// ── Check for all updates ────────────────────────────────────────────────────

fn check_all_updates() -> Vec<AvailUpdate> {
    let mut updates = Vec::new();

    let installed = load_installed();
    if let Some(remote) = parse_index() {
        for inst in &installed {
            let inst_ver = Version::parse(&inst.version).unwrap_or(Version {
                major: 0,
                minor: 0,
                patch: 0,
            });
            if let Some(rpkg) = remote.iter().find(|r| r.name == inst.name) {
                if rpkg.version > inst_ver {
                    updates.push(AvailUpdate {
                        name: String::from(&inst.name),
                        old_ver: String::from(&inst.version),
                        new_ver: String::from(&rpkg.version_str),
                        pkg_type: String::from(&rpkg.pkg_type),
                        description: String::from(&rpkg.description),
                        size: rpkg.size,
                        md5: String::from(&rpkg.md5),
                        filename: String::from(&rpkg.filename),
                        selected: true,
                    });
                }
            }
        }
    }

    updates
}

fn current_system_version() -> String {
    String::from(env!("ANYOS_VERSION"))
}

// ── Worker: download index ───────────────────────────────────────────────────

fn worker_check_and_download() {
    WORKER_PHASE.store(2, Ordering::SeqCst);
    WORKER_PROGRESS.store(0, Ordering::SeqCst);

    let mirrors = read_mirrors();
    if mirrors.is_empty() {
        WORKER_ERROR.store(true, Ordering::SeqCst);
        set_worker_name("Keine Mirror konfiguriert");
        WORKER_DONE.store(true, Ordering::SeqCst);
        return;
    }

    // Download package index
    set_worker_name("Paketindex herunterladen...");
    WORKER_PROGRESS.store(20, Ordering::SeqCst);
    let mut idx_ok = false;
    for mirror in &mirrors {
        if libhttp_client::download(&index_url(mirror), INDEX_PATH) {
            idx_ok = true;
            break;
        }
    }

    if !idx_ok {
        WORKER_ERROR.store(true, Ordering::SeqCst);
        set_worker_name("Download fehlgeschlagen");
    }

    WORKER_PROGRESS.store(100, Ordering::SeqCst);
    WORKER_DONE.store(true, Ordering::SeqCst);
}

// ── Worker: upgrade packages (apkg) ──────────────────────────────────────────

static mut UPGRADE_LIST: Option<Vec<UpgradeItem>> = None;

struct UpgradeItem {
    name: String,
    new_ver: String,
    pkg_type: String,
    md5: String,
    filename: String,
}

fn worker_upgrade_all() {
    let pkg_items = unsafe { UPGRADE_LIST.as_ref() };

    let pkg_count = pkg_items.map(|v| v.len()).unwrap_or(0);
    let total = pkg_count as u32;

    if total == 0 {
        WORKER_DONE.store(true, Ordering::SeqCst);
        return;
    }

    WORKER_PKG_TOTAL.store(total, Ordering::SeqCst);

    let mirrors = read_mirrors();
    if mirrors.is_empty() {
        WORKER_ERROR.store(true, Ordering::SeqCst);
        set_worker_name("Keine Mirror konfiguriert");
        WORKER_DONE.store(true, Ordering::SeqCst);
        return;
    }

    let a = arch();
    let mut step: u32 = 0;

    if let Some(items) = pkg_items {
        WORKER_PHASE.store(3, Ordering::SeqCst);
        let mut installed_db = load_installed();

        for item in items {
            WORKER_PKG_IDX.store(step, Ordering::SeqCst);
            set_worker_name(&item.name);
            let pct = (step * 100) / total;
            WORKER_PROGRESS.store(pct, Ordering::SeqCst);

            // Backup system packages
            if item.pkg_type == "system" {
                if let Some(inst) = installed_db.iter().find(|p| p.name == item.name) {
                    for fp in &inst.files {
                        let fname = fp.rsplit('/').next().unwrap_or("unknown");
                        let bak = format!("{}/{}.{}", BACKUP_DIR, fname, inst.version);
                        if let Ok(data) = fs::read_to_vec(fp) {
                            if let Ok(mut f) = fs::File::create(&bak) {
                                use anyos_std::fs::Write;
                                let _ = f.write_all(&data);
                            }
                        }
                    }
                }
            }

            // Download
            let cache_path = format!("{}/{}", CACHE_DIR, item.filename);
            if !file_exists(&cache_path) {
                let mut ok = false;
                for mirror in &mirrors {
                    if libhttp_client::download(
                        &package_url(mirror, a, &item.filename),
                        &cache_path,
                    ) {
                        ok = true;
                        break;
                    }
                }
                if !ok {
                    step += 1;
                    continue;
                }
            }

            // Verify MD5
            if !item.md5.is_empty() {
                if let Ok(data) = fs::read_to_vec(&cache_path) {
                    let hash = crypto::md5_hex(&data);
                    let hs = core::str::from_utf8(&hash).unwrap_or("");
                    if hs != item.md5 {
                        fs::unlink(&cache_path);
                        step += 1;
                        continue;
                    }
                }
            }

            // Extract via shared install library
            if let Ok(result) = libinstall::install_package_archive(&cache_path, "/") {
                let new_files = result.files;
                if let Some(inst) = installed_db.iter_mut().find(|p| p.name == item.name) {
                    inst.version = String::from(&item.new_ver);
                    inst.files = new_files;
                } else {
                    installed_db.push(InstalledPkg {
                        name: String::from(&item.name),
                        version: String::from(&item.new_ver),
                        files: new_files,
                        pkg_type: String::from(&item.pkg_type),
                        auto_dep: false,
                    });
                }
                if item.pkg_type == "system" {
                    WORKER_NEEDS_REBOOT.store(true, Ordering::SeqCst);
                }
            }

            step += 1;
        }

        save_installed(&installed_db);
    }

    WORKER_PROGRESS.store(100, Ordering::SeqCst);
    WORKER_DONE.store(true, Ordering::SeqCst);
}

// ── UI ───────────────────────────────────────────────────────────────────────

fn build_ui() {
    let win = ui::Window::new("Aktualisierungsverwaltung", -1, -1, WIN_W, WIN_H);

    // Toolbar
    let toolbar = ui::Toolbar::new();
    toolbar.set_dock(DOCK_TOP);
    toolbar.set_size(WIN_W, 40);
    toolbar.set_color(0xFF252526);
    toolbar.set_padding(6, 6, 6, 6);

    let btn_check = toolbar.add_button("Nach Updates suchen");
    btn_check.set_size(170, 28);

    let btn_select_all = toolbar.add_button("Alle auswaehlen");
    btn_select_all.set_size(130, 28);

    let btn_update = toolbar.add_button("Aktualisieren");
    btn_update.set_size(120, 28);
    btn_update.set_enabled(false);

    let btn_reboot = toolbar.add_button("Neu starten");
    btn_reboot.set_size(110, 28);
    btn_reboot.set_visible(false);

    win.add(&toolbar);

    // Header
    let header_view = ui::View::new();
    header_view.set_dock(DOCK_TOP);
    header_view.set_size(WIN_W, 60);
    header_view.set_color(0xFF1E1E1E);
    header_view.set_padding(16, 12, 16, 8);

    let header_label = ui::Label::new("Software-Aktualisierung");
    header_label.set_dock(DOCK_TOP);
    header_label.set_size(WIN_W, 24);
    header_label.set_color(0xFF1E1E1E);
    header_label.set_text_color(0xFFFFFFFF);
    header_label.set_font_size(16);
    header_view.add(&header_label);

    let ver = current_system_version();
    let sub_text = format!("anyOS {} — Druecken Sie 'Nach Updates suchen'.", ver);
    let sub_label = ui::Label::new(&sub_text);
    sub_label.set_dock(DOCK_TOP);
    sub_label.set_size(WIN_W, 20);
    sub_label.set_color(0xFF1E1E1E);
    sub_label.set_text_color(0xFF999999);
    sub_label.set_font_size(12);
    header_view.add(&sub_label);

    win.add(&header_view);

    // Status bar
    let status_view = ui::View::new();
    status_view.set_dock(DOCK_BOTTOM);
    status_view.set_size(WIN_W, 24);
    status_view.set_color(0xFF007ACC);
    status_view.set_padding(8, 4, 8, 4);

    let status_label = ui::Label::new("Bereit");
    status_label.set_dock(DOCK_FILL);
    status_label.set_color(0xFF007ACC);
    status_label.set_text_color(0xFFFFFFFF);
    status_label.set_font_size(11);
    status_view.add(&status_label);

    win.add(&status_view);

    // Progress area (hidden)
    let progress_view = ui::View::new();
    progress_view.set_dock(DOCK_BOTTOM);
    progress_view.set_size(WIN_W, 44);
    progress_view.set_color(0xFF252526);
    progress_view.set_padding(16, 6, 16, 6);
    progress_view.set_visible(false);

    let progress_label = ui::Label::new("");
    progress_label.set_dock(DOCK_TOP);
    progress_label.set_size(WIN_W, 16);
    progress_label.set_color(0xFF252526);
    progress_label.set_text_color(0xFFCCCCCC);
    progress_label.set_font_size(11);
    progress_view.add(&progress_label);

    let progress_bar = ui::ProgressBar::new(0);
    progress_bar.set_dock(DOCK_TOP);
    progress_bar.set_size(WIN_W - 32, 14);
    progress_view.add(&progress_bar);

    win.add(&progress_view);

    // Update list (DOCK_FILL, last)
    let grid = ui::DataGrid::new(WIN_W, 300);
    grid.set_dock(DOCK_FILL);
    grid.set_columns(&[
        ColumnDef::new("").width(30),
        ColumnDef::new("Name").width(140),
        ColumnDef::new("Installiert").width(80),
        ColumnDef::new("Neu").width(80),
        ColumnDef::new("Typ").width(110),
        ColumnDef::new("Groesse").width(70).align(ALIGN_RIGHT),
        ColumnDef::new("Beschreibung").width(250),
    ]);
    grid.set_row_count(0);
    win.add(&grid);

    let timer_id = ui::set_timer(200, || on_timer());

    unsafe {
        APP = Some(UpdaterApp {
            win,
            header_label,
            sub_label,
            grid,
            btn_check,
            btn_update,
            btn_select_all,
            btn_reboot,
            progress_view,
            progress_bar,
            progress_label,
            status_label,
            updates: Vec::new(),
            timer_id,
        });
    }

    btn_check.on_click(|_| on_check_clicked());
    btn_update.on_click(|_| on_update_clicked());
    btn_select_all.on_click(|_| on_select_all_clicked());
    btn_reboot.on_click(|_| on_reboot_clicked());
    grid.on_selection_changed(|_| on_grid_clicked());
    win.on_close(|_| ui::quit());
}

fn refresh_grid() {
    let a = app();
    let count = a.updates.len();
    a.grid.set_row_count(count as u32);

    if count == 0 {
        a.grid.set_data_raw(&[]);
        return;
    }

    let mut data: Vec<u8> = Vec::new();
    let mut text_colors: Vec<u32> = Vec::new();
    let mut bg_colors: Vec<u32> = Vec::new();

    for (i, upd) in a.updates.iter().enumerate() {
        if i > 0 {
            data.push(0x1E);
        }

        // Checkbox
        data.extend_from_slice(if upd.selected { b"[x]" } else { b"[ ]" });
        data.push(0x1F);
        // Name
        data.extend_from_slice(upd.name.as_bytes());
        data.push(0x1F);
        // Old version
        data.extend_from_slice(upd.old_ver.as_bytes());
        data.push(0x1F);
        // New version
        data.extend_from_slice(upd.new_ver.as_bytes());
        data.push(0x1F);
        // Type
        let type_label = match upd.pkg_type.as_str() {
            "system" => "System-Paket",
            _ => "Paket",
        };
        data.extend_from_slice(type_label.as_bytes());
        data.push(0x1F);
        // Size
        data.extend_from_slice(format_size(upd.size).as_bytes());
        data.push(0x1F);
        // Description
        data.extend_from_slice(upd.description.as_bytes());

        // Colors (7 columns)
        text_colors.push(if upd.selected { 0xFFCCCCCC } else { 0xFF666666 });
        text_colors.push(0xFFCCCCCC);
        text_colors.push(0xFF999999);
        text_colors.push(0xFFCCCCCC);
        text_colors.push(0xFF999999);
        text_colors.push(0xFF999999);
        text_colors.push(0xFF808080);

        let bg = if i % 2 == 0 { 0xFF1E1E1E } else { 0xFF252526 };
        for _ in 0..7 {
            bg_colors.push(bg);
        }
    }

    a.grid.set_data_raw(&data);
    a.grid.set_cell_colors(&text_colors);
    a.grid.set_cell_bg_colors(&bg_colors);

    let any_selected = a.updates.iter().any(|u| u.selected);
    a.btn_update.set_enabled(any_selected);

    let sel = a.updates.iter().filter(|u| u.selected).count();
    let sz: u64 = a
        .updates
        .iter()
        .filter(|u| u.selected)
        .map(|u| u.size)
        .sum();
    if count > 0 {
        let desc = format!("{} Paket(e). {} ausgewaehlt ({})", count, sel, format_size(sz));
        a.sub_label.set_text(&desc);
    }
}

// ── Event handlers ───────────────────────────────────────────────────────────

fn on_check_clicked() {
    if WORKER_ACTIVE.load(Ordering::SeqCst) {
        return;
    }

    let a = app();
    a.btn_check.set_enabled(false);
    a.btn_update.set_enabled(false);
    a.progress_view.set_visible(true);
    a.progress_bar.set_state(0);
    a.progress_label
        .set_text("Lade Paketindex...");
    a.status_label.set_text("Suche nach Aktualisierungen...");

    WORKER_ACTIVE.store(true, Ordering::SeqCst);
    WORKER_DONE.store(false, Ordering::SeqCst);
    WORKER_ERROR.store(false, Ordering::SeqCst);
    WORKER_PROGRESS.store(0, Ordering::SeqCst);

    let _ = process::Thread::spawn_with_stack(
        || {
            if !libhttp_client::init() {
                WORKER_ERROR.store(true, Ordering::SeqCst);
                set_worker_name("libhttp.so konnte nicht geladen werden");
                WORKER_DONE.store(true, Ordering::SeqCst);
                return;
            }
            worker_check_and_download();
        },
        256 * 1024,
        "updater-check",
    );
}

fn on_update_clicked() {
    if WORKER_ACTIVE.load(Ordering::SeqCst) {
        return;
    }

    let a = app();

    let mut pkg_items = Vec::new();

    for upd in &a.updates {
        if !upd.selected {
            continue;
        }
        pkg_items.push(UpgradeItem {
            name: String::from(&upd.name),
            new_ver: String::from(&upd.new_ver),
            pkg_type: String::from(&upd.pkg_type),
            md5: String::from(&upd.md5),
            filename: String::from(&upd.filename),
        });
    }

    if pkg_items.is_empty() {
        return;
    }

    unsafe {
        UPGRADE_LIST = Some(pkg_items);
    }

    a.btn_check.set_enabled(false);
    a.btn_update.set_enabled(false);
    a.btn_select_all.set_enabled(false);
    a.progress_view.set_visible(true);
    a.progress_bar.set_state(0);
    a.progress_label
        .set_text("Aktualisierungen werden installiert...");
    a.status_label.set_text("Installiere Updates...");

    WORKER_ACTIVE.store(true, Ordering::SeqCst);
    WORKER_DONE.store(false, Ordering::SeqCst);
    WORKER_ERROR.store(false, Ordering::SeqCst);
    WORKER_NEEDS_REBOOT.store(false, Ordering::SeqCst);
    WORKER_PROGRESS.store(0, Ordering::SeqCst);

    let _ = process::Thread::spawn_with_stack(
        || {
            if !libhttp_client::init() {
                WORKER_ERROR.store(true, Ordering::SeqCst);
                set_worker_name("libhttp.so konnte nicht geladen werden");
                WORKER_DONE.store(true, Ordering::SeqCst);
                return;
            }
            if !libzip_client::init() {
                WORKER_ERROR.store(true, Ordering::SeqCst);
                set_worker_name("libzip.so konnte nicht geladen werden");
                WORKER_DONE.store(true, Ordering::SeqCst);
                return;
            }
            worker_upgrade_all();
        },
        256 * 1024,
        "updater-install",
    );
}

fn on_select_all_clicked() {
    let a = app();
    let all_selected = a.updates.iter().all(|u| u.selected);
    for upd in &mut a.updates {
        upd.selected = !all_selected;
    }
    a.btn_select_all.set_text(if all_selected {
        "Alle auswaehlen"
    } else {
        "Keine auswaehlen"
    });
    refresh_grid();
}

fn on_grid_clicked() {
    let a = app();
    let row = a.grid.selected_row();
    if row < a.updates.len() as u32 {
        a.updates[row as usize].selected = !a.updates[row as usize].selected;
        refresh_grid();
    }
}

fn on_reboot_clicked() {
    process::reboot();
}

fn on_timer() {
    if !WORKER_ACTIVE.load(Ordering::SeqCst) {
        return;
    }

    let a = app();
    let pct = WORKER_PROGRESS.load(Ordering::SeqCst);
    a.progress_bar.set_state(pct);

    let phase = WORKER_PHASE.load(Ordering::SeqCst);
    let name = get_worker_name();

    match phase {
        2 => {
            a.progress_label
                .set_text(&format!("Lade Updates... {}%", pct));
        }
        3 => {
            let idx = WORKER_PKG_IDX.load(Ordering::SeqCst);
            let total = WORKER_PKG_TOTAL.load(Ordering::SeqCst);
            a.progress_label.set_text(&format!(
                "Paket: {} ({}/{}) — {}%",
                name,
                idx + 1,
                total,
                pct
            ));
        }
        _ => {}
    }

    if WORKER_DONE.load(Ordering::SeqCst) {
        WORKER_ACTIVE.store(false, Ordering::SeqCst);
        let had_error = WORKER_ERROR.load(Ordering::SeqCst);

        if phase == 2 {
            // Check phase complete
            if had_error {
                a.status_label
                    .set_text(&format!("Fehler: {}", get_worker_name()));
                a.progress_view.set_visible(false);
                a.btn_check.set_enabled(true);
            } else {
                a.updates = check_all_updates();
                refresh_grid();

                if a.updates.is_empty() {
                    a.sub_label
                        .set_text("Ihr System ist auf dem neuesten Stand.");
                    a.status_label
                        .set_text("Keine Aktualisierungen verfuegbar.");
                } else {
                    a.status_label
                        .set_text(&format!("{} Paket(e) verfuegbar.", a.updates.len()));
                }
                a.progress_view.set_visible(false);
                a.btn_check.set_enabled(true);
            }
        } else {
            // Upgrade phase complete (3)
            let needs_reboot = WORKER_NEEDS_REBOOT.load(Ordering::SeqCst);

            if had_error {
                a.status_label
                    .set_text(&format!("Fehler: {}", get_worker_name()));
            } else if needs_reboot {
                a.status_label
                    .set_text("Aktualisierung abgeschlossen. Neustart erforderlich.");
                a.sub_label.set_text(
                    "Bitte starten Sie den Computer neu, um alle Aenderungen zu uebernehmen.",
                );
                a.btn_reboot.set_visible(true);
                a.header_label.set_text("Neustart erforderlich");
            } else {
                a.status_label
                    .set_text("Alle Aktualisierungen wurden erfolgreich installiert.");
                a.sub_label
                    .set_text("Ihr System ist jetzt auf dem neuesten Stand.");
                a.header_label.set_text("Aktualisierung abgeschlossen");
            }

            a.updates = check_all_updates();
            refresh_grid();
            a.progress_view.set_visible(false);
            a.btn_check.set_enabled(true);
            a.btn_select_all.set_enabled(true);

            unsafe {
                UPGRADE_LIST = None;
            }
        }
    }
}

// ── Entry point ──────────────────────────────────────────────────────────────

fn main() {
    // Desktop launches use the same release check and signed update plan
    // as Settings. Keep the older mirror client explicitly accessible.
    if process::args(&mut [0u8; 256]).trim() != "--legacy" {
        if process::launch_app("/Applications/Settings.app", "settings --update") == u32::MAX
            && ui::init()
        {
            anyos_std::i18n::init();
            ui::MessageBox::show(
                ui::MessageBoxType::Alert,
                anyos_std::i18n::t("Could not open Settings. Open Settings → Update to try again."),
                None,
            );
        }
        return;
    }
    if !ui::init() {
        return;
    }
    ensure_dirs();
    build_ui();
    ui::run();
}
