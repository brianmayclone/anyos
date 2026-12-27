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
pdf||/System/media/icons/document.ico\n\
zip||/System/media/icons/archive.ico\n\
tar||/System/media/icons/archive.ico\n\
gz||/System/media/icons/archive.ico\n\
7z||/System/media/icons/archive.ico\n";

/// Path for user mimetype overrides (JSON).
const USER_MIMETYPES_PATH: &str = "/System/user_mimetypes.json";

/// Check if a path refers to a .app bundle (directory ending in `.app`).
pub fn is_app_bundle(path: &str) -> bool {
    path.ends_with(".app")
}

fn collect_app_bundles_from_dir(dir: &str, out: &mut Vec<String>) {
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

    let fd = fs::open(&conf_path, 0);
    if fd == u32::MAX {
        return None;
    }
    let mut buf = [0u8; 1024];
    let n = fs::read(fd, &mut buf);
    fs::close(fd);
    if n == 0 || n == u32::MAX {
        return None;
    }

    let text = core::str::from_utf8(&buf[..n as usize]).ok()?;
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

/// A user override: extension -> preferred application path.
#[derive(Clone)]
pub struct MimeOverride {
    pub ext: String,
    pub app: String,
}

/// A collection of mimetype associations loaded from mimetypes.conf,
/// with optional user overrides from user_mimetypes.json.
#[derive(Clone)]
pub struct MimeDb {
    entries: Vec<MimeEntry>,
    overrides: Vec<MimeOverride>,
}

static mut MIME_DB_CACHE: Option<MimeDb> = None;

impl MimeDb {
    /// Load the mimetype database from /System/mimetypes.conf
    /// and user overrides from /System/user_mimetypes.json.
    pub fn load() -> Self {
        unsafe {
            if let Some(cache) = MIME_DB_CACHE.as_ref() {
                return cache.clone();
            }
        }

        let db = Self {
            entries: load_mimetypes_inner(),
            overrides: load_user_overrides(),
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

    /// Look up the application path for a file extension.
    /// User overrides take priority over system defaults.
    pub fn app_for_ext(&self, ext: &str) -> Option<&str> {
        // Check user overrides first
        if let Some(ovr) = self.overrides.iter().find(|o| o.ext.eq_ignore_ascii_case(ext)) {
            if !ovr.app.is_empty() {
                return Some(&ovr.app);
            }
        }
        // Fall back to system default
        match self.lookup(ext) {
            Some(entry) if !entry.app.is_empty() => Some(&entry.app),
            _ => None,
        }
    }

    /// Set a user override for an extension. Persists to disk.
    pub fn set_user_default(&mut self, ext: &str, app_path: &str) {
        if let Some(ovr) = self.overrides.iter_mut().find(|o| o.ext.eq_ignore_ascii_case(ext)) {
            ovr.app = String::from(app_path);
        } else {
            self.overrides.push(MimeOverride {
                ext: String::from(ext),
                app: String::from(app_path),
            });
        }
        save_user_overrides(&self.overrides);
        unsafe {
            MIME_DB_CACHE = Some(self.clone());
        }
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

/// Where a program is now that a user chose under its former name.
fn current_path(app: &str) -> &str {
    match app {
        "/Applications/anyOS Code.app" => "/Applications/anyOS Studio.app",
        _ => app,
    }
}

fn load_user_overrides() -> Vec<MimeOverride> {
    let fd = fs::open(USER_MIMETYPES_PATH, 0);
    if fd == u32::MAX {
        return Vec::new();
    }
    let mut data = Vec::new();
    let mut buf = [0u8; 512];
    loop {
        let n = fs::read(fd, &mut buf);
        if n == 0 || n == u32::MAX {
            break;
        }
        data.extend_from_slice(&buf[..n as usize]);
    }
    fs::close(fd);

    let text = match core::str::from_utf8(&data) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let json = match crate::json::Value::parse(text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };

    let mut overrides = Vec::new();
    if let Some(arr) = json["overrides"].as_array() {
        for item in arr {
            let ext = item["ext"].as_str().unwrap_or("");
            let app = item["app"].as_str().unwrap_or("");
            if !ext.is_empty() {
                overrides.push(MimeOverride {
                    ext: String::from(ext),
                    app: String::from(current_path(app)),
                });
            }
        }
    }
    overrides
}

fn save_user_overrides(overrides: &[MimeOverride]) {
    use crate::json::Value;

    let mut root = Value::new_object();
    let mut arr = Value::new_array();
    for ovr in overrides {
        let mut obj = Value::new_object();
        obj.set("ext", Value::from(ovr.ext.as_str()));
        obj.set("app", Value::from(ovr.app.as_str()));
        arr.push(obj);
    }
    root.set("overrides", arr);

    let json_str = root.to_json_string_pretty();
    let _ = fs::write_bytes(USER_MIMETYPES_PATH, json_str.as_bytes());
}
