//! Compiles the allocator with Clang, which the libraries of MXE need as well.
use std::{env, path::PathBuf, process::Command};

fn main() {
    let arm = env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "aarch64";
    let target = if arm { "aarch64-linux-gnu" } else { "x86_64-linux-gnu" };
    if arm && env::var("CARGO_CFG_TARGET_ENV").unwrap() == "gnu" {
        println!("cargo:rustc-link-lib=crypt");
    }
    // See place.rs.
    println!("cargo:rustc-link-arg-bins=-Wl,-e,mxe_first");
    // Kept code of the translator belongs to exactly this host.
    println!("cargo:rustc-link-arg-bins=-Wl,--build-id=sha1");
    let source = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../../third_party/mimalloc");
    let object = PathBuf::from(env::var("OUT_DIR").unwrap()).join("mimalloc.o");
    println!("cargo:rerun-if-changed={}", source.display());
    println!("cargo:rerun-if-changed=build.rs");
    // The headers of the build machine only provide types and constants that
    // glibc and musl share. C11 keeps glibc from renaming functions.
    let mut allocator = Command::new(env::var("MXE_CLANG").unwrap_or_else(|_| "clang".into()));
    if arm { allocator.arg("-mno-outline-atomics"); }
    if arm && env::var("CARGO_CFG_TARGET_ENV").unwrap() == "musl" {
        // The build headers are glibc's, but TLS slot zero is not a thread
        // identifier on ARM64 musl. Zero marks abandoned mimalloc segments.
        allocator.arg("-DMI_PRIM_THREAD_ID()=((uintptr_t)__builtin_thread_pointer())");
    }
    let done = allocator
        .args(["-target", target, "-c", "-O2", "-std=c11", "-DNDEBUG", "-DMI_LIBC_MUSL=1", "-DMI_NO_PRCTL", "-fPIC"])
        .args(["-ftls-model=initial-exec", "-fvisibility=hidden", "-fno-stack-protector", "-U_FORTIFY_SOURCE", "-I"])
        .arg(source.join("include")).arg(source.join("src/static.c")).arg("-o").arg(&object)
        .status().expect("clang is needed to build the allocator");
    assert!(done.success(), "the allocator does not compile");
    println!("cargo:rustc-link-arg-bins={}", object.display());

    // The string wrappers require SSE2. Native ARM uses libc.
    if !arm {
        // Faster than those of musl. The linker leads every use in the host there, also in the parts below.
        let source = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../../libs/libfasttext/strings.c");
        let object = PathBuf::from(env::var("OUT_DIR").unwrap()).join("strings.o");
        println!("cargo:rerun-if-changed={}", source.display());
        let done = Command::new(env::var("MXE_CLANG").unwrap_or_else(|_| "clang".into()))
            .args(["-target", target, "-c", "-O2", "-ffreestanding", "-fno-builtin", "-fPIC", "-fno-stack-protector", "-Wall", "-Werror", "-DFAST_TEXT(name)=__wrap_##name"])
            .arg(&source).arg("-o").arg(&object).status().expect("clang is needed to build the functions for text");
        assert!(done.success(), "the functions for text do not compile");
        println!("cargo:rustc-link-arg-bins={}", object.display());
        for name in ["strlen", "strnlen", "memchr", "strchr", "strchrnul", "strcmp", "strncmp", "memcmp"] {
            println!("cargo:rustc-link-arg-bins=-Wl,--wrap={name}");
        }
    }

    // Coverage of shapes, for CoreGraphics on both processors.
    let source = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../../libs/libraster/raster.c");
    let object = PathBuf::from(env::var("OUT_DIR").unwrap()).join("raster.o");
    println!("cargo:rerun-if-changed={}", source.parent().unwrap().display());
    let done = Command::new(env::var("MXE_CLANG").unwrap_or_else(|_| "clang".into()))
        .args(["-target", target, "-c", "-O2", "-std=c11", "-fPIC", "-fvisibility=hidden", "-fno-math-errno", "-fno-stack-protector", "-U_FORTIFY_SOURCE", "-Wall", "-Werror", "-DRASTER_NAME(name)=mxe_raster_##name"])
        .arg(&source).arg("-o").arg(&object).status().expect("clang is needed to build the functions for shapes");
    assert!(done.success(), "the functions for shapes do not compile");
    println!("cargo:rustc-link-arg-bins={}", object.display());

    // The folder with liba64.a, the translator for ARM64 programs.
    println!("cargo:rustc-check-cfg=cfg(mxe_arm64)");
    println!("cargo:rerun-if-env-changed=MXE_A64");
    if let Some(folder) = env::var_os("MXE_A64").filter(|f| !arm && !f.is_empty()) {
        println!("cargo:rustc-cfg=mxe_arm64");
        println!("cargo:rustc-link-search=native={}", folder.to_string_lossy());
        println!("cargo:rustc-link-lib=static=a64");
        println!("cargo:rerun-if-changed={}/liba64.a", folder.to_string_lossy());
    }

    // The folder with libvideo.a, decoders for films.
    println!("cargo:rustc-check-cfg=cfg(mxe_video)");
    println!("cargo:rerun-if-env-changed=MXE_VIDEO");
    if let Some(folder) = env::var_os("MXE_VIDEO").filter(|f| !f.is_empty()) {
        println!("cargo:rustc-cfg=mxe_video");
        println!("cargo:rustc-link-search=native={}", folder.to_string_lossy());
        println!("cargo:rustc-link-lib=static=video");
        println!("cargo:rerun-if-changed={}/libvideo.a", folder.to_string_lossy());
    }

    // The folder with libmetal.a, Metal on Vulkan. It needs the Vulkan driver in libmesa.a and stands before it.
    println!("cargo:rustc-check-cfg=cfg(mxe_metal)");
    println!("cargo:rerun-if-env-changed=MXE_METAL");
    if let Some(folder) = env::var_os("MXE_METAL").filter(|f| !f.is_empty()) {
        println!("cargo:rustc-cfg=mxe_metal");
        println!("cargo:rustc-link-search=native={}", folder.to_string_lossy());
        println!("cargo:rustc-link-lib=static=metal");
        println!("cargo:rerun-if-changed={}/libmetal.a", folder.to_string_lossy());
    }

    // The folder with libmesa.a, OpenGL on the processor.
    println!("cargo:rustc-check-cfg=cfg(mxe_gl)");
    println!("cargo:rerun-if-env-changed=MXE_MESA");
    if let Some(folder) = env::var_os("MXE_MESA").filter(|f| !f.is_empty()) {
        println!("cargo:rustc-cfg=mxe_gl");
        println!("cargo:rustc-link-search=native={}", folder.to_string_lossy());
        println!("cargo:rustc-link-lib=static=mesa");
        println!("cargo:rerun-if-changed={}/libmesa.a", folder.to_string_lossy());
    }
}
