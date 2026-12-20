//! Exercise public raw disk handles in an isolated guest with one network disk.
#![no_std]
#![no_main]
use anyos_std::{println, process, sys};

anyos_std::entry!(main);

fn main() {
    let mut list = [0; 64 * 64];
    let count = sys::disk_list(&mut list) as usize;
    assert!((1..=64).contains(&count));
    let mut disks = list
        .chunks_exact(64)
        .take(count)
        .filter(|d| d[2] == 255 && matches!(d[4], 5 | 6));
    let id = disks.next().unwrap()[0] as u32;
    assert!(disks.next().is_none());
    let mut sector = [0; 512];
    assert_eq!(sys::disk_read(id, 0, 1, &mut sector), 1);
    assert_eq!(&sector[3..11], b"EXFAT   ");
    let mut buf = [0; 128];
    for old in process::args(&mut buf).split_ascii_whitespace() {
        let stale = old.parse::<u32>().unwrap();
        assert_eq!(sys::disk_read(stale, 0, 1, &mut sector), u32::MAX);
    }
    println!("RAW_ID_OK {}", id);
}
