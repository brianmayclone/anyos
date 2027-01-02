// SPDX-License-Identifier: MIT
// On a 1024x768 desktop the worker's ownerless message must appear above
// the main window. Press Enter without first clicking. Yes exits with 42.
// For MB_TOPMOST and MB_SYSTEMMODAL, click the main window first.
// The message must remain visible and clicking Yes must still exit with 42.
// With MB_TASKMODAL, Tab then Enter must choose No (exit 7).
// With MB_DEFBUTTON2, Enter alone exits 7 and Tab then Enter exits 42.
// Right then Enter from Yes exits 7. Left then Enter from No exits 42.
// In owned mode, start on No. Press Enter after Left, Right, no arrow,
// Right twice or Left twice for exit 6, 2, 7, 6 or 2. Escape exits 2.
#include <stddef.h>
#include <stdint.h>

typedef uintptr_t H;
typedef unsigned U;
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API void __stdcall Sleep(U);
API U __stdcall GetTickCount(void);
API H __stdcall CreateThread(void *, uintptr_t, U (__stdcall *)(void *), void *, U, U *);
API int __stdcall GetExitCodeThread(H, U *);
API H __stdcall CreateWindowExW(U, const uint16_t *, const uint16_t *, U, int, int, int, int, H, H, H, void *);
API U __stdcall MsgWaitForMultipleObjects(U, const H *, int, U, U);
API int __stdcall PeekMessageW(void *, H, U, U, U);
API H __stdcall DispatchMessageW(const void *);
API int __stdcall MessageBoxA(H, const char *, const char *, U);

enum { MB_YESNOCANCEL = 3, MB_YESNO = 4, MB_ICONERROR = 0x10, MB_DEFBUTTON2 = 0x100, IDYES = 6, IDNO = 7 };
enum { MB_SYSTEMMODAL = 0x1000, MB_TASKMODAL = 0x2000, MB_TOPMOST = 0x40000 };
#ifndef BOX_MODE
#define BOX_MODE MB_TASKMODAL
#endif

static U __stdcall ask(void *unused) {
    (void)unused;
    Sleep(1000);
    return MessageBoxA(0, "The operation failed.", "Worker message",
                       MB_YESNO | MB_ICONERROR | BOX_MODE);
}

static U run(void) {
    H window = CreateWindowExW(0, L"STATIC", L"Main window", 0x10cf0000,
                               112, 104, 800, 560, 0, 0, 0, NULL);
    if (!window) return 1;
    if ((BOX_MODE & 15) == MB_YESNOCANCEL)
        return MessageBoxA(window, "The operation failed.", "Owned message", BOX_MODE | MB_ICONERROR);
    H worker = CreateThread(NULL, 0, ask, NULL, 0, NULL);
    if (!worker) return 2;
    U start = GetTickCount();
    while (GetTickCount() - start < 30000) {
        U result = MsgWaitForMultipleObjects(1, &worker, 0, 100, 0x4ff);
        if (result == 0) {
            U answer;
            if (!GetExitCodeThread(worker, &answer)) return 3;
            return answer == IDYES ? 42 : answer == IDNO ? IDNO : 4;
        }
        if (result != 1 && result != 258) return 5;
        uint64_t message[8];
        while (PeekMessageW(message, 0, 0, 0, 1)) DispatchMessageW(message);
    }
    return 6;
}

void __stdcall start(void) { ExitProcess(run()); }
