//! SYS_DRIVER_VISIT (736): the session in which drivers from outside are
//! tried. op, address, length. Versions without it always answer 0.
//!
//! | op | | who |
//! |---|---|---|
//! | 0 | 1 + restarts that are left, 0 without a visit | all |
//! | 1 | begin with this data, 1 if it is kept | the application, once approved |
//! | 2, 3 | read (length) and replace (1) the data | the program of the visit |
//! | 4 | end. For the desktop it returns only when the drivers are gone, otherwise the computer restarts | the program of the visit and the desktop before a sign-in |
//! | 5 | restart the computer | the program of the visit |
//! | 6 | start the program, its TID | the desktop before a sign-in |
//! | 7 | text: what a permission has to name | the program of the visit |
//! | 8 | try a driver: permission, signature, file | the program of the visit |
//! | 9 | text: how the drivers are | the program of the visit |
//! | 10 | text: what the driver with the name at the address printed | the program of the visit |
//! | 11 | unload the driver with this name | the program of the visit |
//! | 12 | the developer is connected, so restarts count anew | the program of the visit |
//! | 13 | 1 if this version tries drivers | all |
//! | 14 | configuration space of the PCI device whose bus, slot and function the data begin with | the program of the visit |
//! | 15 | ACPI table: the data begin with its signature and number | the program of the visit |
//! | 16 | the next start tests the graphics driver with this name | the program of the visit |
//!
//! | 17 | text: what a permission to stay has to name | the program of the visit |
//! | 18 | a driver that runs may stay: permission, signature, file | the program of the visit |
//! | 19 | the person agrees (length 1) or not (0) that those stay, 1 if that is kept | the program of the visit |
//! | 20 | text: the drivers that stayed | all |
//! | 23 | ask an administrator whether those that were offered may stay: 1 waiting, 2 allowed, 3 denied | the program of the visit |
//! | 21, 22 | remove the driver with this name, or load a blocked one again | driverctl, once approved |
//!
//! 14 and 15 answer the whole length and replace the data if they fit.
//! 7 to 11 and 16 exist only with the feature `visit-drivers`, 19 to 22 with
//! `kept-drivers`, 17 and 18 with both.
//!
//! Texts answer their length. 8 and 18 answer u32::MAX if it worked, otherwise the
//! length of the reason, which replaces the beginning of the data.
#[cfg(not(all(feature = "driver-visit", target_arch = "x86_64")))]
pub fn dispatch(_op: u32, _address: u64, _length: u32) -> u32 {
    0
}

