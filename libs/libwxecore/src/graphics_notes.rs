// SPDX-License-Identifier: MIT
//! The notes that Device Manager keeps with a graphics package, and how values
//! of the registry are stored. See `graphics_package`.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// What Device Manager noted when it stored the package
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Notes {
    pub(crate) inf: String,
    pub(crate) name: String,
    pub(crate) provider: String,
    pub(crate) version: String,
    pub(crate) date: String,
    /// Settings of the INF that name libraries, with paths as in the INF
    pub(crate) user: Vec<(String, Vec<String>)>,
}
pub(crate) fn notes(text: &str) -> Option<Notes> {
    text.lines().find(|l| *l == "class=display")?;
    let mut all = Notes::default();
    for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
        let field = match key {
            "inf" => &mut all.inf,
            "name" => &mut all.name,
            "provider" => &mut all.provider,
            "version" => &mut all.version,
            "date" => &mut all.date,
            "user" => {
                let mut parts = value.split('|').map(String::from);
                all.user.push((parts.next()?, parts.collect()));
                continue;
            }
            _ => continue,
        };
        *field = value.into();
    }
    (!all.inf.is_empty()).then_some(all)
}
/// Folder of the package in the driver store. Windows adds a checksum as well.
pub(crate) fn stored(text: &str, inf: &str) -> String {
    let sum = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("{}_amd64_{sum:016x}", inf.to_ascii_lowercase())
}
/// The settings of a package that name its Vulkan drivers, and their names in `nt.running`
const VULKAN: [(&str, &str); 2] = [("VulkanDriverName", "vulkan"), ("VulkanDriverNameWoW", "vulkan32")];
/// Whether programs find this setting in the registry. They reach the Vulkan driver
/// through the graphics service only. Otherwise the loader offers the card twice, and
/// a program that chooses by itself may take the driver without the service.
pub(crate) fn for_programs(setting: &str) -> bool {
    !VULKAN.iter().any(|(name, _)| name.eq_ignore_ascii_case(setting))
}
/// The lines about one card in `nt.running`. `card=` begins it, the paths are
/// those of anyOS.
pub(crate) fn running(place: [u8; 3], id: [u16; 2], folder: &str, notes: &Notes) -> String {
    let mut text = format!(
        "card={:02x}:{:02x}.{} {:04x}:{:04x}\nname={}\nversion={}\n",
        place[0], place[1], place[2], id[0], id[1], notes.name, notes.version
    );
    for (setting, key) in VULKAN {
        let found = notes.user.iter().filter(|(name, _)| name.eq_ignore_ascii_case(setting));
        for path in found.flat_map(|(_, paths)| paths) {
            text.push_str(&format!("{key}={folder}/{}\n", path.rsplit('\\').next().unwrap_or(path)));
        }
    }
    text
}

pub(crate) enum Value<'a> {
    Text(&'a str),
    List(&'a [String]),
    Number(u32),
}
impl Value<'_> {
    pub(crate) fn record(&self) -> Vec<u8> {
        let (kind, texts): (u32, Vec<&str>) = match self {
            Value::Text(t) => (1, Vec::from([*t])),
            Value::List(all) => (7, all.iter().map(String::as_str).chain([""]).collect()),
            Value::Number(n) => return [4u32, *n].iter().flat_map(|w| w.to_le_bytes()).collect(),
        };
        let units = texts.iter().flat_map(|t| t.encode_utf16().chain([0]));
        kind.to_le_bytes().into_iter().chain(units.flat_map(u16::to_le_bytes)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_notes_of_a_package() {
        let text = "device=10DE:2B85\nclass=display\ninf=nv_dispi.inf\nname=Card = 1\nprovider=NVIDIA\nversion=32.0\n\
                    date=12/01/2026\nuser=VulkanDriverName|%13%\\nv-vk64.json\nuser=UserModeDriverName|a.dll|b.dll\n";
        let all = notes(text).unwrap();
        assert_eq!((all.inf.as_str(), all.name.as_str(), all.user.len()), ("nv_dispi.inf", "Card = 1", 2));
        assert_eq!(all.user[1].1, ["a.dll", "b.dll"]);
        assert_eq!(notes("device=10DE:2B85\ninf=net.inf\n"), None);
        assert_eq!(notes("class=display\n"), None);
        let name = stored(text, "NV_dispi.inf");
        assert!(name.starts_with("nv_dispi.inf_amd64_") && name.len() == 35 && name != stored("", "NV_dispi.inf"));
    }
    #[test]
    fn names_the_vulkan_files_of_a_running_card() {
        let text = "class=display\ninf=a.inf\nname=Card\nversion=32.0\nuser=VulkanDriverName|%13%\\nv-vk64.json\n\
                    user=VulkanDriverNameWoW|%13%\\nv-vk32.json\nuser=UserModeDriverName|a.dll\n";
        assert_eq!(
            running([1, 0, 0], [0x10de, 0x2b85], "/P/10de-2b85", &notes(text).unwrap()),
            "card=01:00.0 10de:2b85\nname=Card\nversion=32.0\nvulkan=/P/10de-2b85/nv-vk64.json\n\
             vulkan32=/P/10de-2b85/nv-vk32.json\n"
        );
    }
    #[test]
    fn programs_do_not_find_the_vulkan_driver_itself() {
        assert!(!for_programs("VulkanDriverName") && !for_programs("vulkandrivernamewow"));
        assert!(for_programs("UserModeDriverName") && for_programs("OpenGLDriverName"));
    }
    #[test]
    fn a_list_ends_with_an_empty_text() {
        let list = [String::from("a"), String::from("b")];
        assert_eq!(Value::List(&list).record(), [7, 0, 0, 0, b'a', 0, 0, 0, b'b', 0, 0, 0, 0, 0]);
        assert_eq!(Value::Number(0x30002).record(), [4, 0, 0, 0, 2, 0, 3, 0]);
    }
}
