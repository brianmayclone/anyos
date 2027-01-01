//! A presentation that was written here loses nothing when it is changed and saved again.
use libslides::{templates, Loss};

#[test]
fn own_files_raise_no_doubts() {
    for number in 0..templates::NAMES.len() {
        let file = libpptx::write(&templates::deck(number), None).unwrap();
        let (deck, origin) = libpptx::read(&file).unwrap();
        assert!(libpptx::losses(&deck).is_empty(), "{number}: {:?}", libpptx::losses(&deck));
        assert!(origin.unchanged(&deck));
    }
}

#[test]
fn a_file_with_something_else_keeps_its_warning() {
    let mut file = libpptx::write(&templates::deck(0), None).unwrap();
    // A comment of the archive: the same presentation, but not the same file.
    let end = file.len() - 2;
    file[end..].copy_from_slice(&3u16.to_le_bytes());
    file.extend(b"abc");
    let (deck, _) = libpptx::read(&file).unwrap();
    assert!(libpptx::losses(&deck).iter().any(|l| matches!(l, Loss::Other(_))));
}
