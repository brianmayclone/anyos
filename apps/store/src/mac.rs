//! macOS programs, installed by `mxe`. What it offers is a fixed list of the
//! system, so a row names a program and never an address or a command.
use crate::apkg::PackageInfo;
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, i18n};
use libmxecore::catalog;

#[derive(Clone, Debug)]
pub struct Mac {
    /// Identifier of the bundle.
    pub bundle: String,
    /// Name for `mxe get`, None for a program that came from elsewhere.
    pub offered: Option<&'static str>,
    pub tested: bool,
    /// The computer from which it is downloaded.
    pub source: &'static str,
}

/// Without the runtime no macOS program could start.
fn available() -> bool {
    ["bin/mxe-host", "root-arm64"].iter().all(|part| fs::stat(&format!("/System/mxe/{part}"), &mut [0; 7]) == 0)
}

fn package(mac: Mac, name: &str, version: &str) -> PackageInfo {
    PackageInfo {
        name: name.into(),
        version: version.into(),
        description: String::new(),
        category: "macos".into(),
        pkg_type: "MXE".into(),
        size: 0,
        size_installed: 0,
        depends: Vec::new(),
        filename: String::new(),
        android: None,
        linux: None,
        mac: Some(mac),
        present: false,
        outdated: false,
        bundle: None,
    }
}

pub fn offers() -> Vec<PackageInfo> {
    if !available() {
        return Vec::new();
    }
    let host = |url: &'static str| url.split('/').nth(2).unwrap_or("");
    catalog::items(i18n::lang())
        .into_iter()
        .map(|item| PackageInfo {
            description: i18n::t(item.description).into(),
            category: item.category.into(),
            size: item.size,
            ..package(
                Mac { bundle: item.bundle.into(), offered: Some(item.id), tested: item.tested, source: host(item.url) },
                item.name,
                item.version,
            )
        })
        .collect()
}

/// Enters an installed bundle, whether the list has it or not.
pub fn installed(packages: &mut Vec<PackageInfo>, bundle: &str, name: &str, version: &str, path: String) {
    let known = packages.iter().position(|p| p.mac.as_ref().is_some_and(|m| m.bundle == bundle));
    let index = known.unwrap_or_else(|| {
        packages.push(package(Mac { bundle: bundle.into(), offered: None, tested: false, source: "" }, name, version));
        packages.len() - 1
    });
    let entry = &mut packages[index];
    entry.present = true;
    entry.outdated = known.is_some() && older(version, &entry.version);
    entry.bundle = Some(path);
}

/// Whether version `a` comes before `b`. A longer one is the newer one.
fn older(a: &str, b: &str) -> bool {
    let numbers = |s: &str| s.split('.').map(|n| n.parse::<u32>().ok()).collect::<Option<Vec<u32>>>();
    matches!((numbers(a), numbers(b)), (Some(a), Some(b)) if a < b)
}

/// The command for a change, None when it is not possible.
pub fn command(package: &PackageInfo, remove: bool) -> Option<String> {
    let mac = package.mac.as_ref()?;
    if remove {
        let path = package.bundle.as_deref().filter(|p| p.starts_with("/Applications/") && !p.contains(['"', '\\']))?;
        return Some(format!("mxe uninstall \"{path}\""));
    }
    Some(format!("mxe get --progress {}", mac.offered?))
}

/// Debian has pictures of many of these programs too. They stand in until the
/// program is installed and brings its own.
pub fn picture(mac: &Mac) -> &'static str {
    match mac.offered.unwrap_or("") {
        "firefox" => "firefox-esr",
        "libreoffice" => "libreoffice-writer",
        "macvim" => "vim-gtk3",
        "musescore" => "musescore3",
        "transmission" => "transmission-gtk",
        other => other,
    }
}
