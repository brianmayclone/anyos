// SPDX-License-Identifier: MIT
// Test kernelbase thunks and WXE services with live guest mappings.
typedef unsigned int U32;
typedef unsigned long long U64;
typedef unsigned short W;
#define IMPORT __declspec(dllimport)
IMPORT __declspec(noreturn) void ExitProcess(U32);
IMPORT void *GetModuleHandleW(const W *);
IMPORT void *LoadLibraryW(const W *);
IMPORT void *GetProcAddress(void *, const char *);
IMPORT int FreeLibrary(void *);
IMPORT U32 GetCurrentProcessId(void);
IMPORT void *GetStdHandle(U32);
IMPORT int WriteConsoleW(void *, const W *, U32, U32 *, void *);
IMPORT int QueryPerformanceCounter(U64 *);
IMPORT int QueryPerformanceFrequency(U64 *);
IMPORT void GetSystemTimeAsFileTime(U64 *);
IMPORT void GetSystemInfo(U32 *);
IMPORT void Sleep(U32);
IMPORT void *VirtualAlloc(void *, U64, U32, U32);
IMPORT int VirtualFree(void *, U64, U32);
IMPORT int VirtualProtect(void *, U64, U32, U32 *);
IMPORT void *GetProcessHeap(void);
IMPORT void *HeapAlloc(void *, U32, U64);
IMPORT void *HeapReAlloc(void *, U32, void *, U64);
IMPORT U64 HeapSize(void *, U32, const void *);
IMPORT int HeapFree(void *, U32, void *);
IMPORT U32 FlsAlloc(void (*)(void *));
IMPORT int FlsSetValue(U32, void *);
IMPORT int FlsFree(U32);
IMPORT void *FlsGetValue(U32);
IMPORT void *FindFirstFileW(const W *, void *);
IMPORT int FindClose(void *);

typedef int (*Filter)(void *);
IMPORT Filter SetUnhandledExceptionFilter(Filter);
IMPORT void RaiseException(U32, U32, U32, const U64 *);
IMPORT void *AddVectoredContinueHandler(U32, Filter);
IMPORT U32 RemoveVectoredContinueHandler(void *);
static U32 filtered, continued;
static int on_continue(void *info) {
    (void)info;
    ++continued;
    return 0;
}
static int resume(void *info) {
    if (**(U32 **)info != 0xe0123456) return 0;
    filtered++;
    return -1;
}

static U32 called;
static void cleanup(void *p) { if (p == &called) ++called; }

void mainCRTStartup(void) {
    U32 info[12] = {0};
    GetSystemInfo(info);
    if (info[0] != 12 || info[1] != 4096 || !info[8] || info[9] == 8664) ExitProcess(109);
    U32 wrote = 0;
    if (!WriteConsoleW(GetStdHandle(-11), L"WXE ARM64\n", 10, &wrote, 0) || wrote != 10)
        ExitProcess(110);
    void *base = GetModuleHandleW(L"kernel32.dll");
    void *lib = LoadLibraryW(L"kernel32.dll");
    if (!base || base != lib) ExitProcess(111);
    U32 (*pid)(void) = (U32 (*)(void))GetProcAddress(lib, "GetCurrentProcessId");
    if (!pid || pid() != GetCurrentProcessId() || !FreeLibrary(lib)) ExitProcess(112);
    U64 now = 0, before, after, hz;
    GetSystemTimeAsFileTime(&now);
    if (!now || !QueryPerformanceFrequency(&hz) || !hz || !QueryPerformanceCounter(&before))
        ExitProcess(113);
    Sleep(1);
    if (!QueryPerformanceCounter(&after) || after < before) ExitProcess(114);
    void *heap = GetProcessHeap();
    unsigned char *p = HeapAlloc(heap, 8, 41);
    if (!p || p[40]) ExitProcess(115);
    p[40] = 123;
    p = HeapReAlloc(heap, 8, p, 1000);
    if (!p || p[40] != 123 || p[999] || HeapSize(heap, 0, p) < 1000 || !HeapFree(heap, 0, p))
        ExitProcess(116);
    volatile U32 *page = VirtualAlloc(0, 4096, 0x3000, 4);
    if (!page) ExitProcess(117);
    *page = 11;
    U32 old = 0;
    if (!VirtualProtect((void *)page, 4096, 2, &old) || old != 4 || *page != 11) ExitProcess(118);
    if (!VirtualFree((void *)page, 0, 0x8000)) ExitProcess(119);
    U32 key = FlsAlloc(cleanup);
    if (key == ~0u || !FlsSetValue(key, &called) || FlsGetValue(key) != &called ||
        !FlsFree(key) || called != 1) ExitProcess(120);
    U64 data[74];
    void *find = FindFirstFileW(L"C:\\test\\*.exe", data);
    if (find == (void *)-1 || !FindClose(find)) ExitProcess(121);
    // A top-level filter alone does not trigger vectored continue callbacks.
    void *handler = AddVectoredContinueHandler(1, on_continue);
    if (!handler) ExitProcess(123);
    Filter previous = SetUnhandledExceptionFilter(resume);
    RaiseException(0xe0123456, 0, 0, 0);
    if (SetUnhandledExceptionFilter(previous) != resume || filtered != 1) ExitProcess(122);
    if (!RemoveVectoredContinueHandler(handler) || continued) ExitProcess(124);
    ExitProcess(42);
}
