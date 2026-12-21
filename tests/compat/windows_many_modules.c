// SPDX-License-Identifier: MIT
// Load 300 different DLL names with static TLS callbacks, then verify every
// DLL's initialized TLS on both the loading and a newly created thread.
typedef void *Handle;
typedef unsigned U32;
#define IMPORT __declspec(dllimport)
IMPORT Handle LoadLibraryA(const char *);
IMPORT void *GetProcAddress(Handle, const char *);
IMPORT Handle CreateThread(void *, unsigned long long, U32 (*)(void *), void *, U32, U32 *);
IMPORT U32 WaitForSingleObject(Handle, U32);
IMPORT int GetExitCodeThread(Handle, U32 *);
IMPORT int CloseHandle(Handle);
IMPORT __declspec(noreturn) void ExitProcess(U32);
enum { COUNT = 300 };
static int (*ready[COUNT])(void);

static U32 verify(void *unused) {
    (void)unused;
    for (U32 i = 0; i < COUNT; i++)
        if (!ready[i]()) return 1000 + i;
    return 0;
}

void mainCRTStartup(void) {
    char name[] = "probe000.dll";
    for (U32 i = 0; i < COUNT; ++i) {
        name[5] = '0' + i / 100;
        name[6] = '0' + i / 10 % 10;
        name[7] = '0' + i % 10;
        Handle h = LoadLibraryA(name);
        if (!h || !(ready[i] = GetProcAddress(h, "dll_ready"))) ExitProcess(100 + i);
    }
    U32 code = verify(0);
    if (code) ExitProcess(code);
    Handle thread = CreateThread(0, 0, verify, 0, 0, 0);
    if (!thread || WaitForSingleObject(thread, 10000) || !GetExitCodeThread(thread, &code) ||
        !CloseHandle(thread)) ExitProcess(2000);
    ExitProcess(code);
}
