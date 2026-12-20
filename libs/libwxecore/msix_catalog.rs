// SPDX-License-Identifier: MIT
//! Convert trusted, offline provisioning data to numeric constants. Never
//! include package-controlled strings as source code or read guest receipts.
use std::{env, fmt::Write, fs, path::Path};

pub fn generate(dir: &Path) {
    println!("cargo:rerun-if-env-changed=WXE_MSIX_CATALOG");
    let mut out = String::new();
    if let Some(path) = env::var_os("WXE_MSIX_CATALOG") {
        let path = Path::new(&path);
        println!("cargo:rerun-if-changed={}", path.display());
        let data = fs::read_to_string(path).expect("MSIX offline provisioning catalog");
        let fields: Vec<_> = data.lines().collect();
        assert_eq!(fields.len(), 11);
        writeln!(out, "#define WXE_DESKTOP_PACKAGE 1").unwrap();
        for (key, value) in [
            "image", "manifest", "name", "publisher", "publisher_id", "family", "full", "aumid",
        ]
        .iter()
        .zip(&fields)
        {
            assert!(!value.is_empty() && value.len() <= 32768 && !value.contains('\0'));
            write!(out, "static const u16 msix_{key}[] = {{").unwrap();
            for c in value.encode_utf16() {
                write!(out, "{c},").unwrap();
            }
            writeln!(out, "0}};").unwrap();
        }
        let mut version = 0u64;
        let mut parts = fields[8].split('.');
        for _ in 0..4 {
            let part = parts.next().unwrap().parse::<u16>().unwrap();
            version = (version << 16) | u64::from(part);
        }
        assert!(parts.next().is_none());
        writeln!(out, "static const uint64_t msix_version = {version}ULL;").unwrap();
        for (key, hex) in ["image", "manifest"].iter().zip(&fields[9..]) {
            assert_eq!(hex.len(), 64);
            write!(out, "static const u8 msix_{key}_digest[] = {{").unwrap();
            for i in (0..64).step_by(2) {
                let byte = u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
                write!(out, "{byte},").unwrap();
            }
            writeln!(out, "}};").unwrap();
        }
    }
    fs::write(dir.join("msix_catalog.h"), out).unwrap();
}
