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
typedef struct {
    u32 id, active, count;
    Path *paths;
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
        sessions[i] = (Session){id, 0, 0, NULL};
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
    lock();
    *s = (Session){0};
    unlock();
    free(paths);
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
