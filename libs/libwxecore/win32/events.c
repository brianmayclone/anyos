// SPDX-License-Identifier: MIT
// Process-local PE32/PE32+ provider registry. The optional
// local listener records event metadata. Payload bytes stay with the caller.
#include "dispatcher.h"
#ifdef _M_IX86
#define EVENT_PREFIX "WXE32 event "
void *malloc(size_t);
void free(void *);
#else
#define EVENT_PREFIX "WXE64 event "
typedef uint8_t u8;
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
static void *malloc(size_t n) { return HeapAlloc(GetProcessHeap(), 0, n); }
static void free(void *p) { if (p) HeapFree(GetProcessHeap(), 0, p); }
#endif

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
typedef u32(__stdcall *Control)(u32, void *, u32 *, void *);
typedef struct {
    const Guid *guid;
    uintptr_t registration;
} TraceClass;
typedef struct {
    Guid id;
    Handle handle;
    Enable notify;
    Control control;
    Guid *classes;
    u32 class_count;
    void *context;
    u8 *traits;
    u32 count;
    int enabled;
} Provider;
static Provider providers[64];
static u32 generation, lock;
static uintptr_t next_class;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }
DISPATCH_IMPORT u32 __stdcall GetEnvironmentVariableW(const u16 *, u16 *, u32);
DISPATCH_IMPORT void __stdcall OutputDebugStringA(const char *);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);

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
static u32 register_provider(const Guid *id, Enable cb, void *context, Handle *result,
                             Control control, u32 count, TraceClass *classes) {
    if (!result)
        return 87;
    *result = 0;
    if (!id || (count && !classes))
        return 87;
    if (count > UINT32_MAX / sizeof(Guid))
        return 8;
    for (u32 i = 0; i < count; ++i)
        if (!classes[i].guid)
            return 87;
    Guid *copy = count ? malloc(count * sizeof(Guid)) : NULL;
    if (count && !copy)
        return 8;
    for (u32 i = 0; i < count; ++i)
        copy[i] = *classes[i].guid;
    // The WXE metadata listener handles modern EventWrite descriptors.
    // Classic providers stay inactive until a classic session enables them.
    int enabled = !control && listen();
    enter();
    for (unsigned i = 0; i < 64; i++)
        if (!providers[i].handle) {
            Provider *p = providers + i;
            if (!++generation)
                ++generation;
            p->id = *id;
            p->notify = cb;
            p->control = control;
            p->classes = copy;
            p->class_count = count;
            for (u32 j = 0; j < count; ++j) {
                if (!++next_class)
                    ++next_class;
                classes[j].registration = next_class;
            }
            p->context = context;
            p->traits = NULL;
            p->count = 0;
            p->enabled = enabled;
            p->handle = *result = ((uint64_t)generation << 32) | (i + 1);
            leave();
            if (enabled && cb)
                cb(NULL, 1, 5, UINT64_MAX, 0, NULL, context);
            return 0;
        }
    leave();
    free(copy);
    return 8;
}
u32 WIN(EventRegister, 16) EventRegister(const Guid *id, Enable cb, void *context, Handle *result) {
    return register_provider(id, cb, context, result, NULL, 0, NULL);
}
static u32 unregister_provider(Handle h, int classic) {
    enter();
    Provider *p = lookup(h);
    if (!p || !!p->control != classic) {
        leave();
        return 87;
    }
    // Retire under the lock. A disable callback can register a replacement.
    Provider old = *p;
    *p = (Provider){0};
    leave();
    free(old.traits);
    free(old.classes);
    if (old.enabled && old.notify)
        old.notify(NULL, 0, 0, 0, 0, NULL, old.context);
    return 0;
}
u32 WIN(EventUnregister, 8) EventUnregister(Handle h) { return unregister_provider(h, 0); }

u32 WIN(RegisterTraceGuidsW, 32)
RegisterTraceGuidsW(Control cb, void *context, const Guid *id, u32 count, TraceClass *classes,
                    const u16 *mof_path, const u16 *resource, Handle *result) {
    if (!cb)
        return 87;
    if (mof_path || resource)
        return 50;
    return register_provider(id, NULL, context, result, cb, count, classes);
}
u32 WIN(RegisterTraceGuidsA, 32)
RegisterTraceGuidsA(Control cb, void *context, const Guid *id, u32 count, TraceClass *classes,
                    const char *mof_path, const char *resource, Handle *result) {
    return RegisterTraceGuidsW(cb, context, id, count, classes, (const u16 *)mof_path,
                               (const u16 *)resource, result);
}
u32 WIN(UnregisterTraceGuids, 8) UnregisterTraceGuids(Handle h) { return unregister_provider(h, 1); }

// A control callback asks for the session that enables its provider. No
// session exists, so there is neither a logger nor anything to trace.
uint64_t WIN(GetTraceLoggerHandle, 4) GetTraceLoggerHandle(const void *header) {
    (void)header;
    SetLastError(6);
    return UINT64_MAX;
}
u32 WIN(GetTraceEnableFlags, 8) GetTraceEnableFlags(uint64_t session) { return (void)session, SetLastError(6), 0; }
u8 WIN(GetTraceEnableLevel, 8) GetTraceEnableLevel(uint64_t session) { return (void)session, SetLastError(6), 0; }
u32 WIN(TraceEvent, 12) TraceEvent(uint64_t session, const void *event) { return (void)session, (void)event, 6; }
__declspec(dllexport) u32 TraceMessage(uint64_t session, u32 flags, const Guid *id, u16 number, ...) {
    return (void)session, (void)flags, (void)id, (void)number, 6;
}

