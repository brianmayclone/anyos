// SPDX-License-Identifier: MIT
//! Which card of this computer an open device belongs to. Only what is certain
//! counts, everything else is unknown.
use ash::vk;
use libgpu::adapters::{AdapterInfo, HAS_3D, MAKER, RENDER};

/// What the driver of the device says about it
#[derive(Clone, Copy)]
pub struct Said {
    pub vendor: u32,
    pub device: u32,
    /// Domain, bus, device, function
    pub at: Option<[u32; 4]>,
}

/// `in_virtual_card`: the renderer of a virtual card does the work. Its host
/// answers with the place of its own card, which means nothing here. Beside a card with
/// the driver of its maker nobody knows which of the two it was.
pub fn find(said: Said, in_virtual_card: bool, cards: impl Iterator<Item = AdapterInfo>) -> Option<u16> {
    if in_virtual_card {
        let mut those = cards.filter(|c| c.flags & MAKER != 0 || c.flags & (RENDER | HAS_3D) == RENDER | HAS_3D);
        let only = those.next().filter(|c| c.flags & MAKER == 0 && those.next().is_none());
        return only.map(|c| c.bdf);
    }
    let (mut only, mut count, mut exact) = (None, 0, None);
    for c in cards.filter(|c| u32::from(c.vendor) == said.vendor && u32::from(c.device) == said.device) {
        let here = (c.flags & MAKER != 0).then_some(c.bdf);
        if said.at == Some([0, u32::from(c.bdf >> 8), u32::from(c.bdf >> 3 & 31), u32::from(c.bdf & 7)]) {
            exact = here;
        }
        (only, count) = (here, count + 1);
    }
    // A single card with these numbers can only be this one, whatever slot its driver
    // names. Of two equal ones the slot decides.
    if count == 1 { only } else { exact }
}

/// # Safety
/// `physical` belongs to `instance`, which has version 1.1.
pub unsafe fn ask(instance: &ash::Instance, physical: vk::PhysicalDevice) -> Said {
    let known = instance.enumerate_device_extension_properties(physical).is_ok_and(|all| {
        all.iter().any(|e| e.extension_name_as_c_str() == Ok(vk::EXT_PCI_BUS_INFO_NAME))
    });
    let mut pci = vk::PhysicalDevicePCIBusInfoPropertiesEXT::default();
    let mut about = vk::PhysicalDeviceProperties2::default();
    if known {
        about = about.push_next(&mut pci);
    }
    instance.get_physical_device_properties2(physical, &mut about);
    let (vendor, device) = (about.properties.vendor_id, about.properties.device_id);
    Said { vendor, device, at: known.then_some([pci.pci_domain, pci.pci_bus, pci.pci_device, pci.pci_function]) }
}
