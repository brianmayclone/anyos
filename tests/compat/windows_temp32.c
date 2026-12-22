// SPDX-License-Identifier: MIT
// Start from a normal WXE launch, with the default profile and no overrides.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetModuleFileNameW(U, W *, U);
API const W *GetCommandLineW(void);
API U GetTempPathW(U, W *);
API U GetTempPathA(U, char *);
API U GetEnvironmentVariableW(const W *, W *, U);
API U ExpandEnvironmentStringsW(const W *, W *, U);
API int SetEnvironmentVariableW(const W *, const W *);
API U GetTempFileNameW(const W *, const W *, U, W *);
API int DeleteFileW(const W *);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, U *, U *);
API U WaitForSingleObject(U, U);
API int GetExitCodeProcess(U, U *);
API int CloseHandle(U);
static const W user[] = L"C:\\Users\\Default\\AppData\\Local\\Temp";
static const W machine[] = L"C:\\Windows\\Temp";

static int equal(const W *s, const W *t) {
    while (*s && *s == *t) { ++s; ++t; }
    return *s == *t;
}
static U check(const W *expected) {
    W dir[261], file[261];
    char ansi[261];
    U n = 0;
    while (expected[n]) ++n;
    if (GetTempPathW(0, 0) != n + 2 || GetTempPathW(n + 1, dir) != n + 2 ||
        GetTempPathW(n + 2, dir) != n + 1 || dir[n] != '\\' || dir[n + 1])
        return 1;
    if (GetTempPathA(261, ansi) != n + 1 || ansi[n] != '\\' || ansi[n + 1])
        return 2;
    for (U i = 0; i < n; ++i)
        if (dir[i] != expected[i] || ansi[i] != expected[i]) return 3;
    if (!GetTempFileNameW(dir, L"TST", 0, file) || !DeleteFileW(file)) return 4;
    return 0;
}

void mainCRTStartup(void) {
    for (const W *s = GetCommandLineW(); *s; ++s) {
        if (*s != ' ' || s[1] != '#') continue;
        W tmp[261];
        if (!GetEnvironmentVariableW(L"TMP", tmp, 261) || !equal(tmp, machine) ||
            !GetEnvironmentVariableW(L"TEMP", tmp, 261) || !equal(tmp, user))
            ExitProcess(10);
        U result = check(machine);
        ExitProcess(result ? 10 + result : 0);
    }
    W image[261], line[] = L"temp32.exe #child", value[261];
    U result = check(user);
    if (result) ExitProcess(result);
    if (!GetEnvironmentVariableW(L"TMP", value, 261) || !equal(value, user) ||
        !SetEnvironmentVariableW(L"tmp", machine) ||
        !ExpandEnvironmentStringsW(L"%TMP%", value, 261) || !equal(value, machine))
        ExitProcess(5);
    U startup[17] = {68}, child[4], code;
    U n = GetModuleFileNameW(0, image, 261);
    if (!n || n >= 261 || !CreateProcessW(image, line, 0, 0, 0, 0, 0, 0, startup, child))
        ExitProcess(6);
    if (WaitForSingleObject(child[0], 15000) || !GetExitCodeProcess(child[0], &code))
        ExitProcess(7);
    CloseHandle(child[1]);
    CloseHandle(child[0]);
    if (code) ExitProcess(code);
    if (!SetEnvironmentVariableW(L"TMP", 0) || check(user)) ExitProcess(8);
    // Exercise the same PE32 execution-context ABI as the MSI host.
    U previous;
    __asm__ volatile ("movl %%fs:0x81c,%0\n\tmovl $0x544d5031,%%fs:0x81c"
                      : "=r"(previous) : : "memory");
    if (check(machine) || !SetEnvironmentVariableW(L"TMP", user) ||
        !SetEnvironmentVariableW(L"Temp", 0) || check(user) ||
        !ExpandEnvironmentStringsW(L"%TMP%", value, 261) || !equal(value, user) ||
        GetEnvironmentVariableW(L"TEMP", value, 261)) ExitProcess(20);
    __asm__ volatile ("movl %0,%%fs:0x81c" : : "r"(previous) : "memory");
    if (GetEnvironmentVariableW(L"TMP", value, 261) ||
        !GetEnvironmentVariableW(L"TEMP", value, 261) || !equal(value, user))
        ExitProcess(21);
    ExitProcess(0);
}
