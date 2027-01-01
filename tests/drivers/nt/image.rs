// SPDX-License-Identifier: MIT
//! Loader for Windows drivers on images from build.sh. NT_DRIVERS names
//! their folder. More .sys files there are loaded as well.
extern crate alloc;
#[path = "../../../drivers/nt/image.rs"]
mod image;
use image::{load, size, PAGE};

const BASE: u64 = 0xffff_f800_0000_1000;
fn file(name: &str) -> Vec<u8> {
    let folder = std::env::var("NT_DRIVERS").expect("NT_DRIVERS");
    std::fs::read(format!("{folder}/{name}")).unwrap()
}
fn all(_: &str, _: &str) -> Option<u64> {
    Some(0x1234_5678_9abc_def0)
}

#[test]
fn moves_the_image_and_fills_imports() {
    let source = file("faulty.sys");
    let image = load(&source, BASE, 7, all).unwrap();
    assert_eq!(image.bytes.len(), size(&source).unwrap());
    let holds = |v: u64| image.bytes.chunks_exact(8).any(|c| c == v.to_le_bytes());
    assert!(holds(0x1234_5678_9abc_def0));
    // `place` points into the image at its new address.
    let end = BASE + image.bytes.len() as u64;
    let moved = image.sections.iter().filter(|s| s.write).any(|s| {
        image.bytes[s.start..s.end]
            .chunks_exact(8)
            .any(|c| (BASE..end).contains(&u64::from_le_bytes(c.try_into().unwrap())))
    });
    assert!(moved);
    assert!(image.sections.iter().all(|s| !(s.write && s.execute) && s.start % PAGE == 0));
}
#[test]
fn names_a_missing_function() {
    let known = |_: &str, name: &str| (name == "StorPortInitialize").then_some(1);
    assert!(load(&file("faulty.sys"), BASE, 7, known).is_ok());
    let error = load(&file("missing.sys"), BASE, 7, known).err().unwrap();
    assert!(error.contains("storport.sys!FunctionThatDoesNotExist"), "{error}");
}
#[test]
fn damaged_files_are_rejected_without_a_panic() {
    let source = file("faulty.sys");
    for n in 0..source.len() {
        if n % 7 == 0 || n < 1024 {
            let _ = load(&source[..n], BASE, 7, all);
        }
    }
    let mut state = 1u64;
    for _ in 0..60_000 {
        let mut copy = source.clone();
        for _ in 0..3 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let at = (state >> 33) as usize % copy.len().min(1536);
            copy[at] = (state >> 24) as u8;
        }
        if let Ok(image) = load(&copy, BASE, 7, all) {
            assert!(image.sections.iter().all(|s| s.end <= image.bytes.len()));
            assert!(image.entry < image.bytes.len());
        }
    }
}
#[test]
fn seeds_the_stack_cookie_of_vendor_drivers() {
    const DEFAULT: [u8; 8] = 0x2b99_2ddf_a232u64.to_le_bytes();
    let folder = std::env::var("NT_DRIVERS").unwrap();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "sys") {
            let source = std::fs::read(&path).unwrap();
            for cookie in [0, 0x2b99_2ddf_a232, 5] {
                let image = load(&source, BASE, cookie, all).unwrap();
                let data = image.sections.iter().filter(|s| s.write);
                for s in data {
                    let bytes = &image.bytes[s.start..s.end];
                    assert!(bytes.chunks_exact(8).all(|c| c != DEFAULT), "{path:?}");
                }
            }
        }
    }
}
#[test]
fn tells_wifi_drivers_from_before_wdi() {
    let (old, new) = (&b"x\0NdisMRegisterMiniportDriver\0"[..], &b"\0NdisMRegisterWdiMiniportDriver\0"[..]);
    assert!(image::before_wdi(old));
    assert!(!image::before_wdi(new));
    // One that has both speaks WDI where the system does.
    assert!(!image::before_wdi(&[old, new].concat()));
    assert!(!image::before_wdi(b"\0NetAdapterCreate\0"));
}
