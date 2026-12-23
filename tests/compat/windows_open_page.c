// SPDX-License-Identifier: MIT
// ShellExecute with a web address opens the browser of the desktop.
// Everything that only looks like an address is refused.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define I __declspec(dllimport)
#define API __stdcall
I void API ExitProcess(U);
I U API GetLastError(void);
I H API ShellExecuteW(H, const W *, const W *, const W *, const W *, int);
I H API ShellExecuteA(H, const char *, const char *, const char *, const char *, int);
void entry(void) {
    static char longer[400];
    static const char *const bad[] = {"https:/example.com", "ftp://example.com/", "https://", "https://a b/", "https://a\"b/"};
    for (U i = 0; i < 5; ++i)
        if (ShellExecuteA(0, 0, bad[i], 0, 0, 1) != 31 || GetLastError() != 1155) ExitProcess(10 + i);
    for (U i = 0; i < 399; ++i) longer[i] = i < 8 ? "https://"[i] : 'a';
    if (ShellExecuteA(0, "open", longer, 0, 0, 1) != 31) ExitProcess(20);
    if (ShellExecuteW(0, L"open", L"HTTPS://example.com/page?one=1&two=2#three", 0, 0, 1) <= 32) ExitProcess(21);
    ExitProcess(0);
}
