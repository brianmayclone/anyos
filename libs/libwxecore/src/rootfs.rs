use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::fs;

use crate::config::WxeConfig;
use crate::runtime_files::{self, Expected};

const DLL_MANIFEST: &str = "\
ntdll.dll
kernelbase.dll
kernel32.dll
msvcrt.dll
ucrtbase.dll
api-ms-win-crt-multibyte-l1-1-0.dll
vcruntime140.dll
advapi32.dll
shell32.dll
setupapi.dll
cfgmgr32.dll
shlwapi.dll
ole32.dll
oleaut32.dll
atl.dll
oleacc.dll
uiautomationcore.dll
netapi32.dll
activeds.dll
bcrypt.dll
bcryptprimitives.dll
msdelta.dll
rstrtmgr.dll
wtsapi32.dll
wer.dll
wscapi.dll
ntdsapi.dll
davclnt.dll
srpapi.dll
virtdisk.dll
ninput.dll
mfsensorgroup.dll
mscms.dll
credui.dll
msdmo.dll
hlink.dll
crypt32.dll
wintrust.dll
api-ms-win-core-fibers-l1-1-1.dll
api-ms-win-core-localization-l1-2-1.dll
api-ms-win-core-localization-obsolete-l1-2-0.dll
api-ms-win-appmodel-runtime-l1-1-2.dll
api-ms-win-security-systemfunctions-l1-1-0.dll
slc.dll
ktmw32.dll
powrprof.dll
api-ms-win-power-base-l1-1-0.dll
api-ms-win-power-setting-l1-1-0.dll
sppc.dll
osppc.dll
userenv.dll
api-ms-win-core-path-l1-1-0.dll
combase.dll
wintypes.dll
api-ms-win-core-winrt-l1-1-0.dll
api-ms-win-core-winrt-error-l1-1-0.dll
api-ms-win-core-winrt-string-l1-1-0.dll
api-ms-win-appmodel-runtime-l1-1-0.dll
user32.dll
gdi32.dll
win32u.dll
wxegdi.dll
msimg32.dll
comctl32.dll
riched20.dll
comdlg32.dll
secur32.dll
d2d1.dll
dxgi.dll
dcomp.dll
d3d11.dll
d3d9.dll
d3d10_1.dll
dwrite.dll
usp10.dll
t2embed.dll
fontsub.dll
windowscodecs.dll
dwmapi.dll
msctf.dll
gdiplus.dll
uxtheme.dll
imm32.dll
winspool.drv
ws2_32.dll
wldap32.dll
mpr.dll
shfolder.dll
kbdus.dll
kbdgr.dll
kbdsg.dll
kbdfr.dll
kbdpl1.dll
sensapi.dll
winmm.dll
msi.dll
normaliz.dll
rpcrt4.dll
version.dll
propsys.dll
cryptui.dll
wevtapi.dll
httpapi.dll
mfplat.dll
mfreadwrite.dll
mfplay.dll
oledlg.dll
winhttp.dll
iphlpapi.dll
dnsapi.dll
urlmon.dll
xmllite.dll
mlang.dll
webservices.dll
wininet.dll
api-ms-win-core-file-l1-1-0.dll
api-ms-win-core-processthreads-l1-1-0.dll
api-ms-win-core-memory-l1-1-0.dll
api-ms-win-core-synch-l1-1-0.dll
api-ms-win-core-synch-l1-2-0.dll
api-ms-win-core-console-l1-1-0.dll
api-ms-win-core-errorhandling-l1-1-0.dll
api-ms-win-core-com-l1-1-0.dll
api-ms-win-core-libraryloader-l1-1-0.dll
api-ms-win-core-localization-l1-1-0.dll
api-ms-win-core-localregistry-l1-1-0.dll
api-ms-win-core-rtlsupport-l1-1-0.dll
api-ms-win-core-sysinfo-l1-2-0.dll
api-ms-win-core-threadpool-l1-1-0.dll
api-ms-win-core-util-l1-1-0.dll
api-ms-win-core-libraryloader-l1-2-0.dll
api-ms-win-core-heap-l1-1-0.dll
api-ms-win-core-heap-obsolete-l1-1-0.dll
api-ms-win-core-timezone-l1-1-0.dll
api-ms-win-core-sysinfo-l1-2-1.dll
api-ms-win-core-profile-l1-1-0.dll
api-ms-win-core-realtime-l1-1-0.dll
api-ms-win-core-realtime-l1-1-1.dll
api-ms-win-core-string-l1-1-0.dll
api-ms-win-core-localization-l1-2-0.dll
api-ms-win-core-registry-l1-1-0.dll
api-ms-win-core-handle-l1-1-0.dll
api-ms-win-core-namedpipe-l1-1-0.dll
shcore.dll
api-ms-win-shcore-scaling-l1-1-1.dll
api-ms-win-ntuser-sysparams-l1-1-0.dll
api-ms-win-core-string-l2-1-0.dll
api-ms-win-core-registry-l2-1-0.dll
api-ms-win-shcore-obsolete-l1-1-0.dll
api-ms-win-shcore-stream-winrt-l1-1-0.dll
psapi.dll
hid.dll
ncrypt.dll
wsock32.dll
cabinet.dll
imagehlp.dll
mswsock.dll
dbghelp.dll
dhcpcsvc.dll
avrt.dll
msacm32.dll
avicap32.dll
xinput1_1.dll
xinput1_2.dll
xinput1_3.dll
xinput1_4.dll
xinput9_1_0.dll
";

/// What each generated DLL exports, from `routes/dll`. Put together by `routes.rs`.
const DLL_ROUTES: &str = include_str!(concat!(env!("OUT_DIR"), "/dll_routes.txt"));

