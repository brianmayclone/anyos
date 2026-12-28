//! The methods of numbers and characters.
mod common;

common::runs! {
    hex_predicate = 1, r#"
        fn check<F: Fn(&u8) -> bool>(value: u8, test: F) -> bool { test(&value) }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            (check(b'F', u8::is_ascii_hexdigit) && !check(b'g', u8::is_ascii_hexdigit)) as u32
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
