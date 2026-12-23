// SPDX-License-Identifier: MIT
// Small PE32+ system queries of several libraries: processor numbers,
// memory validation, input methods and storage media.
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)
typedef struct {
    u32 arch, page;
    void *low, *high;
    uintptr_t mask;
    u32 processors, type, granularity, level;
} SystemInfo;
DISPATCH_IMPORT void GetSystemInfo(SystemInfo *);
DISPATCH_IMPORT int DeleteObject(uintptr_t);
int IsWindow(uintptr_t);
void CoTaskMemFree(void *);
void *GlobalFree(void *);

// All processors belong to group 0.
EXPORT u32 GetActiveProcessorCount(u16 group) {
    if (group && group != 0xffff) {
        SetLastError(87);
        return 0;
    }
    SystemInfo info;
    GetSystemInfo(&info);
    return info.processors;
}
EXPORT u32 GetMaximumProcessorCount(u16 group) { return GetActiveProcessorCount(group); }
EXPORT u16 GetActiveProcessorGroupCount(void) { return 1; }
EXPORT u16 GetMaximumProcessorGroupCount(void) { return 1; }

// The initial APIC ID identifies the current virtual processor.
EXPORT u32 GetCurrentProcessorNumber(void) {
    u32 a = 1, b, c, d;
    __asm__ volatile("cpuid" : "+a"(a), "=b"(b), "=c"(c), "=d"(d));
    return b >> 24;
}

typedef struct {
    void *address;
    uintptr_t bytes;
} MemoryRange;
// A hint. Pages are read when they are used.
EXPORT int PrefetchVirtualMemory(uintptr_t process, uintptr_t count, const MemoryRange *ranges, u32 flags) {
    if (!process || !count || !ranges || flags) {
        SetLastError(87);
        return 0;
    }
    return 1;
}

// Keyboard layouts have no input method and thus no file name.
EXPORT u32 ImmGetIMEFileNameW(uintptr_t layout, u16 *out, u32 cap) {
    (void)layout;
    if (out && cap) *out = 0;
    return 0;
}

EXPORT u32 CoAllowSetForegroundWindow(void *object, void *reserved) {
    return reserved ? 0x80070057 : object ? 0 : 0x80070057;
}

// No program listens for changes of the shell's items.
EXPORT void SHChangeNotify(int event, u32 flags, const void *first, const void *second) {
    (void)event, (void)flags, (void)first, (void)second;
}

typedef struct {
    const void *list;
    int recursive;
} ChangeEntry;
// A registration is valid and stays silent for the same reason.
EXPORT u32 SHChangeNotifyRegister(uintptr_t window, int sources, int events, u32 message, int count,
                                  const ChangeEntry *entries) {
    static u32 last;
    (void)sources, (void)events, (void)message;
    if (!IsWindow(window) || count <= 0 || !entries) return 0;
    return __atomic_add_fetch(&last, 1, __ATOMIC_RELAXED);
}
EXPORT int SHChangeNotifyDeregister(u32 id) { return id != 0; }
EXPORT void *SHChangeNotification_Lock(uintptr_t change, u32 process, void ***items, int *event) {
    (void)change, (void)process;
    if (items) *items = 0;
    if (event) *event = 0;
    return 0;
}
EXPORT int SHChangeNotification_Unlock(void *lock) {
    (void)lock;
    return 0;
}

EXPORT int IsWindowArranged(uintptr_t window) {
    if (!IsWindow(window)) SetLastError(1400);
    return 0;
}

typedef struct {
    u32 kind;
    union {
        uintptr_t handle;
        void *pointer;
    };
    void *owner;
} StorageMedium;
static void release(void *object) {
    if (object) (*(u32(***)(void *))object)[2](object);
}
EXPORT void ReleaseStgMedium(StorageMedium *m) {
    enum { MEMORY = 1, FILE = 2, STREAM = 4, STORAGE = 8, GDI = 16, METAFILE = 32 };
    if (!m) return;
    // With an owner, the owner frees everything but interfaces and names.
    if (m->kind == STREAM || m->kind == STORAGE) {
        release(m->pointer);
    } else if (m->kind == FILE) {
        CoTaskMemFree(m->pointer);
    } else if (!m->owner && m->handle) {
        // PE32+ GDI creates no metafiles, only the picture's memory exists.
        if (m->kind == MEMORY || m->kind == METAFILE) GlobalFree(m->pointer);
        else if (m->kind == GDI) DeleteObject(m->handle);
    }
    release(m->owner);
    *m = (StorageMedium){0};
}

