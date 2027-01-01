//! Project Debian applications into Finder. Only write new bundles. The list
//! of published IDs lives outside the Linux root and survives Finder moves.
use crate::{
    config::LxeConfig,
    desktop_entry::{self as entry, Entry},
    rootfs::{
        copy_file, file_size, linux_path_in_rootfs, path_exists_no_follow, path_under_rootfs,
        resolve_rootfs_symlink_path, write_bytes_atomic,
    },
};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, println, process};

const SOURCE: &str = "/usr/share/applications";
const APPLICATIONS: &str = "/Applications";
const LAUNCHER: &str = "/System/bin/lxelaunch";

fn guest_file(root: &str, path: &str, max: u32) -> Option<String> {
    let path = linux_path_in_rootfs(root, path);
    if path.len() > 255 {
        return None;
    }
    let file = resolve_rootfs_symlink_path(root, &path)?;
    if !path_under_rootfs(root, &file) || file.len() > 255 {
        return None;
    }
    let mut stat = [0; 7];
    (fs::stat(&file, &mut stat) == 0 && stat[0] == 0 && (1..=max).contains(&stat[1]))
        .then_some(file)
}

pub(crate) fn executable(root: &str, name: &str) -> Option<String> {
    if entry::valid_path(name) {
        guest_file(root, name, u32::MAX)?;
        return Some(name.into());
    }
    if !entry::leaf(name) || name.starts_with('-') {
        return None;
    }
    ["/usr/local/bin", "/usr/bin", "/bin", "/usr/games"]
        .iter()
        .map(|dir| format!("{dir}/{name}"))
        .find(|path| guest_file(root, path, u32::MAX).is_some())
}

/// Read the installed desktop name only when its executable matches this launch.
pub fn application_name(config: &LxeConfig, program: &str) -> Option<String> {
    let binary = program.rsplit('/').next()?;
    let named = |id: &str| {
        let app = lookup(config, id)?;
        (app.argv.first()?.rsplit('/').next()? == binary).then_some(app.name)
    };
    // Many programs prefix the file name with their domain, for example
    // com.anthropic.Claude.desktop for claude-desktop.
    named(&format!("{binary}.desktop")).or_else(|| {
        let word = binary.split(['-', '_', '.']).next().filter(|w| w.len() > 2)?.to_ascii_lowercase();
        let dir = resolve_rootfs_symlink_path(&config.rootfs, &linux_path_in_rootfs(&config.rootfs, SOURCE))?;
        fs::read_dir(&dir).ok()?
            .filter(|item| item.name.to_ascii_lowercase().contains(&word))
            .find_map(|item| named(&item.name))
    })
}

pub(crate) fn lookup(config: &LxeConfig, id: &str) -> Option<Entry> {
    if !entry::valid_id(id) {
        return None;
    }
    let file = guest_file(&config.rootfs, &format!("{SOURCE}/{id}"), 128 * 1024)?;
    let source = fs::read_to_string(&file).ok()?;
    let app = entry::parse(&source, id, |cmd| executable(&config.rootfs, cmd))?;
    // Debian marks many tools and helpers this way. Do not fill Finder with them.
    if app.terminal && !crate::vendor::runs_in_terminal(id) {
        return None;
    }
    // Allow space for DISPLAY and the private user launcher in lxegui's argv.
    (app.argv.join(" ").len() <= 200).then_some(app)
}

// Some desktops ship only a high-resolution pixmap. ICO directories encode
// at most 256 pixels per dimension. Bound both decode buffers independently.
fn large_png_icon(data: &[u8]) -> Option<Vec<u8>> {
    use libimage_client as image;
    let info = image::probe(data)?;
    let width = info.width;
    if info.format != image::FMT_PNG
        || !(257..=1024).contains(&width)
        || info.height != width
        || info.scratch_needed > 6 * 1024 * 1024
    {
        return None;
    }
    let mut source = alloc::vec![0; (width * width) as usize];
    let mut scratch = alloc::vec![0; info.scratch_needed as usize];
    image::decode(data, &mut source, &mut scratch).ok()?;
    let mut pixels = alloc::vec![0; 128 * 128];
    if !image::scale_image(
        &source,
        width,
        width,
        &mut pixels,
        128,
        128,
        image::MODE_SCALE,
    ) {
        return None;
    }
    entry::argb_icon(&pixels, 128)
}

