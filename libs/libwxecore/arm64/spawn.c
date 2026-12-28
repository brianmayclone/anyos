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
extern int SetFileCompletionNotificationModes(uintptr_t, uint8_t);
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
    u32 priority = flags & PRIORITY_CLASSES;
    u32 mode = wide | 64 | show | (flags & 4 ? 128 : 0) | (cwd ? 2 : 0) |
               (env ? 4 : 0) | (attrs && attrs->handles ? 16 : 0) |
               (flags & 0x200 ? 0x40000 : 0); // CREATE_NEW_PROCESS_GROUP
    mode |= priority == IDLE_CLASS ? 1u << 16 : priority == BELOW_CLASS ? 2u << 16 :
            priority == NORMAL_CLASS ? 3u << 16 : priority ? 8 : 0;
    // Option 5 carries additional restrictions. The kernel combines them
    // with the caller's limits before the child can run.
    if (limits) mode |= 256;
    uintptr_t options[6] = {(uintptr_t)streams, (uintptr_t)cwd, (uintptr_t)env,
                            attrs ? (uintptr_t)attrs->handles : 0, attrs ? attrs->count : 0, limits ? *limits : 0};
    SetLastError(0);
    uint64_t result = WxeSpawnChild(app, tail, mode, mode & (22 | 256) ? (const void *)options : streams);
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
__declspec(dllexport) int WxeCreateProcessWithLimits(
    const void *app, void *line, void *pa, void *ta, int inherit, u32 flags,
    void *env, const void *cwd, Startup *si, Result *out, int wide, const uint64_t *limits) {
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
    int ok = spawn(app, line, pa, ta, inherit, flags, env, cwd, si, out, wide, limits);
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
    // DUPLICATE_CLOSE_SOURCE without a destination only closes the source.
    if (src == UINTPTR_MAX && !dst && (flags & 1)) return CloseHandle(object);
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

// Job membership and descendant accounting live in the kernel. Serialize
// name lookup, handle reuse and last close in the calling process.
IMPORT uint64_t WxeRestrict(u32, uintptr_t, uint64_t);
#define DISPATCH_JOB UINT64_C(0x5c00000000)
#define DISPATCH_ID_MASK 0xffffffu
static unsigned job_lock;
static void enter(void) {
    while (__atomic_exchange_n(&job_lock, 1, __ATOMIC_ACQUIRE)) __asm__("yield");
}
static void leave(void) { __atomic_store_n(&job_lock, 0, __ATOMIC_RELEASE); }
#include "job_shared.h"

int WIN(SetInformationJobObject, 16)
SetInformationJobObject(uintptr_t handle, u32 cls, const void *input, u32 size) {
    enter();
    Job *j = job_lookup(handle);
    if (!j) return job_failure(6);
    if (cls != 2 && cls != 9) return job_failure(50);
    if (!input || size != (cls == 2 ? 64 : 144)) return job_failure(24);
    const u32 *fields = input;
    u32 flags = fields[4];
    if ((flags & LIMIT_BREAKAWAY_OK) && !(flags & LIMIT_SILENT)) return job_failure(50);
    if (flags & ~(LIMIT_ACTIVE | LIMIT_DIE | LIMIT_BREAKAWAY_OK | LIMIT_SILENT | KILL_ON_CLOSE))
        return job_failure(50);
    if ((flags & KILL_ON_CLOSE) && WxeTerminateChild(0, 0) != 2) return job_failure(50);
    u32 most = flags & LIMIT_ACTIVE ? fields[10] : ~0u;
    if (!WxeRestrict(JOB_MOST, j->id, most)) return job_failure(GetLastError());
    if (((j->flags ^ flags) & LIMIT_SILENT) &&
        !WxeRestrict(JOB_RELEASE, j->id, (flags & LIMIT_SILENT) != 0)) {
        u32 error = GetLastError();
        WxeRestrict(JOB_MOST, j->id, j->flags & LIMIT_ACTIVE ? j->most : ~0u);
        return job_failure(error);
    }
    j->flags = flags;
    j->most = flags & LIMIT_ACTIVE ? most : 0;
    leave();
    return 1;
}

extern uintptr_t OpenProcess(u32, int, u32);
extern u32 GetCurrentProcessId(void);
int WIN(AssignProcessToJobObject, 8)
AssignProcessToJobObject(uintptr_t handle, uintptr_t process) {
    enter();
    Job *j = job_lookup(handle);
    if (!j) return job_failure(6);
    // The job service requires a real process handle even for the caller.
    int self = process == UINTPTR_MAX;
    if (self) {
        process = OpenProcess(0x101, 0, GetCurrentProcessId());
        if (!process) return job_failure(GetLastError());
    }
    int joined = WxeRestrict(JOB_JOIN, process, j->id) != 0;
    u32 error = GetLastError();
    if (self) CloseHandle(process);
    if (!joined) return job_failure(error);
    leave();
    return 1;
}

int close_job(uintptr_t handle) {
    enter();
    Job *j = job_lookup(handle);
    if (!j) return job_failure(6);
    if (j->refs > 1) --j->refs;
    else {
        if ((j->flags & KILL_ON_CLOSE) && !terminate_members(j, 0)) return job_failure(5);
        if (!WxeRestrict(JOB_CLOSE, j->id, 0)) return job_failure(GetLastError());
        *j = (Job){0};
    }
    leave();
    return 1;
}