/// Window and drawing functions, from `routes/ui`. The DLLs of cmd.exe leave them out.
const UI_ROUTES: &str = include_str!(concat!(env!("OUT_DIR"), "/ui_routes.txt"));

const ANYUI_BINDINGS: &str = "\
# WXE libanyui binding manifest v1
# format: wxe-route=libanyui-export[,notes]
anyui:init=libanyui.so!anyui_init
anyui:window:create=libanyui.so!anyui_create_window
anyui:window:destroy=libanyui.so!anyui_destroy_window
anyui:window:resize=libanyui.so!anyui_resize_window
anyui:window:move=libanyui.so!anyui_move_window
anyui:window:minimize=libanyui.so!anyui_minimize_window
anyui:window:show=libanyui.so!anyui_set_visible
anyui:window:update=libanyui.so!anyui_flush_display
anyui:control:create=libanyui.so!anyui_create_control
anyui:control:add=libanyui.so!anyui_add_control
anyui:control:add-child=libanyui.so!anyui_add_child
anyui:control:remove=libanyui.so!anyui_remove
anyui:control:remove-child=libanyui.so!anyui_remove_child
anyui:control:set-text=libanyui.so!anyui_set_text
anyui:control:set-position=libanyui.so!anyui_set_position
anyui:control:set-size=libanyui.so!anyui_set_size
anyui:control:set-visible=libanyui.so!anyui_set_visible
anyui:control:set-color=libanyui.so!anyui_set_color
anyui:control:set-style=libanyui.so!anyui_set_style
anyui:control:set-state=libanyui.so!anyui_set_state
anyui:message-box=libanyui.so!anyui_message_box
anyui:event:on-event=libanyui.so!anyui_on_event
anyui:event:run-once=libanyui.so!anyui_run_once
anyui:event:run=libanyui.so!anyui_run
anyui:event:quit=libanyui.so!anyui_quit
anyui:canvas:create=libanyui.so!anyui_create_control,KIND_CANVAS
anyui:canvas:clear=libanyui.so!anyui_canvas_clear
anyui:canvas:fill-rect=libanyui.so!anyui_canvas_fill_rect
anyui:canvas:draw-rect=libanyui.so!anyui_canvas_draw_rect
anyui:canvas:draw-line=libanyui.so!anyui_canvas_draw_line
anyui:canvas:draw-text=libanyui.so!anyui_canvas_draw_text
anyui:canvas:copy-from=libanyui.so!anyui_canvas_copy_from
anyui:canvas:copy-to=libanyui.so!anyui_canvas_copy_to
anyui:canvas:buffer=libanyui.so!anyui_canvas_get_buffer
anyui:canvas:stride=libanyui.so!anyui_canvas_get_stride
anyui:text:measure=libanyui.so!anyui_measure_text
";

const NT_SERVICES: &str = "\
# WXE NT service profile v1
# id,name,status
0x0001,NtTerminateProcess,implemented-current-process
0x0002,NtTerminateThread,implemented-current-thread
0x0003,NtClose,implemented-fd-backed
0x0004,NtReadFile,implemented-fd-backed
0x0005,NtWriteFile,implemented-fd-backed
0x0006,NtDelayExecution,implemented-relative-timeout
0x0007,NtQuerySystemTime,implemented
0x0008,NtQueryPerformanceCounter,implemented
0x0009,NtAllocateVirtualMemory,implemented-anonymous
0x000a,NtFreeVirtualMemory,implemented-anonymous
0x000b,NtProtectVirtualMemory,implemented-validate-noop
0x000c,NtQueryInformationProcess,implemented-basic-info
0x000d,NtQueryInformationThread,implemented-basic-info
0x000e,NtCreateFile,implemented-wxe-path-fd-backed
0x000f,NtOpenFile,implemented-wxe-path-fd-backed
0x0010,NtQueryInformationFile,implemented-standard-info
0x0011,NtQuerySystemInformation,implemented-basic-info
0x0100,WxeGetModuleHandleA,private-win32-helper
0x0101,WxeGetModuleHandleW,private-win32-helper
0x0102,WxeGetProcAddress,private-win32-helper
0x0103,WxeLoadLibraryA,private-win32-helper
0x0104,WxeLoadLibraryW,private-win32-helper
0x0105,WxeCreateFileA,private-win32-helper
0x0106,WxeCreateFileW,private-win32-helper
0x0107,WxeGetFileAttributesA,private-win32-helper
0x0108,WxeGetFileAttributesW,private-win32-helper
0x0109,WxeGetFileSizeEx,private-win32-helper
0x010a,WxeSetFilePointerEx,private-win32-helper
";

