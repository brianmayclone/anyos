// SPDX-License-Identifier: MIT
// Both ABIs launch a second instance with an explicit Unicode environment.
#include <stddef.h>
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API int CloseHandle(H);
API U GetLastError(void);
API int SetProcessShutdownParameters(U, U);
API int GetProcessShutdownParameters(U *, U *);
API U GetPriorityClass(H);
API int GetThreadPriority(H);
API int SetThreadPriority(H, int);
API const W *GetCommandLineW(void);
API U GetModuleFileNameW(H, W *, U);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API __declspec(noreturn) void ExitProcess(U);
API W *GetEnvironmentStringsW(void);
API int FreeEnvironmentStringsW(W *);
API int SetEnvironmentVariableW(const W *, const W *);
API U GetEnvironmentVariableW(const W *, W *, U);

void mainCRTStartup(void) {
    U level = 123, flags = 456;
    if (GetProcessShutdownParameters(NULL, &flags) || GetLastError() != 87 || flags != 456 ||
        GetProcessShutdownParameters(&level, NULL) || GetLastError() != 87 || level != 123 ||
        !GetProcessShutdownParameters(&level, &flags) || level != 0x280 || flags)
        ExitProcess(12);
    if (!SetProcessShutdownParameters(0x280, 1) ||
        SetProcessShutdownParameters(0x280, 2) || GetLastError() != 87 ||
        SetProcessShutdownParameters(0x400, 0) || GetLastError() != 87 ||
        SetProcessShutdownParameters(0x100, 0) || GetLastError() != 50 ||
        !GetProcessShutdownParameters(&level, &flags) || level != 0x280 || flags != 1)
        ExitProcess(13);
    W environment[] = L"FIRST=\x03a9\0LAST=7\0";
    W value[16];
    for (const W *arg = GetCommandLineW(); *arg; ++arg) {
        if (*arg == ' ' && arg[1] == '+') {
            if (GetEnvironmentVariableW(L"first", value, 16) != 1 || value[0] != 0x3a9 ||
                GetEnvironmentVariableW(L"last", value, 16) != 1 || value[0] != '8' ||
                GetEnvironmentVariableW(L"ProgramFiles", value, 16) ||
                !SetEnvironmentVariableW(L"last", L"9"))
                ExitProcess(14);
            ExitProcess(0);
        }
        if (*arg != ' ' || arg[1] != '#') continue;
        H thread = UINTPTR_MAX - 1;
        if (GetPriorityClass(UINTPTR_MAX) != 0x8000 || GetThreadPriority(thread) ||
            !SetThreadPriority(thread, -1) || GetThreadPriority(thread) != -1 ||
            !SetThreadPriority(thread, 0) || GetThreadPriority(thread)) ExitProcess(9);
        W *block = GetEnvironmentStringsW();
        if (!block) ExitProcess(6);
        for (U i = 0; i < sizeof(environment) / sizeof(W); ++i)
            if (block[i] != environment[i]) ExitProcess(7);
        if (!FreeEnvironmentStringsW(block)) ExitProcess(8);
        if (GetEnvironmentVariableW(L"first", value, 16) != 1 || value[0] != 0x3a9 ||
            GetEnvironmentVariableW(L"last", value, 16) != 1 || value[0] != '7' ||
            GetEnvironmentVariableW(L"ProgramFiles", value, 16))
            ExitProcess(1);
        W child[260], cmd[] = L"probe.exe +";
        static H info[17] = {sizeof(H) == 4 ? 68 : 104};
        H proc[4];
        U status;
        if (!SetEnvironmentVariableW(L"last", L"8") || !GetModuleFileNameW(0, child, 260) ||
            !CreateProcessW(child, cmd, NULL, NULL, 0, 0, NULL, NULL, info, proc) ||
            !CloseHandle(proc[1]) || WaitForSingleObject(proc[0], 5000) ||
            !GetExitCodeProcess(proc[0], &status) || !CloseHandle(proc[0]) ||
            GetEnvironmentVariableW(L"last", value, 16) != 1 || value[0] != '8')
            ExitProcess(15);
        ExitProcess(status);
    }
    W path[260], line[] = L"probe.exe #";
    static W oversized[2050] = L"OVER=";
    static H startup[17] = {104};
    H process[4];
    U code;
    if (sizeof(H) == 4) startup[0] = 68;
    for (U i = 5; i < 2048; ++i) oversized[i] = 'a';
    if (!GetModuleFileNameW(0, path, 260) ||
        CreateProcessW(path, line, NULL, NULL, 0, 0x400, oversized, NULL, startup, process) ||
        CreateProcessW(path, line, NULL, NULL, 0, 0x400, L"INVALID\0", NULL, startup, process))
        ExitProcess(2);
    if (GetPriorityClass(UINTPTR_MAX) != 0x20 ||
        CreateProcessW(path, line, NULL, NULL, 0, 0x8420, environment, NULL, startup, process))
        ExitProcess(10);
    if (!CreateProcessW(path, line, NULL, NULL, 0, 0x8400, environment, NULL, startup, process))
        ExitProcess(3);
    if (GetPriorityClass(process[0]) != 0x8000 || GetPriorityClass(process[1])) ExitProcess(11);
    if (!CloseHandle(process[1]) || WaitForSingleObject(process[0], 5000) ||
        !GetExitCodeProcess(process[0], &code) || !CloseHandle(process[0]))
        ExitProcess(4);
    if (GetEnvironmentVariableW(L"first", value, 16)) ExitProcess(5);
    ExitProcess(code);
}
