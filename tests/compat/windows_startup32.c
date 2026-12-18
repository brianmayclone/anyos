// SPDX-License-Identifier: MIT
// Start this program as startup.exe in a WXE working directory.
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API void Sleep(U);
API U WaitForInputIdle(U, U);
API U GetLastError(void);
API const uint16_t *GetCommandLineW(void);
API int CreateProcessW(const uint16_t *, uint16_t *, void *, void *, int, U, void *, const uint16_t *, U *, U *);
API U WaitForSingleObject(U, U);
API int GetExitCodeProcess(U, U *);
API int CloseHandle(U);
API __declspec(noreturn) void ExitProcess(U);

void mainCRTStartup(void) {
    for (const uint16_t *p = GetCommandLineW(); *p; ++p)
        if (*p == ' ' && p[1] == 'c' && !p[2]) {
            Sleep(200);
            ExitProcess(42);
        }
    static uint16_t line[] = L"startup.exe c";
    static U startup[17] = {68}, child[4];
    startup[11] = 1; // STARTF_USESHOWWINDOW
    if (CreateProcessW(0, line, 0, 0, 0, 0x20, 0, 0, startup, child) || GetLastError() != 50)
        ExitProcess(1); // SW_HIDE is not implemented
    startup[12] = 1; // SW_SHOWNORMAL
    startup[11] |= 0x100;
    if (CreateProcessW(0, line, 0, 0, 0, 0x20, 0, 0, startup, child) || GetLastError() != 50)
        ExitProcess(2); // standard handle remap still requires inheritance
    startup[11] = 1;
    U status;
    if (!CreateProcessW(0, line, 0, 0, 0, 0x20, 0, 0, startup, child))
        ExitProcess(3);
    if (WaitForInputIdle(child[1], 0) != UINT32_MAX || GetLastError() != 6 ||
        WaitForInputIdle(child[0], 0) || WaitForInputIdle(child[0], 20))
        ExitProcess(5);
    if (!CloseHandle(child[1]) || WaitForSingleObject(child[0], 5000) ||
        !GetExitCodeProcess(child[0], &status) || status != 42 || !CloseHandle(child[0]))
        ExitProcess(4);
    static uint16_t gui[] = L"idlechild.exe";
    if (!CreateProcessW(0, gui, 0, 0, 0, 0, 0, 0, startup, child))
        ExitProcess(6);
    if (WaitForInputIdle(child[0], 5) != 258 || WaitForInputIdle(child[0], 3000) ||
        WaitForInputIdle(child[0], 0))
        ExitProcess(7);
    if (WaitForSingleObject(child[0], 5000) || !GetExitCodeProcess(child[0], &status) ||
        status || !CloseHandle(child[1]) || !CloseHandle(child[0]))
        ExitProcess(8);
    ExitProcess(0);
}
