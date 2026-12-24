// SPDX-License-Identifier: MIT
#pragma once
// CSIDL paths match the WXE drive and process profile. WXE has no
// redirection policy so current and default destinations coincide.
static const uint16_t *native_folder_path(uint32_t kind) {
    switch (kind) {
    case 0:
    case 16:
        return u"C:\\Users\\Default\\Desktop";
    case 2:
        return u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs";
    case 5:
        return u"C:\\Users\\Default\\Documents";
    case 8:
        return u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Recent";
    case 11:
        return u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu";
    case 20:
        return u"C:\\Windows\\Fonts";
    case 22:
        return u"C:\\ProgramData\\Microsoft\\Windows\\Start Menu";
    case 23:
        return u"C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs";
    case 25:
        return u"C:\\Users\\Public\\Desktop";
    case 26:
        return u"C:\\Users\\Default\\AppData\\Roaming";
    case 28:
        return u"C:\\Users\\Default\\AppData\\Local";
    case 35:
        return u"C:\\ProgramData";
    case 36:
        return u"C:\\Windows";
    case 37:
        return u"C:\\Windows\\System32";
    case 38:
        return u"C:\\Program Files";
    case 43:
        return u"C:\\Program Files\\Common Files";
    case 41:
        return u"C:\\Windows\\SysWOW64";
    case 42:
        return u"C:\\Program Files (x86)";
    case 40:
        return u"C:\\Users\\Default";
    case 44:
        return u"C:\\Program Files (x86)\\Common Files";
    case 46:
        return u"C:\\Users\\Public\\Documents";
    default:
        return NULL;
    }
}

static inline const uint16_t *folder_path(uint32_t kind) {
#ifdef _M_IX86
    // Resolve the process view to its explicit x86 counterpart first.
    if (kind == 37)
        kind = 41;
    else if (kind == 38)
        kind = 42;
    else if (kind == 43)
        kind = 44;
#endif
    return native_folder_path(kind);
}
