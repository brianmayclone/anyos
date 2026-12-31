//! Fetch the Windows driver package of a device from the Microsoft Update
//! Catalog. The computer of the user gets it from Microsoft, for its own
//! hardware. Only packages with a valid signature are kept.
use super::{
    model,
    windows::{self, clear, Candidate, Package, Trust, DOWNLOAD as FOLDER},
    Result,
};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, println, process, sys};
use libtls::crypto::sha256::sha256;
use libwindrivers::catalog;

const ARCHIVE_LIMIT: usize = 200 << 20;
/// Archives to try. Many entries hold the same driver.
const TRIES: usize = 8;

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
fn unpack(bytes: &[u8]) -> Option<()> {
    let cab = libcab::Cabinet::open(bytes)?;
    for file in &cab.files {
        // Create the folders on the way.
        for (i, _) in file.name.match_indices('/') {
            fs::mkdir(&format!("{FOLDER}/{}", &file.name[..i]));
        }
        fs::write_bytes(&format!("{FOLDER}/{}", file.name), cab.data(file)).ok()?;
    }
    Some(())
}


struct Device {
    /// Bus, device and function as `bb:dd.f`
    address: String,
    at: [u8; 3],
    id: [u16; 2],
    /// No driver serves it
    missing: bool,
    hw: model::Hardware,
    board: libinf::Hardware,
}
/// Devices that a package can serve
fn devices() -> Result<Vec<Device>> {
    let all = sys::driver_targets().into_iter().map(|t| {
        let [bus, device, function] = t.place;
        Device {
            address: format!("{bus:02x}:{device:02x}.{function}"),
            at: t.place,
            id: t.id,
            missing: t.missing && !t.graphics_stopped,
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
fn device(address: &str) -> Result<Device> {
    devices()?.into_iter().find(|d| d.address == address).ok_or("device")
}
fn entries(usb: bool, id: [u16; 2]) -> Result<Vec<catalog::Entry>> {
    if !libhttp_client::init() {
        return Err("network");
    }
    let url = catalog::search(usb, id[0], id[1]);
    let page = ask(&url, None, &["_updateMatches\"", "_noResultText\""])?.ok_or("network")?;
    Ok(catalog::entries(&page))
}

/// Get the best signed package for a device into `FOLDER`, newer than a
/// version if there is one.
fn fetch(device: &Device, above: Option<[u32; 4]>) -> Result<Option<Package>> {
    let mut seen: Vec<[u8; 32]> = Vec::new();
    // False if the catalog did not tell where an entry is
    let mut whole = true;
    for entry in entries(device.board.usb, device.id)?.iter().filter(|e| e.bytes <= ARCHIVE_LIMIT) {
        if seen.len() == TRIES {
            break;
        }
        // Without a number only the package itself can tell.
        if above.is_some_and(|old| catalog::numbers(&entry.version).is_some_and(|new| new <= old)) {
            continue;
        }
        let form = catalog::form(&entry.id);
        let Some(answer) = ask(catalog::DOWNLOAD, Some(&form), &["downloadInformation["])? else {
            whole = false;
            continue;
        };
        let Some(archive) = catalog::archive(&answer) else { continue };
        if seen.contains(&archive.sha256) {
            continue;
        }
        seen.push(archive.sha256);
        clear(FOLDER);
        fs::mkdir(FOLDER);
        let file = format!("{FOLDER}/package.cab");
        if !libhttp_client::download(&archive.url, &file) || libhttp_client::last_status() != 200 {
            clear(FOLDER);
            return Err("network");
        }
        let bytes = fs::read_to_vec(&file).unwrap_or_default();
        fs::unlink(&file);
        if sha256(&bytes) != archive.sha256 {
            clear(FOLDER);
            return Err("signature");
        }
        if unpack(&bytes).is_none() {
            continue;
        }
        drop(bytes);
        let found = windows::search(FOLDER, device.hw, &device.board).into_iter().find_map(|c| match c {
            // Graphics packages are installed by hand only.
            Candidate::Windows(p) if p.trust == Trust::Signed && !p.display() => Some(p),
            _ => None,
        });
        let newer = |p: &Package| above.is_none_or(|old| catalog::numbers(p.version()) > Some(old));
        if let Some(package) = found.filter(newer) {
            return Ok(Some(package));
        }
    }
    clear(FOLDER);
    // A driver that could not be looked at must not count as unsuitable.
    if whole { Ok(None) } else { Err("network") }
}

/// Fetch a package for Device Manager, which asks before it installs.
pub fn run(address: &str) -> Result<()> {
    if process::getuid() != 0 {
        return Err("admin");
    }
    match fetch(&device(address)?, None)? {
        Some(_) => println!("DRIVER FOLDER {FOLDER}"),
        None => println!("DRIVER NONE"),
    }
    Ok(())
}

/// Versions that did not lead to a running driver, so that nobody is offered
/// them again. A new anyOS may be able to run them.
const TRIED: &str = "/System/Drivers/nt.tried";
fn mark(id: [u16; 2], version: &str) -> String {
    let version = if version.is_empty() { "-" } else { version };
    format!("{} {:04X}:{:04X} {version}", super::CURRENT, id[0], id[1])
}
fn tried(id: [u16; 2], version: &str) -> bool {
    let mark = mark(id, version);
    fs::read_to_string(TRIED).is_ok_and(|text| text.lines().any(|line| line == mark))
}
fn remember(id: [u16; 2], version: &str) {
    if tried(id, version) {
        return;
    }
    let text = fs::read_to_string(TRIED).unwrap_or_default();
    // Marks of an earlier anyOS no longer count.
    let ours = format!("{} ", super::CURRENT);
    let mut kept: String =
        text.lines().filter(|l| l.starts_with(&ours)).flat_map(|l| [l, "\n"]).collect();
    kept.push_str(&mark(id, version));
    kept.push('\n');
    let _ = fs::write_bytes(TRIED, kept.as_bytes());
}
/// What the catalog offers first: the version, or nothing if it is not newer
fn offer(d: &Device, above: Option<[u32; 4]>) -> Result<Option<String>> {
    let all = entries(d.board.usb, d.id)?;
    let Some(best) = all.iter().find(|e| e.bytes <= ARCHIVE_LIMIT) else { return Ok(None) };
    let newer = above.is_none_or(|old| catalog::numbers(&best.version) > Some(old));
    Ok(newer.then(|| best.version.clone()))
}

/// Devices without a driver and newer versions of installed packages. One line
/// each: `DRIVER ITEM address missing|update id class old new`. The search after
/// login wants only what the system may install by itself.
pub fn list(automatic: bool) -> Result<()> {
    let mut done: Vec<[u16; 2]> = Vec::new();
    for d in devices()? {
        let old = windows::installed_version(d.at, &d.board);
        if done.contains(&d.id) || old.is_none() && !d.missing {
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
            if old.is_some() { "update" } else { "missing" },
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
/// what it had before.
pub fn install(address: &str) -> Result<()> {
    if process::getuid() != 0 {
        return Err("admin");
    }
    let d = device(address)?;
    let old = windows::installed_version(d.at, &d.board);
    let above = old.as_deref().and_then(catalog::numbers);
    if old.is_none() && !d.missing {
        return Err("device");
    }
    println!("DRIVER SEARCH");
    let first = offer(&d, above)?;
    let Some(package) = fetch(&d, above)? else {
        if let Some(version) = first {
            remember(d.id, &version);
        }
        println!("DRIVER NONE");
        return Ok(());
    };
    println!("DRIVER INSTALL {}", package.device());
    let version = String::from(package.version());
    announced(d.id, package.device());
    let stored = package.replace(d.id);
    clear(FOLDER);
    stored.map_err(|_| "storage")?;
    match sys::start_windows_driver(d.at) {
        0 if runs(&d) => {
            windows::keep();
            println!("DRIVER DONE {version}");
        }
        -95 => {
            windows::keep();
            println!("DRIVER RESTART {version}");
        }
        _ => {
            windows::undo(d.id).map_err(|_| "storage")?;
            sys::start_windows_driver(place(&d));
            remember(d.id, first.as_deref().unwrap_or(&version));
            println!("DRIVER FAILED");
        }
    }
    Ok(())
}
