//! Snapshot before ExitBootServices. No changes to Command, BARs or drivers.
use super::{boot, inventory, PciIo, Status};
pub(super) fn capture(owner: [u8; 3]) -> Option<inventory::Inventory> {
    let [0xb7, bus, devfn] = owner else {
        return None;
    };
    let mut list = inventory::Inventory::new(u16::from_be_bytes([bus, devfn]));
    let handles = boot::find_handles::<PciIo>().ok()?;
    for handle in handles {
        let params = boot::OpenProtocolParams {
            handle,
            agent: boot::image_handle(),
            controller: None,
        };
        let proto = unsafe {
            boot::open_protocol::<PciIo>(params, boot::OpenProtocolAttributes::GetProtocol).ok()?
        };
        let io = proto.get()?;
        let [_, bus, devfn] = super::pci_location(io)?;
        let flushed = unsafe { (io.flush)(io) } == Status::SUCCESS;
        let entry = inventory::Function::sample(u16::from_be_bytes([bus, devfn]), flushed, |off| {
            let mut word = 0u32;
            // EfiPciIoWidthUint32, one DWORD in configuration space.
            let st = unsafe { (io.read)(io, 2, off as u32, 1, &mut word) };
            (st == Status::SUCCESS).then_some(word)
        })
        .ok()?;
        list.push(entry).ok()?;
    }
    Some(list)
}

/// Observe the LOQ controller without enabling it or changing BARs.
pub(super) fn lpss_snapshot() -> Option<(Option<super::lpss::Snapshot>, Option<&'static [u8]>)> {
    for handle in boot::find_handles::<PciIo>().ok()? {
        let params = boot::OpenProtocolParams {
            handle,
            agent: boot::image_handle(),
            controller: None,
        };
        let Ok(proto) = (unsafe {
            boot::open_protocol::<PciIo>(params, boot::OpenProtocolAttributes::GetProtocol)
        }) else { continue };
        let Some(io) = proto.get() else { continue };
        if super::pci_location(io) != Some([0xb7, 0, 0x15 << 3]) {
            continue;
        }
        let read = |offset: u8| {
            let mut word = 0u32;
            let status = unsafe { (io.read)(io, 2, u32::from(offset), 1, &mut word) };
            (status == Status::SUCCESS).then_some(word)
        };
        if read(0)? != 0x51e8_8086 {
            return None;
        }
        let low = read(0x10)?;
        let high = read(0x14)?;
        let hint: Option<&'static [u8]> = if low == 4 && high == 0 {
            Some(b" lp=0")
        } else if low & 15 == 4 && high != u32::MAX {
            Some(b" lp=1")
        } else {
            None
        };
        let snapshot = super::lpss::Snapshot::sample(read).filter(|snapshot| {
            resource_matches(io, snapshot.address().unwrap_or(0))
                && super::lpss::Snapshot::sample(read).as_ref() == Some(snapshot)
        });
        return Some((snapshot, hint));
    }
    None
}


/// Verify the firmware-assigned BAR's resource descriptor without changing
/// the device configuration. PCI I/O returns a pool-allocated descriptor.
fn resource_matches(io: &PciIo, address: u64) -> bool {
    let mut resources = core::ptr::null_mut();
    let status = unsafe {
        (io.get_bar_attributes)(io, 0, core::ptr::null_mut(), &mut resources)
    };
    if status != Status::SUCCESS {
        return false;
    }
    let Some(resources) = core::ptr::NonNull::new(resources) else {
        return false;
    };
    // The protocol provides a complete descriptor list. Check the first
    // descriptor type and length before reading the full QWORD descriptor.
    let result = unsafe {
        resources.as_ptr().read() == 0x8a
            && core::slice::from_raw_parts(resources.as_ptr(), 3) == [0x8a, 0x2b, 0]
            && super::lpss::resource_matches(
                core::slice::from_raw_parts(resources.as_ptr(), 48), address
            )
    };
    let freed = unsafe { boot::free_pool(resources) }.is_ok();
    result && freed
}
