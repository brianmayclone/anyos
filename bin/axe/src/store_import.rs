//! 2FAS accounts that the first versions of AXE saved in a sealed file of
//! their own. The app gets them once, when it is opened. The sealed file stays
//! until Android has said that everything arrived.
use super::{info, read, TWO_FAS};
use anyos_std::{format, fs, i18n::t, println, process, String, Vec};
use libkeyring::Keyring;
#[path = "store_record.rs"]
mod record;
use record::{HEADER, MAX};

const KEY: &str = "org.anyos.axe.com.twofasapp.profile.v1";
/// The release that the saved data was bound to.
const RELEASE: &str = "a2fcf26b4995e3add78b5508d3d434ebffff1e839ad0edee27a4d269f0ca1739";

fn erase(bytes: &mut [u8]) {
    for b in bytes {
        unsafe { core::ptr::write_volatile(b, 0) }
    }
}
fn sealed(dir: &str) -> String {
    format!("{dir}/AXEStore2.dat")
}

fn unseal(dir: &str) -> Result<Vec<u8>, &'static str> {
    let mut stored = read(&sealed(dir), MAX + HEADER)?;
    let mut keyring = Keyring::connect().map_err(|_| "Keyring unavailable")?;
    let mut key = keyring.load(KEY).map_err(|_| "Key unavailable")?;
    let aad = format!("AXE-v1/{}/{}{}", process::getuid(), TWO_FAS, RELEASE).into_bytes();
    let opened = <&[u8; 32]>::try_from(key.as_slice())
        .map_err(|_| "Invalid key")
        .and_then(|key| record::open(key, &aad, &mut stored).map(|body| body.to_vec()));
    erase(&mut key);
    erase(&mut stored);
    opened
}

/// Before 2FAS starts. An error means that the accounts are still only in the
/// sealed file, and the app must not begin without them.
pub fn offer(dir: &str) -> Result<(), String> {
    if info(&sealed(dir)).is_none() {
        return Ok(());
    }
    if info(&crate::apps::beside(TWO_FAS, "axe-imported")).is_some() {
        println!("AXE_IMPORT_DONE");
        return if forget(dir) { Ok(()) } else { Err(failed("Cannot remove the sealed file")) };
    }
    let mut data = unseal(dir).map_err(failed)?;
    let written = crate::apps::hand_over(TWO_FAS, "axe-import", &data);
    erase(&mut data);
    println!("AXE_IMPORT_OFFERED");
    written
}
fn failed(why: &'static str) -> String {
    println!("axe: saved 2FAS accounts: {}", why);
    t("The saved accounts of 2FAS could not be opened. They were not changed.").into()
}

/// Delete the sealed file and its key.
pub fn forget(dir: &str) -> bool {
    if info(&sealed(dir)).is_none() {
        return true;
    }
    if fs::unlink(&sealed(dir)) != 0 {
        return false;
    }
    if let Ok(mut keyring) = Keyring::connect() {
        let _ = keyring.delete(KEY);
    }
    true
}
