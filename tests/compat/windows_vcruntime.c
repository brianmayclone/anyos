// SPDX-License-Identifier: MIT
// What the Visual C++ 2015 libraries import from the C runtime (PE32). Exit 41.
typedef unsigned int u32; typedef long long i64; typedef unsigned short u16;
#define D __declspec(dllimport)
D void __stdcall ExitProcess(u32); D u32 __stdcall WaitForSingleObject(u32, u32); D void __stdcall Sleep(u32);
D u32 __stdcall GetModuleHandleA(const char *); D void *__stdcall GetProcAddress(u32, const char *);
int _fltused;
static u32 crt;
#define F(ret, name, ...) ((ret(__cdecl *)(__VA_ARGS__))need(#name))
static void *need(const char *n) { void *p = GetProcAddress(crt, n); if (!p) ExitProcess(2); return p; }
static volatile int ran;
static void __cdecl worker(void *arg) { Sleep(50); ran = *(int *)arg; }
static int same(const u16 *a, const u16 *b) { while (*a && *a == *b) a++, b++; return *a == *b; }
void start(void) {
    crt = GetModuleHandleA("ucrtbase.dll");
    if (!crt) ExitProcess(1);
    char *p = F(char *, _malloc_base, u32)(16);
    for (int i = 0; i < 16; i++) p[i] = 7;
    p = F(char *, _recalloc, void *, u32, u32)(p, 100, 40);
    if (!p || p[15] != 7 || p[16] || p[3999]) ExitProcess(3);
    if (F(void *, _expand, void *, u32)(p, 10) != p || F(void *, _expand, void *, u32)(p, 1 << 24)) ExitProcess(4);
    F(void, _free_base, void *)(p);
    if (F(void *, _recalloc, void *, u32, u32)(0, 0x10000, 0x10000)) ExitProcess(5);
    int value = 9;
    u32 thread = F(u32, _beginthread, void *, u32, void *)(worker, 0, &value);
    if (thread + 1 < 2) ExitProcess(6);
    for (int i = 0; i < 100 && !ran; i++) Sleep(20);
    if (ran != 9) ExitProcess(7);
    int tm[9] = {75, 59, 23, 31, 11, 99, 0, 0, 0}; // carries into 2000-01-01 00:00:15
    if (F(i64, _mktime64, int *)(tm) != 946684815 || tm[0] != 15 || tm[5] != 100 || tm[4] || tm[3] != 1 || tm[6] != 6) ExitProcess(8);
    int leap[9] = {0, 0, 0, 29, 1, 124, 0, 0, 0};
    if (F(i64, _mktime64, int *)(leap) != 1709164800 || leap[7] != 59) ExitProcess(9);
    int early[9] = {0, 0, 0, 1, 0, 60, 0, 0, 0};
    if (F(i64, _mktime64, int *)(early) != -1) ExitProcess(10);
    int before = F(int, clock, void)(); Sleep(60);
    int after = F(int, clock, void)();
    if (before < 0 || after < before + 40 || after > 600000) ExitProcess(11);
    u16 text[] = {'a', 'b', 'c', 0};
    if (!same(F(u16 *, _wcsrev, u16 *)(text), L"cba")) ExitProcess(12);
    if (!F(int, iswprint, int)('A') || !F(int, iswprint, int)(' ') || F(int, iswprint, int)(7)) ExitProcess(13);
    u16 full[260];
    if (!F(void *, _wfullpath, u16 *, const u16 *, u32)(full, L"C:\\Windows\\..\\x.txt", 260) || !same(full, L"C:\\x.txt")) ExitProcess(14);
    if (F(int, _seh_filter_dll, u32, void *)(0xc0000005, 0)) ExitProcess(15);
    // The Microsoft Foundation Classes name their language files this way.
    const u16 *parts[] = {L"C:\\", L"ENU"};
    if (F(int, __stdio_common_vsnwprintf_s, i64, u16 *, u32, u32, const u16 *, void *, const void *)
            (4, full, 260, 259, L"%TsMFC140%Ts.DLL", 0, parts) != 16 || !same(full, L"C:\\MFC140ENU.DLL")) ExitProcess(16);
    double half = 0.5;
    if (F(int, __stdio_common_vsnwprintf_s, i64, u16 *, u32, u32, const u16 *, void *, const void *)
            (4, full, 260, 259, L"%.1Lf", 0, &half) != 3 || !same(full, L"0.5")) ExitProcess(17);
    ExitProcess(41);
}
