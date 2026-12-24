// SPDX-License-Identifier: MIT
// PE32 ANSI forms of security and service calls, and console screen calls.
#include "runtime.h"
extern int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
extern u32 __stdcall GetNamedSecurityInfoW(const u16 *, u32, u32, void **, void **, void **, void **, void **);
extern u32 __stdcall OpenSCManagerW(const u16 *, const u16 *, u32);
extern u32 __stdcall OpenServiceW(u32, const u16 *, u32);
extern u32 __stdcall CreateServiceW(u32, const u16 *, const u16 *, u32, u32, u32, u32, const u16 *, const u16 *,
                                    u32 *, const u16 *, const u16 *, const u16 *);
extern int __stdcall StartServiceW(u32, u32, const u16 **);
extern void __stdcall CoTaskMemFree(void *);
extern int __stdcall VariantClear(void *);

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
// A missing string stays missing. *ok is cleared when the text does not fit.
static const u16 *wide(const char *s, u16 *out, int cap, int *ok) {
    if (!s) return NULL;
    if (!MultiByteToWideChar(0, 0, s, -1, out, cap)) *ok = 0;
    return out;
}
u32 WIN(GetNamedSecurityInfoA, 32) GetNamedSecurityInfoA(const char *name, u32 type, u32 info,
        void **owner, void **group, void **dacl, void **sacl, void **descriptor) {
    u16 path[1024];
    int ok = 1;
    const u16 *w = wide(name, path, 1024, &ok);
    return ok ? GetNamedSecurityInfoW(w, type, info, owner, group, dacl, sacl, descriptor) : 87;
}
u32 WIN(OpenSCManagerA, 12) OpenSCManagerA(const char *machine, const char *db, u32 access) {
    u16 m[260], d[64];
    int ok = 1;
    const u16 *wm = wide(machine, m, 260, &ok), *wd = wide(db, d, 64, &ok);
    return ok ? OpenSCManagerW(wm, wd, access) : (u32)fail(87);
}
u32 WIN(OpenServiceA, 12) OpenServiceA(u32 manager, const char *name, u32 access) {
    u16 n[260];
    int ok = 1;
    const u16 *w = wide(name, n, 260, &ok);
    return ok ? OpenServiceW(manager, w, access) : (u32)fail(123); // ERROR_INVALID_NAME
}
u32 WIN(CreateServiceA, 52)
CreateServiceA(u32 manager, const char *name, const char *display, u32 access, u32 type, u32 start, u32 error,
               const char *binary, const char *group, u32 *tag, const char *dependencies, const char *account,
               const char *password) {
    u16 n[260], t[260], b[1024], g[260], a[260];
    int ok = 1;
    // The wide call rejects dependencies and passwords, whatever they contain.
    const u16 *wn = wide(name, n, 260, &ok), *wt = wide(display, t, 260, &ok), *wb = wide(binary, b, 1024, &ok),
              *wg = wide(group, g, 260, &ok), *wa = wide(account, a, 260, &ok);
    if (!ok) return (u32)fail(87);
    return CreateServiceW(manager, wn, wt, access, type, start, error, wb, wg, tag,
                          dependencies && *dependencies ? L"?" : NULL, wa, password ? L"?" : NULL);
}
int WIN(StartServiceA, 12) StartServiceA(u32 service, u32 count, const char **args) {
    u16 text[1024];
    const u16 *list[16];
    int used = 0;
    if (count > 16 || (count && !args)) return fail(87);
    for (u32 i = 0; i < count; ++i) {
        int n = args[i] ? MultiByteToWideChar(0, 0, args[i], -1, text + used, 1024 - used) : 0;
        if (!n) return fail(87);
        list[i] = text + used;
        used += n;
    }
    return StartServiceW(service, count, count ? list : NULL);
}

int WIN(PropVariantClear, 4) PropVariantClear(void *value) {
    u16 *type = value;
    u32 *data = value;
    if (!value) return 0;
    switch (*type) {
    case 30: case 31: case 72: CoTaskMemFree(PTR(data[2])); break; // LPSTR, LPWSTR, CLSID
    case 65: CoTaskMemFree(PTR(data[3])); break;                   // BLOB
    default: return VariantClear(value);
    }
    data[0] = data[1] = data[2] = data[3] = 0;
    return 0;
}