// Performance counter providers. Nothing reads the counters, so that a
// provider only needs valid handles and instances to update.
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, uintptr_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
typedef struct {
    uint8_t set[16];
    u32 size, id, name_offset, name_bytes;
} PerfInstance;
_Static_assert(sizeof(PerfInstance) == 32, "PERF_COUNTERSET_INSTANCE");
typedef struct {
    uint8_t set[16], provider[16];
    u32 counters, kind;
} PerfSet;
typedef struct PerfProvider {
    u32 magic, sets;
    PerfSet set[64];
} PerfProvider;
enum { PERF_MAGIC = 0x66726550 };
static PerfProvider *perf(void *h) {
    PerfProvider *p = h;
    return p && p->magic == PERF_MAGIC ? p : NULL;
}
static int same(const uint8_t *a, const uint8_t *b) {
    u32 i = 0;
    while (i < 16 && a[i] == b[i]) ++i;
    return i == 16;
}
EXPORT u32 PerfStartProviderEx(const void *guid, const void *context, void **out) {
    if (!guid || !out) return 87;
    PerfProvider *p = HeapAlloc(GetProcessHeap(), 8, sizeof *p);
    if (!p) return 14;
    (void)context; // Its callback answers readers, its allocator is optional.
    p->magic = PERF_MAGIC;
    *out = p;
    return 0;
}
EXPORT u32 PerfStartProvider(const void *guid, void *callback, void **out) {
    return PerfStartProviderEx(guid, callback, out);
}
EXPORT u32 PerfStopProvider(void *h) {
    PerfProvider *p = perf(h);
    if (!p) return 87;
    p->magic = 0;
    HeapFree(GetProcessHeap(), 0, p);
    return 0;
}
// PERF_COUNTERSET_INFO: two GUIDs, counter count and instance type, then
// one 32-byte PERF_COUNTER_INFO for each counter.
EXPORT u32 PerfSetCounterSetInfo(void *h, const PerfSet *info, u32 bytes) {
    PerfProvider *p = perf(h);
    if (!p || !info || bytes < sizeof *info || !info->counters ||
        info->counters > (bytes - sizeof *info) / 32)
        return 87;
    for (u32 i = 0; i < p->sets; ++i)
        if (same(p->set[i].set, info->set)) return 183;
    if (p->sets == sizeof p->set / sizeof *p->set) return 14;
    p->set[p->sets++] = *info;
    return 0;
}
static const PerfSet *perf_set(PerfProvider *p, const uint8_t *guid) {
    for (u32 i = 0; p && guid && i < p->sets; ++i)
        if (same(p->set[i].set, guid)) return &p->set[i];
    return NULL;
}
EXPORT PerfInstance *PerfCreateInstance(void *h, const uint8_t *guid, const u16 *name, u32 id) {
    const PerfSet *set = perf_set(perf(h), guid);
    u32 length = 0;
    while (name && length < 1024 && name[length]) ++length;
    if (!set || !name || length == 1024) {
        SetLastError(set || !guid ? 87 : 1168);
        return NULL;
    }
    u32 offset = sizeof(PerfInstance) + set->counters * 8, bytes = (length + 1) * 2;
    u32 size = (offset + bytes + 7) & ~7u;
    PerfInstance *instance = HeapAlloc(GetProcessHeap(), 8, size);
    if (!instance) {
        SetLastError(14);
        return NULL;
    }
    for (u32 i = 0; i < 16; ++i) instance->set[i] = guid[i];
    instance->size = size, instance->id = id;
    instance->name_offset = offset, instance->name_bytes = bytes;
    u16 *text = (u16 *)((uint8_t *)instance + offset);
    for (u32 i = 0; i < length; ++i) text[i] = name[i];
    return instance;
}
EXPORT u32 PerfDeleteInstance(void *h, PerfInstance *instance) {
    if (!perf(h) || !instance) return 87;
    HeapFree(GetProcessHeap(), 0, instance);
    return 0;
}
// The program keeps the value in its own memory.
EXPORT u32 PerfSetCounterRefValue(void *h, PerfInstance *instance, u32 counter, void *address) {
    (void)counter;
    return perf(h) && instance && address ? 0 : 87;
}
