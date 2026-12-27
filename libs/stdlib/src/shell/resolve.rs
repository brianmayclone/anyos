//! Finding the program of a command.

use crate::{env, format, fs, icons, String};

/// Search PATH env var for `cmd`. Returns the full path or None.
pub fn resolve_from_path(cmd: &str) -> Option<String> {
    let path_str = env::value("PATH")?;
    let mut stat_buf = [0u32; 7];
    for dir in path_str.split(':') {
        let dir = dir.trim();
        if dir.is_empty() {
            continue;
        }
        let candidate = format!("{}/{}", dir, cmd);
        if fs::stat(&candidate, &mut stat_buf) == 0 && stat_buf[0] == 0 {
            return Some(candidate);
        }
    }
    None
}

/// Search /Applications/ for an app bundle matching `cmd` (case-insensitive).
/// Returns the full path to the executable inside the bundle, e.g.
/// `/Applications/Notepad.app/Notepad`, or None if not found.
pub fn resolve_from_applications(cmd: &str) -> Option<String> {
    let bundle = icons::find_app_bundle_by_stem(cmd)?;
    let stem = bundle
        .rsplit('/')
        .next()
        .and_then(|name| name.strip_suffix(".app"))?;
    let candidate = format!("{}/{}", bundle, stem);
    let mut stat_buf = [0u32; 7];
    if fs::stat(&candidate, &mut stat_buf) == 0 && stat_buf[0] == 0 {
        Some(candidate)
    } else {
        None
    }
}

/// Whether a program opens its own window and may ask for permissions.
pub fn is_app(path: &str) -> bool {
    path.starts_with("/Applications/") || path.trim_end_matches('/').ends_with(".app")
}

/// Resolve command to full path (absolute, relative ./, or PATH search).
pub fn resolve_cmd_path(cmd: &str, cwd: &str) -> String {
    if cmd.starts_with('/') {
        String::from(cmd)
    } else if cmd.starts_with("./") || cmd.starts_with("../") {
        let rel = cmd.strip_prefix("./").unwrap_or(cmd);
        if cwd == "/" {
            format!("/{}", rel)
        } else {
            format!("{}/{}", cwd, rel)
        }
    } else {
        if let Some(p) = resolve_from_path(cmd) {
            return p;
        }
        if let Some(p) = resolve_from_applications(cmd) {
            return p;
        }
        // Check /System/sbin/ for admin tools (fdisk, mkfs.exfat, etc.)
        let sbin_path = format!("/System/sbin/{}", cmd);
        {
            let mut st = [0u32; 7];
            if crate::fs::stat(&sbin_path, &mut st) == 0 {
                return sbin_path;
            }
        }
        format!("/System/bin/{}", cmd)
    }
}

/// What to start for the file `path` of a command and its arguments, which
/// begin with the name. Windows programs run in WXE.
pub fn program(path: String, args: String) -> (String, String) {
    let fd = fs::open(&path, 0);
    if fd == u32::MAX {
        return (path, args);
    }
    let mut start = [0; 2];
    let n = fs::read(fd, &mut start);
    fs::close(fd);
    if n == 2 && start == *b"MZ" {
        if path.contains(" -- ") {
            // wxe takes this for the end of the path.
            crate::eprintln!("{}: Windows programs cannot start from a path with \" -- \" in it", path);
            return (path, args);
        }
        return (String::from("/System/bin/wxe"), crate::shell_line::windows_args(&path, &args));
    }
    (path, args)
}
