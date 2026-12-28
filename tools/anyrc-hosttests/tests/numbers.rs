//! Numbers in the source text, compiled and then really run.
mod common;

common::runs! {
    type_after_the_number = 15, r#"#[no_mangle] pub extern "C" fn probe() -> u32 { let a = 4u32; let b: u32 = 5; a + b + 6u8 as u32 }"#;
    separators = 1001, r#"#[no_mangle] pub extern "C" fn probe() -> u32 { 1_000_u32 + 1 }"#;
    other_bases = 21, r#"#[no_mangle] pub extern "C" fn probe() -> u32 { 0x0f_u32 + 0b11u32 + 0o3u32 }"#;
}
