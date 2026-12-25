//! Shows the start menu and the desktop of Windows programs in anyOS.
//!
//! Setup programs leave shortcuts below `Start Menu\Programs`. Each one that
//! starts a program becomes a small bundle in `/Applications`, with the icon
//! of the shortcut. The bundle only names the shortcut, which is read again
//! for every start.
//!
//! Shortcuts on the Windows desktop become the same bundles on the desktop of
//! the signed-in user. Each user has an own list of them.
use crate::{config::WxeConfig, shell_link};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, process};

const APPLICATIONS: &str = "/Applications";
const LAUNCHER: &str = "/System/bin/wxelaunch";
const MARK: &str = "wxe_link=";
const MENUS: [&str; 2] = [
    "ProgramData/Microsoft/Windows/Start Menu/Programs",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu/Programs",
];
const DESKTOPS: [&str; 2] = ["Users/Public/Desktop", "Users/Default/Desktop"];
const MAX_LINK: u32 = 64 * 1024;
const MAX_DEPTH: usize = 4;

struct Item {
    /// Path of the shortcut below drive C.
    link: String,
    /// Folder of the menu, empty at the top.
    folder: String,
    name: String,
}

fn size(path: &str) -> Option<u32> {
    let mut stat = [0u32; 7];
    (path.len() < 256 && fs::stat(path, &mut stat) == 0 && stat[0] == 0).then_some(stat[1])
}

fn taken(path: &str) -> bool {
    let mut stat = [0u32; 7];
    fs::lstat(path, &mut stat) == 0
}

/// A Windows path of drive C as a path of anyOS.
fn native(config: &WxeConfig, path: &str) -> Option<String> {
    let rest = path.strip_prefix("C:\\").or_else(|| path.strip_prefix("c:\\"))?;
    if rest.contains([':', '"', '\0', '\n', '\r']) || rest.split(['\\', '/']).any(|part| part == "..") {
        return None;
    }
    Some(format!("{}/{}", config.drive_c, rest.replace('\\', "/")))
}

fn collect(root: &str, menu: &str, folder: &str, depth: usize, found: &mut Vec<Item>) {
    let dir = if folder.is_empty() { menu.into() } else { format!("{menu}/{folder}") };
    let Ok(entries) = fs::read_dir(&format!("{root}/{dir}")) else { return };
    for entry in entries {
        let name = entry.name.as_str();
        if name.starts_with('.') || name.contains(['\n', '\r', '"']) {
            continue;
        }
        if entry.is_dir() {
            // Startup programs belong to the sign-in, not to the menu.
            if depth < MAX_DEPTH && !(folder.is_empty() && name.eq_ignore_ascii_case("startup")) {
                let inner = if folder.is_empty() { name.into() } else { format!("{folder}/{name}") };
                collect(root, menu, &inner, depth + 1, found);
            }
            continue;
        }
        if let Some((stem, "lnk" | "LNK" | "Lnk")) = name.rsplit_once('.') {
            found.push(Item { link: format!("{dir}/{name}"), folder: folder.into(), name: stem.into() });
        }
    }
}

/// The shortcut at a native path.
pub fn read(path: &str) -> Option<shell_link::Link> {
    size(path).filter(|n| *n <= MAX_LINK)?;
    shell_link::decode(&fs::read_to_vec(path).ok()?)
}

/// The program of a shortcut as a path of anyOS. Documents and web pages are
/// not started this way.
pub fn program(config: &WxeConfig, link: &shell_link::Link) -> Option<String> {
    let path = native(config, &link.target)?;
    let ext = path.rsplit_once('.')?.1;
    (ext.eq_ignore_ascii_case("exe") && size(&path).is_some()).then_some(path)
}

fn icon_file(path: &str, index: i32) -> Option<Vec<u8>> {
    if path.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("ico")) {
        size(path).filter(|n| *n <= 4 << 20)?;
        return fs::read_to_vec(path).ok();
    }
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return None;
    }
    let icon = libpeinfo::icon(&mut |at, len| {
        if fs::lseek64(fd, at as i64, fs::SEEK_SET) != Some(at) {
            return None;
        }
        let mut data = alloc::vec![0; len];
        let mut done = 0;
        while done < len {
            match fs::read(fd, &mut data[done..]) {
                0 | u32::MAX => break,
                n => done += n as usize,
            }
        }
        data.truncate(done);
        Some(data)
    }, index);
    fs::close(fd);
    icon
}

fn remove(bundle: &str) -> bool {
    for file in ["Launch", "Icon.ico", "Info.conf"] {
        let _ = fs::unlink(&format!("{bundle}/{file}"));
    }
    fs::unlink(bundle) == 0
}

