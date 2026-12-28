// SPDX-License-Identifier: MIT
//! Native peer for windows_clipboard_data.c. Use only in a disposable guest.
//! Report the match, never the clipboard contents. No native image format is assumed.
#![no_std]
#![no_main]
use anyos_std::{
    process,
    ui::window::{CLIPBOARD_TEXT, CLIPBOARD_URI_LIST},
};
use libcompositor_client::{raw, TrayClient};
anyos_std::entry!(main);

const CONTROL: &[u8] = b"clip2522-control";
const FILES: &[u8] = concat!(
    "file:///System/var/wxe/drive_c/clip2522/one%20file.txt\r\n",
    "file:///System/var/wxe/drive_c/clip2522/gr%C3%BCn.txt\r\n"
)
.as_bytes();

fn main() {
    let mut args = [0; 128];
    let (format, expected, write) = match process::args(&mut args) {
        "ptext" => (CLIPBOARD_TEXT, CONTROL, true),
        "gtext" => (CLIPBOARD_TEXT, CONTROL, false),
        "pfiles" => (CLIPBOARD_URI_LIST, FILES, true),
        "gfiles" => (CLIPBOARD_URI_LIST, FILES, false),
        _ => process::exit(1),
    };
    let Some(client) = TrayClient::init() else {
        process::exit(2)
    };
    let api = raw::exports();
    if write {
        (api.set_clipboard)(
            client.channel_id,
            expected.as_ptr(),
            expected.len() as u32,
            format,
        );
    }
    let mut data = [0; 256];
    let mut actual = u32::MAX;
    let n = (api.get_clipboard)(
        client.channel_id,
        client.subscription_id(),
        data.as_mut_ptr(),
        data.len() as u32,
        &mut actual,
    ) as usize;
    if n == 0 {
        process::exit(20)
    }
    if actual != format {
        process::exit(21)
    }
    if data.get(..n) != Some(expected) {
        process::exit(25)
    }
}
