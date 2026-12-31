// SPDX-License-Identifier: MIT
// explorer.exe for both widths: opens the program or web address of its command
// line. Setup programs start the installed program this way, so that it runs
// with the rights of the user. The exit code is 1, as on Windows.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define CALL __stdcall
#ifdef _M_IX86
#define NAME(name) __asm__("_" #name)
#else
#define NAME(name)
#endif
API W *CALL GetCommandLineW(void) NAME(GetCommandLineW);
API __declspec(noreturn) void CALL ExitProcess(U) NAME(ExitProcess);
API H CALL ShellExecuteW(H, const W *, const W *, const W *, const W *, int) NAME(ShellExecuteW);
API int CALL MessageBoxW(H, const W *, const W *, U) NAME(MessageBoxW);

static W text[1400];
static U length;
static void add(const W *s) {
    while (*s && length + 1 < sizeof text / sizeof *text) text[length++] = *s++;
    text[length] = 0;
}

void mainCRTStartup(void) {
    const W *p = GetCommandLineW();
    for (int quoted = 0; *p && (quoted || (*p != ' ' && *p != '\t')); ++p)
        if (*p == '"') quoted = !quoted;
    while (*p == ' ' || *p == '\t') ++p;
    // The whole rest is one name, with or without quotes.
    if (*p && ShellExecuteW(0, 0, p, 0, 0, 1) <= 32) {
        add(L"This cannot be opened yet: "), add(p);
        MessageBoxW(0, text, L"Explorer", 0x30);
    }
    ExitProcess(1);
}
