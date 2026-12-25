//! Carries one text between a Windows program and the clipboard of anyOS.
use anyos_std::{ipc, vec};
use core::sync::atomic::Ordering;
use libcompositor_client::TrayClient;
use libwxeui::clipboard::{Transfer, READ, TEXT_BYTES};

/// Arguments: shared region, thread that lent it, direction.
pub fn run(args: &str) {
    let mut args = args.split(' ').map(|s| s.parse::<u32>());
    let (Some(Ok(id)), Some(Ok(owner)), Some(Ok(direction))) = (args.next(), args.next(), args.next()) else {
        return;
    };
    let address = ipc::shm_map_transfer(id, owner, core::mem::size_of::<Transfer>() as u32);
    if address == 0 {
        return;
    }
    let transfer = unsafe { &*(address as *const Transfer) };
    if let Some(client) = TrayClient::init() {
        let mut buf = vec![0u8; TEXT_BYTES];
        let ok = if direction == READ {
            let n = client.clipboard_text(&mut buf);
            transfer.set(&buf[..n])
        } else {
            transfer.get(&mut buf).map(|text| client.set_clipboard_text(text)).is_some()
        };
        transfer.done.store(ok as u32, Ordering::Release);
    }
    ipc::shm_unmap(id);
}