/// Common Win32/CRT DLLs kept available for non-cmd binaries. The api-set and
/// ntdll DLLs that cmd.exe actually imports are installed separately from
/// `cmdroutes::cmd_dlls()` so their exports carry real implementation code
/// instead of forwarders. These base DLLs are built from the static
/// `DLL_ROUTES`/`UI_ROUTES` manifests.
const BASE_DLLS: &[&str] = &[
    "kernelbase.dll",
    "kernel32.dll",
    "msvcrt.dll",
    "ucrtbase.dll",
    "vcruntime140.dll",
    "advapi32.dll",
    "shell32.dll",
    "setupapi.dll",
    "cfgmgr32.dll",
    "shlwapi.dll",
    "ole32.dll",
    "oleaut32.dll",
    "atl.dll",
    "combase.dll",
    "wintypes.dll",
    "api-ms-win-core-winrt-l1-1-0.dll",
    "api-ms-win-core-winrt-error-l1-1-0.dll",
    "api-ms-win-core-heap-obsolete-l1-1-0.dll",
    "api-ms-win-core-winrt-string-l1-1-0.dll",
    "api-ms-win-appmodel-runtime-l1-1-0.dll",
    "user32.dll",
    "gdi32.dll",
    "win32u.dll",
    "wxegdi.dll",
    "msimg32.dll",
    "comctl32.dll",
    "riched20.dll",
    "comdlg32.dll",
    "api-ms-win-crt-locale-l1-1-0.dll",
    "api-ms-win-crt-multibyte-l1-1-0.dll",
    "api-ms-win-crt-heap-l1-1-0.dll",
    "secur32.dll",
    "d2d1.dll",
    "dxgi.dll",
    "dcomp.dll",
    "d3d11.dll",
    "d3d9.dll",
    "d3d10_1.dll",
    "dwrite.dll",
    "usp10.dll",
    "t2embed.dll",
    "fontsub.dll",
    "windowscodecs.dll",
    "dwmapi.dll",
    "msctf.dll",
    "gdiplus.dll",
    "uxtheme.dll",
    "imm32.dll",
    "winspool.drv",
    "ws2_32.dll",
    "wldap32.dll",
    "mpr.dll",
    "shfolder.dll",
    "kbdus.dll",
    "kbdgr.dll",
    "kbdsg.dll",
    "kbdfr.dll",
    "kbdpl1.dll",
    "sensapi.dll",
    "winmm.dll",
    "msi.dll",
    "normaliz.dll",
    "rpcrt4.dll",
    "version.dll",
    "propsys.dll",
    "cryptui.dll",
    "wevtapi.dll",
    "httpapi.dll",
    "mfplat.dll",
    "mfreadwrite.dll",
    "mfplay.dll",
    "oledlg.dll",
    "winhttp.dll",
    "iphlpapi.dll",
    "dnsapi.dll",
    "rasapi32.dll",
    "urlmon.dll",
    "xmllite.dll",
    "mlang.dll",
    "api-ms-win-core-realtime-l1-1-0.dll",
    "api-ms-win-core-realtime-l1-1-1.dll",
    "webservices.dll",
    "wininet.dll",
    "oleacc.dll",
    "uiautomationcore.dll",
    "netapi32.dll",
    "activeds.dll",
    "bcrypt.dll",
    "bcryptprimitives.dll",
    "msdelta.dll",
    "rstrtmgr.dll",
    "wtsapi32.dll",
    "wer.dll",
    "wscapi.dll",
    "ntdsapi.dll",
    "davclnt.dll",
    "srpapi.dll",
    "virtdisk.dll",
    "ninput.dll",
    "mfsensorgroup.dll",
    "mscms.dll",
    "credui.dll",
    "msdmo.dll",
    "hlink.dll",
    "crypt32.dll",
    "wintrust.dll",
    "api-ms-win-core-path-l1-1-0.dll",
    "api-ms-win-core-fibers-l1-1-1.dll",
    "api-ms-win-core-localization-l1-2-1.dll",
    "api-ms-win-core-localization-obsolete-l1-2-0.dll",
    "api-ms-win-appmodel-runtime-l1-1-2.dll",
    "api-ms-win-security-systemfunctions-l1-1-0.dll",
    "userenv.dll",
    "slc.dll",
    "ktmw32.dll",
    "powrprof.dll",
    "api-ms-win-power-base-l1-1-0.dll",
    "api-ms-win-power-setting-l1-1-0.dll",
    "sppc.dll",
    "osppc.dll",
    "shcore.dll",
    "api-ms-win-shcore-scaling-l1-1-1.dll",
    "api-ms-win-ntuser-sysparams-l1-1-0.dll",
    "api-ms-win-core-string-l2-1-0.dll",
    "api-ms-win-core-registry-l2-1-0.dll",
    "api-ms-win-shcore-obsolete-l1-1-0.dll",
    "api-ms-win-shcore-stream-winrt-l1-1-0.dll",
    "api-ms-win-core-com-l1-1-0.dll",
    "api-ms-win-core-libraryloader-l1-1-0.dll",
    "api-ms-win-core-localization-l1-1-0.dll",
    "api-ms-win-core-localregistry-l1-1-0.dll",
    "api-ms-win-core-rtlsupport-l1-1-0.dll",
    "api-ms-win-core-sysinfo-l1-2-0.dll",
    "api-ms-win-core-threadpool-l1-1-0.dll",
    "api-ms-win-core-util-l1-1-0.dll",
    "psapi.dll",
    "hid.dll",
    "ncrypt.dll",
    "wsock32.dll",
    "cabinet.dll",
    "imagehlp.dll",
    "mswsock.dll",
    "dbghelp.dll",
    "dhcpcsvc.dll",
    "avrt.dll",
    "msacm32.dll",
    "avicap32.dll",
    "xinput1_1.dll",
    "xinput1_2.dll",
    "xinput1_3.dll",
    "xinput1_4.dll",
    "xinput9_1_0.dll",
];

/// Native path of services.exe if it has an automatic service to start.
pub fn automatic_services(config: &WxeConfig) -> Option<String> {
    crate::msi::service::automatic(&config.drive_c)
        .then(|| join(&config.system32(), "services.exe"))
}

// A DirectX installer can supply its own XInput libraries.
static XINPUT: [(&str, &[u8]); 5] = [
    ("xinput1_1.dll", include_bytes!(concat!(env!("OUT_DIR"), "/xinput1_1.dll"))),
    ("xinput1_2.dll", include_bytes!(concat!(env!("OUT_DIR"), "/xinput1_2.dll"))),
    ("xinput1_3.dll", include_bytes!(concat!(env!("OUT_DIR"), "/xinput1_3.dll"))),
    ("xinput1_4.dll", include_bytes!(concat!(env!("OUT_DIR"), "/xinput1_4.dll"))),
    ("xinput9_1_0.dll", include_bytes!(concat!(env!("OUT_DIR"), "/xinput9_1_0.dll"))),
];

