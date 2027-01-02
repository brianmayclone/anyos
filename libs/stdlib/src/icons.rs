//! Icon and mimetype lookup utilities.
//!
//! Provides path resolution for app icons and file type icons,
//! shared between the dock, finder, and other GUI programs.

use crate::fs;
use alloc::string::String;
use alloc::vec::Vec;

/// Base directory for app icons (.ico files).
pub const APP_ICONS_DIR: &str = "/System/media/icons/apps";

/// Default app icon (fallback when no app-specific icon exists).
pub const DEFAULT_APP_ICON: &str = "/System/media/icons/apps/default.ico";

/// Default file icon (fallback when no mimetype-specific icon exists).
pub const DEFAULT_FILE_ICON: &str = "/System/media/icons/default.ico";

/// Folder icon path.
pub const FOLDER_ICON: &str = "/System/media/icons/folder.ico";

/// Warning sign for dialogs.
pub const WARNING_ICON: &str = "/System/media/icons/system/warning.ico";

const MIMETYPES_DEFAULTS: &str = "\
# anyOS mimetype associations\n\
# Format: extension|application_path|icon_path (icon_path is optional)\n\
txt|/Applications/Notepad.app|/System/media/icons/text.ico\n\
conf|/Applications/Notepad.app|/System/media/icons/config.ico\n\
log|/Applications/Notepad.app|/System/media/icons/text.ico\n\
md|/Applications/Markdown Viewer.app|/System/media/icons/text.ico\n\
ini|/Applications/Notepad.app|/System/media/icons/config.ico\n\
c|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
cpp|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
rs|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
py|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
js|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
h|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
hpp|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
cc|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
cxx|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
cs|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
csproj|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
sln|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
slnx|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
mjs|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
cjs|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
jsx|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
ts|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
tsx|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
json|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
toml|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
yaml|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
yml|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
css|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
xml|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
sh|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
asm|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
s|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
ld|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
mk|/Applications/anyOS Studio.app|/System/media/icons/code.ico\n\
mjv|/Applications/Video Player.app|/System/media/icons/video.ico\n\
mpg|/Applications/Video Player.app|/System/media/icons/video.ico\n\
mpeg|/Applications/Video Player.app|/System/media/icons/video.ico\n\
mp4|/Applications/Video Player.app|/System/media/icons/video.ico\n\
m4v|/Applications/Video Player.app|/System/media/icons/video.ico\n\
mov|/Applications/Video Player.app|/System/media/icons/video.ico\n\
mkv|/Applications/Video Player.app|/System/media/icons/video.ico\n\
webm|/Applications/Video Player.app|/System/media/icons/video.ico\n\
h264|/Applications/Video Player.app|/System/media/icons/video.ico\n\
h265|/Applications/Video Player.app|/System/media/icons/video.ico\n\
hevc|/Applications/Video Player.app|/System/media/icons/video.ico\n\
png|/Applications/Image Viewer.app|/System/media/icons/image.ico\n\
jpg|/Applications/Image Viewer.app|/System/media/icons/image.ico\n\
jpeg|/Applications/Image Viewer.app|/System/media/icons/image.ico\n\
bmp|/Applications/Image Viewer.app|/System/media/icons/image.ico\n\
gif|/Applications/Image Viewer.app|/System/media/icons/image.ico\n\
ico|/Applications/Image Viewer.app|/System/media/icons/image.ico\n\
anypkg|/System/bin/anypkg|/System/media/icons/package.ico\n\
apk|/System/bin/axe|/System/media/icons/package.ico\n\
apks|/System/bin/axe|/System/media/icons/package.ico\n\
apkm|/System/bin/axe|/System/media/icons/package.ico\n\
xapk|/System/bin/axe|/System/media/icons/package.ico\n\
dmg|/System/bin/mxe|/System/media/icons/package.ico\n\
pkg|/System/bin/mxe|/System/media/icons/package.ico\n\
exe|/System/bin/wxe|/System/media/icons/program.ico\n\
msi|/System/bin/wxe|/System/media/icons/package.ico\n\
msix|/System/bin/wxe|/System/media/icons/package.ico\n\
appx|/System/bin/wxe|/System/media/icons/package.ico\n\
deb|/System/bin/lxe|/System/media/icons/package.ico\n\
rpm|/System/bin/lxe|/System/media/icons/package.ico\n\
appimage|/System/bin/lxe|/System/media/icons/program.ico\n\
lnk|/System/bin/wxe|/System/media/icons/program.ico\n\
eml|/Applications/anyMail.app|/System/media/icons/text.ico\n\
crt|/Applications/Settings.app|/System/media/icons/certificate.ico\n\
cer|/Applications/Settings.app|/System/media/icons/certificate.ico\n\
pem|/Applications/Settings.app|/System/media/icons/certificate.ico\n\
der|/Applications/Settings.app|/System/media/icons/certificate.ico\n\
dlib||/System/media/icons/dll.ico\n\
ttf|/Applications/Font Viewer.app|/System/media/icons/font.ico\n\
otf|/Applications/Font Viewer.app|/System/media/icons/font.ico\n\
dll||/System/media/icons/dll.ico\n\
so||/System/media/icons/dll.ico\n\
wav||/System/media/icons/audio.ico\n\
mp3||/System/media/icons/audio.ico\n\
flac||/System/media/icons/audio.ico\n\
ogg||/System/media/icons/audio.ico\n\
pdf|/Applications/anyPage.app|/System/media/icons/document.ico\n\
rtf|/Applications/anyPage.app|/System/media/icons/text.ico\n\
doc|/Applications/anyPage.app|/System/media/icons/text.ico\n\
docx|/Applications/anyPage.app|/System/media/icons/text.ico\n\
odt|/Applications/anyPage.app|/System/media/icons/text.ico\n\
docm|/Applications/anyPage.app|/System/media/icons/text.ico\n\
dotx|/Applications/anyPage.app|/System/media/icons/text.ico\n\
dot|/Applications/anyPage.app|/System/media/icons/text.ico\n\
pages|/Applications/anyPage.app|/System/media/icons/text.ico\n\
pptx|/Applications/anyPresenter.app|/System/media/icons/document.ico\n\
pptm|/Applications/anyPresenter.app|/System/media/icons/document.ico\n\
potx|/Applications/anyPresenter.app|/System/media/icons/document.ico\n\
potm|/Applications/anyPresenter.app|/System/media/icons/document.ico\n\
ppsx|/Applications/anyPresenter.app|/System/media/icons/document.ico\n\
ppsm|/Applications/anyPresenter.app|/System/media/icons/document.ico\n\
csv|/Applications/anyCal.app|/System/media/icons/table.ico\n\
tsv|/Applications/anyCal.app|/System/media/icons/table.ico\n\
xls||/System/media/icons/table.ico\n\
xlsx||/System/media/icons/table.ico\n\
xlsm||/System/media/icons/table.ico\n\
xltx||/System/media/icons/table.ico\n\
xltm||/System/media/icons/table.ico\n\
ods||/System/media/icons/table.ico\n\
ots||/System/media/icons/table.ico\n\
zip||/System/media/icons/archive.ico\n\
tar||/System/media/icons/archive.ico\n\
gz||/System/media/icons/archive.ico\n\
7z||/System/media/icons/archive.ico\n";