fn publish(root: &str, config: &WxeConfig, item: &Item, link: &shell_link::Link, program: &str) -> bool {
    let mut dir = String::from(root);
    for part in item.folder.split('/').filter(|part| !part.is_empty()) {
        dir = format!("{dir}/{part}");
        if !taken(&dir) && fs::mkdir(&dir) != 0 {
            return false;
        }
    }
    // A program of anyOS or another runtime keeps its name.
    let Some(path) = (1..100)
        .map(|n| if n == 1 { format!("{dir}/{}.app", item.name) } else { format!("{dir}/{} ({n}).app", item.name) })
        .find(|path| !taken(path))
    else {
        return false;
    };
    // Prepared out of sight, the application appears when it is complete.
    let stage = format!("{root}/.wxe-{}", process::getpid());
    if path.len() > 220 || taken(&stage) || fs::mkdir(&stage) != 0 {
        return false;
    }
    let info = format!(
        "id=org.wxe.{}\nname={}\nexec=Launch\nversion=1.0\ncapabilities=filesystem,network,display,dll,event,thread,pipe,shm,process,audio\n{MARK}{}\n",
        item.link.replace(|c: char| !c.is_ascii_alphanumeric(), "-"), item.name, item.link
    );
    let icon = native(config, &link.icon)
        .and_then(|file| icon_file(&file, link.index))
        .or_else(|| icon_file(program, 0));
    if let Some(icon) = icon {
        let _ = fs::write_bytes(&format!("{stage}/Icon.ico"), &icon);
    }
    let ready = fs::read_to_vec(LAUNCHER).is_ok_and(|launcher| fs::write_bytes(&format!("{stage}/Launch"), &launcher).is_ok())
        && fs::write_bytes(&format!("{stage}/Info.conf"), info.as_bytes()).is_ok()
        && fs::rename(&stage, &path) == 0;
    if !ready {
        remove(&stage);
    }
    ready
}

/// Bundles made from shortcuts, wherever the user moved them.
fn published(dir: &str, depth: usize, found: &mut Vec<(String, String)>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries {
        if !entry.is_dir() || entry.is_symlink || entry.name.starts_with('.') {
            continue;
        }
        let path = format!("{dir}/{}", entry.name);
        if !path.ends_with(".app") {
            if depth < 8 {
                published(&path, depth + 1, found);
            }
            continue;
        }
        let info = format!("{path}/Info.conf");
        if size(&info).is_some_and(|n| n <= 16384) {
            if let Some(link) = fs::read_to_string(&info).ok().as_deref().unwrap_or("").lines().find_map(|l| l.strip_prefix(MARK)) {
                found.push((link.into(), path));
            }
        }
    }
}

/// The desktop folder of the signed-in user, if there is one.
fn user_desktop() -> Option<String> {
    let mut buf = [0; 256];
    let len = process::gethomedir(process::getuid(), &mut buf);
    let home = core::str::from_utf8(buf.get(..len as usize)?).ok()?;
    let dir = format!("{}/Desktop", home.trim_end_matches('/'));
    (home.starts_with('/') && fs::read_dir(&dir).is_ok()).then_some(dir)
}

/// Brings the applications in line with the start menu, and the desktop of the
/// user with the one of Windows. Programs a user took out of `/Applications`
/// or off the desktop stay away until `restore` asks for them.
pub fn sync(config: &WxeConfig, restore: bool) -> bool {
    let menu = mirror(config, &MENUS, 0, APPLICATIONS, &format!("{}/start-menu", config.db), restore);
    let Some(desktop) = user_desktop() else { return menu };
    let registry = format!("{}/desktop-{}", config.db, process::getuid());
    // Only what lies on the desktop itself, not in its folders.
    mirror(config, &DESKTOPS, MAX_DEPTH, &desktop, &registry, restore) && menu
}

/// Keeps the bundles below `root` in line with the shortcuts in `sources`.
fn mirror(config: &WxeConfig, sources: &[&str], depth: usize, root: &str, registry: &str, restore: bool) -> bool {
    let mut items = Vec::new();
    for source in sources {
        collect(&config.drive_c, source, "", depth, &mut items);
    }
    let known = fs::read_to_string(registry).unwrap_or_default();
    let mut names: Vec<String> = known.lines().map(String::from).collect();
    let unchanged = names.iter().all(|link| items.iter().any(|item| item.link == *link))
        && items.iter().all(|item| names.contains(&item.link));
    if unchanged && !restore {
        return true;
    }
    let mut present = Vec::new();
    published(root, 0, &mut present);
    // The user may have put a bundle of the other kind here.
    present.retain(|(link, _)| sources.iter().any(|source| link.starts_with(source)));
    let mut ok = true;
    for (link, bundle) in present.iter().filter(|(link, _)| !items.iter().any(|item| item.link == *link)) {
        if remove(bundle) {
            // The folder of a removed program goes with its last entry.
            if let Some((folder, _)) = bundle.rsplit_once('/').filter(|(folder, _)| root == APPLICATIONS && *folder != root) {
                if fs::read_dir(folder).is_ok_and(|mut left| left.next().is_none()) {
                    let _ = fs::unlink(folder);
                }
            }
        } else {
            anyos_std::println!("wxe: cannot remove {} for {}", bundle, link);
            ok = false;
        }
    }
    names.retain(|link| items.iter().any(|item| item.link == *link));
    for item in &items {
        if names.contains(&item.link) && !restore {
            continue;
        }
        if !present.iter().any(|(link, _)| *link == item.link) {
            let found = read(&format!("{}/{}", config.drive_c, item.link))
                .and_then(|link| program(config, &link).map(|program| (link, program)));
            if let Some((link, program)) = found {
                if !publish(root, config, item, &link, &program) {
                    anyos_std::println!("wxe: cannot create an application for {}", item.name);
                    ok = false;
                    continue;
                }
            }
        }
        if !names.contains(&item.link) {
            names.push(item.link.clone());
        }
    }
    let current = names.join("\n");
    (current == known || fs::write_bytes(registry, current.as_bytes()).is_ok()) && ok
}
