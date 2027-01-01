//! Store artwork, drawn from the project's Blender render and installed icons.
use alloc::{collections::BTreeMap, format, string::String, vec, vec::Vec};
use anyos_std::{fs, process};
use libanyui_client as ui;
use ui::Widget;

/// Icons of Debian AppStream (bookworm main) in one size. The optional release
/// cache and the download on the first start use the same pinned archive.
struct Pinned {
    file: &'static str,
    url: &'static str,
    size: u32,
    digest: &'static str,
}

/// The sharper ones first. Debian has them for two of three programs.
const ARCHIVES: [Pinned; 2] = [
    Pinned {
        file: "dep11-bookworm-128.tar.gz",
        url: "https://deb.debian.org/debian/dists/bookworm/main/dep11/icons-128x128.tar.gz",
        size: 11_061_713,
        digest: "22f0511f48584b20eeb1442da2f0e436baeace5648b6fb13a2285e1110a27957",
    },
    Pinned {
        file: "dep11-bookworm-64.tar.gz",
        url: "https://deb.debian.org/debian/dists/bookworm/main/dep11/icons-64x64.tar.gz",
        size: 7_294_983,
        digest: "7c4f3b5d1dc6a49c10df54032c4f640cca1906ea6fbcadedbd52b8a9eb540390",
    },
];

/// Icon of the main program, for packages with several.
const CHOICE: &str = include_str!("../debian-icons.tsv");

/// Programs without an icon of their own.
const PLAIN: [&str; 3] = ["vulkan-tools", "xloadimage", "mosaic"];

struct Archive {
    // Retain one handle to the decoded tar, extracting only visible icons.
    tar: libzip_client::TarReader,
    index: BTreeMap<String, u32>,
}

impl Pinned {
    fn open(&self, path: &str) -> Option<Archive> {
        let mut st = [0; 7];
        if fs::lstat(path, &mut st) != 0 || st[0] != 0 || st[1] != self.size || st[2] & 1 != 0 {
            return None;
        }
        let bytes = fs::read_to_vec(path).ok()?;
        if !crate::sha256_matches(&bytes, self.digest) {
            return None;
        }
        let tar = libzip_client::TarReader::from_bytes(&bytes)?;
        let mut index = BTreeMap::new();
        for i in 0..tar.entry_count() {
            let entry = tar.entry_name(i);
            let name = entry.trim_start_matches("./");
            if let Some((package, _)) = name.split_once('_') {
                let main = CHOICE.lines().find_map(|line| line.split_once('\t').filter(|row| row.0 == package));
                if main.is_none_or(|row| row.1 == name) {
                    index.entry(package.into()).or_insert(i);
                }
            }
        }
        Some(Archive { tar, index })
    }
}

const COVER: &[u8] = include_bytes!("../../../assets/screenshots/anyos-blender-cycles.png");

struct VisibleIcon {
    id: String,
    view: ui::ImageView,
    size: u32,
    category: String,
    windows: bool,
    doom: bool,
}

