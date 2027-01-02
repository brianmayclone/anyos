//! Fetch the Windows driver package of a device from the Microsoft Update
//! Catalog. The computer of the user gets it from Microsoft, for its own
//! hardware. Only packages with a valid signature are kept.
use super::{
    display, sight,
    model, package_file,
    only_one,
    windows::{self, clear, Candidate, Package, Trust, DOWNLOAD},
    wifi_trial, wireless,
    Result,
};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, println, process, sys};
use libwindrivers::catalog;

const ARCHIVE_LIMIT: usize = 200 << 20;
/// Those of graphics cards hold the libraries for programs as well.
const GRAPHICS_LIMIT: usize = 2 << 30;
/// Archives to try. Many entries hold the same driver.
const TRIES: usize = 8;
const GRAPHICS_TRIES: usize = 2;
/// Space that stays free on the disk
const SPARE: u64 = 1 << 30;

fn page(url: &str, form: Option<&str>) -> Result<String> {
    let body = match form {
        None => libhttp_client::get(url),
        Some(f) => {
            libhttp_client::post(url, f.as_bytes(), "application/x-www-form-urlencoded")
        }
    };
    if libhttp_client::last_status() != 200 {
        return Err("network");
    }
    String::from_utf8(body.ok_or("network")?).map_err(|_| "network")
}
/// Ask the catalog. When it is busy it answers with an error page, which would
/// look like a driver that is not there. Good pages contain one of `marks`.
fn ask(url: &str, form: Option<&str>, marks: &[&str]) -> Result<Option<String>> {
    for pause in [0, 1000, 3000, 6000] {
        process::sleep(pause);
        let page = page(url, form)?;
        if marks.iter().any(|m| page.contains(m)) {
            return Ok(Some(page));
        }
    }
    Ok(None)
}
fn room(folder: &str, bytes: u64) -> Result<()> {
    let enough = fs::statfs(folder).is_none_or(|s| s.free_bytes >= bytes.saturating_add(SPARE));
    if enough { Ok(()) } else { Err("storage") }
}

pub struct Device {
    /// Bus, device and function as `bb:dd.f`
    address: String,
    pub at: [u8; 3],
    pub id: [u16; 2],
    /// No driver serves it
    missing: bool,
    /// It works, and only somebody who wants it gets another driver.
    on_request: bool,
    eligible: bool,
    pub hw: model::Hardware,
    pub board: libinf::Hardware,
}
impl Device {
    fn graphics(&self) -> bool {
        matches!(self.hw, model::Hardware::Pci { class: [3, ..], .. })
    }
    pub fn wireless(&self) -> bool {
        matches!(self.hw, model::Hardware::Pci { class, .. } if wireless::card(class))
    }
    /// A Wi-Fi card with a driver. Only somebody who wants exactly that replaces
    /// it: a newer driver may find networks and still join none, and then there
    /// is no way to get another one.
    fn settled(&self, installed: bool) -> bool {
        self.wireless() && installed && !self.missing
    }
    /// Largest archive and how many to try
    fn limits(&self) -> (usize, usize) {
        if self.graphics() { (GRAPHICS_LIMIT, GRAPHICS_TRIES) } else { (ARCHIVE_LIMIT, TRIES) }
    }
}
/// Devices that a package can serve
pub fn devices() -> Result<Vec<Device>> {
    let all = sys::driver_targets().into_iter().map(|t| {
        let [bus, device, function] = t.place;
        Device {
            address: format!("{bus:02x}:{device:02x}.{function}"),
            at: t.place,
            id: t.id,
            eligible: t.accepts_windows_update(),
            missing: t.missing && !t.graphics_stopped,
            on_request: display::on_request(&t),
            hw: model::Hardware::Pci { location: t.place, id: t.id, class: t.class },
            board: libinf::Hardware {
                usb: t.usb,
                vendor: t.id[0],
                device: t.id[1],
                subsystem: t.subsystem,
                revision: t.revision,
            },
        }
    });
    Ok(all.collect())
}
pub fn device(address: &str) -> Result<Device> {
    devices()?.into_iter().find(|d| d.address == address).ok_or("device")
}
fn found(url: &str) -> Result<Vec<catalog::Entry>> {
    let page = ask(url, None, &["_updateMatches\"", "_noResultText\""])?.ok_or("network")?;
    Ok(catalog::entries(&page))
}
fn entries(d: &Device) -> Result<Vec<catalog::Entry>> {
    if !libhttp_client::init() {
        return Err("network");
    }
    let [vendor, device] = d.id;
    let all = || found(&catalog::search(d.board.usb, vendor, device));
    if !d.graphics() {
        return all();
    }
    // Many of these are for the boards of one maker only. Ask before a gigabyte
    // comes for nothing.
    let board = d.board.subsystem;
    if let Some(own) = board {
        let list = fitting(found(&catalog::search_board(vendor, device, own))?, d)?;
        if !list.is_empty() {
            return Ok(list);
        }
    }
    fitting(all()?, d)
}
/// The entries that name this board, one for each archive
fn fitting(all: Vec<catalog::Entry>, d: &Device) -> Result<Vec<catalog::Entry>> {
    let mut kept: Vec<catalog::Entry> = Vec::new();
    let mut asked: Vec<(String, usize)> = Vec::new();
    for entry in all {
        let same = (entry.version.clone(), entry.bytes);
        if asked.contains(&same) {
            continue;
        }
        if asked.len() == TRIES || kept.len() == GRAPHICS_TRIES {
            break;
        }
        asked.push(same);
        let page = ask(&catalog::details(&entry.id), None, &[catalog::DEVICES])?.ok_or("network")?;
        if catalog::names(&page, d.id[0], d.id[1], d.board.subsystem) {
            kept.push(entry);
        }
    }
    Ok(kept)
}

