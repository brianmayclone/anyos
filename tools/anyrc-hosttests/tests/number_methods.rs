//! The methods of numbers and characters.
mod common;

common::runs! {
    little_endian_bytes = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let [one] = 251u8.to_le_bytes();
            let [lo, hi] = (-257i16).to_le_bytes();
            let [a, b, c, d, e, f, g, h] = 0xfe07060504030201u64.to_le_bytes();
            (one == 251 && lo == 255 && hi == 254 && a == 1 && b == 2 && c == 3
                && d == 4 && e == 5 && f == 6 && g == 7 && h == 254) as u32
        }"#;
    hex_predicate = 1, r#"
        fn check<F: Fn(&u8) -> bool>(value: u8, test: F) -> bool { test(&value) }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            (check(b'F', u8::is_ascii_hexdigit) && !check(b'g', u8::is_ascii_hexdigit)) as u32
        }"#;
    checked_shifts = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let a: u8 = 3; let b: i32 = -8; let c: u64 = 1;
            (a.checked_shl(7) == Some(128u8) && a.checked_shl(8).is_none()
             && b.checked_shr(2) == Some(-2i32) && b.checked_shr(32).is_none()
             && c.checked_shl(0) == Some(1u64) && c.checked_shl(65).is_none()) as u32
        }"#;
    unsigned_into = 1, r#"
        struct Header { revision: u16 }
        static mut CALLS: u32 = 0;
        fn enabled() -> bool { unsafe { CALLS += 1; } true }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut bytes = [9u8; 2];
            bytes[0] = false.into();
            bytes[1] = enabled().into();
            let revision: u8 = 255;
            let header = Header { revision: revision.into() };
            let high: u32 = 4294967295;
            let wide: u64 = high.into();
            (bytes[0] == 0 && bytes[1] == 1 && unsafe { CALLS == 1 }
                && header.revision == 255 && wide == 4294967295u64) as u32
        }"#;
    trait_into = 1, r#"
        #![no_implicit_prelude]
        trait Offset { fn into(self) -> u16; }
        impl Offset for u8 { fn into(self) -> u16 { (self as u16) + 10 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let byte: u8 = 3;
            let n: u16 = byte.into();
            (n == 13) as u32
        }"#;
    own_into = 1, r#"
        struct Token { value: u8 }
        impl Token { fn into(self) -> u16 { self.value as u16 + 1 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let token = Token { value: 3 };
            let n: u16 = token.into();
            (n == 4) as u32
        }"#;
    lazy_then = 1, r#"
        static mut CALLS: u32 = 0;
        fn evaluated() -> u32 { unsafe { CALLS += 1; } 7 }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let empty = false.then(evaluated);
            if empty.is_some() || unsafe { CALLS != 0 } { return 0; }
            let n = 5u32;
            let pair = true.then(|| (evaluated(), n)).unwrap();
            (unsafe { CALLS == 1 } && pair.0 == 7 && pair.1 == 5) as u32
        }"#;
    then_some = 1, r#"
        static mut CALLS: u32 = 0;
        fn evaluated() -> u32 { unsafe { CALLS += 1; } 7 }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let empty = false.then_some(evaluated());
            let pair = true.then_some((2u32, 3u32)).unwrap();
            (empty.is_none() && unsafe { CALLS == 1 } && pair.0 == 2 && pair.1 == 3) as u32
        }"#;
    wrapping = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: u8 = 250; let b: i8 = -128; (a.wrapping_add(10) == 4 && b.wrapping_neg() == -128 && a.wrapping_mul(2) == 244) as u32 }"#;
    absolute = 12350, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: i32 = -12345; let b: i64 = -5; a.unsigned_abs() + b.abs() as u32 }"#;
    bits = 280323, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: u32 = 0x0f; let b: u16 = 0x1000; a.leading_zeros() * 10000 + b.leading_zeros() * 100 + a.count_ones() + b.trailing_zeros() + b.rotate_left(4) as u32 * 7 + 0 }"#;
    bytes_swapped = 0x78563412, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: u32 = 0x12345678; let b: u16 = 0x0102; if b.swap_bytes() == 0x0201 { a.swap_bytes() } else { 0 } }"#;
    checked = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let a: u8 = 250; let b: i32 = 2147483647; let c: u32 = 5;
            (a.checked_add(10).is_none() && b.checked_add(1).is_none() && b.checked_mul(2).is_none() && c.checked_sub(6).is_none() && c.checked_mul(3).is_some()) as u32 }"#;
    saturating = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let a: u8 = 250; let b: i8 = -100;
            (a.saturating_add(10) == 255 && a.saturating_sub(251) == 0 && b.saturating_sub(100) == -128 && b.saturating_mul(-2) == 127) as u32 }"#;
    saturating_add_unsigned = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let a: i8 = -128; let b: i32 = -3; let c: i64 = 1;
            (a.saturating_add_unsigned(0u8) == -128
             && a.saturating_add_unsigned(200u8) == 72
             && a.saturating_add_unsigned(255u8) == 127
             && b.saturating_add_unsigned(2u32) == -1
             && b.saturating_add_unsigned(4294967295u32) == i32::MAX
             && c.saturating_add_unsigned(9223372036854775807u64) == i64::MAX) as u32
        }"#;
    integer_square_root = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut n: u8 = 0;
            loop {
                let r = n.isqrt() as u16;
                if r * r > n as u16 || (r + 1) * (r + 1) <= n as u16 { return 0; }
                if n == 255 { break; }
                n += 1;
            }
            let a: i64 = 9223372036854775807;
            let b: u64 = 18446744073709551615;
            let c: i32 = 2147395600;
            (a.isqrt() == 3037000499 && b.isqrt() == 4294967295
                && (c - 1).isqrt() == 46339 && c.isqrt() == 46340
                && (c + 1).isqrt() == 46340) as u32
        }"#;
    powers = 1024, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: u32 = 2; let b: u64 = 1000; a.pow(b.ilog10() * 3 + 1) * ((b.next_power_of_two() == 1024) as u32) }"#;
    letters = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a = 'g'; let b: u8 = b'F'; (!a.is_ascii_hexdigit() && b.is_ascii_hexdigit() && a.to_ascii_uppercase() == 'G' && b.to_ascii_lowercase() == b'f' && 'z'.to_digit(36) == Some(35)) as u32 }"#;
}

