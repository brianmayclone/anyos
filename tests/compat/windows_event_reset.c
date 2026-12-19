// SPDX-License-Identifier: MIT
// An already granted single-object wait survives a subsequent ResetEvent.
#include <stdint.h>
typedef uintptr_t Handle;
#define API __declspec(dllimport)
API Handle CreateEventW(void *, int, int, const uint16_t *);
API Handle OpenEventW(unsigned, int, const uint16_t *);
API Handle CreateThread(void *, uintptr_t, unsigned (*)(void *), void *, unsigned, unsigned *);
API unsigned WaitForSingleObject(Handle, unsigned);
API int GetExitCodeThread(Handle, unsigned *);
API int CloseHandle(Handle);
API int SetEvent(Handle);
API int ResetEvent(Handle);
API void Sleep(unsigned);
API __declspec(noreturn) void ExitProcess(unsigned);
static Handle ready, reader;

static unsigned pending(void *unused) {
    (void)unused;
    if (!SetEvent(ready))
        return 2;
    return WaitForSingleObject(reader, 1000);
}

void mainCRTStartup(void) {
    const uint16_t *name = L"Local\\WxePendingWait";
    ready = CreateEventW(0, 0, 0, 0);
    for (int manual = 0; manual <= 1; ++manual) {
        Handle event = CreateEventW(0, manual, 0, name);
        reader = OpenEventW(0x100000, 0, name);
        if (!event || !reader || !ready || WaitForSingleObject(reader, 5) != 258)
            ExitProcess(10);
        Handle threads[2];
        for (int i = 0; i <= manual; ++i) {
            unsigned tid;
            threads[i] = CreateThread(0, 0, pending, 0, 0, &tid);
            if (!threads[i] || WaitForSingleObject(ready, 2000))
                ExitProcess(11);
        }
        // Give the workers time to enter their blocking waits.
        Sleep(100);
        if (!SetEvent(event) || !ResetEvent(event) || WaitForSingleObject(reader, 0) != 258)
            ExitProcess(12);
        for (int i = 0; i <= manual; ++i) {
            unsigned code;
            if (WaitForSingleObject(threads[i], 2500) || !GetExitCodeThread(threads[i], &code) || code)
                ExitProcess(13 + manual);
            CloseHandle(threads[i]);
        }
        CloseHandle(reader);
        CloseHandle(event);
    }
    CloseHandle(ready);
    ExitProcess(0);
}
