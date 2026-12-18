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
