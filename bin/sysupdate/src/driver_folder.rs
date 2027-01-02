//! Drivers that somebody chose in Device Manager: installation from a folder
//! and removal. The folder may belong to anyone, and its files can change after
//! the administrator has agreed. So the digest of the chosen package comes
//! along, and what is checked and installed is a copy that only
//! administrators can change.
use super::{
    display, sight,
    driver_index::hex,
    drivers::{self, Bundle},
    model,
    windows::{self, Candidate, Package, Trust},
    windows_update::{device, Device},
    Result,
};
use alloc::{format, string::String};
use anyos_std::{println, process, sys};

/// `driver-add KIND ADDRESS VVVV:DDDD DIGEST FOLDER`, `driver-remove ADDRESS VVVV:DDDD`
pub fn run(line: &str) -> Result<()> {
    if process::getuid() != 0 {
        return Err("admin");
    }
    let _only = super::only_one(super::DRIVERS)?;
    // The folder is last, because it may have blanks.
    let mut words = line.trim_start().splitn(6, ' ');
    let mut word = || words.next().ok_or("manifest");
    match word()? {
        "driver-add" => {
            let (kind, d) = (word()?, target(word()?, word()?)?);
            let pin = word()?;
            let folder = word()?;
            if !hex(pin, 64) || !folder.starts_with('/') {
                return Err("manifest");
            }
            add(kind, &d, pin, folder)
        }
        "driver-remove" => {
            let d = target(word()?, word()?)?;
            if words.next().is_some() {
                return Err("manifest");
            }
            remove(&d)
        }
        _ => Err("manifest"),
    }
}

/// The device that the user saw. Another one may be in its place by now.
fn target(address: &str, id: &str) -> Result<Device> {
    let d = device(address)?;
    if format!("{:04x}:{:04x}", d.id[0], d.id[1]) != id {
        return Err("device");
    }
    Ok(d)
}

fn add(kind: &str, d: &Device, pin: &str, folder: &str) -> Result<()> {
    if drivers::installed(d.hw) || windows::installed(d.at, &d.board) {
        return Err("installed");
    }
    if kind == "anyos" {
        // It holds the bytes that it has read.
        let bundle = Bundle::load(folder, d.hw).map_err(|_| "changed")?;
        if bundle.digest() != pin {
            return Err("changed");
        }
        bundle.apply(d.hw, false).map_err(|_| "storage")?;
        println!("{}", drivers::activate(d.hw, None));
        return Ok(());
    }
    let wanted = match kind {
        "signed" => Trust::Signed,
        "unsigned" => Trust::Unknown,
        _ => return Err("manifest"),
    };
    let package = find(folder, d, pin)?;
    if package.display() {
        // It has gigabytes, so it is copied only once.
        if wanted != Trust::Signed || package.trust != wanted {
            return Err("signature");
        }
        let result = package.install_chosen(d.id, pin);
        windows::clear(windows::DOWNLOAD);
        result.map_err(|why| if why == windows::changed() { "changed" } else { "storage" })?;
        let live = display::activate(d.at, &d.board);
        println!("{}", live.answer());
        if live == display::Live::Failed {
            sight::after_failure();
        }
        return Ok(());
    }
    // A download is already where only administrators can write.
    if folder != windows::DOWNLOAD && !folder.starts_with(&format!("{}/", windows::DOWNLOAD)) {
        if !package.gather(pin).map_err(|_| "storage")? {
            return Err("changed");
        }
    }
    let result = store(d, pin, wanted);
    windows::clear(windows::DOWNLOAD);
    result?;
    println!("{}", windows::activate(d.at));
    Ok(())
}
/// Look at the protected copy again: only that counts.
fn store(d: &Device, pin: &str, wanted: Trust) -> Result<()> {
    let package = find(windows::DOWNLOAD, d, pin)?;
    if package.trust != wanted {
        return Err("signature");
    }
    package.install(d.id).map_err(|_| "storage")
}
fn find(folder: &str, d: &Device, pin: &str) -> Result<Package> {
    let same = |p: &Package| p.digest().is_ok_and(|digest: String| digest == pin);
    windows::search(folder, d.hw, &d.board)
        .into_iter()
        .find_map(|c| match c {
            Candidate::Windows(p) if same(&p) => Some(p),
            _ => None,
        })
        .ok_or("changed")
}

fn remove(d: &Device) -> Result<()> {
    if windows::installed(d.at, &d.board) {
        let shown = display::installed(d.id);
        windows::remove(&d.board).map_err(|_| "storage")?;
        windows::decline(d.id);
        if shown {
            // -95: the card does not show the desktop, and its driver still runs.
            if sys::start_windows_driver(d.at) == -95 {
                println!("DRIVER REMOVED");
            } else {
                display::announce();
                println!("GRAPHICS REMOVED");
            }
            return Ok(());
        }
        println!("{}", windows::give_back(d.at));
        return Ok(());
    }
    let model::Hardware::Pci { .. } = d.hw else { return Err("device") };
    let folder = drivers::path(d.hw).filter(|_| drivers::installed(d.hw)).ok_or("device")?;
    let bundle = Bundle::load(&folder, d.hw).map_err(|_| "storage")?;
    bundle.apply(d.hw, true).map_err(|_| "storage")?;
    println!("DRIVER STAYS");
    Ok(())
}