u32 WIN(EventSetInformation, 20) EventSetInformation(Handle h, u32 kind, const u8 *value, u32 n) {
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
    enter();
    Provider *p = lookup(h);
    if (!p) {
        leave();
        free(traits);
        return 87;
    }
    u8 *old = p->traits;
    p->traits = traits;
    leave();
    free(old);
    return 0;
}
int WIN(EventProviderEnabled, 20) EventProviderEnabled(Handle h, u8 level, uint64_t keyword) {
    (void)keyword;
    enter();
    Provider *p = lookup(h);
    int enabled = p && p->enabled && level <= 5;
    leave();
    return enabled;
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
    if (!event || count > 128 || (count && !data))
        return 87;
    enter();
    Provider *p = lookup(h);
    int enabled = p && p->enabled && event->level <= 5;
    leave();
    if (!p)
        return 87;
    if (!enabled)
        return 0;
    unsigned bytes = 0;
    for (unsigned i = 0; i < count; i++) {
        if (data[i].size && (!data[i].address || data[i].address > UINTPTR_MAX - (data[i].size - 1)))
            return 87;
        if (data[i].size > 65535 - bytes)
            return 534;
        bytes += data[i].size;
    }
    enter();
    p = lookup(h);
    if (!p) {
        leave();
        return 87;
    }
    Guid id = p->id;
    u32 serial = ++p->count;
    leave();
    char line[128] = EVENT_PREFIX;
    char *ptr = line + sizeof(EVENT_PREFIX) - 1;
    for (unsigned i = 0; i < 4; i++)
        ptr = hex(ptr, id.words[i]);
    *ptr++ = ' ';
    ptr = hex(ptr, serial);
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

// Classic event log sources are local to a process. Keep caller strings out
// of diagnostics. The ETW listener is not a persistent Windows Event Log.
static struct {
    uintptr_t handle;
    u16 name[256];
} sources[32];
static uintptr_t next_source;

uintptr_t WIN(RegisterEventSourceW, 8) RegisterEventSourceW(const u16 *server, const u16 *name) {
    if (server && *server) {
        SetLastError(50);
        return 0;
    }
    unsigned n = 0;
    while (name && n < 256 && name[n])
        n++;
    if (!n || n == 256) {
        SetLastError(87);
        return 0;
    }
    enter();
    for (unsigned i = 0; i < 32; ++i) {
        if (sources[i].handle)
            continue;
        uintptr_t h = (++next_source << 8) | 0x80 | i;
        sources[i].handle = h;
        for (unsigned j = 0; j <= n; ++j)
            sources[i].name[j] = name[j];
        leave();
        return h;
    }
    leave();
    SetLastError(8);
    return 0;
}

DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
uintptr_t WIN(RegisterEventSourceA, 8) RegisterEventSourceA(const char *server, const char *name) {
    if (server && *server) {
        SetLastError(50);
        return 0;
    }
    u16 wide[256];
    unsigned n = 0;
    while (name && n < 3 * 255 && name[n]) ++n;
    if (!n || name[n] || !MultiByteToWideChar(0, 0, name, n + 1, wide, 256)) {
        SetLastError(87);
        return 0;
    }
    return RegisterEventSourceW(NULL, wide);
}

int WIN(DeregisterEventSource, 4) DeregisterEventSource(uintptr_t h) {
    unsigned i = h & 31;
    enter();
    int valid = h && sources[i].handle == h;
    if (valid) {
        sources[i].handle = 0;
        for (unsigned j = 0; j < 256; ++j)
            sources[i].name[j] = 0;
    }
    leave();
    if (!valid)
        SetLastError(6);
    return valid;
}

// With no endpoint, validate the envelope without touching any payload.
static int report_event(uintptr_t h, u16 count, u32 size, const void *strings, const void *data) {
    enter();
    int valid = h && sources[h & 31].handle == h;
    leave();
    if (!valid)
        SetLastError(6);
    else if ((count && !strings) || (size && !data))
        SetLastError(87);
    else
        SetLastError(1717); // RPC_S_UNKNOWN_IF: no local Event Log endpoint.
    return 0;
}

int WIN(ReportEventW, 36) ReportEventW(uintptr_t h, u16 type, u16 category, u32 id,
        const void *sid, u16 count, u32 size, const u16 *const *strings, const void *data) {
    (void)type; (void)category; (void)id; (void)sid;
    return report_event(h, count, size, strings, data);
}

int WIN(ReportEventA, 36) ReportEventA(uintptr_t h, u16 type, u16 category, u32 id,
        const void *sid, u16 count, u32 size, const char *const *strings, const void *data) {
    (void)type; (void)category; (void)id; (void)sid;
    return report_event(h, count, size, strings, data);
}