// The linker names our code section .wxexi. Other DLLs can be installed
// by DirectX and must survive setup, including a change of WXE version.
fn own_xinput(bytes: &[u8]) -> bool {
    let Ok(pe) = crate::pe::inspect(bytes) else { return false };
    if !pe.is_dll || pe.machine != 0x8664 || pe.optional_magic != 0x20b || pe.import_rva != 0 {
        return false;
    }
    let Some(table) = bytes.get(pe.section_table as usize..) else { return false };
    table.chunks_exact(40).take(pe.sections as usize).any(|section| &section[..8] == b".wxexi\0\0")
}

pub(crate) fn xinput_image(name: &str) -> Option<&'static [u8]> {
    XINPUT.iter().find(|(dll, _)| *dll == name).map(|(_, image)| *image)
}

pub(crate) fn xinput_ready(path: &str, image: &[u8]) -> Option<bool> {
    let mut st = [0; 7];
    if fs::lstat(path, &mut st) != 0 {
        return Some(false);
    }
    if st[0] != 0 {
        return None;
    }
    if st[1] > 64 * 1024 {
        return Some(true);
    }
    fs::read_to_vec(path).ok().map(|bytes| bytes == image || !own_xinput(&bytes))
}

/// Every file whose content comes from this program and never changes.
fn expected_files(config: &WxeConfig) -> Vec<Expected> {
    let system = |name: &str| join(&config.system32(), name);
    let drive = |path: &str| join(&config.drive_c, path);
    let dll = |name: &str| installed_dll_path(config, name);
    let mut files = Vec::from([
        (system("wxeinst.exe"), MSI_SERVICE),
        (system("services.exe"), SERVICES),
        (system("nativeimages.exe"), NATIVE_IMAGES),
        (system("wxemanaged.exe"), MANAGED_HOST),
        (system("schtasks.exe"), SCHTASKS),
        (dll("api-ms-win-crt-locale-l1-1-0.dll"), LOCALE_DLL),
        (dll("atl.dll"), ATL_DLL),
        (dll("msi.dll"), MSI_DLL),
        (dll("wxegdi.dll"), WXEGDI),
    ]);
    files.extend(XINPUT.into_iter().map(|(name, image)| (dll(name), image)));
    files.extend(MSCOREE.into_iter().chain(PROGRAMS).map(|(path, image)| (drive(path), image)));
    files.extend(METADATA_PATHS.iter().map(|path| (drive(path), METADATA)));
    files.extend(DISM_PATHS.iter().map(|path| (drive(path), DISM)));
    files.extend(AOS_PATHS.iter().map(|path| (drive(path), AOS)));
    files.extend(PE32_RUNTIME_PATHS.iter().map(|path| (drive(path), WXE32)));
    files
}

/// Starting a second program must leave installed DLLs alone. Check the
/// complete generated set so an interrupted first installation can resume.
pub fn runtime_ready(config: &WxeConfig) -> bool {
    runtime_files::verify(config, &expected_files(config)) && rest_ready(config)
}

/// The same before a program starts. Files that have not changed since
/// `runtime_ready` are not read again.
pub fn runtime_unchanged(config: &WxeConfig) -> bool {
    let files = expected_files(config);
    (runtime_files::unchanged(config, &files) || runtime_files::verify(config, &files)) && rest_ready(config)
}

/// Fonts of anyOS and their names on drive C, see dwrite_installed.h.
const FONTS: [(&str, &str); 2] = [
    ("/System/fonts/inter-regular.ttf", "Windows/Fonts/wxe-inter.ttf"),
    ("/System/fonts/jetbrains-mono.ttf", "Windows/Fonts/wxe-mono.ttf"),
];

/// Everything that decides besides the content of these files.
fn rest_ready(config: &WxeConfig) -> bool {
    if !crate::msi::service::present(&config.drive_c)
        || !crate::clr_registry::present(&config.drive_c)
        || !crate::directx_registry::present(&config.drive_c)
        || !crate::system_folders::present(&config.drive_c)
        || !crate::environment::present(&config.drive_c)
        || !crate::typelib_registry::present(&config.drive_c)
        || !crate::time_zones::present(&config.drive_c)
        || !crate::keyboard_layouts::present(&config.drive_c)
    {
        return false;
    }
    fs::read_to_vec(&dll_routes_path(config)).is_ok_and(|routes| routes == DLL_ROUTES.as_bytes())
        && crate::cmdroutes::cmd_dlls()
            .chain(BASE_DLLS.iter().copied())
            .all(|dll| {
                let mut st = [0; 7];
                fs::stat(&installed_dll_path(config, dll), &mut st) == 0
                    && st[0] == 0
                    // An unrecognized XInput replacement belongs to its installer.
                    // A short file alone must never trigger replacement or repeated setup.
                    && (st[1] >= 512 || xinput_image(dll).is_some())
            })
        && path_exists(&join(&config.drive_c, "Windows/Fonts"))
        && FONTS.iter().all(|(font, name)| !path_exists(font) || path_exists(&join(&config.drive_c, name)))
        && (!path_exists(ICONS) || path_exists(&join(&config.drive_c, "Windows/WXEIcons")))
        && MENU_FOLDERS.iter().all(|dir| path_exists(&desktop_ini(config, dir)))
        && PROFILE_FOLDERS.iter().all(|dir| path_exists(&join(&config.drive_c, dir)))
        && path_exists(&join(&config.drive_c, "Users/Public/Desktop"))
        && path_exists(&join(&config.drive_c, "Users/Public/Documents"))
        && path_exists(&join(&config.drive_c, "Program Files/Common Files"))
        && path_exists(&join(&config.drive_c, "Program Files (x86)/Common Files"))
        && path_exists(&join(&config.drive_c, "Users/Default"))
        && path_exists(&join(&config.drive_c, "Users/Default/AppData/Local/Temp"))
        && path_exists(&join(&config.drive_c, "Windows/Temp"))
}

