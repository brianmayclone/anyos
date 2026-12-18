//! Package-private x64 library lookup. Only participating PE images and
//! their own package's declared Common Files directories are eligible.
//! Never register these directories as process-global or system PATH entries.
extern crate alloc;
#[cfg(not(test))]
use alloc::format;
use alloc::{string::String, vec::Vec};

fn component(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && !s.ends_with(['.', ' '])
        && !s.contains(['/', '\\', ':', '<', '>', '&', '*', '?', '"', '|'])
        && !s.chars().any(char::is_control)
}

#[derive(Default)]
struct Manifest {
    app: bool,
    namespace: bool,
    invalid: bool,
    dirs: Vec<String>,
}

impl Manifest {
    // Support literal entries emitted by the App-V publisher. Do not
    // expand XML entities or accept paths relative to the working directory.
    fn line(&mut self, line: &str, image: &str) {
        let line = line.trim();
        // Unsupported markup must never supply paths from comments or CDATA.
        if line.contains("<!") || line.contains("<?") || line.len() > 2047 {
            self.invalid = true;
            return;
        }
        if line.starts_with("<Package ") {
            self.namespace =
                line.contains(r#"xmlns:appv="http://schemas.microsoft.com/appv/2010/manifest""#);
        }
        if let Some(path) = line
            .strip_prefix(r"<appv:ApplicationPath>[{AppVPackageRoot}]\")
            .and_then(|s| s.strip_suffix("</appv:ApplicationPath>"))
        {
            self.app |= path.eq_ignore_ascii_case(image);
        }
        let Some(path) = line
            .strip_prefix(r"<appv:Win64>[{ProgramFilesCommonX64}]\")
            .and_then(|s| s.strip_suffix("</appv:Win64>"))
        else {
            return;
        };
        let Some((dir, file)) = path.rsplit_once('\\') else {
            return;
        };
        if !component(file)
            || !file.to_ascii_lowercase().ends_with(".dll")
            || dir.len() > 512
            || !dir.split('\\').all(component)
            || self.dirs.len() >= 16
            || self.dirs.iter().any(|d| d.eq_ignore_ascii_case(dir))
        {
            return;
        }
        self.dirs.push(String::from(dir));
    }
}

#[cfg(not(test))]
fn regular(path: &str) -> Option<u64> {
    use crate::fs::{file::FileType, permissions, vfs};
    // A package must not redirect library lookup through a linked parent.
    let mut parent = path;
    while let Some((dir, _)) = parent.rsplit_once('/') {
        if dir == super::WXE_DRIVE_C_ROOT {
            break;
        }
        if dir.is_empty() || vfs::lstat(dir).ok()?.is_symlink {
            return None;
        }
        parent = dir;
    }
    let st = vfs::lstat(path).ok()?;
    if st.is_symlink
        || st.file_type != FileType::Regular
        || !permissions::check_permission(st.uid, st.gid, st.mode, permissions::PERM_READ)
    {
        return None;
    }
    Some(st.size)
}

#[cfg(not(test))]
fn discover(app: &str, image: &str) -> Option<Vec<String>> {
    use crate::fs::{file::FileFlags, vfs};
    const BASE: &str = "/System/var/wxe/drive_c/Program Files/";
    if !app.get(..BASE.len())?.eq_ignore_ascii_case(BASE) {
        return None;
    }
    let (package, relative) = app[BASE.len()..].split_once('/')?;
    let (root, sub) = relative.split_once('/')?;
    if !component(package) || !root.eq_ignore_ascii_case("root") || !sub.split('/').all(component) {
        return None;
    }
    let exe = image.rsplit(['/', '\\']).next()?;
    if !component(exe) {
        return None;
    }
    let image = format!("{}\\{}", sub.replace('/', "\\"), exe);
    let base = format!("{BASE}{package}");
    let path = format!("{base}/AppXManifest.xml");
    let size = regular(&path)?;
    if size == 0 || size > 8 * 1024 * 1024 {
        return None;
    }
    let fd = vfs::open(&path, FileFlags::READ_ONLY).ok()?;
    let mut manifest = Manifest::default();
    let mut buf = alloc::vec![0u8; 32768];
    let mut line = Vec::with_capacity(2048);
    let mut left = size as usize;
    while left != 0 {
        let n = left.min(buf.len());
        let Ok(n) = vfs::read(fd, &mut buf[..n]) else {
            break;
        };
        if n == 0 {
            break;
        }
        left -= n;
        for &byte in &buf[..n] {
            if byte == b'\n' {
                if let Ok(text) = core::str::from_utf8(&line) {
                    manifest.line(text, &image);
                } else {
                    manifest.invalid = true;
                }
                line.clear();
            } else if line.len() < 2048 {
                line.push(byte);
            }
        }
    }
    let _ = vfs::close(fd);
    manifest.line(core::str::from_utf8(&line).ok()?, &image);
    if left != 0 || manifest.invalid || !manifest.app || !manifest.namespace {
        return None;
    }
    Some(
        manifest
            .dirs
            .into_iter()
            .map(|dir| {
                format!(
                    "{base}/root/vfs/ProgramFilesCommonX64/{}",
                    dir.replace('\\', "/")
                )
            })
            .chain(core::iter::once(format!("{base}/root/vfs/System")))
            .collect(),
    )
}

#[cfg(not(test))]
pub(super) fn find(pd: u64, app: &str, dll: &str) -> Option<String> {
    use super::WXE_PROCESSES;
    if !component(dll)
        || !dll.ends_with(".dll")
        || dll == "ntdll.dll"
        || dll.starts_with("api-ms-")
        || dll.starts_with("ext-ms-")
    {
        return None;
    }
    // load_plugin serializes lookups. Release the process table before I/O.
    let (dirs, image) = {
        let table = WXE_PROCESSES.lock();
        let process = table.iter().find(|p| p.pd == pd)?;
        (process.package_dirs.clone(), process.image_path.clone())
    };
    let dirs = match dirs {
        Some(dirs) => dirs,
        None => {
            let dirs = discover(app, &image).unwrap_or_default();
            let mut table = WXE_PROCESSES.lock();
            table.iter_mut().find(|p| p.pd == pd)?.package_dirs = Some(dirs.clone());
            dirs
        }
    };
    let mut found = None;
    for dir in dirs {
        let path = format!("{dir}/{dll}");
        if regular(&path).is_none() {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(path);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_declared_common_files() {
        let mut m = Manifest::default();
        for line in [
            r#"<Package xmlns:appv="http://schemas.microsoft.com/appv/2010/manifest">"#,
            r"<appv:ApplicationPath>[{AppVPackageRoot}]\Editor\Test.EXE</appv:ApplicationPath>",
            r"<appv:Win64>[{ProgramFilesCommonX64}]\Acme Shared\Lib.dll</appv:Win64>",
            r"<appv:Win64>[{ProgramFilesCommonX64}]\ACME SHARED\Other.dll</appv:Win64>",
            r"<appv:Win32>[{ProgramFilesCommonX86}]\Wrong\Lib.dll</appv:Win32>",
            r"<appv:Win64>[{ProgramFilesCommonX64}]\..\Outside\Lib.dll</appv:Win64>",
            r"<appv:Win64>[{ProgramFilesCommonX64}]\C:\Outside\Lib.dll</appv:Win64>",
        ] {
            m.line(line, r"editor\test.exe");
        }
        assert!(m.namespace && m.app && !m.invalid);
        assert_eq!(m.dirs, ["Acme Shared"]);
    }
    #[test]
    fn unrelated_images_and_unsupported_markup() {
        let mut m = Manifest::default();
        m.line(
            r"<appv:ApplicationPath>[{AppVPackageRoot}]\Another.exe</appv:ApplicationPath>",
            "test.exe",
        );
        assert!(!m.app);
        m.line("<!--", "test.exe");
        assert!(m.invalid);
    }
}
