//! Only supported launch profiles have Finder entries. Keep the executable
//! and metadata independent of both catalog strings and APK contents.
use crate::session::Accepted;
use super::{directory, info, read, Result, AEGIS, TWO_FAS};
use anyos_std::{format, fs, println, process, String, Vec};

const LAUNCHER: &str = "/System/bin/axelaunch";
const BUNDLE_FILES: [&str; 5] = ["Launch", "Info.conf", "Icon.ico", "Opens", "Shares"];

/// Largest `Info.conf`. The list of file types can be long.
const INFO: usize = 16 << 10;

fn applications(store: &str) -> Option<String> {
    if process::getuid() == 0 {
        return Some("/System/axe/Applications".into());
    }
    let home = store.strip_suffix("/.axe-store")?;
    (!home.is_empty() && home.len() <= 180).then(|| format!("{home}/Applications"))
}

/// What the window of an app needs, and the app with it: a program started by an
/// entry has no other rights. The user is asked at the first start. The camera
/// and the microphone need consent for every recording as well.
const RIGHTS: &str = "capabilities=filesystem,network,audio,camera,display,dll,event,thread,pipe,shm,process";

fn metadata(id: &str) -> Option<(&'static str, String)> {
    let (name, version) = match id {
        TWO_FAS => ("2FAS Auth", "6.1.0"),
        AEGIS => ("Aegis", "3.4.3"),
        _ => {
            let g = super::game::find(id)?;
            (g.title, g.version)
        }
    };
    Some((name,format!("id=org.anyos.axe.{id}\nname={name}\nexec=Launch\nversion={version}\n{RIGHTS}\naxe_package={id}\n")))
}

fn icon(id: &str) -> Vec<u8> {
    ico(&if super::game::find(id).is_some() {
        crate::play::game_icon()
    } else {
        crate::play::icon_pixels(true)
    })
}

/// One 128 px, 32 bit bottom-up icon with a one-bit transparency mask.
fn ico(pixels: &[u8]) -> Vec<u8> {
    let mut ico = anyos_std::vec![0, 0, 1, 0, 1, 0, 128, 128, 0, 0, 1, 0, 32, 0];
    for field in [
        40u32 + 65536 + 2048,
        22,
        40,
        128,
        256,
        1 | (32 << 16),
        0,
        65536,
        0,
        0,
        0,
        0,
    ] {
        ico.extend_from_slice(&field.to_le_bytes());
    }
    for row in pixels.chunks_exact(512).rev() {
        ico.extend_from_slice(row);
    }
    for row in pixels.chunks_exact(512).rev() {
        for group in row.chunks_exact(32) {
            let mut mask = 0u8;
            for pixel in group.chunks_exact(4) {
                mask = (mask << 1) | u8::from(pixel[3] == 0);
            }
            ico.push(mask);
        }
    }
    ico
}

fn folder(path: &str) -> bool {
    info(path).is_some_and(|s| s[0] == 1 && s[2] & 1 == 0)
}

/// Package an application folder opens, if AXE created it.
fn opens(path: &str) -> Option<String> {
    if !folder(path) {
        return None;
    }
    let text = String::from_utf8(read(&format!("{path}/Info.conf"), INFO).ok()?).ok()?;
    let id = text.lines().find_map(|l| l.strip_prefix("axe_package="))?;
    text.starts_with("id=org.anyos.axe.").then(|| id.into())
}

/// Delete an own shortcut, unless the user keeps other files in it.
fn discard(path: &str) {
    let plain = fs::read_dir(path).is_ok_and(|items| {
        items.into_iter().all(|e| {
            matches!(e.name.as_str(), "." | "..") || !e.is_dir() && !e.is_symlink && BUNDLE_FILES.contains(&e.name.as_str())
        })
    });
    if plain {
        clear(path);
    }
}

/// Remove every shortcut to a package.
pub(crate) fn drop_entry(store: &str, id: &str) {
    let Some(dir) = applications(store).filter(|d| folder(d)) else { return };
    let Ok(items) = fs::read_dir(&dir) else { return };
    for item in items {
        let path = format!("{dir}/{}", item.name);
        if item.name.ends_with(".app") && opens(&path).as_deref() == Some(id) {
            discard(&path);
        }
    }
}

