//! An unresolved static library fails process initialization. Keep a real
//! waitable child, but never enter TLS callbacks, DllMain or the program.
use super::pe32;

pub(super) extern "C" fn missing_library() {
    super::super::enable_irqs_before_user_entry();
    crate::task::scheduler::stop_retired_user_thread();
    crate::syscall::windows::nt_terminate_process(0, 0xc000_0135);
}

/// Windows libraries missing from the compatibility layer keep their existing
/// import fallback. The PE32 runtime itself supplies vcruntime140 on x86.
/// Names are normalized before this test. Never use this for a missing export.
pub(super) fn system(name: &str) -> bool {
    (pe32::system(name) && name != "vcruntime140.dll")
        || name.starts_with("api-ms-")
        || name.starts_with("ext-ms-")
        || matches!(
            name,
            // Optional providers in libwxecore.
            "d3d12.dll" | "d3d12core.dll" | "d3dcompiler_47.dll" | "opengl32.dll" | "vulkan-1.dll"
                | "wxe-d3d11.dll" | "wxe-d3d9.dll" | "wxe-dxgi.dll" | "wxe-vulkan-card.dll"
                | "wxe-vulkan.dll" | "wxe_gallium_wgl.dll"
                // Additional Windows components outside the PE32 runtime.
                | "atl.dll" | "conpty.dll" | "credui.dll" | "cryptbase.dll" | "cryptnet.dll"
                | "cryptui.dll" | "d2d1.dll" | "d3d10_1.dll" | "davclnt.dll" | "dcomp.dll"
                | "devobj.dll" | "dhcpcsvc.dll" | "dnsapi.dll" | "drvstore.dll" | "fontsub.dll"
                | "hid.dll" | "hlink.dll" | "httpapi.dll" | "imagehlp.dll" | "ktmw32.dll"
                | "mfsensorgroup.dll" | "mlang.dll" | "msasn1.dll" | "mscms.dll" | "msftedit.dll"
                | "mswsock.dll" | "ninput.dll" | "ntdsapi.dll" | "odbc32.dll" | "riched20.dll"
                | "srpapi.dll" | "t2embed.dll" | "usp10.dll" | "virtdisk.dll" | "wevtapi.dll"
                | "win32u.dll" | "wldap32.dll" | "wldp.dll" | "wscapi.dll" | "wxegdi.dll"
        )
}
