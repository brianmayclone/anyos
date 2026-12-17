use std::{env, path::PathBuf, process::Command};

pub fn build() {
    println!("cargo:rerun-if-changed=win32");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let run = |cmd: &mut Command| {
        let status = cmd.status().expect("running the PE32 runtime toolchain");
        assert!(status.success(), "failed to build WXE32 with {cmd:?}");
    };
    run(
        Command::new(env::var_os("NASM").unwrap_or_else(|| "nasm".into()))
            .args(["-f", "win32", "win32/gate.asm", "-o"])
            .arg(dir.join("gate32.obj")),
    );
    for unit in ["runtime", "profile", "process", "sync", "strings"] {
        run(
            Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
                .args([
                    "--target=i686-pc-windows-msvc",
                    "-Os",
                    "-ffreestanding",
                    "-fno-builtin",
                    "-fno-stack-protector",
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-c",
                ])
                .arg("-I")
                .arg(&dir)
                .arg(if unit == "strings" {
                    String::from("strings.c")
                } else {
                    format!("win32/{unit}.c")
                })
                .arg("-o")
                .arg(dir.join(format!("{unit}32.obj"))),
        );
    }
    run(
        Command::new(env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into()))
            .current_dir(dir)
            .args([
                "/dll",
                "/nodefaultlib",
                "/machine:x86",
                "/safeseh:no",
                "/fixed",
                "/base:0x61000000",
                "/entry:Wxe32Entry",
                "/export:Wxe32Missing",
                "/out:wxe32.dll",
                "/timestamp:0",
                "runtime32.obj",
                "profile32.obj",
                "process32.obj",
                "sync32.obj",
                "strings32.obj",
                "gate32.obj",
            ]),
    );
}
