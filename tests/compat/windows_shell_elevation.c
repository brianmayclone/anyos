// SPDX-License-Identifier: MIT
// On a disposable WXE drive, compare open and runas against the same
// absent target. No installer or printer driver is needed.
#include "windows_shell_info.h"
#define API __declspec(dllimport) __stdcall
API void ExitProcess(unsigned);
API unsigned GetLastError(void);
API int CloseHandle(uintptr_t);
API void OutputDebugStringA(const char *);
API int OpenProcessToken(uintptr_t, unsigned, uintptr_t *);
API int GetTokenInformation(uintptr_t, unsigned, void *, unsigned, unsigned *);

static int rejected(int wide, int runas, unsigned expected) {
    TestShellInfo info = {.size = sizeof info, .mask = 0x440, .process = UINTPTR_MAX};
    int ok;
    if (wide) {
        info.verb = runas ? L"runas" : L"open";
        info.file = L"C:\\missing-shell-elevation-test.exe";
        ok = ShellExecuteExW(&info);
    } else {
        info.verb = runas ? "runas" : "open";
        info.file = "C:\\missing-shell-elevation-test.exe";
        ok = ShellExecuteExA(&info);
    }
    return !ok && GetLastError() == expected && info.instance == expected && !info.process;
}

void mainCRTStartup(void) {
    uintptr_t token;
    unsigned elevated = 0, bytes = 0;
    if (!OpenProcessToken(UINTPTR_MAX, 8, &token)) ExitProcess(1);
    int ok = GetTokenInformation(token, 20, &elevated, sizeof elevated, &bytes);
    if (!CloseHandle(token) || !ok || bytes != sizeof elevated) ExitProcess(2);
    // Both paths reject a missing executable before any approval prompt.
    for (int wide = 0; wide <= 1; ++wide) {
        if (!rejected(wide, 0, 2)) ExitProcess(3 + 2 * wide);
        if (!rejected(wide, 1, 2)) ExitProcess(4 + 2 * wide);
    }
    OutputDebugStringA(elevated ? "WXE_SHELL_ELEVATED open=2 runas=2\n" :
                                  "WXE_SHELL_STANDARD open=2 runas=2\n");
    ExitProcess(0);
}
