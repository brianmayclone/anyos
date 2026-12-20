// SPDX-License-Identifier: MIT
// Process-local, unnamed NT keyed events. Wait and release rendezvous on
// the same even key. Neither side leaves a signal behind after timeout.
typedef struct KeyWait KeyWait;
struct KeyWait {
    uintptr_t key, signal;
    int releasing, paired;
    KeyWait *next;
};
typedef struct {
    uintptr_t handle;
    u32 access;
    KeyWait *waiters;
} KeyedEvent;
static KeyedEvent keyed[64];
static u32 keyed_serial;
#define KEY_STATUS_INVALID 0xc0000008u

__declspec(dllexport) u32 NtCreateKeyedEvent(uintptr_t *out, u32 access, void *attributes, u32 flags) {
    if (!out || flags || (access & ~0x1f0003u))
        return 0xc000000d;
    if (attributes)
        return 0xc00000bb;
    enter();
    for (u32 i = 0; i < 64; ++i) {
        uintptr_t h = DISPATCH_KEYED | (++keyed_serial & DISPATCH_ID_MASK);
        KeyedEvent *p = &keyed[h & 63];
        if (p->handle || p->waiters)
            continue;
        *p = (KeyedEvent){h, access, NULL};
        *out = h;
        leave();
        return 0;
    }
    leave();
    return 0xc000009a;
}

static u32 keyed_pair(uintptr_t h, uintptr_t key, int alertable, const int64_t *timeout, int release) {
    if (!h || (key & 1))
        return 0xc000000d;
    if (alertable || (timeout && *timeout > 0))
        return 0xc00000bb;
    uint64_t ticks = timeout ? 0u - (uint64_t)*timeout : 0;
    if (ticks > (uint64_t)(UINT32_MAX - 1) * 10000)
        return 0xc00000bb;
    u32 ms = timeout ? (u32)((ticks + 9999) / 10000) : UINT32_MAX;
    KeyedEvent *p = &keyed[h & 63];
    enter();
    if (p->handle != h) {
        leave();
        return KEY_STATUS_INVALID;
    }
    if (!(p->access & (release ? 2 : 1))) {
        leave();
        return 0xc0000022;
    }
    KeyWait **tail = &p->waiters;
    while (*tail) {
        KeyWait *q = *tail;
        if (q->key == key && q->releasing != release && !q->paired) {
            q->paired = SetEvent(q->signal);
            u32 status = q->paired ? 0 : KEY_STATUS_INVALID;
            leave();
            return status;
        }
        tail = &q->next;
    }
    if (!ms) {
        leave();
        return 0x102;
    }
    uintptr_t signal = CreateEventW(NULL, 0, 0, NULL);
    if (!signal) {
        leave();
        return 0xc000009a;
    }
    KeyWait *q = packet_alloc(sizeof *q);
    if (!q) {
        leave();
        dispatch_close(signal);
        return 0xc000009a;
    }
    *q = (KeyWait){key, signal, release, 0, NULL};
    *tail = q;
    leave();
    u32 result = dispatch_wait(signal, ms);
    enter();
    KeyWait **link = &p->waiters;
    while (*link && *link != q)
        link = &(*link)->next;
    if (*link)
        *link = q->next;
    u32 status = q->paired ? 0 : p->handle == h && result == 258 ? 0x102 : KEY_STATUS_INVALID;
    leave();
    dispatch_close(signal);
    packet_free(q);
    return status;
}
__declspec(dllexport) u32 NtWaitForKeyedEvent(uintptr_t h, uintptr_t key, int alertable,
                                              const int64_t *timeout) {
    return keyed_pair(h, key, alertable, timeout, 0);
}
__declspec(dllexport) u32 NtReleaseKeyedEvent(uintptr_t h, uintptr_t key, int alertable,
                                              const int64_t *timeout) {
    return keyed_pair(h, key, alertable, timeout, 1);
}
int close_keyed_event(uintptr_t h) {
    KeyedEvent *p = &keyed[h & 63];
    enter();
    if (!h || p->handle != h) {
        leave();
        return fail(6);
    }
    p->handle = 0;
    for (KeyWait *q = p->waiters; q; q = q->next)
        SetEvent(q->signal);
    leave();
    return 1;
}
