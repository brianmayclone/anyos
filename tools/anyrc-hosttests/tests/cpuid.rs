//! Exercise the real core interface and an independently compiled caller.
#![cfg(all(target_arch = "x86_64", target_os = "linux"))]

use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind, ExternCrateSpec};
use anyrc::loader::unpack_rlib;
use std::{fs, process::Command};

#[test]
fn cpuid_matches_host_and_preserves_rbx() {
    let dir = std::env::temp_dir().join(format!("anyrc-cpuid-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let input = concat!(env!("CARGO_MANIFEST_DIR"), "/../../libs/core/src/lib.rs");
    let core = CompileOptions {
        input: input.into(),
        crate_name: Some("core".into()),
        crate_type: CrateType::Lib,
        cfg_flags: vec![r#"target_arch="x86_64""#.into()],
        emit: EmitKind::Rlib,
        ..Default::default()
    };
    let lib = compile(&fs::read_to_string(input).unwrap(), input, &core).unwrap();
    let path = dir.join("core.rlib");
    fs::write(&path, &lib).unwrap();
    fs::write(dir.join("core.o"), unpack_rlib(&lib).unwrap().0).unwrap();
    let caller = CompileOptions {
        crate_name: Some("caller".into()),
        crate_type: CrateType::Lib,
        cfg_flags: vec![r#"target_arch="x86_64""#.into()],
        emit: EmitKind::Obj,
        extern_crates: vec![ExternCrateSpec {
            name: "core".into(),
            rlib_path: path.display().to_string(),
        }],
        ..Default::default()
    };
    let source = r#"
        #[no_mangle] pub extern "C" fn probe(leaf: u32, sub: u32, out: *mut u32) {
            use core::arch::x86_64::__cpuid_count;
            unsafe {
                let r = __cpuid_count(leaf, sub);
                *out = r.eax;
                *out.add(1) = r.ebx;
                *out.add(2) = r.ecx;
                *out.add(3) = r.edx;
            }
        }"#;
    let obj = compile(source, "caller.rs", &caller).unwrap();
    fs::write(dir.join("caller.o"), obj).unwrap();
    fs::write(
        dir.join("check.c"),
        r#"
        #include <cpuid.h>
        #include <stdint.h>
        extern uint64_t checked(unsigned, unsigned, unsigned *);
        __asm__(".text\nchecked:\n push %rbx\n movabs $0x123456789abcdef0,%rbx\n"
                "call probe\n mov %rbx,%rax\n pop %rbx\n ret\n");
        int main(void) {
            unsigned queries[][2] = {{0,0}, {7,0}, {7,1}};
            for (int i = 0; i < 3; ++i) {
                unsigned leaf = queries[i][0], sub = queries[i][1], ref[4], got[4] = {0};
                __cpuid_count(leaf, sub, ref[0], ref[1], ref[2], ref[3]);
                if (checked(leaf, sub, got) != UINT64_C(0x123456789abcdef0)) return 1;
                for (int j = 0; j < 4; ++j)
                    if (ref[j] != got[j]) return 10 + 4*i + j;
            }
            return 0;
        }
    "#,
    )
    .unwrap();
    // anyrc resolves crate-qualified calls by unique path suffix. The host
    // linker needs the crate prefix on the library's definitions explicitly.
    let qualified = Command::new("objcopy")
        .current_dir(&dir)
        .args(["--prefix-symbols=core::", "core.o", "qualified.o"])
        .status()
        .unwrap();
    assert!(qualified.success());
    let linked = Command::new("cc")
        .current_dir(&dir)
        .args([
            "-no-pie",
            "check.c",
            "caller.o",
            "qualified.o",
            "-o",
            "check",
        ])
        .output()
        .unwrap();
    assert!(
        linked.status.success(),
        "{}",
        String::from_utf8_lossy(&linked.stderr)
    );
    let status = Command::new(dir.join("check")).status().unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert!(status.success(), "{status}");
}
