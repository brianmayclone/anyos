//! Native PE32 loader for x86-64 compatibility mode. All user pointers, including
//! the IAT, TEB and TLS vector, are 32-bit. The runtime lives below the low mmap
//! arena and uses the ordinary WXE service interface.
use super::*;
use crate::syscall::windows::{register_module, ThreadModule};
use crate::syscall::windows::{register_process, WxeProcessInit, WxeProcessModuleInit};
use alloc::collections::BTreeMap;

#[path = "pe32_modules.rs"]
mod modules;

pub(super) const TEB: u64 = 0x6e00_0000;
const RUNTIME: u64 = 0x6100_0000;
const RUNTIME_PATH: &str = "/System/var/wxe/drive_c/Windows/SysWOW64/wxe32.dll";
const TLS: u64 = TEB + 0x10_0000;
/// The environment lies between the process block and the TLS templates.
const VARIABLES: u64 = TEB + 0x4_0000;
const MISSING: usize = 0x10000;
const MAX_MISSING: usize = 4096;
const LABELS: usize = MISSING + 8 * MAX_MISSING;
const LABEL_SIZE: usize = 7; // "#65535" and its terminator
const BLOCK: usize = LABELS + LABEL_SIZE * MAX_MISSING;
const _: () = assert!(TEB + BLOCK as u64 <= VARIABLES && VARIABLES + variables::LIMIT as u64 <= TLS);
const BAD: &str = "wxe: invalid PE32 directory";
const BAD_TLS: &str = "wxe: invalid PE32 TLS";
const INVALID_ENTRY: &str = "wxe: PE32 entry must be executable";

fn allocate(pd: PhysAddr, base: u64, pages: u64) -> Result<u32, &'static str> {
    super::reserve_image(pd, base, pages)?;
    virtual_mem::map_pages_range_in_pd(
        pd,
        VirtAddr::new(base),
        pages,
        PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag(),
        true,
    )
}

fn offset(data: &[u8], info: &PeImageInfo, rva: u32, len: usize) -> Result<usize, &'static str> {
    rva_to_file_offset(data, info, rva, len).ok_or(BAD)
}

/// How many places 64 KiB apart a moved program can get. A setup program of some
/// hundred megabytes maps its own file again, which needs one large gap. So a
/// large image moves within 16 MiB, as every program does on Windows.
fn places(info: &PeImageInfo) -> u32 {
    if info.size_of_image as u64 > 64 << 20 { 256 } else { 2048 }
}

/// Only programs with the DYNAMIC_BASE flag may be moved. Others can contain
/// addresses that their relocations do not list, as code of a launcher that was
/// added later. A program also moves when its address is not free in WXE.
fn keeps_base(info: &PeImageInfo) -> bool {
    let end = info.image_base + info.size_of_image as u64;
    !info.dynamic_base
        && (end <= crate::memory::user_vmap::DLIB_REGION_START
            || info.image_base >= PROGRAM_LOAD_ADDR && end <= RUNTIME)
}

fn rebase_at(data: &mut [u8], info: &mut PeImageInfo, base: u64) -> Result<(), &'static str> {
    // WXE starts in a fresh page directory without a low identity map.
    // inspect_pe already enforces a 64 KiB null guard and image alignment.
    // A non-relocatable main EXE may occupy the remaining low interval,
    // keeping the shared DLIB area and the existing DLL policy intact.
    if info.is_dll && info.position_independent {
        // A library that says it can move and has no fixups, for example one
        // that only holds resources or text of other API sets.
        info.image_base = base;
        return Ok(());
    }
    let can_move = info.reloc_rva != 0 && info.reloc_size != 0;
    if !can_move {
        let end = info.image_base + info.size_of_image as u64;
        let low_exe = !info.is_dll && end <= crate::memory::user_vmap::DLIB_REGION_START;
        if (!low_exe && info.image_base < PROGRAM_LOAD_ADDR) || end > RUNTIME {
            return Err("wxe: PE32 preferred base unavailable and no relocations");
        }
        return Ok(());
    }

    let size = info.reloc_size as usize;
    let dir = offset(data, info, info.reloc_rva, size)?;
    let header_end = (info.size_of_headers as usize)
        .max(info.sections_offset + info.section_count as usize * 40);
    reloc::apply_image(
        data,
        dir..dir + size,
        base.wrapping_sub(info.image_base),
        info.size_of_image,
        true,
        |bytes, rva, len| {
            rva_to_file_offset(bytes, info, rva, len).filter(|&off| off >= header_end)
        },
    )?;
    info.image_base = base;
    Ok(())
}

fn word(block: &mut [u8], offset: usize, value: u64) {
    block[offset..offset + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

// Read the generated runtime's named exports once per launch: functions and the
// variables of the old C runtime.
fn exports(data: &[u8], info: &PeImageInfo) -> Result<BTreeMap<String, u32>, &'static str> {
    let dir = offset(data, info, info.export_rva, 40)?;
    let count = read_u32(data, dir + 20)? as usize;
    let names = read_u32(data, dir + 24)? as usize;
    if count > MAX_EXPORTS_PER_DLL || names > MAX_EXPORTS_PER_DLL {
        return Err(BAD);
    }
    let functions = offset(data, info, read_u32(data, dir + 28)?, 4 * count)?;
    let labels = offset(data, info, read_u32(data, dir + 32)?, 4 * names)?;
    let ordinals = offset(data, info, read_u32(data, dir + 36)?, 2 * names)?;
    let mut result = BTreeMap::new();
    for i in 0..names {
        let index = read_u16(data, ordinals + 2 * i)? as usize;
        if index >= count {
            return Err(BAD);
        }
        let rva = read_u32(data, functions + 4 * index)?;
        if !tls::section_contains(data, info, rva, 1, IMAGE_SCN_MEM_EXECUTE)
            && !tls::section_contains(data, info, rva, 4, IMAGE_SCN_MEM_WRITE)
        {
            return Err(BAD);
        }
        let name = read_cstr_rva(data, info, read_u32(data, labels + 4 * i)?, MAX_SYMBOL_BYTES)?;
        if name == "Wxe32Missing"
            && !tls::section_contains(
                data,
                info,
                rva,
                5 * MAX_MISSING as u32,
                IMAGE_SCN_MEM_EXECUTE,
            )
        {
            return Err(BAD);
        }
        result.insert(name, (info.image_base + rva as u64) as u32);
    }
    Ok(result)
}

/// Name behind an ordinal of oleaut32.dll. The file also defines the PE32+ DLL.
fn automation_name(ordinal: u32) -> Option<&'static str> {
    include_str!("../../../../../libs/libwxecore/oleaut32.def").lines().find_map(|line| {
        let (name, number) = line.split_once('@')?;
        (number.trim().parse() == Ok(ordinal)).then(|| name.split('=').next().unwrap_or(name).trim())
    })
}

