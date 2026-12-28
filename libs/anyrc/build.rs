//! Host tests can run on a different Rust release. Generate the same Unicode
//! data for every target with the compiler pinned by the workspace.
use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=generate/lowercase.rs");
    println!("cargo:rerun-if-changed=../../rust-toolchain.toml");
    let channel = include_str!("../../rust-toolchain.toml")
        .lines()
        .find_map(|line| line.strip_prefix("channel = "))
        .unwrap()
        .trim_matches('"');
    // 'which' only queries installed toolchains and never installs a release.
    let compiler = Command::new("rustup")
        .args(["which", "--toolchain", channel, "rustc"])
        .output()
        .expect("locate the pinned Rust compiler");
    assert!(
        compiler.status.success(),
        "missing installed toolchain {channel}"
    );
    let generator = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("lowercase-generator");
    let rustc = String::from_utf8(compiler.stdout).unwrap();
    let status = Command::new(rustc.trim())
        .args(["--edition=2021", "generate/lowercase.rs", "-o"])
        .arg(&generator)
        .status()
        .unwrap();
    assert!(status.success());
    assert!(Command::new(generator).status().unwrap().success());
}