/// The shortcut to a package.
fn entry_of(store: &str, id: &str) -> Option<String> {
    let dir = applications(store).filter(|d| folder(d))?;
    fs::read_dir(&dir).ok()?.into_iter()
        .filter(|item| item.name.ends_with(".app"))
        .map(|item| format!("{dir}/{}", item.name))
        .find(|path| opens(path).as_deref() == Some(id))
}

/// The icon file in the shortcut to a package.
pub(crate) fn icon_of(store: &str, id: &str) -> Option<String> {
    entry_of(store, id).map(|path| format!("{path}/Icon.ico"))
}

/// Entries of earlier versions left out rights, so their apps had neither sound
/// nor a network. Returns the entry if it was one and is correct now.
pub(crate) fn renew(store: &str, id: &str) -> Option<String> {
    let entry = entry_of(store, id)?;
    let path = format!("{entry}/Info.conf");
    let text = String::from_utf8(read(&path, INFO).ok()?).ok()?;
    if text.lines().any(|line| line == RIGHTS) {
        return None;
    }
    let mut new = String::new();
    for line in text.lines() {
        new.push_str(if line.starts_with("capabilities=") { RIGHTS } else { line });
        new.push('\n');
    }
    fs::write_bytes(&path, new.as_bytes()).ok()?;
    println!("AXE_ENTRY_RENEWED {}", id);
    Some(entry)
}

/// Note which files an app takes, for the Finder. The line `opens=` of the
/// `Info.conf` is for all programs, see docs/file-types.md.
fn accepts(entry: &str, files: &Accepted) -> bool {
    let shares = &files.shares;
    let shares = if shares.iter().all(String::is_empty) { String::new() } else { format!("{}\n{}", shares[0], shares[1]) };
    let note = |name: &str, list: &str| {
        let path = format!("{entry}/{name}");
        let old = read(&path, 32 * 1024).unwrap_or_default();
        old == list.as_bytes() || if list.is_empty() { fs::unlink(&path) == 0 } else { fs::write_bytes(&path, list.as_bytes()).is_ok() }
    };
    let path = format!("{entry}/Info.conf");
    let Some(old) = read(&path, INFO).ok().and_then(|bytes| String::from_utf8(bytes).ok()) else { return false };
    let mut new = String::new();
    for line in old.lines().filter(|line| !line.starts_with("opens=")) {
        new.push_str(line);
        new.push('\n');
    }
    if !files.types.is_empty() {
        new.push_str(&format!("opens={}\n", files.types));
    }
    (new == old || fs::write_bytes(&path, new.as_bytes()).is_ok()) && note("Opens", &files.opens) && note("Shares", &shares)
}

/// Apps installed by earlier versions only have the list for the Finder.
pub(crate) fn complete(store: &str) {
    let Some(dir) = applications(store).filter(|d| folder(d)) else { return };
    for item in fs::read_dir(&dir).into_iter().flatten().filter(|item| item.name.ends_with(".app")) {
        let entry = format!("{dir}/{}", item.name);
        if opens(&entry).is_none() {
            continue;
        }
        let path = format!("{entry}/Info.conf");
        let text = |path: &str| read(path, 32 << 10).ok().and_then(|bytes| String::from_utf8(bytes).ok());
        let (Some(info), Some(list)) = (text(&path), text(&format!("{entry}/Opens"))) else { continue };
        if list.is_empty() || info.lines().any(|line| line.starts_with("opens=")) {
            continue;
        }
        let types: Vec<String> = list.split(',').map(|e| if e == "*" { e.into() } else { format!(".{e}") }).collect();
        if fs::write_bytes(&path, format!("{info}opens={}\n", types.join(" ")).as_bytes()).is_ok() {
            registered(&entry);
            println!("AXE_ENTRY_TYPES {}", item.name);
        }
    }
}

/// An app takes other files than before, for example since it is set up.
pub(crate) fn accept(store: &str, id: &str, files: &Accepted) {
    if let Some(entry) = entry_of(store, id) {
        accepts(&entry, files);
        registered(&entry);
        println!("AXE_ENTRY_FILES {}", id);
    }
}