pub(super) fn system(dll: &str) -> bool {
    matches!(
        dll,
        "kernel32.dll"
            | "kernelbase.dll"
            | "ntdll.dll"
            | "ucrtbase.dll"
            | "msvcrt.dll"
            | "vcruntime140.dll"
            | "shell32.dll"
            | "shfolder.dll"
            | "kbdus.dll"
            | "kbdgr.dll"
            | "kbdsg.dll"
            | "kbdfr.dll"
            | "kbdpl1.dll"
            | "kbdsp.dll"
            | "d3d9.dll"
            | "ddraw.dll"
            | "dsound.dll"
            | "dinput8.dll"
            | "d3d11.dll"
            | "dxgi.dll"
            | "cfgmgr32.dll"
            | "newdev.dll"
            | "sfc.dll"
            | "propsys.dll"
            | "avifil32.dll"
            | "avicap32.dll"
            | "mfplat.dll"
            | "mfreadwrite.dll"
            | "mfplay.dll"
            | "oledlg.dll"
            | "avrt.dll"
            | "powrprof.dll"
            | "sppc.dll"
            | "slc.dll"
            | "osppc.dll"
            | "userenv.dll"
            | "shlwapi.dll"
            | "shcore.dll"
            | "api-ms-win-shcore-scaling-l1-1-1.dll"
            | "advapi32.dll"
            | "advpack.dll"
            | "api-ms-win-security-systemfunctions-l1-1-0.dll"
            | "atlthunk.dll"
            | "dpnhpast.dll"
            | "ole32.dll"
            | "oleaut32.dll"
            | "oleacc.dll"
            | "combase.dll"
            | "wintypes.dll"
            | "bcrypt.dll"
            | "ncrypt.dll"
            | "bcryptprimitives.dll"
            | "msdelta.dll"
            | "rstrtmgr.dll"
            | "wtsapi32.dll"
            | "wer.dll"
            | "msdmo.dll"
            | "crypt32.dll"
            | "wintrust.dll"
            | "setupapi.dll"
            | "netapi32.dll"
            | "activeds.dll"
            | "cabinet.dll"
            | "msi.dll"
            | "gdi32.dll"
            | "gdiplus.dll"
            | "msimg32.dll"
            | "comdlg32.dll"
            | "comctl32.dll"
            | "version.dll"
            | "lz32.dll"
            | "winmm.dll"
            | "winspool.drv"
            | "mpr.dll"
            | "sensapi.dll"
            | "winscard.dll"
            | "dwrite.dll"
            | "dwmapi.dll"
            | "msctf.dll"
            | "uxtheme.dll"
            | "windowscodecs.dll"
            | "rasapi32.dll"
            | "uiautomationcore.dll"
            | "msacm32.dll"
            | "xinput1_1.dll"
            | "xinput1_2.dll"
            | "xinput1_3.dll"
            | "xinput1_4.dll"
            | "xinput9_1_0.dll"
            | "pdh.dll"
            | "psapi.dll"
            | "dbghelp.dll"
            | "wsock32.dll"
            | "imm32.dll"
            | "secur32.dll"
            | "winhttp.dll"
            | "iphlpapi.dll"
            | "webservices.dll"
            | "xmllite.dll"
            | "urlmon.dll"
            | "wininet.dll"
            | "normaliz.dll"
            | "rpcrt4.dll"
            | "ws2_32.dll"
            | "user32.dll"
    ) || dll.starts_with("api-ms-win-core-")
        || dll.starts_with("api-ms-win-appmodel-runtime-")
        || dll.starts_with("api-ms-win-crt-")
}

/// Libraries a setup program installs or a program brings along. Their file
/// wins, the runtime only stands in where there is none.
fn installable(dll: &str) -> bool {
    matches!(dll, "vcruntime140.dll" | "dbghelp.dll")
}

