//! Graphics cards of this computer, with the board: most drivers for notebooks are
//! for the boards of one maker.
use libprep::graphics::Card;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub card: Card,
    pub name: String,
}
impl Found {
    fn new(card: Card, name: Option<String>) -> Self {
        let maker = match card.vendor {
            0x10de => "NVIDIA",
            0x1002 => "AMD",
            _ => "Intel",
        };
        // Lists write `GA102 [GeForce RTX 3080]`, people know the second part.
        let name = name.map(|n| match n.split_once('[').and_then(|(_, n)| n.rsplit_once(']')) {
            Some((inside, _)) => inside.to_string(),
            None => n,
        });
        let name = match name.filter(|n| !n.trim().is_empty()) {
            Some(n) if n.to_lowercase().contains(&maker.to_lowercase()) => n,
            Some(n) => format!("{maker} {n}"),
            None => format!("{maker} {:04x}:{:04x}", card.vendor, card.device),
        };
        Self { card, name }
    }
}

/// Cards whose driver anyOS can start. Two of a kind need it once.
pub fn list() -> Vec<Found> {
    let mut all: Vec<Found> = system::cards().into_iter().filter(|(c, _)| c.served()).map(|(c, n)| Found::new(c, n)).collect();
    all.sort_by_key(|f| (f.card.vendor, f.card.device));
    all.dedup_by_key(|f| (f.card.vendor, f.card.device));
    all
}

#[cfg(target_os = "linux")]
mod system {
    use super::Card;
    use std::{fs, path::Path};

    pub fn cards() -> Vec<(Card, Option<String>)> {
        let names = ["/usr/share/misc/pci.ids", "/usr/share/hwdata/pci.ids"].iter().find_map(|p| fs::read(p).ok());
        let names = names.map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        below(Path::new("/sys/bus/pci/devices"), &names)
    }
    pub(super) fn below(root: &Path, names: &str) -> Vec<(Card, Option<String>)> {
        let all = fs::read_dir(root).into_iter().flatten().flatten();
        all.filter_map(|e| {
            let number = |file: &str| {
                let text = fs::read_to_string(e.path().join(file)).ok()?;
                u32::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok()
            };
            (number("class")? >> 16 == 3).then_some(())?;
            let id = |file| number(file).map(|n| n as u16);
            let (vendor, device) = (id("vendor")?, id("device")?);
            let board = id("subsystem_vendor").zip(id("subsystem_device")).filter(|b| b.0 != 0).map(|(v, d)| [v, d]);
            let card = Card { vendor, device, board, revision: id("revision").unwrap_or(0) };
            Some((card, name(names, vendor, device)))
        })
        .collect()
    }
    fn name(list: &str, vendor: u16, device: u16) -> Option<String> {
        let (vendor, device) = (format!("{vendor:04x}  "), format!("\t{device:04x}  "));
        let mut lines = list.lines().skip_while(|l| !l.starts_with(&vendor)).skip(1);
        lines.by_ref().take_while(|l| l.starts_with('\t') || l.starts_with('#')).find_map(|l| l.strip_prefix(&device)).map(Into::into)
    }
}

