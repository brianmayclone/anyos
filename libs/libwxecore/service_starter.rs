// SPDX-License-Identifier: MIT
//! Builds services.exe, which starts the automatic Windows services.
use std::env;
use std::process::Command;

pub fn build(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/pending_moves.h");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    std::fs::write(dir.join("starter.def"), "LIBRARY advapi32.dll\nEXPORTS\nRegOpenKeyExW\nRegEnumKeyExW\nRegQueryValueExW\nRegCloseKey\nOpenSCManagerW\nOpenServiceW\nStartServiceW\nCloseServiceHandle\nQueryServiceConfig2W\nRegDeleteValueW\nGetFileSecurityW\n").unwrap();
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/lib", "/machine:x64", "/def:starter.def", "/out:starter.lib"])
        .status().expect("linking WXE service starter imports").success());
    let base = "WxeService GetLastError GetTickCount64 Sleep CreateProcessW CloseHandle CreateMutexW GetCommandLineW ExitProcess GetFileAttributesW SetFileAttributesW DeleteFileW RemoveDirectoryW MoveFileExW";
    std::fs::write(dir.join("starter-base.def"), format!("LIBRARY kernel32.dll\nEXPORTS\n{}\n", base.replace(' ', "\n"))).unwrap();
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/lib", "/machine:x64", "/def:starter-base.def", "/out:starter-base.lib"])
        .status().expect("linking WXE service starter imports").success());
    for source in ["services", "pending_moves"] {
        println!("cargo:rerun-if-changed=win32/{source}.c");
        assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
            .args(["--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding",
                   "-fno-stack-protector", "-Wall", "-Wextra", "-Werror", "-c"])
            .arg(format!("win32/{source}.c"))
            .arg("-o")
            .arg(dir.join(format!("starter_{source}.obj")))
            .status().expect("compiling service starter").success());
    }
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console",
               "/timestamp:0", "/out:services.exe", "starter_services.obj", "starter_pending_moves.obj", "starter.lib", "starter-base.lib"])
        .status().expect("linking service starter").success());
}
