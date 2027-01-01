//! Interpret version metadata in published Windows application bundles.

use alloc::string::String;

/// Match the metadata written by the Windows start menu publisher.
/// A program ID alone does not establish that the bundle is a launcher.
pub fn windows_launcher(id: &str, info: &str) -> bool {
    let field = |key| info.lines().find_map(|line| line.strip_prefix(key));
    id.strip_prefix("org.wxe.")
        .is_some_and(|suffix| !suffix.is_empty())
        && field("exec=") == Some("Launch")
        && field("wxe_link=")
            .and_then(|path| path.rsplit_once('.'))
            .is_some_and(|(stem, ext)| !stem.trim().is_empty() && ext.eq_ignore_ascii_case("lnk"))
}

/// Older WXE launchers used 1.0 for every program. A new launcher can
/// legitimately have the same value when it came from the executable.
pub fn launcher_version(windows: bool, info: &str, version: String) -> String {
    if windows && version == "1.0" && !info.lines().any(|l| l == "version_source=ProductVersion") {
        String::new()
    } else {
        version
    }
}

/// Only refresh a version from the same published launcher. A menu sync
/// writes an empty version if the new executable has no version resource.
pub fn refreshed_version(id: &str, info: &str) -> Option<String> {
    let unique = |key: &str| {
        let mut values = info.lines().filter_map(|line| {
            let (field, value) = line.split_once('=')?;
            (field.trim() == key).then_some((field, value))
        });
        let (field, value) = values.next()?;
        (field == key && values.next().is_none()).then_some(value)
    };
    if unique("id")? != id
        || unique("exec")? != "Launch"
        || unique("wxe_link")?.is_empty()
        || unique("version_source")? != "ProductVersion"
        || !windows_launcher(id, info)
    {
        return None;
    }
    Some(unique("version")?.trim().into())
}