fn link(
    pd: PhysAddr,
    data: &[u8],
    info: &PeImageInfo,
    mut block: Option<&mut Vec<u8>>,
    exports: &BTreeMap<String, u32>,
    modules: &[modules::Module],
    // Application DLLs already initialized in the running process.
    loaded: &[(String, u64)],
    missing: &mut usize,
) -> Result<(), &'static str> {
    if info.import_rva == 0 && info.import_size == 0 {
        return Ok(());
    }
    let table = offset(data, info, info.import_rva, info.import_size as usize)?;
    for i in 0..(info.import_size as usize / 20).min(MAX_IMPORT_DESCRIPTORS) {
        let d = table + 20 * i;
        let original = read_u32(data, d)?;
        let name = read_u32(data, d + 12)?;
        let iat = read_u32(data, d + 16)?;
        if original == 0 && name == 0 && iat == 0 {
            return Ok(());
        }
        let dll = read_cstr_rva(data, info, name, 256)?.to_ascii_lowercase();
        let local = modules.iter().find(|m| m.name == dll);
        // An application module of a system name was selected explicitly.
        let core = local.is_none()
            && system(&dll)
            && !(installable(&dll) && loaded.iter().any(|(name, _)| *name == dll));
        let mapped = if core || local.is_some() {
            None
        } else {
            loaded.iter().find(|(name, _)| *name == dll).map(|(_, base)| *base)
        };
        let lookup = if original != 0 { original } else { iat };
        let mut terminated = false;
        for index in 0..MAX_IMPORTS_PER_DLL as u32 {
            let at = lookup.checked_add(4 * index).ok_or(BAD)?;
            let raw = read_u32(data, offset(data, info, at, 4)?)?;
            if raw == 0 {
                terminated = true;
                break;
            }
            let dest = iat.checked_add(4 * index).ok_or(BAD)?;
            if !tls::section_contains(data, info, dest, 4, 0) {
                return Err(BAD);
            }
            let mut symbol = 0;
            let resolved = if raw & (1 << 31) == 0 {
                let rva = raw.checked_add(2).ok_or(BAD)?;
                let text = read_cstr_rva(data, info, rva, MAX_SYMBOL_BYTES)?;
                symbol = info.image_base + rva as u64;
                exports
                    .get(&text)
                    .filter(|_| core && !text.starts_with("Wxe32"))
                    .copied()
                    .or_else(|| local.and_then(|m| m.resolve(Some(&text), 0)))
                    .or_else(|| {
                        crate::syscall::windows::resolve_user_export_by_name(mapped?, &text, 0)
                            .map(|a| a as u32)
                    })
            } else if let Some(module) = local {
                module.resolve(None, raw & 0x7fff_ffff)
            } else if let Some(base) = mapped {
                crate::syscall::windows::resolve_user_export_by_ordinal(base, raw as u16, 0)
                    .map(|a| a as u32)
            } else if dll == "comctl32.dll" {
                // Keep the dynamic imports in win32/runtime.c in sync.
                match raw & 0x7fff_ffff {
                    17 => exports.get("InitCommonControls"),
                    344 => exports.get("TaskDialog"),
                    345 => exports.get("TaskDialogIndirect"),
                    381 => exports.get("LoadIconWithScaleDown"),
                    _ => None,
                }
                .copied()
            } else if dll == "shell32.dll" && raw == 0x8000_00a5 {
                exports.get("SHCreateDirectory").copied()
            } else if dll == "shell32.dll" && raw == 0x8000_02a8 {
                exports.get("IsUserAnAdmin").copied()
            } else if dll == "shlwapi.dll" {
                // SHLWAPI Unicode wrappers have the same stdcall ABI as
                // their targets. Keep in sync with win32/runtime.c.
                match raw {
                    0x8000_000c => exports.get("SHCreateMemStream"),
                    0x8000_0026 => exports.get("CharLowerW"),
                    0x8000_002d => exports.get("CompareStringW"),
                    0x8000_0034 => exports.get("CreateFileW"),
                    0x8000_0042 => exports.get("FindResourceW"),
                    0x8000_0073 => exports.get("OutputDebugStringW"),
                    0x8000_0096 => exports.get("wvsprintfW"),
                    0x8000_00db => exports.get("QISearch"),
                    _ => None,
                }
                .copied()
            } else if dll == "oleaut32.dll" {
                match raw & 0x7fff_ffff {
                    291 => exports.get("LPSAFEARRAY_UserSize"),
                    292 => exports.get("LPSAFEARRAY_UserMarshal"),
                    293 => exports.get("LPSAFEARRAY_UserUnmarshal"),
                    294 => exports.get("LPSAFEARRAY_UserFree"),
                    n => automation_name(n).and_then(|name| exports.get(name)),
                }
                .copied()
            } else if dll == "msi.dll" {
                match raw & 0x7fff_ffff {
                    7 => exports.get("MsiCloseAllHandles"),
                    8 => exports.get("MsiCloseHandle"),
                    17 => exports.get("MsiCreateRecord"),
                    18 => exports.get("MsiDatabaseApplyTransformA"),
                    19 => exports.get("MsiDatabaseApplyTransformW"),
                    31 => exports.get("MsiDatabaseOpenViewA"),
                    32 => exports.get("MsiDatabaseOpenViewW"),
                    33 => exports.get("MsiDoActionA"),
                    34 => exports.get("MsiDoActionW"),
                    37 => exports.get("MsiEnumClientsW"),
                    39 => exports.get("MsiEnumComponentQualifiersW"),
                    44 => exports.get("MsiEnumProductsA"),
                    45 => exports.get("MsiEnumProductsW"),
                    46 => exports.get("MsiEvaluateConditionA"),
                    47 => exports.get("MsiEvaluateConditionW"),
                    48 => exports.get("MsiGetLastErrorRecord"),
                    49 => exports.get("MsiGetActiveDatabase"),
                    50 => exports.get("MsiGetComponentStateA"),
                    51 => exports.get("MsiGetComponentStateW"),
                    53 => exports.get("MsiGetFeatureCostA"),
                    57 => exports.get("MsiGetFeatureStateA"),
                    61 => exports.get("MsiGetFeatureValidStatesA"),
                    63 => exports.get("MsiGetLanguage"),
                    64 => exports.get("MsiGetMode"),
                    66 => exports.get("MsiGetProductCodeW"),
                    67 => exports.get("MsiGetProductInfoA"),
                    70 => exports.get("MsiGetProductInfoW"),
                    73 => exports.get("MsiGetPropertyA"),
                    74 => exports.get("MsiGetPropertyW"),
                    75 => exports.get("MsiGetSourcePathA"),
                    77 => exports.get("MsiGetSummaryInformationA"),
                    79 => exports.get("MsiGetTargetPathA"),
                    80 => exports.get("MsiGetTargetPathW"),
                    82 => exports.get("MsiGetUserInfoW"),
                    87 => exports.get("MsiInstallProductA"),
                    88 => exports.get("MsiInstallProductW"),
                    89 => exports.get("MsiLocateComponentA"),
                    90 => exports.get("MsiLocateComponentW"),
                    91 => exports.get("MsiOpenDatabaseA"),
                    92 => exports.get("MsiOpenDatabaseW"),
                    93 => exports.get("MsiOpenPackageA"),
                    94 => exports.get("MsiOpenPackageW"),
                    95 => exports.get("MsiOpenProductA"),
                    96 => exports.get("MsiOpenProductW"),
                    103 => exports.get("MsiProcessMessage"),
                    111 => exports.get("MsiQueryFeatureStateW"),
                    112 => exports.get("MsiQueryProductStateA"),
                    113 => exports.get("MsiQueryProductStateW"),
                    114 => exports.get("MsiRecordDataSize"),
                    115 => exports.get("MsiRecordGetFieldCount"),
                    116 => exports.get("MsiRecordGetInteger"),
                    117 => exports.get("MsiRecordGetStringA"),
                    118 => exports.get("MsiRecordGetStringW"),
                    119 => exports.get("MsiRecordIsNull"),
                    120 => exports.get("MsiRecordReadStream"),
                    121 => exports.get("MsiRecordSetInteger"),
                    122 => exports.get("MsiRecordSetStreamA"),
                    124 => exports.get("MsiRecordSetStringA"),
                    125 => exports.get("MsiRecordSetStringW"),
                    134 => exports.get("MsiSetComponentStateA"),
                    136 => exports.get("MsiSetExternalUIA"),
                    137 => exports.get("MsiSetExternalUIW"),
                    138 => exports.get("MsiSetFeatureStateA"),
                    140 => exports.get("MsiSetInstallLevel"),
                    141 => exports.get("MsiSetInternalUI"),
                    142 => exports.get("MsiVerifyDiskSpace"),
                    143 => exports.get("MsiSetMode"),
                    144 => exports.get("MsiSetPropertyA"),
                    145 => exports.get("MsiSetPropertyW"),
                    146 => exports.get("MsiSetTargetPathA"),
                    147 => exports.get("MsiSetTargetPathW"),
                    148 => exports.get("MsiSummaryInfoGetPropertyA"),
                    149 => exports.get("MsiSummaryInfoGetPropertyCount"),
                    155 => exports.get("MsiUseFeatureW"),
                    158 => exports.get("MsiViewClose"),
                    159 => exports.get("MsiViewExecute"),
                    160 => exports.get("MsiViewFetch"),
                    161 => exports.get("MsiViewGetErrorA"),
                    163 => exports.get("MsiViewModify"),
                    165 => exports.get("MsiDatabaseIsTablePersistentW"),
                    166 => exports.get("MsiViewGetColumnInfo"),
                    167 => exports.get("MsiRecordClearData"),
                    168 => exports.get("MsiEnableLogA"),
                    169 => exports.get("MsiEnableLogW"),
                    170 => exports.get("MsiFormatRecordA"),
                    171 => exports.get("MsiFormatRecordW"),
                    172 => exports.get("MsiGetComponentPathA"),
                    173 => exports.get("MsiGetComponentPathW"),
                    175 => exports.get("MsiApplyPatchW"),
                    179 => exports.get("MsiGetPatchInfoW"),
                    189 => exports.get("MsiConfigureProductExA"),
                    190 => exports.get("MsiConfigureProductExW"),
                    193 => exports.get("MsiUseFeatureExW"),
                    195 => exports.get("MsiGetFileVersionW"),
                    203 => exports.get("MsiProvideQualifiedComponentExW"),
                    204 => exports.get("MsiEnumRelatedProductsA"),
                    205 => exports.get("MsiEnumRelatedProductsW"),
                    206 => exports.get("MsiSetFeatureAttributesA"),
                    209 => exports.get("MsiSourceListClearAllW"),
                    232 => exports.get("MsiOpenPackageExW"),
                    238 => exports.get("MsiRemovePatchesW"),
                    246 => exports.get("MsiEnumProductsExW"),
                    248 => exports.get("MsiGetProductInfoExW"),
                    256 => exports.get("MsiSourceListAddSourceExW"),
                    266 => exports.get("MsiSourceListGetInfoW"),
                    281 => exports.get("MsiSetExternalUIRecord"),
                    _ => None,
                }
                .copied()
            } else if dll == "dsound.dll" {
                match raw & 0x7fff_ffff {
                    1 => exports.get("DirectSoundCreate"),
                    2 => exports.get("DirectSoundEnumerateA"),
                    3 => exports.get("DirectSoundEnumerateW"),
                    6 => exports.get("DirectSoundCaptureCreate"),
                    7 => exports.get("DirectSoundCaptureEnumerateA"),
                    8 => exports.get("DirectSoundCaptureEnumerateW"),
                    9 => exports.get("GetDeviceID"),
                    11 => exports.get("DirectSoundCreate8"),
                    12 => exports.get("DirectSoundCaptureCreate8"),
                    _ => None,
                }
                .copied()
            } else if dll == "cabinet.dll" {
                match raw & 0x7fff_ffff {
                    20 => exports.get("FDICreate"),
                    22 => exports.get("FDICopy"),
                    23 => exports.get("FDIDestroy"),
                    _ => None,
                }
                .copied()
            } else if dll == "activeds.dll" {
                match raw & 0x7fff_ffff {
                    3 => exports.get("ADsGetObject"),
                    9 => exports.get("ADsOpenObject"),
                    _ => None,
                }
                .copied()
            } else if dll == "dwmapi.dll" {
                match raw & 0x7fff_ffff {
                    102 => exports.get("DwmEnableComposition"),
                    _ => None,
                }
                .copied()
            } else if dll.starts_with("xinput1_") {
                match raw & 0x7fff_ffff {
                    2 => exports.get("XInputGetState"),
                    3 => exports.get("XInputSetState"),
                    4 => exports.get("XInputGetCapabilities"),
                    5 => exports.get("XInputEnable"),
                    6 => exports.get("XInputGetDSoundAudioDeviceGuids"),
                    7 => exports.get("XInputGetBatteryInformation"),
                    8 => exports.get("XInputGetKeystroke"),
                    _ => None,
                }
                .copied()
            } else if dll == "ws2_32.dll" || dll == "wsock32.dll" {
                match raw & 0x7fff_ffff {
                    // WinSock 1.1 numbers these three differently.
                    10 if dll == "wsock32.dll" => exports.get("inet_addr"),
                    11 if dll == "wsock32.dll" => exports.get("inet_ntoa"),
                    12 if dll == "wsock32.dll" => exports.get("ioctlsocket"),
                    1 => exports.get("accept"),
                    2 => exports.get("bind"),
                    3 => exports.get("closesocket"),
                    4 => exports.get("connect"),
                    5 => exports.get("getpeername"),
                    6 => exports.get("getsockname"),
                    7 => exports.get("getsockopt"),
                    8 => exports.get("htonl"),
                    9 => exports.get("htons"),
                    10 => exports.get("ioctlsocket"),
                    11 => exports.get("inet_addr"),
                    13 => exports.get("listen"),
                    14 => exports.get("ntohl"),
                    15 => exports.get("ntohs"),
                    16 => exports.get("recv"),
                    17 => exports.get("recvfrom"),
                    18 => exports.get("select"),
                    19 => exports.get("send"),
                    20 => exports.get("sendto"),
                    21 => exports.get("setsockopt"),
                    22 => exports.get("shutdown"),
                    23 => exports.get("socket"),
                    12 => exports.get("inet_ntoa"),
                    51 => exports.get("gethostbyaddr"),
                    52 => exports.get("gethostbyname"),
                    55 => exports.get("getservbyname"),
                    56 => exports.get("getservbyport"),
                    57 => exports.get("gethostname"),
                    101 => exports.get("WSAAsyncSelect"),
                    102 => exports.get("WSAAsyncGetHostByAddr"),
                    103 => exports.get("WSAAsyncGetHostByName"),
                    104 => exports.get("WSAAsyncGetProtoByNumber"),
                    105 => exports.get("WSAAsyncGetProtoByName"),
                    106 => exports.get("WSAAsyncGetServByPort"),
                    107 => exports.get("WSAAsyncGetServByName"),
                    108 => exports.get("WSACancelAsyncRequest"),
                    109 => exports.get("WSASetBlockingHook"),
                    110 => exports.get("WSAUnhookBlockingHook"),
                    111 => exports.get("WSAGetLastError"),
                    112 => exports.get("WSASetLastError"),
                    113 => exports.get("WSACancelBlockingCall"),
                    114 => exports.get("WSAIsBlocking"),
                    115 => exports.get("WSAStartup"),
                    116 => exports.get("WSACleanup"),
                    151 => exports.get("__WSAFDIsSet"),
                    _ => None,
                }
                .copied()
            } else {
                None
            };
            let address = if let Some(address) = resolved {
                address
            } else {
                // A missing stdcall target cannot safely return without knowing
                // the stack cleanup size. Record its origin and stop on use.
                if *missing >= MAX_MISSING {
                    return Err("wxe: too many unresolved PE32 imports");
                }
                // Reserve the same bounded label slot for initial and late
                // imports. The runtime still sees two ordinary PE32 pointers.
                let slot = MISSING + *missing * 8;
                let library = info.image_base + name as u64;
                if symbol == 0 {
                    let offset = LABELS + *missing * LABEL_SIZE;
                    let label = alloc::format!("#{}\0", raw as u16);
                    symbol = TEB + offset as u64;
                    if let Some(block) = block.as_deref_mut() {
                        block[offset..offset + label.len()].copy_from_slice(label.as_bytes());
                    } else if !crate::syscall::handlers::helpers::copy_to_user_bytes(
                        symbol, label.as_bytes(), LABEL_SIZE,
                    ) {
                        return Err(BAD);
                    }
                }
                if let Some(block) = block.as_deref_mut() {
                    word(block, slot, library);
                    word(block, slot + 4, symbol);
                } else {
                    let record = (library | (symbol << 32)).to_le_bytes();
                    if !crate::syscall::handlers::helpers::copy_to_user_bytes(
                        TEB + slot as u64, &record, 8,
                    ) {
                        return Err(BAD);
                    }
                }
                let target = *exports.get("Wxe32Missing").ok_or(BAD)? + 5 * *missing as u32;
                *missing += 1;
                target
            };
            copy_to_user_pd(pd, info.image_base + dest as u64, &address.to_le_bytes());
        }
        if !terminated {
            return Err(BAD);
        }
    }
    Err(BAD)
}