#[test]
fn unknown_scalar_methods_are_errors_even_when_unused() {
    use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind};
    let opts = CompileOptions {
        crate_type: CrateType::Lib,
        emit: EmitKind::Obj,
        ..Default::default()
    };
    for ty in ["bool", "char", "u8", "i64", "&u32"] {
        let src = format!("pub fn probe(value: {ty}) {{ value.nonexistent(); }}");
        let errors = compile(&src, "probe.rs", &opts).unwrap_err();
        let receiver = ty.trim_start_matches('&');
        let message = format!("no method named `nonexistent` for type `{receiver}`");
        assert!(errors.iter().any(|e| e.message.contains(&message)), "{ty}: {errors:?}");
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn negative_square_root_traps() {
    use std::os::unix::process::ExitStatusExt;
    let done = common::execute("negative_square_root", r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let n: i64 = -1;
            n.isqrt() as u32
        }"#);
    assert_eq!(done.status.signal(), Some(4), "expected SIGILL, got {:?}", done.status);
}

#[test]
fn unsigned_into_requires_a_lossless_target() {
    use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind};
    let opts = CompileOptions {
        crate_type: CrateType::Lib,
        emit: EmitKind::Obj,
        ..Default::default()
    };
    for (source, statement) in [
        ("u16", "let n: u8 = value.into();"),
        ("i16", "let n: u32 = value.into();"),
        ("usize", "let n: u64 = value.into();"),
        ("u128", "let n: u64 = value.into();"),
        ("&u16", "let n: u32 = value.into();"),
        ("u16", "let n: u32 = value.into(0);"),
        ("u16", "let n: u32 = value.into::<u32>();"),
        ("u16", "let n = value.into();"),
    ] {
        let src = format!("pub fn probe(value: {source}) {{ {statement} }}");
        let errors = compile(&src, "probe.rs", &opts).unwrap_err();
        assert!(
            errors.iter().any(|e| e.message.contains("no method named `into`")),
            "{source}, {statement}: {errors:?}"
        );
    }
}
