//! Numbers of every width, with and without a sign.
mod common;

common::runs! {
    negative_field = 1, r#"
        struct Two { a: i32, b: i32 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let t = Two { a: -5, b: 3 }; if t.a < t.b { 1 } else { 0 } }"#;
    write_through_reference = 5, r#"
        fn set(v: &mut i32) { *v = 5; }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let mut v: i32 = -1; set(&mut v); if v == 5 { 5 } else { 0 } }"#;
    byte_through_reference = 200, r#"
        fn get(v: &u8) -> u32 { *v as u32 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: [u8; 4] = [200, 7, 7, 7]; get(&a[0]) }"#;
    wrapping_byte = 4, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: u8 = 250; let b = a.wrapping_add(10); b as u32 }"#;
    truncating_cast = 52, r#"
        fn low(v: u32) -> u8 { v as u8 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { low(0x1234) as u32 }"#;
    sign_in_cast = 4294967294, r#"
        fn wide(v: i8) -> i32 { v as i32 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { wide(-2) as u32 }"#;
    large_unsigned_division = 1844674407, r#"
        fn divide(a: u64, b: u64) -> u64 { a / b }
        #[no_mangle] pub extern "C" fn probe() -> u32 { divide(18446744073709551615, 10000000000) as u32 }"#;
    unsigned_comparison = 1, r#"
        fn more(a: u64, b: u64) -> bool { a > b }
        #[no_mangle] pub extern "C" fn probe() -> u32 { more(18446744073709551615, 1) as u32 }"#;
    arithmetic_shift = 4294967292, r#"
        fn shift(a: i32, by: u32) -> i32 { a >> by }
        #[no_mangle] pub extern "C" fn probe() -> u32 { shift(-16, 2) as u32 }"#;
    logical_shift = 1073741820, r#"
        fn shift(a: u32, by: u32) -> u32 { a >> by }
        #[no_mangle] pub extern "C" fn probe() -> u32 { shift(4294967280, 2) }"#;
    nested_fields = 42, r#"
        struct In { x: u32, y: u32 }
        struct Out { a: u64, i: In }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let o = Out { a: 1, i: In { x: 4, y: 2 } }; o.i.x * 10 + o.i.y }"#;
    letters_of_text = 197, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let s = "abc"; let b = s.as_bytes(); b[0] as u32 + b[2] as u32 + 1 }"#;
    letters_of_byte_text = 5051, r#"
        static DIGITS: &[u8; 4] = b"0123";
        #[no_mangle] pub extern "C" fn probe() -> u32 { let d = b"23"; d[0] as u32 * 100 + d[1] as u32 }"#;
}
