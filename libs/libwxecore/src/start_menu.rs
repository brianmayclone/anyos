//! Shows the start menu and the desktop of Windows programs in anyOS.
//!
//! Setup programs leave shortcuts in `Start Menu` or below `Programs`. Each one that
//! starts a program becomes a small bundle in `/Applications`, with the icon
//! of the shortcut. The bundle only names the shortcut, which is read again
//! for every start.
//!
//! Shortcuts on the Windows desktop become the same bundles on the desktop of
//! the signed-in user. Each user has an own list of them.
use crate::{config::WxeConfig, file_types, profile, registry_store, shell_link};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, process, user_dirs};
use shown::Shown;

mod shown;
mod version;

const APPLICATIONS: &str = "/Applications";
const LAUNCHER: &str = "/System/bin/wxelaunch";
const MARK: &str = "wxe_link=";
const OPENS: &str = "opens=";
/// Below drive C. Setups that run for the machine use the profile Default.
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
pub(crate) fn native(config: &WxeConfig, path: &str) -> Option<String> {
    let rest = path.strip_prefix("C:\\").or_else(|| path.strip_prefix("c:\\"))?;
    if rest.contains([':', '"', '\0', '\n', '\r']) || rest.split(['\\', '/']).any(|part| part == "..") {
        return None;
    }
    Some(crate::profile::native(config, &rest.replace('\\', "/")))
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

/// Whether a shortcut in a menu or on a desktop still names this program, a
/// path of anyOS. The program itself may be gone.
pub(crate) fn leads_to(config: &WxeConfig, program: &str) -> bool {
    let own = profile::folder();
    let (menu, desktop) = (format!("{own}/{}", profile::MENU), format!("{own}/{}", profile::DESKTOP));
    let mut items = Vec::new();
    for source in MENUS.into_iter().chain([menu.as_str()]) {
        collect(&config.drive_c, source, "", 0, &mut items);
    }
    // Only sync() can retire a personal shortcut that adopt() moved
    // out of the user's desktop. Waiting for the installer to remove
    // that copy would postpone sync() until the link timeout.
    let managed = user_dirs::account().is_some() && user_desktop().is_some() && size(program).is_none();
    for source in DESKTOPS.into_iter().chain((!managed).then_some(desktop.as_str())) {
        collect(&config.drive_c, source, "", MAX_DEPTH, &mut items);
    }
    items.iter().any(|item| {
        let link = read(&format!("{}/{}", config.drive_c, item.link));
        link.and_then(|link| native(config, &link.target)).is_some_and(|path| path.eq_ignore_ascii_case(program))
    })
}

fn icon_file(path: &str, index: i32) -> Option<Vec<u8>> {
    if path.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("ico")) {
        size(path).filter(|n| *n <= 4 << 20)?;
        return fs::read_to_vec(path).ok();
    }
    pe_resource(path, |read| libpeinfo::icon(read, index))
}

fn pe_resource<T>(
    path: &str,
    read: impl FnOnce(&mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<T>,
) -> Option<T> {
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return None;
    }
    let mut failed = false;
    let result = read(&mut |at, len| {
        if fs::lseek64(fd, at as i64, fs::SEEK_SET) != Some(at) {
            failed = true;
            return None;
        }
        let mut data = alloc::vec![0; len];
        let mut done = 0;
        while done < len {
            match fs::read(fd, &mut data[done..]) {
                0 => break,
                u32::MAX => { failed = true; return None; }
                n => done += n as usize,
            }
        }
        data.truncate(done);
        Some(data)
    });
    fs::close(fd);
    if failed { None } else { result }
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
    // A shortcut's icon can come from an unrelated DLL. Only the target
    // executable can supply the product version shown in the app list.
    let version = pe_resource(program, libpeinfo::product_version).unwrap_or_default();
    let info = format!(
        "id={}\nname={}\nexec=Launch\nversion={version}\nversion_source=ProductVersion\ncapabilities=filesystem,network,display,dll,event,thread,pipe,shm,process,audio\n{MARK}{}\n",
        version::launcher_id(&item.link), item.name, item.link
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

/// Existing launchers may still carry the old constant version. A missing
/// or unreadable target is not a reason to discard a previous version.
fn refresh_version(config: &WxeConfig, item: &Item, bundle: &str) -> bool {
    let Some(value) = read(&format!("{}/{}", config.drive_c, item.link))
        .and_then(|link| program(config, &link))
        // A readable replacement without version data clears the stale value.
        .and_then(|path| pe_resource(&path, |read| Some(libpeinfo::product_version(read).unwrap_or_default())))
    else { return true };
    let path = format!("{bundle}/Info.conf");
    let mut st = [0; 7];
    if fs::lstat(&path, &mut st) != 0 || st[0] != 0 || st[2] & 1 != 0 || st[1] > 32768 {
        return true;
    }
    // Shared launchers are refreshed by their owner. A personal sync
    // must not rewrite another account's bundle or fail on a read-only one.
    if st[3] != process::getuid() as u32 {
        return true;
    }
    let Ok(info) = fs::read_to_string(&path) else { return true };
    let Some(updated) = version::revised(&info, &item.link, &value) else { return true };
    matches!(fs::write_bytes(&path, updated.as_bytes()),
        Ok(()) | Err(anyos_std::error::Error::PermissionDenied))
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
        if size(&info).is_some_and(|n| n <= 32768) {
            if let Some(link) = fs::read_to_string(&info).ok().as_deref().unwrap_or("").lines().find_map(|l| l.strip_prefix(MARK)) {
                found.push((link.into(), path));
            }
        }
    }
}

struct Classes<'a>(&'a str);

