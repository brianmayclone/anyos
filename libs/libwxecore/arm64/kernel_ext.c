// SPDX-License-Identifier: MIT
// Services with an extra selector after the public Win32 arguments.
#include <stdint.h>
#define IMPORT __declspec(dllimport)
#define EXPORT __declspec(dllexport)
IMPORT unsigned WxeDriveType(const void *, unsigned);
EXPORT unsigned GetDriveTypeA(const char *p) { return WxeDriveType(p, 0); }
EXPORT unsigned GetDriveTypeW(const uint16_t *p) { return WxeDriveType(p, 1); }

IMPORT int WxeSnapshotStep(uintptr_t, void *, unsigned);
#define STEP(name, mode) EXPORT int name(uintptr_t h, void *p) { return WxeSnapshotStep(h, p, mode); }
STEP(Process32FirstW, 1)
STEP(Process32NextW, 0)
STEP(Thread32First, 3)
STEP(Thread32Next, 2)
STEP(Module32FirstW, 5)
STEP(Module32NextW, 4)

extern unsigned GetTempPathW(unsigned, uint16_t *);
EXPORT unsigned GetTempPath2W(unsigned n, uint16_t *p) { return GetTempPathW(n, p); }
EXPORT void DebugBreak(void) { __asm__ volatile("brk #0xf000"); }

// Keep optional advapi32 out of the kernel32 import graph. The shared NLS
// routines use the desktop language when no per-user override is available.
extern void *GetModuleHandleW(const uint16_t *);
extern void *GetProcAddress(void *, const char *);
extern unsigned GetLastError(void);
extern void SetLastError(unsigned);
static void *advapi(const char *name) {
    unsigned error = GetLastError();
    void *module = GetModuleHandleW(L"advapi32.dll");
    void *result = module ? GetProcAddress(module, name) : 0;
    SetLastError(error);
    return result;
}
long RegGetValueW(uintptr_t h, const uint16_t *key, const uint16_t *name,
                  unsigned flags, unsigned *type, void *data, unsigned *bytes) {
    typedef long (*Get)(uintptr_t, const uint16_t *, const uint16_t *, unsigned,
                        unsigned *, void *, unsigned *);
    Get get = (Get)advapi("RegGetValueW");
    return get ? get(h, key, name, flags, type, data, bytes) : 2;
}
int close_token(void *h) {
    typedef int (*Close)(void *);
    Close close = (Close)advapi("WxeCloseToken");
    if (close) return close(h);
    SetLastError(6);
    return 0;
}

extern void *GetProcessHeap(void);
extern void *HeapAlloc(void *, unsigned, uintptr_t);
extern int HeapFree(void *, unsigned, void *);
void *malloc(uintptr_t size) { return HeapAlloc(GetProcessHeap(), 0, size); }
void free(void *p) { if (p) HeapFree(GetProcessHeap(), 0, p); }

IMPORT const uint8_t *RtlGetCurrentPeb(void);
static int version(unsigned *out, unsigned base) {
    if (!out || (*out != base && *out != base + 8)) { SetLastError(87); return 0; }
    const unsigned *v = (const unsigned *)(RtlGetCurrentPeb() + 0x118);
    out[1] = v[0];
    out[2] = v[1];
    out[3] = v[2] & 65535;
    out[4] = 2; // VER_PLATFORM_WIN32_NT
    for (unsigned i = 5; i < *out / 4; ++i) out[i] = 0;
    if (*out > base) out[base / 4 + 1] = 1u << 16;
    return 1;
}
EXPORT int GetVersionExW(unsigned *out) { return version(out, 276); }
EXPORT int GetVersionExA(unsigned *out) { return version(out, 148); }
EXPORT unsigned GetVersion(void) {
    const unsigned *v = (const unsigned *)(RtlGetCurrentPeb() + 0x118);
    return v[0] | (v[1] << 8) | (v[2] << 16);
}