// Copy what PropVariantClear releases. The other types are those of a VARIANT.
int WIN(PropVariantCopy, 8) PropVariantCopy(u32 *to, const u32 *from) {
    void *__stdcall CoTaskMemAlloc(u32);
    int __stdcall VariantCopy(void *, const void *);
    if (!to || !from) return 0x80070057;
    u32 at = 2, bytes = 0;
    const u8 *data = PTR(from[2]);
    switch (*(const u16 *)from) {
    case 30: while (data && data[bytes++]) {} break; // LPSTR
    case 31: // LPWSTR
        while (data && ((const u16 *)data)[bytes++]) {}
        bytes *= 2;
        break;
    case 72: bytes = data ? 16 : 0; break; // CLSID
    case 65: // BLOB
        at = 3;
        data = PTR(from[3]);
        bytes = data ? from[2] : 0;
        break;
    case 64: break; // FILETIME
    default:
        __builtin_memset(to, 0, 16);
        return VariantCopy(to, from);
    }
    u32 copy[4] = {from[0], from[1], from[2], from[3]};
    if (bytes) {
        void *memory = CoTaskMemAlloc(bytes);
        if (!memory) return 0x8007000e;
        __builtin_memcpy(memory, data, bytes);
        copy[at] = U(memory);
    }
    __builtin_memcpy(to, copy, sizeof copy);
    return 0;
}

// Output goes to the native terminal as a stream. There is no screen buffer,
// so these calls answer as they do for redirected handles.
int WIN(AllocConsole, 0) AllocConsole(void) { return fail(50); }
#define NO_SCREEN(name, bytes, ...) int WIN(name, bytes) name(__VA_ARGS__) { return fail(6); }
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-parameter"
NO_SCREEN(GetConsoleScreenBufferInfo, 8, u32 h, void *info)
NO_SCREEN(SetConsoleScreenBufferSize, 8, u32 h, u32 size)
NO_SCREEN(SetConsoleActiveScreenBuffer, 4, u32 h)
NO_SCREEN(SetConsoleWindowInfo, 12, u32 h, int absolute, const void *rect)
NO_SCREEN(GetLargestConsoleWindowSize, 4, u32 h)
NO_SCREEN(GetConsoleCursorInfo, 8, u32 h, void *info)
NO_SCREEN(SetConsoleCursorInfo, 8, u32 h, const void *info)
NO_SCREEN(SetConsoleCursorPosition, 8, u32 h, u32 at)
NO_SCREEN(GetNumberOfConsoleInputEvents, 8, u32 h, u32 *count)
NO_SCREEN(PeekConsoleInputA, 16, u32 h, void *out, u32 n, u32 *done)
NO_SCREEN(PeekConsoleInputW, 16, u32 h, void *out, u32 n, u32 *done)
NO_SCREEN(ReadConsoleInputA, 16, u32 h, void *out, u32 n, u32 *done)
NO_SCREEN(ReadConsoleInputW, 16, u32 h, void *out, u32 n, u32 *done)
NO_SCREEN(ReadConsoleOutputA, 20, u32 h, void *out, u32 size, u32 at, void *rect)
NO_SCREEN(WriteConsoleOutputA, 20, u32 h, const void *in, u32 size, u32 at, void *rect)
#pragma clang diagnostic pop

// ---- Shell, file dialogs, profiles, network and pipes
extern int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
extern u32 __stdcall SHGetFileInfoW(const void *, u32, void *, u32, u32);
extern u32 __stdcall ExtractIconW(u32, const u16 *, u32);
extern int __stdcall GetOpenFileNameW(void *);
extern int __stdcall GetSaveFileNameW(void *);
extern u32 __stdcall GetPrivateProfileStringA(const char *, const char *, const char *, char *, u32, const char *);
extern int __stdcall WritePrivateProfileStringA(const char *, const char *, const char *, const char *);
extern u32 __stdcall WNetGetConnectionW(const u16 *, u16 *, u32 *);
extern u32 __stdcall CreateNamedPipeW(const u16 *, u32, u32, u32, u32, u32, u32, const void *);
extern void *malloc(size_t);
extern void free(void *);