fn install_tls(
    pd: PhysAddr,
    data: &[u8],
    info: &PeImageInfo,
    block: &mut [u8],
    module: &mut ThreadModule,
    tls_base: u64,
) -> Result<u32, &'static str> {
    word(block, 0x2c, TEB + 0x8000);
    if info.tls_rva == 0 && info.tls_size == 0 {
        return Ok(0);
    }
    let idx = parse_tls(data, info, module)?;
    let mapped = allocate(pd, tls_base, align_up(module.size, PAGE_SIZE) / PAGE_SIZE)?;
    if !module.initial.is_empty() {
        copy_to_user_pd(pd, tls_base, &module.initial);
    }
    copy_to_user_pd(pd, info.image_base + idx as u64, &module.slot.to_le_bytes());
    word(block, 0x8000 + 4 * module.slot as usize, tls_base);
    if module.slot == 0 {
        for (i, target) in module.calls.drain(..).enumerate() {
            word(block, 0x9000 + i * 4, target);
        }
    }
    Ok(mapped)
}

// Validate the entire TLS directory and collect its template and callbacks
// before allocating storage or publishing an index to a running process.
fn parse_tls(data: &[u8], info: &PeImageInfo, module: &mut ThreadModule) -> Result<u32, &'static str> {
    if info.tls_size < 24 {
        return Err(BAD_TLS);
    }
    let dir = offset(data, info, info.tls_rva, 24)?;
    let va_rva = |va: u32| va.checked_sub(info.image_base as u32).ok_or(BAD_TLS);
    let start = read_u32(data, dir)?;
    let len = read_u32(data, dir + 4)?.checked_sub(start).ok_or(BAD_TLS)?;
    let idx = va_rva(read_u32(data, dir + 8)?)?;
    let callbacks = read_u32(data, dir + 12)?;
    let size = len.checked_add(read_u32(data, dir + 16)?).ok_or(BAD_TLS)?;
    if size > 1024 * 1024 || !tls::section_contains(data, info, idx, 4, IMAGE_SCN_MEM_WRITE) {
        return Err(BAD_TLS);
    }
    module.size = size.max(1) as u64;
    if len != 0 {
        module.initial = tls::initial_data(data, info, va_rva(start)?, len).ok_or(BAD_TLS)?;
    }
    if callbacks != 0 {
        let base = va_rva(callbacks)?;
        for i in 0..64 {
            let slot = offset(data, info, base.checked_add(4 * i).ok_or(BAD_TLS)?, 4)?;
            let target = read_u32(data, slot)?;
            if target == 0 {
                return Ok(idx);
            }
            if !tls::section_contains(data, info, va_rva(target)?, 1, IMAGE_SCN_MEM_EXECUTE) {
                return Err(BAD_TLS);
            }
            module.calls.push(target as u64);
        }
        return Err(BAD_TLS);
    }
    Ok(idx)
}

