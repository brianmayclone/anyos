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

#ifdef _M_IX86
u32 __stdcall GetLastError(void);
// win32/build.rs exports both the undecorated name and ordinal 165.
int __stdcall
#else
IMPORT unsigned GetLastError(void);
int EXPORT
#endif
SHCreateDirectory(uintptr_t hwnd, const uint16_t *path) {
    (void)hwnd;
    uint16_t dir[260];
    unsigned n = 0;
    if (!path)
        return 87;
    while (n < 260 && path[n]) {
        dir[n] = path[n] == '/' ? '\\' : path[n];
        ++n;
    }
    if (n == 260)
        return 206;
    if (n < 3 || (dir[0] | 32) < 'a' || (dir[0] | 32) > 'z' || dir[1] != ':' || dir[2] != '\\')
        return 161;
    while (n > 3 && dir[n - 1] == '\\')
        --n;
    dir[n] = 0;
    // Validate the full path before creating parents. WXE has no UNC or
    // device namespace, and must never reinterpret one as a drive path.
    for (unsigned i = 3; i < n; ++i) {
        if (dir[i] == ':' || dir[i] == '?' || dir[i] == '*' || dir[i] == '"' ||
            dir[i] == '<' || dir[i] == '>' || dir[i] == '|' || dir[i] < 32)
            return 123;
        if (dir[i - 1] == '\\' && dir[i] == '.' && dir[i + 1] == '.' &&
            (!dir[i + 2] || dir[i + 2] == '\\'))
            return 161;
    }
    for (unsigned i = 3; i <= n; ++i) {
        if (i < n && (dir[i] != '\\' || dir[i - 1] == '\\'))
            continue;
        dir[i] = 0;
        unsigned attr = GetFileAttributesW(dir);
        if (attr == UINT32_MAX) {
            if (CreateDirectoryW(dir, 0)) {
                if (i == n)
                    return 0;
            } else {
                unsigned error = GetLastError();
                // Another creator may have won the race for a parent.
                if (i == n || (error != 183 && error != 80))
                    return error ? (int)error : 5;
                attr = GetFileAttributesW(dir);
                if (attr == UINT32_MAX)
                    return error;
            }
        }
        if (i == n)
            return (attr & 16) ? 183 : 80;
        if (!(attr & 16))
            return 3;
        dir[i] = '\\';
    }
    return 3;
}

int SHELL(SHCreateDirectoryExW, 12)
SHCreateDirectoryExW(uintptr_t hwnd, const uint16_t *path, const void *security) {
    // Don't silently ignore explicit security or inheritance settings.
    if (security)
        return 50;
    return SHCreateDirectory(hwnd, path);
}

#include "folder_paths.h"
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
    uint16_t own[260];
    const uint16_t *p = folder_path(folder & 255, own);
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
// The folder below one of the known ones, for the settings of a program.
uint32_t SHELL(SHGetFolderPathAndSubDirW, 24)
SHGetFolderPathAndSubDirW(uintptr_t hwnd, uint32_t folder, uintptr_t token, uint32_t mode, const uint16_t *below,
                          uint16_t *out) {
    uint32_t result = SHGetFolderPathW(hwnd, folder, token, mode, out);
    if (result || !below || !*below)
        return result;
    unsigned n = 0;
    while (out[n])
        ++n;
    if (out[n - 1] != '\\')
        out[n++] = '\\';
    while (*below == '\\')
        ++below;
    do {
        if (n == 260) {
            out[0] = 0;
            return 0x800700ce;
        }
    } while ((out[n++] = *below++));
    if (!(folder & 0x4000) && !folder_exists(out, folder & 0x8000)) {
        out[0] = 0;
        return 0x80070003;
    }
    return 0;
}
uint32_t SHELL(SHGetFolderPathAndSubDirA, 24)
SHGetFolderPathAndSubDirA(uintptr_t hwnd, uint32_t folder, uintptr_t token, uint32_t mode, const char *below,
                          char *out) {
    if (!out)
        return 0x80070057;
    uint16_t path[260], name[260];
    unsigned n = 0;
    for (; below && below[n] && n < 259; ++n)
        name[n] = (uint8_t)below[n];
    name[n] = 0;
    if (below && below[n])
        return 0x800700ce;
    uint32_t result = SHGetFolderPathAndSubDirW(hwnd, folder, token, mode, name, path);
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

#include "known_folder_data.h"
static const uint16_t *known_folder(const uint8_t *id, uint16_t own[260]) {
    const KnownFolderInfo *info = known_folder_info(id);
    if (!info)
        return NULL;
    const uint16_t *path;
    switch (info->kind) {
    case 100: path = u"C:\\Users\\Default\\AppData\\LocalLow"; break;
    case 101: path = u"C:\\Windows\\System32"; break;
    case 102: path = u"C:\\Program Files"; break;
    case 103: path = u"C:\\Program Files\\Common Files"; break;
    case 104: path = u"C:\\Users"; break;
    case 105: path = u"C:\\Users\\Default\\Downloads"; break;
    case 106: path = u"C:\\Users\\Public"; break;
    case 107: path = u"C:\\Users\\Public\\Downloads"; break;
    case 108: path = u"C:\\Users\\Default\\Saved Games"; break;
    case 109: path = u"C:\\Users\\Default\\Contacts"; break;
    case 110: path = u"C:\\Users\\Default\\Links"; break;
    case 111: path = u"C:\\Users\\Default\\Searches"; break;
    case 112: path = u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Internet Explorer\\Quick Launch"; break;
    case 113: path = u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\ImplicitAppShortcuts"; break;
    case 114: path = u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Internet Explorer\\Quick Launch\\User Pinned"; break;
    case 115: path = u"C:\\Users\\Default\\AppData\\Local\\Programs"; break;
    case 116: path = u"C:\\Users\\Default\\AppData\\Local\\Programs\\Common"; break;
    default: return folder_path(info->kind, own);
    }
    return own_path(path, own);
}
uint32_t SHELL(SHGetKnownFolderPath, 16)
    SHGetKnownFolderPath(const uint8_t *id, uint32_t flags, uintptr_t token, uint16_t **out) {
    if (!out)
        return 0x80070057;
    *out = NULL;
    if (!id || (token && token != UINTPTR_MAX) || (flags & ~0xdc00u) || (flags & 0xc000u) == 0xc000u)
        return 0x80070057;
    uint16_t own[260];
    const uint16_t *path = known_folder(id, own);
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
