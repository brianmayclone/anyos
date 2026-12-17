// SPDX-License-Identifier: MIT
// The initial thread and process have independent handles but one lifetime
// in the current WXE32 runtime. All status checks go through the kernel's
// owned-child lookup. Cache a completed wait until both handles are closed.
#include "runtime.h"
enum { HANDLES = 0x51000000, COUNT = 64 };
typedef struct {
    u32 tid, open, done, code;
} Child;
static Child children[COUNT];

int WIN(ProcessIdToSessionId, 8) ProcessIdToSessionId(u32 pid, u32 *session) {
    if (!pid || !session) {
        SetLastError(87);
        return 0;
    }
    // WXE starts owned children in the caller's desktop. Only the current
    // process and children with a retained process handle are queryable.
    if (pid != DWORD(teb() + 0x20)) {
        unsigned i = 0;
        while (i < COUNT && (!(children[i].open & 1) || children[i].tid != pid))
            i++;
        if (i == COUNT) {
            SetLastError(5);
            return 0;
        }
    }
    *session = DWORD(DWORD(teb() + 0x30) + 0x1d4);
    return 1;
}

static Child *lookup(u32 h) {
    unsigned id = (h - HANDLES) / 2;
    if (id < COUNT && (children[id].open & (1u << (h & 1))))
        return &children[id];
    SetLastError(6);
    return NULL;
}
static u32 unit(const void *p, unsigned pos, int wide) {
    return wide ? ((const u16 *)p)[pos] : ((const u8 *)p)[pos];
}
static int spawn(const void *app, const void *line, void *pa, void *ta, int inherit, u32 flags,
                 const void *env, const void *cwd, const u32 *startup, u32 *out, int wide) {
    if (!startup || *startup < 68 || !out || (!app && !line)) {
        SetLastError(87);
        return 0;
    }
    // WXE starts console children without allocating a new console and
    // uses NORMAL_PRIORITY_CLASS. STARTF_USESTDHANDLES selects a remap.
    if (pa || ta || (flags & ~0x08000020u) || env || cwd || (startup[11] & ~0x100u) ||
        (startup[11] && !inherit)) {
        SetLastError(50);
        return 0;
    }
    u16 name[512];
    const void *tail = NULL;
    if (line) {
        unsigned n = 0, i = 0;
        int quoted = 0;
        while (unit(line, i, wide) == ' ' || unit(line, i, wide) == '\t')
            i++;
        while (unit(line, i, wide)) {
            u32 ch = unit(line, i++, wide);
            if (ch == '"') {
                quoted = !quoted;
                continue;
            }
            if (!quoted && (ch == ' ' || ch == '\t'))
                break;
            if (n >= 511) {
                SetLastError(206);
                return 0;
            }
            if (wide)
                name[n++] = ch;
            else
                ((u8 *)name)[n++] = ch;
        }
        if (quoted) {
            SetLastError(87);
            return 0;
        }
        if (wide)
            name[n] = 0;
        else
            ((u8 *)name)[n] = 0;
        if (!app)
            app = name;
        while (unit(line, i, wide) == ' ' || unit(line, i, wide) == '\t')
            i++;
        if (unit(line, i, wide))
            tail = (const u8 *)line + i * (wide ? 2 : 1);
    }
    if (!app || !unit(app, 0, wide)) {
        SetLastError(87);
        return 0;
    }
    unsigned slot = 0;
    while (slot < COUNT && children[slot].open)
        slot++;
    if (slot == COUNT) {
        SetLastError(4);
        return 0;
    }
    const u32 standard[3] = {0, 1, 2};
    const u32 *streams = startup[11] ? startup + 14 : standard;
    u32 tid = wxe_call(0x29f, U(app), U(tail), wide, inherit ? U(streams) : 0);
    if (!tid) {
        SetLastError(2);
        return 0;
    }
    children[slot] = (Child){tid, 3, 0, 0};
    out[0] = HANDLES + slot * 2;
    out[1] = out[0] + 1;
    out[2] = out[3] = tid;
    return 1;
}
int WIN(CreateProcessW, 40) CreateProcessW(const u16 *app, u16 *line, void *pa, void *ta, int inherit,
                                           u32 flags, void *env, const u16 *cwd, u32 *startup, u32 *out) {
    return spawn(app, line, pa, ta, inherit, flags, env, cwd, startup, out, 1);
}
int WIN(CreateProcessA, 40) CreateProcessA(const char *app, char *line, void *pa, void *ta, int inherit,
                                           u32 flags, void *env, const char *cwd, u32 *startup, u32 *out) {
    return spawn(app, line, pa, ta, inherit, flags, env, cwd, startup, out, 0);
}
static int poll(Child *c) {
    if (!c)
        return 0;
    if (c->done)
        return 1;
    u32 state = wxe_call(0x2a0, c->tid, U(&c->code), 0, 0);
    if (state == 1)
        c->done = 1;
    if (!state)
        SetLastError(6);
    return state;
}
int WIN(GetExitCodeProcess, 8) GetExitCodeProcess(u32 h, u32 *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    if (h & 1) {
        SetLastError(6);
        return 0;
    }
    Child *c = lookup(h);
    if (!poll(c))
        return 0;
    *out = c->done ? c->code : 259;
    return 1;
}
extern u32 wait_timer(u32, u32);
u32 WIN(WaitForSingleObject, 8) WaitForSingleObject(u32 h, u32 ms) {
    if ((h >> 24) == 0x54)
        return wait_timer(h, ms);
    if ((h >> 24) == 0x52) {
        u32 r = wxe_call(0x274, h, ms, 0, 0);
        if (r == UINT32_MAX)
            SetLastError(6);
        return r;
    }
    Child *c = lookup(h);
    if (!c)
        return UINT32_MAX;
    u32 start = GetTickCount();
    for (;;) {
        int state = poll(c);
        if (!state)
            return UINT32_MAX;
        if (state == 1)
            return 0;
        if (ms != UINT32_MAX && GetTickCount() - start >= ms)
            return 258;
        Sleep(1);
    }
}
extern int close_token(u32 handle);
extern int close_port(u32);
extern int close_timer(u32);
int WIN(CloseHandle, 4) CloseHandle(u32 h) {
    if ((h >> 24) == 0x54)
        return close_timer(h);
    if ((h >> 24) == 0x53)
        return close_port(h);
    if ((h >> 24) == 0x52) {
        if (wxe_call(3, h, 0, 0, 0) == 0)
            return 1;
        SetLastError(6);
        return 0;
    }
    if ((h >> 24) == 0x5a)
        return close_token(h);
    if (h < HANDLES) {
        if (wxe_call(3, h, 0, 0, 0) == 0)
            return 1;
        SetLastError(6);
        return 0;
    }
    Child *c = lookup(h);
    if (!c)
        return 0;
    c->open &= ~(1u << (h & 1));
    if (!c->open && !c->done)
        wxe_call(0x2a0, c->tid, 0, 1, 0);
    return 1;
}

