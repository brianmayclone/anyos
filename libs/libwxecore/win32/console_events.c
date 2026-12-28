// SPDX-License-Identifier: MIT
// Handlers for Ctrl+C, Ctrl+Break and the end of the console, for both ABIs.
// The kernel keeps the events of a process, see console_events.rs. One thread
// waits for them. It starts with the first handler.
#include "dispatcher.h"
#ifdef _M_IX86
static uint32_t events(u32 op, u32 a, u32 b) { return wxe_call(0x32f, op, a, b, 0); }
#else
DISPATCH_IMPORT uint32_t WxeConsoleEvents(u32 op, u32 a, u32 b);
#define events WxeConsoleEvents
#endif
DISPATCH_IMPORT DispatchHandle __stdcall CreateThread(void *, size_t, u32 (__stdcall *)(void *), void *, u32, u32 *);
DISPATCH_IMPORT __declspec(noreturn) void __stdcall ExitProcess(u32);

enum { NEXT, DONE, IGNORE, GENERATE, LISTEN };
enum { CLOSE = 2 };
#define CONTROL_C_EXIT 0xC000013Au
typedef int(__stdcall *Handler)(u32);
static Handler handlers[128];
static u32 count, busy, listening;

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
static void enter(void) {
    while (__atomic_exchange_n(&busy, 1, __ATOMIC_ACQUIRE)) Sleep(1);
}
static void leave(void) { __atomic_store_n(&busy, 0, __ATOMIC_RELEASE); }

// The latest handler comes first. A handler may add or remove others, so none
// runs under the lock.
static u32 __stdcall handle(void *event) {
    u32 kind = (u32)(uintptr_t)event;
    Handler list[128];
    enter();
    u32 n = count;
    for (u32 i = 0; i < n; ++i) list[i] = handlers[i];
    leave();
    int done = 0;
    while (n && !done) done = list[--n](kind);
    // After the end of the console the program ends in any case.
    if (!done || kind == CLOSE) ExitProcess(CONTROL_C_EXIT);
    events(DONE, kind, 0);
    return 0;
}
static u32 __stdcall listen(void *unused) {
    (void)unused;
    for (;;) {
        u32 kind = events(NEXT, 0, 0);
        if (kind > CLOSE) return 0;
        DispatchHandle thread = CreateThread(NULL, 0, handle, (void *)(uintptr_t)kind, 0, NULL);
        if (thread) dispatch_close(thread);
        else handle((void *)(uintptr_t)kind);
    }
}
// The kernel knows the thread before a handler counts as set.
static int start(void) {
    if (listening) return 1;
    u32 id = 0;
    DispatchHandle thread = CreateThread(NULL, 0, listen, NULL, 0, &id);
    if (!thread) return 0;
    listening = events(LISTEN, id, 0);
    dispatch_close(thread);
    return (int)listening;
}

int WIN(SetConsoleCtrlHandler, 8) SetConsoleCtrlHandler(Handler handler, int add) {
    if (!handler) return events(IGNORE, add != 0, 0) != 0;
    u32 error = 0;
    enter();
    if (add) {
        if (count == 128 || !start()) error = 8;
        else handlers[count++] = handler;
    } else {
        u32 i = count;
        while (i && handlers[i - 1] != handler) --i;
        if (!i) error = 87;
        for (; i && i < count; ++i) handlers[i - 1] = handlers[i];
        if (!error) handlers[--count] = NULL;
    }
    leave();
    return !error || fail(error);
}
int WIN(GenerateConsoleCtrlEvent, 8) GenerateConsoleCtrlEvent(u32 event, u32 group) {
    u32 error = events(GENERATE, event, group);
    return !error || fail(error);
}
