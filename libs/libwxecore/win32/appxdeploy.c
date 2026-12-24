// SPDX-License-Identifier: MIT
// appxdeploy.exe add FILE | remove FULLNAME. Installs or removes an MSIX
// package for the current user. The exit code is the HRESULT.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
#define API __declspec(dllimport)
API W *GetCommandLineW(void);
API uintptr_t GetStdHandle(U);
API int WriteFile(uintptr_t, const void *, U, U *, void *);
API __declspec(noreturn) void ExitProcess(U);
API U WxeAddPackage(const W *, void (*)(void *, U), void *, W *);
API U WxeRemovePackage(const W *);

static void say(const char *text) {
    U n = 0, done;
    while (text[n]) ++n;
    WriteFile(GetStdHandle((U)-11), text, n, &done, 0);
}
static void say_number(U value, U base) {
    char text[12];
    U at = sizeof text - 1;
    text[at] = 0;
    do text[--at] = "0123456789abcdef"[value % base]; while (value /= base);
    say(text + at);
}
static void progress(void *context, U percent) {
    U *shown = context;
    if (percent / 10 == *shown / 10) return;
    *shown = percent;
    say_number(percent, 10);
    say(" %\r\n");
}
static W *next(W **line) {
    W *p = *line, *word, end = ' ';
    while (*p == ' ' || *p == '\t') ++p;
    if (*p == '"') end = '"', ++p;
    for (word = p; *p && *p != end && (end == '"' || *p != '\t'); ++p) {}
    if (*p) *p++ = 0;
    *line = p;
    return word;
}
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
void mainCRTStartup(void) {
    W *line = GetCommandLineW(), full[128];
    next(&line);
    W *verb = next(&line), *name = next(&line);
    U status, shown = 0;
    if (*name && same(verb, L"add")) {
        status = WxeAddPackage(name, progress, &shown, full);
    } else if (*name && same(verb, L"remove")) {
        status = WxeRemovePackage(name);
    } else {
        say("usage: appxdeploy add FILE | remove FULLNAME\r\n");
        ExitProcess(87);
    }
    if (status) {
        say("Failed: 0x");
        say_number(status, 16);
        say("\r\n");
    } else {
        say("Done.\r\n");
    }
    ExitProcess(status);
}
