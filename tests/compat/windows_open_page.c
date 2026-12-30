// SPDX-License-Identifier: MIT
// ShellExecute with a web address opens the browser of the desktop.
// Everything that only looks like an address is refused.
// With "A|W LENGTH,LENGTH http://HOST/" it opens addresses of exactly those
// lengths, filled up with "a" and closed by "END". More than 2083 characters
// must be refused. The exit code is 0 or the length that went wrong.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define I __declspec(dllimport)
#define API __stdcall
I void API ExitProcess(U);
I U API GetLastError(void);
I const char *API GetCommandLineA(void);
I H API ShellExecuteW(H, const W *, const W *, const W *, const W *, int);
I H API ShellExecuteA(H, const char *, const char *, const char *, const char *, int);
static void open_length(U length, const char *start, int wide) {
    static char url[4096];
    static W units[4096];
    U n = 0;
    while (*start > ' ' && n < length) url[n++] = *start++;
    if (length >= 4096 || *start > ' ' || n + 3 > length) ExitProcess(41);
    while (n < length - 3) url[n++] = 'a';
    for (U i = 0; i < 3; ++i) url[n++] = "END"[i];
    url[n] = 0;
    for (U i = 0; i <= n; ++i) units[i] = (W)url[i];
    H result = wide ? ShellExecuteW(0, L"open", units, 0, 0, 1) : ShellExecuteA(0, "open", url, 0, 0, 1);
    if (length > 2083 ? result != 31 || GetLastError() != 1155 : result <= 32) ExitProcess(length);
}
static void open_lengths(const char *arg, int wide) {
    const char *start = arg;
    while (*start && *start != ' ') ++start;
    if (*start++ != ' ') ExitProcess(40);
    while (*arg != ' ') {
        U length = 0;
        while (*arg >= '0' && *arg <= '9') length = length * 10 + (U)(*arg++ - '0');
        if (*arg == ',') ++arg;
        else if (*arg != ' ') ExitProcess(40);
        open_length(length, start, wide);
    }
    ExitProcess(0);
}
void entry(void) {
    static char longer[2085];
    const char *line = GetCommandLineA();
    for (; *line; ++line)
        if (line[0] == ' ' && (line[1] == 'A' || line[1] == 'W') && line[2] == ' ') open_lengths(line + 3, line[1] == 'W');
    static const char *const bad[] = {"https:/example.com", "ftp://example.com/", "https://", "https://a b/", "https://a\"b/"};
    for (U i = 0; i < 5; ++i)
        if (ShellExecuteA(0, 0, bad[i], 0, 0, 1) != 31 || GetLastError() != 1155) ExitProcess(10 + i);
    for (U i = 0; i < 2084; ++i) longer[i] = i < 8 ? "https://"[i] : 'a';
    if (ShellExecuteA(0, "open", longer, 0, 0, 1) != 31) ExitProcess(20);
    if (ShellExecuteW(0, L"open", L"HTTPS://example.com/page?one=1&two=2#three", 0, 0, 1) <= 32) ExitProcess(21);
    ExitProcess(0);
}
