//! Store artwork, drawn from the project's Blender render and installed icons.
use alloc::{collections::BTreeMap, format, string::String, vec, vec::Vec};
use anyos_std::{fs, process};
use libanyui_client as ui;
use ui::Widget;

// Debian AppStream (bookworm main) supplies per-package PNGs. The optional
// release cache and the first-launch download use the same pinned archive.
const ICONS: &str = "dep11-bookworm-64.tar.gz";
const ICON_URL: &str = "https://deb.debian.org/debian/dists/bookworm/main/dep11/icons-64x64.tar.gz";
const ICON_SHA: &str = "7c4f3b5d1dc6a49c10df54032c4f640cca1906ea6fbcadedbd52b8a9eb540390";
const COVER: &[u8] = include_bytes!("../../../assets/screenshots/anyos-blender-cycles.png");

pub struct Artwork {
    pub android: core::cell::RefCell<crate::android_art::Icons>,
    cover: Vec<u32>,
    // Retain one handle to the decoded tar, extracting only visible icons.
    archive: Option<libzip_client::TarReader>,
    index: BTreeMap<String, u32>,
    download: Option<(u32, String)>,
}

impl Artwork {
    pub fn new() -> Self {
        let cover = libimage_client::probe(COVER)
            .and_then(|info| {
                if (info.width, info.height) != (800, 600) {
                    return None;
                }
                let mut pixels = vec![0; 800 * 600];
                let mut scratch = vec![0; info.scratch_needed as usize];
                libimage_client::decode(COVER, &mut pixels, &mut scratch).ok()?;
                Some(pixels)
            })
            .unwrap_or_default();
        let mut art = Self {
            android: Default::default(),
            cover,
            archive: None,
            index: BTreeMap::new(),
            download: None,
        };
        if !libzip_client::init() {
            return art;
        }
        let folder = crate::feed::store();
        let shared = format!("/System/etc/apkg/{ICONS}");
        if !art.load(&shared) && !art.load(&format!("{folder}/{ICONS}")) {
            let path = format!("{folder}/.icons-{}.part", process::getpid());
            let _ = fs::unlink(&path);
            let pid = process::spawn("/System/bin/wget", &format!("wget -q -O {path} {ICON_URL}"));
            if pid != u32::MAX {
                art.download = Some((pid, path));
            }
        }
        art
    }

    fn load(&mut self, path: &str) -> bool {
        let mut st = [0; 7];
        if fs::lstat(path, &mut st) != 0 || st[0] != 0 || st[1] != 7_294_983 || st[2] & 1 != 0 {
            return false;
        }
        let Ok(bytes) = fs::read_to_vec(path) else {
            return false;
        };
        if !crate::sha256_matches(&bytes, ICON_SHA) {
            return false;
        }
        let Some(tar) = libzip_client::TarReader::from_bytes(&bytes) else {
            return false;
        };
        for i in 0..tar.entry_count() {
            if let Some((id, _)) = tar.entry_name(i).split_once('_') {
                self.index.entry(id.into()).or_insert(i);
            }
        }
        self.archive = Some(tar);
        true
    }

    pub fn poll(&mut self) -> bool {
        let Some((pid, path)) = self.download.take() else {
            return false;
        };
        if process::try_waitpid(pid) == process::STILL_RUNNING {
            self.download = Some((pid, path));
            return false;
        }
        if self.load(&path) {
            let icons = format!("{}/{ICONS}", crate::feed::store());
            let _ = fs::unlink(&icons);
            let _ = fs::rename(&path, &icons);
            return true;
        }
        let _ = fs::unlink(&path);
        false
    }