/// Get the best signed package for a device into a folder, newer than a
/// version if there is one.
fn fetch(device: &Device, above: Option<[u32; 4]>, to: &str, why: &mut &'static str) -> Result<Option<Package>> {
    *why = "catalog";
    fetch_kind(device, above, to, None, why)
}
/// Why a package is of no use. The last one counts for the user, the log has
/// them all.
fn refused(device: &Device, entry: &catalog::Entry, why: &mut &'static str, reason: &'static str) {
    *why = reason;
    let [vendor, id] = device.id;
    anyos_std::log_warn!("driver for {vendor:04X}:{id:04X}, {} {}: {reason}", entry.title, entry.version);
}
/// Wi-Fi drivers from before WDI come last, when no package has another one.
/// `older` is the archive of such a driver to take after all.
fn fetch_kind(device: &Device, above: Option<[u32; 4]>, to: &str, older: Option<[u8; 32]>, why: &mut &'static str) -> Result<Option<Package>> {
    let mut outdated = None;
    let mut seen: Vec<[u8; 32]> = Vec::new();
    // False if the catalog did not tell where an entry is
    let mut whole = true;
    let (limit, tries) = device.limits();
    for entry in entries(device)?.iter().filter(|e| e.bytes <= limit) {
        if seen.len() == tries {
            break;
        }
        // Without a number only the package itself can tell.
        if above.is_some_and(|old| catalog::numbers(&entry.version).is_some_and(|new| new <= old)) {
            *why = "older";
            continue;
        }
        let form = catalog::form(&entry.id);
        let Some(answer) = ask(catalog::DOWNLOAD, Some(&form), &["downloadInformation["])? else {
            whole = false;
            continue;
        };
        let Some(archive) = catalog::archive(&answer) else { continue };
        if seen.contains(&archive.sha256) || older.is_some_and(|only| only != archive.sha256) {
            continue;
        }
        seen.push(archive.sha256);
        clear(to);
        if fs::mkdir(to) != 0 {
            return Err("storage");
        }
        if let Err(full) = room(to, entry.bytes as u64) {
            clear(to);
            return Err(full);
        }
        let file = format!("{to}/package.cab");
        if !libhttp_client::download(&archive.url, &file) || libhttp_client::last_status() != 200 {
            clear(to);
            return Err("network");
        }
        if package_file::sha256(&file) != Some(archive.sha256) {
            clear(to);
            return Err("signature");
        }
        let Some(needed) = package_file::needed(&file) else {
            refused(device, entry, why, "archive");
            continue;
        };
        if let Err(full) = room(to, needed) {
            clear(to);
            return Err(full);
        }
        let unpacked = package_file::unpack(&file, to);
        fs::unlink(&file);
        if unpacked.is_none() {
            refused(device, entry, why, "archive");
            continue;
        }
        let (all, mut reason) = windows::search_why(to, device.hw, &device.board);
        let found = all.into_iter().find_map(|c| match c {
            Candidate::Windows(p) if !device.graphics() && p.display() => None,
            Candidate::Windows(p) if p.trust == Trust::Signed => Some(p),
            Candidate::Windows(_) => {
                reason = "signature";
                None
            }
            _ => None,
        });
        if found.is_none() {
            refused(device, entry, why, reason);
        }
        let newer = |p: &Package| above.is_none_or(|old| catalog::numbers(p.version()) > Some(old));
        if found.as_ref().is_some_and(|p| !newer(p)) {
            *why = "older";
        }
        if let Some(package) = found.filter(newer) {
            if package.outdated() && older.is_none() {
                outdated = outdated.or(Some(archive.sha256));
                continue;
            }
            return Ok(Some(package));
        }
    }
    clear(to);
    if outdated.is_some() {
        return fetch_kind(device, above, to, outdated, why);
    }
    // A driver that could not be looked at must not count as unsuitable.
    if whole { Ok(None) } else { Err("network") }
}

