//! Only supported launch profiles have Finder entries. Keep the executable
//! and metadata independent of both catalog strings and APK contents.
use super::{directory, info, read, Result, AEGIS, TWO_FAS};
use anyos_std::{format, fs, process, String, Vec};

const LAUNCHER: &str = "/System/bin/axelaunch";
const BUNDLE_FILES: [&str; 3] = ["Launch", "Info.conf", "Icon.ico"];

fn applications(store: &str) -> Option<String> {
    if process::getuid() == 0 {
        return Some("/System/axe/Applications".into());
    }
    let home = store.strip_suffix("/.axe-store")?;
    (!home.is_empty() && home.len() <= 180).then(|| format!("{home}/Applications"))
}

fn metadata(id: &str) -> Option<(&'static str, String)> {
    let (name, version) = match id {
        TWO_FAS => ("2FAS Auth", "6.1.0"),
        AEGIS => ("Aegis", "3.4.3"),
        _ => {
            let g = super::game::find(id)?;
            (g.title, g.version)
        }
    };
    Some((name,format!("id=org.anyos.axe.{id}\nname={name}\nexec=Launch\nversion={version}\ncapabilities=filesystem,display,dll,event,thread,pipe,shm,process\naxe_package={id}\n")))
}

fn icon(id: &str) -> Vec<u8> {
    // One 128 px, 32 bit bottom-up icon with a one-bit transparency mask.
    let pixels = if super::game::find(id).is_some() {
        crate::play::game_icon()
    } else {
        crate::play::icon_pixels(true)
    };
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

fn owned(path: &str, meta: &str) -> bool {
    info(path).is_some_and(|s| s[0] == 1 && s[2] & 1 == 0)
        && read(&format!("{path}/Info.conf"), 1024).is_ok_and(|bytes| bytes == meta.as_bytes())
}

fn clear(path: &str) {
    for name in BUNDLE_FILES {
        let _ = fs::unlink(&format!("{path}/{name}"));
    }
    let _ = fs::unlink(path);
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
        && fs::chmod(&entry, 0o755) == 0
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
