//! Compiles the allocator with Clang, which the libraries of MXE need as well.
use std::{env, path::PathBuf, process::Command};

fn main() {
    let source = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../../third_party/mimalloc");
    let object = PathBuf::from(env::var("OUT_DIR").unwrap()).join("mimalloc.o");
    println!("cargo:rerun-if-changed={}", source.display());
    println!("cargo:rerun-if-changed=build.rs");
    // The headers of the build machine only provide types and constants that
    // glibc and musl share. C11 keeps glibc from renaming functions.
    let done = Command::new(env::var("MXE_CLANG").unwrap_or_else(|_| "clang".into()))
        .args(["-target", "x86_64-linux-gnu", "-c", "-O2", "-std=c11", "-DNDEBUG", "-DMI_LIBC_MUSL=1", "-DMI_NO_PRCTL", "-fPIC"])
        .args(["-ftls-model=initial-exec", "-fvisibility=hidden", "-fno-stack-protector", "-U_FORTIFY_SOURCE", "-I"])
        .arg(source.join("include")).arg(source.join("src/static.c")).arg("-o").arg(&object)
        .status().expect("clang is needed to build the allocator");
    assert!(done.success(), "the allocator does not compile");
    println!("cargo:rustc-link-arg-bins={}", object.display());
}