// The WXE loader starts each process in NORMAL_PRIORITY_CLASS. Scheduler
// priority changes to individual threads are relative to that base.
u32 WIN(GetPriorityClass, 4) GetPriorityClass(u32 handle) {
    if (handle != UINT32_MAX && ((handle & 1) || !lookup(handle))) {
        SetLastError(6);
        return 0;
    }
    return 0x20;
}

// WXE32 has no queued user APCs yet. Both alertable and non-alertable
// waits observe the same owned child and deadline.
u32 WIN(WaitForSingleObjectEx, 12) WaitForSingleObjectEx(u32 h, u32 ms, int alertable) {
    (void)alertable;
    return WaitForSingleObject(h, ms);
}

// Kernel WXE objects are shared with Win64. Reject unsupported security
// descriptors and inheritance before allocating a handle.
static u32 fail(u32 error) {
    SetLastError(error);
    return 0;
}
static int local_access(const u32 *attrs) { return !attrs || (*attrs == 12 && !attrs[1] && !attrs[2]); }
static u32 event(const u32 *attrs, const void *name, u32 flags, u32 access) {
    if ((flags & ~3u) || (access & ~0x1f0003u))
        return fail(87);
    if (!local_access(attrs) || name || (access & 0x100002) != 0x100002)
        return fail(50);
    u32 h = wxe_call(0x270, 0, flags & 1, flags >> 1, 0);
    return h ? h : fail(8);
}
u32 WIN(CreateEventExW, 16) CreateEventExW(const u32 *attrs, const u16 *name, u32 flags, u32 access) {
    return event(attrs, name, flags, access);
}
u32 WIN(CreateEventExA, 16) CreateEventExA(const u32 *attrs, const char *name, u32 flags, u32 access) {
    return event(attrs, name, flags, access);
}
u32 WIN(CreateEventW, 16) CreateEventW(const u32 *attrs, int manual, int initial, const u16 *name) {
    return event(attrs, name, !!manual | (!!initial << 1), 0x1f0003);
}
u32 WIN(CreateEventA, 16) CreateEventA(const u32 *attrs, int manual, int initial, const char *name) {
    return event(attrs, name, !!manual | (!!initial << 1), 0x1f0003);
}
int WIN(SetEvent, 4) SetEvent(u32 h) { return wxe_call(0x271, h, 0, 0, 0) ? 1 : fail(6); }
int WIN(ResetEvent, 4) ResetEvent(u32 h) { return wxe_call(0x272, h, 0, 0, 0) ? 1 : fail(6); }
static u32 mutex(const u32 *attrs, const void *name, u32 flags, u32 access, int wide) {
    if ((flags & ~1u) || (access & ~0x1f0001u))
        return fail(87);
    // MUTEX_MODIFY_STATE is reserved. SYNCHRONIZE suffices to acquire
    // ownership. ReleaseMutex still checks the owner in the kernel.
    if (!local_access(attrs) || !(access & 0x100000))
        return fail(50);
    u32 h = wxe_call(wide ? 0x29c : 0x289, 0, flags, U(name), 0);
    return !h && !name ? fail(8) : h;
}
u32 WIN(CreateMutexExW, 16) CreateMutexExW(const u32 *attrs, const u16 *name, u32 flags, u32 access) {
    return mutex(attrs, name, flags, access, 1);
}
u32 WIN(CreateMutexExA, 16) CreateMutexExA(const u32 *attrs, const char *name, u32 flags, u32 access) {
    return mutex(attrs, name, flags, access, 0);
}
u32 WIN(CreateMutexA, 12) CreateMutexA(const u32 *attrs, int initial, const char *name) {
    return mutex(attrs, name, !!initial, 0x1f0001, 0);
}
u32 WIN(CreateMutexW, 12) CreateMutexW(const u32 *attrs, int initial, const u16 *name) {
    return mutex(attrs, name, !!initial, 0x1f0001, 1);
}
int WIN(ReleaseMutex, 4) ReleaseMutex(u32 h) { return wxe_call(0x28a, h, 0, 0, 0) ? 1 : fail(288); }
static u32 semaphore(const u32 *attrs, int initial, int max, const void *name) {
    if (initial < 0 || initial > max || max <= 0)
        return fail(87);
    if (!local_access(attrs) || name)
        return fail(50);
    u32 h = wxe_call(0x28b, 0, initial, max, 0);
    return h ? h : fail(8);
}
u32 WIN(CreateSemaphoreA, 16) CreateSemaphoreA(const u32 *attrs, int initial, int max, const char *name) {
    return semaphore(attrs, initial, max, name);
}
u32 WIN(CreateSemaphoreW, 16) CreateSemaphoreW(const u32 *attrs, int initial, int max, const u16 *name) {
    return semaphore(attrs, initial, max, name);
}
int WIN(ReleaseSemaphore, 12) ReleaseSemaphore(u32 h, int count, int *prev) {
    if (count <= 0)
        return fail(87);
    return wxe_call(0x28c, h, count, U(prev), 0) ? 1 : fail(298);
}
u32 WIN(WaitForMultipleObjectsEx, 20)
    WaitForMultipleObjectsEx(u32 count, const u32 *handles, int all, u32 ms, int alertable) {
    if (!handles || !count || count > 64) {
        SetLastError(87);
        return UINT32_MAX;
    }
    if (count == 1)
        return WaitForSingleObjectEx(handles[0], ms, alertable);
    // Sequentially acquiring several objects would consume signals even
    // on timeout. A multi-object wait-all needs an atomic kernel operation.
    if (all) {
        SetLastError(50);
        return UINT32_MAX;
    }
    u32 start = GetTickCount();
    for (;;) {
        for (u32 i = 0; i < count; i++) {
            u32 status = WaitForSingleObject(handles[i], 0);
            if (status == UINT32_MAX)
                return status;
            if (status != 258)
                return status + i;
        }
        if (ms != UINT32_MAX && GetTickCount() - start >= ms)
            return 258;
        Sleep(1);
    }
}
u32 WIN(WaitForMultipleObjects, 16) WaitForMultipleObjects(u32 count, const u32 *handles, int all, u32 ms) {
    return WaitForMultipleObjectsEx(count, handles, all, ms, 0);
}
