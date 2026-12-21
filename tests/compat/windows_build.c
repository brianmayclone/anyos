// SPDX-License-Identifier: MIT
// Build-specific checks for a process and its cross-ABI child.
#include <stdint.h>
typedef uintptr_t P;
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
U API RtlGetVersion(U *);
int API GetVersionExW(U *);
U API GetVersion(void);
long API RegGetValueW(P, const W *, const W *, U, U *, void *, U *);
int API CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
U API WaitForSingleObject(P, U);
int API GetExitCodeProcess(P, U *);
int API CloseHandle(P);
__declspec(noreturn) void API ExitProcess(U);

void mainCRTStartup(void) {
    P peb;
#ifdef _WIN64
    __asm__("movq %%gs:0x60,%0" : "=r"(peb));
    U build = *(uint16_t *)(peb + 0x120);
#else
    __asm__("movl %%fs:0x30,%0" : "=r"(peb));
    U build = *(uint16_t *)(peb + 0xac);
#endif
    static U v[71] = { sizeof(v) };
    if (RtlGetVersion(v) || v[1] != 10 || v[2] || v[3] != build) ExitProcess(1);
    v[3] = 0;
    if (!GetVersionExW(v) || v[3] != build || GetVersion() != ((build << 16) | 10))
        ExitProcess(2);
    W text[12];
    U len = sizeof text;
    if (RegGetValueW((P)(int32_t)0x80000002, L"Software\\Microsoft\\Windows NT\\CurrentVersion",
                     L"CurrentBuildNumber", 2, 0, text, &len) || len != 12 || text[5])
        ExitProcess(3);
    U value = 0;
    for (U i = 0; i < 5; ++i) value = value * 10 + text[i] - '0';
    if (value != build) ExitProcess(4);
#ifdef _WIN64
    static W line[] = L"C:\\build32.exe";
    static W env[] = L"WXE_COMPAT_BUILD=19041\0";
    static U si[26] = { sizeof(si) };
    static P pi[3] = {0};
    U code = 0;
    if (!CreateProcessW(0, line, 0, 0, 0, 0x400, env, 0, si, pi)) ExitProcess(5);
    if (WaitForSingleObject(pi[0], 5000) || !GetExitCodeProcess(pi[0], &code) ||
        code != build) ExitProcess(6);
    CloseHandle(pi[0]);
    CloseHandle(pi[1]);
#endif
    ExitProcess(build);
}
