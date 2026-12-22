// SPDX-License-Identifier: MIT
// Win64 UCRT uses the process heap and WXE critical sections.
#include <stdint.h>
#include <stddef.h>

#define CRT __declspec(dllexport)
#define IMPORT __declspec(dllimport)
typedef void (*Init)(void);
typedef void (*Callback)(void *, unsigned, void *);
IMPORT uintptr_t GetProcessHeap(void);
IMPORT void *HeapAlloc(uintptr_t, unsigned, size_t);
IMPORT void *HeapReAlloc(uintptr_t, unsigned, void *, size_t);
IMPORT int HeapFree(uintptr_t, unsigned, void *);
IMPORT void EnterCriticalSection(void *);
IMPORT void LeaveCriticalSection(void *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
#include "crt_exit.h"

// The old start-up code reports its own failures and unhandled exceptions
// here. No signal handler can take one, so the search goes on.
CRT void _amsg_exit(int code) {
    (void)code;
    ExitProcess(255);
}
CRT int _XcptFilter(uint32_t code, void *pointers) {
    (void)code, (void)pointers;
    return 0;
}