const ICONS: &str = "/System/media/icons";

/// The other folders of a new profile, each after its parent. The shell
/// functions only return folders that exist (folder_paths.h, shell_folders.h).
const PROFILE_FOLDERS: &[&str] = &[
    "Users/Default/Favorites",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup",
    "Users/Default/AppData/Roaming/Microsoft/Windows/SendTo",
    "Users/Default/Music",
    "Users/Default/Videos",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Network Shortcuts",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Templates",
    "ProgramData/Microsoft/Windows/Start Menu/Programs/Startup",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Printer Shortcuts",
    "Users/Default/AppData/Local/Microsoft",
    "Users/Default/AppData/Local/Microsoft/Windows",
    "Users/Default/AppData/Local/Microsoft/Windows/INetCache",
    "Users/Default/AppData/Local/Microsoft/Windows/INetCookies",
    "Users/Default/AppData/Local/Microsoft/Windows/History",
    "Users/Default/Pictures",
    "ProgramData/Microsoft/Windows/Templates",
    "ProgramData/Microsoft/Windows/Start Menu/Programs/Administrative Tools",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Administrative Tools",
    "Users/Public/Music",
    "Users/Public/Pictures",
    "Users/Public/Videos",
    "Windows/Resources",
    "Users/Default/AppData/Local/Microsoft/Windows/Burn",
    "Users/Default/AppData/Local/Microsoft/Windows/Burn/Burn",
    "Users/Default/Downloads",
    "Users/Public/Downloads",
    "Users/Default/Saved Games",
    "Users/Default/Contacts",
    "Users/Default/Links",
    "Users/Default/Searches",
    "Users/Default/AppData/Roaming/Microsoft/Internet Explorer",
    "Users/Default/AppData/Roaming/Microsoft/Internet Explorer/Quick Launch",
    "Users/Default/AppData/Roaming/Microsoft/Internet Explorer/Quick Launch/User Pinned",
    "Users/Default/AppData/Roaming/Microsoft/Internet Explorer/Quick Launch/User Pinned/ImplicitAppShortcuts",
    "Users/Default/AppData/Local/Programs",
    "Users/Default/AppData/Local/Programs/Common",
];

/// Setup programs remove the folders of the start menu that they find empty,
/// and publish no shortcut if one of these is missing afterwards. Like on
/// Windows, a file with the settings of the folder keeps them.
const MENU_FOLDERS: [&str; 4] = [
    "ProgramData/Microsoft/Windows/Start Menu",
    "ProgramData/Microsoft/Windows/Start Menu/Programs",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu/Programs",
];

fn desktop_ini(config: &WxeConfig, dir: &str) -> String {
    join(&join(&config.drive_c, dir), "desktop.ini")
}

pub fn ensure_rootfs_layout(config: &WxeConfig) -> bool {
    ensure_layout_for_drive(config, &config.drive_c)
}

