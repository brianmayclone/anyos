//! Chips whose Windows drivers can be added, by class of device. This list has
//! only names and numbers. The packages come from Microsoft.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Class {
    Wifi,
    Bluetooth,
    Ethernet,
    Input,
    Storage,
}
/// How far anyOS has run the driver, see docs/driver-compatibility.md
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tested {
    /// Works with the physical device
    Device,
    /// Works in a virtual machine or with an emulated device
    Emulated,
    /// Loads at most. Nobody has used it with the device.
    No,
}
pub struct Chip {
    /// Folder in the cache and in the image
    pub key: &'static str,
    pub name: &'static str,
    pub class: Class,
    pub usb: bool,
    /// Vendor and device. One package serves all of them.
    pub ids: &'static [(u16, u16)],
    pub tested: Tested,
}
const fn chip(key: &'static str, name: &'static str, class: Class, ids: &'static [(u16, u16)], tested: Tested) -> Chip {
    Chip { key, name, class, usb: matches!(class, Class::Bluetooth), ids, tested }
}
use Class::*;
use Tested::*;

pub const CHIPS: &[Chip] = &[
    chip("wlan-intel-ax201", "Intel AX201", Wifi, &[(0x8086, 0x02F0), (0x8086, 0xA0F0)], No),
    chip("wlan-intel-ax200", "Intel AX200", Wifi, &[(0x8086, 0x2723)], No),
    chip("wlan-intel-ax210", "Intel AX210, AX211", Wifi, &[(0x8086, 0x2725), (0x8086, 0x51F0)], No),
    chip("wlan-intel-be200", "Intel BE200", Wifi, &[(0x8086, 0x272B)], No),
    chip("wlan-intel-8265", "Intel 8260, 8265", Wifi, &[(0x8086, 0x24FD)], No),
    chip("wlan-intel-9560", "Intel 9260, 9560", Wifi, &[(0x8086, 0x2526), (0x8086, 0x9DF0)], No),
    chip("wlan-realtek-8922ae", "Realtek RTL8922AE", Wifi, &[(0x10EC, 0x8922)], Device),
    chip("wlan-realtek-8852be", "Realtek RTL8852BE", Wifi, &[(0x10EC, 0xB852)], No),
    chip("wlan-realtek-8852ce", "Realtek RTL8852CE", Wifi, &[(0x10EC, 0xC852)], No),
    chip("wlan-realtek-8822ce", "Realtek RTL8822CE", Wifi, &[(0x10EC, 0xC822)], No),
    chip("wlan-realtek-8821ce", "Realtek RTL8821CE", Wifi, &[(0x10EC, 0xC821)], No),
    chip("wlan-realtek-8723be", "Realtek RTL8723BE", Wifi, &[(0x10EC, 0xB723)], No),
    chip("wlan-mediatek-mt7921", "MediaTek MT7921", Wifi, &[(0x14C3, 0x7961)], No),
    chip("wlan-mediatek-mt7922", "MediaTek MT7922", Wifi, &[(0x14C3, 0x0616)], No),
    chip("wlan-mediatek-mt7925", "MediaTek MT7925", Wifi, &[(0x14C3, 0x7925)], No),
    chip("wlan-qualcomm-qca6174", "Qualcomm QCA6174", Wifi, &[(0x168C, 0x003E)], No),
    chip("wlan-qualcomm-wcn6855", "Qualcomm WCN6855", Wifi, &[(0x17CB, 0x1103)], No),
    chip("wlan-qualcomm-wcn7850", "Qualcomm WCN7850", Wifi, &[(0x17CB, 0x1107)], No),
    chip("wlan-broadcom-bcm4360", "Broadcom BCM4352, BCM4360", Wifi, &[(0x14E4, 0x43A0), (0x14E4, 0x43B1)], No),
    chip("wlan-atheros-ar9485", "Atheros AR9485", Wifi, &[(0x168C, 0x0032)], No),
    chip("bt-intel", "Intel", Bluetooth, &[(0x8087, 0x0026), (0x8087, 0x0032), (0x8087, 0x0033)], Emulated),
    chip("bt-realtek", "Realtek", Bluetooth, &[(0x13D3, 0x3617)], Device),
    chip("bt-mediatek", "MediaTek", Bluetooth, &[(0x0E8D, 0x7961)], Emulated),
    chip("bt-qualcomm", "Qualcomm", Bluetooth, &[(0x0CF3, 0xE360)], Emulated),
    chip("bt-broadcom", "Broadcom", Bluetooth, &[(0x0B05, 0x17CB)], Emulated),
    chip("lan-realtek-8168", "Realtek RTL8111, RTL8168", Ethernet, &[(0x10EC, 0x8168)], No),
    chip("lan-realtek-8125", "Realtek RTL8125", Ethernet, &[(0x10EC, 0x8125)], No),
    chip("lan-intel-i225", "Intel I225, I226", Ethernet, &[(0x8086, 0x15F3), (0x8086, 0x125C)], No),
    chip("lan-intel-i219", "Intel I219", Ethernet, &[(0x8086, 0x0D4F), (0x8086, 0x15FB)], No),
    chip("lan-intel-82574", "Intel 82574L", Ethernet, &[(0x8086, 0x10D3)], Emulated),
    chip("i2c-intel-cometlake", "Intel, 10. Generation", Input, &[(0x8086, 0x02E8), (0x8086, 0x02E9)], Emulated),
    chip("i2c-intel-tigerlake", "Intel, 11. Generation", Input, &[(0x8086, 0xA0E8), (0x8086, 0xA0E9)], No),
    chip("i2c-intel-alderlake", "Intel, 12. und 13. Generation", Input, &[(0x8086, 0x51E8), (0x8086, 0x51E9)], Emulated),
    chip("disk-intel-vmd", "Intel VMD", Storage, &[(0x8086, 0x9A0B), (0x8086, 0x467F), (0x8086, 0xA77F)], No),
];
