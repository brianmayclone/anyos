// SPDX-License-Identifier: MIT
//! Builds the small command line programs that Windows has in its system folder:
//! dism, powershell, nativeimages and the installer of packages.
use std::env;
use std::process::Command;

pub fn dism(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/dism.c");
    println!("cargo:rerun-if-changed=win32/cbs_xml.h");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    let mut args = vec![String::from("dism.obj")];
    for (dll, names) in [
        ("kernel32", "GetCommandLineW GetStdHandle WriteFile ReadFile CreateFileW CloseHandle GetFileSizeEx SetFilePointer MoveFileExW CopyFileW DeleteFileW CreateDirectoryW RemoveDirectoryW GetFileAttributesW SetFileAttributesW GetWindowsDirectoryW GetCurrentProcessId GetLastError VirtualAlloc MultiByteToWideChar WideCharToMultiByte ExitProcess"),
        ("advapi32", "RegCreateKeyExW RegOpenKeyExW RegSetValueExW RegQueryValueExW RegDeleteValueW RegDeleteKeyExW RegCloseKey"),
        ("setupapi", "SetupIterateCabinetW"),
        ("wintrust", "WinVerifyTrust"),
        ("bcrypt", "BCryptOpenAlgorithmProvider BCryptCreateHash BCryptHashData BCryptFinishHash BCryptDestroyHash"),
        ("ntdll", "RtlGetVersion"),
    ] {
        let def = format!("dism-{dll}.def");
        std::fs::write(dir.join(&def), format!("LIBRARY {dll}.dll\nEXPORTS\n{}\n", names.replace(' ', "\n"))).unwrap();
        assert!(Command::new(&linker).current_dir(dir)
            .args(["/lib", "/machine:x64", &format!("/def:{def}"), &format!("/out:dism-{dll}.lib")])
            .status().expect("linking package installer imports").success());
        args.push(format!("dism-{dll}.lib"));
    }
    assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding", "-fshort-wchar",
               "-fno-builtin", "-fno-stack-protector", "-Wall", "-Wextra", "-Werror",
               "-c", "win32/dism.c", "-o"])
        .arg(dir.join("dism.obj"))
        .status().expect("compiling package installer").success());
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console",
               "/timestamp:0", "/out:dism.exe"])
        .args(&args)
        .status().expect("linking package installer").success());
}

pub fn powershell(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/powershell.c");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    let mut args = vec![String::from("powershell.obj")];
    for (dll, names) in [
        ("kernel32", "GetCommandLineW GetStdHandle WriteFile GetFileAttributesW GetEnvironmentVariableW SetEnvironmentVariableW GetStartupInfoW CreateProcessW WaitForSingleObject GetExitCodeProcess CloseHandle ExitProcess"),
        ("user32", "MessageBoxW"),
    ] {
        let def = format!("powershell-{dll}.def");
        std::fs::write(dir.join(&def), format!("LIBRARY {dll}.dll\nEXPORTS\n{}\n", names.replace(' ', "\n"))).unwrap();
        assert!(Command::new(&linker).current_dir(dir)
            .args(["/lib", "/machine:x64", &format!("/def:{def}"), &format!("/out:powershell-{dll}.lib")])
            .status().expect("linking the PowerShell starter imports").success());
        args.push(format!("powershell-{dll}.lib"));
    }
    assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding", "-fshort-wchar",
               "-fno-builtin", "-fno-stack-protector", "-Wall", "-Wextra", "-Werror",
               "-c", "win32/powershell.c", "-o"])
        .arg(dir.join("powershell.obj"))
        .status().expect("compiling the PowerShell starter").success());
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console",
               "/timestamp:0", "/out:powershell.exe"])
        .args(&args)
        .status().expect("linking the PowerShell starter").success());
}

pub fn native_images(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/native_images.c");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    for (name, library, exports) in [
        ("images-advapi32", "advapi32", "RegOpenKeyExW\nRegQueryValueExW\nRegCloseKey\n"),
        ("images-kernel32", "kernel32", "GetCurrentProcess\nSetPriorityClass\nGetWindowsDirectoryW\nGetFileAttributesW\nCreateProcessW\nWaitForSingleObject\nGetExitCodeProcess\nCloseHandle\nExitProcess\n"),
    ] {
        std::fs::write(dir.join(format!("{name}.def")), format!("LIBRARY {library}.dll\nEXPORTS\n{exports}")).unwrap();
        assert!(Command::new(&linker).current_dir(dir)
            .args(["/lib", "/machine:x64", &format!("/def:{name}.def"), &format!("/out:{name}.lib")])
            .status().expect("linking the imports of nativeimages").success());
    }
    assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding", "-fshort-wchar",
               "-fno-stack-protector", "-Wall", "-Wextra", "-Werror",
               "-c", "win32/native_images.c", "-o"])
        .arg(dir.join("nativeimages.obj"))
        .status().expect("compiling nativeimages").success());
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console", "/timestamp:0",
               "/out:nativeimages.exe", "nativeimages.obj", "images-advapi32.lib", "images-kernel32.lib"])
        .status().expect("linking nativeimages").success());
}

pub fn package_installer(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/appxdeploy.c");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    std::fs::write(dir.join("appxdeploy.def"), "LIBRARY wxegdi.dll\nEXPORTS\nWxeDescribePackage\nWxeAddPackage\nWxeRemovePackage\n").unwrap();
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/lib", "/machine:x64", "/def:appxdeploy.def", "/out:appxdeploy.lib"])
        .status().expect("linking MSIX installer imports").success());
    assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding", "-fshort-wchar",
               "-fno-builtin", "-fno-stack-protector", "-Wall", "-Wextra", "-Werror",
               "-c", "win32/appxdeploy.c", "-o"])
        .arg(dir.join("appxdeploy.obj"))
        .status().expect("compiling MSIX installer").success());
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console",
               "/timestamp:0", "/out:appxdeploy.exe", "appxdeploy.obj", "appxdeploy.lib", "kernel32.lib"])
        .status().expect("linking MSIX installer").success());
}