pub(crate) fn ensure_layout_for_drive(config: &WxeConfig, drive: &str) -> bool {
    let mut ok = true;
    for dir in [
        config.root.as_str(),
        config.drive_c.as_str(),
        config.cache.as_str(),
        config.db.as_str(),
    ] {
        if !ensure_dir(dir) {
            ok = false;
        }
    }
    for dir in [
        join(&config.drive_c, "Windows"),
        join(&config.drive_c, "Windows/Fonts"),
        join(&config.drive_c, "Windows/WXEIcons"),
        join(&config.drive_c, "Windows/System32"),
        join(&config.drive_c, "Windows/SysWOW64"),
        join(&config.drive_c, "Windows/Installer"),
        join(&config.drive_c, "Windows/Temp"),
        join(&config.drive_c, "Users"),
        join(&config.drive_c, "Users/Default"),
        join(&config.drive_c, "Users/Default/AppData"),
        join(&config.drive_c, "Users/Default/AppData/Roaming"),
        join(&config.drive_c, "Users/Default/AppData/Roaming/Microsoft"),
        join(&config.drive_c, "Users/Default/AppData/Roaming/Microsoft/Windows"),
        join(&config.drive_c, "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu"),
        join(&config.drive_c, "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu/Programs"),
        join(&config.drive_c, "Users/Default/AppData/Local"),
        join(&config.drive_c, "Users/Default/AppData/Local/Temp"),
        join(&config.drive_c, "Users/Default/AppData/LocalLow"),
        join(&config.drive_c, "ProgramData"),
        join(&config.drive_c, "ProgramData/Microsoft"),
        join(&config.drive_c, "ProgramData/Microsoft/Windows"),
        join(&config.drive_c, "ProgramData/Microsoft/Windows/Start Menu"),
        join(&config.drive_c, "ProgramData/Microsoft/Windows/Start Menu/Programs"),
        join(&config.drive_c, "Users/Public"),
        join(&config.drive_c, "Users/Public/Desktop"),
        join(&config.drive_c, "Users/Public/Documents"),
        join(&config.drive_c, "Users/Default/Desktop"),
        join(&config.drive_c, "Users/Default/Documents"),
        join(&config.drive_c, "Windows/System32/WinMetadata"),
        join(&config.drive_c, "Windows/SysWOW64/WinMetadata"),
        join(&config.drive_c, "Windows/System32/WindowsPowerShell"),
        join(&config.drive_c, "Windows/System32/WindowsPowerShell/v1.0"),
        join(&config.drive_c, "Windows/SysWOW64/WindowsPowerShell"),
        join(&config.drive_c, "Windows/SysWOW64/WindowsPowerShell/v1.0"),
        join(&config.drive_c, "Windows/System32/drivers"),
        join(&config.drive_c, "Windows/System32/drivers/etc"),
        join(&config.drive_c, "Program Files"),
        join(&config.drive_c, "Program Files/Common Files"),
        join(&config.drive_c, "Program Files (x86)"),
        join(&config.drive_c, "Program Files (x86)/Common Files"),
    ] {
        if !ensure_dir(&dir) {
            ok = false;
        }
    }

    // Programs open these keys of the network without creating them.
    for service in ["KTcpip", "KTcpip6", "KDnscache"] {
        ok &= crate::registry_store::create(&config.drive_c, &alloc::format!("{}/{service}/KParameters", crate::msi::service::PATH));
    }

    for dir in PROFILE_FOLDERS {
        ok &= ensure_dir(&join(&config.drive_c, dir));
    }

    // Make the installed native fonts available inside the Windows file
    // namespace. Images without these optional fonts can still run WXE.
    for (native_font, name) in FONTS {
        let guest_font = join(&config.drive_c, name);
        if path_exists(native_font) && !path_exists(&guest_font) {
            ok &= fs::read_to_vec(native_font)
                .is_ok_and(|bytes| fs::write_bytes(&guest_font, &bytes).is_ok());
        }
    }

    // Icons for files whose program brings none, see win32/file_info.c.
    for icon in fs::read_dir(ICONS).into_iter().flatten().filter(|e| e.name.ends_with(".ico")) {
        let copy = join(&config.drive_c, &alloc::format!("Windows/WXEIcons/{}", icon.name));
        if !path_exists(&copy) {
            ok &= fs::read_to_vec(&alloc::format!("{ICONS}/{}", icon.name))
                .is_ok_and(|bytes| fs::write_bytes(&copy, &bytes).is_ok());
        }
    }

    for dir in MENU_FOLDERS {
        let file = desktop_ini(config, dir);
        if !path_exists(&file) {
            ok &= fs::write_bytes(&file, b"[.ShellClassInfo]\r\n").is_ok();
        }
    }

    // Name resolvers read this file and watch it for changes.
    let hosts = join(&config.drive_c, "Windows/System32/drivers/etc/hosts");
    if !path_exists(&hosts) {
        ok &= fs::write_bytes(&hosts, b"# Static host names, one address and its names per line\r\n").is_ok();
    }

    let manifest = join(&config.db, "dll-manifest");
    if fs::write_bytes(&manifest, DLL_MANIFEST.as_bytes()).is_err() {
        ok = false;
    }

    if fs::write_bytes(&ui_routes_path(config), UI_ROUTES.as_bytes()).is_err() {
        ok = false;
    }
    if fs::write_bytes(&anyui_bindings_path(config), ANYUI_BINDINGS.as_bytes()).is_err() {
        ok = false;
    }
    let nt_services = alloc::format!("profile={}\n{}", config.nt_profile, NT_SERVICES);
    if fs::write_bytes(&nt_services_path(config), nt_services.as_bytes()).is_err() {
        ok = false;
    }

    let drive_map = alloc::format!(
        "C={}\nZ={}\n",
        drive,
        if config.drive_z.is_empty() {
            "<disabled>"
        } else {
            config.drive_z.as_str()
        }
    );
    if fs::write_bytes(&join(&config.db, "drive-map"), drive_map.as_bytes()).is_err() {
        ok = false;
    }

    if !install_wxe_dlls(config) {
        ok = false;
    }

    if !install_contrib_cmd(config) {
        ok = false;
    }

    // Only publish the new runtime version after every generated DLL succeeded.
    ok && fs::write_bytes(&dll_routes_path(config), DLL_ROUTES.as_bytes()).is_ok()
}

pub fn path_exists(path: &str) -> bool {
    fs::stat(path, &mut [0u32; 7]) == 0
}

pub fn installed_dll_path(config: &WxeConfig, name: &str) -> String {
    join(&config.system32(), name)
}

pub fn expected_dlls() -> &'static [&'static str] {
    BASE_DLLS
}

