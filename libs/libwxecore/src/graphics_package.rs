// SPDX-License-Identifier: MIT
//! What Windows programs find of a graphics card whose Windows driver runs: the
//! device, the key of its driver with the libraries for Vulkan and Direct3D,
//! and the package in the driver store. The kernel starts such a driver only
//! while the computer starts, so this is written once then. Without a running
//! driver only the device is there, so that the setup of its vendor finds it,
//! and programs use the parts of anyOS.
use crate::graphics_notes::{notes, running, stored, Notes, Value};
use crate::registry_names::part;
use crate::registry_store as store;
use crate::rootfs::ensure_dir;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{fs, log_warn, sys};

const PACKAGES: &str = "/System/Drivers/nt";
const REPOSITORY: &str = "Windows/System32/DriverStore/FileRepository";
const CONTROL: &str = "800000026/KSYSTEM/KCurrentControlSet";
const DISPLAY: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";
/// The same for the rest of anyOS: the cards whose Windows driver runs, with the
/// Vulkan files of the package. Absent if none runs. Only the system writes here.
const RUNNING: &str = "/System/Drivers/nt.running";
/// Name of a value that marks the entries of this module
const MARK: &str = "WxeGraphicsPackage";

fn write(drive: &str, key: &str, values: &[(&str, Value)]) -> bool {
    // The mark comes first, so that an interrupted run is cleaned up.
    store::create(drive, key)
        && [(MARK, Value::Number(1))]
            .iter()
            .chain(values)
            .all(|(name, value)| store::write(drive, &format!("{key}/{}", part('V', name)), &value.record()))
}
/// Remove a key of this module with its values.
fn clear(drive: &str, key: &str) {
    if store::exists(drive, &format!("{key}/V{MARK}")) {
        for value in store::values(drive, key) {
            store::remove(drive, &format!("{key}/{value}"));
        }
        store::remove(drive, key);
    }
}
fn clear_all(drive: &str) {
    let class = format!("{CONTROL}/KControl/KClass/{}", part('K', DISPLAY));
    for key in store::keys(drive, &class) {
        clear(drive, &format!("{class}/{key}"));
    }
    let bus = format!("{CONTROL}/KEnum/KPCI");
    for device in store::keys(drive, &bus) {
        let device = format!("{bus}/{device}");
        for instance in store::keys(drive, &device) {
            let instance = format!("{device}/{instance}");
            if store::exists(drive, &format!("{instance}/V{MARK}")) {
                store::remove(drive, &format!("{instance}/{}", part('K', "Control")));
            }
            clear(drive, &instance);
        }
        // Succeeds only for a key without entries.
        store::remove(drive, &device);
    }
    let folder = format!("{drive}/{REPOSITORY}");
    for entry in fs::read_dir(&folder).into_iter().flatten().filter(|e| e.is_symlink) {
        let path = format!("{folder}/{}", entry.name);
        let mut to = [0; 256];
        let length = fs::readlink(&path, &mut to) as usize;
        if to.get(..length).is_some_and(|t| t.starts_with(PACKAGES.as_bytes())) {
            fs::unlink(&path);
        }
    }
}

/// The card as a device of Plug and Play, with its driver if one runs
fn node(drive: &str, device: &sys::PciDeviceInfo, driver: Option<(&str, &Notes)>) -> bool {
    let [vendor, board] = device.subsystem.unwrap_or([0; 2]);
    let chip = format!("PCI\\VEN_{:04X}&DEV_{:04X}", device.vendor, device.product);
    let class = format!("CC_{:02X}{:02X}", device.class[0], device.class[1]);
    let full = format!("{class}{:02X}", device.class[2]);
    let this = format!("{chip}&SUBSYS_{board:04X}{vendor:04X}");
    let revision = format!("REV_{:02X}", device.revision);
    let maker = format!("PCI\\VEN_{:04X}", device.vendor);
    let ids = [format!("{this}&{revision}"), this.clone(), format!("{chip}&{full}"), format!("{chip}&{class}")];
    let wider = [
        format!("{chip}&{revision}"), chip.clone(), format!("{maker}&{full}"), format!("{maker}&{class}"),
        maker, format!("PCI\\{full}"), format!("PCI\\{class}"),
    ];
    let instance = format!("4&{:x}&0&{:04X}", device.bus, u32::from(device.device) << 3 | u32::from(device.function));
    let place = format!("PCI bus {}, device {}, function {}", device.bus, device.device, device.function);
    let key = format!("{CONTROL}/KEnum/KPCI/{}/{}", part('K', &ids[0]["PCI\\".len()..]), part('K', &instance));
    let mut values = Vec::from([
        ("Class", Value::Text("Display")),
        ("ClassGUID", Value::Text(DISPLAY)),
        ("DeviceDesc", Value::Text(driver.map_or("Video Controller", |(_, notes)| notes.name.as_str()))),
        ("HardwareID", Value::List(&ids)),
        ("CompatibleIDs", Value::List(&wider)),
        ("LocationInformation", Value::Text(&place)),
        ("BusNumber", Value::Number(device.bus.into())),
        ("Address", Value::Number(u32::from(device.device) << 16 | u32::from(device.function))),
        ("ConfigFlags", Value::Number(0)),
    ]);
    if let Some((driver, notes)) = driver {
        values.extend([("Mfg", Value::Text(&notes.provider)), ("Driver", Value::Text(driver))]);
    }
    // Only a device that is there has this key.
    write(drive, &key, &values) && store::create(drive, &format!("{key}/{}", part('K', "Control")))
}

