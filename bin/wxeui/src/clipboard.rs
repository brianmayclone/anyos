//! Carries text or a file list between a Windows program and the clipboard of anyOS.
use anyos_std::{ipc, vec};
use core::sync::atomic::Ordering;
use libcompositor_client::TrayClient;
use libdesktop::uri_list as uri;
use libwxeui::clipboard::{Transfer, FILE_BYTES, READ, READ_FILES, TEXT_BYTES, WRITE, WRITE_FILES};

/// Arguments: shared region, thread that lent it, direction.
pub fn run(args: &str) {
    let mut args = args.split(' ').map(|s| s.parse::<u32>());
    let (Some(Ok(id)), Some(Ok(owner)), Some(Ok(direction))) = (args.next(), args.next(), args.next()) else {
        return;
    };
    match direction {
        READ | WRITE => exchange::<TEXT_BYTES>(id, owner, direction),
        READ_FILES | WRITE_FILES => exchange::<FILE_BYTES>(id, owner, direction),
        _ => {}
    }
}

fn exchange<const N: usize>(id: u32, owner: u32, direction: u32) {
    let address = ipc::shm_map_transfer(id, owner, core::mem::size_of::<Transfer<N>>() as u32);
    if address == 0 {
        return;
    }
    let transfer = unsafe { &*(address as *const Transfer<N>) };
    if let Some(client) = TrayClient::init() {
        let mut buf = vec![0u8; N];
        let ok = match direction {
            READ => {
                let n = client.clipboard_text(&mut buf);
                transfer.set(&buf[..n])
            }
            WRITE => transfer.get(&mut buf).map(|text| client.set_clipboard_text(text)).is_some(),
            READ_FILES => {
                let mut paths = vec![0u8; N];
                client.clipboard_uri_list(&mut buf)
                    .and_then(|n| uri::decode(&buf[..n], &mut paths))
                    .is_some_and(|n| transfer.set(&paths[..n]))
            }
            WRITE_FILES => {
                let mut list = vec![0u8; N];
                transfer.get(&mut buf)
                    .and_then(|paths| uri::encode(paths, &mut list))
                    .is_some_and(|n| client.set_clipboard_uri_list(&list[..n]))
            }
            _ => false,
        };
        transfer.done.store(ok as u32, Ordering::Release);
    }
    ipc::shm_unmap(id);
}
