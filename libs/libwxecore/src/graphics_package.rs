// SPDX-License-Identifier: MIT
//! What Windows programs find of a graphics card whose Windows driver runs: the
//! device, the key of its driver with the libraries for Direct3D and OpenGL,
//! and the package in the driver store. This is written at every start of the
//! computer, and when such a driver starts or stops later. Without a running
//! driver only the device is there, so that the setup of its vendor finds it,
//! and programs use the parts of anyOS.
use crate::graphics_notes::{for_programs, notes, running, stored, Notes, Value};
use crate::registry_names::part;
use crate::registry_store as store;
use crate::rootfs::ensure_dir;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{fs, log_warn, sys};

const PACKAGES: &str = "/System/Drivers/nt";
const REPOSITORY: &str = "Windows/System32/DriverStore/FileRepository";
/// Ways to a card that programs look for: as display device, and as adapter
const INTERFACES: [&str; 2] = ["{1ca05180-a699-450a-9a0c-de4fbe3ddd89}", "{5b45201d-f2f2-4f3b-85bb-30ff1f953599}"];
const CONTROL: &str = "800000026/KSYSTEM/KCurrentControlSet";
const DISPLAY: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";
/// The same for the rest of anyOS: the cards whose Windows driver runs, with the
/// Vulkan files of the package. Absent if none runs. Only the system writes here.
const RUNNING: &str = "/System/Drivers/nt.running";
/// Everybody reads it, its owner changes it
const ONLY_THE_SYSTEM: u16 = 0xF11;
/// Key of a device for settings of its driver
const PARAMETERS: &str = "Device Parameters";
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
    for kind in INTERFACES {
        let kind = format!("{CONTROL}/KControl/KDeviceClasses/{}", part('K', kind));
        for card in store::keys(drive, &kind) {
            for key in ["/K~0023/KControl", "/K~0023", ""] {
                clear(drive, &format!("{kind}/{card}{key}"));
            }
        }
    }
    let video = format!("{CONTROL}/KControl/KVideo");
    for card in store::keys(drive, &video) {
        let card = format!("{video}/{card}");
        for key in store::keys(drive, &card) {
            clear(drive, &format!("{card}/{key}"));
        }
        // Succeeds only for a key without entries.
        store::remove(drive, &card);
    }
    let bus = format!("{CONTROL}/KEnum/KPCI");
    for device in store::keys(drive, &bus) {
        let device = format!("{bus}/{device}");
        for instance in store::keys(drive, &device) {
            let instance = format!("{device}/{instance}");
            if store::exists(drive, &format!("{instance}/V{MARK}")) {
                store::remove(drive, &format!("{instance}/{}", part('K', "Control")));
                clear(drive, &format!("{instance}/{}", part('K', PARAMETERS)));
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

/// The key of a card below `Control\Video`. It has a GUID of its own that stays
/// the same while the card is in its place.
fn video_id(device: &sys::PciDeviceInfo) -> String {
    let [vendor, board] = device.subsystem.unwrap_or([0; 2]);
    format!(
        "{{{:04x}{:04x}-{:04x}-4{:03x}-8{:03x}-{:02x}{:02x}{:02x}{:02x}{:04x}}}",
        device.vendor, device.product, vendor, board & 0xfff, board >> 12, device.bus, device.device,
        device.function, device.revision, 0x616e
    )
}

/// The interfaces of a card. Some programs read these keys themselves.
fn announce(drive: &str, instance: &str) -> bool {
    INTERFACES.iter().all(|kind| {
        let name = format!("{}#{kind}", instance.replace('\\', "#"));
        let key = format!("{CONTROL}/KControl/KDeviceClasses/{}/{}", part('K', kind), part('K', &format!("##?#{name}")));
        let link = format!("{key}/{}", part('K', "#"));
        write(drive, &key, &[("DeviceInstance", Value::Text(instance))])
            && write(drive, &link, &[("SymbolicLink", Value::Text(&format!("\\\\?\\{name}")))])
            && write(drive, &format!("{link}/KControl"), &[("Linked", Value::Number(1))])
    })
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
    let id = video_id(device);
    // Only a device that is there has the key `Control`.
    write(drive, &key, &values)
        && store::create(drive, &format!("{key}/{}", part('K', "Control")))
        && (driver.is_none()
            || write(drive, &format!("{key}/{}", part('K', PARAMETERS)), &[("VideoID", Value::Text(&id))])
                && announce(drive, &format!("{}\\{instance}", ids[0])))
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
        .filter(|(key, _)| for_programs(key))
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
    // Windows links the second key to the first. Programs read the same in both.
    let video = format!("{CONTROL}/KControl/KVideo/{}/K0000", part('K', &video_id(device)));
    write(drive, &class, &values) && write(drive, &video, &values) && node(drive, device, Some((&driver, notes)))
}

/// Writes what the rest of anyOS reads. The kernel trusts it only if nobody else
/// may change it, so it is closed before it says anything.
fn tell(cards: &str) -> bool {
    fs::File::create(RUNNING).and_then(fs::File::finish).is_ok()
        && fs::chmod(RUNNING, ONLY_THE_SYSTEM) == 0
        && fs::write_bytes(RUNNING, cards.as_bytes()).is_ok()
}

/// Runs as the system, one at a time.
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
    if !cards.is_empty() && !tell(&cards) {
        fs::unlink(RUNNING);
        log_warn!("wxe: programs cannot find the driver of the graphics card");
    }
}
