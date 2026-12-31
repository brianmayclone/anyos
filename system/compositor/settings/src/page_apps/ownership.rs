//! Distinguish menu shortcuts from bundles owned by an installed package.

use alloc::string::String;
use anyos_std::json::Value;

/// Match the metadata written by the Windows start menu publisher.
/// A program ID alone does not establish that the bundle is a launcher.
pub(super) fn windows_launcher(id: &str, info: &str) -> bool {
    let field = |key| info.lines().find_map(|line| line.strip_prefix(key));
    id.strip_prefix("org.wxe.")
        .is_some_and(|suffix| !suffix.is_empty())
        && field("exec=") == Some("Launch")
        && field("wxe_link=")
            .and_then(|path| path.rsplit_once('.'))
            .is_some_and(|(stem, ext)| !stem.trim().is_empty() && ext.eq_ignore_ascii_case("lnk"))
}

/// The package a program was installed with, from the records of apkg.
pub(super) fn owning_package(records: &Value, bundle: &str) -> Option<String> {
    let owner = records["packages"]
        .as_object()?
        .iter()
        .find(|(_, package)| {
            package["files"].as_array().is_some_and(|files| {
                files.iter().filter_map(|file| file.as_str()).any(|file| {
                    file.strip_prefix(bundle)
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
                })
            })
        });
    owner.map(|(name, _)| String::from(name))
}

/// Never expand a confirmed menu action to removal of an installed package.
pub(super) fn confirmed_owner(
    entry_only: bool,
    owner: Option<String>,
) -> Result<Option<String>, &'static str> {
    if entry_only && owner.is_some() {
        return Err("A package owns this entry. Open Apps again.");
    }
    Ok(owner)
}
