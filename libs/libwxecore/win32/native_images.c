// SPDX-License-Identifier: MIT
// nativeimages.exe. Windows has a scheduled task for the native images of
// .NET Framework that installations have ordered. This program does its work:
// it lets the installed 64-bit generator carry out its own list. The one for
// 32 bits needs type library marshalling between PE32 processes first.
// The idle priority class passes on to the generator and its workers, so they
// only use the time that no other program wants.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API long RegOpenKeyExW(H, const W *, U, U, H *);
API long RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long RegCloseKey(H);
API H GetCurrentProcess(void);
API int SetPriorityClass(H, U);
API U GetWindowsDirectoryW(W *, U);
API U GetFileAttributesW(const W *);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API int CloseHandle(H);
API __declspec(noreturn) void ExitProcess(U);

enum { MACHINE = 0x80000002u, READ = 0x20019, VIEW64 = 0x100, IDLE_CLASS = 0x40, NO_WINDOW = 0x08000000 };

static int ordered(void) {
    H key;
    U type = 0, value = 0, bytes = sizeof value;
    if (RegOpenKeyExW(MACHINE, L"SOFTWARE\\Microsoft\\.NETFramework\\v2.0.50727\\NGenService\\Roots", 0, READ | VIEW64, &key))
        return 0;
    long error = RegQueryValueExW(key, L"WorkPending", 0, &type, &value, &bytes);
    RegCloseKey(key);
    return !error && type == 4 && bytes == 4 && value;
}

static W *append(W *at, const W *text) {
    while ((*at = *text++)) ++at;
    return at;
}

static U run(void) {
    W program[340], line[360];
    U n = GetWindowsDirectoryW(program, 260);
    if (!n || n >= 260) return 1;
    append(program + n, L"\\Microsoft.NET\\Framework64\\v4.0.30319\\ngen.exe");
    if (GetFileAttributesW(program) == ~0u) return 0;
    append(append(append(append(line, L"\""), program), L"\" "), L"executeQueuedItems 3 /nologo");
    static U startup[26];
    startup[0] = sizeof startup;
    struct { H process, thread; U pid, tid; } child;
    if (!CreateProcessW(program, line, 0, 0, 0, IDLE_CLASS | NO_WINDOW, 0, 0, startup, &child)) return 1;
    U code = 1;
    WaitForSingleObject(child.process, ~0u);
    GetExitCodeProcess(child.process, &code);
    CloseHandle(child.thread);
    CloseHandle(child.process);
    return code;
}

void mainCRTStartup(void) {
    SetPriorityClass(GetCurrentProcess(), IDLE_CLASS);
    ExitProcess(ordered() ? run() : 0);
}