    pub fn icon(&self, pkg: &crate::apkg::PackageInfo, size: u32) -> ui::ImageView {
        let icon = ui::ImageView::new(size, size);
        icon.set_scale_mode(ui::SCALE_FIT);
        if let Some(app) = &pkg.android {
            if app.source != libaxe::UPSTREAM {
                if let Some(bytes) = self.android.borrow_mut().request(&app.id) {
                    icon.load_from_bytes(&bytes);
                    if icon.image_size().0 > 0 { return icon; }
                }
            }
            if let Some(glyph) = ui::Icon::system("brand-android", ui::IconType::Outline, 0xff34bd77, size) {
                icon.set_pixels(&glyph.pixels, size, size);
            }
            return icon;
        }
        if let Some(path) = &pkg.bundle {
            let file = format!("{path}/Icon.ico");
            let mut st = [0; 7];
            if fs::lstat(&file, &mut st) == 0
                && st[0] == 0
                && st[2] & 1 == 0
                && st[1] <= 2 * 1024 * 1024
            {
                icon.load_ico(&file, size);
                if icon.image_size().0 > 0 {
                    return icon;
                }
            }
        }
        if let Some(entry) = &pkg.linux {
            let package = match entry.id.as_str() {
                "libreoffice" => "libreoffice-writer",
                id => id,
            };
            if let Some(data) = self
                .index
                .get(package)
                .and_then(|&i| self.archive.as_ref()?.extract(i))
            {
                icon.load_from_bytes(&data);
                return icon;
            }
        }
        let own = match &pkg.linux {
            None if pkg.name == "doom" => Some("/System/media/icons/apps/doom.ico"),
            Some(entry) if entry.id == "claude-code" => Some("/System/media/icons/apps/claude-code.ico"),
            _ => None,
        };
        if let Some(path) = own {
            icon.load_ico(path, size);
            if icon.image_size().0 > 0 {
                return icon;
            }
        }
        let (name, color) = match pkg.linux.as_ref().map(|e| e.id.as_str()) {
            Some("code") => ("brand-vscode", 0xff21abff),
            Some("blender") => ("brand-blender", 0xffff9623),
            Some("google-chrome-stable") => ("brand-chrome", 0xff43acff),
            Some("firefox-esr") => ("brand-firefox", 0xffff7139),
            Some("minecraft-launcher") => ("brand-minecraft", 0xff70bc50),
            Some("chatgpt") => ("brand-openai", ui::theme::colors().text),
            Some("claude-desktop") => ("asterisk", 0xffd97953),
            Some("gh") => ("brand-github", ui::theme::colors().text),
            Some("nodejs") => ("brand-nodejs", 0xff7abc4d),
            Some("cargo" | "rustc") => ("brand-rust", 0xffed8543),
            Some("default-jre") => ("coffee", 0xffed7e51),
            Some("geekbench") => ("gauge", 0xff6ba5ef),
            Some("libreoffice") => ("file-text", 0xff4a93f8),
            Some("vulkan-tools") => ("cube", 0xffe7554d),
            _ => (
                crate::ui::category_icon(&pkg.category),
                crate::ui::category_color(&pkg.category),
            ),
        };
        if let Some(glyph) = ui::Icon::system(name, ui::IconType::Outline, color, size) {
            icon.set_pixels(&glyph.pixels, size, size);
        }
        icon
    }

    pub fn banner(&self, w: u32, h: u32, blender: bool) -> ui::ImageView {
        let mut rgba = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let base = if blender {
                    let shadow = 0xff121b40;
                    let image_w = w.max(4 * h / 3);
                    let u = x.saturating_sub(w / 4) * 800 / image_w;
                    let v = (y * 800 / image_w + 300).saturating_sub(h * 400 / image_w);
                    let image = self
                        .cover
                        .get((v * 800 + u) as usize)
                        .copied()
                        .unwrap_or(0xff486ede);
                    blend(shadow, image, (x * 600 / w).saturating_sub(125).min(255))
                } else {
                    let top = blend(0xff10204a, 0xff125284, x * 255 / w);
                    let bottom = blend(0xff241c4c, 0xff07273a, x * 255 / w);
                    blend(top, bottom, y * 255 / h)
                };
                rgba.push(round(base, x, y, w, h, 16));
            }
        }
        image(&rgba, w, h)
    }
}

pub fn image(rgba: &[u32], w: u32, h: u32) -> ui::ImageView {
    let image = ui::ImageView::new(w, h);
    image.set_pixels(rgba, w, h);
    image.set_scale_mode(ui::SCALE_STRETCH);
    image
}

fn blend(a: u32, b: u32, t: u32) -> u32 {
    let channel = |s: u32| (((a >> s & 255) * (255 - t) + (b >> s & 255) * t) / 255) << s;
    0xff000000 | channel(16) | channel(8) | channel(0)
}

fn round(color: u32, x: u32, y: u32, w: u32, h: u32, r: u32) -> u32 {
    let dx = r.saturating_sub(x.min(w - x - 1));
    let dy = r.saturating_sub(y.min(h - y - 1));
    if dx == 0 || dy == 0 {
        return color;
    }
    let edge = (r * r + r).saturating_sub(dx * dx + dy * dy);
    let alpha = (edge * 255 / (2 * r)).min(255);
    color & 0xffffff | alpha << 24
}

pub fn rounded(w: u32, h: u32, r: u32, color: u32) -> ui::ImageView {
    let pixels = (0..w * h)
        .map(|i| round(color, i % w, i / w, w, h, r))
        .collect::<Vec<_>>();
    image(&pixels, w, h)
}