// CRT argument pointers are 32-bit even when anyOS itself is 64-bit.
// Each 256-entry argument vector includes a terminating null pointer.
fn crt_vectors(
    block: &mut [u8],
    image: &str,
    args: &str,
    env: &variables::Block,
) -> Result<(), &'static str> {
    let extra = args::split(args);
    let count = extra.len() + 1;
    const OVERFLOW: &str = "wxe: PE32 argument overflow";
    if count >= 256 {
        return Err(OVERFLOW);
    }
    word(block, 0xb000, count as u64);
    word(block, 0xb004, TEB + 0xb100);
    word(block, 0xb008, TEB + 0xb500);
    word(block, 0xb00c, env.envp);
    word(block, 0xb010, env.wenvp);
    let mut a = 0xc000;
    let mut w = 0xd000;
    for (i, arg) in core::iter::once(image)
        .chain(extra.iter().map(String::as_str))
        .enumerate()
    {
        let n = arg.len() + 1;
        let bytes = (arg.encode_utf16().count() + 1) * 2;
        if a + n > 0xd000 || w + bytes > 0xe000 {
            return Err(OVERFLOW);
        }
        word(block, 0xb100 + 4 * i, TEB + a as u64);
        word(block, 0xb500 + 4 * i, TEB + w as u64);
        block[a..a + n - 1].copy_from_slice(arg.as_bytes());
        for (dst, unit) in block[w..w + bytes]
            .chunks_exact_mut(2)
            .zip(arg.encode_utf16())
        {
            dst.copy_from_slice(&unit.to_le_bytes());
        }
        a += n;
        w += bytes;
    }
    Ok(())
}