pub struct Artwork {
    visible: core::cell::RefCell<Vec<VisibleIcon>>,
    pub originals: core::cell::RefCell<crate::originals::Originals>,
    cover: Vec<u32>,
    /// In the order of `ARCHIVES`.
    archives: [Option<Archive>; 2],
    downloads: Vec<(usize, u32, String)>,
    failed: [bool; ARCHIVES.len()],
    retry: crate::progress::Retry,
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
            visible: Default::default(),
            originals: Default::default(),
            cover,
            archives: [None, None],
            downloads: Vec::new(),
            failed: [false; ARCHIVES.len()],
            retry: Default::default(),
        };
        if !libzip_client::init() {
            return art;
        }
        let folder = crate::feed::store();
        for (i, archive) in ARCHIVES.iter().enumerate() {
            art.archives[i] = archive
                .open(&format!("/System/etc/apkg/{}", archive.file))
                .or_else(|| archive.open(&format!("{folder}/{}", archive.file)));
            if art.archives[i].is_none() {
                art.download(i);
            }
        }
        art
    }

    fn download(&mut self, i: usize) {
        self.failed[i] = true;
        if !crate::connected() {
            self.retry.offline();
            return;
        }
        let path = format!("{}/.icons-{}-{i}.part", crate::feed::store(), process::getpid());
        let _ = fs::unlink(&path);
        let args = format!("wget -q -O {path} {}", ARCHIVES[i].url);
        let pid = process::spawn("/System/bin/wget", &args);
        if !matches!(pid, 0 | u32::MAX) {
            self.failed[i] = false;
            self.downloads.push((i, pid, path));
        }
    }

    /// Drop view handles before the content pane is cleared.
    pub fn forget(&mut self) {
        self.visible.get_mut().clear();
        self.originals.get_mut().forget();
    }

    pub fn poll(&mut self) {
        let mut arrived = false;
        let archives = &mut self.archives;
        self.downloads.retain(|(i, pid, path)| {
            match process::try_waitpid(*pid) {
                process::STILL_RUNNING => return true,
                // A completed but unverified archive must not trigger more downloads.
                0 => archives[*i] = ARCHIVES[*i].open(path),
                _ => self.failed[*i] = true,
            }
            if archives[*i].is_some() {
                let kept = format!("{}/{}", crate::feed::store(), ARCHIVES[*i].file);
                let _ = fs::unlink(&kept);
                let _ = fs::rename(path, &kept);
                arrived = true;
            }
            let _ = fs::unlink(path);
            false
        });
        if self.failed.contains(&true)
            && self.retry.due(crate::connected(), anyos_std::sys::uptime_ms())
        {
            for i in 0..ARCHIVES.len() {
                if self.failed[i] {
                    self.download(i);
                }
            }
        }
        // Preserve the focused control. Either archive can arrive first, so
        // repeat the size preference lookup when the second one is ready.
        if arrived {
            for entry in self.visible.borrow().iter() {
                self.show_debian(entry);
            }
        }
    }

    fn show_debian(&self, entry: &VisibleIcon) {
        if let Some(data) = self.debian(&entry.id) {
            entry.view.load_from_bytes(&data);
        } else if self.archives.iter().any(Option::is_none) && !PLAIN.contains(&entry.id.as_str()) {
            placeholder(&entry.view, entry.size);
        } else {
            Self::fallback(entry.view, entry.size, &entry.category, entry.windows, entry.doom);
        }
    }

    /// The icon of a Debian package, unchanged.
    fn debian(&self, package: &str) -> Option<Vec<u8>> {
        self.archives
            .iter()
            .flatten()
            .find_map(|archive| archive.index.get(package).and_then(|&i| archive.tar.extract(i)))
    }

    pub fn icon(&self, pkg: &crate::apkg::PackageInfo, size: u32) -> ui::ImageView {
        let icon = ui::ImageView::new(size, size);
        icon.set_scale_mode(ui::SCALE_FIT);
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
        if let Some(app) = &pkg.android {
            if !self.originals.borrow_mut().show(&app.id, icon, size) {
                placeholder(&icon, size);
            }
            return icon;
        }
        let known = match (&pkg.linux, &pkg.mac) {
            (Some(entry), _) => Some(entry.id.clone()),
            (_, Some(mac)) => crate::mac::icon(mac),
            _ if pkg.product.is_some() => {
                let (platform, id) = pkg.source_id();
                crate::vendor::windows_icon(id).map(String::from).or_else(|| {
                    crate::identity::lookup(platform, id)
                        .map(|key| String::from(if key == "vscode" { "code" } else { key }))
                })
            }
            _ => None,
        };
        if let Some(id) = known {
            if self.originals.borrow().knows(&id) {
                if !self.originals.borrow_mut().show(&id, icon, size) {
                    placeholder(&icon, size);
                }
                return icon;
            }
            // The desktop icon stays with the data package in AppStream.
            let id = if pkg.linux.is_some() {
                crate::catalog::desktop_data(&id).into()
            } else {
                id
            };
            let entry = VisibleIcon {
                id,
                view: icon,
                size,
                category: pkg.category.clone(),
                windows: pkg.windows.is_some(),
                doom: pkg.name == "doom",
            };
            self.show_debian(&entry);
            if self.archives.iter().any(Option::is_none) {
                self.visible.borrow_mut().push(entry);
            }
            return icon;
        }
        Self::fallback(icon, size, &pkg.category, pkg.windows.is_some(), pkg.name == "doom");
        icon
    }

    fn fallback(icon: ui::ImageView, size: u32, category: &str, windows: bool, doom: bool) {
        // Both catalog entries and standalone Windows shortcuts can lack
        // artwork. Their titles and categories cannot identify an icon.
        if windows {
            placeholder(&icon, size);
            return;
        }
        if doom {
            icon.load_ico("/System/media/icons/apps/doom.ico", size);
            if icon.image_size().0 > 0 {
                return;
            }
        }
        let name = crate::ui::category_icon(category);
        let color = crate::ui::category_color(category);
        icon.set_system_icon(name, ui::IconType::Outline, color, size);
    }

    pub fn banner(&self, w: u32, h: u32, blender: bool) -> ui::ImageView {
        let size = (w, h);
        let (w, h, r) = (pixels(w), pixels(h), pixels(16));
        let mut rgba = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let base = if blender {
                    let shadow = 0xff121b40;
                    let image_w = w.max(4 * h / 3);
                    // In 1/256 of a pixel of the cover.
                    let place = |n: u32| (n as u64 * 800 * 256 / image_w as u64) as u32;
                    let u = place(x.saturating_sub(w / 4));
                    let v = (place(y) + 300 * 256).saturating_sub(place(h) / 2);
                    let at = |u: u32, v: u32| self.cover.get((v * 800 + u.min(799)) as usize).copied().unwrap_or(0xff486ede);
                    let row = |v: u32| blend(at(u >> 8, v), at((u >> 8) + 1, v), u & 255);
                    let image = blend(row(v >> 8), row((v >> 8) + 1), v & 255);
                    blend(shadow, image, (x * 600 / w).saturating_sub(125).min(255))
                } else {
                    let top = blend(0xff10204a, 0xff125284, x * 255 / w);
                    let bottom = blend(0xff241c4c, 0xff07273a, x * 255 / w);
                    blend(top, bottom, y * 255 / h)
                };
                rgba.push(round(base, x, y, w, h, r));
            }
        }
        drawn(&rgba, w, h, size)
    }
}

/// Stands in while an original is on its way or missing. It is plain on
/// purpose: nobody should take it for the logo of the program.
fn placeholder(icon: &ui::ImageView, size: u32) {
    let color = ui::theme::colors().text_disabled;
    icon.set_system_icon("package", ui::IconType::Outline, color, size);
}

pub fn image(rgba: &[u32], w: u32, h: u32) -> ui::ImageView {
    drawn(rgba, w, h, (w, h))
}

/// Pixels of the screen, for shapes that are drawn here.
pub fn pixels(n: u32) -> u32 {
    ui::dpi::scale_size(n, ui::theme::get_scale_factor()).max(1)
}

/// A picture of `w` x `h` pixels that takes the room of `size`.
fn drawn(rgba: &[u32], w: u32, h: u32, size: (u32, u32)) -> ui::ImageView {
    let image = ui::ImageView::new(size.0, size.1);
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
    let size = (w, h);
    let (w, h, r) = (pixels(w), pixels(h), pixels(r));
    let shape: Vec<u32> = (0..w * h).map(|i| round(color, i % w, i / w, w, h, r)).collect();
    drawn(&shape, w, h, size)
}