#[cfg(windows)]
mod system {
    use super::{key, Card};
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ};

    const PCI: &str = "SYSTEM\\CurrentControlSet\\Enum\\PCI";
    const DISPLAY: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn below(path: &str) -> Vec<String> {
        let (path, mut found) = (wide(path), Vec::new());
        unsafe {
            let mut key: HKEY = std::mem::zeroed();
            if RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ, &mut key) != 0 {
                return found;
            }
            for i in 0.. {
                let mut name = [0u16; 256];
                let mut n = name.len() as u32;
                let none = std::ptr::null_mut();
                if RegEnumKeyExW(key, i, name.as_mut_ptr(), &mut n, std::ptr::null(), none, std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                    break;
                }
                found.push(String::from_utf16_lossy(&name[..n as usize]));
            }
            RegCloseKey(key);
        }
        found
    }
    fn text(path: &str, value: &str) -> Option<String> {
        let (path, value, mut b) = (wide(path), wide(value), [0u16; 1024]);
        let mut n = std::mem::size_of_val(&b) as u32;
        let end = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, path.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), b.as_mut_ptr().cast(), &mut n)
        };
        (end == 0).then(|| String::from_utf16_lossy(&b[..n as usize / 2]).trim_end_matches('\0').to_string())
    }
    pub fn cards() -> Vec<(Card, Option<String>)> {
        let mut found = Vec::new();
        for device in below(PCI) {
            let Some(card) = key(&device) else { continue };
            for place in below(&format!("{PCI}\\{device}")) {
                let path = format!("{PCI}\\{device}\\{place}");
                let display = text(&path, "ClassGUID").is_some_and(|c| c.eq_ignore_ascii_case(DISPLAY));
                // Windows also keeps cards that are gone. Only present ones have this key.
                if display && below(&path).iter().any(|k| k.eq_ignore_ascii_case("Control")) {
                    // `@oem12.inf,%name%;NVIDIA GeForce`
                    let name = text(&path, "DeviceDesc").map(|n| n.rsplit(';').next().unwrap_or("").to_string());
                    found.push((card, name));
                }
            }
        }
        found
    }
}
#[cfg(not(any(windows, target_os = "linux")))]
mod system {
    pub fn cards() -> Vec<(super::Card, Option<String>)> {
        Vec::new()
    }
}

/// `VEN_10DE&DEV_2F04&SUBSYS_53201028&REV_A1`, the name of a device in Windows
#[cfg(any(windows, test))]
fn key(name: &str) -> Option<Card> {
    let part = |start: &str| name.split('&').find_map(|p| p.strip_prefix(start)).and_then(|n| u32::from_str_radix(n, 16).ok());
    let board = part("SUBSYS_").map(|n| [n as u16, (n >> 16) as u16]).filter(|b| b[0] != 0);
    Some(Card { vendor: part("VEN_")? as u16, device: part("DEV_")? as u16, board, revision: part("REV_").unwrap_or(0) as u16 })
}

#[cfg(test)]
mod tests {
    use super::*;
    const CARD: Card = Card { vendor: 0x10de, device: 0x2f04, board: Some([0x1028, 0x5320]), revision: 0xa1 };
    #[test]
    fn reads_the_name_of_a_device_in_windows() {
        assert_eq!(key("VEN_10DE&DEV_2F04&SUBSYS_53201028&REV_A1"), Some(CARD));
        assert_eq!(key("VEN_8086&DEV_1912&SUBSYS_00000000&REV_06").unwrap().board, None);
        assert_eq!(key("nonsense"), None);
    }
    #[test]
    fn names_a_card() {
        let name = |n: Option<&str>| Found::new(CARD, n.map(Into::into)).name;
        assert_eq!(name(Some("GB205 [GeForce RTX 5070]")), "NVIDIA GeForce RTX 5070");
        assert_eq!(name(Some("NVIDIA GeForce RTX 5070")), "NVIDIA GeForce RTX 5070");
        assert_eq!(name(None), "NVIDIA 10de:2f04");
    }
    #[test]
    #[cfg(target_os = "linux")]
    fn finds_the_cards_in_linux() {
        let root = std::env::temp_dir().join(format!("anyos-prep-{}-cards", std::process::id()));
        for (place, class) in [("0000:01:00.0", "0x030000"), ("0000:01:00.1", "0x040300")] {
            let at = root.join(place);
            std::fs::create_dir_all(&at).unwrap();
            let files = [("class", class), ("vendor", "0x10de"), ("device", "0x2f04"), ("subsystem_vendor", "0x1028"), ("subsystem_device", "0x5320"), ("revision", "0xa1")];
            files.iter().for_each(|(f, n)| std::fs::write(at.join(f), format!("{n}\n")).unwrap());
        }
        let names = "1002  AMD\n\t2f04  Wrong\n10de  NVIDIA Corporation\n\t2f04  GB205 [GeForce RTX 5070]\n\t\t1028 5320  Board\n8086  Intel\n";
        let found = system::below(&root, names);
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(found, [(CARD, Some("GB205 [GeForce RTX 5070]".into()))]);
    }
}
