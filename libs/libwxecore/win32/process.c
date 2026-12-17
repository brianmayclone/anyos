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
u32 WIN(WaitForSingleObject, 8) WaitForSingleObject(u32 h, u32 ms) {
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
int WIN(CloseHandle, 4) CloseHandle(u32 h) {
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
