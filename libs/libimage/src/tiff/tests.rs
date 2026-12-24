//! cargo +stable test --lib --features host tiff
use super as tiff;
use crate::types::ERR_OK;

/// A file of one strip with the given tags (tag, number).
fn file(big: bool, tags: &[(u16, u32)], strip: &[u8]) -> Vec<u8> {
    let two = |v: u16| if big { v.to_be_bytes() } else { v.to_le_bytes() };
    let four = |v: u32| if big { v.to_be_bytes() } else { v.to_le_bytes() };
    let mut out = if big { b"MM\0*".to_vec() } else { b"II*\0".to_vec() };
    out.extend(four(8 + strip.len() as u32));
    out.extend(strip);
    let mut all = tags.to_vec();
    all.extend([(273, 8), (279, strip.len() as u32)]);
    out.extend(two(all.len() as u16));
    for (tag, value) in all {
        out.extend(two(tag));
        out.extend(two(4));
        out.extend(four(1));
        out.extend(four(value));
    }
    out.extend(four(0));
    out
}

fn pixels(data: &[u8]) -> Vec<u32> {
    let info = tiff::probe(data).expect("known");
    let mut out = vec![0; (info.width * info.height) as usize];
    assert_eq!(tiff::decode_page(data, 0, &mut out), ERR_OK);
    out
}

#[test]
fn colours_with_multiplied_alpha() {
    let tags = [(256, 2), (257, 1), (258, 8), (259, 1), (262, 2), (277, 4), (338, 1)];
    for big in [false, true] {
        assert_eq!(pixels(&file(big, &tags, &[50, 25, 0, 100, 1, 2, 3, 255])), [0x64804000, 0xff010203]);
    }
}

#[test]
fn lzw_with_differences() {
    // Codes of 9 bits: clear, 7, 0, 259 (a text that reaches into itself), end.
    let mut bits = 0u64;
    [256u64, 7, 0, 259, 257].iter().for_each(|c| bits = bits << 9 | c);
    let strip = (bits << 19).to_be_bytes();
    let tags = [(256, 4), (257, 1), (258, 8), (259, 5), (262, 1), (317, 2)];
    assert_eq!(pixels(&file(false, &tags, &strip)), [0xff070707; 4]);
}

#[test]
fn single_bits_and_runs() {
    let tags = [(256, 10), (257, 1), (258, 1), (259, 32773), (262, 0)];
    let out = pixels(&file(true, &tags, &[255, 0b1010_1010]));
    assert_eq!(out, [0, 1, 0, 1, 0, 1, 0, 1, 0, 1].map(|v| if v == 1 { 0xffffffff } else { 0xff000000 }));
}

#[test]
fn damaged_files_are_refused() {
    let whole = file(false, &[(256, 2), (257, 2), (258, 8), (262, 1)], &[1, 2, 3, 4]);
    assert_eq!(tiff::pages(&whole), 1);
    for n in 0..whole.len() {
        let cut = &whole[..n];
        if tiff::probe(cut).is_some() {
            tiff::decode_page(cut, 0, &mut [0; 4]);
        }
    }
    // A list of pictures that leads back to itself ends.
    let mut round = whole.clone();
    let n = round.len();
    round[n - 4..].copy_from_slice(&12u32.to_le_bytes());
    assert!(tiff::pages(&round) >= 1);
}

#[test]
fn sizes_that_cannot_be_in_the_file_are_refused() {
    for compression in [1, 5, 8, 32773] {
        let huge = file(false, &[(256, 16384), (257, 16384), (258, 8), (259, compression), (262, 1)], &[0; 64]);
        assert!(tiff::probe(&huge).is_none());
        let tile = [(256, 2), (257, 2), (258, 8), (259, compression), (262, 1), (322, 16384), (323, 16384), (324, 8), (325, 64)];
        assert!(tiff::probe(&file(false, &tile, &[0; 64])).is_none());
    }
}
