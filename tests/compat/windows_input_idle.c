// SPDX-License-Identifier: MIT
// Run as C:\idle.exe (PE32) or C:\idle64.exe (PE32+). Both parent and
// children use the GUI subsystem without creating a native window.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API const W *GetCommandLineW(void);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U WaitForInputIdle(H, U);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API int CloseHandle(H);
API void Sleep(U);
API __declspec(noreturn) void ExitProcess(U);
API H SetTimer(H, H, U, H);
API int KillTimer(H, H);
API int GetMessageW(void *, H, U, U);
API U MsgWaitForMultipleObjectsEx(U, const H *, U, U, U);

#ifdef _WIN64
#define IMAGE L"C:\\idle64.exe"
#else
#define IMAGE L"C:\\idle.exe"
#endif

static U child(int use_wait) {
    // A nonblocking queue check followed by Sleep must not signal input idle.
    if (MsgWaitForMultipleObjectsEx(0, NULL, 0, 0x10, 0) != 258) return 1;
    Sleep(200);
    H timer = SetTimer(0, 0, 500, 0);
    if (!timer) return 2;
    if (use_wait && MsgWaitForMultipleObjectsEx(0, NULL, 2000, 0x10, 0)) return 3;
    struct { H hwnd; U id; H wparam, lparam; U time; int x, y; } message;
    if (GetMessageW(&message, 0, 0, 0) != 1 || message.hwnd || message.id != 0x113 ||
        message.wparam != timer || !KillTimer(0, timer)) return 4;
    return 0;
}

static U run(W *line) {
    struct { H process, thread; U pid, tid; } pi;
    static H startup[sizeof(H) == 8 ? 13 : 17] = {sizeof startup};
    if (!CreateProcessW(IMAGE, line, NULL, NULL, 0, 0, NULL, NULL, startup, &pi)) return 5;
    U code;
    if (WaitForInputIdle(pi.process, 5) != 258) return 6;
    if (WaitForInputIdle(pi.process, 3000) || WaitForInputIdle(pi.process, 0)) return 7;
    if (WaitForSingleObject(pi.process, 5000) || !GetExitCodeProcess(pi.process, &code) ||
        !CloseHandle(pi.thread) || !CloseHandle(pi.process)) return 8;
    return code;
}

void mainCRTStartup(void) {
    for (const W *p = GetCommandLineW(); *p; ++p)
        if (*p == ' ' && (p[1] == 'g' || p[1] == 'm') && !p[2])
            ExitProcess(child(p[1] == 'm'));
    static W get[] = IMAGE L" g", wait[] = IMAGE L" m";
    U status = run(get);
    if (status) ExitProcess(10 + status);
    status = run(wait);
    ExitProcess(status ? 20 + status : 0);
}
