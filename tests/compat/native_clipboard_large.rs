// SPDX-License-Identifier: MIT
//! Native peer of windows_clipboard_large.c. Compare every byte, log no text.
#![no_std]
#![no_main]
use anyos_std::{process, vec};
use libanyui_client as ui;
anyos_std::entry!(main);

fn main() {
    let mut args = [0; 128];
    let (write, tag) = match process::args(&mut args).as_bytes() {
        [op @ (b'p' | b'g'), tag @ b'a'..=b'd'] => (*op == b'p', *tag),
        _ => process::exit(1),
    };
    if !ui::init() {
        process::exit(2);
    }
    const LIMIT: usize = 1024 * 1024;
    let mut expected = vec![0; LIMIT];
    for (i, byte) in expected.iter_mut().enumerate() {
        *byte = b'A' + (i % 26) as u8;
    }
    expected[0] = tag;
    expected[LIMIT - 1] = tag;
    if tag != b'd' {
        let marker = "🐧ä€\rX\nY\nZ".as_bytes();
        expected[65535..65535 + marker.len()].copy_from_slice(marker);
    }
    if write {
        ui::clipboard_set_bytes(&expected);
    }
    let mut actual = vec![0; LIMIT + 1];
    let (len, secret) = ui::clipboard_get_marked(&mut actual);
    if len as usize != LIMIT {
        process::exit(20);
    }
    if secret || actual[..LIMIT] != expected[..] {
        process::exit(21);
    }
}
