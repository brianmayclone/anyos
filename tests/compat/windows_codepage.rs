//! rustc --test --edition 2021 tests/compat/windows_codepage.rs -o build/wxe-text
extern crate alloc;
#[path = "../../kernel/src/syscall/windows/codepage.rs"]
mod codepage;

#[test]
fn ansi_roundtrips_all_bytes_including_embedded_zeros() {
    let source: Vec<u8> = (0..=255).collect();
    let text = codepage::decode(0, &source, true).unwrap();
    let units: Vec<u16> = text.encode_utf16().collect();
    let (encoded, replaced) = codepage::encode(1252, &units, false, b'?').unwrap();
    assert!(!replaced);
    assert_eq!(encoded, source);
    assert_eq!(
        codepage::decode(1252, &[128, 145, 146], false).unwrap(),
        "€‘’"
    );
}

#[test]
fn utf8_embedded_nuls_surrogates_and_fallback() {
    let source = "Bücher 📄\0\r\n";
    let units: Vec<u16> = source.encode_utf16().collect();
    let (encoded, replaced) = codepage::encode(65001, &units, true, b'?').unwrap();
    assert!(!replaced);
    assert_eq!(encoded, source.as_bytes());
    assert_eq!(codepage::decode(65001, &encoded, true).unwrap(), source);
    let (encoded, replaced) = codepage::encode(0, &units, false, b'_').unwrap();
    assert!(replaced);
    assert_eq!(encoded, b"B\xfccher _\0\r\n");
    assert!(codepage::encode(65001, &[0xd800], true, b'?').is_none());
    assert!(codepage::decode(65001, &[0xc0, 0x80], true).is_none());
    assert!(codepage::decode(932, b"abc", true).is_none());
}

#[test]
fn is_text_unicode_detects_requested_signatures() {
    assert_eq!(codepage::signature(b"abc", 0x288), 0x200);
    assert_eq!(codepage::signature(&[0xff, 0xfe, 2, 0], 0x288), 8);
    assert_eq!(codepage::signature(&[0xfe, 0xff], 0x288), 128);
    assert_eq!(codepage::signature(&[0xff, 0xfe], 0x80), 0);
}

// The limit of the parent module in the kernel
const WXE_COMMAND_LINE_UNITS: usize = 32768;
#[path = "../../kernel/src/task/loader/windows/args.rs"]
mod args;

#[test]
fn command_line_quotes_and_backslashes() {
    assert_eq!(
        args::split(r#" "C:\My Files\notes.txt" /p "" "#),
        [r"C:\My Files\notes.txt", "/p", ""]
    );
    assert_eq!(args::split(r#"a\\"b c" d e"#), [r"a\b c", "d", "e"]);
    assert_eq!(args::split(r#"a\"b c"#), [r#"a"b"#, "c"]);
    assert_eq!(args::split(r#""a""b" C:\tail\"#), [r#"a"b"#, r"C:\tail\"]);
    assert_eq!(args::split("Äpfel\t📄"), ["Äpfel", "📄"]);
    assert!(args::split(" \t ").is_empty());
}

#[test]
fn win64_implicit_pages_share_the_reported_ansi_mapping() {
    for page in [0, 1, 3] {
        assert_eq!(codepage::decode(page, &[0x80], true).unwrap(), "€");
        assert_eq!(codepage::encode(page, &[0x20ac], true, b'?').unwrap(), (vec![0x80], false));
    }
}
