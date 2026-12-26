// SPDX-License-Identifier: MIT
// SHELL32 functions of PE32+ programs with ANSI strings, and the program that
// opens a file. PE32 has the ANSI ones in ansi32.c and shell_files.h.
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT u32 GetFileAttributesW(const u16 *);
DISPATCH_IMPORT u32 SearchPathW(const u16 *, const u16 *, const u16 *, u32, u16 *, u16 **);
DISPATCH_IMPORT u32 ExpandEnvironmentStringsW(const u16 *, u16 *, u32);
uintptr_t SHGetFileInfoW(const u16 *, u32, void *, u32, u32);
uintptr_t ExtractIconW(uintptr_t, const u16 *, u32);
int SHCreateDirectoryExW(uintptr_t, const u16 *, const void *);
u32 AssocQueryStringW(u32, u32, const u16 *, const u16 *, u16 *, u32 *);

enum { PATH = 260, LONG_PATH = 520 }; // Frames stay below one page.
enum { NOT_FOUND = 2, NO_MEMORY = 8, NO_ASSOCIATION = 31 }; // SE_ERR_FNF, SE_ERR_OOM, SE_ERR_NOASSOC

typedef struct {
    uintptr_t icon;
    u32 index, attributes;
    char name[260], type[80];
} FileInfoA;

EXPORT uintptr_t SHGetFileInfoA(const char *path, u32 attrs, FileInfoA *info, u32 size, u32 flags) {
    struct { uintptr_t icon; u32 index, attributes; u16 name[260], type[80]; } w = {0};
    u16 text[LONG_PATH];
    const void *item = path;
    // An item identifier list is binary and shared by both forms.
    int list = (flags & 8) != 0;
    if (!info || size < sizeof *info || !path ||
        (!list && !MultiByteToWideChar(0, 0, path, -1, text, LONG_PATH))) {
        SetLastError(87);
        return 0;
    }
    if (!list) item = text;
    uintptr_t result = SHGetFileInfoW(item, attrs, &w, sizeof w, flags);
    if (!result) return 0;
    info->icon = w.icon;
    info->index = w.index;
    if (flags & 0x800) info->attributes = w.attributes;
    if (flags & 0x200 && !WideCharToMultiByte(0, 0, w.name, -1, info->name, 260, NULL, NULL)) info->name[0] = 0;
    if (flags & 0x400 && !WideCharToMultiByte(0, 0, w.type, -1, info->type, 80, NULL, NULL)) info->type[0] = 0;
    return result;
}

EXPORT uintptr_t ExtractIconA(uintptr_t instance, const char *file, u32 index) {
    u16 path[LONG_PATH];
    if (!file || !MultiByteToWideChar(0, 0, file, -1, path, LONG_PATH)) {
        SetLastError(87);
        return 0;
    }
    return ExtractIconW(instance, path, index);
}

EXPORT int SHCreateDirectoryExA(uintptr_t owner, const char *path, const void *security) {
    u16 wide[LONG_PATH];
    if (!path) return 161; // ERROR_BAD_PATHNAME
    return MultiByteToWideChar(0, 0, path, -1, wide, LONG_PATH) ? SHCreateDirectoryExW(owner, wide, security) : 206;
}

// The file as named, or below the folder. A program is its own answer.
EXPORT uintptr_t FindExecutableW(const u16 *file, const u16 *folder, u16 *out) {
    u16 found[LONG_PATH], command[LONG_PATH];
    if (out) out[0] = 0;
    if (!file || !*file || !out) return NOT_FOUND;
    u32 n = SearchPathW(folder && *folder ? folder : NULL, file, NULL, LONG_PATH, found, NULL);
    if (!n && folder && *folder) n = SearchPathW(NULL, file, NULL, LONG_PATH, found, NULL);
    u32 attributes = n && n < LONG_PATH ? GetFileAttributesW(found) : UINT32_MAX;
    if (attributes == UINT32_MAX || attributes & 16) return NOT_FOUND;
    const u16 *extension = NULL;
    for (const u16 *p = found; *p; ++p) {
        if (*p == '.') extension = p;
        else if (*p == '\\' || *p == '/') extension = NULL;
    }
    const u16 *program = found;
    if (!extension) return NO_ASSOCIATION;
    if (!((extension[1] | 32) == 'e' && (extension[2] | 32) == 'x' && (extension[3] | 32) == 'e' && !extension[4])) {
        u32 units = LONG_PATH;
        // ASSOCSTR_EXECUTABLE
        if (AssocQueryStringW(0, 2, extension, NULL, command, &units)) return NO_ASSOCIATION;
        n = ExpandEnvironmentStringsW(command, found, LONG_PATH);
        if (!n || n > LONG_PATH) return NO_MEMORY;
    }
    // The caller lends MAX_PATH characters.
    for (n = 0; program[n]; ++n) if (n + 1 >= PATH) return NO_MEMORY;
    for (u32 i = 0; i <= n; ++i) out[i] = program[i];
    return 33; // Anything above 32 is a success.
}

EXPORT uintptr_t FindExecutableA(const char *file, const char *folder, char *out) {
    u16 name[LONG_PATH], base[LONG_PATH], program[PATH];
    if (out) out[0] = 0;
    if (!file || !out || !MultiByteToWideChar(0, 0, file, -1, name, LONG_PATH) ||
        (folder && !MultiByteToWideChar(0, 0, folder, -1, base, LONG_PATH)))
        return NOT_FOUND;
    uintptr_t result = FindExecutableW(name, folder ? base : NULL, program);
    if (result > 32 && !WideCharToMultiByte(0, 0, program, -1, out, PATH, NULL, NULL)) return NO_MEMORY;
    return result;
}

// There is no cache of network files.
EXPORT u32 SHIsFileAvailableOffline(const u16 *path, u32 *status) {
    (void)path;
    if (status) *status = 0;
    return 0x80004005u; // E_FAIL, the file is not cached
}
