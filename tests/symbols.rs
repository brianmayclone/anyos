//! Every symbol of `ico.pak` is found and drawn, at small and large sizes, and
//! a damaged pack is refused. Run on the host:
//! rustc --test --edition=2021 tests/symbols.rs -o build/symbols && build/symbols
extern crate alloc;

#[allow(dead_code)]
#[path = "../libs/libimage/src/iconpack.rs"]
mod iconpack;
#[path = "../libs/libimage/src/symbol.rs"]
mod symbol;

/// Files of the host in place of those of anyOS.
mod syscall {
    use std::io::{Read, Seek, SeekFrom};
    use std::sync::Mutex;
    static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);
    pub fn open(path: &[u8]) -> u32 {
        assert_eq!(path, b"/System/media/ico.pak");
        *FILE.lock().unwrap() = std::fs::File::open(super::PACK).ok();
        3
    }
    pub fn seek(_: u32, to: u32) -> u32 {
        FILE.lock().unwrap().as_mut().unwrap().seek(SeekFrom::Start(to as u64)).unwrap() as u32
    }
    pub fn read(_: u32, out: &mut [u8]) -> u32 {
        // Short reads happen on anyOS too.
        let part = out.len().min(1000);
        FILE.lock().unwrap().as_mut().unwrap().read(&mut out[..part]).unwrap() as u32
    }
    pub fn close(_: u32) {
        *FILE.lock().unwrap() = None;
    }
}

const PACK: &str = concat!(env!("PWD"), "/sysroot/System/media/ico.pak");

fn names(pack: &[u8]) -> Vec<(String, bool)> {
    let word = |at: usize| u32::from_le_bytes(pack[at..at + 4].try_into().unwrap()) as usize;
    let half = |at: usize| u16::from_le_bytes(pack[at..at + 2].try_into().unwrap()) as usize;
    (0..half(6) + half(8)).map(|i| {
        let start = word(12) + word(20 + 16 * i);
        let name = &pack[start..start + half(24 + 16 * i)];
        (String::from_utf8(name.to_vec()).unwrap(), i < half(6))
    }).collect()
}

fn draw(data: &[u8], size: usize) -> Vec<u8> {
    let mut alpha = vec![7; size * size];
    assert!(symbol::draw(data, size, &mut alpha));
    alpha
}

#[test]
fn every_symbol_is_drawn_at_every_size() {
    let pack = std::fs::read(PACK).unwrap();
    let names = names(&pack);
    assert!(names.len() > 6000);
    for (name, filled) in &names {
        let data = iconpack::lookup(&pack, name.as_bytes(), *filled).expect(name);
        let ink = |size: usize| draw(data, size).iter().map(|&a| a as f32).sum::<f32>() / 255.0 / (size * size) as f32;
        let (small, large) = (ink(16), ink(96));
        assert!(large > 0.002, "{name} is empty");
        // The same share of the picture is covered, whatever the size is.
        assert!((small - large).abs() < 0.05, "{name}: {small} and {large}");
    }
}

#[test]
fn the_file_gives_the_same_as_the_memory() {
    let pack = std::fs::read(PACK).unwrap();
    for (name, filled) in names(&pack).iter().step_by(97) {
        assert_eq!(iconpack::load(name.as_bytes(), *filled).as_deref(), iconpack::lookup(&pack, name.as_bytes(), *filled));
    }
    for name in ["", "no-such-symbol", "zzzz", "0"] {
        assert!(iconpack::load(name.as_bytes(), false).is_none());
    }
}

#[test]
fn lines_are_sharp_and_symmetric() {
    let pack = std::fs::read(PACK).unwrap();
    // One line from 5,12 to 19,12, two units wide.
    let alpha = draw(iconpack::lookup(&pack, b"minus", false).unwrap(), 48);
    let row = |y: usize| &alpha[y * 48..][..48];
    assert!(row(22)[12..36].iter().chain(&row(25)[12..36]).all(|&a| a == 255));
    assert!(row(20).iter().chain(row(27)).all(|&a| a == 0));
    assert!((0..48).all(|x| row(23)[x].abs_diff(row(23)[47 - x]) < 2 && row(22)[x].abs_diff(row(25)[x]) < 2));
}

#[test]
fn damaged_data_is_refused() {
    let pack = std::fs::read(PACK).unwrap();
    let data = iconpack::lookup(&pack, b"settings", false).unwrap();
    let mut alpha = vec![0; 24 * 24];
    for length in 1..data.len() {
        symbol::draw(&data[..length], 24, &mut alpha);
    }
    for at in 0..data.len() {
        let mut data = data.to_vec();
        data[at] ^= 0x55;
        symbol::draw(&data, 24, &mut alpha);
    }
    for at in 0..64 {
        let mut pack = pack.clone();
        pack[at] ^= 0xff;
        for name in ["settings", "a-b", "zoom-reset"] {
            iconpack::lookup(&pack, name.as_bytes(), false);
        }
    }
    assert!(iconpack::lookup(&pack[..100], b"settings", false).is_none());
    assert!(!symbol::draw(data, 0, &mut alpha) && !symbol::draw(data, 25, &mut alpha));
}
