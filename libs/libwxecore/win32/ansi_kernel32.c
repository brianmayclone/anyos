// SPDX-License-Identifier: MIT
// PE32 ANSI forms of file, module and message box calls. The kernel reads
// narrow text as UTF-8, while these calls use the ANSI code page.
#include "runtime.h"
extern void *malloc(size_t);
extern void free(void *);
extern u32 __stdcall GetLastError(void);
extern int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
extern int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
extern u32 __stdcall CreateFileW(const u16 *, u32, u32, const u32 *, u32, u32, u32);
extern u32 __stdcall GetFileAttributesW(const u16 *);
extern u32 __stdcall GetModuleFileNameW(u32, u16 *, u32);
extern u16 *__stdcall GetCommandLineW(void);
extern int __stdcall MessageBoxW(u32, const u16 *, const u16 *, u32);

// A copy to free, or NULL for a missing string or without memory.
static u16 *widen(const char *text) {
    int n = text ? MultiByteToWideChar(0, 0, text, -1, NULL, 0) : 0;
    u16 *wide = n > 0 ? malloc(n * sizeof *wide) : NULL;
    if (wide) MultiByteToWideChar(0, 0, text, -1, wide, n);
    return wide;
}

int WIN(MessageBoxA, 16) MessageBoxA(u32 owner, const char *text, const char *caption, u32 flags) {
    u16 *t = widen(text), *c = widen(caption);
    int answer = 0;
    if ((text && !t) || (caption && !c)) SetLastError(8);
    else answer = MessageBoxW(owner, t, c, flags);
    free(t);
    free(c);
    return answer;
}

u32 WIN(GetFileAttributesA, 4) GetFileAttributesA(const char *name) {
    u16 *path = widen(name);
    if (!path) {
        SetLastError(name ? 8 : 3);
        return UINT32_MAX;
    }
    u32 attributes = GetFileAttributesW(path), error = GetLastError();
    free(path);
    SetLastError(error);
    return attributes;
}

u32 WIN(CreateFileA, 28)
CreateFileA(const char *name, u32 access, u32 share, const u32 *attrs, u32 mode, u32 flags, u32 source) {
    u16 *path = widen(name);
    if (!path) {
        SetLastError(name ? 8 : 3);
        return UINT32_MAX;
    }
    u32 file = CreateFileW(path, access, share, attrs, mode, flags, source), error = GetLastError();
    free(path);
    SetLastError(error);
    return file;
}

u32 WIN(GetModuleFileNameA, 12) GetModuleFileNameA(u32 module, char *out, u32 capacity) {
    enum { LONGEST = 1024 };
    u16 path[LONGEST];
    if (!out || !capacity) {
        SetLastError(87);
        return 0;
    }
    u32 n = GetModuleFileNameW(module, path, LONGEST);
    if (!n || n >= LONGEST) return 0;
    char text[2 * LONGEST];
    u32 size = WideCharToMultiByte(0, 0, path, n, text, sizeof text, NULL, NULL);
    u32 copied = size < capacity ? size : capacity - 1;
    __builtin_memcpy(out, text, copied);
    out[copied] = 0;
    if (size < capacity) return size;
    SetLastError(122);
    return capacity;
}

// The program may keep and change the text, so all calls return one copy.
char *WIN(GetCommandLineA, 0) GetCommandLineA(void) {
    static char *line;
    char *known = __atomic_load_n(&line, __ATOMIC_ACQUIRE);
    if (known) return known;
    const u16 *wide = GetCommandLineW();
    int n = WideCharToMultiByte(0, 0, wide, -1, NULL, 0, NULL, NULL);
    char *text = n > 0 ? malloc(n) : NULL;
    if (!text) return NULL;
    WideCharToMultiByte(0, 0, wide, -1, text, n, NULL, NULL);
    if (__atomic_compare_exchange_n(&line, &known, text, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) return text;
    free(text);
    return known;
}