/// Check if a path refers to a .app bundle (directory ending in `.app`).
pub fn is_app_bundle(path: &str) -> bool {
    path.ends_with(".app")
}

/// The bundles below a folder.
pub fn collect_app_bundles_from_dir(dir: &str, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        if entry.file_type != 1 {
            continue;
        }
        let entry_name = entry.name.as_str();
        let mut path = String::from(dir);
        if !dir.ends_with('/') {
            path.push('/');
        }
        path.push_str(entry_name);

        if is_app_bundle(entry_name) {
            out.push(path);
        } else {
            collect_app_bundles_from_dir(&path, out);
        }
    }
}

/// Enumerate `.app` bundles under `/Applications`, including nested folders
/// such as `/Applications/Management`.
pub fn collect_app_bundles() -> Vec<String> {
    let mut bundles = Vec::new();
    collect_app_bundles_from_dir("/Applications", &mut bundles);
    bundles
}

/// The programs a user installed for themselves, such as Android apps.
pub fn collect_personal_app_bundles() -> Vec<String> {
    let mut bundles = Vec::new();
    if crate::process::getuid() == 0 {
        collect_app_bundles_from_dir("/System/axe/Applications", &mut bundles);
        return bundles;
    }
    let mut home = [0u8; 256];
    let len = crate::env::get("HOME", &mut home);
    if let Some(Ok(home)) = home.get(..len as usize).map(core::str::from_utf8) {
        if !home.is_empty() {
            collect_app_bundles_from_dir(&alloc::format!("{}/Applications", home), &mut bundles);
        }
    }
    bundles
}