/// Fetch a package for Device Manager, which asks before it installs. Nobody has
/// to agree to a download: it lands in a folder of the user, and `driver-add`
/// takes a copy of exactly the package that was chosen there.
pub fn run(address: &str) -> Result<()> {
    let d = device(address)?;
    if !d.eligible {
        println!("DRIVER NONE");
        return Ok(());
    }
    let (to, lock): (String, String) = if process::getuid() == 0 {
        // An installation uses this folder as well.
        (DOWNLOAD.into(), super::DRIVERS.into())
    } else {
        let to = windows::own_download().ok_or("storage")?;
        let (parent, _) = to.rsplit_once('/').ok_or("storage")?;
        fs::mkdir(parent);
        let lock = format!("{to}.lock");
        (to, lock)
    };
    let _only = only_one(&lock)?;
    match fetch(&d, None, &to, &mut "")? {
        Some(_) => println!("DRIVER FOLDER {to}"),
        None => println!("DRIVER NONE"),
    }
    Ok(())
}

/// Versions that did not lead to a running driver, so that nobody is offered
/// them again. A new anyOS may be able to run them.
const TRIED: &str = "/System/Drivers/nt.tried";
/// In place of the version of anyOS: a Wi-Fi driver that joined no network is
/// not offered by a later anyOS either.
const LASTING: &str = "*";
fn mark(anyos: &str, id: [u16; 2], version: &str) -> String {
    let version = if version.is_empty() { "-" } else { version };
    format!("{anyos} {:04X}:{:04X} {version}", id[0], id[1])
}
fn tried(id: [u16; 2], version: &str) -> bool {
    let marks = [super::CURRENT, LASTING].map(|anyos| mark(anyos, id, version));
    fs::read_to_string(TRIED).is_ok_and(|text| text.lines().any(|line| marks.iter().any(|m| m == line)))
}
fn remember(id: [u16; 2], version: &str) {
    note(super::CURRENT, id, version);
}
pub fn remember_for_good(id: [u16; 2], version: &str) {
    note(LASTING, id, version);
}
fn note(anyos: &str, id: [u16; 2], version: &str) {
    if tried(id, version) {
        return;
    }
    let text = fs::read_to_string(TRIED).unwrap_or_default();
    // Marks of an earlier anyOS no longer count.
    let ours = format!("{} ", super::CURRENT);
    let mut kept: String =
        text.lines().filter(|l| l.starts_with(&ours) || l.starts_with("* ")).flat_map(|l| [l, "\n"]).collect();
    kept.push_str(&mark(anyos, id, version));
    kept.push('\n');
    let _ = fs::write_bytes(TRIED, kept.as_bytes());
}
/// What the catalog offers first: the version, or nothing if it is not newer
fn offer(d: &Device, above: Option<[u32; 4]>) -> Result<Option<String>> {
    let all = entries(d)?;
    let Some(best) = all.iter().find(|e| e.bytes <= d.limits().0) else { return Ok(None) };
    let newer = above.is_none_or(|old| catalog::numbers(&best.version) > Some(old));
    Ok(newer.then(|| best.version.clone()))
}

/// Devices without a driver and newer versions of installed packages. One line
/// each: `DRIVER ITEM address missing|update|choice id class old new`. A device with
/// `choice` works, and `install-all` refuses it. The search after
/// login wants only what the system may install by itself.
pub fn list(automatic: bool) -> Result<()> {
    let mut done: Vec<[u16; 2]> = Vec::new();
    for d in devices()?.into_iter().filter(|d| d.eligible) {
        let old = windows::installed_version(d.at, &d.board);
        let asked = old.is_none() && !d.missing && d.on_request;
        if done.contains(&d.id) || old.is_none() && !d.missing && (automatic || !asked) {
            continue;
        }
        if d.settled(old.is_some()) {
            continue;
        }
        if automatic && (old.is_some() || windows::declined(d.id)) {
            continue;
        }
        done.push(d.id);
        let Some(new) = offer(&d, old.as_deref().and_then(catalog::numbers))? else { continue };
        if tried(d.id, &new) {
            continue;
        }
        let model::Hardware::Pci { class, .. } = d.hw else { continue };
        println!(
            "DRIVER ITEM {} {} {:04X}:{:04X} {:02X}{:02X}{:02X} {} {}",
            d.address,
            if asked { "choice" } else if old.is_some() { "update" } else { "missing" },
            d.id[0], d.id[1], class[0], class[1], class[2],
            old.as_deref().unwrap_or("-"),
            if new.is_empty() { "-" } else { &new },
        );
    }
    println!("DRIVER END");
    Ok(())
}