static MSI_SERVICE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/wxeinst.exe"));
static SERVICES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/services.exe"));
static NATIVE_IMAGES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/nativeimages.exe"));
static MANAGED_HOST: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/wxemanaged.exe"));
/// The part of .NET Framework that Windows itself provides.
static MSCOREE: [(&str, &[u8]); 2] = [
    ("Windows/System32/mscoree.dll", include_bytes!(concat!(env!("OUT_DIR"), "/mscoree64.dll"))),
    ("Windows/SysWOW64/mscoree.dll", include_bytes!(concat!(env!("OUT_DIR"), "/mscoree32.dll"))),
];
/// System programs for each width.
static PROGRAMS: [(&str, &[u8]); 9] = [
    ("Windows/explorer.exe", include_bytes!(concat!(env!("OUT_DIR"), "/explorer64.exe"))),
    ("Windows/SysWOW64/explorer.exe", include_bytes!(concat!(env!("OUT_DIR"), "/explorer32.exe"))),
    ("Windows/System32/appxdeploy.exe", include_bytes!(concat!(env!("OUT_DIR"), "/appxdeploy.exe"))),
    ("Windows/System32/regsvr32.exe", include_bytes!(concat!(env!("OUT_DIR"), "/regsvr3264.exe"))),
    ("Windows/SysWOW64/regsvr32.exe", include_bytes!(concat!(env!("OUT_DIR"), "/regsvr3232.exe"))),
    // 32-bit setups find the same program through their own system directory.
    ("Windows/System32/WindowsPowerShell/v1.0/powershell.exe", include_bytes!(concat!(env!("OUT_DIR"), "/powershell.exe"))),
    ("Windows/SysWOW64/WindowsPowerShell/v1.0/powershell.exe", include_bytes!(concat!(env!("OUT_DIR"), "/powershell.exe"))),
    ("Windows/System32/msiexec.exe", include_bytes!(concat!(env!("OUT_DIR"), "/msiexec64.exe"))),
    ("Windows/SysWOW64/msiexec.exe", include_bytes!(concat!(env!("OUT_DIR"), "/msiexec32.exe"))),
];
/// The command processor. A copy of the Windows one that the user has placed
/// there stays.
static COMMAND: [(&str, &[u8]); 2] = [
    ("Windows/System32/cmd.exe", include_bytes!(concat!(env!("OUT_DIR"), "/cmd64.exe"))),
    ("Windows/SysWOW64/cmd.exe", include_bytes!(concat!(env!("OUT_DIR"), "/cmd32.exe"))),
];
/// Whether a cmd.exe comes from WXE. It names itself in its answer to "ver".
pub(crate) fn own_command(image: &[u8]) -> bool {
    let mark: alloc::vec::Vec<u8> = "WXE command processor".encode_utf16().flat_map(u16::to_le_bytes).collect();
    image.windows(mark.len()).any(|part| part == mark)
}
/// Type descriptions of the Windows Runtime classes that WXE has.
static METADATA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/Windows.Networking.winmd"));
const METADATA_PATHS: [&str; 2] = [
    "Windows/System32/WinMetadata/Windows.Networking.winmd",
    "Windows/SysWOW64/WinMetadata/Windows.Networking.winmd",
];
static DISM: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/dism.exe"));
/// 32-bit setups find the same program through their own system directory.
const AOS_PATHS: [&str; 2] = ["Windows/System32/aos.exe", "Windows/SysWOW64/aos.exe"];
static AOS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/aos.exe"));
const DISM_PATHS: [&str; 2] = ["Windows/System32/dism.exe", "Windows/SysWOW64/dism.exe"];
static SCHTASKS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/schtasks.exe"));
static LOCALE_DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/locale.dll"));
static ATL_DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/atl.dll"));
static MSI_DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/msi.dll"));
static WXEGDI: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/wxegdi.dll"));
static WXE32: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/wxe32.dll"));
// PE32 resolves kernel32, DirectX exports to the shared runtime. File-based version
// queries through GetSystemDirectoryW must see that same image.
const PE32_RUNTIME_PATHS: [&str; 7] = [
    "Windows/SysWOW64/wxe32.dll",
    "Windows/SysWOW64/kernel32.dll",
    "Windows/SysWOW64/d3d9.dll",
    "Windows/SysWOW64/ddraw.dll",
    "Windows/SysWOW64/dsound.dll",
    "Windows/SysWOW64/dinput8.dll",
    // Setup programs look for the file before they load it.
    "Windows/SysWOW64/psapi.dll",
];

/// The VC redistributable can replace the unversioned compatibility image.
/// Compare with the exact generated bytes before transferring ownership.
pub(crate) fn generated_runtime(name: &str) -> bool {
    name.eq_ignore_ascii_case("Windows/System32/vcruntime140.dll")
}

pub(crate) fn redistributable_fallback(name: &str, data: &[u8]) -> Option<alloc::vec::Vec<u8>> {
    if !generated_runtime(name) {
        return None;
    }
    let pe = crate::pe::inspect(data).ok()?;
    if !pe.is_dll || pe.machine != 0x8664 || pe.optional_magic != 0x20b || pe.import_rva == 0 {
        return None;
    }
    let dll = "vcruntime140.dll";
    let index = BASE_DLLS.iter().position(|s| *s == dll)?;
    let seed = 1 + (crate::cmdroutes::cmd_dlls().count() + index) as u32;
    Some(crate::wxedll::build_profile_dll(dll, &[DLL_ROUTES, UI_ROUTES], seed))
}

