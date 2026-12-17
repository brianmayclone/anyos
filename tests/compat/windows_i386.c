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
    static const char ok[] = "WXE32_I386_OK\n";
    u32 written = 0;
    if (!WriteFile(GetStdHandle(-11), ok, sizeof(ok) - 1, &written, 0) || written != sizeof(ok) - 1)
        return 9;
    return 32;
}
