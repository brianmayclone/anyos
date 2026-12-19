// Build the same vendored BearSSL for the target as for the host tests.
// No shared build directory and no dependency on a prebuilt host library.
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

fn collect(path: &Path, sources: &mut Vec<PathBuf>) {
    for entry in path.read_dir().unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, sources);
        } else if path.extension().is_some_and(|ext| ext == "c") {
            sources.push(path);
        }
    }
}

fn main() {
    let dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = dir.ancestors().find(|p| p.join("third_party/bearssl").is_dir()).unwrap();
    let ssl = root.join("third_party/bearssl");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut cc = Command::new("clang");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() == "none" {
        let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
        cc.arg(format!("--target={arch}-unknown-none-elf"));
        if arch == "x86_64" {
            cc.arg("-mno-red-zone");
        }
        let script = root.join("libs/stdlib/link.ld");
        println!("cargo:rustc-link-arg=-T{}", script.display());
        println!("cargo:rerun-if-changed={}", script.display());
    }
    let mut files = vec![dir.join("tls.c")];
    collect(&ssl.join("src"), &mut files);
    files.sort();
    println!("cargo:rerun-if-changed=tls.c");
    for name in ["src", "inc"] {
        let path = ssl.join(name);
        println!("cargo:rerun-if-changed={}", path.display());
        cc.arg("-I").arg(path);
    }
    // Use the compiler's freestanding intrinsic headers. BearSSL checks
    // CPUID at runtime before dispatching to AES-NI and PCLMULQDQ.
    let resource = Command::new("clang")
        .arg("-print-resource-dir")
        .output()
        .unwrap();
    let include = PathBuf::from(String::from_utf8(resource.stdout).unwrap().trim()).join("include");
    cc.arg("-I").arg(include);
    cc.arg("-I")
        .arg(root.join("libs/libc64/include"))
        .current_dir(&out)
        .args([
            "-std=c11",
            "-O2",
            "-ffreestanding",
            "-fno-builtin",
            "-nostdinc",
            "-fno-stack-protector",
            "-DBR_RDRAND=0",
            "-DBR_64=1",
            "-DBR_LE_UNALIGNED=1",
            "-DBR_USE_URANDOM=0",
            "-DBR_USE_UNIX_TIME=0",
            "-DBR_USE_GETENTROPY=0",
            "-c",
        ])
        .args(&files);
    assert!(cc.status().unwrap().success());
    let mut ar = Command::new("ar");
    ar.current_dir(&out).args(["rcs", "librdp_tls.a"]);
    for path in files {
        ar.arg(Path::new(path.file_name().unwrap()).with_extension("o"));
    }
    assert!(ar.status().unwrap().success());
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=rdp_tls");
}
