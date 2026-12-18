//! Run with rustc --edition 2021 --test tests/graphics/png_gray.rs
#![allow(dead_code)]
#[path = "../../libs/libimage/src/deflate.rs"]
mod deflate;
#[path = "../../libs/libimage/src/png.rs"]
mod png;
#[path = "../../libs/libimage/src/types.rs"]
mod types;

fn decode(data: &[u8], pixels: &mut [u32]) -> i32 {
    let info = png::probe(data).unwrap();
    assert_eq!((info.width * info.height) as usize, pixels.len());
    png::decode(data, pixels, &mut vec![0; info.scratch_needed as usize])
}

// Synthetic PNGs. Each gray-alpha row contains gray 40 at half alpha
// followed by transparent gray 200. Rows use filters 0, 1, 2, 3 and 4.
#[test]
fn gray_alpha_scanlines() {
    let data = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 5, 8, 4,
        0, 0, 0, 197, 186, 245, 23, 0, 0, 0, 29, 73, 68, 65, 84, 120, 218, 99, 208, 104, 56, 193,
        192, 168, 209, 176, 160, 129, 137, 1, 8, 152, 69, 28, 2, 14, 176, 128, 88, 0, 72, 233, 4,
        167, 103, 49, 61, 79, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let mut pixels = [0; 10];
    assert_eq!(decode(data, &mut pixels), types::ERR_OK);
    assert_eq!(pixels, [0x80282828, 0x00c8c8c8].repeat(5).as_slice());
}

#[test]
fn opaque_gray_and_invalid_filter() {
    let mut pixels = [0; 2];
    let gray = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 0,
        0, 0, 0, 209, 73, 32, 86, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 252, 199, 12, 0, 2, 5,
        1, 3, 255, 121, 37, 245, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    assert_eq!(decode(gray, &mut pixels), types::ERR_OK);
    assert_eq!(pixels, [0xfffefefe, 0xff010101]);
    let invalid = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4,
        0, 0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 101, 96, 0, 0, 0, 18,
        0, 6, 224, 105, 31, 4, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    assert_eq!(decode(invalid, &mut pixels[..1]), types::ERR_INVALID_DATA);
}