fn show(drive: &str, number: usize, device: &sys::PciDeviceInfo, folder: &str, text: &str, notes: &Notes) -> bool {
    let name = stored(text, &notes.inf);
    let repository = format!("{drive}/{REPOSITORY}");
    let mut path = String::from(drive);
    for part in REPOSITORY.split('/') {
        path = format!("{path}/{part}");
        if !ensure_dir(&path) {
            return false;
        }
    }
    if fs::symlink(folder, &format!("{repository}/{name}")) != 0 {
        return false;
    }
    let local = format!("C:\\{}\\{name}\\", REPOSITORY.replace('/', "\\"));
    let id = format!("PCI\\VEN_{:04X}&DEV_{:04X}", device.vendor, device.product);
    let driver = format!("{DISPLAY}\\{number:04}");
    let libraries: Vec<(&str, Vec<String>)> = notes
        .user
        .iter()
        .map(|(key, paths)| {
            // One text may name several, with commas.
            let one = |p: &str| format!("{local}{}", p.rsplit('\\').next().unwrap_or(p));
            let file = |p: &String| p.split(',').map(one).collect::<Vec<_>>().join(",");
            (key.as_str(), paths.iter().map(file).collect())
        })
        .collect();
    let mut values = Vec::from([
        ("DriverDesc", Value::Text(&notes.name)),
        ("ProviderName", Value::Text(&notes.provider)),
        ("DriverVersion", Value::Text(&notes.version)),
        ("DriverDate", Value::Text(&notes.date)),
        ("InfPath", Value::Text(&notes.inf)),
        ("MatchingDeviceId", Value::Text(&id)),
    ]);
    values.extend(libraries.iter().map(|(key, paths)| (*key, Value::List(paths))));
    let class = format!("{CONTROL}/KControl/KClass/{}/K{number:04}", part('K', DISPLAY));
    write(drive, &class, &values) && node(drive, device, Some((&driver, notes)))
}

/// Runs once at every start of the computer, as the system.
pub(crate) fn refresh(drive: &str) {
    clear_all(drive);
    fs::unlink(RUNNING);
    let mut number = 0;
    let mut cards = String::new();
    for device in sys::pci_devices().unwrap_or_default().iter().filter(|d| d.class[0] == 3) {
        let folder = format!("{PACKAGES}/{:04x}-{:04x}", device.vendor, device.product);
        let status = sys::windows_driver_status([device.bus, device.device, device.function]);
        let runs = status.is_some_and(|[_, status]| status == "running");
        let text = if runs { fs::read_to_string(&format!("{folder}/install.conf")).ok() } else { None };
        let good = match text.as_ref().and_then(|text| Some((text, notes(text)?))) {
            Some((text, notes)) => {
                number += 1;
                let place = [device.bus, device.device, device.function];
                cards.push_str(&running(place, [device.vendor, device.product], &folder, &notes));
                show(drive, number - 1, device, &folder, text, &notes)
            }
            None => node(drive, device, None),
        };
        if !good {
            log_warn!("wxe: Windows programs cannot use the driver of the graphics card");
            clear_all(drive);
            break;
        }
    }
    if !cards.is_empty() && fs::write_bytes(RUNNING, cards.as_bytes()).is_err() {
        fs::unlink(RUNNING);
        log_warn!("wxe: programs cannot find the driver of the graphics card");
    }
}
