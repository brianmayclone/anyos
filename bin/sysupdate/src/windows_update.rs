//! Fetch the Windows driver package of a device from the Microsoft Update
//! Catalog. The computer of the user gets it from Microsoft, for its own
//! hardware. Only packages with a valid signature are kept.
use super::{
    model,
    windows::{self, clear, Candidate, Trust, DOWNLOAD as FOLDER},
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

/// `address` is bus, device and function as `bb:dd.f`.
pub fn run(address: &str) -> Result<()> {
    if process::getuid() != 0 {
        return Err("admin");
    }
    let list = sys::pci_devices().ok_or("device")?;
    let p = list
        .iter()
        .find(|p| format!("{:02x}:{:02x}.{}", p.bus, p.device, p.function) == address)
        .ok_or("device")?;
    let hw = model::Hardware::Pci {
        location: [p.bus, p.device, p.function],
        id: [p.vendor, p.product],
        class: p.class,
    };
    let board = libinf::Hardware {
        vendor: p.vendor,
        device: p.product,
        subsystem: p.subsystem,
        revision: p.revision,
    };
    if !libhttp_client::init() {
        return Err("network");
    }
    let entries = catalog::entries(&page(&catalog::search(p.vendor, p.product), None)?);
    let mut seen: Vec<[u8; 32]> = Vec::new();
    for entry in entries.iter().filter(|e| e.bytes <= ARCHIVE_LIMIT) {
        if seen.len() == TRIES {
            break;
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
        let good = |c: &Candidate| matches!(c, Candidate::Windows(p) if p.trust == Trust::Signed);
        if windows::search(FOLDER, hw, &board).iter().any(good) {
            println!("DRIVER FOLDER {FOLDER}");
            return Ok(());
        }
    }
    clear(FOLDER);
    println!("DRIVER NONE");
    Ok(())
}
