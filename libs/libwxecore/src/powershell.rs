//! PowerShell 7 for scripts that expect the powershell.exe of Windows. The
//! original archive comes from the project itself, is compared with a known
//! hash, and becomes visible only as a complete folder.
use crate::bootstrap::{download_folder, download_payload, ensure_dir_recursive, file_sha256, hex_digest, install_zip_payload};
use crate::config::WxeConfig;
use crate::rootfs::{join, path_exists};
use alloc::format;
use anyos_std::{fs, println};

const VERSION: &str = "7.6.11";
const URL: &str = "https://github.com/PowerShell/PowerShell/releases/download/v7.6.11/PowerShell-7.6.11-win-x64.zip";
const SIZE: u64 = 109_631_526;
const SHA256: &str = "6be9b24d7675e053209e4c7a388f01524d95c8eb083523b45ee40523d91a463a";

fn target(config: &WxeConfig) -> alloc::string::String {
    join(&config.drive_c, "Program Files/PowerShell/7")
}

pub fn installed(config: &WxeConfig) -> bool {
    path_exists(&join(&target(config), "pwsh.exe"))
}

pub fn install(config: &WxeConfig) -> Result<(), &'static str> {
    let parent = join(&config.drive_c, "Program Files/PowerShell");
    let target = target(config);
    if installed(config) {
        println!("wxe: PowerShell is already installed");
        return Ok(());
    }
    if !libhttp_client::init() || !libzip_client::init() {
        return Err("wxe: the libraries for downloads and archives could not be loaded");
    }
    let cache = download_folder(config).ok_or("wxe: the folder for downloads cannot be used")?;
    ensure_dir_recursive(&parent);
    let archive = join(&cache, &format!("PowerShell-{VERSION}-win-x64.zip"));
    let intact = || file_sha256(&archive).is_some_and(|(size, hash)| size == SIZE && hex_digest(&hash) == SHA256);
    println!("wxe: PowerShell {VERSION}, MIT licence, https://github.com/PowerShell/PowerShell");
    if !download_payload("powershell", URL, &archive) {
        fs::unlink(&archive);
        return Err("wxe: PowerShell could not be downloaded");
    }
    if !intact() {
        fs::unlink(&archive);
        return Err("wxe: the downloaded PowerShell archive is damaged");
    }
    // An interrupted run leaves only this folder, and the next one fills it again.
    let staged = join(&parent, "7.new");
    let report = install_zip_payload(&archive, &staged);
    if !report.ok || !path_exists(&join(&staged, "pwsh.exe")) {
        return Err("wxe: PowerShell could not be unpacked");
    }
    if fs::rename(&staged, &target) != 0 {
        return Err("wxe: PowerShell could not be put into place");
    }
    fs::unlink(&archive);
    println!("wxe: PowerShell {VERSION} is installed");
    Ok(())
}