pub(super) fn load(
    mut data: Vec<u8>,
    pd: PhysAddr,
    mut info: PeImageInfo,
    path: &str,
    line: args::CommandLine<'_>,
    environment: Option<Vec<String>>,
    place: crate::syscall::windows::background::Place,
    missing_dll: &mut Option<String>,
) -> Result<super::super::LoadResult, &'static str> {
    let args = line.args;
    let mut runtime = crate::fs::vfs::read_file_to_vec(RUNTIME_PATH)
        .map_err(|_| "wxe: missing SysWOW64 runtime")?;
    let mut rt = inspect_pe(&runtime, true)?;
    if !rt.i386
        || !rt.is_dll
        || rt.image_base != RUNTIME
        || rt.size_of_image > 16 * 1024 * 1024
        || rt.import_rva != 0
    {
        return Err("wxe: invalid SysWOW64 runtime");
    }
    if !tls::section_contains(&data, &info, info.entry_rva, 1, IMAGE_SCN_MEM_EXECUTE)
        || !tls::section_contains(&runtime, &rt, rt.entry_rva, 1, IMAGE_SCN_MEM_EXECUTE)
    {
        return Err(INVALID_ENTRY);
    }
    if !keeps_base(&info) {
        let base = PROGRAM_LOAD_ADDR + u64::from(random_page_offset(places(&info))) * 65536;
        rebase_at(&mut data, &mut info, base)?;
    }
    let mut pages = map_pe_module_into_pd(&mut data, pd, &mut info)?;
    pages += map_pe_module_into_pd(&mut runtime, pd, &mut rt)?;
    let stack = 0x6fff_0000 - random_page_offset(256) as u64 * PAGE_SIZE;
    let bottom = stack - USER_STACK_PAGES * PAGE_SIZE;
    // Keep the guard below the stack out of the mapping window.
    super::reserve_image(pd, bottom - 0x10000, 16)?;
    pages += allocate(pd, bottom, USER_STACK_PAGES)?;
    super::protect_stack_guard(pd, bottom)?;
    let mut block = alloc::vec![0u8;BLOCK];
    let symbols = exports(&runtime, &rt)?;
    let env = environment.unwrap_or_else(|| default_environment_entries(true));
    let provider =
        env.iter().any(|entry| entry.eq_ignore_ascii_case("WXE_D3D9_PROVIDER=application"));
    let mut assemblies = Vec::new();
    let modules = modules::load(pd, path, &data, &info, provider, &mut assemblies, &mut pages, missing_dll)?;
    let mut missing = 0;
    link(
        pd,
        &data,
        &info,
        Some(&mut block),
        &symbols,
        &modules,
        &[],
        &mut missing,
    )?;
    let mut module = ThreadModule::new(info.image_base);
    let allocated = install_tls(pd, &data, &info, &mut block, &mut module, TLS)?;
    pages += allocated;
    let mut tls_base = TLS + allocated as u64 * PAGE_SIZE;
    let mut threads = Vec::new();
    // DLL records at 0x9200 contain base, TLS callback, DllMain. Their
    // order is dependency-first. Wxe32Entry executes them in ring 3.
    let mut record = 0x9200;
    for (index, dll) in modules.iter().enumerate() {
        let m = &dll.info;
        link(
            pd,
            &dll.data,
            m,
            Some(&mut block),
            &symbols,
            &modules,
            &[],
            &mut missing,
        )?;
        let mut thread = ThreadModule::new(m.image_base);
        thread.slot = index as u32 + 1;
        if tls_base + 1024 * 1024 > bottom {
            return Err(BAD_TLS);
        }
        let count = install_tls(pd, &dll.data, m, &mut block, &mut thread, tls_base)?;
        pages += count;
        tls_base += count as u64 * PAGE_SIZE;
        for callback in thread.calls.drain(..).chain(core::iter::once(0)) {
            if record + 12 > 0xa000 {
                return Err("wxe: too many PE32 DLL callbacks");
            }
            word(&mut block, record, m.image_base);
            word(&mut block, record + 4, callback);
            if callback == 0 && m.entry_rva != 0 {
                word(&mut block, record + 8, m.image_base + m.entry_rva as u64);
            }
            record += 12;
        }
        threads.push(thread);
    }
    crate::serial_verbose_println!(
        "wxe pe32: {} deferred imports, {} app DLLs",
        missing,
        modules.len()
    );
    let image = native_to_windows_image_path(path);
    let command = line.text(&image);
    let nt_build = crate::syscall::windows::child_nt_build();
    let variables = variables::Block::new(VARIABLES, &env, 4).ok_or("wxe: environment too large")?;
    pages += allocate(pd, VARIABLES, (variables.bytes.len() as u64).div_ceil(PAGE_SIZE))?;
    copy_to_user_pd(pd, VARIABLES, &variables.bytes);
    crt_vectors(&mut block, &image, args, &variables)?;
    if command.len() >= WXE_MAX_STRING_BYTES
        || command.encode_utf16().count() * 2 >= WXE_MAX_STRING_BYTES
    {
        return Err("wxe: PE32 command line too long");
    }
    // String helpers use offsets relative to the common process block.
    write_ascii_z(
        &mut block,
        WXE_CMDLINE_A_ADDR,
        &command,
        WXE_MAX_STRING_BYTES,
    )?;
    let cmd_len = write_utf16_z(
        &mut block,
        WXE_CMDLINE_W_ADDR,
        &command,
        WXE_MAX_STRING_BYTES,
    )?;
    let image_len = write_utf16_z(
        &mut block,
        WXE_STRINGS_BASE + 0x1000,
        &image,
        WXE_MAX_STRING_BYTES,
    )?;
    for (off, value) in [
        (0, u32::MAX as u64),
        (4, stack),
        (8, crate::syscall::windows::faults::initial_guard(bottom) + PAGE_SIZE),
        (0xe0c, bottom), // DeallocationStack
        (0x18, TEB),
        (0x30, TEB + 0x1000),
        (0x1008, info.image_base),
        (0x1010, TEB + 0x2000),
        (0x1018, TEB + 0xa000),
        (0x10a4, 10),
        (0x10ac, nt_build as u64),
        (0x10b0, 2),
        (0x11d4, place.session as u64),
        (0x2018, 0),
        (0x201c, 1),
        (0x2020, 2),
        (0x2048, variables.wide),
        (0x800, info.image_base + info.entry_rva as u64),
    ] {
        word(&mut block, off, value);
    }
    for (off, ptr, len) in [
        (0x2038, TEB + 0x4000, image_len),
        (0x2040, TEB + 0x3800, cmd_len),
    ] {
        block[off..off + 2].copy_from_slice(&(len as u16).to_le_bytes());
        block[off + 2..off + 4].copy_from_slice(&(len as u16 + 2).to_le_bytes());
        word(&mut block, off + 4, ptr);
    }
    // Creation time of the process and its initial thread, in FILETIME units.
    let created = (crate::time::wall_clock_unix_ms() + 11_644_473_600_000) * 10_000;
    block[0x808..0x810].copy_from_slice(&created.to_le_bytes());
    pages += allocate(pd, TEB, (block.len() as u64).div_ceil(PAGE_SIZE))?;
    copy_to_user_pd(pd, TEB, &block);
    protect_pe_image(pd, &data, &info)?;
    protect_pe_image(pd, &runtime, &rt)?;
    for dll in &modules {
        protect_pe_image(pd, &dll.data, &dll.info)?;
    }
    register_process(WxeProcessInit {
        place,
        nt_build,
        language: crate::syscall::windows::child_language(),
        local_d3d11: false,
        assemblies,
        pe32_imports: Some((alloc::sync::Arc::new(symbols), missing)),
        pd: pd.as_u64(),
        peb_base: TEB + 0x1000,
        teb_base: TEB,
        main_stack: (bottom, stack),
        main_image_base: info.image_base,
        command_line_a: TEB + 0x3000,
        command_line_w: TEB + 0x3800,
        environment_a: variables.narrow,
        environment_w: variables.wide,
        image_path: image.clone(),
        app_dir: path
            .rsplit_once('/')
            .map_or(String::new(), |(dir, _)| dir.into()),
        package_dirs: None,
        modules: alloc::vec![
            WxeProcessModuleInit {
                name: windows_basename(&image),
                base: info.image_base,
                size: info.size_of_image
            },
            WxeProcessModuleInit {
                name: "wxe32.dll".into(),
                base: RUNTIME,
                size: rt.size_of_image
            },
        ]
        .into_iter()
        .chain(modules.iter().map(|m| WxeProcessModuleInit {
            name: native_to_windows_image_path(&m.path),
            base: m.info.image_base,
            size: m.info.size_of_image,
        }))
        .collect(),
    });
    register_module(pd.as_u64(), module);
    for thread in threads {
        register_module(pd.as_u64(), thread);
    }
    for entry in &env {
        if let Some((key, value)) = entry.split_once('=') {
            crate::task::env::set(pd.as_u64(), &key.to_ascii_uppercase(), value);
        }
    }
    crate::serial_verbose_println!(
        "wxe pe32: image={:#x} entry={:#x} fs={:#x}",
        info.image_base,
        info.image_base + info.entry_rva as u64,
        TEB
    );
    Ok(super::super::LoadResult {
        entry: RUNTIME + rt.entry_rva as u64,
        brk: align_up(info.image_base + info.size_of_image as u64, PAGE_SIZE)
            .max(PROGRAM_LOAD_ADDR),
        user_pages: pages,
        stack_top: stack - 4,
    })
}

