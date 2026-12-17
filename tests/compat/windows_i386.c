// SPDX-License-Identifier: MIT
// Freestanding i386 PE. Exercise TLS before entry, rebased pointers,
// stdcall arguments, an FS-based TEB, heap pointers and service returns.
#include <stdint.h>
typedef uint32_t u32;
#define API __declspec(dllimport) __stdcall
API void Sleep(u32);
API u32 GetCurrentThreadId(void);
API u32 GetCurrentProcessId(void);
API void SetLastError(u32);
API u32 GetLastError(void);
API u32 GetStdHandle(int);
API int WriteFile(u32, const void *, u32, u32 *, void *);
API int ReadFile(u32, void *, u32, u32 *, void *);
API u32 GetFileType(u32);
API int PeekNamedPipe(u32, void *, u32, u32 *, u32 *, u32 *);
API int CreatePipe(u32 *, u32 *, const u32 *, u32);
API int SetHandleInformation(u32, u32, u32);
API int GetHandleInformation(u32, u32 *);
API int WSAStartup(uint16_t, void *);
API int WSACleanup(void);
API void WSASetLastError(int);
API int WSAGetLastError(void);
API void RaiseException(u32, u32, u32, const u32 *);
API u32 LoadLibraryExA(const char *, u32, u32);
API int SetDefaultDllDirectories(u32);
API int SetProcessMitigationPolicy(u32, const u32 *, u32);
API int GetProcessMitigationPolicy(u32, u32, u32 *, u32);
API u32 GetProcessHeap(void);
API void *HeapAlloc(u32, u32, u32);
API int HeapFree(u32, u32, void *);
API char *GetCommandLineA(void);
API u32 GetModuleHandleA(const char *);
API void *GetProcAddress(u32, const char *);
API int IsWow64Process(u32, int *);
API int IsProcessorFeaturePresent(u32);
API u32 TlsAlloc(void);
API void *TlsGetValue(u32);
API int TlsSetValue(u32, void *);
API int TlsFree(u32);
API uint16_t *GetEnvironmentStringsW(void);
API int FreeEnvironmentStringsW(uint16_t *);
API uint64_t VerSetConditionMask(uint64_t, u32, unsigned char);
API int VerifyVersionInfoW(const u32 *, u32, uint64_t);
API int CreateProcessW(const uint16_t *, uint16_t *, void *, void *, int, u32, void *, const uint16_t *,
                       u32 *, u32 *);
