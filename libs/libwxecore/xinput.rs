//! Builds the 64-bit libraries for game controllers.
use std::{env, process::Command};

/// All versions share the slot handling with PE32. Each has its own functions.
pub(super) fn build(dir: &std::path::Path) {
    let source = "win32/xinput32.c";
    println!("cargo:rerun-if-changed={source}");
    let object = dir.join("xinput.obj");
    let status = Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=x86_64-pc-windows-msvc", "-ffreestanding", "-O2", "-c", source, "-o"])
        .arg(&object).status().unwrap();
    assert!(status.success(), "compile {source}");
    for (i, version) in ["1_1", "1_2", "1_3", "1_4", "9_1_0"].iter().copied().enumerate() {
        let mut link = Command::new(env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into()));
        link.current_dir(dir).args(["/dll", "/noentry", "/nodefaultlib", "/machine:x64", "/timestamp:0",
            "xinput.obj", "/merge:.text=.wxexi", "/export:XInputGetState,@2", "/export:XInputSetState,@3",
            "/export:XInputGetCapabilities,@4"])
            .arg(format!("/base:0x{:x}", 0x23c000000u64 + i as u64 * 0x1000000))
            .arg(format!("/out:xinput{version}.dll"));
        if version != "9_1_0" {
            link.arg("/export:XInputEnable,@5");
        }
        if version == "1_4" {
            link.arg("/export:XInputGetAudioDeviceIds,@10");
        } else {
            link.arg("/export:XInputGetDSoundAudioDeviceGuids,@6");
        }
        if matches!(version, "1_3" | "1_4") {
            link.args(["/export:XInputGetBatteryInformation,@7", "/export:XInputGetKeystroke,@8"]);
        }
        assert!(link.status().unwrap().success(), "link xinput{version}.dll");
    }
}
