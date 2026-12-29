//! UTF-8 output in caller-provided storage.
mod common;

common::runs! {
    encoded_bytes = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut buf = [99u8; 8];
            let one = (0u32 as char).encode_utf8(&mut buf).as_bytes();
            if one.len() != 1 || one[0] != 0 || buf[1] != 99 { return 0; }
            let two = 'Ä'.encode_utf8(&mut buf).as_bytes();
            if two.len() != 2 || two[0] != 195 || two[1] != 132 || buf[2] != 99 { return 0; }
            let three = '€'.encode_utf8(&mut buf).as_bytes();
            if three.len() != 3 || three[0] != 226 || three[1] != 130 || three[2] != 172 || buf[3] != 99 { return 0; }
            let four = '😀'.encode_utf8(&mut buf).as_bytes();
            (four.len() == 4 && four[0] == 240 && four[1] == 159 && four[2] == 152
                && four[3] == 128 && buf[4] == 99 && buf[0] == 240) as u32
        }"#;
    encoded_slice = 1, r#"
        fn encode(c: char, buf: &mut [u8]) -> &mut str { c.encode_utf8(buf) }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut buf = [42u8; 4];
            let s = encode(1114111u32 as char, &mut buf);
            let b = s.as_bytes();
            (b.len() == 4 && b[0] == 244 && b[1] == 143 && b[2] == 191 && b[3] == 191) as u32
        }"#;
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn short_buffer_traps() {
    use std::os::unix::process::ExitStatusExt;
    let done = common::execute("short_utf8", r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut buf = [0u8; 2];
            '€'.encode_utf8(&mut buf);
            0
        }"#);
    assert_eq!(done.status.signal(), Some(4), "{:?}", done.status);
}
