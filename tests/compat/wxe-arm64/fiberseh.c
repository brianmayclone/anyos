// SPDX-License-Identifier: MIT
#include <stddef.h>
#define I __declspec(dllimport)
I void *ConvertThreadToFiber(void *);
I void *CreateFiber(size_t, void (*)(void *), void *);
I void SwitchToFiber(void *);
I void DeleteFiber(void *);
I int ConvertFiberToThread(void);
I void RaiseException(unsigned, unsigned, unsigned, const void *);
I __declspec(noreturn) void ExitProcess(unsigned);
static volatile int caught;
static void run(void *parent) {
#ifdef ESCAPE
    RaiseException(0xe0123456, 0, 0, NULL);
#else
    __try {
        RaiseException(0xe0123456, 0, 0, NULL);
    } __except (__exception_code() == 0xe0123456) {
        caught = 1;
        SwitchToFiber(parent);
    }
#endif
    ExitProcess(91);
}
void mainCRTStartup(void) {
    void *parent = ConvertThreadToFiber(NULL);
    void *child = CreateFiber(0, run, parent);
    if (!parent || !child) ExitProcess(92);
    SwitchToFiber(child);
    DeleteFiber(child);
    ExitProcess(ConvertFiberToThread() && caught ? 42 : 93);
}
