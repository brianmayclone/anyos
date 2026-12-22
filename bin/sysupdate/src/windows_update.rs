//! Fetch the Windows driver package of a device from the Microsoft Update
//! Catalog. The computer of the user gets it from Microsoft, for its own
//! hardware. Only packages with a valid signature are kept.
use super::{
    model,
    windows::{self, clear, Candidate, Package, Trust, DOWNLOAD as FOLDER},
    windows_catalog as catalog, Result,
};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, println, process, sys};
use libtls::crypto::sha256::sha256;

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
/// Devices that a package can serve. Bridges belong to the kernel.
fn devices() -> Result<Vec<Device>> {
    let list = sys::pci_devices().ok_or("device")?;
    let own = list.iter().filter(|p| p.class[0] != 6);
    Ok(own
        .map(|p| Device {
            address: format!("{:02x}:{:02x}.{}", p.bus, p.device, p.function),
            at: [p.bus, p.device, p.function],
            id: [p.vendor, p.product],
            missing: model::Binding::from(p.binding).problem(),
            hw: model::Hardware::Pci {
                location: [p.bus, p.device, p.function],
                id: [p.vendor, p.product],
                class: p.class,
            },
            board: libinf::Hardware {
                usb: false,
                vendor: p.vendor,
                device: p.product,
                subsystem: p.subsystem,
                revision: p.revision.into(),
            },
        })
        .collect())
}
fn device(address: &str) -> Result<Device> {
    devices()?.into_iter().find(|d| d.address == address).ok_or("device")
}
fn entries(id: [u16; 2]) -> Result<Vec<catalog::Entry>> {
    if !libhttp_client::init() {
        return Err("network");
    }
    Ok(catalog::entries(&page(&catalog::search(id[0], id[1]), None)?))
}

/// Get the best signed package for a device into `FOLDER`, newer than a
/// version if there is one.
fn fetch(device: &Device, above: Option<[u32; 4]>) -> Result<Option<Package>> {
    let mut seen: Vec<[u8; 32]> = Vec::new();
    for entry in entries(device.id)?.iter().filter(|e| e.bytes <= ARCHIVE_LIMIT) {
        if seen.len() == TRIES {
            break;
        }
        // Without a number only the package itself can tell.
        if above.is_some_and(|old| catalog::numbers(&entry.version).is_some_and(|new| new <= old)) {
            continue;
        }
        let Some(archive) = catalog::archive(&page(catalog::DOWNLOAD, Some(&catalog::form(&entry.id)))?)
        else {
            continue;
        };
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
            Candidate::Windows(p) if p.trust == Trust::Signed => Some(p),
            _ => None,
        });
        let newer = |p: &Package| above.is_none_or(|old| catalog::numbers(p.version()) > Some(old));
        if let Some(package) = found.filter(newer) {
            return Ok(Some(package));
        }
    }
    clear(FOLDER);
    Ok(None)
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
fn offer(id: [u16; 2], above: Option<[u32; 4]>) -> Result<Option<String>> {
    let all = entries(id)?;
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
        let old = windows::installed_version(d.id);
        if done.contains(&d.id) || old.is_none() && !d.missing {
            continue;
        }
        if automatic && (old.is_some() || windows::declined(d.id)) {
            continue;
        }
        done.push(d.id);
        let Some(new) = offer(d.id, old.as_deref().and_then(catalog::numbers))? else { continue };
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
/// Wait until the driver of a device runs or has failed.
fn runs(at: [u8; 3]) -> bool {
    for _ in 0..300 {
        match sys::windows_driver_status(at) {
            Some([_, status]) if status == "running" => return true,
            Some([_, status]) if status != "starting" => return false,
            _ => process::sleep(100),
        }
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
    let old = windows::installed_version(d.id);
    let above = old.as_deref().and_then(catalog::numbers);
    if old.is_none() && !d.missing {
        return Err("device");
    }
    println!("DRIVER SEARCH");
    let first = offer(d.id, above)?;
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
        0 if runs(d.at) => {
            windows::keep();
            println!("DRIVER DONE {version}");
        }
        -95 => {
            windows::keep();
            println!("DRIVER RESTART {version}");
        }
        _ => {
            windows::undo(d.id).map_err(|_| "storage")?;
            sys::start_windows_driver(d.at);
            remember(d.id, first.as_deref().unwrap_or(&version));
            println!("DRIVER FAILED");
        }
    }
    Ok(())
}
