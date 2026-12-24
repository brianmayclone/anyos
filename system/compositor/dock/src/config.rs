//! Dock configuration loading/saving — programs.conf and icon loading.

use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::fs;
use anyos_std::icons;
use anyos_std::vec;
use libconf_schema::{default_string, manifest, RegistryScope, ServiceSchema};

use crate::types::{DockItem, Icon};

const LEGACY_DOCK_DEFAULT: &str = "\
# Dock programs configuration\n\
# Format: name|path\n\
Finder|/Applications/Finder.app\n\
App Store|/Applications/App Store.app\n\
Surf|/Applications/Surf.app\n\
Terminal|/Applications/Terminal.app\n\
Activity Monitor|/Applications/Management/Activity Monitor.app\n\
Settings|/Applications/Settings.app\n";

const ACTIVITY_MONITOR_OLD_PATH: &str = "/Applications/Activity Monitor.app";
const ACTIVITY_MONITOR_PATH: &str = "/Applications/Management/Activity Monitor.app";

const CODE_OLD_PATH: &str = "/Applications/anyOS Code.app";
const STUDIO_PATH: &str = "/Applications/anyOS Studio.app";

const DOCK_ITEMS_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] =
    &[default_string("config/pinned_items_blob", LEGACY_DOCK_DEFAULT)];
const DOCK_ITEMS_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] = &[];
const DOCK_ITEMS_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "profile/dock_items",
    RegistryScope::User,
    1,
    &["config"],
    DOCK_ITEMS_DEFAULTS,
    DOCK_ITEMS_MIGRATIONS,
);

fn dock_items_schema() -> ServiceSchema<'static> {
    ServiceSchema::new("dock", &DOCK_ITEMS_MANIFEST)
}

/// Parse dock config from text (shared by both system and user config).
fn parse_config(text: &str) -> Vec<DockItem> {
    let mut items = Vec::new();
    for line in text.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let mut parts = line.splitn(2, '|');
        let name = match parts.next() {
            Some(s) if !s.trim().is_empty() => s.trim(),
            _ => continue,
        };
        let path = match parts.next() {
            Some(s) if !s.trim().is_empty() => s.trim(),
            _ => continue,
        };

        items.push(DockItem {
            name: String::from(name),
            bin_path: String::from(path),
            icon: None,
            icon_hires: None,
            running: false,
            tid: 0,
            others: Vec::new(),
            pinned: true,
            ..DockItem::default()
        });
    }
    items
}

/// Check if the system booted from a live CD (root filesystem is ISO 9660).
fn is_live_cd_boot() -> bool {
    let mut buf = [0u8; 1024];
    let n = anyos_std::fs::list_mounts(&mut buf);
    if n == 0 || n == u32::MAX {
        return false;
    }
    if let Ok(text) = core::str::from_utf8(&buf[..n as usize]) {
        for line in text.split('\n') {
            let mut parts = line.splitn(3, '\t');
            let mount = parts.next().unwrap_or("");
            let fstype = parts.next().unwrap_or("");
            if mount == "/" && fstype == "iso9660" {
                return true;
            }
        }
    }
    false
}

const INSTALLER_NAME: &str = "Installer";
const INSTALLER_PATH: &str = "/install/Installer.app";

/// If booting from live CD, ensure the Installer is in the dock (after Finder).
fn ensure_installer_on_live_cd(items: &mut Vec<DockItem>) {
    if !is_live_cd_boot() {
        return;
    }
    // Don't add if already present
    if items.iter().any(|it| it.bin_path == INSTALLER_PATH) {
        return;
    }
    // Insert after Finder (index 1), or at the beginning if no Finder
    let pos = items.iter().position(|it| it.bin_path == FINDER_PATH)
        .map(|i| i + 1)
        .unwrap_or(0);
    items.insert(pos, DockItem {
        name: String::from(INSTALLER_NAME),
        bin_path: String::from(INSTALLER_PATH),
        icon: None,
        icon_hires: None,
        running: false,
        tid: 0,
        others: Vec::new(),
        pinned: true,
        ..DockItem::default()
    });
}

