//! Older updaters replace files but cannot retire installed apps. Run before
//! services and login, when no interactive session is modifying these paths.
//! The private archive is outside both the executable path and app discovery.
//! Never traverse a guest image or remove any files, even on a retry.

use anyos_std::{format, fs, println, String, Vec};

const ARCHIVE: &str = "/System/.retired-asl-v1";
const DONE: &str = "/System/.retired-asl-v1/complete";
const SERVICE: &[u8] = b"exec=/System/bin/asld\nargs=\ndepends=confd\nstartup_timeout_ms=5000\n";
const PROGRAMS: &[&str] = &[
    "aslctl",
    "asld",
    "aslconsoled",
    "aslfsd",
    "aslnetd",
    "aslobsd",
];

pub(crate) fn metadata(path: &str) -> Result<Option<[u32; 7]>, ()> {
    let mut st = [0; 7];
    match fs::lstat_result(path, &mut st) {
        Ok(_) => Ok(Some(st)),
        Err(anyos_std::error::Error::NotFound) => Ok(None),
        Err(_) => Err(()),
    }
}

pub(crate) fn directory(path: &str) -> Result<bool, ()> {
    Ok(metadata(path)?.is_some_and(|s| s[0] == 1 && s[2] == 0 && s[3] == 0))
}

pub(crate) fn regular_size(path: &str) -> Result<Option<usize>, ()> {
    Ok(metadata(path)?
        .filter(|s| s[0] == 0 && s[2] == 0 && s[3] == 0)
        .map(|s| s[1] as usize))
}

// Do not treat an unrelated application, a local replacement, or a link
// under the same name as a system package.
pub(crate) fn stock_file(path: &str, max: usize, matches: impl FnOnce(&[u8]) -> bool) -> Result<bool, ()> {
    let Some(size) = regular_size(path)? else {
        return Ok(false);
    };
    if size == 0 || size > max {
        return Ok(false);
    }
    let bytes = fs::read_to_vec(path).map_err(|_| ())?;
    if bytes.len() != size {
        return Err(());
    }
    Ok(matches(&bytes))
}

fn candidates() -> Result<Vec<(String, String)>, ()> {
    let mut items = Vec::new();
    if directory("/Applications")? {
        for (name, id) in [
            ("ASL Manager", "com.anyos.aslmanager"),
            ("ASL Console", "com.anyos.aslconsole"),
        ] {
            let path = format!("/Applications/{name}.app");
            if !directory(&path)? || regular_size(&format!("{path}/{name}"))?.is_none() {
                continue;
            }
            if stock_file(&format!("{path}/Info.conf"), 4096, |data| {
                let Ok(info) = core::str::from_utf8(data) else {
                    return false;
                };
                let mut ids = info.lines().filter_map(|s| s.strip_prefix("id="));
                let mut execs = info.lines().filter_map(|s| s.strip_prefix("exec="));
                ids.next() == Some(id)
                    && ids.next().is_none()
                    && execs.next() == Some(name)
                    && execs.next().is_none()
            })? {
                items.push((path, format!("{name}.app")));
            }
        }
    }
    if directory("/System/bin")? {
        for &name in PROGRAMS {
            let path = format!("/System/bin/{name}");
            let signature = if name == "aslctl" {
                String::from("aslctl - control ASL distros")
            } else {
                format!("{name}: ready (pipe='")
            };
            if stock_file(&path, 4 << 20, |bytes| {
                bytes
                    .windows(signature.len())
                    .any(|part| part == signature.as_bytes())
            })? {
                items.push((path, String::from(name)));
            }
        }
    }
    let path = "/System/etc/svc/asld";
    if directory("/System/etc")?
        && directory("/System/etc/svc")?
        && stock_file(path, SERVICE.len(), |bytes| bytes == SERVICE)?
    {
        items.push((String::from(path), String::from("asld.conf")));
    }
    Ok(items)
}

fn archive() -> Result<(), ()> {
    if !directory("/System")?
        || (metadata(ARCHIVE)?.is_some() && !directory(ARCHIVE)?)
        || metadata(DONE)?.is_some()
    {
        return Ok(());
    }
    let items = candidates()?;
    if items.is_empty() && !directory(ARCHIVE)? {
        return Ok(()); // A clean image requires no migration writes.
    }
    if !directory(ARCHIVE)? && fs::mkdir(ARCHIVE) != 0 {
        return Err(());
    }
    if !items.is_empty() {
        // rename may replace its destination. Use a new or empty directory so
        // earlier backups survive interrupted boots and storage failures.
        let batch = (0..32)
            .map(|i| format!("{ARCHIVE}/save-{i}"))
            .find(|path| {
                fs::mkdir(path) == 0
                    || (directory(path) == Ok(true) && fs::readdir(path, &mut [0; 512]) == 0)
            })
            .ok_or(())?;
        for (source, name) in items {
            let target = format!("{batch}/{name}");
            if metadata(&target)?.is_some() || fs::rename(&source, &target) != 0 {
                return Err(());
            }
        }
    }
    fs::sync();
    if fs::mkdir(DONE) != 0 {
        return Err(());
    }
    fs::sync();
    Ok(())
}

pub fn migrate(recovering: bool) {
    // Even successful recovery can leave this new init running older files.
    if !recovering && archive().is_err() {
        println!("init: ASL retirement incomplete, retrying on next boot");
    }
}
