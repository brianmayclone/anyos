// System32 on Windows ARM64 is the native directory. The clean PE files are
// staged separately from the writable drive, so an interrupted copy or a
// runtime update can be repaired on the next launch.
const NATIVE_ROOT: &str = "/System/Library/WXE/arm64";

macro_rules! native_runtime {
    ($($name:literal),+ $(,)?) => {
        const BASE_DLLS: &[&str] = &[$($name),+];
        const DLL_MANIFEST: &str = concat!($($name, "\n",)+);
    };
}
native_runtime!(
    "ntdll.dll",
    "kernel32.dll",
    "kernelbase.dll",
    "ucrtbase.dll",
    "msvcrt.dll",
    "vcruntime140.dll",
    "oleaut32.dll",
    "gdi32.dll",
    "gdiplus.dll",
    "user32.dll",
    "comctl32.dll",
    "comdlg32.dll",
    "shlwapi.dll",
    "shell32.dll",
    "shfolder.dll",
    "kbdus.dll",
    "kbdgr.dll",
    "kbdsg.dll",
    "kbdfr.dll",
    "kbdpl1.dll",
    "version.dll",
    "ole32.dll",
    "combase.dll",
    "ws2_32.dll",
    "iphlpapi.dll",
    "advapi32.dll",
    "bcrypt.dll",
    "bcryptprimitives.dll",
    "secur32.dll",
    "userenv.dll",
);

// No generated per-export routes. Keep the existing database layout and the
// publication marker written by ensure_layout_for_drive.
const DLL_ROUTES: &str = "# WXE ARM64 native PE32+ runtime\n";
const UI_ROUTES: &str = "# Native ARM64 user32, gdi32 and comctl32\n";
const ANYUI_BINDINGS: &str = "# Native ARM64 bindings\n";

pub fn automatic_services(_: &WxeConfig) -> Option<String> {
    None // No native services.exe
}

// The Intel VC redistributable fallback generator cannot own a native DLL.
pub(crate) fn generated_runtime(_: &str) -> bool {
    false
}

pub(crate) fn redistributable_fallback(_: &str, _: &[u8]) -> Option<alloc::vec::Vec<u8>> {
    None
}

fn native_files(config: &WxeConfig, repair: bool) -> bool {
    BASE_DLLS.iter().all(|name| {
        let path = join(NATIVE_ROOT, name);
        let Ok(image) = fs::read_to_vec(&path) else { return false };
        if !crate::pe::inspect_arm64(&image).is_ok_and(|pe| pe.is_dll) {
            return false;
        }
        let installed = installed_dll_path(config, name);
        let mut st = [0; 7];
        if fs::lstat(&installed, &mut st) == 0 {
            if st[0] != 0 {
                return false;
            }
            if st[1] as usize == image.len()
                && fs::read_to_vec(&installed).is_ok_and(|bytes| bytes == image)
            {
                return true;
            }
        }
        repair && fs::write_bytes(&installed, &image).is_ok()
    })
}

pub fn runtime_ready(config: &WxeConfig) -> bool {
    rest_ready(config) && native_files(config, false)
}

pub fn runtime_unchanged(config: &WxeConfig) -> bool {
    // The staged sources can change independently of this executable.
    runtime_ready(config)
}

pub fn install_wxe_dlls(config: &WxeConfig) -> bool {
    native_files(config, true)
        && crate::msi::service::seed(&config.drive_c)
        && crate::clr_registry::seed(&config.drive_c)
        && crate::directx_registry::seed(&config.drive_c)
        && crate::system_folders::seed(&config.drive_c)
        && crate::environment::seed(&config.drive_c)
        && crate::typelib_registry::seed(&config.drive_c)
        && crate::time_zones::seed(&config.drive_c)
        && crate::keyboard_layouts::seed(&config.drive_c)
}
