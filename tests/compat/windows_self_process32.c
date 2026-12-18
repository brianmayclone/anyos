// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U GetCurrentProcessId(void);
API U OpenProcess(U, int, U);
API U GetProcessId(U);
API int GetExitCodeProcess(U, U *);
API int OpenProcessToken(U, U, U *);
API int DuplicateHandle(U, U, U, U *, U, int, U);
API int CloseHandle(U);
API U GetLastError(void);
API U WaitForSingleObject(U, U);
API __declspec(noreturn) void ExitProcess(U);

void mainCRTStartup(void) {
    U pid = GetCurrentProcessId(), code, token, copy;
    if (!pid || OpenProcess(0x400, 0, 0) || GetLastError() != 87 ||
        OpenProcess(0x400, 0, pid + 1) || GetLastError() != 5 ||
        OpenProcess(0x400, 1, pid) || GetLastError() != 50 ||
        OpenProcess(0x410, 0, pid) || GetLastError() != 5)
        ExitProcess(1);
    U h = OpenProcess(0x400, 0, pid);
    if (!h || GetProcessId(h) != pid || !GetExitCodeProcess(h, &code) || code != 259 ||
        !OpenProcessToken(h, 8, &token) || !CloseHandle(token))
        ExitProcess(2);
    if (WaitForSingleObject(h, 0) != UINT32_MAX || GetLastError() != 5 ||
        DuplicateHandle(UINT32_MAX, h, UINT32_MAX, &copy, 0x100000, 0, 0))
        ExitProcess(3);
    if (!DuplicateHandle(UINT32_MAX, h, UINT32_MAX, &copy, 0x1000, 0, 0) ||
        !CloseHandle(h) || GetProcessId(h) || GetLastError() != 6 ||
        GetProcessId(copy) != pid || !CloseHandle(copy))
        ExitProcess(4);
    h = OpenProcess(0x100000, 0, pid);
    if (!h || WaitForSingleObject(h, 0) != 258 || GetProcessId(h) || GetLastError() != 5 ||
        OpenProcessToken(h, 8, &token) || GetLastError() != 5 || !CloseHandle(h))
        ExitProcess(5);
    ExitProcess(0);
}