/// Create the shortcut of an installed app under its own name and icon. The
/// Finder offers it for files with the types in `files`.
pub(crate) fn add(store: &str, app: &crate::apps::Record, pixels: Option<&[u8]>, files: &Accepted) -> core::result::Result<(), String> {
    const FAILED: &str = "The app is installed, but its entry in Applications could not be created.";
    let dir = applications(store).ok_or(FAILED)?;
    directory(&dir)?;
    drop_entry(store, &app.id);
    // The title is the app's own text: keep it a plain file name.
    let name: String = app.title.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let name = name.trim().trim_matches('.').trim();
    let name = if name.is_empty() { app.id.as_str() } else { name };
    let mut path = format!("{dir}/{name}.app");
    if info(&path).is_some() {
        path = format!("{dir}/{name} ({}).app", app.id);
    }
    let meta = format!(
        "id=org.anyos.axe.{0}\nname={name}\nexec=Launch\nversion={1}\n{RIGHTS}\naxe_package={0}\n",
        app.id, app.version
    );
    let launcher = read(LAUNCHER, 512 * 1024)?;
    let stage = format!("{dir}/.axe-{}", process::getpid());
    if info(&path).is_some() || info(&stage).is_some() || fs::mkdir(&stage) != 0 {
        return Err(FAILED.into());
    }
    let entry = format!("{stage}/Launch");
    let icon = pixels.map_or_else(|| ico(&crate::play::icon_pixels(true)), ico);
    if fs::write_bytes(&entry, &launcher).is_ok()
        && fs::chmod(&entry, 0xF11) == 0
        && fs::write_bytes(&format!("{stage}/Info.conf"), meta.as_bytes()).is_ok()
        && fs::write_bytes(&format!("{stage}/Icon.ico"), &icon).is_ok()
        && accepts(&stage, files)
        && fs::rename(&stage, &path) == 0
    {
        registered(&path);
        println!("AXE_FINDER_PUBLISHED {}", app.id);
        return Ok(());
    }
    clear(&stage);
    Err(FAILED.into())
}

fn owned(path: &str, meta: &str) -> bool {
    info(path).is_some_and(|s| s[0] == 1 && s[2] & 1 == 0)
        && read(&format!("{path}/Info.conf"), INFO).is_ok_and(|bytes| bytes == meta.as_bytes())
}

fn clear(path: &str) {
    for name in BUNDLE_FILES {
        let _ = fs::unlink(&format!("{path}/{name}"));
    }
    let _ = fs::unlink(path);
    registered(path);
}

/// The list of programs that open files, see docs/file-types.md, reads this entry again.
fn registered(entry: &str) {
    if entry.ends_with(".app") && !libopen::registry::refresh(entry) {
        println!("AXE_ENTRY_UNLISTED {}", entry);
    }
}

pub(super) fn remove(store: &str, id: &str) {
    let (Some(dir), Some((name, meta))) = (applications(store), metadata(id)) else {
        return;
    };
    if !info(&dir).is_some_and(|s| s[0] == 1 && s[2] & 1 == 0) {
        return;
    }
    let path = format!("{dir}/{name}.app");
    if !owned(&path, &meta) {
        return;
    }
    let Ok(items) = fs::read_dir(&path) else {
        return;
    };
    if items
        .into_iter()
        .any(|e| e.is_dir() || e.is_symlink || !BUNDLE_FILES.contains(&e.name.as_str()))
    {
        return;
    }
    clear(&path);
}

pub(super) fn publish(store: &str, id: &str) -> Result<()> {
    let Some((name, meta)) = metadata(id) else {
        return Ok(());
    };
    let dir = applications(store).ok_or("Application folder unavailable")?;
    directory(&dir)?;
    let path = format!("{dir}/{name}.app");
    if info(&path).is_some() {
        return if owned(&path, &meta) {
            Ok(())
        } else {
            Err("Existing application preserved")
        };
    }
    let launcher = read(LAUNCHER, 512 * 1024)?;
    let stage = format!("{dir}/.axe-{}", process::getpid());
    if launcher.is_empty() || info(&stage).is_some() || fs::mkdir(&stage) != 0 {
        return Err("Cannot stage Finder application");
    }
    let entry = format!("{stage}/Launch");
    let ready = fs::write_bytes(&entry, &launcher).is_ok()
        && fs::chmod(&entry, 0xF11) == 0
        && read(&entry, launcher.len()).is_ok_and(|bytes| bytes == launcher)
        && fs::write_bytes(&format!("{stage}/Info.conf"), meta.as_bytes()).is_ok()
        && fs::write_bytes(&format!("{stage}/Icon.ico"), &icon(id)).is_ok();
    if ready && info(&path).is_none() && fs::rename(&stage, &path) == 0 {
        anyos_std::println!("AXE_FINDER_PUBLISHED {}", id);
        return Ok(());
    }
    clear(&stage);
    Err("Cannot publish Finder application")
}
