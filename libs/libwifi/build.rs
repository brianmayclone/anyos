// SPDX-License-Identifier: MIT
use std::path::{Path, PathBuf};
use std::process::Command;

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in dir.read_dir().unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "c") {
            out.push(path);
        }
    }
}

fn run(command: &mut Command) {
    assert!(
        command
            .status()
            .expect("launch BearSSL build tool")
            .success(),
        "{command:?}"
    );
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_FEATURE_BEARSSL").is_none() {
        return;
    }
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = here.parent().unwrap().parent().unwrap();
    let ssl = root.join("third_party/bearssl");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let inc = root.join("libs/libc64/include");
    println!("cargo:rerun-if-changed=eap_tls.c");
    println!("cargo:rerun-if-changed={}", ssl.join("inc").display());
    let mut cc = Command::new("clang");
    cc.current_dir(&out)
        .args([
            "-std=c11",
            "-O2",
            "-fPIC",
            "-ffreestanding",
            "-fno-builtin",
            "-nostdinc",
            "-fno-stack-protector",
            "-DBR_AES_X86NI=0",
            "-DBR_SSE2=0",
            "-DBR_RDRAND=0",
            "-DBR_64=1",
            "-DBR_LE_UNALIGNED=1",
            "-DBR_USE_URANDOM=0",
            "-DBR_USE_UNIX_TIME=0",
            "-DBR_USE_GETENTROPY=0",
            "-c",
        ])
        .arg("-I")
        .arg(inc)
        .arg("-I")
        .arg(ssl.join("inc"))
        .arg("-I")
        .arg(ssl.join("src"))
        .arg(here.join("eap_tls.c"));
    let mut files = Vec::new();
    let use_x64_archive = if target == "none" {
        let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap();
        match arch.as_str() {
            "x86_64" => cc.args(["--target=x86_64-unknown-none-elf", "-mno-red-zone"]),
            "aarch64" => cc.arg("--target=aarch64-none-elf"),
            _ => panic!("unsupported anyOS architecture: {arch}"),
        };
        cc.arg("-DANYOS_EAP_NATIVE");
        arch == "x86_64"
    } else {
        false
    };
    if !use_x64_archive {
        // Only x86_64 ships a prebuilt archive. Compile the portable sources
        // for ARM64 and for host PIE tests that need position-independent code.
        println!("cargo:rerun-if-changed={}", ssl.join("src").display());
        sources(&ssl.join("src"), &mut files);
        files.sort();
        cc.args(&files);
    }
    run(&mut cc);
    let mut ar = Command::new("ar");
    ar.current_dir(&out)
        .args(["rcs", "libwifi_tls.a", "eap_tls.o"]);
    for source in files {
        ar.arg(Path::new(source.file_name().unwrap()).with_extension("o"));
    }
    run(&mut ar);
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=wifi_tls");
    if use_x64_archive {
        let native = ssl.join("build_x64");
        println!(
            "cargo:rerun-if-changed={}",
            native.join("libbearssl_x64.a").display()
        );
        println!("cargo:rustc-link-search=native={}", native.display());
        println!("cargo:rustc-link-lib=static=bearssl_x64");
    }
}
