// SPDX-License-Identifier: MIT
// Console programs installed under their own names in both Windows system directories.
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
API U CALL GetModuleFileNameW(H, W *, U) NAME(GetModuleFileNameW);
API H CALL GetStdHandle(U) NAME(GetStdHandle);
API int CALL WriteFile(H, const void *, U, U *, void *) NAME(WriteFile);
API int CALL WideCharToMultiByte(U, U, const W *, int, char *, int, const char *, int *) NAME(WideCharToMultiByte);
API U CALL GetTickCount(void) NAME(GetTickCount);
API void CALL Sleep(U) NAME(Sleep);
typedef struct { W type, reserved; int down; W repeat, key, scan, unit; U control; } Key;
API int CALL PeekConsoleInputW(H, Key *, U, U *) NAME(PeekConsoleInputW);
API int CALL ReadConsoleInputW(H, Key *, U, U *) NAME(ReadConsoleInputW);

static W lower(W c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static int eq(const W *s, const W *t) {
    while (*s && lower(*s) == lower(*t)) ++s, ++t;
    return !*s && !*t;
}
static int number(const W *s, U limit, U *value) {
    U n = 0;
    if (!*s) return 0;
    while (*s) {
        U digit = *s++ - '0';
        if (digit > 9 || digit > limit || n > (limit - digit) / 10) return 0;
        n = n * 10 + digit;
    }
    *value = n;
    return 1;
}
static int bytes(H handle, const char *s, U len) {
    while (len) {
        U done;
        if (!WriteFile(handle, s, len, &done, 0) || !done || done > len) return 0;
        s += done;
        len -= done;
    }
    return 1;
}
static int text(H handle, const W *s) {
    static char buf[32768 * 3 + 1];
    int n = WideCharToMultiByte(65001, 0, s, -1, buf, sizeof buf, 0, 0);
    return n > 0 && bytes(handle, buf, n - 1);
}
static int out(const W *s) { return text(GetStdHandle(-11), s); }
static U error(const W *s) { text(GetStdHandle(-12), s); return 1; }
static void decimal(U n) {
    W buf[11], *p = buf + 10;
    *p = 0;
    do { *--p = '0' + n % 10; } while ((n /= 10));
    out(p);
}

// Negative on a bad console handle, zero until the next key press.
static int keypress(void) {
    Key k;
    U n;
    H h = GetStdHandle(-10);
    if (!PeekConsoleInputW(h, &k, 1, &n)) return -1;
    if (!n) return 0;
    if (!ReadConsoleInputW(h, &k, 1, &n) || !n) return -1;
    return k.type == 1 && k.down ? (k.unit ? k.unit : 65536) : 0;
}

#include "tools/choice.h"
#include "tools/search.h"
#include "tools/copy.h"
#include "tools/query.h"

static U run(const W *exe, U argc, const W **argv) {
    if (eq(exe, L"choice.exe")) return choice(argc, argv);
    if (eq(exe, L"where.exe")) return where(argc, argv);
    if (eq(exe, L"findstr.exe")) return findstr(argc, argv);
    if (eq(exe, L"xcopy.exe")) return copy_files(0, argc, argv);
    if (eq(exe, L"robocopy.exe")) return copy_files(1, argc, argv);
    return query(exe, argc, argv);
}

void mainCRTStartup(void) {
    static W image[1024], line[32768];
    const W *argv[128], *exe = image, *s = GetCommandLineW();
    U count = 0, pos = 0, n = GetModuleFileNameW(0, image, 1024);
    if (!n || n >= 1024) ExitProcess(255);
    for (U i = 0; i < n; ++i) if (image[i] == '\\' || image[i] == '/') exe = image + i + 1;
    // A parse error must never look like a choice or a successful copy.
    U invalid = eq(exe, L"choice.exe") ? 255 : eq(exe, L"robocopy.exe") ? 16 :
                eq(exe, L"xcopy.exe") ? 4 : eq(exe, L"findstr.exe") || eq(exe, L"where.exe") ? 2 : 1;
    while (*s) {
        while (*s == ' ' || *s == '\t') ++s;
        if (!*s) break;
        if (count == 128) ExitProcess(invalid);
        argv[count++] = line + pos;
        int quoted = 0;
        while (*s && (quoted || (*s != ' ' && *s != '\t'))) {
            if (pos >= 32767) ExitProcess(invalid);
            if (*s == '"') quoted = !quoted;
            else line[pos++] = *s;
            ++s;
        }
        if (quoted || pos >= 32768) ExitProcess(invalid);
        line[pos++] = 0;
    }
    ExitProcess(count ? run(exe, count - 1, argv + 1) : invalid);
}
