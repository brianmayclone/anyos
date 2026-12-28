// SPDX-License-Identifier: MIT
#include <stdint.h>
#include <stddef.h>
#include "child.h"
typedef uint32_t u32;
typedef uint16_t u16;
#define WIN(name, bytes) __declspec(dllexport)
#define IMPORT __declspec(dllimport)
#define DISPATCH_IMPORT extern
extern u32 GetLastError(void);
extern void SetLastError(u32);
extern int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
extern __declspec(noreturn) void ExitProcess(u32);
IMPORT u32 WxePipe(u32 *, u32);
IMPORT u32 WxeDescriptor(uintptr_t, u32, uintptr_t);
IMPORT u32 WxePeek(u32, void *, u32);
IMPORT uintptr_t WxeNamedPipe(u32, uintptr_t, uintptr_t, const void *);
IMPORT uint64_t WxeSpawnChild(const void *, const void *, u32, const void *);
IMPORT int WxeNativeDuplicate(uintptr_t, uintptr_t, uintptr_t, uintptr_t *, u32, int, u32);
IMPORT int WxeTerminateChild(u32, u32);
IMPORT u32 NtTerminateProcess(uintptr_t, u32);
#include "spawn_shared.h"

__declspec(dllexport) int TerminateProcess(uintptr_t process, u32 code) {
    if (!process) { SetLastError(87); return 0; }
    if (process == UINTPTR_MAX) ExitProcess(code);
    u32 status = NtTerminateProcess(process, code);
    if (status) SetLastError(status == 0xc0000008u ? 6 : 5);
    return !status;
}

static int launch(const void *app, const void *tail, const void *cwd, const u32 *streams,
                  const void *env, Result *out, int wide, u32 flags,
                  const StartupAttributes *attrs, const uint64_t *limits, u32 show) {
    if (limits) { SetLastError(50); return 0; }
    u32 priority = flags & PRIORITY_CLASSES;
    u32 mode = wide | 64 | show | (flags & 4 ? 128 : 0) | (cwd ? 2 : 0) |
               (env ? 4 : 0) | (attrs && attrs->handles ? 16 : 0);
    mode |= priority == IDLE_CLASS ? 1u << 16 : priority == BELOW_CLASS ? 2u << 16 :
            priority == NORMAL_CLASS ? 3u << 16 : priority ? 8 : 0;
    uintptr_t options[6] = {(uintptr_t)streams, (uintptr_t)cwd, (uintptr_t)env,
                            attrs ? (uintptr_t)attrs->handles : 0, attrs ? attrs->count : 0, 0};
    SetLastError(0);
    uint64_t result = WxeSpawnChild(app, tail, mode, mode & 22 ? (const void *)options : streams);
    u32 id = (u32)result;
    if (!id) {
        if (!GetLastError()) SetLastError(2);
        return 0;
    }
    uintptr_t process = result >> 32, own;
    if (!process) {
        WxeTerminateChild(id, 4);
        SetLastError(4);
        return 0;
    }
    if (!WxeNativeDuplicate(UINTPTR_MAX, process, UINTPTR_MAX, &own, 0, 0, 2)) {
        u32 error = GetLastError();
        TerminateProcess(process, error);
        CloseHandle(process);
        SetLastError(error);
        return 0;
    }
    *out = (Result){process, FIRST_TAG | (own & 0xffff), id, id};
    return 1;
}

// The native service takes a UTF-16 environment for either command encoding.
static int create(const void *app, void *line, void *pa, void *ta, int inherit, u32 flags,
                  void *env, const void *cwd, Startup *si, Result *out, int wide) {
    u16 *block = NULL;
    if (env && !(flags & 0x400)) {
        const char *s = env;
        unsigned n = 1;
        while (n < 32767 && (s[n-1] || s[n])) ++n;
        if (n == 32767) { SetLastError(87); return 0; }
        block = HeapAlloc(GetProcessHeap(), 0, (n + 1) * sizeof(u16));
        if (!block) { SetLastError(8); return 0; }
        if (!MultiByteToWideChar(0, 0, s, n+1, block, n+1)) {
            HeapFree(GetProcessHeap(), 0, block);
            SetLastError(1113);
            return 0;
        }
        flags |= 0x400;
        env = block;
    }
    int ok = spawn(app, line, pa, ta, inherit, flags, env, cwd, si, out, wide, NULL);
    if (block) {
        u32 error = GetLastError();
        HeapFree(GetProcessHeap(), 0, block);
        SetLastError(error);
    }
    return ok;
}
#include "spawn_entry.h"

__declspec(dllexport) int DuplicateHandle(uintptr_t src, uintptr_t object, uintptr_t dst,
                                        uintptr_t *out, u32 access, int inherit, u32 flags) {
    if (!FIRST(object)) return WxeNativeDuplicate(src, object, dst, out, access, inherit, flags);
    if (!out || (flags & ~3u)) { SetLastError(87); return 0; }
    // Like the shared dispatcher, keep first-thread handles local. A process
    // access mask is not interchangeable with a thread access mask.
    if (src != UINTPTR_MAX || dst != UINTPTR_MAX || !(flags & 2) || inherit) {
        SetLastError(50);
        return 0;
    }
    uintptr_t copy;
    if (!WxeNativeDuplicate(src, OWNER(object), dst, &copy, 0, 0, flags)) return 0;
    *out = FIRST_TAG | (copy & 0xffff);
    return 1;
}