typedef struct {
    u32 icon, index, attributes;
    char name[260], type[80];
} FileInfoA;
u32 WIN(SHGetFileInfoA, 20) SHGetFileInfoA(const char *path, u32 attrs, FileInfoA *info, u32 size, u32 flags) {
    struct { u32 icon, index, attributes; u16 name[260], type[80]; } w = {0};
    u16 text[1024];
    int ok = 1;
    if (!info || size < sizeof *info) return (u32)fail(87);
    // An item identifier list is binary and shared by both forms.
    const void *item = flags & 8 ? (const void *)path : wide(path, text, 1024, &ok);
    u32 result = ok ? SHGetFileInfoW(item, attrs, &w, sizeof w, flags) : (u32)fail(87);
    if (!result) return 0;
    info->icon = w.icon;
    info->index = w.index;
    if (flags & 0x800) info->attributes = w.attributes;
    if (flags & 0x200 && !WideCharToMultiByte(0, 0, w.name, -1, info->name, 260, NULL, NULL)) info->name[0] = 0;
    if (flags & 0x400 && !WideCharToMultiByte(0, 0, w.type, -1, info->type, 80, NULL, NULL)) info->type[0] = 0;
    return result;
}
u32 WIN(ExtractIconA, 12) ExtractIconA(u32 instance, const char *file, u32 index) {
    u16 path[1024];
    int ok = 1;
    const u16 *w = wide(file, path, 1024, &ok);
    return ok ? ExtractIconW(instance, w, index) : (u32)fail(87);
}

// Convert a filter list with its empty string at the end.
static u16 *wide_list(const char *s) {
    int n = 0;
    while (s[n]) while (s[n++]) {}
    int units = MultiByteToWideChar(0, 0, s, n + 1, NULL, 0);
    u16 *out = units > 0 ? malloc((units + 1) * sizeof(u16)) : NULL;
    if (out) out[MultiByteToWideChar(0, 0, s, n + 1, out, units)] = 0;
    return out;
}
// OPENFILENAMEA has the fields of the wide form, with other text pointers.
static int choose_file_a(u32 *n, int(__stdcall *choose)(void *)) {
    enum { FILTER = 3, CUSTOM = 4, INDEX = 6, FILE = 7, CAPACITY = 8, TITLE = 9, TITLE_CAPACITY = 10, FOLDER = 11, CAPTION = 12,
           OFFSETS = 14, EXTENSION = 15 };
    if (!n || (n[0] != 76 && n[0] != 88)) return choose(n);
    u32 w[22] = {0}, capacity = n[CAPACITY], ok = 1;
    if (!n[FILE] || !capacity || capacity > 65536) return fail(87);
    u16 folder[520], caption[260], extension[16];
    __builtin_memcpy(w, n, n[0]);
    u16 *file = malloc(capacity * sizeof(u16)), *filter = n[FILTER] ? wide_list(PTR(n[FILTER])) : NULL;
    int fits = 1, result = 0;
    w[CUSTOM] = w[CUSTOM + 1] = w[TITLE] = w[TITLE_CAPACITY] = 0;
    w[FILE] = U(file);
    w[FILTER] = U(filter);
    w[FOLDER] = U(wide(PTR(n[FOLDER]), folder, 520, &fits));
    w[CAPTION] = U(wide(PTR(n[CAPTION]), caption, 260, &fits));
    w[EXTENSION] = U(wide(PTR(n[EXTENSION]), extension, 16, &fits));
    if (!file || (n[FILTER] && !filter)) ok = 0, SetLastError(8);
    else if (!fits || !MultiByteToWideChar(0, 0, PTR(n[FILE]), -1, file, capacity)) ok = 0, SetLastError(87);
    if (ok && choose(w)) {
        char *out = PTR(n[FILE]);
        // Several names end with an empty one.
        u32 units = 0;
        do while (units < capacity && file[units++]) {} while (n[13] & 0x200 && units < capacity && file[units]);
        if (n[13] & 0x200 && units < capacity) ++units;
        if (WideCharToMultiByte(0, 0, file, units, out, capacity, NULL, NULL)) {
            n[INDEX] = w[INDEX];
            n[13] = w[13];
            u32 name = 0, dot = 0;
            for (u32 i = 0; out[i]; ++i) {
                if (out[i] == '\\') name = i + 1, dot = 0;
                if (out[i] == '.') dot = i + 1;
            }
            n[OFFSETS] = name | dot << 16;
            char *title = PTR(n[TITLE]);
            if (title && n[TITLE_CAPACITY]) {
                u32 i = 0;
                for (; out[name + i] && i + 1 < n[TITLE_CAPACITY]; ++i) title[i] = out[name + i];
                title[i] = 0;
            }
            result = 1;
        }
    }
    free(file);
    free(filter);
    return result;
}
int WIN(GetOpenFileNameA, 4) GetOpenFileNameA(u32 *n) { return choose_file_a(n, GetOpenFileNameW); }
int WIN(GetSaveFileNameA, 4) GetSaveFileNameA(u32 *n) { return choose_file_a(n, GetSaveFileNameW); }

