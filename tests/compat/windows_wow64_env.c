// SPDX-License-Identifier: MIT
// A child of the other architecture sees its own program directories. Both
// programs belong in C:\\, either one can be started. Exit code 0 is success.
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
#ifdef _WIN64
typedef unsigned long long P;
#define SELF L"AMD64"
#define FILES L"C:\\Program Files"
#define COMMON L"C:\\Program Files\\Common Files"
#define PARTNER L"C:\\wow64-env32.exe"
#define CALL
#else
typedef unsigned P;
#define SELF L"x86"
#define FILES L"C:\\Program Files (x86)"
#define COMMON L"C:\\Program Files (x86)\\Common Files"
#define PARTNER L"C:\\wow64-env64.exe"
#define CALL __stdcall
#endif
API __declspec(noreturn) void CALL ExitProcess(U);
API U CALL GetEnvironmentVariableW(const W *, W *, U);
API int CALL SetEnvironmentVariableW(const W *, const W *);
API int CALL CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U CALL WaitForSingleObject(P, U);
API int CALL GetExitCodeProcess(P, U *);
static int is(const W *name, const W *want) {
    W text[128];
    U n = GetEnvironmentVariableW(name, text, 128), i = 0;
    if (!want) return !n;
    if (n >= 128) return 0;
    while (text[i] && text[i] == want[i]) ++i;
    return n && text[i] == want[i];
}
void start(void) {
    if (!is(L"PROCESSOR_ARCHITECTURE", SELF)) ExitProcess(1);
    if (!is(L"ProgramFiles", FILES)) ExitProcess(2);
    if (!is(L"CommonProgramFiles", COMMON)) ExitProcess(3);
    if (!is(L"PROCESSOR_ARCHITEW6432", sizeof(P) == 8 ? 0 : L"AMD64")) ExitProcess(4);
    if (!is(L"ProgramW6432", L"C:\\Program Files")) ExitProcess(5);
    W level[8];
    U n = GetEnvironmentVariableW(L"WXE_LEVEL", level, 8);
    if (n && level[0] == '2') ExitProcess(0);
    // Two steps cover both directions, whichever side starts.
    SetEnvironmentVariableW(L"WXE_LEVEL", n ? L"2" : L"1");
    P startup[20], process[4];
    for (U i = 0; i < 20; ++i) ((volatile P *)startup)[i] = 0;
    *(U *)startup = sizeof(P) == 8 ? 104 : 68; // STARTUPINFOW
    W line[] = L"partner";
    if (!CreateProcessW(PARTNER, line, 0, 0, 0, 0, 0, 0, startup, process)) ExitProcess(6);
    U code = 7;
    WaitForSingleObject(process[0], 20000);
    GetExitCodeProcess(process[0], &code);
    ExitProcess(code ? code + 10 : 0);
}
