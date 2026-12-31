// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Reads an HTML file and writes what a document makes of it, to look at both.

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(from), Some(to)) = (args.next(), args.next()) else { return eprintln!("copy FROM.html TO.html") };
    let html = String::from_utf8_lossy(&std::fs::read(from).unwrap()).into_owned();
    let mut document = libdocument::Document::new();
    let pasted = libhtmldoc::read(&html, &mut document);
    println!("{} blocks, lost: {:?}", pasted.blocks.len(), pasted.losses);
    let html = libhtmldoc::write(&pasted.blocks, &document);
    std::fs::write(to, format!("<!DOCTYPE html><meta charset=utf-8>{html}")).unwrap();
}
