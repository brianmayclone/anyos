// SPDX-License-Identifier: MIT
// Per-process provider registry for the initial Win32 thread. The optional
// local listener records event metadata. Payload bytes stay with the caller.
#include "runtime.h"

typedef uint64_t Handle;
typedef struct {
    u32 words[4];
} Guid;
typedef struct {
    u16 id;
    u8 version, channel, level, opcode;
    u16 task;
    uint64_t keyword;
} Event;
typedef struct {
    uint64_t address;
    u32 size, reserved;
} Data;
typedef void(__stdcall *Enable)(const Guid *, u32, u8, uint64_t, uint64_t, void *, void *);
typedef struct {
    Guid id;
    Handle handle;
    Enable notify;
    void *context;
    u8 *traits;
    u32 count;
    int enabled;
} Provider;
static Provider providers[64];
static u32 generation;
extern u32 __stdcall GetEnvironmentVariableW(const u16 *, u16 *, u32);
extern void __stdcall OutputDebugStringA(const char *);
extern u32 __stdcall GetLastError(void);
void *malloc(size_t);
void free(void *);

static Provider *lookup(Handle h) {
    u32 index = (u32)h - 1;
    return index < 64 && providers[index].handle == h ? &providers[index] : NULL;
}
static int listen(void) {
    u16 choice[2];
    u32 previous = GetLastError();
    int enabled = GetEnvironmentVariableW(L"WXE_TRACE_ETW", choice, 2) == 1 && choice[0] == '1';
    SetLastError(previous);
    return enabled;
}
u32 WIN(EventRegister, 16) EventRegister(const Guid *id, Enable cb, void *context, Handle *result) {
    if (!result)
        return 87;
    *result = 0;
    if (!id)
        return 87;
    for (unsigned i = 0; i < 64; i++)
        if (!providers[i].handle) {
            Provider *p = providers + i;
            if (!++generation)
                ++generation;
            p->id = *id;
            p->notify = cb;
            p->context = context;
            p->traits = NULL;
            p->count = 0;
            p->enabled = listen();
            p->handle = *result = ((uint64_t)generation << 32) | (i + 1);
            if (p->enabled && cb)
                cb(NULL, 1, 5, UINT64_MAX, 0, NULL, context);
            return 0;
        }
    return 8;
}
u32 WIN(EventUnregister, 8) EventUnregister(Handle h) {
    Provider *p = lookup(h);
    if (!p)
        return 87;
    p->handle = 0;
    free(p->traits);
    p->traits = NULL;
    if (p->enabled && p->notify)
        p->notify(NULL, 0, 0, 0, 0, NULL, p->context);
    return 0;
}
u32 WIN(EventSetInformation, 20) EventSetInformation(Handle h, u32 kind, const u8 *value, u32 n) {
    Provider *p = lookup(h);
    if (!p)
        return 87;
    if (kind != 2)
        return 50; // EventProviderSetTraits
    if (!value || n < 3 || n > 65535 || (value[0] + 256u * value[1]) != n)
        return 87;
    u32 end = 2;
    while (end < n && value[end])
        end++;
    if (end == n)
        return 87;
    u8 *traits = malloc(n);
    if (!traits)
        return 8;
    for (unsigned i = 0; i < n; i++)
        traits[i] = value[i];
    free(p->traits);
    p->traits = traits;
    return 0;
}
int WIN(EventProviderEnabled, 20) EventProviderEnabled(Handle h, u8 level, uint64_t keyword) {
    (void)keyword;
    Provider *p = lookup(h);
    return p && p->enabled && level <= 5;
}
int WIN(EventEnabled, 12) EventEnabled(Handle h, const Event *e) {
    return e && EventProviderEnabled(h, e->level, e->keyword);
}
static char *hex(char *dst, u32 v) {
    for (int i = 28; i >= 0; i -= 4)
        *dst++ = "0123456789abcdef"[(v >> i) & 15];
    return dst;
}
u32 WIN(EventWriteTransfer, 28) EventWriteTransfer(Handle h, const Event *event, const Guid *activity,
                                                   const Guid *related, u32 count, const Data *data) {
    Provider *p = lookup(h);
    if (!p || !event || count > 128 || (count && !data))
        return 87;
    if (!EventEnabled(h, event))
        return 0;
    unsigned bytes = 0;
    for (unsigned i = 0; i < count; i++) {
        if (data[i].size && (!data[i].address || data[i].address > UINT32_MAX))
            return 87;
        if (data[i].size > 65535 - bytes)
            return 534;
        bytes += data[i].size;
    }
    char line[128] = "WXE32 event ";
    char *ptr = line + sizeof("WXE32 event ") - 1;
    for (unsigned i = 0; i < 4; i++)
        ptr = hex(ptr, p->id.words[i]);
    *ptr++ = ' ';
    ptr = hex(ptr, ++p->count);
    *ptr++ = ' ';
    ptr = hex(ptr, event->id);
    *ptr++ = ' ';
    ptr = hex(ptr, bytes);
    if (activity)
        *ptr++ = '+';
    if (related)
        *ptr++ = '>';
    *ptr++ = '\n';
    *ptr = 0;
    OutputDebugStringA(line);
    return 0;
}
u32 WIN(EventWrite, 20) EventWrite(Handle h, const Event *event, u32 count, const Data *data) {
    return EventWriteTransfer(h, event, NULL, NULL, count, data);
}
