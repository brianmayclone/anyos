//! The size Surf decodes pictures at.
#[path = "../../apps/surf/src/image_size.rs"]
mod image_size;

use image_size::decode_size;

#[test]
fn pictures_fill_the_box_they_are_cut_to() {
    // A strip of three icons behind a square, photos that are wider or higher than the box.
    assert_eq!(decode_size(1260, 420, Some(20), Some(20)), (60, 20));
    assert_eq!(decode_size(4000, 1000, Some(300), Some(200)), (800, 200));
    assert_eq!(decode_size(1000, 4000, Some(200), Some(300)), (200, 800));
}

#[test]
fn small_and_unmeasured_pictures_keep_their_size() {
    assert_eq!(decode_size(126, 42, Some(64), Some(21)), (126, 42));
    assert_eq!(decode_size(800, 600, None, None), (800, 600));
    assert_eq!(decode_size(4096, 1024, None, None), (2048, 512));
    assert_eq!(decode_size(4000, 2000, Some(400), None), (400, 200));
    assert_eq!(decode_size(9000, 90, Some(90), Some(90)), (2048, 20));
}