/// LoadLibrary of a program, such as the library with the code of a .NET
/// program: only its pages are wanted. As on Windows nothing in it runs and
/// its imports stay as they are in the file.
fn as_loaded_program(info: &mut PeImageInfo) {
    info.entry_rva = 0;
    info.tls_rva = 0;
    info.tls_size = 0;
}

fn read_plugin(path: &str) -> Result<(Vec<u8>, PeImageInfo), &'static str> {
    // Drive C links to libraries of the system.
    let file = match super::image::Library32::open(path) {
        Ok(Some(file)) if file.size <= 128 << 20 => file,
        Ok(None) => return Err("wxe: plugin missing"),
        _ => return Err("wxe: PE32 plugin access denied"),
    };
    let data = file.read().map_err(|_| BAD)?;
    let mut info = inspect_pe(&data, true)?;
    if !info.i386 {
        return Err("wxe: not an i386 DLL");
    }
    if !info.is_dll {
        as_loaded_program(&mut info);
    }
    if info.size_of_image > 128 << 20 {
        return Err("wxe: PE32 plugin image exceeds 128 MiB");
    }
    Ok((data, info))
}

/// The first application DLL a plug-in needs that is not loaded yet, with
/// everything that one needs already present. Only one is returned, since its
/// DllMain must run in ring 3 before the importer can be mapped.
pub(crate) fn plugin_dependency32(
    path: &str,
    app: &str,
    assemblies: &mut Vec<(String, String)>,
    loaded: &[(String, u64)],
) -> Result<Option<(String, String)>, &'static str> {
    use crate::fs::vfs;
    // A dependency cycle ends at the module already on the chain.
    let mut chain: Vec<(String, String)> = Vec::new();
    loop {
        let at = chain.last().map_or(path, |(_, p)| p.as_str());
        let (data, info) = read_plugin(at)?;
        if !info.is_dll {
            break;
        }
        modules::bind(assemblies, app, &data, &info);
        let beside = at.rsplit_once('/').map_or("", |(dir, _)| dir);
        let mut next = None;
        for name in modules::dependencies(&data, &info, false)? {
            if loaded.iter().any(|(n, _)| *n == name)
                || chain.iter().any(|(n, _)| *n == name)
                || path.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case(&name))
            {
                continue;
            }
            // Imports of a DLL that is nowhere to be found stay stubs.
            next = modules::assembly_path(assemblies, &name)
                .into_iter()
                .chain([app, beside, modules::SYSTEM].iter().map(|dir| alloc::format!("{dir}/{name}")))
                .find(|p| vfs::lstat(p).is_ok())
                .map(|p| (name, p));
            if next.is_some() {
                break;
            }
        }
        let Some(next) = next else { break };
        if chain.len() == 32 {
            return Err("wxe: DLL dependency chain too deep");
        }
        chain.push(next);
    }
    Ok(chain.pop())
}