/// anyOS Code is anyOS Studio now. True if something changed.
fn rename_code(items: &mut Vec<DockItem>) -> bool {
    let Some(old) = items.iter().position(|it| it.bin_path == CODE_OLD_PATH) else {
        return false;
    };
    items[old].name = String::from("anyOS Studio");
    items[old].bin_path = String::from(STUDIO_PATH);
    // The program keeps one place, the first one.
    let mut seen = false;
    items.retain(|it| {
        (it.bin_path != STUDIO_PATH && it.bin_path != CODE_OLD_PATH)
            || !core::mem::replace(&mut seen, true)
    });
    true
}

/// Load dock items from config file.
///
/// Format: one item per line: `name|path`
/// Lines starting with '#' are comments, empty lines are skipped.
pub fn load_dock_config() -> Vec<DockItem> {
    let _ = dock_items_schema().register();
    let raw = dock_items_schema()
        .read_string("config/pinned_items_blob")
        .unwrap_or_else(|| String::from(LEGACY_DOCK_DEFAULT));
    let mut items = parse_config(&raw);

    let mut migrated = false;
    for item in &mut items {
        if item.bin_path == ACTIVITY_MONITOR_OLD_PATH {
            item.bin_path.clear();
            item.bin_path.push_str(ACTIVITY_MONITOR_PATH);
            migrated = true;
        }
    }
    migrated |= rename_code(&mut items);

    if items.is_empty() {
        items = parse_config(LEGACY_DOCK_DEFAULT);
        let _ = dock_items_schema().write_string("config/pinned_items_blob", LEGACY_DOCK_DEFAULT);
    } else if migrated {
        save_dock_config(&items);
    }

    // On live CD boot, add Installer to the dock
    ensure_installer_on_live_cd(&mut items);

    items
}

/// Save pinned dock items to the dock config file.
pub fn save_dock_config(items: &[DockItem]) {
    let mut content = String::new();
    content.push_str("# Dock configuration\n");
    for item in items {
        if item.pinned {
            content.push_str(&item.name);
            content.push('|');
            content.push_str(&item.bin_path);
            content.push('\n');
        }
    }

    let _ = dock_items_schema().write_string("config/pinned_items_blob", &content);
}

const FINDER_NAME: &str = "Finder";
const FINDER_PATH: &str = "/Applications/Finder.app";

/// Ensure Finder is always present as the first pinned item.
pub fn ensure_finder(items: &mut Vec<DockItem>) {
    let has_finder = items.iter().any(|it| it.bin_path == FINDER_PATH);
    if !has_finder {
        items.insert(0, DockItem {
            name: String::from(FINDER_NAME),
            bin_path: String::from(FINDER_PATH),
            icon: None,
            icon_hires: None,
            running: false,
            tid: 0,
            others: Vec::new(),
            pinned: true,
            ..DockItem::default()
        });
    }
}

/// No program. The icon opens the overlay of the Dock itself.
const LAUNCHER_PATH: &str = "/System/compositor/launcher";

pub fn is_launcher(item: &DockItem) -> bool {
    item.bin_path == LAUNCHER_PATH
}

/// The launcher holds the first place, or is not there at all. It is never
/// part of the saved items. True if something changed.
pub fn place_launcher(items: &mut Vec<DockItem>, show: bool) -> bool {
    let before = items.iter().position(is_launcher);
    if before == show.then_some(0) {
        return false;
    }
    let old = before.map(|i| items.remove(i));
    if show {
        items.insert(0, old.unwrap_or_else(|| DockItem {
            name: String::from("Applications"),
            bin_path: String::from(LAUNCHER_PATH),
            icon: None,
            icon_hires: None,
            running: false,
            tid: 0,
            others: Vec::new(),
            pinned: false,
            ..DockItem::default()
        }));
    }
    true
}

