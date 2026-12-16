//! rustc --edition 2021 --test -O tests/stdlib_mem.rs -o build/stdlib_mem && build/stdlib_mem
#[path = "../libs/stdlib/src/mem.rs"]
mod mem;

#[test]
fn moves_both_ways_with_guards() {
    for n in (0..=96).chain([127, 128, 4095, 4096, 4097, 65536]) {
        let input: Vec<u8> = (0..n + 80).map(|i| (i * 37) as u8).collect();
        for src in [1, 3, 8, 16, 31, 33] {
            for dst in 1..36 {
                let mut expected = input.clone();
                expected.copy_within(src..src + n, dst);
                let mut got = input.clone();
                let p = got.as_mut_ptr();
                unsafe {
                    assert_eq!(mem::memmove(p.add(dst), p.add(src), n), p.add(dst));
                }
                assert_eq!(got, expected);
            }
        }
    }
}

#[test]
fn unaligned_copies_fills_and_byte_order() {
    let input: Vec<u8> = (0..160).map(|i| (i * 71) as u8).collect();
    for n in 0..=128 {
        for offset in 0..16 {
            let mut out = [0; 160];
            let mut expected = out;
            let p = unsafe { out.as_mut_ptr().add(offset) };
            let src = unsafe { input.as_ptr().add(7) };
            unsafe {
                assert_eq!(mem::memset(p, 0x1af, n), p);
                expected[offset..offset + n].fill(0xaf);
                assert_eq!(out, expected);
                assert_eq!(mem::memcpy(p, src, n), p);
                expected[offset..offset + n].copy_from_slice(&input[7..7 + n]);
                assert_eq!(out, expected);
                assert_eq!(mem::memcmp(p, src, n), 0);
                assert_eq!(mem::bcmp(p, src, n), 0);
                for i in (0..n).rev() {
                    out[offset + i] ^= 0x80;
                    let want = out[offset + i] as i32 - input[7 + i] as i32;
                    assert_eq!(mem::memcmp(p, src, n), want);
                    assert_eq!(mem::bcmp(src, p, n), -want);
                }
            }
        }
    }
}