/// What decides whether a plug-in, or a DLL it uses, can be unloaded.
pub(crate) struct Bound {
    pub static_tls: bool,
    pub imports: Vec<String>,
}

/// Map a runtime-linked PE32 plug-in. The caller serializes load operations
/// and invokes the resulting entry point from the Windows thread in ring 3.
pub(crate) fn load_plugin32(
    path: &str,
    end: u64,
    imports: &mut crate::syscall::windows::Pe32Imports,
    slot: u32,
    records: u64,
    callbacks: u64,
    loaded: &[(String, u64)],
) -> Result<(WxeProcessModuleInit, u64, Bound), &'static str> {
    let pd = crate::task::scheduler::current_thread_page_directory().ok_or("wxe: no process")?;
    let (mut data, mut info) = read_plugin(path)?;
    let uses = if info.is_dll { modules::dependencies(&data, &info, false)? } else { Vec::new() };
    let size = align_up(info.size_of_image as u64, PAGE_SIZE);
    let from = end.max(0x3000_0000);
    let free = |from| crate::memory::vma::image_gap(pd, from, size, RUNTIME);
    let base = free(from).or_else(|| free(PROGRAM_LOAD_ADDR)).ok_or("wxe: no space for DLL")?;
    rebase_at(&mut data, &mut info, base)?;
    let base = info.image_base;
    if base + u64::from(info.size_of_image) > RUNTIME
        || (info.entry_rva != 0
            && !tls::section_contains(&data, &info, info.entry_rva, 1, IMAGE_SCN_MEM_EXECUTE))
    {
        return Err(INVALID_ENTRY);
    }
    let mut module = ThreadModule::new(base);
    module.slot = slot;
    let index = if info.tls_rva != 0 || info.tls_size != 0 {
        let idx = parse_tls(&data, &info, &mut module)?;
        // The PE32 runtime supplies space for up to 63 callback addresses
        // followed by a null slot, in addition to the DllMain output.
        if records <= module.calls.len() as u64 || slot as usize >= crate::syscall::windows::MAX_WXE_DYNAMIC_MODULES32 {
            return Err("wxe: PE32 plugin TLS records unavailable");
        }
        let mut calls = [0u8; 256];
        for (i, &target) in module.calls.iter().enumerate() {
            word(&mut calls, 4 * i, target);
        }
        if !crate::syscall::handlers::helpers::copy_to_user_bytes(callbacks, &calls, 256) {
            return Err(BAD_TLS);
        }
        module.calls.clear(); // PE32 dispatches from the process DLL records.
        Some(idx)
    } else {
        None
    };
    let pages = map_pe_module_into_pd(&mut data, pd, &mut info)?;
    let result = (|| {
        if info.is_dll {
            link(pd, &data, &info, None, &imports.0, &[], loaded, &mut imports.1)?;
        }
        if let Some(idx) = index {
            copy_to_user_pd(pd, base + idx as u64, &slot.to_le_bytes());
        }
        protect_pe_image(pd, &data, &info)?;
        if index.is_some() {
            crate::syscall::windows::register_plugin32(pd.as_u64(), module, TEB + 0x8000)?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        let size = u64::from(pages) * PAGE_SIZE;
        crate::syscall::handlers::discard_process_pages(base, base + size);
        crate::memory::vma::free_region64(pd, base, size);
        return Err(error);
    }
    crate::task::scheduler::adjust_current_user_pages(pages as i32);
    let entry = if info.entry_rva == 0 { 0 } else { base + u64::from(info.entry_rva) };
    Ok((WxeProcessModuleInit {
        name: native_to_windows_image_path(path),
        base,
        size: info.size_of_image,
    }, entry, Bound { static_tls: index.is_some(), imports: uses }))
}
