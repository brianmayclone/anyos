// SPDX-License-Identifier: MIT
// Shared PE32/PE32+ shell APIs. Each call writes into a caller-provided
// MAX_PATH buffer. All of the configured WXE path components are ASCII.
#pragma once
#ifdef _M_IX86
#define SHELL(name, bytes) WIN(name, bytes)
u32 __stdcall GetFileAttributesW(const u16 *);
int __stdcall CreateDirectoryW(const u16 *, const u32 *);
#else
#define SHELL(name, bytes) EXPORT
IMPORT unsigned GetFileAttributesW(const Unit *);
IMPORT int CreateDirectoryW(const Unit *, const void *);
#endif

// CSIDL paths match the WXE drive and process profile. WXE has no
// redirection policy so current and default destinations coincide.
static const uint16_t *folder_path(uint32_t kind) {
#ifdef _M_IX86
    // Resolve the process view to its explicit x86 counterpart first.
    if (kind == 37)
        kind = 41;
    else if (kind == 38)
        kind = 42;
    else if (kind == 43)
        kind = 44;
#endif
    switch (kind) {
    case 0:
    case 16:
        return u"C:\\Users\\Default\\Desktop";
    case 2:
        return u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs";
    case 5:
        return u"C:\\Users\\Default\\Documents";
    case 11:
        return u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu";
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
static int folder_exists(uint16_t *path, int create) {
    for (unsigned i = 3;; i++) {
        uint16_t ch = path[i];
        if (ch && (ch != '\\' || !create))
            continue;
        path[i] = 0;
        uint32_t attr = GetFileAttributesW(path);
        if (attr == UINT32_MAX && create) {
            CreateDirectoryW(path, NULL);
            attr = GetFileAttributesW(path);
        }
        path[i] = ch;
        if (attr == UINT32_MAX || !(attr & 16))
            return 0;
        if (!ch)
            return 1;
    }
}
uint32_t SHELL(SHGetFolderPathW, 20) SHGetFolderPathW(uintptr_t hwnd, uint32_t folder, uintptr_t token,
                                                    uint32_t mode, uint16_t *out) {
    (void)hwnd;
    if (!out)
        return 0x80070057;
    out[0] = 0;
    if ((token && token != UINTPTR_MAX) || mode > 1 || (folder & ~0xf0ffu) ||
        (folder & 0xc000u) == 0xc000u) // CREATE and DONT_VERIFY are incompatible.
        return 0x80070057;
    const uint16_t *p = folder_path(folder & 255);
    if (!p)
        return 0x80070057;
    for (unsigned i = 0;; i++)
        if (!(out[i] = p[i]))
            break;
    if (!(folder & 0x4000) && !folder_exists(out, folder & 0x8000)) {
        out[0] = 0;
        return 0x80070003;
    }
    return 0;
}
uint32_t SHELL(SHGetFolderPathA, 20) SHGetFolderPathA(uintptr_t hwnd, uint32_t folder, uintptr_t token,
                                                    uint32_t mode, char *out) {
    if (!out)
        return 0x80070057;
    uint16_t path[260];
    uint32_t result = SHGetFolderPathW(hwnd, folder, token, mode, path);
    for (unsigned i = 0;; i++)
        if (!(out[i] = (char)path[i]))
            break;
    return result;
}
int SHELL(SHGetSpecialFolderPathA, 16) SHGetSpecialFolderPathA(uintptr_t hwnd, char *out, uint32_t id, int create) {
    return SHGetFolderPathA(hwnd, id | (create ? 0x8000 : 0), 0, 0, out) == 0;
}
int SHELL(SHGetSpecialFolderPathW, 16) SHGetSpecialFolderPathW(uintptr_t hwnd, uint16_t *out, uint32_t id, int create) {
    return SHGetFolderPathW(hwnd, id | (create ? 0x8000 : 0), 0, 0, out) == 0;
}
#undef SHELL
