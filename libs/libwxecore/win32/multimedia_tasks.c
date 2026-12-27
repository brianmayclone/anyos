// SPDX-License-Identifier: MIT
// AVRT.dll for PE32 and PE32+: a thread names its multimedia task and runs
// before ordinary threads until it gives the task back.
#include "dispatcher.h"
#ifdef _M_IX86
extern int __stdcall SetThreadPriority(u32, int);
extern int __stdcall GetThreadPriority(u32);
extern u32 __stdcall GetCurrentThread(void);
extern u32 __stdcall GetCurrentThreadId(void);
#else
DISPATCH_IMPORT int SetThreadPriority(uintptr_t, int);
DISPATCH_IMPORT int GetThreadPriority(uintptr_t);
#define GetCurrentThread() ((uintptr_t)-2) // the fixed handle of the calling thread
DISPATCH_IMPORT u32 GetCurrentThreadId(void);
#endif

enum { TASKS = 64, BAD_HANDLE = 6, BAD_PARAMETER = 87, NO_MEMORY = 8, BAD_TASK = 1550, HAS_TASK = 1552,
       ABOVE_NORMAL = 1, HIGHEST = 2 };
// The names below SystemProfile\Tasks of a new Windows. WXE does not go beyond
// HIGHEST: nothing here limits a busy thread to a share of the processor.
static const struct { const char *name; int priority; } known[] = {
    {"audio", ABOVE_NORMAL}, {"capture", ABOVE_NORMAL}, {"displaypostprocessing", HIGHEST},
    {"distribution", ABOVE_NORMAL}, {"games", ABOVE_NORMAL}, {"low latency", HIGHEST},
    {"playback", ABOVE_NORMAL}, {"pro audio", HIGHEST}, {"window manager", HIGHEST}};
static struct { u32 thread; int before; } tasks[TASKS]; // thread 0: free
static u32 last_index;

static int find_task(const void *name, int wide) {
    for (unsigned i = 0; i < sizeof known / sizeof *known; ++i)
        for (unsigned n = 0;; ++n) {
            u32 c = wide ? ((const u16 *)name)[n] : ((const unsigned char *)name)[n];
            if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
            if (c != (unsigned char)known[i].name[n]) break;
            if (!c) return (int)i;
        }
    return -1;
}
static uintptr_t fail(u32 error) { return SetLastError(error), 0; }

static uintptr_t begin(const void *name, int wide, u32 *index) {
    if (!name || !index) return fail(BAD_PARAMETER);
    const int task = find_task(name, wide);
    if (task < 0) return fail(BAD_TASK);
    const u32 self = GetCurrentThreadId();
    for (unsigned i = 0; i < TASKS; ++i)
        if (__atomic_load_n(&tasks[i].thread, __ATOMIC_ACQUIRE) == self) return fail(HAS_TASK);
    for (unsigned i = 0; i < TASKS; ++i) {
        u32 none = 0;
        if (!__atomic_compare_exchange_n(&tasks[i].thread, &none, self, 0, __ATOMIC_ACQ_REL, __ATOMIC_RELAXED)) continue;
        tasks[i].before = GetThreadPriority(GetCurrentThread());
        if (!SetThreadPriority(GetCurrentThread(), known[task].priority)) {
            __atomic_store_n(&tasks[i].thread, 0, __ATOMIC_RELEASE);
            return 0;
        }
        if (!*index) *index = __atomic_add_fetch(&last_index, 1, __ATOMIC_RELAXED);
        return i + 1;
    }
    return fail(NO_MEMORY);
}
// Only the thread that has the task can change it.
static int own(uintptr_t handle) {
    if (handle && handle <= TASKS &&
        __atomic_load_n(&tasks[handle - 1].thread, __ATOMIC_ACQUIRE) == GetCurrentThreadId()) return 1;
    return (int)fail(BAD_HANDLE);
}

uintptr_t WIN(AvSetMmThreadCharacteristicsA, 8) AvSetMmThreadCharacteristicsA(const char *task, u32 *index) {
    return begin(task, 0, index);
}
uintptr_t WIN(AvSetMmThreadCharacteristicsW, 8) AvSetMmThreadCharacteristicsW(const u16 *task, u32 *index) {
    return begin(task, 1, index);
}
int WIN(AvSetMmThreadPriority, 8) AvSetMmThreadPriority(uintptr_t handle, int priority) {
    if (!own(handle)) return 0;
    if (priority < -2 || priority > 2) return (int)fail(BAD_PARAMETER);
    return SetThreadPriority(GetCurrentThread(), priority > 0 ? HIGHEST : priority ? 0 : ABOVE_NORMAL);
}
int WIN(AvRevertMmThreadCharacteristics, 4) AvRevertMmThreadCharacteristics(uintptr_t handle) {
    if (!own(handle)) return 0;
    const int done = SetThreadPriority(GetCurrentThread(), tasks[handle - 1].before);
    __atomic_store_n(&tasks[handle - 1].thread, 0, __ATOMIC_RELEASE);
    return done;
}
