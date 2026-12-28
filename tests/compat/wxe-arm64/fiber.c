// SPDX-License-Identifier: MIT
// Cooperatively switch among three ARM64 stacks on a single Win32 thread.
#include <stddef.h>
#include <stdint.h>

typedef void (*Callback)(void *);
#define I __declspec(dllimport)
I void *ConvertThreadToFiber(void *);
I int IsThreadAFiber(void);
I void *CreateFiber(size_t, Callback, void *);
I void *CreateFiberEx(size_t, size_t, unsigned, Callback, void *);
I void SwitchToFiber(void *);
I void DeleteFiber(void *);
I int ConvertFiberToThread(void);
I unsigned FlsAlloc(Callback);
I int FlsSetValue(unsigned, void *);
I void *FlsGetValue(unsigned);
I int FlsFree(unsigned);
I void GetCurrentThreadStackLimits(uintptr_t *, uintptr_t *);
I __declspec(noreturn) void ExitProcess(unsigned);

typedef struct {
    void *handle;
    uintptr_t low, high;
    unsigned turns, callbacks;
} State;

static State home, first, second;
static unsigned slot;

static void bounds(State *s) {
    uintptr_t low, high, sp;
    GetCurrentThreadStackLimits(&low, &high);
    __asm__ volatile("mov %0, sp" : "=r"(sp));
    if (!low || sp < low || sp >= high || (sp & 15)) ExitProcess(61);
    if (s->high && (s->high != high || s->low != low)) ExitProcess(62);
    s->low = low;
    s->high = high;
}

static int overlaps(const State *a, const State *b) {
    return a->low < b->high && b->low < a->high;
}

static void cleanup(void *value) {
    State *s = value;
    if (s != &first && s != &second && s != &home) ExitProcess(63);
    if (++s->callbacks != 1) ExitProcess(64);
}

static void run(void *arg) {
    State *s = arg;
    if ((s != &first && s != &second) || !IsThreadAFiber()) ExitProcess(65);
    bounds(s);
    if (overlaps(s, &home) || FlsGetValue(slot) || !FlsSetValue(slot, s)) ExitProcess(66);
    volatile uintptr_t cookie = (uintptr_t)s ^ UINT64_C(0xface76543210badc);
    for (;;) {
        if (FlsGetValue(slot) != s) ExitProcess(67);
        ++s->turns;
        SwitchToFiber(home.handle);
        if (cookie != ((uintptr_t)s ^ UINT64_C(0xface76543210badc))) ExitProcess(68);
        bounds(s);
    }
}

void mainCRTStartup(void) {
    bounds(&home);
    if (IsThreadAFiber() || !(home.handle = ConvertThreadToFiber(&home)) ||
        !IsThreadAFiber()) ExitProcess(69);
    slot = FlsAlloc(cleanup);
    if (slot == UINT32_MAX || !FlsSetValue(slot, &home)) ExitProcess(70);
    first.handle = CreateFiber(65536, run, &first);
    second.handle = CreateFiberEx(65536, 131072, 0, run, &second);
    if (!first.handle || !second.handle || first.handle == second.handle) ExitProcess(71);
    for (unsigned i = 1; i <= 8; ++i) {
        SwitchToFiber(first.handle);
        bounds(&home);
        if (first.turns != i || FlsGetValue(slot) != &home) ExitProcess(72);
        SwitchToFiber(second.handle);
        bounds(&home);
        if (second.turns != i || FlsGetValue(slot) != &home) ExitProcess(73);
    }
    if (overlaps(&first, &second) || first.callbacks || second.callbacks || home.callbacks)
        ExitProcess(74);
    DeleteFiber(first.handle);
    if (first.callbacks != 1 || second.callbacks || home.callbacks ||
        FlsGetValue(slot) != &home) ExitProcess(75);
    // FlsFree must visit the suspended fiber as well as the current one.
    if (!FlsFree(slot) || second.callbacks != 1 || home.callbacks != 1) ExitProcess(76);
    DeleteFiber(second.handle);
    if (!ConvertFiberToThread() || IsThreadAFiber()) ExitProcess(77);
    bounds(&home);
    ExitProcess(42);
}
