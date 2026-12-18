// SPDX-License-Identifier: MIT
// Test PE32 sibling dependencies with both DLLs linked at the same default base.
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U GetCurrentProcessId(void);
API U GetModuleHandleA(const char *);
API void *GetProcAddress(U, const char *);
API __declspec(noreturn) void ExitProcess(U);

#ifdef LEAF
static U pid;
static volatile U slot = UINT32_MAX;
static const U seed = 41;
static void __stdcall attach(void *base, U reason, void *reserved) {
    (void)base;
    (void)reserved;
    U **slots;
    __asm__ volatile("movl %%fs:0x2c,%0" : "=r"(slots));
    if (reason == 1 && slot && slot < 1024 && slots[slot][0] == seed && !slots[slot][1])
        pid = GetCurrentProcessId();
}
typedef void (__stdcall *Callback)(void *, U, void *);
static const Callback callbacks[] = {attach, 0};
const struct {
    const U *start, *end;
    volatile U *index;
    const Callback *callbacks;
    U zero_fill, flags;
} _tls_used = {&seed, &seed + 1, &slot, callbacks, sizeof(U), 0};

int __stdcall DllMain(void *base, U reason, void *reserved) {
    (void)base;
    (void)reserved;
    if (reason == 1 && pid != GetCurrentProcessId())
        return 0;
    return 1;
}
U __stdcall ReadPid(void) { return pid; }
#elif defined(MIDDLE)
API U ReadPid(void);
static U result;
int __stdcall DllMain(void *base, U reason, void *reserved) {
    (void)reserved;
    if (reason == 1) {
        if (ReadPid() != GetCurrentProcessId())
            return 0;
        result = (U)base;
    }
    return 1;
}
U __stdcall Query(void) { return result; }
#else
API U Query(void);
void mainCRTStartup(void) {
    U middle = GetModuleHandleA("Middle.dll"), leaf = GetModuleHandleA("leaf.dll");
    if (!middle || !leaf || middle == leaf || Query() != middle)
        ExitProcess(1);
    U (__stdcall *fn)(void) = GetProcAddress(leaf, (const char *)7);
    if (!fn || fn() != GetCurrentProcessId())
        ExitProcess(2);
    ExitProcess(0);
}
#endif