API u32 WaitForSingleObject(u32, u32);
API int GetExitCodeProcess(u32, u32 *);
API int CloseHandle(u32);
API int GetThreadTimes(u32, uint64_t *, uint64_t *, uint64_t *, uint64_t *);
API int GetProcessTimes(u32, uint64_t *, uint64_t *, uint64_t *, uint64_t *);
API int MultiByteToWideChar(u32, u32, const char *, int, uint16_t *, int);
API int WideCharToMultiByte(u32, u32, const uint16_t *, int, char *, int, const char *, int *);
API void *LocalFree(void *);
API uint16_t **CommandLineToArgvW(const uint16_t *, int *);
API int MessageBoxW(void *, const uint16_t *, const uint16_t *, u32);
API int MulDiv(int, int, int);
API u32 GetDC(u32);
API int ReleaseDC(u32, u32);
API int GetDeviceCaps(u32, int);
API int SetProcessDPIAware(void);
API int IsProcessDPIAware(void);
API u32 GetDpiForSystem(void);
API int SetEnvironmentVariableW(const uint16_t *, const uint16_t *);
typedef void(__stdcall *Enable)(const void *, u32, unsigned char, uint64_t, uint64_t, void *, u32 *);
API u32 EventRegister(const u32 *, Enable, u32 *, uint64_t *);
API u32 EventUnregister(uint64_t);
API u32 EventSetInformation(uint64_t, u32, const void *, u32);
API int EventEnabled(uint64_t, const void *);
API u32 EventWrite(uint64_t, const void *, u32, const void *);
static void __stdcall enable(const void *src, u32 active, unsigned char level, uint64_t any, uint64_t all,
                             void *filter, u32 *calls) {
    (void)src;
    (void)level;
    (void)any;
    (void)all;
    (void)filter;
    *calls = (*calls << 1) + active;
}
static int event_test(void) {
    static const u32 guid[] = {1, 2, 3, 4};
    static const u32 event[] = {7, 0, 0, 0};
    static const unsigned char traits[] = {4, 0, 'A', 0};
    uint64_t first, second;
    u32 calls = 0;
    if (!SetEnvironmentVariableW(L"WXE_TRACE_ETW", 0) || EventRegister(guid, enable, &calls, &first) ||
        calls || EventEnabled(first, event) || EventWrite(first, event, 0, 0) || EventUnregister(first))
        return 0;
    if (!SetEnvironmentVariableW(L"WXE_TRACE_ETW", L"1") || EventRegister(guid, enable, &calls, &second) ||
        calls != 1 || !EventEnabled(second, event) || EventSetInformation(second, 2, traits, sizeof traits) ||
        EventWrite(second, event, 0, 0) || EventWrite(first, event, 0, 0) != 87 || EventUnregister(second) ||
        EventUnregister(second) != 87 || calls != 2 || first == second)
        return 0;
    return SetEnvironmentVariableW(L"WXE_TRACE_ETW", 0);
}
#define CRT __declspec(dllimport)
CRT int _configure_narrow_argv(int);
CRT int _configure_wide_argv(int);
CRT int *__p___argc(void);
CRT char ***__p___argv(void);
CRT uint16_t ***__p___wargv(void);
CRT int _controlfp_s(u32 *, u32, u32);
CRT int __initialize_lconv_for_unsigned_char(void);
static volatile u32 index = 0xffffffff;
static const u32 value = 0x3278;
static u32 loaded;
static u32 *tls(void) {
    u32 **slots;
    __asm__ volatile("movl %%fs:0x2c,%0" : "=r"(slots));
    return slots[index];
}
static void __stdcall attach(u32 base, u32 why, void *reserved) {
    (void)reserved;
    if (why == 1 && index == 0 && tls()[0] == value && !tls()[1]) {
        loaded = base;
        tls()[1] = 77;
    }
}
typedef void(__stdcall *Callback)(u32, u32, void *);
static const Callback callbacks[] = {attach, 0};
const struct {
    const u32 *start, *end;
    volatile u32 *index;
    const Callback *callbacks;
    u32 zero_fill, flags;
} _tls_used = {&value, &value + 1, &index, callbacks, sizeof(u32), 0};