fn icon(root: &str, name: &str) -> Option<Vec<u8>> {
    let read = |path: &str| {
        let path = guest_file(root, path, 512 * 1024)?;
        let data = fs::read_to_vec(&path).ok()?;
        if !path.ends_with(".svg") {
            return entry::png_icon(&data).or_else(|| large_png_icon(&data));
        }
        if !libsvg_client::init() {
            return None;
        }
        let mut pixels = alloc::vec![0; 96 * 96];
        if !libsvg_client::render_to_size(&data, &mut pixels, 96, 96, 0) {
            return None;
        }
        entry::argb_icon(&pixels, 96)
    };
    if name.is_empty() {
        return None;
    }
    if name.starts_with('/') {
        return read(name);
    }
    let stem = name.strip_suffix(".png").unwrap_or(name);
    for size in [128, 64, 48, 256, 96, 32, 24, 16, 512, 1024] {
        let path = format!("/usr/share/icons/hicolor/{size}x{size}/apps/{stem}.png");
        if let Some(data) = read(&path) {
            return Some(data);
        }
    }
    let stem = stem.strip_suffix(".svg").unwrap_or(stem);
    read(&format!("/usr/share/pixmaps/{stem}.png"))
        .or_else(|| {
            read(&format!(
                "/usr/share/icons/hicolor/scalable/apps/{stem}.svg"
            ))
        })
        .or_else(|| {
            read(&format!(
                "/usr/share/icons/hicolor/symbolic/apps/{stem}.svg"
            ))
        })
        .or_else(|| read(&format!("/usr/share/pixmaps/{stem}.svg")))
}

fn publish(config: &LxeConfig, id: &str, app: &Entry, endings: &Endings) -> bool {
    let mut name = app.name.clone();
    while name.len() > 80 {
        name.pop();
    }
    let stem = entry::bundle_stem(&name);
    let mut path = format!("{APPLICATIONS}/{stem}.app");
    // Reserve a new path even if a native application has the same name.
    for n in 2..=100 {
        if !path_exists_no_follow(&path) {
            break;
        }
        path = format!("{APPLICATIONS}/{stem} ({n}).app");
    }
    if path_exists_no_follow(&path) {
        return false;
    }
    let stage = format!("{APPLICATIONS}/.lxe-{}", process::getpid());
    if path_exists_no_follow(&stage) || fs::mkdir(&stage) != 0 {
        return false;
    }
    let mut info = format!("id=org.lxe.{id}\nname={name}\nexec=Launch\nversion=1.0\ncapabilities=filesystem,network,display,dll,event,thread,pipe,shm,process,audio\nlxe_desktop={id}\n");
    let opens = addresses::line(app, endings);
    info.push_str(&opens);
    let ready = copy_file(LAUNCHER, &format!("{stage}/Launch"))
        && fs::write_bytes(&format!("{stage}/Info.conf"), info.as_bytes()).is_ok();
    if ready {
        let data = icon(&config.rootfs, &app.icon);
        if let Some(data) = data {
            let _ = fs::write_bytes(&format!("{stage}/Icon.ico"), &data);
        }
        if !path_exists_no_follow(&path) && fs::rename(&stage, &path) == 0 {
            println!("lxe: installed {}", path);
            if !opens.is_empty() {
                libopen::registry::refresh(&path);
            }
            return true;
        }
    }
    for file in ["Launch", "Info.conf", "Icon.ico"] {
        let _ = fs::unlink(&format!("{stage}/{file}"));
    }
    let _ = fs::unlink(&stage);
    false
}

pub(crate) mod addresses;
mod documents;
mod file_types;
use file_types::Endings;