#[cfg(all(feature = "driver-visit", target_arch = "x86_64"))]
pub fn dispatch(op: u32, address: u64, length: u32) -> u32 {
    use super::{authorization, helpers::{copy_to_user_bytes, copy_user_bytes}, is_compositor};
    #[cfg(feature = "visit-drivers")]
    use crate::drivers::module::trying;
    #[cfg(feature = "kept-drivers")]
    use crate::drivers::module::stay;
    use crate::{drivers::module::visit, task::{scheduler, users::driver_visit}};
    let data = || copy_user_bytes(address, length as usize, visit::MOST_DATA).map(|d| d[..].to_vec());
    let text = |text: &str| {
        let n = text.len().min(length as usize);
        if n != 0 && copy_to_user_bytes(address, &text.as_bytes()[..n], n) { n as u32 } else { 0 }
    };
    let desktop = || is_compositor() && scheduler::current_thread_is_root();
    match op {
        0 => visit::state().map_or(0, |left| 1 + left as u32),
        1 if authorization::driver_visit() => {
            let done = data().is_some_and(visit::open);
            authorization::spend(authorization::DRIVER_VISIT);
            done as u32
        }
        2 => {
            let Some(data) = visit::data().filter(|d| d.len() <= length as usize) else { return 0 };
            if copy_to_user_bytes(address, &data, data.len()) { data.len() as u32 } else { 0 }
        }
        3 => data().is_some_and(visit::keep) as u32,
        4 if driver_visit::is_current() || desktop() => {
            visit::close();
            // The sign-in follows as soon as the desktop goes on.
            if desktop() && !visit::left() {
                return super::sys_shutdown(1);
            }
            1
        }
        5 if visit::may_restart() => {
            visit::restarts();
            super::sys_shutdown(1)
        }
        6 if desktop() => visit::program(),
        12 => visit::connected() as u32,
        13 => cfg!(feature = "visit-drivers") as u32,
        7..=11 | 14..=19 | 23 if !driver_visit::is_current() => 0,
        14 | 15 => {
            let Some(asked) = copy_user_bytes(address, 5, 5).filter(|_| length >= 5) else { return 0 };
            let found = if op == 14 { config([asked[0], asked[1], asked[2]]) } else { table(&asked) };
            let Some(found) = found else { return 0 };
            if found.len() <= length as usize && !copy_to_user_bytes(address, &found, found.len()) {
                return 0;
            }
            found.len() as u32
        }
        #[cfg(feature = "visit-drivers")]
        16 => {
            let Some(name) = copy_user_bytes(address, length as usize, 32) else { return 0 };
            visit::test(core::str::from_utf8(&name).unwrap_or("")) as u32
        }
        #[cfg(feature = "visit-drivers")]
        7 => text(&trying::wanted()),
        #[cfg(feature = "visit-drivers")]
        8 => {
            let Some(data) = copy_user_bytes(address, length as usize, trying::MOST) else { return text("incomplete") };
            trying::load(&data).map_or_else(|why| text(if why.is_empty() { "unknown" } else { &why }), |()| u32::MAX)
        }
        #[cfg(feature = "visit-drivers")]
        9 => text(&trying::status()),
        #[cfg(feature = "visit-drivers")]
        10 => {
            // The name ends with a zero, the text replaces it.
            let Some(data) = copy_user_bytes(address, length.min(65) as usize, 65) else { return 0 };
            let name = data.split(|&b| b == 0).next().unwrap_or(&[]);
            text(&trying::printed(core::str::from_utf8(name).unwrap_or(""), length as usize))
        }
        #[cfg(feature = "visit-drivers")]
        11 => {
            let Some(name) = copy_user_bytes(address, length as usize, 64) else { return 0 };
            trying::unload(core::str::from_utf8(&name).unwrap_or("")) as u32
        }
        #[cfg(all(feature = "visit-drivers", feature = "kept-drivers"))]
        17 => text(&stay::wanted()),
        #[cfg(all(feature = "visit-drivers", feature = "kept-drivers"))]
        18 => {
            let Some(data) = copy_user_bytes(address, length as usize, trying::MOST) else { return text("incomplete") };
            stay::offer(&data).map_or_else(|why| text(if why.is_empty() { "unknown" } else { &why }), |()| u32::MAX)
        }
        #[cfg(feature = "kept-drivers")]
        19 if length != 1 => stay::decline() as u32,
        #[cfg(feature = "kept-drivers")]
        19 => {
            let (question, about) = stay::question();
            (authorization::drivers_may_stay(&question, &about) && stay::agreed(&about)) as u32
        }
        #[cfg(feature = "kept-drivers")]
        23 => {
            let (question, about) = stay::question();
            authorization::keep_drivers(&question, about)
        }
        #[cfg(feature = "kept-drivers")]
        20 => text(&stay::list()),
        #[cfg(feature = "kept-drivers")]
        21 | 22 => {
            let Some(name) = copy_user_bytes(address, length as usize, 64) else { return 0 };
            let name = core::str::from_utf8(&name).unwrap_or("");
            let action = if op == 21 { authorization::REMOVE_DRIVER } else { authorization::INSTALL_DRIVER };
            if !authorization::driver_change(action, name) {
                return 0;
            }
            let done = if op == 21 { stay::remove(name) } else { stay::retry(name) };
            authorization::spend(action);
            done as u32
        }
        _ => 0,
    }
}

/// Only devices that exist, because others can stop some bridges.
#[cfg(all(feature = "driver-visit", target_arch = "x86_64"))]
fn config([bus, slot, function]: [u8; 3]) -> Option<alloc::vec::Vec<u8>> {
    use crate::drivers::pci;
    pci::devices().iter().find(|d| (d.bus, d.device, d.function) == (bus, slot, function))?;
    let words = (0..=252).step_by(4).flat_map(|at| pci::pci_config_read32(bus, slot, function, at).to_le_bytes());
    Some(words.collect())
}

/// Others can hold the product key of the computer or its serial number.
#[cfg(all(feature = "driver-visit", target_arch = "x86_64"))]
fn table(asked: &[u8]) -> Option<alloc::vec::Vec<u8>> {
    const TABLES: [&[u8; 4]; 7] = [b"DSDT", b"SSDT", b"FACP", b"APIC", b"MCFG", b"DMAR", b"IVRS"];
    let name = TABLES.into_iter().find(|t| asked.starts_with(&t[..]))?;
    crate::arch::x86::acpi_pm::table(name, usize::from(asked[4]))
}
