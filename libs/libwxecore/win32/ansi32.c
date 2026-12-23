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