/// Places in front of this one are taken.
pub fn first_free(items: &[DockItem]) -> usize {
    items.first().is_some_and(is_launcher) as usize
}

/// Check if a dock item is the Finder (cannot be removed).
pub fn is_finder(item: &DockItem) -> bool {
    item.bin_path == FINDER_PATH
}

/// Decode an icon from raw file data at the given target pixel size.
/// Works in every thread.
pub fn icon_at(data: &[u8], target_size: u32) -> Option<Icon> {
    let info = match libimage_client::probe_ico_size(data, target_size) {
        Some(i) => i,
        None => match libimage_client::probe(data) {
            Some(i) => i,
            None => return None,
        },
    };

    let src_w = info.width;
    let src_h = info.height;
    let src_pixels = (src_w as usize) * (src_h as usize);

    let mut pixels: Vec<u32> = Vec::new();
    pixels.resize(src_pixels, 0);
    let mut scratch: Vec<u8> = Vec::new();
    scratch.resize(info.scratch_needed as usize, 0);

    let decode_ok = if info.format == libimage_client::FMT_ICO {
        libimage_client::decode_ico_size(data, target_size, &mut pixels, &mut scratch).is_ok()
    } else {
        libimage_client::decode(data, &mut pixels, &mut scratch).is_ok()
    };
    if !decode_ok {
        return None;
    }

    scale_icon(&pixels, src_w, src_h, target_size)
}

pub fn scale_icon(pixels: &[u32], src_w: u32, src_h: u32, target: u32) -> Option<Icon> {
    use crate::sampling::{sample, Span};
    let (left, top, w, h) = crate::artwork::bounds(pixels, src_w, src_h)?;
    let (width, height) = crate::artwork::fit(w, h, target);
    let src = &pixels[top as usize * src_w as usize + left as usize..];
    let mut dst = Vec::with_capacity(width as usize * height as usize);
    for y in 0..height {
        let row = Span::new(y, h, height);
        for x in 0..width {
            dst.push(sample(src, src_w, Span::new(x, w, width), row));
        }
    }
    Some(Icon { width, height, pixels: dst })
}

/// Decode the content of an ICO file at a logical size.
pub fn icon_from(data: &[u8], size: u32) -> Option<Icon> {
    icon_at(data, libanyui_client::dpi::scale_size(size, libanyui_client::theme::get_scale_factor()))
}

/// Load and decode an ICO icon at the given target size.
pub fn load_ico_icon(path: &str, target_size: u32) -> Option<Icon> {
    let scale = libanyui_client::theme::get_scale_factor();
    load_icon_at(path, libanyui_client::dpi::scale_size(target_size, scale))
}

/// The same for a size in device pixels. Works in every thread.
pub fn load_icon_at(path: &str, size: u32) -> Option<Icon> {
    icon_at(&fs::read_to_vec(path).ok()?, size)
}

/// Load icons for all dock items at base icon_size.
pub fn load_icons(items: &mut [DockItem], icon_size: u32) {
    for item in items.iter_mut() {
        let icon_path = icons::app_icon_path(&item.bin_path);
        // Icons from a Windows program exist only in memory.
        if item.icon.is_none() || icon_path != icons::DEFAULT_APP_ICON {
            item.icon = load_ico_icon(&icon_path, icon_size);
        }
    }
}

/// Load high-resolution icons for magnification at mag_size.
pub fn load_icons_hires(items: &mut [DockItem], mag_size: u32) {
    for item in items.iter_mut() {
        let icon_path = icons::app_icon_path(&item.bin_path);
        // Icons from a Windows program exist only in memory.
        if item.icon_hires.is_none() || icon_path != icons::DEFAULT_APP_ICON {
            item.icon_hires = load_ico_icon(&icon_path, mag_size);
        }
    }
}