/// The caller shows the result, so the notification daemon need not.
fn announced(id: [u16; 2], name: &str) {
    const KNOWN: &str = "/System/Drivers/nt.known";
    let key = format!("{:04X}:{:04X} {name}", id[0], id[1]);
    let mut text = fs::read_to_string(KNOWN).unwrap_or_default();
    if !text.lines().any(|l| l == key) {
        text.push_str(&key);
        text.push('\n');
        let _ = fs::write_bytes(KNOWN, text.as_bytes());
    }
}
/// Where a device is now. A radio that a driver restarts leaves the USB and
/// comes back with another address.
fn place(d: &Device) -> [u8; 3] {
    if !d.board.usb {
        return d.at;
    }
    let same: Vec<_> = sys::driver_targets().into_iter().filter(|t| t.usb && t.id == d.id).collect();
    same.iter().find(|t| t.place == d.at).or(same.first()).map_or(d.at, |t| t.place)
}
/// Wait until the driver of a device runs or has failed.
fn runs(d: &Device) -> bool {
    let mut failed = 0;
    for _ in 0..300 {
        match sys::windows_driver_status(place(d)) {
            Some([_, status]) if status == "running" => return true,
            Some([_, status]) if status != "starting" => failed += 1,
            _ => failed = 0,
        }
        // The first start fails when the radio leaves, the second one counts.
        if failed > if d.board.usb { 20 } else { 0 } {
            return false;
        }
        process::sleep(100);
    }
    false
}
/// Find, install and start a driver. If it does not run, the device gets back
/// what it had before. `chosen`: somebody wants it for exactly this device.
pub fn install(address: &str, chosen: bool) -> Result<()> {
    if process::getuid() != 0 {
        return Err("admin");
    }
    let _only = only_one(super::DRIVERS)?;
    let d = device(address)?;
    if !d.eligible {
        println!("DRIVER NONE");
        return Ok(());
    }
    let old = windows::installed_version(d.at, &d.board);
    let above = old.as_deref().and_then(catalog::numbers);
    if old.is_none() && !d.missing && !(chosen && d.on_request) {
        return Err("device");
    }
    println!("DRIVER SEARCH");
    if !chosen && d.settled(old.is_some()) {
        println!("DRIVER NONE");
        return Ok(());
    }
    // One that did not work has nothing to go back to.
    let trial = d.settled(old.is_some()).then(wifi_trial::connected);
    let first = offer(&d, above)?;
    let mut why = "";
    let Some(package) = fetch(&d, above, DOWNLOAD, &mut why)? else {
        if let Some(version) = first {
            remember(d.id, &version);
        }
        println!("DRIVER NONE {why}");
        return Ok(());
    };
    println!("DRIVER INSTALL {}", package.device());
    let version = String::from(package.version());
    announced(d.id, package.device());
    let shown = package.display();
    if shown {
        // An order for a test names the old driver.
        display::cancel(d.id).map_err(|_| "storage")?;
    }
    let stored = package.replace(d.id);
    clear(DOWNLOAD);
    stored.map_err(|_| "storage")?;
    if shown {
        match display::activate(d.at, &d.board) {
            display::Live::Failed => {
                windows::undo(d.id).map_err(|_| "storage")?;
                remember(d.id, first.as_deref().unwrap_or(&version));
                println!("DRIVER FAILED");
                sight::after_failure();
                return Ok(());
            }
            display::Live::Active => println!("DRIVER DONE {version}"),
            display::Live::Kept => println!("DRIVER STORED {version}"),
            display::Live::Restart => println!("DRIVER RESTART {version}"),
        }
        windows::keep();
        return Ok(());
    }
    match sys::start_windows_driver(d.at) {
        0 if runs(&d) => {
            settle(&d, first.as_deref().unwrap_or(&version), trial)?;
            println!("DRIVER DONE {version}");
        }
        -95 => {
            settle(&d, first.as_deref().unwrap_or(&version), trial)?;
            println!("DRIVER RESTART {version}");
        }
        code => {
            let status = sys::windows_driver_status(place(&d)).map(|[_, status]| status);
            let status = status.unwrap_or_else(|| format!("not started, {code}"));
            anyos_std::log_error!("driver for {:04X}:{:04X}, version {version} taken back: {status}", d.id[0], d.id[1]);
            windows::undo(d.id).map_err(|_| "storage")?;
            sys::start_windows_driver(place(&d));
            remember(d.id, first.as_deref().unwrap_or(&version));
            println!("DRIVER FAILED");
        }
    }
    Ok(())
}
/// The new driver runs. That is enough, except for Wi-Fi.
fn settle(d: &Device, version: &str, trial: Option<Option<u64>>) -> Result<()> {
    match trial {
        Some(network) => {
            wireless::begin(d.id, version, network).map_err(|_| "storage")?;
            wifi_trial::start();
        }
        None => windows::keep(),
    }
    Ok(())
}