impl file_types::Registry for Classes<'_> {
    fn keys(&self, path: &str) -> Vec<String> {
        registry_store::keys(self.0, path)
    }
    fn values(&self, path: &str) -> Vec<String> {
        registry_store::values(self.0, path)
    }
    fn text(&self, path: &str) -> Option<String> {
        let record = registry_store::read(self.0, path)?;
        let units: Vec<u16> = record.get(4..)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        matches!(record[0], 1 | 2).then(|| String::from_utf16_lossy(&units))
    }
}

/// The file types that installers have written into the registry
pub fn file_types(config: &WxeConfig) -> Vec<file_types::FileType> {
    file_types::all(&Classes(&config.drive_c), &format!("80000001-{:08X}", process::getuid()))
}

fn tell_programs(bundle: &str) {
    let tid = process::spawn("/System/bin/open", &format!("open --refresh {bundle}"));
    if tid != 0 && tid != u32::MAX {
        process::waitpid(tid);
    }
}

/// Writes into each bundle what its program opens, so that anyOS offers it for
/// these files. A program with several shortcuts is offered once.
fn associate(config: &WxeConfig) {
    let types = file_types(config);
    let mut bundles = Vec::new();
    published(APPLICATIONS, 0, &mut bundles);
    let mut links: Vec<_> = bundles
        .into_iter()
        .filter_map(|(link, bundle)| read(&format!("{}/{link}", config.drive_c)).map(|link| (link, bundle)))
        .collect();
    // The plain shortcut stands for the program, not one for a special mode.
    links.sort_by_key(|(link, bundle)| (!link.arguments.is_empty(), bundle.len()));
    let mut seen: Vec<String> = Vec::new();
    for (link, bundle) in links {
        let program = link.target.to_lowercase();
        let first = !seen.contains(&program);
        let opens = if first { file_types::opens(&types, &program) } else { String::new() };
        seen.push(program);
        let file = format!("{bundle}/Info.conf");
        let Ok(info) = fs::read_to_string(&file) else { continue };
        if info.lines().find_map(|line| line.strip_prefix(OPENS)).unwrap_or("") == opens {
            continue;
        }
        let mut lines: Vec<&str> = info.lines().filter(|line| !line.starts_with(OPENS)).collect();
        let line = format!("{OPENS}{opens}");
        if !opens.is_empty() {
            lines.push(&line);
        }
        // A bundle of an older version starts its program without the file.
        let start = format!("{bundle}/Launch");
        if let Ok(launcher) = fs::read_to_vec(LAUNCHER) {
            if fs::read_to_vec(&start).is_ok_and(|old| old != launcher) && fs::write_bytes(&start, &launcher).is_err() {
                continue;
            }
        }
        // Without the right to change the bundle it stays as it is.
        if fs::write_bytes(&file, (lines.join("\n") + "\n").as_bytes()).is_ok() {
            tell_programs(&bundle);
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
    let mut ok = mirror(config, &MENUS, 0, APPLICATIONS, "start-menu", restore);
    let (uid, own) = (process::getuid(), profile::folder());
    // Others cannot read the menu of this user, so it has its own list.
    let account = user_dirs::account().is_some();
    if account {
        let menu = format!("{own}/{}", profile::MENU);
        ok &= mirror(config, &[&menu], 0, APPLICATIONS, &format!("start-menu-{uid}"), restore);
    }
    associate(config);
    let Some(desktop) = user_desktop() else { return ok };
    let kept = format!("{own}/{}", profile::DESKTOP);
    if account {
        adopt(config, &desktop, &format!("{}/{kept}", config.drive_c));
    }
    // Only what lies on the desktop itself, not in its folders.
    mirror(config, &[DESKTOPS[0], DESKTOPS[1], &kept], MAX_DEPTH, &desktop, &format!("desktop-{uid}"), restore) && ok
}

/// The desktop is the one of anyOS, on which the shortcut of a setup lies as a
/// file. Takes those to programs away, the mirror shows them as applications.
/// A shortcut whose program is gone goes too.
fn adopt(config: &WxeConfig, desktop: &str, kept: &str) {
    let works = |path: &str| read(path).is_some_and(|link| program(config, &link).is_some());
    let links = |folder: &str| -> Vec<String> {
        let names = fs::read_dir(folder).into_iter().flatten().filter(|entry| !entry.is_dir() && !entry.is_symlink);
        names.map(|entry| String::from(entry.name.as_str()))
            .filter(|name| name.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("lnk"))).collect()
    };
    for name in links(kept) {
        if !works(&format!("{kept}/{name}")) {
            let _ = fs::unlink(&format!("{kept}/{name}"));
        }
    }
    for name in links(desktop) {
        if works(&format!("{desktop}/{name}")) {
            let _ = fs::rename(&format!("{desktop}/{name}"), &format!("{kept}/{name}"));
        }
    }
}

/// Keeps the bundles below `root` in line with the shortcuts in `sources`.
/// `list` names those that were shown before.
fn mirror(config: &WxeConfig, sources: &[&str], depth: usize, root: &str, list: &str, restore: bool) -> bool {
    let mut items = Vec::new();
    for source in sources {
        collect(&config.drive_c, source, "", depth, &mut items);
        // CSIDL_STARTMENU is also a destination in its own right. Only its
        // immediate files belong here. Programs already has its own walk.
        if let Some(parent) = source.strip_suffix("/Programs") {
            collect(&config.drive_c, parent, "", MAX_DEPTH, &mut items);
        }
    }
    let shown = Shown::load(config, list);
    let unchanged = shown.names().iter().all(|link| items.iter().any(|item| item.link == *link))
        && items.iter().all(|item| shown.has(&item.link));
    if unchanged && !restore {
        return true;
    }
    let mut present = Vec::new();
    published(root, 0, &mut present);
    // The user may have put a bundle of the other kind here.
    present.retain(|(link, _)| sources.iter().any(|source| {
        link.strip_prefix(*source).is_some_and(|tail| tail.starts_with('/'))
            || source.strip_suffix("/Programs").is_some_and(|parent| {
                link.rsplit_once('/').is_some_and(|(dir, _)| dir == parent)
            })
    }));
    let mut ok = true;
    for (link, bundle) in present.iter().filter(|(link, _)| !items.iter().any(|item| item.link == *link)) {
        if remove(bundle) {
            if root == APPLICATIONS {
                tell_programs(bundle);
            }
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
    let mut names: Vec<String> = shown.names().iter().filter(|link| items.iter().any(|item| item.link == **link)).cloned().collect();
    for item in &items {
        if shown.has(&item.link) && !restore {
            continue;
        }
        let mut matches = present.iter().filter(|(link, _)| *link == item.link);
        if let Some((_, bundle)) = matches.next() {
            if restore && matches.next().is_none() {
                ok &= refresh_version(config, item, bundle);
            }
        } else {
            let found = read(&format!("{}/{}", config.drive_c, item.link))
                .and_then(|link| program(config, &link).map(|program| (link, program)));
            if let Some((link, program)) = found {
                if !publish(root, config, item, &link, &program) {
                    anyos_std::println!("wxe: cannot create an application for {}", item.name);
                    ok = false;
                    names.retain(|link| *link != item.link);
                    continue;
                }
            }
        }
        if !names.contains(&item.link) {
            names.push(item.link.clone());
        }
    }
    shown.save(&names) && ok
}
