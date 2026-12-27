//! rustc --edition 2021 --test tests/compat/windows_filename.rs
#[path = "../../kernel/src/syscall/windows/ui/filename.rs"]
mod filename;
use filename::*;

#[test]
fn offsets_count_utf16_not_bytes_or_unicode_scalars() {
    assert_eq!(offsets("/📂/Ö.📄.txt"), (4, 9));
    assert_eq!(offsets("/a.b/noext"), (5, 0));
    assert_eq!(offsets(r"C:\a.b\new 1.txt"), (7, 13));
    assert_eq!(wide_bytes("Ä📂"), [0xc4, 0, 0x3d, 0xd8, 0xc2, 0xdc, 0, 0]);
}

#[test]
fn default_extension_only_applies_to_the_basename() {
    assert_eq!(
        selected_path("/foo.dir/bar", "txt").unwrap(),
        "/foo.dir/bar.txt"
    );
    assert_eq!(selected_path("/bar.md", "txt").unwrap(), "/bar.md");
    assert_eq!(selected_path("/notes", "").unwrap(), "/notes");
    assert!(selected_path("/notes", "../invalid").is_none());
}

#[test]
fn reject_ambiguous_or_clipped_native_names() {
    for s in [
        "foo",
        "/",
        "/foo/",
        "/../abc",
        "/a//b",
        "/a\\b",
        "/*.txt",
        "/foo\0bar",
    ] {
        assert!(selected_path(s, "").is_none(), "{s}");
    }
    assert!(selected_path(&format!("/{}", "A".repeat(255)), "").is_none());
    assert!(selected_path(&format!("/{}", "A".repeat(251)), "txt").is_none());
}

#[test]
fn prefer_matching_encoding_and_ignore_wildcard() {
    let filters = ["*.rtf", "*.txt;*.text", "*.TXT", "*.*"].map(String::from);
    assert_eq!(select_filter("/file.Txt", &filters, 1), Some(2));
    assert_eq!(select_filter("/file.txt", &filters, 3), Some(3));
    assert_eq!(select_filter("/file.text", &filters, 3), Some(2));
    assert_eq!(select_filter("/file.svg", &filters, 1), None);
}