/// Find an app bundle by its folder stem (case-insensitive).
pub fn find_app_bundle_by_stem(name: &str) -> Option<String> {
    let name_lower = name.to_ascii_lowercase();
    for bundle_path in collect_app_bundles() {
        let folder = bundle_path
            .rsplit('/')
            .next()
            .unwrap_or(bundle_path.as_str());
        let Some(stem) = folder.strip_suffix(".app") else {
            continue;
        };
        if stem.to_ascii_lowercase() == name_lower {
            return Some(bundle_path);
        }
    }
    None
}

fn app_bundle_info_value(bundle_path: &str, key: &str) -> Option<String> {
    let mut conf_path = String::from(bundle_path);
    conf_path.push_str("/Info.conf");

    // The list of file types can take several KiB.
    let text = fs::read_to_string(&conf_path).ok()?;
    for line in text.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(idx) = line.find('=') {
            let k = line[..idx].trim();
            let v = line[idx + 1..].trim();
            if k == key && !v.is_empty() {
                return Some(String::from(v));
            }
        }
    }
    None
}

/// Find an app bundle by folder stem, display name, or executable name.
///
/// This is useful for process/window tracking where the kernel-visible process
/// name can come from the bundle folder or from the executable in `Info.conf`.
pub fn find_app_bundle_by_name(name: &str) -> Option<String> {
    let name_lower = name.to_ascii_lowercase();
    for bundle_path in collect_app_bundles() {
        let folder = bundle_path
            .rsplit('/')
            .next()
            .unwrap_or(bundle_path.as_str());
        if let Some(stem) = folder.strip_suffix(".app") {
            if stem.to_ascii_lowercase() == name_lower {
                return Some(bundle_path);
            }
        }
        if app_bundle_name(&bundle_path).to_ascii_lowercase() == name_lower {
            return Some(bundle_path);
        }
        if let Some(exec) = app_bundle_info_value(&bundle_path, "exec") {
            if exec.to_ascii_lowercase() == name_lower {
                return Some(bundle_path);
            }
        }
    }
    None
}

/// Letters of a program's name that the list of processes keeps.
const PROCESS_NAME: usize = 23;

/// Like `find_app_bundle_by_name`, for a name from the list of processes, which
/// cuts off long ones. A cut name only counts if it fits a single app.
pub fn find_app_bundle_by_process_name(name: &str) -> Option<String> {
    let exact = find_app_bundle_by_name(name);
    if exact.is_some() || name.len() < PROCESS_NAME {
        return exact;
    }
    let mut fitting = collect_app_bundles().into_iter().filter(|path| {
        path.rsplit('/').next().and_then(|folder| folder.strip_suffix(".app"))
            .and_then(|stem| stem.get(..name.len()))
            .is_some_and(|start| start.eq_ignore_ascii_case(name))
    });
    let first = fitting.next()?;
    fitting.next().is_none().then_some(first)
}

/// Read the display name from a .app bundle's Info.conf.
/// Falls back to the folder name minus ".app" if Info.conf is missing or has no `name=` key.
pub fn app_bundle_name(bundle_path: &str) -> String {
    if let Some(name) = app_bundle_info_value(bundle_path, "name") {
        return name;
    }

    // Fallback: derive from folder name
    let folder = bundle_path.rsplit('/').next().unwrap_or(bundle_path);
    if let Some(name) = folder.strip_suffix(".app") {
        String::from(name)
    } else {
        String::from(folder)
    }
}

