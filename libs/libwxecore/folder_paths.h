// SPDX-License-Identifier: MIT
#pragma once
// CSIDL paths match the WXE drive. WXE has no redirection policy so current
// and default destinations coincide. The paths of the user are written with the
// profile Default, own_path() puts the one of the current user there.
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
    case 6:
        return u"C:\\Users\\Default\\Favorites";
    case 7:
        return u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup";
    case 9:
        return u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\SendTo";
    case 13:
        return u"C:\\Users\\Default\\Music";
    case 14:
        return u"C:\\Users\\Default\\Videos";
    case 19:
        return u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Network Shortcuts";
    case 21:
        return u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Templates";
    case 24:
        return u"C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs\\Startup";
    case 27:
        return u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Printer Shortcuts";
    case 32:
        return u"C:\\Users\\Default\\AppData\\Local\\Microsoft\\Windows\\INetCache";
    case 33:
        return u"C:\\Users\\Default\\AppData\\Local\\Microsoft\\Windows\\INetCookies";
    case 34:
        return u"C:\\Users\\Default\\AppData\\Local\\Microsoft\\Windows\\History";
    case 39:
        return u"C:\\Users\\Default\\Pictures";
    case 45:
        return u"C:\\ProgramData\\Microsoft\\Windows\\Templates";
    case 47:
        return u"C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs\\Administrative Tools";
    case 48:
        return u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Administrative Tools";
    case 53:
        return u"C:\\Users\\Public\\Music";
    case 54:
        return u"C:\\Users\\Public\\Pictures";
    case 55:
        return u"C:\\Users\\Public\\Videos";
    case 56:
        return u"C:\\Windows\\Resources";
    case 59:
        return u"C:\\Users\\Default\\AppData\\Local\\Microsoft\\Windows\\Burn\\Burn";
    default:
        return NULL;
    }
}

#if !defined(WXE_HOST_TEST) && !defined(_M_IX86)
__declspec(dllimport) int WxeExpandProfileEnvironment(const uint16_t *, uint16_t *, uint32_t, uint32_t);
#endif
// The path in the profile of the current user. The kernel knows its name, the
// environment of the process can have been changed.
static const uint16_t *own_path(const uint16_t *path, uint16_t out[260]) {
    static const uint16_t written[] = u"C:\\Users\\Default";
    enum { LENGTH = sizeof written / sizeof *written - 1 };
    if (!path)
        return NULL;
    for (unsigned i = 0; i < LENGTH; ++i)
        if (path[i] != written[i])
            return path;
    if (path[LENGTH] && path[LENGTH] != '\\')
        return path;
#ifdef WXE_HOST_TEST
    (void)out;
    return path;
#else
#ifdef _M_IX86
    int known = wxe_call(0x02d9, (uint32_t)u"%USERPROFILE%", (uint32_t)out, 130, 1);
#else
    int known = WxeExpandProfileEnvironment(u"%USERPROFILE%", out, 130, 1);
#endif
    if (!known)
        return path;
    unsigned n = 0;
    while (out[n])
        ++n;
    for (path += LENGTH; n < 259 && *path; ++path)
        out[n++] = *path;
    out[n] = 0;
    return out;
#endif
}

// The profile Default is the one of approved installations, and nobody sees its
// desktop and start menu. Their shortcuts are for everybody, as those of
// packages are (src/msi/folders.rs).
static inline const uint16_t *shortcut_path(uint32_t kind) {
    switch (kind) {
    case 0:
    case 16: return native_folder_path(25);
    case 2: return native_folder_path(23);
    case 7: return native_folder_path(24);
    case 11: return native_folder_path(22);
    case 48: return native_folder_path(47);
    default: return NULL;
    }
}

static inline const uint16_t *folder_path(uint32_t kind, uint16_t out[260]) {
#ifdef _M_IX86
    // Resolve the process view to its explicit x86 counterpart first.
    if (kind == 37)
        kind = 41;
    else if (kind == 38)
        kind = 42;
    else if (kind == 43)
        kind = 44;
#endif
    const uint16_t *written = native_folder_path(kind), *own = own_path(written, out);
#ifndef WXE_HOST_TEST
    const uint16_t *shared = shortcut_path(kind);
    for (unsigned i = 0; shared && own[i] == written[i]; ++i)
        if (!own[i])
            return shared;
#endif
    return own;
}
