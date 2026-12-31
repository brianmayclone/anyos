// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Reads a Pages file and writes it as DOCX: `pages_to_docx FILE COPY`

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(from), Some(to)) = (args.next(), args.next()) else { panic!("pages_to_docx FILE COPY") };
    let start = std::time::Instant::now();
    let document = libiwork::read(std::fs::read(from).unwrap()).unwrap();
    println!("read in {:?}, {} blocks, losses {:?}", start.elapsed(), document.body.len(), document.losses);
    std::fs::write(to, libdocx::write(&document, None).unwrap()).unwrap();
}
