//! Windows packages of graphics cards. They hold gigabytes and the libraries
//! for programs, and they never start by themselves: an administrator asks for
//! one test at the next start. The kernel deletes the request before it loads
//! the driver, so a start that fails is not repeated.
use super::{
    t,
    windows::{administrator, changed, choice, exists, failed, folder, lacks, locate, Result},
};
use alloc::{format, string::String, vec::Vec};
use anyos_std::fs;
use libinf::{
    signature::{Catalog, Crypto},
    Hardware, Inf, Setup,
};
use libwindrivers::Digests;

/// Largest file of a graphics package
pub(crate) const FILE_LIMIT: u32 = 256 << 20;
/// Space that stays free on the disk
const SPARE: u64 = 1 << 30;
/// The kernel reads one line: `bb:dd.f vvvv:dddd ssss:vvvv rr sha256`, with the
/// place, the device, the board and its vendor, the revision and the
/// checksum of the driver.
const REQUEST: &str = "/System/Drivers/nt.display";

/// A file of the package. Vendors store some as `name.dl_`, a cabinet with one
/// file.
fn contents(files: &[String], name: &str) -> Option<Vec<u8>> {
    if let Some(path) = locate(files, name) {
        return fs::read_to_vec(path).ok();
    }
    let short = format!("{}_", name.get(..name.len().checked_sub(1)?)?);
    let cabinet = libcab::Cabinet::open(&fs::read_to_vec(locate(files, &short)?).ok()?)?;
    let [file] = &cabinet.files[..] else { return None };
    Some(cabinet.data(file).to_vec())
}

/// Enough space for the package beside the present one
pub(crate) fn room(files: &[String], setup: &Setup) -> Result<()> {
    let size = |name: &String| locate(files, name).map_or(FILE_LIMIT.into(), |p| fs::full_size(p, u32::MAX));
    let sum = setup.needed().map(size).fold(SPARE, u64::saturating_add);
    if fs::statfs("/").is_some_and(|s| s.free_bytes >= sum) {
        return Ok(());
    }
    Err(format!(
        "{} {} MiB",
        t("Not enough free disk space. Needed:", "Zu wenig freier Speicherplatz. Benötigt:"),
        sum >> 20
    ))
}

/// Store every file that the package needs. What is written is what was
/// checked: the files are read once.
pub(crate) fn copy(
    files: &[String], setup: &Setup, list: &str, put: &dyn Fn(&str, &[u8]) -> Result<()>,
) -> Result<()> {
    let signed = fs::read_to_vec(list).ok().and_then(|b| Catalog::verify::<Digests>(&b)).ok_or_else(changed)?;
    for name in setup.needed() {
        let data = contents(files, name).ok_or_else(|| lacks(name))?;
        if !signed.covers::<Digests>(&data) {
            return Err(changed().into());
        }
        put(name, &data)?;
    }
    Ok(())
}

/// Installed graphics driver of a device, checked against its signature again
fn driver(device: &Hardware) -> Option<Vec<u8>> {
    let folder = folder([device.vendor, device.device]);
    let entries = fs::read_dir(&folder).ok()?;
    let files: Vec<String> =
        entries.filter(|e| e.is_file()).map(|e| format!("{folder}/{}", e.name)).collect();
    let path = files.iter().find(|p| p.to_ascii_lowercase().ends_with(".inf"))?;
    let bytes = fs::read_to_vec(path).ok()?;
    let inf = Inf::parse(&bytes)?;
    let setup = inf.setup(&inf.find(device)?).filter(|s| s.display)?;
    let list = fs::read_to_vec(locate(&files, &inf.catalog())?).ok()?;
    let signed = Catalog::verify::<Digests>(&list)?;
    let image = fs::read_to_vec(locate(&files, &setup.image)?).ok()?;
    (signed.covers::<Digests>(&bytes) && signed.covers::<Digests>(&image)).then_some(image)
}
/// Line of `install.conf` for a graphics package. The INF has megabytes, too
/// many to read whenever a list is shown.
pub(crate) const MARK: &str = "class=display\n";
/// What WXE tells Windows programs about the card, see `graphics_package.rs`
/// there. Each line is a name and its value.
pub(crate) fn notes(package: &super::windows::Package) -> String {
    let plain = |s: &str| s.replace(['\r', '\n', '|'], " ");
    let inf = package.inf().rsplit('/').next().unwrap_or("");
    let fields = [("inf", inf), ("name", &package.fit.name), ("provider", &package.provider),
                  ("version", &package.version), ("date", &package.date)];
    let mut text = String::new();
    for (key, value) in fields {
        text.push_str(&format!("{key}={}\n", plain(value)));
    }
    for (name, paths) in &package.setup.user {
        let paths: Vec<String> = paths.iter().map(|p| plain(p)).collect();
        text.push_str(&format!("user={}|{}\n", plain(name), paths.join("|")));
    }
    text
}
/// The package installed for this device is one for graphics.
pub fn installed(id: [u16; 2]) -> bool {
    choice(&folder(id)).split(|b| *b == b'\n').any(|l| l == MARK.trim_end().as_bytes())
}

fn line(at: [u8; 3], device: &Hardware, sum: &[u8; 32]) -> String {
    let [bus, slot, function] = at;
    let [vendor, board] = device.subsystem.unwrap_or([0; 2]);
    let mut text = format!(
        "{bus:02x}:{slot:02x}.{function} {:04x}:{:04x} {:04x}:{:04x} {:02x} ",
        device.vendor, device.device, board, vendor, device.revision
    );
    for byte in sum {
        text.push_str(&format!("{byte:02x}"));
    }
    text.push('\n');
    text
}
/// Ask for one test of the installed driver at the next start.
pub fn request(at: [u8; 3], device: &Hardware) -> Result<()> {
    administrator()?;
    let image = driver(device).ok_or_else(changed)?;
    let text = line(at, device, &Digests::sha256(&image));
    let saved = fs::write_bytes(REQUEST, text.as_bytes()).is_ok()
        && fs::read_to_vec(REQUEST).is_ok_and(|b| b == text.as_bytes());
    fs::sync();
    if saved {
        return Ok(());
    }
    fs::unlink(REQUEST);
    Err(failed())
}
/// A test of this device is planned.
pub fn requested(id: [u16; 2]) -> bool {
    let device = format!("{:04x}:{:04x}", id[0], id[1]);
    fs::read_to_string(REQUEST).is_ok_and(|text| text.split(' ').nth(1) == Some(&device))
}
/// Call off the test of a device.
pub fn cancel(id: [u16; 2]) -> Result<()> {
    if requested(id) {
        fs::unlink(REQUEST);
        fs::sync();
        if exists(REQUEST) {
            return Err(failed());
        }
    }
    Ok(())
}

pub fn stored() -> &'static str {
    t(
        "Installed, but not in use. anyOS does not start graphics packages by itself.",
        "Installiert, aber nicht in Benutzung. anyOS startet Grafikpakete nicht von selbst.",
    )
}
pub fn removed() -> &'static str {
    t(
        "Removed. A running driver stays until the next start.",
        "Entfernt. Ein laufender Treiber bleibt bis zum nächsten Start.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_names_place_board_and_driver() {
        let device =
            Hardware { usb: false, vendor: 0x10de, device: 0x2b85, subsystem: Some([0x1458, 0x4199]), revision: 0xa1 };
        let text = line([1, 0, 0], &device, &[0xab; 32]);
        assert_eq!(text, format!("01:00.0 10de:2b85 4199:1458 a1 {}\n", "ab".repeat(32)));
    }
}