/// Applications made from desktop entries, as pairs of entry and bundle path.
/// False if something could not be read, so that one may be missing.
fn existing(dir: &str, depth: usize, found: &mut Vec<(String, String)>) -> bool {
    if depth > 12 || dir.len() > 220 {
        return true;
    }
    let Ok(items) = fs::read_dir(dir) else {
        return false;
    };
    let mut complete = true;
    for item in items {
        if !item.is_dir() || item.is_symlink || item.name.starts_with('.') {
            continue;
        }
        let path = format!("{dir}/{}", item.name);
        if !item.name.ends_with(".app") {
            complete &= existing(&path, depth + 1, found);
            continue;
        }
        let info = format!("{path}/Info.conf");
        if info.len() > 255 || !(1..=32768).contains(&file_size(&info)) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&info) else {
            complete = false;
            continue;
        };
        if let Some(id) = text.lines().find_map(|line| line.strip_prefix("lxe_desktop=")) {
            if entry::valid_id(id) {
                found.push((id.into(), path));
            }
        }
    }
    complete
}

/// The bundle of a desktop entry, wherever it was moved to.
pub(crate) fn bundle(id: &str) -> Option<String> {
    let mut present = Vec::new();
    existing(APPLICATIONS, 0, &mut present);
    present.into_iter().find(|(name, _)| name == id).map(|(_, path)| path)
}

/// Removes the application of a desktop entry, wherever it was moved to.
pub(crate) fn unpublish(config: &LxeConfig, id: &str) -> bool {
    let mut present = Vec::new();
    existing(APPLICATIONS, 0, &mut present);
    for (_, path) in present.iter().filter(|(name, _)| name == id) {
        for file in ["Launch", "Icon.ico", "Info.conf"] {
            let _ = fs::unlink(&format!("{path}/{file}"));
        }
        if fs::unlink(path) != 0 {
            return false;
        }
        libopen::registry::refresh(path);
    }
    let registry = format!("{}/desktop-apps", config.db);
    let previous = fs::read_to_string(&registry).unwrap_or_default();
    let ids: Vec<&str> = previous.lines().filter(|name| *name != id).collect();
    let current = ids.join("\n");
    previous == current || write_bytes_atomic(&registry, current.as_bytes())
}

/// Called under the package write lease or during lxed startup. A manual
/// refresh also restores missing launchers and respects custom subfolders.
pub(crate) fn sync(config: &LxeConfig, restore: bool) -> bool {
    let source = linux_path_in_rootfs(&config.rootfs, SOURCE);
    let Ok(items) = fs::read_dir(&source) else {
        return !path_exists_no_follow(&source);
    };
    addresses::add_to_older(config);
    let registry = format!("{}/desktop-apps", config.db);
    let previous = fs::read_to_string(&registry).unwrap_or_default();
    let mut ids: Vec<String> = previous
        .lines()
        .filter(|id| entry::valid_id(id))
        .map(String::from)
        .collect();
    let mut names: Vec<_> = items
        .map(|f| f.name)
        .filter(|id| entry::valid_id(id))
        .collect();
    names.sort_unstable();
    if !restore {
        names.retain(|name| !ids.contains(name));
    }
    if names.is_empty() {
        return true;
    }
    let mut present = Vec::new();
    existing(APPLICATIONS, 0, &mut present);
    // Reading all types takes a while, and mostly nothing is missing.
    let mut endings = None;
    let mut ok = true;
    for id in names {
        if !present.iter().any(|(name, _)| *name == id) {
            let Some(app) = lookup(config, &id) else {
                continue;
            };
            let endings = endings.get_or_insert_with(|| addresses::endings(config));
            if !publish(config, &id, &app, endings) {
                println!("lxe: cannot create application for {}", id);
                ok = false;
                continue;
            }
        }
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let current = ids.join("\n");
    if previous != current && !write_bytes_atomic(&registry, current.as_bytes()) {
        return false;
    }
    ok
}
