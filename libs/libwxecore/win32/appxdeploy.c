// SPDX-License-Identifier: MIT
// appxdeploy.exe info FILE | add FILE | remove FULLNAME. Shows, installs or
// removes an MSIX package for the current user. The exit code is the HRESULT.
// The window for a package in src/msix.rs reads this output.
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
typedef struct { W name[200], publisher[200]; uint64_t version; U installed; } Summary; // MsixSummary
API U WxeDescribePackage(const W *, Summary *);
API int WideCharToMultiByte(U, U, const W *, int, char *, int, const char *, int *);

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
static void say_text(const char *title, const W *text) {
    static char bytes[800];
    if (!WideCharToMultiByte(65001, 0, text, -1, bytes, sizeof bytes, 0, 0)) bytes[0] = 0;
    say(title);
    say(bytes);
    say("\r\n");
}
static void show(const Summary *s) {
    say_text("Name: ", s->name);
    say_text("Publisher: ", s->publisher);
    say("Version: ");
    for (int shift = 48; shift >= 0; shift -= 16) {
        say_number((U)(s->version >> shift) & 65535, 10);
        say(shift ? "." : "\r\n");
    }
    say(s->installed ? "Installed: yes\r\n" : "Installed: no\r\n");
}
static void progress(void *context, U percent) {
    U *shown = context;
    if (percent == *shown) return;
    *shown = percent;
    say_number(percent, 10);
    say(percent < 100 ? " %\r" : " %\r\n");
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
    static Summary summary;
    if (*name && same(verb, L"info")) {
        status = WxeDescribePackage(name, &summary);
        if (!status) show(&summary);
    } else if (*name && same(verb, L"add")) {
        status = WxeAddPackage(name, progress, &shown, full);
    } else if (*name && same(verb, L"remove")) {
        status = WxeRemovePackage(name);
    } else {
        say("usage: appxdeploy info FILE | add FILE | remove FULLNAME\r\n");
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
