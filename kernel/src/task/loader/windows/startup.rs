//! An unresolved static library fails process initialization. Keep a real
//! waitable child, but never enter TLS callbacks, DllMain or the program.
use super::pe32;

pub(super) extern "C" fn missing_library() {
    super::super::enable_irqs_before_user_entry();
    crate::task::scheduler::stop_retired_user_thread();
    crate::syscall::windows::missing_library_exit();
}

/// Windows libraries missing from the compatibility layer keep their existing
/// import fallback. The PE32 runtime itself supplies vcruntime140 on x86.
/// Names are normalized before this test. Never use this for a missing export.
pub(super) fn system(name: &str) -> bool {
    (pe32::system(name) && name != "vcruntime140.dll")
        || name.starts_with("api-ms-")
        || name.starts_with("ext-ms-")
        || NOT_IN_ANYOS.contains(&name)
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

/// Libraries of Windows that anyOS does not have. Programs import them for
/// functions that they often never call, so they start without them. Libraries
/// that a program has to bring itself, such as msvcp140.dll, do not belong here.
const NOT_IN_ANYOS: &[&str] = &[
    "aclui.dll", "adsldpc.dll", "apphelp.dll", "appxpackaging.dll", "audioses.dll", "authz.dll",
    "bluetoothapis.dll", "bthprops.cpl.dll", "certcli.dll", "clfsw32.dll", "clusapi.dll", "comsvcs.dll",
    "coremessaging.dll", "credssp.dll", "cryptdll.dll", "cryptsp.dll", "cryptxml.dll", "cscapi.dll",
    "d3d10.dll", "d3d10_1core.dll", "d3d10core.dll", "d3d10warp.dll", "d3d11on12.dll", "d3d8.dll",
    "dbgcore.dll", "dbgeng.dll", "dbgmodel.dll", "dciman32.dll", "devmgr.dll", "devrtl.dll", "dfscli.dll",
    "dhcpcsvc6.dll", "dhcpsapi.dll", "dinput.dll", "directml.dll", "dplayx.dll", "drt.dll", "drtprov.dll",
    "dsprop.dll", "dsrole.dll", "dssec.dll", "dsuiext.dll", "dxcore.dll", "dxva2.dll", "eappcfg.dll",
    "eappprxy.dll", "efsutil.dll", "elscore.dll", "esent.dll", "evr.dll", "faultrep.dll", "fltlib.dll",
    "fwpuclnt.dll", "fxsutility.dll", "glu32.dll", "gpapi.dll", "gpedit.dll", "hrtfapo.dll", "icm32.dll",
    "icmp.dll", "icu.dll", "icuin.dll", "icuuc.dll", "iscsidsc.dll", "ksuser.dll", "linkinfo.dll",
    "loadperf.dll", "logoncli.dll", "mapi32.dll", "mf.dll", "mfcaptureengine.dll", "mfcore.dll",
    "mgmtapi.dll", "mi.dll", "mmdevapi.dll", "mprapi.dll", "mqrt.dll", "mscoree.dll", "msdrm.dll",
    "mshtml.dll", "mssign32.dll", "mstask.dll", "msvcp60.dll", "msvcp_win.dll", "msvfw32.dll", "mtxdm.dll",
    "nddeapi.dll", "ndfapi.dll", "netutils.dll", "nlaapi.dll", "ntdsbcli.dll", "ntmarta.dll", "odbccp32.dll",
    "olecli32.dll", "olepro32.dll", "olesvr32.dll", "opcservices.dll", "p2p.dll", "p2pgraph.dll",
    "prntvpt.dll", "profapi.dll", "quartz.dll", "qwave.dll", "rasdlg.dll", "resutils.dll", "rpcns4.dll",
    "rtm.dll", "rtutils.dll", "rtworkq.dll", "samcli.dll", "samlib.dll", "sas.dll", "schannel.dll",
    "schedcli.dll", "security.dll", "sfc_os.dll", "shdocvw.dll", "slcext.dll", "slwga.dll", "snmpapi.dll",
    "spoolss.dll", "srvcli.dll", "sspicli.dll", "sti.dll", "tapi32.dll", "tbs.dll", "tdh.dll", "traffic.dll",
    "twinapi.appcore.dll", "twinapi.dll", "txfw32.dll", "uiribbon.dll", "vdmdbg.dll", "verifier.dll",
    "vssapi.dll", "wcmapi.dll", "webauthn.dll", "websocket.dll", "wecapi.dll", "wimgapi.dll", "winbio.dll",
    "winbrand.dll", "windows.storage.dll", "winfax.dll", "winhvemulation.dll", "winhvplatform.dll",
    "winnsi.dll", "winsatapi.dll", "winsta.dll", "winusb.dll", "wkscli.dll", "wlanapi.dll", "wlanui.dll",
    "wmi.dll", "wmiclnt.dll", "wmvcore.dll", "wofutil.dll", "wsdapi.dll", "wsmsvc.dll", "wsnmp32.dll",
    "xaudio2_8.dll", "xaudio2_9.dll", "xolehlp.dll", "xpsprint.dll",
];