#define WIN_INI "C:\\Windows\\win.ini"
u32 WIN(GetProfileStringA, 20) GetProfileStringA(const char *section, const char *key, const char *fallback, char *out, u32 cap) {
    return GetPrivateProfileStringA(section, key, fallback, out, cap, WIN_INI);
}
int WIN(WriteProfileStringA, 12) WriteProfileStringA(const char *section, const char *key, const char *value) {
    return WritePrivateProfileStringA(section, key, value, WIN_INI);
}
u32 WIN(CreateNamedPipeA, 32) CreateNamedPipeA(const char *name, u32 open, u32 mode, u32 count, u32 out, u32 in, u32 timeout,
                                               const void *attrs) {
    u16 w[260];
    int ok = 1;
    const u16 *path = wide(name, w, 260, &ok);
    return ok ? CreateNamedPipeW(path, open, mode, count, out, in, timeout, attrs) : (fail(123), UINT32_MAX);
}

// No drive letter is a network connection, and no provider lists servers.
u32 WIN(WNetGetConnectionA, 12) WNetGetConnectionA(const char *local, char *remote, u32 *length) {
    u16 w[8];
    int ok = 1;
    (void)remote;
    const u16 *name = wide(local, w, 8, &ok);
    return ok ? WNetGetConnectionW(name, NULL, length) : 1200; // ERROR_BAD_DEVICE
}
u32 WIN(WNetGetUniversalNameA, 16) WNetGetUniversalNameA(const char *path, u32 level, void *out, u32 *size) {
    (void)out;
    return !path || !size || level < 1 || level > 2 ? 87 : 2250; // ERROR_NOT_CONNECTED
}
u32 WIN(WNetOpenEnumA, 20) WNetOpenEnumA(u32 scope, u32 type, u32 usage, void *resource, u32 *out) {
    (void)scope, (void)type, (void)usage, (void)resource;
    if (out) *out = 0;
    return out ? 1222 : 487; // ERROR_NO_NETWORK
}
u32 WIN(WNetEnumResourceA, 16) WNetEnumResourceA(u32 h, u32 *count, void *out, u32 *size) {
    return (void)h, (void)count, (void)out, (void)size, 6;
}
u32 WIN(WNetCloseEnum, 4) WNetCloseEnum(u32 h) { return (void)h, 6; }

// ---- Services without an implementation behind them
int WIN(WinHelpA, 16) WinHelpA(u32 window, const char *file, u32 command, u32 data) {
    (void)window, (void)file, (void)data;
    return command == 2 ? 1 : fail(50); // HELP_QUIT, there is no viewer for .hlp files
}
int WIN(WinHelpW, 16) WinHelpW(u32 window, const u16 *file, u32 command, u32 data) {
    (void)file;
    return WinHelpA(window, NULL, command, data);
}
// Font files are not registered system-wide. A program sees that none was added.
int WIN(AddFontResourceA, 4) AddFontResourceA(const char *file) { return (void)file, fail(50); }
int WIN(AddFontResourceW, 4) AddFontResourceW(const u16 *file) { return (void)file, fail(50); }
int WIN(RemoveFontResourceA, 4) RemoveFontResourceA(const char *file) { return (void)file, fail(2); }
int WIN(RemoveFontResourceW, 4) RemoveFontResourceW(const u16 *file) { return (void)file, fail(2); }
void WIN(CoFreeUnusedLibraries, 0) CoFreeUnusedLibraries(void) {} // libraries stay loaded
int WIN(IsEqualGUID, 8) IsEqualGUID(const void *a, const void *b) { return !__builtin_memcmp(a, b, 16); }
u32 WIN(GetActiveObject, 12) GetActiveObject(const void *clsid, void *reserved, void **out) {
    (void)clsid, (void)reserved;
    if (!out) return 0x80004003;
    *out = NULL;
    return 0x800401e3; // MK_E_UNAVAILABLE
}
