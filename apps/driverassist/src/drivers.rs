//! Tries drivers that the developer signed. The kernel decides whether it takes
//! them. This only passes them on and remembers the newest one, in case the
//! computer stops.
use alloc::{format, string::String, vec::Vec};
use anyos_std::{driver_visit, process};
use libassist::{end::unhex, message::Answer};

use crate::{facts::cleaned, kept::Kept, lock::Lock};

/// Only this start of the app knows it, the disk forgets it with the next driver.
static CRASHED: Lock<Option<Option<String>>> = Lock::new(None);

/// None if this version of anyOS tries no drivers.
pub fn number() -> Option<[u8; 16]> {
    unhex(driver_visit::wanted().split('\n').next()?)
}

/// The driver that was tried when the computer stopped.
pub fn crashed() -> Option<String> {
    CRASHED.with(|c| {
        c.get_or_insert_with(|| {
            let name = Kept::tried();
            // Only the start after the crash tells it. A running one stays marked.
            if name.is_some() && driver_visit::drivers().is_empty() {
                Kept::trying(None);
            }
            name
        })
        .clone()
    })
}

/// "name NAME" of the permission. The kernel reads the rest.
fn name(permit: &[u8]) -> Option<&str> {
    let text = core::str::from_utf8(permit).ok()?;
    let name = text.lines().find_map(|l| l.strip_prefix("name "))?;
    name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-').then_some(name)
}

pub fn load(permit: &[u8], signature: &[u8], driver: &[u8]) -> Answer {
    crashed();
    let Some(name) = name(permit) else { return Answer::Refused("the permission has no name".into()) };
    // On the disk before the driver can stop the computer.
    if !Kept::trying(Some(name)) {
        return Answer::Refused("the visit could not be saved".into());
    }
    match driver_visit::try_driver(permit, signature, driver) {
        Ok(()) => Answer::Done,
        Err(why) => {
            Kept::trying(newest().as_deref());
            Answer::Refused(cleaned(&why))
        }
    }
}

/// None if this version of anyOS keeps no drivers.
pub fn computer() -> Option<([u8; 16], u32)> {
    let text = driver_visit::computer();
    let (number, interface) = text.split_once('\n')?;
    Some((unhex(number)?, interface.parse().ok()?))
}
pub fn keep(permit: &[u8], signature: &[u8], driver: &[u8]) -> Answer {
    driver_visit::offer(permit, signature, driver).map_or_else(|why| Answer::Refused(cleaned(&why)), |()| Answer::Done)
}
/// Whether the person has to be asked.
pub fn offered() -> bool {
    driver_visit::stayed().lines().any(|l| l.split('\t').nth(2) == Some("offered"))
}

/// Name and state of the drivers that are loaded.
fn loaded() -> Vec<(String, String)> {
    let line = |line: &str| {
        let mut parts = line.split('\t');
        Some((parts.next()?.into(), parts.next()?.into()))
    };
    driver_visit::drivers().lines().filter_map(line).filter(|(_, state): &(String, String)| !matches!(&state[..], "" | "unloaded" | "rejected")).collect()
}
/// A crash is most likely the fault of this one.
fn newest() -> Option<String> {
    loaded().pop().map(|(name, _)| name)
}

pub fn status() -> Answer {
    let all = driver_visit::drivers();
    if all.is_empty() {
        return Answer::Status { state: "no driver loaded".into(), why: String::new(), printed: String::new() };
    }
    let mut printed = String::new();
    for name in all.lines().filter_map(|l| l.split('\t').next()) {
        printed.push_str(&format!("--- {name}\n{}", driver_visit::printed(name)));
    }
    Answer::Status { state: cleaned(&all), why: String::new(), printed: cleaned(&printed) }
}

/// Waits until it is gone.
pub fn unload(name: &str) -> Answer {
    if !driver_visit::unload_driver(name) {
        return Answer::Refused("this driver is not loaded, or it cannot be unloaded now".into());
    }
    let state = || loaded().into_iter().find(|(n, _)| n == name).map(|(_, state)| state);
    for _ in 0..50 {
        if state().as_deref() != Some("stopping") {
            break;
        }
        process::sleep(100);
    }
    if state().is_some() {
        return Answer::Refused("the driver did not release everything, restart the computer".into());
    }
    Kept::trying(newest().as_deref());
    Answer::Done
}

/// Before an orderly restart, which is no crash.
pub fn leave() {
    for (name, _) in loaded().iter().rev() {
        unload(name);
    }
    Kept::trying(None);
}
