// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Application scanning, metadata, and icon loading.

use anyos_std::icons;
use anyos_std::{String, Vec};

/// Icon size to load (pixels).
pub const ICON_SIZE: u32 = 28;

/// Metadata for an installed application bundle.
pub struct AppEntry {
    /// In the language of the user.
    pub name: String,
    /// The name in the bundle, also found by the search.
    pub original: String,
    pub keywords: String,
    pub path: String,
    /// Decoded ARGB8888 icon pixels (ICON_SIZE x ICON_SIZE), or empty if missing.
    pub icon: Option<Vec<u32>>,
}

/// Finds the `.app` bundles in `/Applications/` step by step. The window of
/// the search is open meanwhile and takes the text.
pub struct Scan {
    paths: Option<anyos_std::vec::IntoIter<String>>,
    apps: Vec<AppEntry>,
}

impl Scan {
    pub fn new() -> Self {
        Scan { paths: None, apps: Vec::new() }
    }

    /// Go on for a few milliseconds. All programs, sorted by name, at the end.
    pub fn step(&mut self) -> Option<Vec<AppEntry>> {
        let start = anyos_std::sys::uptime_ms();
        let paths = self.paths.get_or_insert_with(|| icons::collect_app_bundles().into_iter());
        while anyos_std::sys::uptime_ms().wrapping_sub(start) < 12 {
            let Some(path) = paths.next() else {
                let mut apps = core::mem::take(&mut self.apps);
                let key = |app: &AppEntry| app.name.to_ascii_lowercase();
                apps.sort_by_cached_key(key);
                return Some(apps);
            };
            let folder_name = path.rsplit('/').next().unwrap_or(path.as_str());
            let (original, keywords) = read_app_info(&path, folder_name);
            self.apps.push(AppEntry {
                name: String::from(anyos_std::i18n::t(&original)),
                original,
                keywords,
                path,
                icon: None,
            });
        }
        None
    }
}

/// Read the display name and optional comma-separated search terms.
fn read_app_info(bundle_path: &str, folder_name: &str) -> (String, String) {
    let mut name = String::from(folder_name.strip_suffix(".app").unwrap_or(folder_name));
    let mut keywords = String::new();
    let mut conf = String::from(bundle_path);
    conf.push_str("/Info.conf");
    let fd = anyos_std::fs::open(&conf, 0);
    if fd != u32::MAX {
        let mut fbuf = [0u8; 1024];
        let n = anyos_std::fs::read(fd, &mut fbuf);
        anyos_std::fs::close(fd);
        if let Some(data) = fbuf.get(..n as usize) {
            for line in data.split(|&b| b == b'\n') {
                let Ok(text) = core::str::from_utf8(line) else {
                    continue;
                };
                let Some((key, value)) = text.trim().split_once('=') else {
                    continue;
                };
                let value = value.trim();
                match key {
                    "name" if !value.is_empty() => name = String::from(value),
                    "keywords" => keywords = String::from(value),
                    _ => {}
                }
            }
        }
    }
    (name, keywords)
}

/// Load and decode the Icon.ico from an app bundle at ICON_SIZE.
pub fn load_icon(bundle_path: &str) -> Vec<u32> {
    let mut ico_path = String::from(bundle_path);
    ico_path.push_str("/Icon.ico");

    let data = match anyos_std::fs::read_to_vec(&ico_path) {
        Ok(d) => d,
        Err(_) => return Vec::new(),
    };
    if data.is_empty() {
        return Vec::new();
    }

    let info = match libimage_client::probe_ico_size(&data, ICON_SIZE) {
        Some(i) => i,
        None => {
            // Fallback: try generic probe (might be PNG or BMP, not ICO)
            match libimage_client::probe(&data) {
                Some(i) => i,
                None => return Vec::new(),
            }
        }
    };

    let pixel_count = (info.width * info.height) as usize;
    let mut pixels = Vec::new();
    pixels.resize(pixel_count, 0u32);
    let mut scratch = Vec::new();
    scratch.resize(info.scratch_needed as usize, 0u8);

    // Try ICO decode first, then generic
    if libimage_client::decode_ico_size(&data, ICON_SIZE, &mut pixels, &mut scratch).is_ok() {
        // Scale down if decoded size > ICON_SIZE
        if info.width != ICON_SIZE || info.height != ICON_SIZE {
            let mut scaled = Vec::new();
            scaled.resize((ICON_SIZE * ICON_SIZE) as usize, 0u32);
            if libimage_client::scale_image(
                &pixels,
                info.width,
                info.height,
                &mut scaled,
                ICON_SIZE,
                ICON_SIZE,
                libimage_client::MODE_CONTAIN,
            ) {
                return scaled;
            }
        }
        pixels
    } else if libimage_client::decode(&data, &mut pixels, &mut scratch).is_ok() {
        if info.width != ICON_SIZE || info.height != ICON_SIZE {
            let mut scaled = Vec::new();
            scaled.resize((ICON_SIZE * ICON_SIZE) as usize, 0u32);
            if libimage_client::scale_image(
                &pixels,
                info.width,
                info.height,
                &mut scaled,
                ICON_SIZE,
                ICON_SIZE,
                libimage_client::MODE_CONTAIN,
            ) {
                return scaled;
            }
        }
        pixels
    } else {
        Vec::new()
    }
}