/// Derive the app icon path for a binary or .app bundle path.
///
/// For .app bundles: checks for `Icon.ico` inside the bundle directory.
/// For regular binaries: returns `/System/media/icons/apps/{basename}.ico`.
/// Falls back to `DEFAULT_APP_ICON` if no icon file exists.
pub fn app_icon_path(bin_path: &str) -> String {
    // .app bundle: look for Icon.ico inside the bundle
    if bin_path.ends_with(".app") {
        let mut path = String::from(bin_path);
        path.push_str("/Icon.ico");
        let mut stat_buf = [0u32; 7];
        if fs::stat(&path, &mut stat_buf) == 0 {
            return path;
        }
        return String::from(DEFAULT_APP_ICON);
    }

    // Path inside a .app bundle (e.g. "/Applications/Calc.app/Calc")
    if let Some(pos) = bin_path.find(".app/") {
        let bundle_dir = &bin_path[..pos + 4];
        let mut path = String::from(bundle_dir);
        path.push_str("/Icon.ico");
        let mut stat_buf = [0u32; 7];
        if fs::stat(&path, &mut stat_buf) == 0 {
            return path;
        }
        return String::from(DEFAULT_APP_ICON);
    }

    // Regular binary: /System/media/icons/apps/{basename}.ico
    let basename = match bin_path.rfind('/') {
        Some(pos) if pos + 1 < bin_path.len() => &bin_path[pos + 1..],
        _ => bin_path,
    };

    if basename.is_empty() {
        return String::from(DEFAULT_APP_ICON);
    }

    let mut path = String::from(APP_ICONS_DIR);
    path.push('/');
    path.push_str(basename);
    path.push_str(".ico");

    // Check if the file exists
    let mut stat_buf = [0u32; 7];
    if fs::stat(&path, &mut stat_buf) == 0 {
        path
    } else {
        String::from(DEFAULT_APP_ICON)
    }
}

/// Picture of a file or folder as Finder and the file pickers show it: the
/// program's own icon, the folder or the icon of the file type.
pub fn entry_icon_path(path: &str, is_dir: bool, types: &MimeDb) -> String {
    if is_dir && !path.ends_with(".app") {
        return String::from(FOLDER_ICON);
    }
    let own = app_icon_path(path);
    if is_dir || own != DEFAULT_APP_ICON {
        return own;
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((_, ext)) => String::from(types.icon_for_ext(ext)),
        None => String::from(DEFAULT_FILE_ICON),
    }
}

/// A parsed mimetype association entry.
#[derive(Clone)]
pub struct MimeEntry {
    pub ext: String,
    pub app: String,
    pub icon_path: String,
}

/// The file types anyOS knows, with their icons and the program that opens
/// them on a fresh system. What counts for the user is in confd, see `libopen`.
#[derive(Clone)]
pub struct MimeDb {
    entries: Vec<MimeEntry>,
}

static mut MIME_DB_CACHE: Option<MimeDb> = None;

impl MimeDb {
    pub fn load() -> Self {
        unsafe {
            if let Some(cache) = MIME_DB_CACHE.as_ref() {
                return cache.clone();
            }
        }

        let db = Self {
            entries: load_mimetypes_inner(),
        };

        unsafe {
            MIME_DB_CACHE = Some(db.clone());
        }

        db
    }

    /// Look up a mimetype entry by file extension (e.g. "txt", "png").
    pub fn lookup(&self, ext: &str) -> Option<&MimeEntry> {
        self.entries.iter().find(|e| e.ext.eq_ignore_ascii_case(ext))
    }

    /// Look up the icon path for a file extension.
    /// Returns the mimetype icon path if found, otherwise `DEFAULT_FILE_ICON`.
    pub fn icon_for_ext(&self, ext: &str) -> &str {
        match self.lookup(ext) {
            Some(entry) if !entry.icon_path.is_empty() => &entry.icon_path,
            _ => DEFAULT_FILE_ICON,
        }
    }

    /// The program for an ending on a fresh system.
    pub fn app_for_ext(&self, ext: &str) -> Option<&str> {
        self.lookup(ext).map(|entry| entry.app.as_str()).filter(|app| !app.is_empty())
    }

    pub fn entries(&self) -> &[MimeEntry] {
        &self.entries
    }
}

fn load_mimetypes_inner() -> Vec<MimeEntry> {
    let text = String::from(MIMETYPES_DEFAULTS);

    let mut entries = Vec::new();
    for line in text.as_str().split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(sep) = line.find('|') {
            let ext = line[..sep].trim();
            let rest = &line[sep + 1..];
            let (app, icon_path) = if let Some(sep2) = rest.find('|') {
                (rest[..sep2].trim(), rest[sep2 + 1..].trim())
            } else {
                (rest.trim(), "")
            };
            if !ext.is_empty() {
                entries.push(MimeEntry {
                    ext: String::from(ext),
                    app: String::from(app),
                    icon_path: String::from(icon_path),
                });
            }
        }
    }
    entries
}
