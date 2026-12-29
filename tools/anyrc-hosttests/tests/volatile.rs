//! Scalar reads through raw pointers and references.
mod common;

common::runs! {
    volatile_widths = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let b = 231u8;
            let s = -257i16;
            let w = 0x87654321u32;
            let q = 0x1234567887654321u64;
            unsafe {
                (core::ptr::read_volatile(&b) == 231u8
                    && core::ptr::read_volatile(&s as *const i16) as i32 == -257i32
                    && core::ptr::read_volatile::<u32>(&w) == 0x87654321u32
                    && core::ptr::read_volatile(&q) == 0x1234567887654321u64) as u32
            }
        }"#;
    volatile_bytes = 1, r#"
        fn check(ptr: *const u32) -> bool {
            let [a, b, c, d] = unsafe { core::ptr::read_volatile(ptr) }.to_le_bytes();
            a == 0x12 && b == 0x83 && c == 0x45 && d == 0x67
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let word = 0x67458312u32;
            check(&word as *const u32) as u32
        }"#;
}

/// A wider load would cross into the inaccessible second page even if the
/// caller later truncated the value to the expected number of bits.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn volatile_load_stays_within_the_object() {
    use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind};
    use std::{fs, process::Command};

    let dir = std::env::temp_dir().join(format!("anyrc-volatile-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let opts = CompileOptions {
        crate_name: Some("reads".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Obj,
        ..Default::default()
    };
    let source = r#"
        #[no_mangle] pub unsafe extern "C" fn byte(p: *const u8) -> u8 { core::ptr::read_volatile(p) }
        #[no_mangle] pub unsafe extern "C" fn half(p: *const u16) -> u16 { core::ptr::read_volatile(p) }
        #[no_mangle] pub unsafe extern "C" fn word(p: *const u32) -> u32 { core::ptr::read_volatile(p) }
    "#;
    fs::write(dir.join("reads.o"), compile(source, "reads.rs", &opts).unwrap()).unwrap();
    fs::write(dir.join("check.c"), r#"
        #include <stdint.h>
        #include <sys/mman.h>
        #include <unistd.h>
        extern uint8_t byte(const uint8_t *);
        extern uint16_t half(const uint16_t *);
        extern uint32_t word(const uint32_t *);
        int main(void) {
            long n = sysconf(_SC_PAGESIZE);
            if (n <= 0) return 1;
            uint8_t *p = mmap(0, 2*n, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
            if (p == MAP_FAILED || mprotect(p+n, n, PROT_NONE)) return 2;
            p[n-4] = 1; p[n-3] = 2; p[n-2] = 3; p[n-1] = 4;
            return byte(p+n-1) != 4 || half((void *)(p+n-2)) != 0x0403
                || word((void *)(p+n-4)) != 0x04030201;
        }
    "#).unwrap();
    let linked = Command::new("cc").current_dir(&dir)
        .args(["-no-pie", "reads.o", "check.c", "-o", "check"]).status().unwrap();
    assert!(linked.success());
    let status = Command::new(dir.join("check")).status().unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert!(status.success(), "{status}");
}
