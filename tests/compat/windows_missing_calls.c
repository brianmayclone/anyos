// SPDX-License-Identifier: MIT
// Two calls that ended programs because they were missing. A crash reporter
// asks for a dump: that may fail, but the program must go on.
// DwmEnableComposition is imported by its number.
// Built for 32 and 64 bit by build-pe-missing-calls.sh, status 0 is success.
typedef unsigned U;
typedef unsigned short W;
typedef void *P;
#define API __declspec(dllimport) __stdcall
U API GetTempPathW(U, W *);
P API CreateFileW(const W *, U, U, void *, U, U, void *);
P API GetCurrentProcess(void);
U API GetCurrentProcessId(void);
int API GetFileSizeEx(void *, long long *);
void API SetLastError(U);
U API GetLastError(void);
__declspec(noreturn) void API ExitProcess(U);
P API LoadLibraryW(const W *);
P API GetProcAddress(P, const char *);
U API GetModuleFileNameW(P, W *, U);
int API MiniDumpWriteDump(void *, U, void *, U, void *, void *, void *);

void mainCRTStartup(void) {
    static W path[300];
    const W *name = L"wxe-dump.tmp";
    U n = GetTempPathW(260, path);
    if (!n || n > 260) ExitProcess(7);
    for (U i = 0; i < 13; ++i) path[n + i] = name[i];
    void *file = CreateFileW(path, 0xc0000000u, 0, 0, 2, 0x04000000, 0); // always new, deleted when closed
    if (file == (void *)-1) ExitProcess(1);
    SetLastError(0);
    int ok = MiniDumpWriteDump(GetCurrentProcess(), GetCurrentProcessId(), file, 0, 0, 0, 0);
    U code = GetLastError();
    long long size;
    if (!GetFileSizeEx(file, &size)) ExitProcess(2);
    // Success means that there is a dump, failure names a reason.
    if (ok ? !size : !code) ExitProcess(3);
    // Programs also ask for the function while they run.
    P help = LoadLibraryW(L"dbghelp.dll");
    if (!help || !GetProcAddress(help, "MiniDumpWriteDump")) ExitProcess(9);
    P dwm = LoadLibraryW(L"dwmapi.dll");
    U(__stdcall *enable)(U) = (void *)GetProcAddress(dwm, (const char *)102);
    if (!enable || enable != (void *)GetProcAddress(dwm, "DwmEnableComposition")) ExitProcess(4);
    // Other numbers never reach a function of another library, such as WSAStartup.
    SetLastError(0);
    if (GetProcAddress(dwm, (const char *)115) || GetLastError() != 127) ExitProcess(8);
    if (enable(0) || enable(1)) ExitProcess(5); // no effect since Windows 8, but success
    n = GetModuleFileNameW(dwm, path, 260);
    if (n < 11 || (path[n - 10] | 32) != 'd' || (path[n - 5] | 32) != 'i') ExitProcess(6);
    ExitProcess(0);
}
