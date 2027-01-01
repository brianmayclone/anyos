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

/// The library directories of the package that a program belongs to, and
/// whether one of them holds a complete riched20.dll.
#[cfg(not(test))]
pub(crate) fn of_program(app: &str, image: &str) -> (Vec<String>, bool) {
    let dirs = discover(app, image).unwrap_or_default();
    let rich_edit = dirs.iter().any(|dir| regular(&format!("{dir}/riched20.dll")).is_some());
    (dirs, rich_edit)
}

/// The library directories of the package of a process, read once.
#[cfg(not(test))]
fn directories(pd: u64, app: &str) -> Option<Vec<String>> {
    use super::WXE_PROCESSES;
    // Release the process table before I/O.
    let (dirs, image) = {
        let table = WXE_PROCESSES.lock();
        let process = table.iter().find(|p| p.pd == pd)?;
        (process.package_dirs.clone(), process.image_path.clone())
    };
    if let Some(dirs) = dirs {
        return Some(dirs);
    }
    let dirs = discover(app, &image).unwrap_or_default();
    let mut table = WXE_PROCESSES.lock();
    table.iter_mut().find(|p| p.pd == pd)?.package_dirs = Some(dirs.clone());
    Some(dirs)
}

/// The folder of a package that stands for a path below drive C, and the rest
/// of that path. The longer Windows folders come first.
fn virtual_folder(path: &str) -> Option<(&'static str, &str)> {
    const FOLDERS: [(&str, &str); 6] = [
        ("/Program Files/Common Files/", "ProgramFilesCommonX64"),
        ("/Program Files (x86)/Common Files/", "ProgramFilesCommonX86"),
        ("/Program Files/", "ProgramFilesX64"),
        ("/Program Files (x86)/", "ProgramFilesX86"),
        ("/Windows/System32/", "System"),
        ("/Windows/SysWOW64/", "SystemX86"),
    ];
    FOLDERS.iter().find_map(|(real, name)| {
        let start = path.get(..real.len())?;
        (start.eq_ignore_ascii_case(real) && path.len() > real.len()).then(|| (*name, &path[real.len()..]))
    })
}

/// A program of a package also sees the files that the package keeps for the
/// folders of Windows. A file that is really there comes first.
#[cfg(not(test))]
pub(super) fn view(native: String) -> String {
    use crate::fs::vfs;
    use super::{WXE_DRIVE_C_ROOT, WXE_PROCESSES};
    let Some((folder, rest)) = native.strip_prefix(WXE_DRIVE_C_ROOT).and_then(virtual_folder) else {
        return native;
    };
    if !matches!(vfs::lstat(&native), Err(vfs::FsError::NotFound)) {
        return native;
    }
    let Some(pd) = super::current_process_pd() else { return native };
    let app = {
        let table = WXE_PROCESSES.lock();
        table.iter().find(|p| p.pd == pd).map(|p| p.app_dir.clone())
    };
    let base = app.and_then(|app| directories(pd, &app))
        .and_then(|dirs| Some(String::from(dirs.last()?.strip_suffix("/System")?)));
    let Some(base) = base else { return native };
    let inside = format!("{base}/{folder}/{rest}");
    match vfs::lstat(&inside) {
        Ok(st) if !st.is_symlink => inside,
        _ => native,
    }
}

/// These libraries of WXE only stand for the window classes of USER32 and have
/// no text services. They must not hide the complete library of a package.
#[cfg(not(test))]
pub(super) fn instead_of_system(pd: u64, app: &str, dll: &str) -> Option<String> {
    if app.is_empty() || !matches!(dll, "riched20.dll" | "msftedit.dll") {
        return None;
    }
    find(pd, app, dll)
}

/// The file a package has in its own System32
#[cfg(not(test))]
pub(super) fn system_file(pd: u64, app: &str, dll: &str) -> Option<String> {
    let path = find(pd, app, dll)?;
    let folder = path.strip_suffix(dll)?.to_ascii_lowercase();
    folder.ends_with("/vfs/system/").then_some(path)
}

#[cfg(not(test))]
pub(super) fn find(pd: u64, app: &str, dll: &str) -> Option<String> {
    if !component(dll)
        || !dll.ends_with(".dll")
        || dll == "ntdll.dll"
        || dll.starts_with("api-ms-")
        || dll.starts_with("ext-ms-")
    {
        return None;
    }
    // load_plugin serializes lookups.
    let dirs = directories(pd, app)?;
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
    fn folders_of_windows() {
        assert_eq!(virtual_folder("/program files/common files/A/b.dll"), Some(("ProgramFilesCommonX64", "A/b.dll")));
        assert_eq!(virtual_folder("/Program Files (x86)/A/b.dll"), Some(("ProgramFilesX86", "A/b.dll")));
        assert_eq!(virtual_folder("/Windows/System32/x.ocx"), Some(("System", "x.ocx")));
        assert_eq!(virtual_folder("/Program Files/"), None);
        assert_eq!(virtual_folder("/Users/Default/x"), None);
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
