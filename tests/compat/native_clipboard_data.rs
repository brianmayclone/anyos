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
    let mode = process::args(&mut args);
    let Some(client) = TrayClient::init() else {
        process::exit(2)
    };
    if mode == "pmax" {
        let prefix = b"file:///System/var/wxe/drive_c/clip2522/";
        let mut list = anyos_std::vec![b'a'; 65536];
        for (i, line) in list.chunks_exact_mut(64).enumerate() {
            line[..prefix.len()].copy_from_slice(prefix);
            line[62..].copy_from_slice(b"\r\n");
            for digit in 0..4 {
                line[61 - digit] = b'0' + ((i / 10usize.pow(digit as u32)) % 10) as u8;
            }
        }
        if !client.set_clipboard_uri_list(&list) {
            process::exit(29)
        }
        let mut buf = anyos_std::vec![0; 65536];
        if client.clipboard_uri_list(&mut buf) != Some(list.len()) || buf != list {
            process::exit(30)
        }
        list.push(b'x');
        if client.set_clipboard_uri_list(&list) {
            process::exit(31)
        }
        list.pop();
        buf.fill(0);
        if client.clipboard_uri_list(&mut buf) != Some(list.len()) || buf != list {
            process::exit(32)
        }
        return;
    }
    let (format, expected, write) = match mode {
        // Synthetic text only. Format 3 must never be treated as a file list.
        "pprivate" => (3, CONTROL, true),
        "gprivate" => (3, CONTROL, false),
        "poutside" => (
            CLIPBOARD_URI_LIST,
            &b"file:///System/var/wxe/drive_c2/x\r\n"[..],
            true,
        ),
        "pescape" => (
            CLIPBOARD_URI_LIST,
            &b"file:///System/var/wxe/drive_c/%2e%2e/x\r\n"[..],
            true,
        ),
        "ptext" => (CLIPBOARD_TEXT, CONTROL, true),
        "gtext" => (CLIPBOARD_TEXT, CONTROL, false),
        "pfiles" => (CLIPBOARD_URI_LIST, FILES, true),
        "gfiles" | "gshort" => (CLIPBOARD_URI_LIST, FILES, false),
        _ => process::exit(1),
    };
    if mode == "gshort" {
        let first = FILES.iter().position(|&b| b == b'\n').unwrap() + 1;
        let mut buf = anyos_std::vec![0; 65536];
        if client.clipboard_uri_list(&mut buf[..first]).is_some() {
            process::exit(26)
        }
        if client.clipboard_uri_list(&mut buf) != Some(FILES.len()) || &buf[..FILES.len()] != FILES
        {
            process::exit(27)
        }
        if client.set_clipboard_uri_list(&anyos_std::vec![b'a'; 65537]) {
            process::exit(28)
        }
        // Verify independently that the oversized write left both paths intact.
    }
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
