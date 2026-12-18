// SPDX-License-Identifier: MIT
// Process-local HTTP Server API v2 object lifetimes. No transport is bound
// until WXE can enforce URL permissions and service request queues.
#include <stdint.h>
typedef uint32_t U;
typedef uint64_t Id;
#define API __declspec(dllexport) U
__declspec(dllimport) void Sleep(U);

enum { SERVER = 1, CONFIG = 2, SESSION = 1, GROUP, QUEUE, SLOTS = 64 };
typedef struct {
    Id id, parent;
    U type, stopped;
} Object;
static Object objects[SLOTS];
static U lock, refs[2];
static Id sequence;

static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static U finish(U status) {
    __atomic_store_n(&lock, 0, __ATOMIC_RELEASE);
    return status;
}
static Object *get(Id id, U type) {
    Object *o = &objects[id % SLOTS];
    return id && o->id == id && o->type == type ? o : 0;
}
static void release(Object *o) {
    o->id = 0;
    o->type = 0;
}

API HttpInitialize(U version, U flags, void *reserved) {
    if (reserved || (version != 1 && version != 2) || !flags || (flags & ~3u))
        return 87;
    enter();
    for (U i = 0; i < 2; i++)
        if ((flags & (1u << i)) && refs[i] == UINT32_MAX)
            return finish(8);
    refs[0] += !!(flags & SERVER);
    refs[1] += !!(flags & CONFIG);
    return finish(0);
}
API HttpTerminate(U flags, void *reserved) {
    if (reserved || !flags || (flags & ~3u))
        return 87;
    enter();
    if (((flags & SERVER) && !refs[0]) || ((flags & CONFIG) && !refs[1]))
        return finish(87);
    if ((flags & SERVER) && !--refs[0])
        for (U i = 0; i < SLOTS; i++)
            release(&objects[i]);
    if (flags & CONFIG)
        --refs[1];
    return finish(0);
}
static U create(U type, Id parent, Id *out) {
    if (!out)
        return 87;
    enter();
    if (!refs[0])
        return finish(1114);
    if (type == GROUP && !get(parent, SESSION))
        return finish(87);
    for (U i = 0; i < SLOTS; i++) {
        if (objects[i].id)
            continue;
        Id id = 0x5600000000ULL | ((++sequence & 0x3ffffff) << 6) | i;
        objects[i] = (Object){id, parent, type, 0};
        finish(0);
        *out = id;
        return 0;
    }
    return finish(8);
}
static U close_object(Id id, U type) {
    enter();
    Object *o = get(id, type);
    if (!o)
        return finish(type == QUEUE ? 6 : 87);
    if (type == SESSION)
        for (U i = 0; i < SLOTS; i++)
            if (objects[i].type == GROUP && objects[i].parent == id)
                release(&objects[i]);
    release(o);
    return finish(0);
}
API HttpCreateServerSession(U version, Id *out, U reserved) {
    if (version != 2)
        return 1306;
    return reserved ? 87 : create(SESSION, 0, out);
}
API HttpCloseServerSession(Id id) { return close_object(id, SESSION); }
API HttpCreateUrlGroup(Id session, Id *out, U reserved) {
    return reserved ? 87 : create(GROUP, session, out);
}
API HttpCloseUrlGroup(Id id) { return close_object(id, GROUP); }
API HttpCreateRequestQueue(U version, const uint16_t *name, void *security, U flags, Id *out) {
    if (version != 2)
        return 1306;
    if (name || security || flags)
        return 50;
    return create(QUEUE, 0, out);
}
API HttpCloseRequestQueue(Id queue) { return close_object(queue, QUEUE); }
API HttpShutdownRequestQueue(Id queue) {
    enter();
    Object *q = get(queue, QUEUE);
    if (!q)
        return finish(6);
    q->stopped = 1;
    return finish(0);
}
API HttpAddUrlToUrlGroup(Id group, const uint16_t *url, Id context, U reserved) {
    (void)context;
    enter();
    return finish(!url || reserved || !get(group, GROUP) ? 87 : 50);
}
API HttpSetUrlGroupProperty(Id group, U prop, void *info, U size) {
    (void)prop;
    enter();
    return finish(!info || !size || !get(group, GROUP) ? 87 : 50);
}
static U transport(Id queue) {
    enter();
    Object *q = get(queue, QUEUE);
    return finish(!q ? 6 : q->stopped ? 995 : 50);
}
API HttpReceiveHttpRequest(Id queue, ...) { return transport(queue); }
API HttpSendHttpResponse(Id queue, ...) { return transport(queue); }
