//! Windows packages of graphics cards. They hold gigabytes and the libraries
//! for programs. `activate` starts one in the running system: the kernel moves
//! the desktop to the driver, and back if no picture comes. The kernel deletes
//! the request before it loads the driver, and `attempts` remembers a driver
//! that failed. An administrator can also ask for one test at the next start.
use super::{
    t,
    windows::{administrator, changed, choice, exists, failed, folder, load, locate, Result},
};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, process, sys};
use libinf::{
    signature::{Catalog, Crypto},
    Hardware, Inf, Setup,
};
use libwindrivers::{attempts, Digests};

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
pub(crate) fn contents(files: &[String], name: &str) -> Option<Vec<u8>> {
    if let Some(path) = locate(files, name) {
        return load(path, FILE_LIMIT);
    }
    let short = format!("{}_", name.get(..name.len().checked_sub(1)?)?);
    let cabinet = libcab::Cabinet::open(&load(locate(files, &short)?, FILE_LIMIT)?)?;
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
/// What became of a driver that was to start now
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Live {
    /// It runs. If the card shows the desktop, that is on it.
    Active,
    /// It is stored. anyOS cannot use it for this card yet.
    Kept,
    /// Another Windows driver has the card until the next start.
    Restart,
    /// It gave no picture, now or before. The former driver shows the desktop.
    Failed,
}
const ATTEMPTS: &str = "/System/Drivers/nt.attempts";
fn remember(text: &str) -> bool {
    let saved = fs::write_bytes(ATTEMPTS, text.as_bytes()).is_ok()
        && fs::read_to_string(ATTEMPTS).is_ok_and(|b| b == text);
    fs::sync();
    saved
}
fn state(at: [u8; 3]) -> String {
    sys::windows_driver_status(at).map_or_else(String::new, |[_, state]| state)
}
/// Let programs know which cards have a running driver, see
/// `/System/Drivers/nt.running`.
pub fn announce() {
    let tid = process::spawn("/System/bin/wxe", "wxe --refresh-graphics");
    if tid != 0 && tid != u32::MAX {
        process::waitpid(tid);
    }
}
/// The kernel could not bring back a picture after the driver that worked last.
/// There is one card with the desktop, but the note does not name it, so
/// no driver that is installed now starts again.
const DARK: &str = "/System/Drivers/nt.failed";
pub fn settle(cards: &[Hardware]) {
    if !exists(DARK) {
        return;
    }
    let mut all = fs::read_to_string(ATTEMPTS).unwrap_or_default();
    for device in cards {
        if let Some(image) = driver(device) {
            all = attempts::end(&all, [device.vendor, device.device], &Digests::sha256(&image), false);
        }
    }
    if remember(&all) {
        fs::unlink(DARK);
        fs::sync();
    }
}
/// Start the installed driver of a card in the running system. Takes some
/// seconds.
pub fn activate(at: [u8; 3], device: &Hardware) -> Live {
    let id = [device.vendor, device.device];
    // On a real card a driver is only stored. Not even a request is written: a
    // power cut would leave it for the next start.
    if !super::names::virtual_card(id[0]) {
        return Live::Kept;
    }
    let Some(image) = driver(device) else { return Live::Failed };
    let sum = Digests::sha256(&image);
    drop(image);
    let before = fs::read_to_string(ATTEMPTS).unwrap_or_default();
    let Some(trying) = attempts::begin(&before, id, &sum) else { return Live::Failed };
    // Without the note a crash could repeat itself for ever.
    if exists(DARK) || !remember(&trying) || request(at, device).is_err() {
        return Live::Failed;
    }
    let mut end = match sys::start_windows_driver(at) {
        0 => Live::Active,
        -38 => Live::Kept,
        -95 => Live::Restart,
        _ => Live::Failed,
    };
    let _ = cancel(id);
    if end == Live::Active {
        // A card without the desktop is still starting. Drivers with 3D, which
        // bring libraries for programs, may take much longer.
        let full = choice(&folder(id)).split(|b| *b == b'\n').any(|l| l.starts_with(b"user="));
        for _ in 0..if full { 1200 } else { 60 } {
            if state(at) != "starting" {
                break;
            }
            process::sleep(100);
        }
        end = match state(at) {
            now if now == "running" => Live::Active,
            now if now.starts_with("stored") => Live::Kept,
            _ => Live::Failed,
        };
    }
    match end {
        Live::Failed => remember(&attempts::end(&trying, id, &sum, false)),
        Live::Kept | Live::Restart => remember(&before),
        // `watch` decides whether it works.
        Live::Active => {
            announce();
            let [bus, slot, function] = at;
            let command = format!("driverctl graphics-watch {bus:02x}:{slot:02x}.{function}");
            let tid = process::spawn("/System/bin/driverctl", &command);
            tid != 0 && tid != u32::MAX && process::detach(tid)
        }
    };
    end
}
/// Stay with a driver that has started. True once it has failed, false if the
/// user removed or replaced it.
pub fn watch(at: [u8; 3], device: &Hardware) -> bool {
    let id = [device.vendor, device.device];
    let present = || driver(device).map(|image| Digests::sha256(&image));
    let Some(sum) = present() else { return false };
    let note = |works| {
        let all = fs::read_to_string(ATTEMPTS).unwrap_or_default();
        remember(&attempts::end(&all, id, &sum, works));
    };
    let failed = || {
        let failed = present() == Some(sum);
        if failed {
            note(false);
            announce();
        }
        failed
    };
    // A driver that hangs or crashes mostly does so at once.
    for _ in 0..10 {
        process::sleep(1000);
        if state(at) != "running" {
            return failed();
        }
    }
    let mut seen = sys::windows_driver_revision();
    note(true);
    if state(at) != "running" {
        return failed();
    }
    loop {
        process::sleep(2000);
        let now = sys::windows_driver_revision();
        if now != seen && state(at) != "running" {
            return failed();
        }
        seen = now;
    }
}
impl Live {
    /// The answer of the updater, see `windows::message`
    pub fn answer(self) -> &'static str {
        match self {
            Self::Active => "GRAPHICS STARTED",
            Self::Kept => "GRAPHICS STORED",
            Self::Restart => "GRAPHICS WAITS",
            Self::Failed => "GRAPHICS FAILED",
        }
    }
}
pub fn outcome(live: Live) -> &'static str {
    match live {
        Live::Active => t("Installed and in use.", "Installiert und in Benutzung."),
        Live::Kept => stored(),
        Live::Restart => t(
            "Installed. Restart the computer to use it.",
            "Installiert. Starten Sie den Computer neu, um ihn zu benutzen.",
        ),
        Live::Failed => t(
            "The driver did not work. anyOS uses the previous display and does not try this version again.",
            "Der Treiber hat nicht funktioniert. anyOS nutzt die bisherige Anzeige und startet diese Fassung nicht erneut.",
        ),
    }
}
/// A test of this device is planned.
pub fn requested(id: [u16; 2]) -> bool {
    let device = format!("{:04x}:{:04x}", id[0], id[1]);
    fs::read_to_string(REQUEST).is_ok_and(|text| text.split(' ').nth(1) == Some(&device))
}
/// Whether programs may offer the test. On a real card a driver that fails can
/// stop the whole system, so there only `driverctl package-try` asks for it. A
/// test that is planned can always be called off.
pub fn testable(id: [u16; 2]) -> bool {
    super::names::virtual_card(id[0]) || requested(id)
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
        "Installed, but not in use. anyOS cannot use this driver by itself yet.",
        "Installiert, aber nicht in Benutzung. anyOS kann diesen Treiber noch nicht selbst einsetzen.",
    )
}
pub fn removed() -> &'static str {
    t(
        "Removed. anyOS uses its own display again.",
        "Entfernt. anyOS nutzt wieder seine eigene Anzeige.",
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
