// SPDX-License-Identifier: MIT
// Restart Manager file sessions. Registration is additive. RmGetList
// takes a fresh snapshot of WXE files held open by the current user.
#include "dispatcher.h"

extern void *malloc(size_t);
extern void free(void *);
extern void *memcpy(void *, const void *, size_t);
extern uint8_t __stdcall SystemFunction036(void *, u32);
#ifdef _M_IX86
static u32 WxeRestartList(u32 n, const void *paths, void *out, u32 *sizes) {
    return wxe_call(0x2c4, n, U(paths), U(out), U(sizes));
}
#else
DISPATCH_IMPORT u32 WxeRestartList(u32, const void *, void *, u32 *);
#endif

typedef u16 Path[260];
// One program, process or service that must not be ended or started again.
typedef struct {
    u32 action, trigger; // trigger: 1 program file, 2 process, 3 service
    union {
        Path name;
        u32 process[3]; // id and start time
    };
} Filter;
enum { FILTERS = 64 };
typedef struct {
    u32 id, active, count, filters;
    Path *paths;
    Filter *filter;
} Session;

static Session sessions[64];
static u32 generation;
static uint8_t busy;
static void lock(void) {
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void unlock(void) { __atomic_clear(&busy, __ATOMIC_RELEASE); }

// Keep registered memory stable across queries, with no table lock
// held when calling the allocator or kernel.
static u32 acquire(u32 id, Session **out) {
    Session *s = &sessions[id & 63];
    lock();
    u32 error = (!id || id != s->id) ? 6 : s->active ? 170 : 0;
    if (!error) {
        s->active = 1;
        *out = s;
    }
    unlock();
    return error;
}

static u32 release(Session *s, u32 status) {
    lock();
    s->active = 0;
    unlock();
    return status;
}

u32 WIN(RmStartSession, 12) RmStartSession(u32 *out, u32 flags, u16 *key) {
    if (!out || !key || flags)
        return 160;
    *out = 0;
    key[0] = 0;
    uint8_t bytes[16];
    if (!SystemFunction036(bytes, sizeof bytes))
        return 31;
    lock();
    for (u32 i = 0; i < 64; i++) {
        if (sessions[i].id)
            continue;
        u32 id = 0x5f000000u | ((++generation & 0x3ffffu) << 6) | i;
        sessions[i] = (Session){.id = id};
        unlock();
        const char *hex = "0123456789abcdef";
        for (u32 j = 0; j < 16; j++) {
            key[j * 2] = hex[bytes[j] >> 4];
            key[j * 2 + 1] = hex[bytes[j] & 15];
        }
        key[32] = 0;
        *out = id;
        return 0;
    }
    unlock();
    return 353; // ERROR_MAX_SESSIONS_REACHED
}

u32 WIN(RmEndSession, 4) RmEndSession(u32 id) {
    Session *s;
    u32 result = acquire(id, &s);
    if (result)
        return result;
    Path *paths = s->paths;
    Filter *filter = s->filter;
    lock();
    *s = (Session){0};
    unlock();
    free(paths);
    free(filter);
    return 0;
}

u32 WIN(RmRegisterResources, 28)
    RmRegisterResources(u32 id, u32 count, const u16 *const *names, u32 apps, const void *processes,
                        u32 services, const u16 *const *service_names) {
    if ((count && !names) || (apps && !processes) || (services && !service_names))
        return 160;
    if (apps || services)
        return 50; // Never silently discard unsupported resource types.
    Session *s;
    u32 result = acquire(id, &s);
    if (result)
        return result;
    if (!count)
        return release(s, 0);
    if (count > 1024 - s->count)
        return release(s, 14);
    Path *paths = malloc((s->count + count) * sizeof(Path));
    if (!paths)
        return release(s, 14);
    if (s->count)
        memcpy(paths, s->paths, s->count * sizeof(Path));
    for (u32 i = 0; i < count; i++) {
        const u16 *source = names[i];
        if (!source || (source[0] != 'C' && source[0] != 'c') || source[1] != ':' ||
            (source[2] != '/' && source[2] != '\\')) {
            free(paths);
            return release(s, 160);
        }
        u32 n = 0;
        while (n < 260 && source[n])
            n++;
        if (n == 260) {
            free(paths);
            return release(s, 206);
        }
        memcpy(paths[s->count + i], source, (n + 1) * sizeof(u16));
    }
    free(s->paths);
    s->paths = paths;
    s->count += count;
    return release(s, 0);
}

u32 WIN(RmGetList, 20) RmGetList(u32 id, u32 *needed, u32 *count, void *info, u32 *reboot) {
    if (!needed || !count || !reboot || (*count && !info))
        return 160;
    Session *s;
    u32 result = acquire(id, &s);
    if (result)
        return result;
    u32 size = *count;
    result = WxeRestartList(s->count, s->paths, info, &size);
    *needed = result == 0 || result == 234 ? size : 0;
    *count = result == 0 ? size : 0;
    *reboot = 0;
    return release(s, result);
}

// Programs that use a registered file have to be closed by the user: WXE does
// not end them. With none in use there is nothing to shut down or restart.
typedef void(__stdcall *RmStatus)(u32 percent);
u32 WIN(RmShutdown, 12) RmShutdown(u32 id, u32 flags, RmStatus status) {
    if (flags & ~0x11u)
        return 160;
    Session *s;
    u32 result = acquire(id, &s);
    if (result)
        return result;
    u32 users = 0;
    result = WxeRestartList(s->count, s->paths, NULL, &users);
    if (result == 234)
        result = 351; // ERROR_FAIL_SHUTDOWN
    release(s, 0);
    if (!result && status)
        status(100);
    return result;
}

u32 WIN(RmRestart, 12) RmRestart(u32 id, u32 flags, RmStatus status) {
    if (flags)
        return 160;
    Session *s;
    u32 result = acquire(id, &s);
    if (result)
        return result;
    release(s, 0);
    if (status)
        status(100);
    return 0;
}

static u32 parse_filter(Filter *f, const u16 *module, const u32 *process, const u16 *service) {
    if (!!module + !!process + !!service != 1)
        return 160;
    f->trigger = module ? 1 : process ? 2 : 3;
    if (process) {
        memcpy(f->process, process, sizeof f->process);
        return 0;
    }
    const u16 *source = module ? module : service;
    u32 n = 0;
    while (n < 260 && source[n])
        n++;
    if (n == 260)
        return 206;
    memcpy(f->name, source, (n + 1) * sizeof(u16));
    return n ? 0 : 160;
}

static u16 fold(u16 c) { return c >= 'A' && c <= 'Z' ? c + 32 : c == '/' ? '\\' : c; }
static u32 find_filter(const Session *s, const Filter *f) {
    for (u32 i = 0; i < s->filters; i++) {
        const Filter *g = &s->filter[i];
        if (g->trigger != f->trigger)
            continue;
        u32 n = 0;
        if (f->trigger == 2) {
            while (n < 3 && g->process[n] == f->process[n])
                n++;
            if (n == 3)
                return i;
            continue;
        }
        while (g->name[n] && fold(g->name[n]) == fold(f->name[n]))
            n++;
        if (!g->name[n] && !f->name[n])
            return i;
    }
    return s->filters;
}

// Both actions, 1 (no restart) and 2 (no shutdown), always hold because
// RmShutdown and RmRestart never end or start a program.
u32 WIN(RmAddFilter, 20)
    RmAddFilter(u32 id, const u16 *module, const u32 *process, const u16 *service, u32 action) {
    Filter f = {.action = action};
    u32 result = action != 1 && action != 2 ? 160 : parse_filter(&f, module, process, service);
    Session *s;
    if (result || (result = acquire(id, &s)))
        return result;
    if (!s->filter && !(s->filter = malloc(FILTERS * sizeof(Filter))))
        return release(s, 14);
    u32 i = find_filter(s, &f);
    if (i == FILTERS)
        return release(s, 14);
    s->filter[i] = f;
    if (i == s->filters)
        s->filters++;
    return release(s, 0);
}

u32 WIN(RmRemoveFilter, 16)
    RmRemoveFilter(u32 id, const u16 *module, const u32 *process, const u16 *service) {
    Filter f = {0};
    u32 result = parse_filter(&f, module, process, service);
    Session *s;
    if (result || (result = acquire(id, &s)))
        return result;
    u32 i = find_filter(s, &f);
    if (i == s->filters)
        return release(s, 2);
    if (i != --s->filters)
        memcpy(&s->filter[i], &s->filter[s->filters], sizeof(Filter));
    return release(s, 0);
}

// The entries come first and the names they point to behind them.
typedef struct {
    u32 action, trigger, next;
    union {
        u16 *name;
        u32 process[3];
    };
} FilterInfo;
u32 WIN(RmGetFilterList, 16) RmGetFilterList(u32 id, void *out, u32 room, u32 *needed) {
    if (!needed || (room && !out))
        return 160;
    Session *s;
    u32 result = acquire(id, &s);
    if (result)
        return result;
    u32 size = s->filters * sizeof(FilterInfo);
    for (u32 i = 0; i < s->filters; i++)
        if (s->filter[i].trigger != 2)
            for (u32 n = 0; size += 2, s->filter[i].name[n]; n++)
                ;
    *needed = size;
    if (size > room)
        return release(s, 234);
    u16 *text = (u16 *)((FilterInfo *)out + s->filters);
    for (u32 i = 0; i < s->filters; i++) {
        const Filter *f = &s->filter[i];
        FilterInfo *info = (FilterInfo *)out + i;
        info->action = f->action;
        info->trigger = f->trigger;
        info->next = i + 1 < s->filters ? sizeof(FilterInfo) : 0;
        if (f->trigger == 2) {
            memcpy(info->process, f->process, sizeof f->process);
            continue;
        }
        info->name = text;
        for (u32 n = 0; (*text++ = f->name[n]); n++)
            ;
    }
    return release(s, 0);
}

// No call runs longer than its caller waits, so there is nothing to cancel.
u32 WIN(RmCancelCurrentTask, 4) RmCancelCurrentTask(u32 id) {
    lock();
    u32 known = id && sessions[id & 63].id == id;
    unlock();
    return known ? 0 : 6;
}

// Sessions belong to one process. Joining another process's is not supported.
u32 WIN(RmJoinSession, 8) RmJoinSession(u32 *out, const u16 *key) {
    if (!out || !key)
        return 160;
    *out = 0;
    return 50;
}