pub fn install_wxe_dlls(config: &WxeConfig) -> bool {
    let mut ok = true;
    for path in PE32_RUNTIME_PATHS {
        ok &= fs::write_bytes(&join(&config.drive_c, path), WXE32).is_ok();
    }
    ok &= fs::write_bytes(&join(&config.system32(), "wxeinst.exe"), MSI_SERVICE).is_ok();
    ok &= fs::write_bytes(&join(&config.system32(), "services.exe"), SERVICES).is_ok();
    ok &= fs::write_bytes(&join(&config.system32(), "nativeimages.exe"), NATIVE_IMAGES).is_ok();
    ok &= fs::write_bytes(&join(&config.system32(), "wxemanaged.exe"), MANAGED_HOST).is_ok();
    ok &= fs::write_bytes(&join(&config.system32(), "schtasks.exe"), SCHTASKS).is_ok();
    for (path, image) in MSCOREE.into_iter().chain(PROGRAMS) {
        ok &= fs::write_bytes(&join(&config.drive_c, path), image).is_ok();
    }
    for (path, image) in COMMAND {
        let target = join(&config.drive_c, path);
        if fs::read_to_vec(&target).map_or(true, |old| own_command(&old)) {
            ok &= fs::write_bytes(&target, image).is_ok();
        }
    }
    for path in METADATA_PATHS {
        ok &= fs::write_bytes(&join(&config.drive_c, path), METADATA).is_ok();
    }
    for path in DISM_PATHS {
        ok &= fs::write_bytes(&join(&config.drive_c, path), DISM).is_ok();
    }
    for path in AOS_PATHS {
        ok &= fs::write_bytes(&join(&config.drive_c, path), AOS).is_ok();
    }
    let mut seed = 1u32;

    // DLLs cmd.exe imports from: each export carries real implementation code
    // (or a `stub:one`) per the cmd route table; unrouted imports fall back to
    // the loader's logged 0-stub.
    let cmd_routes = crate::cmdroutes::build_cmd_routes();
    for dll in crate::cmdroutes::cmd_dlls() {
        // The cmd import list is only a subset of the native services.
        // Prefer the canonical NT and API-set routes over cmd-specific entries.
        let image = if dll.eq_ignore_ascii_case("ntdll.dll") || dll.starts_with("api-ms-win-") {
            crate::wxedll::build_profile_dll(dll, &[DLL_ROUTES, &cmd_routes], seed)
        } else {
            crate::wxedll::build_profile_dll(dll, &[&cmd_routes], seed)
        };
        seed += 1;
        if fs::write_bytes(&installed_dll_path(config, dll), &image).is_err() {
            ok = false;
        }
    }

    // Common Win32/CRT DLLs for non-cmd binaries.
    for dll in BASE_DLLS {
        if let Some(image) = xinput_image(dll) {
            let path = installed_dll_path(config, dll);
            ok &= match xinput_ready(&path, image) {
                Some(true) => true,
                Some(false) => fs::write_bytes(&path, image).is_ok(),
                None => false,
            };
            seed += 1;
            continue;
        }
        // Refreshing WXE must not undo a VC redistributable transaction.
        // Generated forwarders have no import table. Preserve a replacement
        // image with actual imports when rebuilding the route manifest.
        if *dll == "vcruntime140.dll" {
            let path = installed_dll_path(config, dll);
            if let Some(data) = crate::msi::transaction::read(&path, 4 * 1024 * 1024) {
                if redistributable_fallback("Windows/System32/vcruntime140.dll", &data).is_some() {
                    seed += 1;
                    continue;
                }
            }
        }
        let image = if *dll == "wxegdi.dll" {
            WXEGDI.to_vec()
        } else if *dll == "api-ms-win-crt-locale-l1-1-0.dll" {
            LOCALE_DLL.to_vec()
        } else if *dll == "secur32.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/secur32.dll")).to_vec()
        } else if *dll == "atl.dll" {
            ATL_DLL.to_vec()
        } else if *dll == "oleaut32.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/oleaut32.dll")).to_vec()
        } else if *dll == "winmm.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/winmm.dll")).to_vec()
        } else if *dll == "wldap32.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/wldap32.dll")).to_vec()
        } else if *dll == "cabinet.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/cabinet.dll")).to_vec()
        } else if *dll == "activeds.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/activeds.dll")).to_vec()
        } else if *dll == "wsock32.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/wsock32.dll")).to_vec()
        } else if *dll == "ws2_32.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/ws2_32.dll")).to_vec()
        } else if *dll == "msi.dll" {
            MSI_DLL.to_vec()
        } else {
            crate::wxedll::build_profile_dll(dll, &[DLL_ROUTES, UI_ROUTES], seed)
        };
        seed += 1;
        if fs::write_bytes(&installed_dll_path(config, dll), &image).is_err() {
            ok = false;
        }
    }
    ok && crate::msi::service::seed(&config.drive_c)
        && crate::clr_registry::seed(&config.drive_c)
        && crate::directx_registry::seed(&config.drive_c)
        && crate::system_folders::seed(&config.drive_c)
        && crate::environment::seed(&config.drive_c)
        && crate::typelib_registry::seed(&config.drive_c)
        && crate::time_zones::seed(&config.drive_c)
        && crate::keyboard_layouts::seed(&config.drive_c)
}

/// Copy `contrib/cmd.exe` into System32 so `wxe shell` (COMSPEC) can launch it.
/// Absent contrib is not an error — the rootfs is still valid without cmd.exe.
fn install_contrib_cmd(config: &WxeConfig) -> bool {
    let src = join(&config.root, "contrib/cmd.exe");
    if !path_exists(&src) {
        return true;
    }
    let dst = join(&config.system32(), "cmd.exe");
    match fs::read_to_vec(&src) {
        Ok(data) => fs::write_bytes(&dst, &data).is_ok(),
        Err(_) => false,
    }
}

pub fn dll_routes_path(config: &WxeConfig) -> String {
    join(&config.db, "dll-routes")
}

pub fn ui_routes_path(config: &WxeConfig) -> String {
    join(&config.db, "ui-routes")
}

pub fn anyui_bindings_path(config: &WxeConfig) -> String {
    join(&config.db, "anyui-bindings")
}

pub fn nt_services_path(config: &WxeConfig) -> String {
    join(&config.db, "nt-services")
}

pub fn dll_route_count() -> usize {
    route_count(DLL_ROUTES)
}

pub fn ui_route_count() -> usize {
    route_count(UI_ROUTES)
}

pub fn anyui_binding_count() -> usize {
    route_count(ANYUI_BINDINGS)
}

pub fn nt_service_count() -> usize {
    route_count(NT_SERVICES)
}

pub(crate) fn ensure_dir(path: &str) -> bool {
    path_exists(path) || fs::mkdir(path) == 0 || path_exists(path)
}

fn route_count(manifest: &str) -> usize {
    manifest
        .lines()
        .filter(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty() && !trimmed.starts_with('#')
        })
        .count()
}

pub(crate) fn join(base: &str, rel: &str) -> String {
    if base.ends_with('/') {
        alloc::format!("{}{}", base, rel)
    } else {
        alloc::format!("{}/{}", base, rel)
    }
}
