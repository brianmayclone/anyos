// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
enum { LIST = sizeof(H) == 8 ? 13 : 17 }; // words of a STARTUPINFOW
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API int CloseHandle(H);
API U GetLastError(void);
API U GetProcessId(H);
API int TerminateProcess(H, U);
API void Sleep(U);
API int CreatePipe(H *, H *, const void *, U);
API H CreateFileMappingW(H, void *, U, U, U, const W *);
API int GetHandleInformation(H, U *);
API int SetHandleInformation(H, U, U);
API const W *GetCommandLineW(void);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, void *, void *, void *);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API int InitializeProcThreadAttributeList(void *, U, U, H *);
API int UpdateProcThreadAttribute(void *, U, H, const void *, H, void *, H *);
API void DeleteProcThreadAttributeList(void *);

void mainCRTStartup(void) {
    U flags;
    for (const W *p = GetCommandLineW(); *p; ++p) {
        if (*p == '!') {
            Sleep(15000);
            ExitProcess(17);
        }
        if (*p != '@') continue;
        H handles[4] = {0};
        for (U i = 0; i < 32; ++i) {
            if (*++p < 'A' || *p > 'P') ExitProcess(10);
            handles[i / 8] |= (H)(*p - 'A') << ((i % 8) * 4);
        }
        if (!GetHandleInformation(handles[0], &flags) || flags != 1 ||
            GetHandleInformation(handles[1], &flags) || GetLastError() != 6 ||
            !GetHandleInformation(handles[2], &flags) || flags != 1 ||
            GetHandleInformation(handles[3], &flags) || GetLastError() != 6)
            ExitProcess(11);
        TerminateProcess(UINTPTR_MAX, 42);
        ExitProcess(18);
    }

    static H normal[LIST];
    normal[0] = sizeof normal;
    static W sleeper[] = L"C:\\game\\attribute.exe !";
    H other[4];
    if (!CreateProcessW(0, sleeper, 0, 0, 0, 0, 0, 0, normal, other)) ExitProcess(19);
    U code;
    if (TerminateProcess(other[1], 70) || GetLastError() != 6 ||
        !TerminateProcess(other[0], 71) || WaitForSingleObject(other[0], 5000) ||
        !GetExitCodeProcess(other[0], &code) || code != 71)
        ExitProcess(20);
    if (TerminateProcess(other[0], 72) || GetLastError() != 5 ||
        !CloseHandle(other[0]) || !CloseHandle(other[1]) ||
        TerminateProcess(other[0], 73) || GetLastError() != 6)
        ExitProcess(21);

    H list[128], size = 0;
    if (InitializeProcThreadAttributeList(0, 2, 0, &size) || GetLastError() != 122 ||
        !size || size > sizeof list)
        ExitProcess(1);
    --size;
    if (InitializeProcThreadAttributeList(list, 2, 0, &size) || GetLastError() != 122 ||
        !InitializeProcThreadAttributeList(list, 2, 0, &size))
        ExitProcess(2);
    unsigned long long policy[2] = {0, 1ULL << 28};
    if (UpdateProcThreadAttribute(list, 0, 0x20007, policy, sizeof policy, 0, 0) ||
        GetLastError() != 50)
        ExitProcess(13);
    policy[1] = 2ULL << 28;
    if (!UpdateProcThreadAttribute(list, 0, 0x20007, policy, sizeof policy, 0, 0) ||
        UpdateProcThreadAttribute(list, 0, 0x20007, policy, sizeof policy, 0, 0))
        ExitProcess(14);
    static W line[] = L"C:\\game\\attribute.exe @AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    H handles[4];
    if (!CreatePipe(&handles[2], &handles[3], 0, 0)) ExitProcess(12);
    for (U i = 0; i < 4; ++i) {
        if (i < 2) handles[i] = CreateFileMappingW(UINTPTR_MAX, 0, 4, 0, 4096, 0);
        if (!handles[i] || !SetHandleInformation(handles[i], 1, 1))
            ExitProcess(3);
        for (U n = 0; n < 8; ++n)
            line[sizeof(line) / sizeof(W) - 33 + 8 * i + n] = 'A' + ((handles[i] >> (4*n)) & 15);
    }
    H selected[2] = {handles[0], handles[2]};
    if (UpdateProcThreadAttribute(list, 0, 0x20002, handles, 1, 0, 0) ||
        !UpdateProcThreadAttribute(list, 0, 0x20002, selected, sizeof selected, 0, 0) ||
        UpdateProcThreadAttribute(list, 0, 0x20002, handles, sizeof handles, 0, 0))
        ExitProcess(4);
    static H startup[LIST + 1];
    H child[4];
    startup[0] = sizeof startup;
    startup[LIST] = (H)list;
    if (CreateProcessW(0, line, 0, 0, 0, 0x80000, 0, 0, startup, child))
        ExitProcess(5);
    if (!CreateProcessW(0, line, 0, 0, 1, 0x80000, 0, 0, startup, child))
        ExitProcess(6);
    U pid = (U)child[2];
    if (!pid || GetProcessId(child[0]) != pid || GetProcessId(child[1]) || GetLastError() != 6)
        ExitProcess(15);
    U status;
    if (WaitForSingleObject(child[0], 15000) || !GetExitCodeProcess(child[0], &status))
        ExitProcess(7);
    if (status != 42) ExitProcess(100 + status);
    if (GetProcessId(child[0]) != pid || !CloseHandle(child[0]) ||
        GetProcessId(child[0]) || GetLastError() != 6)
        ExitProcess(16);
    if (!SetHandleInformation(handles[0], 1, 0) ||
        CreateProcessW(0, line, 0, 0, 1, 0x80000, 0, 0, startup, child))
        ExitProcess(8);
    DeleteProcThreadAttributeList(list);
    if (!CloseHandle(child[1]) ||
        !CloseHandle(handles[0]) || !CloseHandle(handles[1]) ||
        !CloseHandle(handles[2]) || !CloseHandle(handles[3]))
        ExitProcess(9);
    ExitProcess(0);
}
