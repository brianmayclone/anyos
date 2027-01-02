//! Wi-Fi drivers on trial, see `libwindrivers::wifi_trial`. The package that a
//! new one replaced stays until the new one has made a connection. Only root
//! changes anything here.
use crate::windows::{self, clear, exists, failed, folder, Result};
use alloc::{format, string::String, vec::Vec};
use anyos_std::fs;
use libwindrivers::{wifi_trial::{self, Mark}, Digests};
use libinf::signature::Crypto;

/// The former packages, in folders with the same names as in the driver store
const FORMER: &str = "/System/Drivers/nt.former";
const MARKS: &str = "/System/Drivers/nt.wifi";
/// For one message of the notification daemon: what became of the trial
const NEWS: &str = "/System/Drivers/nt.wifi-news";

pub fn card(class: [u8; 3]) -> bool {
    matches!(class, [2, 0x80, _])
}
/// Stands for a network in a mark
pub fn network(name: &[u8]) -> u64 {
    u64::from_be_bytes(Digests::sha256(name)[..8].try_into().unwrap())
}
fn former(id: [u16; 2]) -> String {
    format!("{FORMER}/{:04x}-{:04x}", id[0], id[1])
}
fn text() -> String {
    fs::read_to_string(MARKS).unwrap_or_default()
}
fn write(id: [u16; 2], mark: Option<&Mark>) -> Result<()> {
    let saved = fs::write_bytes(MARKS, wifi_trial::changed(&text(), id, mark).as_bytes());
    fs::sync();
    saved.map_err(|_| failed())
}
pub fn trials() -> Vec<Mark> {
    wifi_trial::all(&text()).filter(|m| !m.good).collect()
}
/// A new package has just replaced another one, and its driver runs.
pub fn begin(id: [u16; 2], version: &str, network: Option<u64>) -> Result<()> {
    // First of all, so that `resume` can finish this if the computer stops.
    write(id, Some(&Mark { id, good: false, version: version.into(), network }))?;
    // The package before a trial is the one that has worked. One that was on
    // trial itself is not worth keeping.
    if exists(windows::PREVIOUS) && !exists(&former(id)) {
        if !exists(FORMER) && fs::mkdir(FORMER) != 0 || fs::rename(windows::PREVIOUS, &former(id)) != 0 {
            return Err(failed());
        }
    }
    windows::keep();
    Ok(())
}
/// It made a connection, so the former package can go.
pub fn accept(mark: &Mark) -> Result<()> {
    write(mark.id, Some(&Mark { good: true, network: None, ..mark.clone() }))?;
    clear(&former(mark.id));
    fs::sync();
    Ok(())
}
/// Bring the former package back. False if there is none, then the new one
/// stays: a driver that may work is better than no driver.
pub fn go_back(device: &libinf::Hardware) -> Result<bool> {
    let id = [device.vendor, device.device];
    let kept = former(id);
    if !exists(&kept) && windows::shared(device).is_none() {
        return Ok(false);
    }
    if exists(&folder(id)) {
        windows::take_out(id)?;
    }
    if exists(&kept) && fs::rename(&kept, &folder(id)) != 0 {
        return Err(failed());
    }
    write(id, None)?;
    Ok(true)
}
/// The user removed the driver, or it has no trial any more.
pub fn forget(id: [u16; 2]) {
    if wifi_trial::all(&text()).any(|m| m.id == id) {
        let _ = write(id, None);
    }
    clear(&former(id));
}
/// Once at each start, before the trials go on. Up to 0.7.12302 an update
/// replaced a Wi-Fi driver that worked and never looked whether the new one
/// does. Where the old one is still there, as a package for several cards, the
/// new one has to prove itself now.
pub fn resume(device: &libinf::Hardware) -> Result<()> {
    let id = [device.vendor, device.device];
    let own = folder(id);
    if exists(&former(id)) && !exists(&own) {
        // The computer stopped while the package was on its way back.
        if fs::rename(&former(id), &own) != 0 {
            return Err(failed());
        }
        return write(id, None);
    }
    if exists(&own) && libinf::chosen(&windows::choice(windows::PREVIOUS)).contains(&(id[0], id[1])) {
        // It stopped before the new driver was on trial, perhaps because of it.
        return begin(id, &windows::version_in(&own).unwrap_or_default(), None);
    }
    let known = wifi_trial::all(&text()).any(|m| m.id == id);
    if known || !exists(&own) || windows::shared(device).is_none() {
        return Ok(());
    }
    let version = windows::version_in(&own).unwrap_or_default();
    write(id, Some(&Mark { id, good: false, version, network: None }))
}
/// Tell the user. `restart`: the former driver starts only then.
pub fn tell(restart: bool) {
    let _ = fs::write_bytes(NEWS, if restart { b"restart" } else { b"back" });
}
/// What to tell, once: whether a restart is needed
pub fn news() -> Option<bool> {
    let text = fs::read_to_vec(NEWS).ok()?;
    fs::unlink(NEWS);
    Some(text == b"restart")
}
