// SPDX-License-Identifier: MIT
// Shared PE32/PE32+ shell APIs. Legacy paths use MAX_PATH buffers.
// SHGetKnownFolderPath returns a COM-owned copy. All of the configured WXE path components are ASCII.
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

#ifdef _M_IX86
void *__stdcall CoTaskMemAlloc(uint32_t);
#else
IMPORT uintptr_t GetProcessHeap(void);
IMPORT void *HeapAlloc(uintptr_t, unsigned, size_t);
#endif

// KNOWNFOLDERID bytes use the in-memory GUID layout. Values below 100
// denote CSIDLs in folder_path(). Select explicit native paths separately
// from process-specific Program Files redirection.
static const uint16_t *known_folder(const uint8_t *id) {
    static const struct {
        uint8_t guid[16], kind;
    } ids[] = {
        {{0x3a,0xcc,0xbf,0xb4,0x2c,0xdb,0x4c,0x42,0xb0,0x29,0x7f,0xe9,0x9a,0x87,0xc6,0x41}, 0}, // Desktop
        {{0x77,0x5d,0x7f,0xa7,0x2b,0x2e,0xc3,0x44,0xa6,0xa2,0xab,0xa6,0x01,0x05,0x4a,0x51}, 2}, // Programs
        {{0xd0,0x9a,0xd3,0xfd,0x8f,0x23,0xaf,0x46,0xad,0xb4,0x6c,0x85,0x48,0x03,0x69,0xc7}, 5}, // Documents
        {{0xc3,0x53,0x5b,0x62,0x48,0xab,0xc1,0x4e,0xba,0x1f,0xa1,0xef,0x41,0x46,0xfc,0x19}, 11}, // StartMenu
        {{0x19,0x57,0x11,0xa4,0x2e,0xd6,0x1d,0x49,0xaa,0x7c,0xe7,0x4b,0x8b,0xe3,0xb0,0x67}, 22}, // CommonStartMenu
        {{0x4e,0xd4,0x39,0x01,0xfe,0x6a,0xf2,0x49,0x86,0x90,0x3d,0xaf,0xca,0xe6,0xff,0xb8}, 23}, // CommonPrograms
        {{0x0d,0x34,0xaa,0xc4,0x0f,0xf2,0x63,0x48,0xaf,0xef,0xf8,0x7e,0xf2,0xe6,0xba,0x25}, 25}, // PublicDesktop
        {{0xdb,0x85,0xb6,0x3e,0xf9,0x65,0xf6,0x4c,0xa0,0x3a,0xe3,0xef,0x65,0x72,0x9f,0x3d}, 26}, // RoamingAppData
        {{0x85,0x27,0xb3,0xf1,0xba,0x6f,0xcf,0x4f,0x9d,0x55,0x7b,0x8e,0x7f,0x15,0x70,0x91}, 28}, // LocalAppData
        {{0x82,0x5d,0xab,0x62,0xc1,0xfd,0xc3,0x4d,0xa9,0xdd,0x07,0x0d,0x1d,0x49,0x5d,0x97}, 35}, // ProgramData
        {{0x04,0xf4,0x8b,0xf3,0x43,0x1d,0xf2,0x42,0x93,0x05,0x67,0xde,0x0b,0x28,0xfc,0x23}, 36}, // Windows
        {{0x77,0x4e,0xc1,0x1a,0xe7,0x02,0x5d,0x4e,0xb7,0x44,0x2e,0xb1,0xae,0x51,0x98,0xb7}, 101}, // System
        {{0xb6,0x63,0x5e,0x90,0xbf,0xc1,0x4e,0x49,0xb2,0x9c,0x65,0xb7,0x32,0xd3,0xd2,0x1a}, 38}, // ProgramFiles
        {{0x8f,0x85,0x6c,0x5e,0x22,0x0e,0x60,0x47,0x9a,0xfe,0xea,0x33,0x17,0xb6,0x71,0x73}, 40}, // Profile
        {{0xb0,0x31,0x52,0xd6,0xf1,0xb2,0x57,0x48,0xa4,0xce,0xa8,0xe7,0xc6,0xea,0x7d,0x27}, 41}, // SystemX86
        {{0xef,0x40,0x5a,0x7c,0xfb,0xa0,0xfc,0x4b,0x87,0x4a,0xc0,0xf2,0xe0,0xb9,0xfa,0x8e}, 42}, // ProgramFilesX86
        {{0x05,0xed,0xf1,0xf7,0x6d,0x9f,0xa2,0x47,0xaa,0xae,0x29,0xd3,0x17,0xc6,0xf0,0x66}, 43}, // ProgramFilesCommon
        {{0x24,0x4d,0x97,0xde,0xc6,0xd9,0x3e,0x4d,0xbf,0x91,0xf4,0x45,0x51,0x20,0xb9,0x17}, 44}, // ProgramFilesCommonX86
        {{0xaf,0x24,0x48,0xed,0xe4,0xdc,0xa8,0x45,0x81,0xe2,0xfc,0x79,0x65,0x08,0x36,0x34}, 46}, // PublicDocuments
        {{0xa4,0xa1,0x20,0xa5,0x80,0x17,0xf6,0x4f,0xbd,0x18,0x16,0x73,0x43,0xc5,0xaf,0x16}, 100}, // LocalAppDataLow
        {{0x77,0x93,0x80,0x6d,0xf0,0x6a,0x4b,0x44,0x89,0x57,0xa3,0x77,0x3f,0x02,0x20,0x0e}, 102}, // ProgramFilesX64
        {{0xa7,0xd5,0x65,0x63,0x0d,0x0f,0xe5,0x45,0x87,0xf6,0x0d,0xa5,0x6b,0x6a,0x4f,0x7d}, 103}, // ProgramFilesCommonX64
        {{0x72,0xd2,0x62,0x07,0x0a,0xc5,0xb0,0x4b,0xa3,0x82,0x69,0x7d,0xcd,0x72,0x9b,0x80}, 104}, // UserProfiles
    };
    for (unsigned i = 0; i < sizeof(ids) / sizeof(*ids); i++) {
        unsigned j = 0;
        while (j < 16 && id[j] == ids[i].guid[j])
            ++j;
        if (j != 16)
            continue;
        switch (ids[i].kind) {
        case 100: return u"C:\\Users\\Default\\AppData\\LocalLow";
        case 101: return u"C:\\Windows\\System32";
#ifndef _M_IX86
        case 102: return folder_path(38);
#endif
        case 103: return u"C:\\Program Files\\Common Files";
        case 104: return u"C:\\Users";
        default: return folder_path(ids[i].kind);
        }
    }
    return NULL;
}
uint32_t SHELL(SHGetKnownFolderPath, 16)
    SHGetKnownFolderPath(const uint8_t *id, uint32_t flags, uintptr_t token, uint16_t **out) {
    if (!out)
        return 0x80070057;
    *out = NULL;
    if (!id || (token && token != UINTPTR_MAX) || (flags & ~0xdc00u) || (flags & 0xc000u) == 0xc000u)
        return 0x80070057;
    const uint16_t *path = known_folder(id);
    if (!path)
        return 0x80070002;
    uint16_t checked[260];
    unsigned n = 0;
    do {
        checked[n] = path[n];
    } while (path[n++]);
    if (!(flags & 0x4000) && !folder_exists(checked, flags & 0x8000))
        return 0x80070003;
#ifdef _M_IX86
    uint16_t *copy = CoTaskMemAlloc(n * 2);
#else
    uint16_t *copy = HeapAlloc(GetProcessHeap(), 0, n * 2);
#endif
    if (!copy)
        return 0x8007000e;
    for (unsigned i = 0; i < n; i++)
        copy[i] = path[i];
    *out = copy;
    return 0;
}
#undef SHELL