static volatile u32 dispatch_count;
static int __cdecl handle_raise(const u32 *r, void *frame, const u32 *context, void *dispatcher) {
    (void)frame;
    (void)dispatcher;
    if (r[0] == 0xe0001234 && !r[1] && r[4] == 2 && r[5] == 123 && r[6] == 456 && context[46] == r[3] &&
        context[47] == 0x1b && context[49])
        dispatch_count++;
    return 0;
}
static int exception_test(void) {
    void *reg[2];
    const u32 args[] = {123, 456};
    __asm__ volatile("movl %%fs:0,%0" : "=r"(reg[0]));
    reg[1] = handle_raise;
    __asm__ volatile("movl %0,%%fs:0" ::"r"(reg) : "memory");
    RaiseException(0xe0001234, 0, 2, args);
    __asm__ volatile("movl %0,%%fs:0" ::"r"(reg[0]) : "memory");
    return dispatch_count == 1;
}
static int pipe_test(void) {
    u32 r, w, flags = 0, n = 0, buf = 0, word = 12345678, attrs[] = {12, 0, 1};
    if (!CreatePipe(&r, &w, attrs, 0) || r == w || r < 3 || GetFileType(r) != 3 ||
        !GetHandleInformation(r, &flags) || flags != 1 || !SetHandleInformation(r, 1, 0) ||
        !GetHandleInformation(r, &flags) || flags || !WriteFile(w, &word, 4, &n, 0) || n != 4 ||
        !CloseHandle(w) || !ReadFile(r, &buf, 4, &n, 0) || n != 4 || buf != word ||
        ReadFile(r, &buf, 4, &n, 0) || n || GetLastError() != 109 || !CloseHandle(r) ||
        GetHandleInformation(r, &flags))
        return 0;
    return 1;
}
static int winsock_test(void) {
    u32 data[101], policy = 4, flags = 0;
    data[100] = 0x12345678;
    if (!SetDefaultDllDirectories(0x1000) || !SetProcessMitigationPolicy(10, &policy, 4) ||
        !GetProcessMitigationPolicy(~0u, 10, &flags, 4) || flags != 4 ||
        LoadLibraryExA("ws2_32.dll", 0, 0x200) || GetLastError() != 126)
        return 0;
    u32 dll = LoadLibraryExA("ws2_32.dll", 0, 0x800);
    if (!dll || !GetProcAddress(dll, (const char *)115) ||
        GetProcAddress(dll, (const char *)115) != GetProcAddress(dll, "WSAStartup") ||
        WSAStartup(0x202, data) || data[0] != 0x02020202 || !data[1] || data[99] || data[100] != 0x12345678)
        return 0;
    WSASetLastError(10022);
    return WSAGetLastError() == 10022 && !WSACleanup() && WSACleanup() == -1 && WSAGetLastError() == 10093;
}
int mainCRTStartup(void) {
    u32 *teb;
    unsigned short selector;
    __asm__ volatile("movl %%fs:0x18,%0" : "=r"(teb));
    __asm__ volatile("movw %%cs,%0" : "=r"(selector));
    if (selector != 0x1b || !loaded || loaded == 0x400000 || loaded != GetModuleHandleA(0))
        return 1;
    if (!teb[8] || teb[8] != GetCurrentProcessId() || teb[9] != GetCurrentThreadId())
        return 2;
    if (((u32 *)teb[12])[2] != loaded || !*GetCommandLineA())
        return 3;
    int wow = 0;
    if (!IsWow64Process(~0u, &wow) || !wow || !IsProcessorFeaturePresent(10))
        return 4;
    u32 h = GetProcessHeap();
    u32 *p = HeapAlloc(h, 8, 4096);
    if (!p || p[1023])
        return 5;
    p[1023] = 0x89abcd;
    SetLastError(123);
    Sleep(20);
    if (GetLastError() != 123 || tls()[1] != 77 || p[1023] != 0x89abcd)
        return 6;
    if (!HeapFree(h, 0, p))
        return 7;
    u32(__stdcall * id)(void) = GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetCurrentThreadId");
    if (!id || id() != teb[9])
        return 8;
    u32 slot = TlsAlloc();
    if (slot == ~0u || TlsGetValue(slot) || GetLastError() || !TlsSetValue(slot, teb))
        return 10;
    Sleep(20);
    if (TlsGetValue(slot) != teb || !TlsFree(slot) || TlsGetValue(slot) || GetLastError() != 87)
        return 11;
    if (_configure_narrow_argv(1) || _configure_wide_argv(1))
        return 12;
    char **av = *__p___argv();
    uint16_t **wv = *__p___wargv();
    if (*__p___argc() == 2 && av && av[1]) {
        if (av[1][0] == 'p') {
            u32 n = 0;
            if (GetFileType(1) != 3 || GetFileType(2) != 3 || GetFileType(3) != 0)
                return 44;
            return WriteFile(GetStdHandle(-11), "out", 3, &n, 0) && n == 3 &&
                           WriteFile(GetStdHandle(-12), "err", 3, &n, 0) && n == 3
                       ? 43
                       : 45;
        }
        if (av[1][0] == 'c')
            return 42;
        if (av[1][0] == 'd')
            return MessageBoxW(0, L"Cancel this operation with Escape.", L"Windows - WXE (i386)", 1) == 2
                       ? 33
                       : 27;
    }
    if (*__p___argc() != 3 || !av || !wv || av[3] || wv[3] || av[1][0] != 'a' || wv[2][0] != 'b')
        return 13;
    uint16_t *env = GetEnvironmentStringsW();
    if (!env || !*env || !FreeEnvironmentStringsW(env))
        return 14;
    if (__initialize_lconv_for_unsigned_char())
        return 15;
    u32 current, before;
    if (_controlfp_s(&before, 0, 0) || _controlfp_s(&current, 0x100, 0x300) || (current & 0x300) != 0x100 ||
        _controlfp_s(0, before, 0x300))
        return 16;
    u32 target[71];
    for (u32 i = 0; i < 71; i++)
        target[i] = 0;
    target[0] = sizeof(target);
    target[1] = 6;
    target[2] = 3;
    uint64_t mask = VerSetConditionMask(VerSetConditionMask(0, 2, 3), 1, 3);
    if (!VerifyVersionInfoW(target, 3, mask))
        return 17;
    target[1] = 11;
    if (VerifyVersionInfoW(target, 3, mask) || GetLastError() != 1150)
        return 18;
    uint64_t created, ended, kernel, user, parent;
    if (!GetThreadTimes(~1u, &created, &ended, &kernel, &user) || !created || ended ||
        !GetProcessTimes(~0u, &parent, &ended, &kernel, &user) || parent != created)
        return 19;
    u32 si[17], pi[4], status = 0;
    for (unsigned i = 0; i < 17; i++)
        si[i] = 0;
    si[0] = sizeof(si);
    uint16_t line[300];
    unsigned n = 0;
    line[n++] = '"';
    for (const uint16_t *src = wv[0]; *src && n < 280; src++)
        line[n++] = *src;
    line[n++] = '"';
    line[n++] = ' ';
    line[n++] = 'c';
    line[n] = 0;
    if (!CreateProcessW(0, line, 0, 0, 0, 0, 0, 0, si, pi) || !pi[2] || pi[2] == GetCurrentProcessId())
        return 20;
    if (!CloseHandle(pi[1]) || CloseHandle(pi[1]))
        return 21;
    if (WaitForSingleObject(pi[0], 5000) || WaitForSingleObject(pi[0], 0) ||
        !GetExitCodeProcess(pi[0], &status) || status != 42 || !CloseHandle(pi[0]))
        return 22;
    uint16_t wide[50];
    char small[8];
    if (MultiByteToWideChar(65001, 8, "\xc3\xa4", -1, wide, 50) != 2 || wide[0] != 228 ||
        WideCharToMultiByte(65001, 0, wide, -1, small, 8, 0, 0) != 3 || (unsigned char)small[1] != 0xa4)
        return 23;
    int count = 0;
    uint16_t **v = CommandLineToArgvW(line, &count);
    if (!v || count != 2 || !v[1] || v[1][0] != 'c' || v[2] || LocalFree(v))
        return 24;
    if (!MultiByteToWideChar(65001, 0, "/system/bin/child64.exe", -1, wide, 50) ||
        !CreateProcessW(0, wide, 0, 0, 0, 0, 0, 0, si, pi))
        return 25;
    if (WaitForSingleObject(pi[1], 5000) || !GetExitCodeProcess(pi[0], &status) || status != 64 ||
        !CloseHandle(pi[0]) || !CloseHandle(pi[1]) || teb[9] != GetCurrentThreadId())
        return 26;
    u32 rd, wr, attr[] = {12, 0, 1}, got = 0;
    char data[8];
    if (!CreatePipe(&rd, &wr, attr, 0) || !SetHandleInformation(rd, 1, 0))
        return 38;
    si[11] = 0x100;
    si[15] = si[16] = wr;
    line[n - 1] = 'p';
    if (CreateProcessW(L"missing-test-child.exe", line, 0, 0, 1, 0, 0, 0, si, pi))
        return 39;
    if (!CreateProcessW(0, line, 0, 0, 1, 0x08000020, 0, 0, si, pi) || !CloseHandle(wr))
        return 40;
    if (WaitForSingleObject(pi[0], 5000) || !GetExitCodeProcess(pi[0], &status) || status != 43 ||
        !CloseHandle(pi[0]) || !CloseHandle(pi[1]))
        return status > 43 && status < 46 ? status : 41;
    u32 avail = 0, left = 1;
    if (!PeekNamedPipe(rd, data, 2, &got, &avail, &left) || got != 2 || avail != 6 || left ||
        data[0] != 'o' || data[1] != 'u' || !PeekNamedPipe(rd, 0, 0, 0, &avail, 0) || avail != 6)
        return 47;
    if (!ReadFile(rd, data, 8, &got, 0) || got != 6 || data[0] != 'o' || data[3] != 'e' ||
        ReadFile(rd, data, 8, &got, 0) || GetLastError() != 109 || PeekNamedPipe(rd, 0, 0, 0, 0, 0) ||
        GetLastError() != 109 || !CloseHandle(rd))
        return 46;
    if (!SetProcessDPIAware() || !IsProcessDPIAware())
        return 28;
    u32 dc = GetDC(0);
    if (!dc || (u32)GetDeviceCaps(dc, 88) != GetDpiForSystem() || !GetDeviceCaps(dc, 8) ||
        !ReleaseDC(0, dc) || ReleaseDC(0, dc))
        return 29;
    if (MulDiv(-7, 1, 2) != -4 || MulDiv(5, -3, -2) != 8 || MulDiv(5, 2, 0) != -1 ||
        MulDiv(0x7fffffff, 2, 1) != -1)
        return 30;
    if (!event_test())
        return 31;
    if (!exception_test())
        return 35;
    if (!winsock_test())
        return 36;
    if (!pipe_test())
        return 37;
    static const char ok[] = "WXE32_I386_OK\n";
    u32 written = 0;
    if (!WriteFile(GetStdHandle(-11), ok, sizeof(ok) - 1, &written, 0) || written != sizeof(ok) - 1)
        return 9;
    return 32;
}
