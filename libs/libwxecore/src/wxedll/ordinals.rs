// SPDX-License-Identifier: MIT
use super::{ExportDef, Vec};

pub(super) fn slots(dll_name: &str, exports: &[ExportDef]) -> Vec<usize> {
    // Keep names sorted while reserving the documented import ordinals.
    // The PE ordinal base is one, so the EAT slot is ordinal minus one.
    // SHELL32 callers also import private helpers by ordinal. Never let a
    // missing helper resolve to a sorted name with a different signature.
    let shell = dll_name.eq_ignore_ascii_case("shell32.dll");
    let mut slots: Vec<usize> = (0..exports.len()).collect();
    if shell {
        for (idx, export) in exports.iter().enumerate() {
            slots[idx] = match export.name.as_str() {
                "SHChangeNotifyRegister" => 2,
                "SHChangeNotifyDeregister" => 4,
                "ILFindLastID" => 16,
                "ILRemoveLastID" => 17,
                "ILClone" => 18,
                "ILCloneFirst" => 19,
                "ILIsEqual" => 21,
                "ILIsParent" => 23,
                "ILFindChild" => 24,
                "ILCombine" => 25,
                "SHRestricted" => 100,
                "ILGetSize" => 152,
                "ILGetNext" => 153,
                "ILFree" => 155,
                "ILCreateFromPathW" => 190,
                "SHCreateDirectory" => 165,
                "SHChangeNotification_Lock" => 644,
                "SHChangeNotification_Unlock" => 645,
                "IsUserAnAdmin" => 680,
                "SHGetImageList" => 727,
                _ => 4096 + idx,
            } - 1;
        }
    } else if dll_name.eq_ignore_ascii_case("cryptbase.dll") {
        for (idx, export) in exports.iter().enumerate() {
            slots[idx] = match export.name.as_str() {
                "SystemFunction036" => 9,
                _ => 4096 + idx,
            } - 1;
        }
    } else if dll_name.eq_ignore_ascii_case("wldp.dll") {
        // Only by name. A low number belongs to another function.
        slots.iter_mut().for_each(|slot| *slot += 4095);
    } else if dll_name.eq_ignore_ascii_case("shlwapi.dll") {
        for (idx, export) in exports.iter().enumerate() {
            slots[idx] = match export.name.as_str() {
                "SHCreateMemStream" => 12,
                "SHGetAcceptLanguagesW" => 14,
                "ConnectToConnectionPoint" => 168,
                "IUnknown_GetWindow" => 172,
                "IUnknown_QueryService" => 176,
                "IStream_Read" => 184,
                "IStream_Write" => 212,
                "QISearch" => 219,
                "IsOS" => 437,
                _ => 4096 + idx,
            } - 1;
        }
    } else if dll_name.eq_ignore_ascii_case("uxtheme.dll") {
        // Private Windows 10 theme policy calls, including the 1903 form of #135.
        for (idx, export) in exports.iter().enumerate() {
            slots[idx] = match export.name.as_str() {
                "OpenNcThemeData" => 49,
                "RefreshImmersiveColorPolicyState" => 104,
                "GetIsImmersiveColorUsingHighContrast" => 106,
                "ShouldAppsUseDarkMode" => 132,
                "AllowDarkModeForWindow" => 133,
                "SetPreferredAppMode" => 135,
                "IsDarkModeAllowedForWindow" => 137,
                "ShouldSystemUseDarkMode" => 138,
                "IsDarkModeAllowedForApp" => 139,
                _ => 4096 + idx,
            } - 1;
        }
    } else if dll_name.eq_ignore_ascii_case("dwmapi.dll") {
        for (idx, export) in exports.iter().enumerate() {
            slots[idx] = match export.name.as_str() {
                "DwmEnableComposition" => 102,
                _ => 4096 + idx,
            } - 1;
        }
    } else if dll_name.eq_ignore_ascii_case("comctl32.dll") {
        // Applications can import common controls by ordinal, including the
        // subclass helpers. Keep those stable when the named exports change.
        for (idx, export) in exports.iter().enumerate() {
            slots[idx] = match export.name.as_str() {
                "InitCommonControls" => 17,
                "TaskDialog" => 344,
                "TaskDialogIndirect" => 345,
                "LoadIconWithScaleDown" => 381,
                "SetWindowSubclass" => 410,
                "GetWindowSubclass" => 411,
                "RemoveWindowSubclass" => 412,
                "DefSubclassProc" => 413,
                _ => 4096 + idx,
            } - 1;
        }
    } else if dll_name.eq_ignore_ascii_case("hlink.dll") {
        // Office imports all of these by ordinal.
        for (idx, export) in exports.iter().enumerate() {
            slots[idx] = match export.name.as_str() {
                "HlinkCreateFromMoniker" => 3,
                "HlinkCreateFromString" => 4,
                "HlinkCreateFromData" => 5,
                "HlinkCreateBrowseContext" => 6,
                "HlinkClone" => 7,
                "HlinkNavigateToStringReference" => 8,
                "HlinkOnNavigate" => 9,
                "HlinkNavigate" => 10,
                "HlinkUpdateStackItem" => 11,
                "HlinkOnRenameDocument" => 12,
                "HlinkResolveMonikerForData" => 14,
                "HlinkResolveStringForData" => 15,
                "HlinkParseDisplayName" => 18,
                "HlinkQueryCreateFromData" => 20,
                "HlinkSetSpecialReference" => 21,
                "HlinkGetSpecialReference" => 22,
                "HlinkCreateShortcut" => 23,
                "HlinkResolveShortcut" => 24,
                "HlinkIsShortcut" => 25,
                "HlinkResolveShortcutToString" => 26,
                "HlinkCreateShortcutFromString" => 27,
                "HlinkGetValueFromParams" => 28,
                "HlinkCreateShortcutFromMoniker" => 29,
                "HlinkResolveShortcutToMoniker" => 30,
                "HlinkTranslateURL" => 31,
                "HlinkCreateExtensionServices" => 32,
                "HlinkPreprocessMoniker" => 33,
                _ => 4096 + idx,
            } - 1;
        }
    } else if dll_name.eq_ignore_ascii_case("winspool.drv") {
        // The default printer functions have no names in the import library
        // of Windows.
        for (idx, export) in exports.iter().enumerate() {
            slots[idx] = match export.name.as_str() {
                "GetDefaultPrinterA" => 201,
                "SetDefaultPrinterA" => 202,
                "GetDefaultPrinterW" => 203,
                "SetDefaultPrinterW" => 204,
                _ => 4096 + idx,
            } - 1;
        }
    }
    slots
}
